//! Development only: enough of the same functions to run and test the app under X11.
use super::WinRect;
use image::RgbaImage;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat, MapState};

pub fn capture(x: i32, y: i32, w: u32, h: u32) -> Result<RgbaImage, String> {
    let (c, n) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let root = c.setup().roots[n].root;
    let img = c.get_image(ImageFormat::Z_PIXMAP, root, x as i16, y as i16, w as u16, h as u16, !0).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
    let mut px = img.data;
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    RgbaImage::from_raw(w, h, px).ok_or_else(|| "bad image".into())
}

pub fn windows() -> Vec<WinRect> {
    let run = || -> Option<Vec<WinRect>> {
        let (c, n) = x11rb::connect(None).ok()?;
        let tree = c.query_tree(c.setup().roots[n].root).ok()?.reply().ok()?;
        let mut v = vec![];
        for w in tree.children.into_iter().rev() {
            let a = c.get_window_attributes(w).ok()?.reply().ok()?;
            let g = c.get_geometry(w).ok()?.reply().ok()?;
            if a.map_state == MapState::VIEWABLE && g.width > 20 && g.height > 20 {
                v.push(WinRect { id: w as i64, x: g.x.into(), y: g.y.into(), w: g.width.into(), h: g.height.into(), title: "window".into() });
            }
        }
        Some(v)
    };
    run().unwrap_or_default()
}

pub fn running_apps() -> Vec<String> {
    vec!["chrome.exe".into(), "notepad.exe".into()]
}
/// Whether the system leaves this window out of every picture of the screen.
pub fn left_out(_: &tauri::WebviewWindow) -> bool {
    false
}

pub fn clip_seq() -> u64 {
    0
}
pub fn clip_sources() -> Vec<String> {
    vec![]
}
pub fn clip_private() -> bool {
    false
}
pub fn watch_clipboard(on_change: impl Fn() + Send + 'static) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        on_change();
    });
}

pub fn place(w: &tauri::WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    let _ = w.set_size(tauri::PhysicalSize::new(width, height));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}

pub fn hollow(_: &tauri::WebviewWindow, _: i32, _: i32, _: i32) {}

pub fn watch_clicks(stop: std::sync::Arc<std::sync::atomic::AtomicBool>, _: Vec<String>, send: impl Fn(super::Click) + 'static) -> Result<(), String> {
    let (c, n) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let root = c.setup().roots[n].root;
    let mut was = false;
    while !stop.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(8));
        let p = c.query_pointer(root).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        let down = u16::from(p.mask) & 0x500 != 0;
        if down && !was {
            let (x, y) = (p.root_x as i32, p.root_y as i32);
            let s = &c.setup().roots[n];
            let w = windows().into_iter().find(|w| w.w > 280 && x >= w.x && x < w.x + w.w && y >= w.y && y < w.y + w.h).map_or([0, 0, s.width_in_pixels as i32, s.height_in_pixels as i32], |w| [w.x.max(0), w.y.max(0), w.x + w.w, w.y + w.h]);
            let img = capture(w[0], w[1], (w[2] - w[0]) as u32, (w[3] - w[1]) as u32)?;
            send(super::Click { img, x: x - w[0], y: y - w[1], screen: (x, y), right: u16::from(p.mask) & 0x400 != 0, at: std::time::Instant::now(), name: "Export".into(), what: super::What::Button });
        }
        was = down;
    }
    Ok(())
}

fn xdo(args: &[&str]) {
    let _ = std::process::Command::new("xdotool").args(args).status();
}
pub fn point_at(x: i32, y: i32) {
    xdo(&["mousemove", &x.to_string(), &y.to_string()]);
}
/// Positive is down.
pub fn wheel(_: i32, _: i32, by: i32) {
    xdo(&["click", "--repeat", &by.abs().to_string(), "--delay", "5", if by > 0 { "5" } else { "4" }]);
}
/// Where the mouse is, and whether its button is down
pub fn mouse() -> Option<(i32, i32, bool)> {
    let (c, n) = x11rb::connect(None).ok()?;
    let p = c.query_pointer(c.setup().roots[n].root).ok()?.reply().ok()?;
    Some((p.root_x as i32, p.root_y as i32, u16::from(p.mask) & 0x100 != 0))
}
/// Only Ctrl with a few letters, to try the screen
pub fn watch_keys(stop: std::sync::Arc<std::sync::atomic::AtomicBool>, send: impl Fn(String) + Send + 'static) {
    let Ok((c, _)) = x11rb::connect(None) else { return };
    let mut was = None;
    while !stop.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(15));
        let Some(k) = c.query_keymap().ok().and_then(|r| r.reply().ok()) else { return };
        let on = |n: usize| k.keys[n / 8] & (1 << (n % 8)) != 0;
        let now = if on(37) { [(54, "C"), (55, "V"), (39, "S"), (52, "Z")].iter().find(|x| on(x.0)).map(|x| x.1) } else { None };
        if let (Some(l), true) = (now, now != was) {
            send(format!("Ctrl + {l}"));
        }
        was = now;
    }
}
pub fn front() -> i64 {
    0
}
pub fn paste(_: i64) {
    std::thread::sleep(std::time::Duration::from_millis(160));
    xdo(&["key", "ctrl+v"]);
}

pub fn open_url(url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open").arg(url).spawn().map(|_| ()).map_err(|_| "The browser could not be opened".into())
}

/// Windows cuts the window to this shape. Here the transparent corners are left as they are.
pub fn round(_: &tauri::WebviewWindow, _: i32, _: i32, _: i32) {}
