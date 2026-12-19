//! Everything that talks directly to the operating system.
//! `windows.rs` is the real one. `linux.rs` exists so the app can be developed and tested on Linux.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "linux")]
mod linux_video;
#[cfg(target_os = "linux")]
pub use linux_video::{to_front, trim, window_at, FfEncoder as Encoder, Grabber, Reader, Sample};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
#[cfg(windows)]
mod windows_dup;
#[cfg(windows)]
mod windows_video;
#[cfg(windows)]
pub use windows_video::{to_front, trim, window_at, Grabber, Reader, Sample};
#[cfg(all(windows, not(debug_assertions)))]
pub use windows_video::MfEncoder as Encoder;
/// Test builds can run under Wine, which cannot write MP4 files itself. `SNIP_FFMPEG` then names a program that can.
#[cfg(all(windows, debug_assertions))]
#[path = "linux_video.rs"]
mod linux_video;
#[cfg(all(windows, debug_assertions))]
pub enum Encoder {
    Real(windows_video::MfEncoder),
    Test(linux_video::FfEncoder),
}
#[cfg(all(windows, debug_assertions))]
impl Encoder {
    pub fn new(path: &std::path::Path, w: u32, h: u32, fps: u32, audio: bool) -> Result<Self, String> {
        match std::env::var_os("SNIP_FFMPEG") {
            Some(_) => linux_video::FfEncoder::new(path, w, h, fps, audio).map(Self::Test),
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
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn picture_area(win: [i32; 4], with: Option<[i32; 4]>, screen: [i32; 4]) -> [i32; 4] {
    let r = with.map_or(win, |o| [win[0].min(o[0]), win[1].min(o[1]), win[2].max(o[2]), win[3].max(o[3])]);
    let r = [r[0].max(screen[0]), r[1].max(screen[1]), r[2].min(screen[2]), r[3].min(screen[3])];
    if r[2] - r[0] < 280 || r[3] - r[1] < 180 { screen } else { r }
}

/// Words for a pressed key. `None` for everything that could be ordinary typing.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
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
    let mut all: Vec<&str> = [(ctrl, "Ctrl"), (win, "Win"), (alt, "Alt"), (shift, "Shift")].iter().filter(|x| x.0).map(|x| x.1).collect();
    all.push(&name);
    Some(all.join(" + "))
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
        assert_eq!(key_words(0x43, true, false, false, false).unwrap(), "Ctrl + C");
        assert_eq!(key_words(0x53, false, false, true, true).unwrap(), "Win + Shift + S");
        assert_eq!(key_words(0x0D, false, false, false, false).unwrap(), "Enter");
    }
}
