//! Test builds of the Windows app under Wine: writes MP4 files with the `ffmpeg` program outside it.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

type R<T> = Result<T, String>;

fn program() -> std::ffi::OsString {
    std::env::var_os("SNIP_FFMPEG").unwrap_or("ffmpeg".into())
}
/// Under Wine, the program outside needs the path as it is outside.
fn outside(p: &Path) -> PathBuf {
    let s = p.to_string_lossy().replace('\\', "/");
    match s.get(..2) {
        Some("Z:") => s[2..].into(),
        Some("C:") => format!("{}/drive_c{}", std::env::var("SNIP_PREFIX").unwrap_or_default(), &s[2..]).into(),
        _ => p.into(),
    }
}

pub struct FfEncoder {
    video: std::fs::File,
    audio: Option<std::fs::File>,
    path: PathBuf,
    size: (u32, u32),
    fps: u32,
    frames: i64,
}

impl FfEncoder {
    pub fn new(path: &Path, w: u32, h: u32, fps: u32, audio: bool) -> R<Self> {
        let file = |e: &str| std::fs::File::create(path.with_extension(e)).map_err(|e| e.to_string());
        Ok(Self { video: file("nv12")?, audio: if audio { Some(file("pcm")?) } else { None }, path: path.into(), size: (w, h), fps, frames: 0 })
    }
    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }
    pub fn video(&mut self, nv12: &[u8], time: i64, length: i64) -> R<()> {
        while self.frames * 10_000_000 / (self.fps as i64) < time + length - 1000 {
            self.video.write_all(nv12).map_err(|e| e.to_string())?;
            self.frames += 1;
        }
        Ok(())
    }
    pub fn audio(&mut self, pcm: &[i16], _: i64) -> R<()> {
        let b: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.audio.as_mut().map_or(Ok(()), |f| f.write_all(&b)).map_err(|e| e.to_string())
    }
    pub fn finish(self) -> R<()> {
        let Self { video, audio, path, size: (w, h), fps, .. } = self;
        let sound = audio.is_some();
        drop((video, audio));
        let (v, a) = (path.with_extension("nv12"), path.with_extension("pcm"));
        let mut c = Command::new(program());
        c.args(["-nostdin", "-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "nv12", "-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i"]).arg(outside(&v));
        if sound {
            c.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"]).arg(outside(&a)).args(["-c:a", "aac", "-shortest"]);
        }
        c.args(["-c:v", "libx264", "-preset", "veryfast", "-g", &fps.to_string(), "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_range", "tv", "-b:v", &super::bitrate(w, h, fps).to_string(), "-movflags", "+faststart", "-f", "mp4"]).arg(outside(&path));
        let _ = std::fs::remove_file(&path);
        if cfg!(windows) {
            let _ = c.spawn();
        } else {
            c.status().map_err(|e| e.to_string())?;
        }
        // Wine does not wait for programs outside it.
        for _ in 0..200 {
            let size = || std::fs::metadata(&path).map_or(0, |m| m.len());
            let n = size();
            std::thread::sleep(std::time::Duration::from_millis(if cfg!(windows) { 400 } else { 0 }));
            if n > 0 && n == size() {
                let _ = (std::fs::remove_file(&v), std::fs::remove_file(&a));
                return Ok(());
            }
        }
        Err("the test encoder failed".into())
    }
}
