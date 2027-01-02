//! Everything that talks directly to the operating system.
//! Each system has the same functions: `windows.rs`, `mac.rs` and `linux.rs`, with their video in a file next to it.
//! Places and sizes are always in pixels of the whole desktop.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "linux")]
mod linux_video;
#[cfg(target_os = "linux")]
pub use linux_video::{Ear, FfEncoder as Encoder, Grabber, Reader};
#[cfg(target_os = "linux")]
mod linux_portal;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(target_os = "macos")]
mod mac_video;
#[cfg(target_os = "macos")]
pub use mac_video::{AvEncoder as Encoder, Ear, Grabber, Reader};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
#[cfg(windows)]
mod windows_dup;
#[cfg(windows)]
mod windows_video;
#[cfg(windows)]
pub use windows_video::{to_front, window_at, Grabber, Reader, Sample};
#[cfg(all(windows, test))]
pub use windows_video::trim;
#[cfg(all(windows, not(debug_assertions)))]
pub use windows_video::MfEncoder as Encoder;
/// Test builds can run under Wine, which cannot write MP4 files itself. `SNIP_FFMPEG` then names a program that can.
#[cfg(all(windows, debug_assertions))]
mod test_video;
#[cfg(all(windows, debug_assertions))]
pub enum Encoder {
    Real(windows_video::MfEncoder),
    Test(test_video::FfEncoder),
}
#[cfg(all(windows, debug_assertions))]
impl Encoder {
    pub fn new(path: &std::path::Path, w: u32, h: u32, fps: u32, audio: bool) -> Result<Self, String> {
        match std::env::var_os("SNIP_FFMPEG") {
            Some(_) => test_video::FfEncoder::new(path, w, h, fps, audio).map(Self::Test),
            None => windows_video::MfEncoder::new(path, w, h, fps, audio).map(Self::Real),
        }
    }
    pub fn has_audio(&self) -> bool {
        match self {
            Self::Real(e) => e.has_audio(),
            Self::Test(e) => e.has_audio(),
        }
    }
    pub fn video(&mut self, nv12: &[u8], time: i64, length: i64) -> Result<(), String> {
        match self {
            Self::Real(e) => e.video(nv12, time, length),
            Self::Test(e) => e.video(nv12, time, length),
        }
    }
    pub fn audio(&mut self, pcm: &[i16], time: i64) -> Result<(), String> {
        match self {
            Self::Real(e) => e.audio(pcm, time),
            Self::Test(e) => e.audio(pcm, time),
        }
    }
    pub fn finish(self) -> Result<(), String> {
        match self {
            Self::Real(e) => e.finish(),
            Self::Test(e) => e.finish(),
        }
    }
}

/// A picture or a piece of sound from a video. Times are in 100 ns from the start of the file.
#[cfg(not(windows))]
pub enum Sample {
    /// NV12, exactly the size of the recording
    Video { time: i64, nv12: Vec<u8> },
    /// Left and right, 48 000 times a second
    Audio { time: i64, pcm: Vec<i16> },
}

/// Writes the part from `a` to `b` (100 ns) as a new file.
#[cfg(all(test, not(windows)))]
pub fn trim(from: &std::path::Path, to: &std::path::Path, w: u32, h: u32, fps: u32, a: i64, b: i64) -> Result<(), String> {
    let part = crate::edit::Part { id: 1, from: a / 10_000, to: b / 10_000, speed: 1.0, blur: vec![] };
    crate::edit::render(&[part], |_| Ok(crate::edit::Source { path: from.into(), w, h }), to, (w, h), fps, &Default::default(), |_| {})
}

use tauri::{PhysicalPosition, PhysicalSize};

/// One screen. The same as in Tauri, except on a Mac, where Tauri's screens can overlap when one is sharper than another.
#[derive(Clone, Debug)]
pub struct Monitor {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    work: Area,
    scale: f64,
}
/// The part of a screen without the taskbar, the Dock or the menu bar
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub position: PhysicalPosition<i32>,
    pub size: PhysicalSize<u32>,
}
impl Monitor {
    pub fn position(&self) -> &PhysicalPosition<i32> {
        &self.position
    }
    pub fn size(&self) -> &PhysicalSize<u32> {
        &self.size
    }
    pub fn work_area(&self) -> &Area {
        &self.work
    }
    pub fn scale_factor(&self) -> f64 {
        self.scale
    }
    fn has(&self, x: f64, y: f64) -> bool {
        let (p, z) = (self.position, self.size);
        x >= p.x as f64 && y >= p.y as f64 && x < (p.x + z.width as i32) as f64 && y < (p.y + z.height as i32) as f64
    }
}

#[cfg(not(target_os = "macos"))]
pub fn monitors(app: &tauri::AppHandle) -> Vec<Monitor> {
    app.available_monitors().unwrap_or_default().iter().map(same_monitor).collect()
}
#[cfg(not(target_os = "macos"))]
fn same_monitor(m: &tauri::Monitor) -> Monitor {
    let w = m.work_area();
    Monitor { position: *m.position(), size: *m.size(), work: Area { position: w.position, size: w.size }, scale: m.scale_factor() }
}
#[cfg(not(target_os = "macos"))]
pub fn primary_monitor(app: &tauri::AppHandle) -> Option<Monitor> {
    app.primary_monitor().ok().flatten().as_ref().map(same_monitor)
}
#[cfg(not(target_os = "macos"))]
pub fn cursor_position(app: &tauri::AppHandle) -> Option<(f64, f64)> {
    app.cursor_position().ok().map(|p| (p.x, p.y))
}
pub fn monitor_at(app: &tauri::AppHandle, x: f64, y: f64) -> Option<Monitor> {
    monitors(app).into_iter().find(|m| m.has(x, y))
}

/// Left, top, width and height of one of our own windows.
#[cfg(not(target_os = "macos"))]
pub fn rect_of(w: &tauri::WebviewWindow) -> Option<[i32; 4]> {
    let (p, z) = (w.outer_position().ok()?, w.outer_size().ok()?);
    Some([p.x, p.y, z.width as i32, z.height as i32])
}
#[cfg(not(target_os = "macos"))]
pub fn move_to(w: &tauri::WebviewWindow, x: i32, y: i32) {
    let _ = w.set_position(PhysicalPosition::new(x, y));
}
/// Moves and resizes a window that keeps its own style.
#[cfg(not(target_os = "macos"))]
pub fn set_rect(w: &tauri::WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    // Twice, because moving to a monitor with another scale also changes the size.
    for _ in 0..2 {
        move_to(w, x, y);
        let _ = w.set_size(PhysicalSize::new(width, height));
    }
}
/// Puts a window above the other ones that stay on top.
#[cfg(not(target_os = "macos"))]
pub fn raise(w: &tauri::WebviewWindow) {
    let _ = w.set_always_on_top(false);
    let _ = w.set_always_on_top(true);
}

/// Pictures of all screens, in the order of `areas`. One at a time, except where the system gives them together.
#[cfg(windows)]
pub fn freeze(areas: &[[i32; 4]]) -> Result<Vec<image::RgbaImage>, String> {
    areas.iter().map(|a| capture(a[0], a[1], a[2] as u32, a[3] as u32)).collect()
}
#[cfg(not(target_os = "linux"))]
pub fn early() {}
/// Only some Linux desktops need help with this.
#[cfg(not(target_os = "linux"))]
pub fn desktop_shortcuts(_: &[(&str, String)]) -> bool {
    false
}
/// A Mac does not go back to the last program by itself when our windows go away.
#[cfg(not(target_os = "macos"))]
pub fn remember_front(_: &tauri::AppHandle) {}
#[cfg(not(target_os = "macos"))]
pub fn give_back(_: &tauri::AppHandle) {}
#[cfg(not(target_os = "linux"))]
pub fn keys_note() -> &'static str {
    ""
}
/// Elsewhere the web view has a camera from the start.
#[cfg(not(target_os = "linux"))]
pub fn allow_camera(_: &tauri::Webview) {}
#[cfg(not(target_os = "macos"))]
pub fn in_dock(_: &tauri::AppHandle, _: bool) {}
/// Whether this app can turn the wheel in other programs
#[cfg(windows)]
pub fn may_scroll() -> Result<(), String> {
    Ok(())
}

/// The orange ring around a click: blue, green, red, unused for each pixel.
#[cfg(not(windows))]
fn draw_ring(px: &mut [u8], w: i32, h: i32, cx: i32, cy: i32) {
    for y in (cy - 23).max(0)..(cy + 24).min(h) {
        for x in (cx - 23).max(0)..(cx + 24).min(w) {
            let d = (((x - cx).pow(2) + (y - cy).pow(2)) as f32).sqrt();
            let k = (2.5 - (d - 20.0).abs()).clamp(0.0, 1.0);
            if k > 0.0 {
                let at = (y * w + x) as usize * 4;
                for (o, c) in px[at..at + 3].iter_mut().zip([0x13 as f32, 0x6A as f32, 0xFF as f32]) {
                    *o = (*o as f32 * (1.0 - k) + c * k) as u8;
                }
            }
        }
    }
}

/// A window on screen, in physical pixels of the whole desktop. Front-most windows come first.
#[derive(Clone, Debug, serde::Serialize)]
pub struct WinRect {
    /// The window's number in Windows
    pub id: i64,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub title: String,
}

/// Bits per second. Sharp for text on a screen, and about 30 MB for each minute of full HD.
pub fn bitrate(w: u32, h: u32, fps: u32) -> u32 {
    ((w as u64 * h as u64 * fps as u64 * 65 / 1000) as u32).clamp(1_200_000, 16_000_000)
}

#[cfg(target_os = "windows")]
mod windows_clicks;
#[cfg(target_os = "windows")]
pub use windows_clicks::{front, mouse, paste, point_at, watch_clicks, watch_keys, wheel};

/// Kind of thing that was clicked, for the words of a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Button,
    Choice,
    Field,
    Tab,
    Link,
    Other,
}

pub struct Click {
    pub img: image::RgbaImage,
    /// In the picture
    pub x: i32,
    pub y: i32,
    pub screen: (i32, i32),
    pub right: bool,
    pub at: std::time::Instant,
    pub name: String,
    pub what: What,
}

/// The part of the screen for one step: the window, with the program behind it when the window is only a menu.
/// Rectangles are left, top, right, bottom. A small window alone says little, so then it is the whole screen.
pub fn picture_area(win: [i32; 4], with: Option<[i32; 4]>, screen: [i32; 4]) -> [i32; 4] {
    let r = with.map_or(win, |o| [win[0].min(o[0]), win[1].min(o[1]), win[2].max(o[2]), win[3].max(o[3])]);
    let r = [r[0].max(screen[0]), r[1].max(screen[1]), r[2].min(screen[2]), r[3].min(screen[3])];
    if r[2] - r[0] < 280 || r[3] - r[1] < 180 { screen } else { r }
}

/// A shortcut from the settings as people read it
pub fn spell(keys: &str) -> String {
    let k = if cfg!(target_os = "macos") { keys.replace("Ctrl", "⌃").replace("Alt", "⌥").replace("Shift", "⇧").replace("Super", "⌘") } else { keys.to_string() };
    k.replace('+', " + ")
}

/// Words for a pressed key. `None` for everything that could be ordinary typing.
pub fn key_words(key: u16, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<String> {
    let (name, alone) = match key {
        0x30..=0x39 | 0x41..=0x5A => ((key as u8 as char).to_string(), false),
        0x70..=0x7B => (format!("F{}", key - 0x6F), true),
        0x08 => ("Backspace".into(), false),
        0x09 => ("Tab".into(), true),
        0x0D => ("Enter".into(), true),
        0x1B => ("Esc".into(), true),
        0x20 => ("Space".into(), false),
        0x21 => ("Page Up".into(), false),
        0x22 => ("Page Down".into(), false),
        0x23 => ("End".into(), false),
        0x24 => ("Home".into(), false),
        0x25 => ("←".into(), false),
        0x26 => ("↑".into(), false),
        0x27 => ("→".into(), false),
        0x28 => ("↓".into(), false),
        0x2C => ("Print Screen".into(), true),
        0x2E => ("Delete".into(), true),
        0xBB => ("+".into(), false),
        0xBD => ("-".into(), false),
        _ => return None,
    };
    if !alone && !ctrl && !alt && !win {
        return None;
    }
    // In the order in which each system writes them
    #[cfg(target_os = "macos")]
    let held = [(ctrl, "⌃"), (alt, "⌥"), (shift, "⇧"), (win, "⌘")];
    #[cfg(not(target_os = "macos"))]
    let held = [(ctrl, "Ctrl"), (win, if cfg!(windows) { "Win" } else { "Super" }), (alt, "Alt"), (shift, "Shift")];
    let mut all: Vec<&str> = held.iter().filter(|x| x.0).map(|x| x.1).collect();
    all.push(&name);
    Some(all.join(if cfg!(target_os = "macos") { " " } else { " + " }))
}

#[cfg(test)]
mod tests {
    use super::key_words;

    #[test]
    fn typing_is_never_shown() {
        for k in 0x30..=0x5A {
            assert_eq!(key_words(k, false, false, false, false), None);
            assert_eq!(key_words(k, false, false, true, false), None);
        }
        let (copy, snip) = if cfg!(windows) { ("Ctrl + C", "Win + Shift + S") } else if cfg!(target_os = "macos") { ("⌃ C", "⇧ ⌘ S") } else { ("Ctrl + C", "Super + Shift + S") };
        assert_eq!(key_words(0x43, true, false, false, false).unwrap(), copy);
        assert_eq!(key_words(0x53, false, false, true, true).unwrap(), snip);
        assert_eq!(key_words(0x0D, false, false, false, false).unwrap(), "Enter");
    }
}
