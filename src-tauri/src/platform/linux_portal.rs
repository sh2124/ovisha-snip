//! Wayland: pictures of the screen come from the desktop itself, which may ask the person first.
//! Snips use the Screenshot portal. Recordings use the ScreenCast portal and the `gst-launch-1.0` program, which reads PipeWire.
use image::RgbaImage;
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedFd, OwnedObjectPath, OwnedValue, Value};

type R<T> = Result<T, String>;
type Options<'a> = HashMap<&'a str, Value<'a>>;
type Answer = HashMap<String, OwnedValue>;
const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const AT: &str = "/org/freedesktop/portal/desktop";

fn missing(e: impl std::fmt::Display) -> String {
    eprintln!("portal: {e}");
    "Your desktop did not give a picture of the screen. Install xdg-desktop-portal for it, or sign in with “Xorg”.".into()
}

fn token() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!("ovisha{}_{}", std::process::id(), N.fetch_add(1, SeqCst))
}

/// Calls a portal and waits for the answer, which comes later as a signal.
fn ask(bus: &Connection, interface: &str, what: &str, send: impl FnOnce(&Proxy, String) -> zbus::Result<OwnedObjectPath>, wait: Duration) -> R<Answer> {
    let token = token();
    let me = bus.unique_name().ok_or("no name")?.trim_start_matches(':').replace('.', "_");
    let path = format!("{AT}/request/{me}/{token}");
    let request = Proxy::new(bus, DESKTOP, path, "org.freedesktop.portal.Request").map_err(missing)?;
    // Listened to before the call, so that a quick answer is not missed.
    let mut answers = request.receive_signal("Response").map_err(missing)?;
    let portal = Proxy::new(bus, DESKTOP, AT, interface).map_err(missing)?;
    send(&portal, token).map_err(missing)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || drop(tx.send(answers.next())));
    let m = rx.recv_timeout(wait).ok().flatten().ok_or_else(|| format!("The desktop did not answer ({what})"))?;
    let (code, answer): (u32, Answer) = m.body().deserialize().map_err(missing)?;
    match code {
        0 => Ok(answer),
        1 => Err("You did not allow it. Try again and choose Share or Allow.".into()),
        _ => Err(missing(format!("{what} ended with {code}"))),
    }
}

// ---------- pictures ----------

/// The whole desktop, all screens together.
pub fn desktop() -> R<RgbaImage> {
    let bus = Connection::session().map_err(missing)?;
    let answer = ask(&bus, "org.freedesktop.portal.Screenshot", "screenshot", |p, token| {
        let o: Options = HashMap::from([("handle_token", token.into()), ("interactive", false.into()), ("modal", false.into())]);
        p.call("Screenshot", &("", o))
    }, Duration::from_secs(60))?;
    let uri: String = answer.get("uri").and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).ok_or_else(|| missing("no file"))?;
    let path = unescape(uri.strip_prefix("file://").ok_or_else(|| missing(&uri))?);
    let img = image::ImageReader::open(&path).map_err(missing)?.with_guessed_format().map_err(missing)?.decode().map_err(missing)?.to_rgba8();
    // The desktop saves it in Pictures. The person asked for a part of it, not for this.
    let _ = std::fs::remove_file(&path);
    Ok(img)
}

fn unescape(t: &str) -> String {
    let (b, mut out, mut i) = (t.as_bytes(), vec![], 0);
    while i < b.len() {
        match (b[i], t.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (v, _) => {
                out.push(v);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// How many pixels the picture has for each one that programs count with. More than 1 on an enlarged desktop.
fn sharpness(img: &RgbaImage) -> f64 {
    super::linux::x().map_or(1.0, |d| img.width() as f64 / d.size.0 as f64)
}

/// A part of the desktop with all the pixels it has.
pub fn sharp(img: &RgbaImage, [x, y, w, h]: [i32; 4]) -> Option<RgbaImage> {
    let k = sharpness(img);
    let s = |v: i32| (v as f64 * k).round() as i32;
    crate::shot::cut(img, [s(x), s(y), s(w), s(h)], None)
}

/// The same in exactly the size that was asked for.
pub fn part(img: &RgbaImage, r: [i32; 4]) -> Option<RgbaImage> {
    let cut = sharp(img, r)?;
    Some(if cut.dimensions() == (r[2] as u32, r[3] as u32) { cut } else { image::imageops::resize(&cut, r[2] as u32, r[3] as u32, image::imageops::FilterType::Triangle) })
}

// ---------- recordings ----------

/// One screen, sent by the desktop for as long as this exists.
pub struct Cast {
    /// Left, top, width and height of the screen on the desktop
    pub area: [i32; 4],
    newest: Arc<Mutex<Vec<u8>>>,
    /// Goes up with each new picture
    pub count: Arc<AtomicU64>,
    child: Child,
    _bus: Connection,
}

fn memory() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME").map(Into::into).unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    base.join("com.ovishatech.snip").join("screen-permission")
}

impl Cast {
    /// The desktop asks which screen to share. The choice is remembered, so that it asks only once.
    pub fn start(around: [i32; 2], pointer: bool) -> R<Self> {
        const CAST: &str = "org.freedesktop.portal.ScreenCast";
        let bus = Connection::session().map_err(missing)?;
        let long = Duration::from_secs(120);
        let made = ask(&bus, CAST, "session", |p, token| {
            let o: Options = HashMap::from([("handle_token", token.clone().into()), ("session_handle_token", token.into())]);
            p.call("CreateSession", &(o,))
        }, long)?;
        let session: String = made.get("session_handle").and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).ok_or_else(|| missing("no session"))?;
        let session = ObjectPath::try_from(session).map_err(missing)?;
        let (version, modes) = {
            let p = Proxy::new(&bus, DESKTOP, AT, CAST).map_err(missing)?;
            (p.get_property::<u32>("version").unwrap_or(1), p.get_property::<u32>("AvailableCursorModes").unwrap_or(1))
        };
        // What was chosen on one screen is not right for another.
        let file = memory().with_extension(format!("{}.{}", around[0], around[1]));
        ask(&bus, CAST, "screens", |p, token| {
            let mut o: Options = HashMap::from([("handle_token", token.into()), ("types", 1u32.into()), ("multiple", false.into())]);
            let mode = if pointer { 2u32 } else { 1 };
            if modes & mode != 0 {
                o.insert("cursor_mode", mode.into());
            }
            if version >= 4 {
                o.insert("persist_mode", 2u32.into());
                if let Ok(t) = std::fs::read_to_string(&file) {
                    o.insert("restore_token", t.into());
                }
            }
            p.call("SelectSources", &(&session, o))
        }, long)?;
        let started = ask(&bus, CAST, "start", |p, token| {
            let o: Options = HashMap::from([("handle_token", token.into())]);
            p.call("Start", &(&session, "", o))
        }, long)?;
        if let Some(t) = started.get("restore_token").and_then(|v| v.try_clone().ok()).and_then(|v| String::try_from(v).ok()) {
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(&file, t);
        }
        let streams: Vec<(u32, Answer)> = started.get("streams").and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).ok_or_else(|| missing("no streams"))?;
        let (node, about) = streams.into_iter().next().ok_or_else(|| missing("no stream"))?;
        let two = |k: &str| about.get(k).and_then(|v| v.try_clone().ok()).and_then(|v| <(i32, i32)>::try_from(v).ok());
        let whole = super::linux::x().map_or((1920, 1080), |d| d.size);
        let ((x, y), (w, h)) = (two("position").unwrap_or((0, 0)), two("size").unwrap_or(whole));
        let area = [x, y, w & !1, h & !1];

        let pipe: OwnedFd = {
            let p = Proxy::new(&bus, DESKTOP, AT, CAST).map_err(missing)?;
            p.call("OpenPipeWireRemote", &(&session, Options::new())).map_err(missing)?
        };
        let fd = pipe.as_raw_fd();
        // The program that reads it has to get this door too.
        unsafe { libc::fcntl(fd, libc::F_SETFD, 0) };
        let mut child = Command::new("gst-launch-1.0")
            .args(["-q", "pipewiresrc", &format!("fd={fd}"), &format!("path={node}"), "do-timestamp=true", "!", "videoconvert", "!", "videoscale", "!"])
            .arg(format!("video/x-raw,format=BGRx,width={},height={}", area[2], area[3]))
            .args(["!", "fdsink", "fd=1", "sync=false"])
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn()
            .map_err(|_| "Recording on Wayland needs GStreamer. Install gstreamer1.0-tools and gstreamer1.0-pipewire.")?;
        drop(pipe);
        let mut out = child.stdout.take().ok_or("no output")?;
        let (newest, count): (Arc<Mutex<Vec<u8>>>, Arc<AtomicU64>) = Default::default();
        let (to, n, size) = (newest.clone(), count.clone(), (area[2] * area[3] * 4) as usize);
        std::thread::spawn(move || {
            let mut px = vec![0u8; size];
            while out.read_exact(&mut px).is_ok() {
                let mut g = to.lock().unwrap();
                if g.len() == size { std::mem::swap(&mut *g, &mut px) } else { *g = px.clone() }
                n.fetch_add(1, SeqCst);
            }
        });
        let mut cast = Self { area, newest, count, child, _bus: bus };
        let end = Instant::now() + Duration::from_secs(8);
        while cast.count.load(SeqCst) == 0 {
            if Instant::now() > end || cast.child.try_wait().is_ok_and(|s| s.is_some()) {
                return Err("The desktop did not send the screen. Install gstreamer1.0-pipewire, then try again.".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(cast)
    }
    /// Copies a part of the newest picture. What is outside the screen stays black.
    pub fn read(&self, [x, y, w, h]: [i32; 4], out: &mut [u8]) {
        let px = self.newest.lock().unwrap();
        let [ax, ay, aw, ah] = self.area;
        super::linux_video::copy_part(&px, [x - ax, y - ay], (aw, ah), (w, h), out);
    }
}

impl Drop for Cast {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_names_in_an_address() {
        assert_eq!(super::unescape("/home/a/Pictures/Screenshot%20from%202026%20%E0%A4%AE.png"), "/home/a/Pictures/Screenshot from 2026 म.png");
        assert_eq!(super::unescape("/tmp/100%.png"), "/tmp/100%.png");
    }
}
