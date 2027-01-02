//! Linux: frames from the screen, and MP4 files written and read by the `ffmpeg` program.
use super::linux::{wayland, x, X};
use super::linux_portal::Cast;
use super::Sample;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, KeyButMask};

type R<T> = Result<T, String>;

// ---------- the screen ----------

/// Copies what both rectangles share. `from` is where the wanted part starts in the picture. The rest becomes black.
pub(super) fn copy_part(px: &[u8], from: [i32; 2], (pw, ph): (i32, i32), (w, h): (i32, i32), out: &mut [u8]) {
    let [x, y] = from;
    let (x0, x1, y0, y1) = (x.max(0), (x + w).min(pw), y.max(0), (y + h).min(ph));
    if (x0, x1, y0, y1) != (x, x + w, y, y + h) {
        out.fill(0);
    }
    if x1 <= x0 || px.len() < (pw * ph * 4) as usize {
        return;
    }
    let n = (x1 - x0) as usize * 4;
    for r in y0..y1 {
        let (a, b) = ((r * pw + x0) as usize * 4, ((r - y) * w + x0 - x) as usize * 4);
        out[b..b + n].copy_from_slice(&px[a..a + n]);
    }
}

/// Memory that the screen server writes into, so that a picture does not travel through a connection.
struct Shared {
    seg: u32,
    at: *mut u8,
    size: usize,
}
impl Shared {
    fn new(d: &X, size: usize) -> Option<Self> {
        unsafe {
            let id = libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600);
            if id < 0 {
                return None;
            }
            let at = libc::shmat(id, std::ptr::null(), 0);
            let seg = d.c.generate_id().ok();
            let ok = at as isize != -1 && seg.is_some_and(|s| d.c.shm_attach(s, id as u32, false).ok().is_some_and(|r| r.check().is_ok()));
            // Goes away by itself when both sides have let go.
            libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
            if !ok {
                if at as isize != -1 {
                    libc::shmdt(at);
                }
                return None;
            }
            Some(Self { seg: seg?, at: at as *mut u8, size })
        }
    }
    fn px(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.at, self.size) }
    }
}
impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(d) = x() {
            let _ = d.c.shm_detach(self.seg);
            let _ = d.c.flush();
        }
        unsafe { libc::shmdt(self.at as *const _) };
    }
}

/// What lies on the picture besides the screen itself: which pointer and where, and the ring around a click
type Drawn = (Option<(u32, i32, i32)>, Option<(i32, i32)>);

/// Copies the same size of the screen again and again.
pub struct Grabber {
    src: (i32, i32),
    out: (i32, i32),
    shared: Option<Shared>,
    cast: Option<Cast>,
    /// The screen as it was the last time, and where
    clean: Vec<u8>,
    at: Option<(i32, i32)>,
    count: u64,
    px: Vec<u8>,
    drawn: Drawn,
    clicked: Option<Instant>,
}
// The shared memory belongs to this alone.
unsafe impl Send for Grabber {}

impl Grabber {
    /// `at` is where it starts, `src` the size on the screen, `out` the size of the pictures.
    pub fn new(at: [i32; 2], src: (u32, u32), out: (u32, u32), pointer: bool) -> R<Self> {
        let n = (src.0 * src.1 * 4) as usize;
        let cast = if wayland() { Some(Cast::start(at, pointer)?) } else { None };
        if let Some(c) = &cast {
            let [x, y, w, h] = c.area;
            if at[0] + src.0 as i32 <= x || at[1] + src.1 as i32 <= y || at[0] >= x + w || at[1] >= y + h {
                return Err("You shared another screen than the one you chose to record. Try again and share the same one.".into());
            }
        }
        let shared = x().filter(|d| cast.is_none() && d.c.shm_query_version().ok().is_some_and(|r| r.reply().is_ok())).and_then(|d| Shared::new(d, n));
        if let Some(d) = x() {
            let _ = d.c.xfixes_query_version(5, 0).map(|r| r.reply());
        }
        Ok(Self { src: (src.0 as i32, src.1 as i32), out: (out.0 as i32, out.1 as i32), shared, cast, clean: vec![0; n], at: None, count: 0, px: vec![0; (out.0 * out.1 * 4) as usize], drawn: (None, None), clicked: None })
    }

    /// Copies the screen, and answers whether it is another picture than before.
    fn look(&mut self, x0: i32, y0: i32) -> bool {
        let moved = self.at.replace((x0, y0)) != Some((x0, y0));
        let (w, h) = self.src;
        if let Some(c) = &self.cast {
            let n = c.count.load(SeqCst);
            if n == self.count && !moved {
                return false;
            }
            self.count = n;
            c.read([x0, y0, w, h], &mut self.clean);
            return true;
        }
        let Some(d) = x() else { return moved };
        let (sw, sh) = d.size;
        let (l, t, r, b) = (x0.max(0), y0.max(0), (x0 + w).min(sw), (y0 + h).min(sh));
        if r <= l || b <= t {
            self.clean.fill(0);
            return moved;
        }
        let (cw, ch) = (r - l, b - t);
        let n = (cw * ch * 4) as usize;
        let slow;
        let got: &[u8] = match &self.shared {
            Some(s) => {
                let done = d.c.shm_get_image(d.root, l as i16, t as i16, cw as u16, ch as u16, !0, ImageFormat::Z_PIXMAP.into(), s.seg, 0).ok().and_then(|r| r.reply().ok());
                if done.is_none_or(|r| r.size as usize != n) {
                    return moved;
                }
                &s.px()[..n]
            }
            None => {
                let Some(i) = d.c.get_image(ImageFormat::Z_PIXMAP, d.root, l as i16, t as i16, cw as u16, ch as u16, !0).ok().and_then(|r| r.reply().ok()).filter(|i| i.data.len() == n) else { return moved };
                slow = i.data;
                &slow
            }
        };
        let whole = (cw, ch) == (w, h);
        if whole && !moved && got == &self.clean[..] {
            return false;
        }
        copy_part(got, [x0 - l, y0 - t], (cw, ch), (w, h), &mut self.clean);
        true
    }

    /// Blue, green, red, unused for each pixel, and whether this is exactly the same picture as the last time.
    pub fn grab(&mut self, x0: i32, y0: i32, pointer: bool, clicks: bool) -> (&[u8], bool) {
        let news = self.look(x0, y0);
        let d = x().filter(|_| self.cast.is_none() && (pointer || clicks));
        let p = d.and_then(|d| d.pointer());
        if clicks && p.as_ref().is_some_and(|p| p.mask.contains(KeyButMask::BUTTON1)) {
            self.clicked = Some(Instant::now());
        }
        // Stays a moment, so that a quick click can be seen too.
        let ring = p.as_ref().filter(|_| self.clicked.is_some_and(|t| t.elapsed().as_millis() < 250)).map(|p| (p.root_x as i32, p.root_y as i32));
        let cursor = d.filter(|_| pointer).and_then(|d| d.c.xfixes_get_cursor_image().ok()?.reply().ok());
        let drawn = (cursor.as_ref().map(|c| (c.cursor_serial, c.x as i32, c.y as i32)), ring);
        if !news && drawn == self.drawn {
            return (&self.px, true);
        }
        self.drawn = drawn;
        let (w, h) = self.out;
        if self.src == self.out {
            self.px.copy_from_slice(&self.clean);
        } else {
            shrink(&self.clean, self.src, &mut self.px, self.out);
        }
        let to = |x: i32, y: i32| ((x - x0) * w / self.src.0, (y - y0) * h / self.src.1);
        if let Some((x, y)) = ring {
            let (x, y) = to(x, y);
            super::draw_ring(&mut self.px, w, h, x, y);
        }
        if let Some(c) = cursor {
            let (cx, cy) = to(c.x as i32, c.y as i32);
            let (cx, cy, cw) = (cx - c.xhot as i32, cy - c.yhot as i32, c.width.max(1) as i32);
            for (i, p) in c.cursor_image.iter().enumerate() {
                let (x, y) = (cx + i as i32 % cw, cy + i as i32 / cw);
                let a = p >> 24;
                if a == 0 || x < 0 || y < 0 || x >= w || y >= h {
                    continue;
                }
                let at = (y * w + x) as usize * 4;
                // The colors are already multiplied by how solid they are.
                for (k, o) in self.px[at..at + 3].iter_mut().enumerate() {
                    *o = ((p >> (8 * k) & 255) + *o as u32 * (255 - a) / 255).min(255) as u8;
                }
            }
        }
        (&self.px, false)
    }
}

/// For screens that are larger than a video can be.
fn shrink(src: &[u8], (sw, sh): (i32, i32), out: &mut [u8], (w, h): (i32, i32)) {
    let (sw, sh, w, h) = (sw as usize, sh as usize, w as usize, h as usize);
    let each = h.div_ceil(4).max(1);
    std::thread::scope(|s| {
        for (n, rows) in out.chunks_mut(each * w * 4).enumerate() {
            s.spawn(move || {
                for (i, row) in rows.chunks_exact_mut(w * 4).enumerate() {
                    let y = (n * each + i) * (sh - 1) * 256 / h;
                    let (a, b) = (&src[(y >> 8) * sw * 4..], &src[((y >> 8) + 1).min(sh - 1) * sw * 4..]);
                    let fy = y & 255;
                    for (x, o) in row.chunks_exact_mut(4).enumerate() {
                        let x = x * (sw - 1) * 256 / w;
                        let (l, fx) = ((x >> 8) * 4, x & 255);
                        for c in 0..3 {
                            let t = a[l + c] as usize * (256 - fx) + a[l + 4 + c] as usize * fx;
                            let u = b[l + c] as usize * (256 - fx) + b[l + 4 + c] as usize * fx;
                            o[c] = ((t * (256 - fy) + u * fy) >> 16) as u8;
                        }
                    }
                }
            });
        }
    });
}

// ---------- MP4 ----------

fn program() -> Command {
    let mut c = Command::new(std::env::var_os("SNIP_FFMPEG").unwrap_or("ffmpeg".into()));
    // Inside an AppImage this points to our own libraries, and `ffmpeg` needs those of the system.
    if std::env::var_os("APPIMAGE").is_some() {
        c.env_remove("LD_LIBRARY_PATH");
    }
    c.args(["-nostdin", "-y", "-v", "error"]);
    c
}
fn no_ffmpeg(_: std::io::Error) -> String {
    "Recording needs the program ffmpeg. Install it with your software center, or with: sudo apt install ffmpeg".into()
}

/// Settings of the best encoder that this `ffmpeg` has. Fedora's has no x264.
static ENCODER: LazyLock<&[&str]> = LazyLock::new(|| {
    let have = program().args(["-encoders"]).output().map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).into_owned());
    if have.contains("libx264 ") { &["-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency"] } else if have.contains("libopenh264 ") { &["-c:v", "libopenh264"] } else { &["-c:v", "h264"] }
});

/// The picture goes straight into `ffmpeg`. Sound is small, so it waits in a file and is joined at the end.
pub struct FfEncoder {
    child: Child,
    pipe: Option<ChildStdin>,
    audio: Option<std::io::BufWriter<std::fs::File>>,
    path: PathBuf,
    fps: u32,
    frames: i64,
}

impl FfEncoder {
    /// Sizes must be even. Times are in units of 100 nanoseconds.
    pub fn new(path: &Path, w: u32, h: u32, fps: u32, audio: bool) -> R<Self> {
        let encoder = *ENCODER;
        let mut c = program();
        // `-nostdin` only stops it from listening to keys. The pictures still come that way.
        c.args(["-f", "rawvideo", "-pix_fmt", "nv12", "-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-colorspace", "bt709", "-color_range", "tv", "-i", "pipe:0"]);
        c.args(encoder).args(["-g", &fps.to_string(), "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv", "-b:v", &super::bitrate(w, h, fps).to_string()]);
        c.args(["-movflags", "+faststart", "-f", "mp4"]).arg(path.with_extension("video.part"));
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(no_ffmpeg)?;
        let audio = if audio { Some(std::io::BufWriter::new(std::fs::File::create(path.with_extension("sound.part")).map_err(|e| e.to_string())?)) } else { None };
        Ok(Self { pipe: child.stdin.take(), child, audio, path: path.into(), fps, frames: 0 })
    }
    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }
    pub fn video(&mut self, nv12: &[u8], time: i64, length: i64) -> R<()> {
        while self.frames * 10_000_000 / (self.fps as i64) < time + length - 1000 {
            let sent = self.pipe.as_mut().map(|p| p.write_all(nv12));
            if !matches!(sent, Some(Ok(()))) {
                return Err(self.why());
            }
            self.frames += 1;
        }
        Ok(())
    }
    /// Left and right, 48 000 times a second.
    pub fn audio(&mut self, pcm: &[i16], _: i64) -> R<()> {
        let b: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.audio.as_mut().map_or(Ok(()), |f| f.write_all(&b)).map_err(|e| e.to_string())
    }
    fn why(&mut self) -> String {
        self.pipe = None;
        let mut t = String::new();
        if let Some(e) = self.child.stderr.as_mut() {
            let _ = e.read_to_string(&mut t);
        }
        let last = t.lines().last().unwrap_or("").chars().take(160).collect::<String>();
        format!("The video could not be written. {last}").trim().into()
    }
    pub fn finish(mut self) -> R<()> {
        drop(self.pipe.take());
        if !self.child.wait().is_ok_and(|s| s.success()) {
            return Err(self.why());
        }
        let (v, a) = (self.path.with_extension("video.part"), self.path.with_extension("sound.part"));
        let Some(mut sound) = self.audio.take() else { return std::fs::rename(&v, &self.path).map_err(|e| e.to_string()) };
        sound.flush().map_err(|e| e.to_string())?;
        drop(sound);
        let done = program().arg("-i").arg(&v).args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"]).arg(&a).args(["-c:v", "copy", "-c:a", "aac", "-b:a", "128k", "-shortest", "-movflags", "+faststart", "-f", "mp4"]).arg(&self.path).status();
        // A silent video is better than none.
        if !done.is_ok_and(|s| s.success()) {
            std::fs::rename(&v, &self.path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
impl Drop for FfEncoder {
    fn drop(&mut self) {
        self.pipe = None;
        let _ = self.child.wait();
        for e in ["video.part", "sound.part"] {
            let _ = std::fs::remove_file(self.path.with_extension(e));
        }
    }
}

/// Reads a video from `from` (100 ns) on, with two `ffmpeg` programs: one for pictures and one for sound.
pub struct Reader {
    video: Option<std::process::ChildStdout>,
    sound: Option<std::process::ChildStdout>,
    children: Vec<Child>,
    first: Option<Sample>,
    size: usize,
    from: i64,
    frame: i64,
    heard: i64,
}

impl Reader {
    pub fn open(path: &Path, w: u32, h: u32, from: i64) -> R<Self> {
        let at = format!("{:.4}", from as f64 / 1e7);
        let run = |args: &[&str]| program().args(["-ss", &at, "-i"]).arg(path).args(args).arg("pipe:1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(no_ffmpeg);
        let mut video = run(&["-an", "-f", "rawvideo", "-pix_fmt", "nv12", "-s", &format!("{w}x{h}"), "-r", "30"])?;
        let mut sound = run(&["-vn", "-f", "s16le", "-ac", "2", "-ar", "48000"])?;
        let mut me = Self { video: video.stdout.take(), sound: sound.stdout.take(), children: vec![video, sound], first: None, size: (w * h * 3 / 2) as usize, from, frame: 0, heard: 0 };
        // Whether there is sound shows when the first of it comes.
        me.first = me.hear();
        Ok(me)
    }
    pub fn has_audio(&self) -> bool {
        self.first.is_some() || self.heard > 0
    }
    /// The next second of sound
    fn hear(&mut self) -> Option<Sample> {
        let mut b = Vec::with_capacity(192_000);
        self.sound.as_mut()?.take(192_000).read_to_end(&mut b).ok()?;
        if b.len() < 4 {
            self.sound = None;
            return None;
        }
        let pcm: Vec<i16> = b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let time = self.from + self.heard * 10_000_000 / 48_000;
        self.heard += pcm.len() as i64 / 2;
        Some(Sample::Audio { time, pcm })
    }
    pub fn next(&mut self) -> R<Option<Sample>> {
        if let Some(s) = self.first.take() {
            return Ok(Some(s));
        }
        // About as far in the sound as in the picture, so that neither program has to wait.
        if self.heard * 30 < self.frame * 48_000 {
            if let Some(s) = self.hear() {
                return Ok(Some(s));
            }
        }
        if let Some(out) = self.video.as_mut() {
            let mut nv12 = vec![0u8; self.size];
            if out.read_exact(&mut nv12).is_ok() {
                let time = self.from + self.frame * 10_000_000 / 30;
                self.frame += 1;
                return Ok(Some(Sample::Video { time, nv12 }));
            }
            self.video = None;
        }
        Ok(self.hear())
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        for c in &mut self.children {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

// ---------- sound ----------

/// The microphone, or what the computer plays, from PulseAudio or PipeWire: small numbers, left and right, 48 000 times a second.
pub struct Ear(Child);
impl Ear {
    pub fn open(mic: bool, mut heard: impl FnMut(&[f32]) + Send + 'static) -> Option<Self> {
        let from = if mic { "@DEFAULT_SOURCE@" } else { "@DEFAULT_MONITOR@" };
        let mut c = Command::new("parec");
        if std::env::var_os("APPIMAGE").is_some() {
            c.env_remove("LD_LIBRARY_PATH");
        }
        let mut child = c.args(["-d", from, "--format=float32le", "--rate=48000", "--channels=2", "--latency-msec=30", "--client-name=Ovisha Snip"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let mut out = child.stdout.take()?;
        // Without such a device it ends at once.
        std::thread::sleep(Duration::from_millis(60));
        if child.try_wait().ok()?.is_some() {
            return None;
        }
        std::thread::spawn(move || {
            let mut b = [0u8; 3840];
            let mut have = 0;
            while let Ok(n @ 1..) = out.read(&mut b[have..]) {
                have += n;
                let whole = have / 8 * 8;
                let s: Vec<f32> = b[..whole].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                heard(&s);
                b.copy_within(whole..have, 0);
                have -= whole;
            }
        });
        Some(Self(child))
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_over_the_edge_is_black_there() {
        let px: Vec<u8> = (0..16u8).flat_map(|i| [i + 1; 4]).collect(); // 4 x 4
        let mut out = vec![9; 9 * 4];
        copy_part(&px, [2, -1], (4, 4), (3, 3), &mut out);
        let one: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(one, [0, 0, 0, 3, 4, 0, 7, 8, 0]);
    }

    #[test]
    fn shrinks_evenly() {
        let src: Vec<u8> = (0..64 * 32).flat_map(|i| [(i % 64 * 4) as u8, 50, 200, 0]).collect();
        let mut out = vec![0; 32 * 16 * 4];
        shrink(&src, (64, 32), &mut out, (32, 16));
        assert!(out.chunks(4).all(|p| p[1] == 50 && p[2] == 200));
        assert!(out[..32 * 4].chunks(4).zip(out[4..32 * 4].chunks(4)).all(|(a, b)| a[0] < b[0]));
    }
}
