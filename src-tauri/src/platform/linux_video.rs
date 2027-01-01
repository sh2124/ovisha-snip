//! Development only: the same functions with X11 and the `ffmpeg` program.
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

#[cfg(target_os = "linux")]
pub fn window_at(_: i64) -> Option<Option<(i32, i32)>> {
    Some(None)
}
#[cfg(target_os = "linux")]
pub fn to_front(_: i64) {}

#[cfg(target_os = "linux")]
pub struct Grabber {
    src: (u32, u32),
    out: (u32, u32),
    px: Vec<u8>,
}

#[cfg(target_os = "linux")]
impl Grabber {
    pub fn new(src: (u32, u32), out: (u32, u32)) -> R<Self> {
        Ok(Self { src, out, px: vec![0; (out.0 * out.1 * 4) as usize] })
    }
    pub fn grab(&mut self, x: i32, y: i32, _: bool, _: bool) -> (&[u8], bool) {
        let before = self.px.clone();
        if let (Ok(i), true) = (super::capture(x, y, self.src.0, self.src.1), self.src == self.out) {
            self.px.copy_from_slice(i.as_raw());
            self.px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        }
        (&self.px, before == self.px)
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

#[cfg(target_os = "linux")]
pub fn trim(from: &Path, to: &Path, _: u32, _: u32, _: u32, a: i64, b: i64) -> R<()> {
    let s = |t: i64| format!("{:.4}", t as f64 / 1e7);
    let ok = Command::new(program()).args(["-y", "-v", "error", "-i"]).arg(from).args(["-ss", &s(a), "-to", &s(b), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-f", "mp4"]).arg(to).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("ffmpeg failed".into()) }
}

/// A picture or a piece of sound from a video. Times are in 100 ns from the start of the file.
pub enum Sample {
    /// NV12, exactly the size of the recording
    Video { time: i64, nv12: Vec<u8> },
    /// Left and right, 48 000 times a second
    Audio { time: i64, pcm: Vec<i16> },
}

/// Reads a video from `from` (100 ns) on, with two `ffmpeg` programs: one for pictures and one for sound.
pub struct Reader {
    video: Option<std::process::ChildStdout>,
    _video: std::process::Child,
    audio: Option<Vec<i16>>,
    size: usize,
    from: i64,
    frame: i64,
}

impl Reader {
    pub fn open(path: &Path, w: u32, h: u32, from: i64) -> R<Self> {
        use std::process::Stdio;
        let at = format!("{:.4}", from as f64 / 1e7);
        let mut child = Command::new(program()).args(["-v", "error", "-ss", &at, "-i"]).arg(outside(path))
            .args(["-f", "rawvideo", "-pix_fmt", "nv12", "-s", &format!("{w}x{h}"), "-r", "30", "-"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let sound = Command::new(program()).args(["-v", "error", "-ss", &at, "-i"]).arg(outside(path)).args(["-vn", "-f", "s16le", "-ac", "2", "-ar", "48000", "-"]).stderr(Stdio::null()).output().map_err(|e| e.to_string())?;
        let pcm: Vec<i16> = sound.stdout.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        Ok(Self { video: child.stdout.take(), _video: child, audio: (!pcm.is_empty()).then_some(pcm), size: (w * h * 3 / 2) as usize, from, frame: 0 })
    }
    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }
    pub fn next(&mut self) -> R<Option<Sample>> {
        use std::io::Read;
        if let Some(out) = self.video.as_mut() {
            let mut nv12 = vec![0u8; self.size];
            if out.read_exact(&mut nv12).is_ok() {
                let time = self.from + self.frame * 10_000_000 / 30;
                self.frame += 1;
                return Ok(Some(Sample::Video { time, nv12 }));
            }
            self.video = None;
        }
        Ok(self.audio.take().map(|pcm| Sample::Audio { time: self.from, pcm }))
    }
}
