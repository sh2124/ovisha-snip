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
pub fn read_text(_: &RgbaImage) -> Result<String, String> {
    Ok("Text from the screen".into())
}

pub fn place(w: &tauri::WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    let _ = w.set_size(tauri::PhysicalSize::new(width, height));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}

pub fn hollow(_: &tauri::WebviewWindow, _: i32, _: i32, _: i32) {}
