//! Linux. Everything here speaks X11, which Wayland desktops also understand for our own windows.
//! What Wayland does not allow that way, pictures of the screen, is asked from the desktop in `linux_portal.rs`.
use super::{Click, What, WinRect};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub(super) struct X {
    pub c: RustConnection,
    pub root: Window,
    pub size: (i32, i32),
    names: Mutex<HashMap<&'static str, Atom>>,
}

impl X {
    pub fn open() -> Result<Self, String> {
        let (c, n) = x11rb::connect(None).map_err(|_| "The screen could not be reached. Ovisha Snip needs X11 or XWayland.")?;
        let s = &c.setup().roots[n];
        let (root, size) = (s.root, (s.width_in_pixels as i32, s.height_in_pixels as i32));
        Ok(Self { c, root, size, names: Mutex::default() })
    }
    fn atom(&self, name: &'static str) -> Atom {
        *self.names.lock().unwrap().entry(name).or_insert_with(|| self.c.intern_atom(false, name.as_bytes()).ok().and_then(|r| r.reply().ok()).map_or(0, |r| r.atom))
    }
    fn numbers(&self, w: Window, name: &'static str) -> Vec<u32> {
        let r = self.c.get_property(false, w, self.atom(name), AtomEnum::ANY, 0, 4096).ok().and_then(|r| r.reply().ok());
        r.and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }
    fn text(&self, w: Window, name: &'static str) -> String {
        let r = self.c.get_property(false, w, self.atom(name), AtomEnum::ANY, 0, 1024).ok().and_then(|r| r.reply().ok());
        r.map(|r| String::from_utf8_lossy(&r.value).into_owned()).unwrap_or_default()
    }
    fn active(&self) -> Option<Window> {
        self.numbers(self.root, "_NET_ACTIVE_WINDOW").first().copied().filter(|w| *w != 0)
    }
    /// The visible frame of a window: with its title bar, without its shadow.
    fn frame(&self, w: Window) -> Option<[i32; 4]> {
        let g = self.c.get_geometry(w).ok()?.reply().ok()?;
        let p = self.c.translate_coordinates(w, self.root, 0, 0).ok()?.reply().ok()?;
        let (mut x, mut y, mut ww, mut h) = (p.dst_x as i32, p.dst_y as i32, g.width as i32, g.height as i32);
        if let [l, r, t, b] = self.numbers(w, "_GTK_FRAME_EXTENTS")[..] {
            (x, y, ww, h) = (x + l as i32, y + t as i32, ww - (l + r) as i32, h - (t + b) as i32);
        } else if let [l, r, t, b] = self.numbers(w, "_NET_FRAME_EXTENTS")[..] {
            (x, y, ww, h) = (x - l as i32, y - t as i32, ww + (l + r) as i32, h + (t + b) as i32);
        }
        Some([x, y, ww, h])
    }
    fn program(&self, w: Window) -> Option<String> {
        let pid = *self.numbers(w, "_NET_WM_PID").first()?;
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        // Programs in a sandbox hide their file, but not their name.
        exe.or_else(|| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()).map(|n| n.trim().trim_end_matches(" (deleted)").to_lowercase())
    }
    /// Normal windows that can be seen, front-most first.
    fn tops(&self) -> Vec<Window> {
        let mut all = self.numbers(self.root, "_NET_CLIENT_LIST_STACKING");
        all.reverse();
        let here = self.numbers(self.root, "_NET_CURRENT_DESKTOP").first().copied();
        let (hidden, skip) = (self.atom("_NET_WM_STATE_HIDDEN"), self.atom("_NET_WM_STATE_SKIP_TASKBAR"));
        let (desk, dock) = (self.atom("_NET_WM_WINDOW_TYPE_DESKTOP"), self.atom("_NET_WM_WINDOW_TYPE_DOCK"));
        all.retain(|&w| {
            let state = self.numbers(w, "_NET_WM_STATE");
            let on = self.numbers(w, "_NET_WM_DESKTOP").first().copied();
            let kind = self.numbers(w, "_NET_WM_WINDOW_TYPE");
            let ours = self.numbers(w, "_NET_WM_PID").first() == Some(&std::process::id());
            !state.contains(&hidden) && !(ours && state.contains(&skip)) && !kind.contains(&desk) && !kind.contains(&dock) && (on.is_none() || on == Some(u32::MAX) || here.is_none() || on == here)
        });
        all
    }
    pub fn pointer(&self) -> Option<QueryPointerReply> {
        self.c.query_pointer(self.root).ok()?.reply().ok()
    }
    fn sync(&self) {
        let _ = self.c.sync();
    }
}

static X: LazyLock<Option<X>> = LazyLock::new(|| X::open().ok());
pub(super) fn x() -> Option<&'static X> {
    X.as_ref()
}

/// The desktop is Wayland. Then other programs, the mouse and the keys are out of reach.
pub fn wayland() -> bool {
    static W: LazyLock<bool> = LazyLock::new(|| std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") || std::env::var_os("WAYLAND_DISPLAY").is_some());
    *W
}
fn gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("GNOME"))
}

/// Before anything else. Wayland does not let a program place its own windows, and ours have to be in exact places.
pub fn early() {
    if wayland() && std::env::var_os("DISPLAY").is_some() && std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11");
    }
}

// ---------- the screen ----------

pub fn capture(x: i32, y: i32, w: u32, h: u32) -> Result<RgbaImage, String> {
    if wayland() {
        let img = super::linux_portal::desktop()?;
        return super::linux_portal::part(&img, [x, y, w as i32, h as i32]).ok_or_else(|| "That part of the screen is gone".into());
    }
    let d = x11_or()?;
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    // Windows can reach over the edge of the screen. X11 refuses to copy what is not there.
    let (x0, y0, x1, y1) = (x.max(0), y.max(0), (x + w as i32).min(d.size.0), (y + h as i32).min(d.size.1));
    if x1 <= x0 || y1 <= y0 {
        return Ok(out);
    }
    let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let img = d.c.get_image(ImageFormat::Z_PIXMAP, d.root, x0 as i16, y0 as i16, cw as u16, ch as u16, !0).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
    if img.data.len() != cw * ch * 4 {
        return Err("This screen uses a color mode that is not supported. Set it to 24-bit color.".into());
    }
    let (ox, oy, w) = ((x0 - x) as usize, (y0 - y) as usize, w as usize);
    for (row, to) in img.data.chunks_exact(cw * 4).zip(out.chunks_exact_mut(w * 4).skip(oy)) {
        for (p, o) in row.chunks_exact(4).zip(to[ox * 4..].chunks_exact_mut(4)) {
            o.copy_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    Ok(out)
}
fn x11_or() -> Result<&'static X, String> {
    x().ok_or_else(|| "The screen could not be reached. Ovisha Snip needs X11 or XWayland.".into())
}

/// All screens at the same moment, in the order of `areas`. They can be larger than asked when the desktop is enlarged.
pub fn freeze(areas: &[[i32; 4]]) -> Result<Vec<RgbaImage>, String> {
    if !wayland() {
        return areas.iter().map(|a| capture(a[0], a[1], a[2] as u32, a[3] as u32)).collect();
    }
    let all = super::linux_portal::desktop()?;
    areas.iter().map(|a| super::linux_portal::sharp(&all, *a).ok_or_else(|| "The desktop gave a picture without this screen".into())).collect()
}

pub fn windows() -> Vec<WinRect> {
    // On Wayland only the few windows that use X11 would be known, which is worse than none.
    let Some(d) = x().filter(|_| !wayland()) else { return vec![] };
    let named = |w| {
        let t = d.text(w, "_NET_WM_NAME");
        if t.is_empty() { d.text(w, "WM_NAME") } else { t }
    };
    d.tops().into_iter().filter_map(|w| d.frame(w).filter(|r| r[2] > 20 && r[3] > 20).map(|[x, y, ww, h]| WinRect { id: w as i64, x, y, w: ww, h, title: named(w) })).collect()
}

/// Where a window is now. `None` when it was closed, `Some(None)` while it is minimised.
pub fn window_at(id: i64) -> Option<Option<(i32, i32)>> {
    let d = x()?;
    let a = d.c.get_window_attributes(id as Window).ok()?.reply().ok()?;
    if a.map_state != MapState::VIEWABLE {
        return Some(None);
    }
    Some(d.frame(id as Window).map(|r| (r[0], r[1])))
}

pub fn to_front(id: i64) {
    let Some(d) = x().filter(|_| id > 0) else { return };
    let e = ClientMessageEvent::new(32, id as Window, d.atom("_NET_ACTIVE_WINDOW"), [2, 0, 0, 0, 0]);
    let _ = d.c.send_event(false, d.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, e);
    d.sync();
}

pub fn running_apps() -> Vec<String> {
    let Some(d) = x() else { return vec![] };
    let mut v: Vec<String> = d.tops().into_iter().filter(|w| d.numbers(*w, "_NET_WM_PID").first() != Some(&std::process::id())).filter_map(|w| d.program(w)).collect();
    v.sort();
    v.dedup();
    v
}

// ---------- clipboard ----------

static SEQ: AtomicU64 = AtomicU64::new(0);
static PRIVATE: AtomicBool = AtomicBool::new(false);

pub fn clip_seq() -> u64 {
    SEQ.load(SeqCst)
}
pub fn clip_sources() -> Vec<String> {
    x().and_then(|d| d.program(d.active()?)).into_iter().collect()
}
/// Password managers mark what they copy.
pub fn clip_private() -> bool {
    PRIVATE.load(SeqCst)
}

/// Calls `on_change` on its own thread after each clipboard change.
pub fn watch_clipboard(on_change: impl Fn() + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    let t = tx.clone();
    std::thread::spawn(move || {
        if let Err(e) = follow_clipboard(t) {
            eprintln!("clipboard: {e}");
        }
    });
    // Some Wayland desktops tell X11 programs about a copy only while one of them is in front. There it is looked at now and then.
    if wayland() && !gnome() {
        std::thread::spawn(move || while tx.send(()).is_ok() { std::thread::sleep(Duration::from_millis(1500)) });
    }
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            // Programs often change the clipboard several times for one copy.
            while rx.recv_timeout(Duration::from_millis(60)).is_ok() {}
            on_change();
        }
    });
}

fn follow_clipboard(tx: std::sync::mpsc::Sender<()>) -> Result<(), Box<dyn std::error::Error>> {
    let d = X::open()?;
    let win = d.c.generate_id()?;
    d.c.create_window(0, win, d.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?;
    d.c.xfixes_query_version(5, 0)?.reply()?;
    d.c.xfixes_select_selection_input(win, d.atom("CLIPBOARD"), SelectionEventMask::SET_SELECTION_OWNER)?;
    d.c.flush()?;
    loop {
        if let Event::XfixesSelectionNotify(e) = d.c.wait_for_event()? {
            PRIVATE.store(e.owner != 0 && marked_private(&d, win), SeqCst);
            SEQ.fetch_add(1, SeqCst);
            tx.send(())?;
        }
    }
}

fn marked_private(d: &X, win: Window) -> bool {
    let (to, kinds) = (d.atom("OVISHA_SNIP"), d.atom("TARGETS"));
    let _ = d.c.convert_selection(win, d.atom("CLIPBOARD"), kinds, to, x11rb::CURRENT_TIME);
    let _ = d.c.flush();
    let end = Instant::now() + Duration::from_millis(400);
    while Instant::now() < end {
        match d.c.poll_for_event() {
            Ok(Some(Event::SelectionNotify(e))) => return e.property != 0 && d.numbers(win, "OVISHA_SNIP").contains(&d.atom("x-kde-passwordManagerHint")),
            Ok(Some(_)) => {}
            Ok(None) => std::thread::sleep(Duration::from_millis(3)),
            Err(_) => return false,
        }
    }
    false
}

// ---------- our own windows ----------

pub fn place(w: &tauri::WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    let _ = w.set_size(tauri::PhysicalSize::new(width, height));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}

/// X11 has no way to keep a window out of a picture of the screen.
pub fn left_out(_: &tauri::WebviewWindow) -> bool {
    false
}

/// Cuts the place where a window takes clicks to a rounded rectangle, a circle when `corner` is the full size.
/// What is outside is see-through already.
pub fn round(w: &tauri::WebviewWindow, width: i32, height: i32, corner: i32) {
    use gtk::prelude::*;
    let (w, r) = (w.clone(), corner / 2);
    let h = w.clone();
    let _ = w.run_on_main_thread(move || {
        let Ok(win) = h.gtk_window() else { return };
        let k = win.scale_factor().max(1);
        let bands: Vec<gtk::cairo::RectangleInt> = (0..height)
            .step_by(k as usize)
            .map(|y| {
                let into = (r - y).max(y - (height - 1 - r)).max(0);
                let cut = r - ((r * r - into * into).max(0) as f64).sqrt() as i32;
                gtk::cairo::RectangleInt::new(cut / k, y / k, (width - 2 * cut) / k, 1)
            })
            .collect();
        win.input_shape_combine_region(Some(&gtk::cairo::Region::create_rectangles(&bands)));
    });
}

// ---------- acting for the person ----------

pub fn point_at(x0: i32, y0: i32) {
    if let Some(d) = x() {
        let _ = d.c.warp_pointer(x11rb::NONE, d.root, 0, 0, 0, 0, x0 as i16, y0 as i16);
        d.sync();
    }
}
/// Scrolling for the person
pub fn may_scroll() -> Result<(), String> {
    if wayland() { Err(NOT_ON_WAYLAND.into()) } else { Ok(()) }
}
/// Turns the wheel. Positive is down.
pub fn wheel(x0: i32, y0: i32, by: i32) {
    point_at(x0, y0);
    let Some(d) = x() else { return };
    let button = if by > 0 { 5 } else { 4 };
    for _ in 0..by.abs() {
        for kind in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
            let _ = d.c.xtest_fake_input(kind, button, 0, d.root, 0, 0, 0);
        }
        d.sync();
        std::thread::sleep(Duration::from_millis(6));
    }
}
/// Where the mouse is, and whether its button is down
pub fn mouse() -> Option<(i32, i32, bool)> {
    let p = x().filter(|_| !wayland())?.pointer()?;
    Some((p.root_x as i32, p.root_y as i32, p.mask.contains(KeyButMask::BUTTON1)))
}

/// The window that has the keyboard
pub fn front() -> i64 {
    x().and_then(|d| d.active()).map_or(0, |w| w as i64)
}

/// Ctrl + V in this window.
pub fn paste(to: i64) {
    let Some(d) = x() else { return };
    for _ in 0..12 {
        if to == 0 || front() == to {
            break;
        }
        to_front(to);
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(90));
    let code = |sym| keys(d).iter().find(|k| k.1 == sym).map(|k| k.0);
    let (Some(ctrl), Some(v)) = (code(0xffe3), code(0x76)) else { return };
    let tap = |key: u8, down: bool| drop(d.c.xtest_fake_input(if down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT }, key, 0, d.root, 0, 0, 0));
    // Keys of the shortcut that are still held are let go first: Shift, Alt and Super.
    if let Some(held) = d.c.query_keymap().ok().and_then(|r| r.reply().ok()) {
        for (key, sym) in keys(d) {
            if [0xffe1, 0xffe2, 0xffe9, 0xffea, 0xffeb].contains(&sym) && held.keys[key as usize / 8] & (1 << (key % 8)) != 0 {
                tap(key, false);
            }
        }
    }
    for (key, down) in [(ctrl, true), (v, true), (v, false), (ctrl, false)] {
        tap(key, down);
    }
    d.sync();
}

/// Number of each key on the keyboard, with what it types without Shift
fn keys(d: &X) -> Vec<(u8, u32)> {
    let (from, to) = (d.c.setup().min_keycode, d.c.setup().max_keycode);
    let Some(m) = d.c.get_keyboard_mapping(from, to - from + 1).ok().and_then(|r| r.reply().ok()) else { return vec![] };
    m.keysyms.chunks(m.keysyms_per_keycode.max(1) as usize).enumerate().map(|(i, s)| (from + i as u8, s[0])).collect()
}

/// The same numbers that Windows gives to keys
fn windows_key(sym: u32) -> Option<u16> {
    Some(match sym {
        0x30..=0x39 => sym as u16,
        0x61..=0x7a => sym as u16 - 0x20,
        0xffbe..=0xffc9 => (sym - 0xffbe) as u16 + 0x70,
        0xff08 => 0x08,
        0xff09 => 0x09,
        0xff0d | 0xff8d => 0x0D,
        0xff1b => 0x1B,
        0x20 => 0x20,
        0xff55 => 0x21,
        0xff56 => 0x22,
        0xff57 => 0x23,
        0xff50 => 0x24,
        0xff51 => 0x25,
        0xff52 => 0x26,
        0xff53 => 0x27,
        0xff54 => 0x28,
        0xff61 => 0x2C,
        0xffff => 0x2E,
        0x2b | 0x3d => 0xBB,
        0x2d => 0xBD,
        _ => return None,
    })
}

/// A connection that hears about every press, wherever it happens.
fn listen(what: XIEventMask) -> Result<X, String> {
    let e = |e: &dyn std::fmt::Display| format!("This desktop does not allow it ({e})");
    let d = X::open()?;
    d.c.xinput_xi_query_version(2, 2).map_err(|x| e(&x))?.reply().map_err(|x| e(&x))?;
    d.c.xinput_xi_select_events(d.root, &[xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![what] }]).map_err(|x| e(&x))?.check().map_err(|x| e(&x))?;
    Ok(d)
}

pub const NOT_ON_WAYLAND: &str = "Your desktop (Wayland) does not let programs do this. Sign in with “Xorg” or “X11” to use it.";

/// Calls `send` for every click, until `stop`. Blocks, so it needs its own thread.
pub fn watch_clicks(stop: Arc<AtomicBool>, blocked: Vec<String>, send: impl Fn(Click) + 'static) -> Result<(), String> {
    if wayland() {
        return Err(NOT_ON_WAYLAND.into());
    }
    let d = listen(XIEventMask::RAW_BUTTON_PRESS)?;
    while !stop.load(SeqCst) {
        let Some(e) = d.c.poll_for_event().map_err(|e| e.to_string())? else {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        };
        let Event::XinputRawButtonPress(e) = e else { continue };
        if e.detail != 1 && e.detail != 3 {
            continue;
        }
        let Some(p) = d.pointer().map(|p| (p.root_x as i32, p.root_y as i32)) else { continue };
        let under = d.tops().into_iter().filter_map(|w| d.frame(w).map(|r| (w, r))).find(|(_, r)| p.0 >= r[0] && p.1 >= r[1] && p.0 < r[0] + r[2] && p.1 < r[1] + r[3]);
        if under.and_then(|(w, _)| d.program(w)).is_some_and(|x| blocked.iter().any(|b| b.eq_ignore_ascii_case(&x))) {
            continue;
        }
        let all = [0, 0, d.size.0, d.size.1];
        let [x0, y0, x1, y1] = super::picture_area(under.map_or(all, |(_, r)| [r[0], r[1], r[0] + r[2], r[1] + r[3]]), None, all);
        let img = capture(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)?;
        send(Click { img, x: p.0 - x0, y: p.1 - y0, screen: p, right: e.detail == 3, at: Instant::now(), name: String::new(), what: What::Other });
    }
    Ok(())
}

/// Calls `send` with shortcuts such as `Ctrl + C`. Ordinary typing is never looked at.
pub fn watch_keys(stop: Arc<AtomicBool>, send: impl Fn(String) + Send + 'static) {
    if wayland() {
        return;
    }
    let Ok(d) = listen(XIEventMask::RAW_KEY_PRESS) else { return };
    let names: HashMap<u8, u32> = keys(&d).into_iter().collect();
    while !stop.load(SeqCst) {
        let Ok(e) = d.c.poll_for_event() else { return };
        let Some(Event::XinputRawKeyPress(e)) = e else {
            if e.is_none() {
                std::thread::sleep(Duration::from_millis(8));
            }
            continue;
        };
        let Some(mask) = d.pointer().map(|p| p.mask) else { continue };
        let on = |m| mask.contains(m);
        // The right Alt key types letters in many languages.
        if on(KeyButMask::MOD5) {
            continue;
        }
        if let Some(t) = names.get(&(e.detail as u8)).and_then(|s| windows_key(*s)).and_then(|k| super::key_words(k, on(KeyButMask::CONTROL), on(KeyButMask::MOD1), on(KeyButMask::SHIFT), on(KeyButMask::MOD4))) {
            send(t);
        }
    }
}

/// The web view has the camera switched off until it is asked for.
pub fn allow_camera(w: &tauri::Webview) {
    let _ = w.with_webview(|v| {
        use webkit2gtk::{SettingsExt, WebViewExt};
        if let Some(s) = WebViewExt::settings(&v.inner()) {
            s.set_enable_media_stream(true);
            s.set_enable_webrtc(true);
            #[cfg(debug_assertions)]
            s.set_enable_mock_capture_devices(std::env::var_os("SNIP_MOCK_CAMERA").is_some());
        }
    });
}

pub fn open_url(url: &str) -> Result<(), String> {
    let mut c = std::process::Command::new("xdg-open");
    // Inside an AppImage these point to our own files, which would confuse the browser.
    if std::env::var_os("APPIMAGE").is_some() {
        for v in ["LD_LIBRARY_PATH", "GTK_PATH", "GIO_MODULE_DIR", "GDK_PIXBUF_MODULE_FILE", "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0", "GDK_BACKEND"] {
            c.env_remove(v);
        }
    }
    c.arg(url).spawn().map(|_| ()).map_err(|_| "The browser could not be opened".into())
}

// ---------- shortcuts on Wayland ----------

const LIST: &str = "org.gnome.settings-daemon.plugins.media-keys";
const PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";

/// What to do where neither this app nor GNOME can listen for the shortcuts
pub fn keys_note() -> &'static str {
    if wayland() && !gnome() { "Your desktop (Wayland) does not let programs listen for shortcuts. In its own keyboard settings, add a shortcut that runs the command “ovisha-snip --do area”. Instead of area it can also be full, record, panel, text or steps." } else { "" }
}

/// Wayland has no shortcuts for programs, but GNOME can start one. So ours become shortcuts of GNOME, each of which
/// runs `ovisha-snip --do <action>`. Answers whether that was possible.
pub fn desktop_shortcuts(want: &[(&str, String)]) -> bool {
    if !wayland() || !gnome() {
        return false;
    }
    let get = |a: &[&str]| std::process::Command::new("gsettings").args(a).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let Some(now) = get(&["get", LIST, "custom-keybindings"]) else { return false };
    let Some(exe) = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).or_else(|| std::env::current_exe().ok()) else { return false };
    let mut paths: Vec<String> = now.split('\'').filter(|p| p.starts_with('/') && !p.contains("/ovisha-snip-")).map(String::from).collect();
    for (action, key) in want {
        let path = format!("{PATH}ovisha-snip-{action}/");
        let at = format!("{LIST}.custom-keybinding:{path}");
        for (k, v) in [("name", format!("Ovisha Snip: {action}")), ("command", format!("\"{}\" --do {action}", exe.display())), ("binding", gnome_key(key))] {
            if get(&["set", &at, k, &v]).is_none() {
                return false;
            }
        }
        paths.push(path);
    }
    let list = if paths.is_empty() { "@as []".to_string() } else { format!("[{}]", paths.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", ")) };
    get(&["set", LIST, "custom-keybindings", &list]).is_some()
}

/// `Alt+Shift+S` as GNOME writes it: `<Alt><Shift>s`
fn gnome_key(k: &str) -> String {
    k.split('+').map(|p| match p {
        "Ctrl" | "Alt" | "Shift" | "Super" => format!("<{p}>"),
        "PrintScreen" => "Print".into(),
        "Space" => "space".into(),
        p if p.len() == 1 => p.to_lowercase(),
        p => p.into(),
    }).collect()
}

#[cfg(test)]
mod tests {
    //! They use the real screen: `xvfb-run -a cargo test`.
    use super::*;

    #[test]
    fn captures_the_exact_screen_pixels() {
        let Some(d) = x().filter(|_| !wayland()) else { return println!("no screen here") };
        let win = d.c.generate_id().unwrap();
        d.c.create_window(0, win, d.root, 40, 50, 60, 40, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().background_pixel(0x3366CC).override_redirect(1)).unwrap();
        d.c.map_window(win).unwrap();
        d.sync();
        std::thread::sleep(Duration::from_millis(200));
        let img = capture(39, 49, 62, 42).unwrap();
        assert_eq!((img.get_pixel(1, 1).0, img.get_pixel(60, 40).0), ([0x33, 0x66, 0xCC, 255], [0x33, 0x66, 0xCC, 255]));
        assert_ne!(img.get_pixel(0, 0).0, [0x33, 0x66, 0xCC, 255]);
        // Over the edge is black, and never an error.
        let over = capture(-10, -10, 20, 20).unwrap();
        assert_eq!((over.dimensions(), over.get_pixel(3, 3).0), ((20, 20), [0, 0, 0, 255]));
        // A recording sees the same, and knows when nothing changed.
        let mut g = super::super::Grabber::new([40, 50], (60, 40), (60, 40), false).unwrap();
        let px = g.grab(40, 50, false, false).0.to_vec();
        assert_eq!(px[..3], [0xCC, 0x66, 0x33]);
        assert!(g.grab(40, 50, false, false).1);
        assert!(!g.grab(20, 50, false, false).1);
        d.c.destroy_window(win).unwrap();
        d.sync();
    }

    #[test]
    fn notices_copies_and_respects_private_ones() {
        if x().is_none() || wayland() {
            return println!("no screen here");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        watch_clipboard(move || drop(tx.send(())));
        std::thread::sleep(Duration::from_millis(300));
        let before = clip_seq();
        let mut c = arboard::Clipboard::new().unwrap();
        c.set_text("नमस्कार").unwrap();
        rx.recv_timeout(Duration::from_secs(3)).expect("copy is noticed");
        assert!(clip_seq() > before && !clip_private());
        assert_eq!(c.get_text().unwrap(), "नमस्कार");

        // What password managers do.
        let d = X::open().unwrap();
        let win = d.c.generate_id().unwrap();
        d.c.create_window(0, win, d.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new()).unwrap();
        d.c.set_selection_owner(win, d.atom("CLIPBOARD"), x11rb::CURRENT_TIME).unwrap();
        d.c.flush().unwrap();
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end && !clip_private() {
            if let Ok(Some(Event::SelectionRequest(r))) = d.c.poll_for_event() {
                d.c.change_property32(PropMode::REPLACE, r.requestor, r.property, AtomEnum::ATOM, &[d.atom("UTF8_STRING"), d.atom("x-kde-passwordManagerHint")]).unwrap();
                let e = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: r.time, requestor: r.requestor, selection: r.selection, target: r.target, property: r.property };
                d.c.send_event(false, r.requestor, EventMask::NO_EVENT, e).unwrap();
                d.c.flush().unwrap();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(clip_private());
    }

    #[test]
    fn shortcuts_as_gnome_writes_them() {
        assert_eq!(gnome_key("Alt+Shift+S"), "<Alt><Shift>s");
        assert_eq!(gnome_key("PrintScreen"), "Print");
        assert_eq!(gnome_key("Ctrl+F5"), "<Ctrl>F5");
    }
}
