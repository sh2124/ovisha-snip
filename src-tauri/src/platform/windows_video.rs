//! Screen frames and MP4 files, with the H.264 and AAC encoders that are part of Windows.
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::HSTRING;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

type R<T> = Result<T, String>;
fn why(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what} ({:#010x})", e.code().0)
}

/// Where a window is now. `None` when it was closed, `Some(None)` while it is minimised.
pub fn window_at(id: i64) -> Option<Option<(i32, i32)>> {
    let h = HWND(id as *mut c_void);
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return None;
        }
        if IsIconic(h).as_bool() {
            return Some(None);
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, 16).is_err() {
            let _ = GetWindowRect(h, &mut r);
        }
        Some(Some((r.left, r.top)))
    }
}

/// The place that was copied, the pointer on it, and whether there is a ring around a click
#[derive(Clone, Copy, PartialEq)]
struct Drawn {
    at: (i32, i32),
    /// Which pointer, and where it is
    pointer: Option<(isize, i32, i32)>,
    ring: Option<(i32, i32)>,
}

/// Copies the same size of the screen again and again, without making new buffers.
pub struct Grabber {
    screen: HDC,
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    px: *mut u8,
    src: (i32, i32),
    out: (i32, i32),
    clicked: Option<Instant>,
    /// What the last picture shows besides the screen itself. Nothing when it came the slow way.
    drawn: Option<Drawn>,
    /// The quick way through the graphics card, when Windows allows it
    dup: Option<super::windows_dup::Dup>,
    /// When the quick way last failed, so that it is not tried on every frame
    failed: Option<Instant>,
    /// Frames copied the quick way and the slow way
    pub counts: (u64, u64),
}

impl Grabber {
    /// `src` is the size on screen, `out` the size of the pictures.
    pub fn new(_: [i32; 2], src: (u32, u32), out: (u32, u32), _: bool) -> R<Self> {
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: out.0 as i32, biHeight: -(out.1 as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let mut px: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut px, None, 0).map_err(why("Windows could not prepare the recording"))?;
            let old = SelectObject(mem, bmp.into());
            SetStretchBltMode(mem, HALFTONE);
            Ok(Self { screen, mem, bmp, old, px: px as *mut u8, src: (src.0 as i32, src.1 as i32), out: (out.0 as i32, out.1 as i32), clicked: None, drawn: None, dup: None, failed: None, counts: (0, 0) })
        }
    }

    /// Blue, green, red, unused for each pixel, and whether this is exactly the same picture as the last time.
    pub fn grab(&mut self, x: i32, y: i32, pointer: bool, clicks: bool) -> (&[u8], bool) {
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            if clicks && GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 {
                self.clicked = Some(Instant::now());
            }
            // Stays a moment, so that a quick click can be seen too.
            let ring = clicks && self.clicked.is_some_and(|t| t.elapsed().as_millis() < 250);
            let mut c = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
            let shown = pointer && GetCursorInfo(&mut c).is_ok() && c.flags == CURSOR_SHOWING;
            let drawn = Drawn { at: (x, y), pointer: shown.then_some((c.hCursor.0 as isize, p.x, p.y)), ring: ring.then_some((p.x, p.y)) };
            let quick = self.quick(x, y, drawn);
            self.drawn = quick.map(|_| drawn);
            if quick == Some(true) {
                self.counts.0 += 1;
                return (std::slice::from_raw_parts(self.px, (self.out.0 * self.out.1 * 4) as usize), true);
            }
            if quick.is_some() {
                self.counts.0 += 1;
            } else if self.src == self.out {
                self.counts.1 += 1;
                let _ = BitBlt(self.mem, 0, 0, self.out.0, self.out.1, Some(self.screen), x, y, SRCCOPY | CAPTUREBLT);
            } else {
                self.counts.1 += 1;
                let _ = StretchBlt(self.mem, 0, 0, self.out.0, self.out.1, Some(self.screen), x, y, self.src.0, self.src.1, SRCCOPY | CAPTUREBLT);
            }
            let (px, py) = ((p.x - x) * self.out.0 / self.src.0, (p.y - y) * self.out.1 / self.src.1);
            if ring {
                let pen = CreatePen(PS_SOLID, 4, COLORREF(0x136AFF));
                let (old_pen, old_brush) = (SelectObject(self.mem, pen.into()), SelectObject(self.mem, GetStockObject(NULL_BRUSH)));
                let _ = Ellipse(self.mem, px - 20, py - 20, px + 20, py + 20);
                SelectObject(self.mem, old_pen);
                SelectObject(self.mem, old_brush);
                let _ = DeleteObject(pen.into());
            }
            if shown {
                let mut i = ICONINFO::default();
                if GetIconInfo(c.hCursor.into(), &mut i).is_ok() {
                    let _ = DrawIconEx(self.mem, px - i.xHotspot as i32, py - i.yHotspot as i32, c.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
                    let _ = DeleteObject(i.hbmMask.into());
                    let _ = DeleteObject(i.hbmColor.into());
                }
            }
            let _ = GdiFlush();
            (std::slice::from_raw_parts(self.px, (self.out.0 * self.out.1 * 4) as usize), false)
        }
    }
}

impl Grabber {
    /// Copies through the graphics card into the picture. `None` when the slow way has to do it,
    /// and true when nothing changed, so that the last picture is still right.
    fn quick(&mut self, x: i32, y: i32, drawn: Drawn) -> Option<bool> {
        if self.src != self.out || std::env::var_os("SNIP_GDI").is_some() {
            return None;
        }
        let (w, h) = (self.out.0 as u32, self.out.1 as u32);
        // A window that moved to another screen needs a copy of that screen.
        if self.dup.as_ref().is_some_and(|d| !d.fits(x, y)) {
            self.dup = None;
        }
        if self.dup.is_none() {
            self.drawn = None;
        }
        if self.dup.is_none() && self.failed.is_none_or(|t| t.elapsed().as_secs() >= 2) {
            match super::windows_dup::Dup::new(x, y, w, h) {
                Ok(d) => self.dup = Some(d),
                Err(e) => {
                    crate::timing::note("screen copy", std::time::Duration::ZERO, &format!("slow way: {e}"));
                    self.failed = Some(Instant::now());
                }
            }
        }
        let d = self.dup.as_mut()?;
        unsafe {
            let _ = GdiFlush();
            let out = std::slice::from_raw_parts_mut(self.px, (w * h * 4) as usize);
            let same = d.look().and_then(|news| {
                let same = !news && self.drawn == Some(drawn);
                if same { Ok(true) } else { d.read(x, y, out).map(|_| false) }
            });
            match same {
                Ok(same) => Some(same),
                Err(e) => {
                    crate::timing::note("screen copy", std::time::Duration::ZERO, &e);
                    self.dup = None;
                    self.failed = Some(Instant::now());
                    None
                }
            }
        }
    }
}

impl Drop for Grabber {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
            ReleaseDC(None, self.screen);
        }
    }
}

/// Keeps Media Foundation running on this thread.
struct Media {
    com: bool,
}
impl Media {
    fn start() -> R<Self> {
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(why("Windows video support is missing. On Windows N, install the Media Feature Pack"))?;
            Ok(Self { com })
        }
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

const fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

fn video_type(kind: &windows::core::GUID, w: u32, h: u32, fps: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, kind)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}

fn audio_type(kind: &windows::core::GUID, bytes_per_second: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, kind)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
        if *kind == MFAudioFormat_PCM {
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        }
        Ok(t)
    }
}

pub struct MfEncoder {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    /// Being written here, and renamed when complete
    part: PathBuf,
    path: PathBuf,
    _media: Media, // dropped last
}

impl MfEncoder {
    /// Sizes must be even. Times are in units of 100 nanoseconds.
    pub fn new(path: &Path, w: u32, h: u32, fps: u32, audio: bool) -> R<Self> {
        let media = Media::start()?;
        let open = |hardware: bool, audio: bool, part: &Path| -> windows::core::Result<(IMFSinkWriter, u32, Option<u32>)> {
            unsafe {
                let mut a = None;
                MFCreateAttributes(&mut a, 1)?;
                let a = a.unwrap();
                a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hardware as u32)?;
                let sw = MFCreateSinkWriterFromURL(&HSTRING::from(part.as_os_str()), None, &a)?;
                let out = video_type(&MFVideoFormat_H264, w, h, fps)?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, super::bitrate(w, h, fps))?;
                out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
                // A full picture each second, so that jumping in the video is quick.
                out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, fps)?;
                let video = sw.AddStream(&out)?;
                let input = video_type(&MFVideoFormat_NV12, w, h, fps)?;
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, w)?;
                sw.SetInputMediaType(video, &input, None)?;
                let audio = if audio {
                    let i = sw.AddStream(&audio_type(&MFAudioFormat_AAC, 16000)?)?;
                    sw.SetInputMediaType(i, &audio_type(&MFAudioFormat_PCM, 192000)?, None)?;
                    Some(i)
                } else {
                    None
                };
                sw.BeginWriting()?;
                Ok((sw, video, audio))
            }
        };
        // Some graphics drivers refuse certain sizes: the software encoder takes them all. Without a sound encoder, a silent video is better than none.
        // Each try has its own file, because Windows can keep the file of a failed one open for a while.
        let mut error = None;
        for (i, (hardware, audio)) in [(true, audio), (false, audio), (false, false)].into_iter().enumerate() {
            let part = path.with_extension(format!("part{i}.mp4"));
            match open(hardware, audio, &part) {
                Ok((writer, video, audio)) => return Ok(Self { writer, video, audio, part, path: path.into(), _media: media }),
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    error.get_or_insert(e);
                }
            }
        }
        Err(why("Windows could not start the video encoder")(error.unwrap()))
    }

    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }

    fn write(&self, stream: u32, data: &[u8], time: i64, length: i64) -> R<()> {
        unsafe {
            let go = || -> windows::core::Result<()> {
                let b = MFCreateMemoryBuffer(data.len() as u32)?;
                let mut p = std::ptr::null_mut();
                b.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                b.Unlock()?;
                b.SetCurrentLength(data.len() as u32)?;
                let s = MFCreateSample()?;
                s.AddBuffer(&b)?;
                s.SetSampleTime(time)?;
                s.SetSampleDuration(length)?;
                self.writer.WriteSample(stream, &s)
            };
            go().map_err(why("Windows could not write the video"))
        }
    }

    pub fn video(&mut self, nv12: &[u8], time: i64, length: i64) -> R<()> {
        self.write(self.video, nv12, time, length)
    }

    /// Left and right, 48 000 times a second.
    pub fn audio(&mut self, pcm: &[i16], time: i64) -> R<()> {
        let Some(i) = self.audio else { return Ok(()) };
        let bytes = unsafe { std::slice::from_raw_parts(pcm.as_ptr() as *const u8, pcm.len() * 2) };
        self.write(i, bytes, time, pcm.len() as i64 / 2 * 10_000_000 / 48000)
    }

    pub fn finish(self) -> R<()> {
        let Self { writer, part, path, _media, .. } = self;
        unsafe { writer.Finalize() }.map_err(why("Windows could not finish the video"))?;
        drop(writer);
        for _ in 0..20 {
            if std::fs::rename(&part, &path).is_ok() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::fs::copy(&part, &path).map(|_| ()).map_err(|e| e.to_string())
    }
}

/// Writes the part from `a` to `b` (100 ns) as a new file. `w` and `h` are the size of the picture.
pub fn trim(from: &Path, to: &Path, w: u32, h: u32, fps: u32, a: i64, b: i64) -> R<()> {
    let _media = Media::start()?;
    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    let fail = why("Windows could not read the video");
    unsafe {
        let r = MFCreateSourceReaderFromURL(&HSTRING::from(from.as_os_str()), None).map_err(&fail)?;
        let t = MFCreateMediaType().map_err(&fail)?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(&fail)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(&fail)?;
        r.SetCurrentMediaType(VIDEO, None, &t).map_err(&fail)?;
        let sound = audio_type(&MFAudioFormat_PCM, 192000).and_then(|t| r.SetCurrentMediaType(AUDIO, None, &t)).is_ok();
        let mut out = super::Encoder::new(to, w, h, fps, sound)?;
        // Starts at the full picture before `a`. What comes before `a` is read and left out.
        r.SetCurrentPosition(&windows::core::GUID::zeroed(), &a.into()).map_err(&fail)?;
        let (mut video_done, mut audio_done) = (false, !sound);
        let mut started = false;
        let mut clean = vec![0u8; (w * h * 3 / 2) as usize];
        while !(video_done && audio_done) {
            let (mut stream, mut flags, mut time, mut sample) = (0u32, 0u32, 0i64, None);
            r.ReadSample(MF_SOURCE_READER_ANY_STREAM.0 as u32, 0, Some(&mut stream), Some(&mut flags), Some(&mut time), Some(&mut sample)).map_err(&fail)?;
            let is_video = r.GetCurrentMediaType(stream).and_then(|t| t.GetGUID(&MF_MT_MAJOR_TYPE)).map_err(&fail)? == MFMediaType_Video;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 || time >= b {
                if is_video {
                    video_done = true;
                } else {
                    audio_done = true;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 == 0 {
                    r.SetStreamSelection(stream, false).map_err(&fail)?;
                }
                continue;
            }
            let Some(sample) = sample else { continue };
            let length = sample.GetSampleDuration().unwrap_or(10_000_000 / fps as i64);
            if time + length <= a {
                continue;
            }
            let buf = sample.ConvertToContiguousBuffer().map_err(&fail)?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut p, None, Some(&mut n)).map_err(&fail)?;
            let data = std::slice::from_raw_parts(p, n as usize);
            let result = if is_video {
                // Decoders add rows and columns, for example 1088 rows for 1080.
                let t = r.GetCurrentMediaType(stream).map_err(&fail)?;
                let size = t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(pair(w, h));
                let stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or((size >> 32) as u32) as usize;
                let rows = n as usize * 2 / 3 / stride.max(1);
                if stride >= w as usize && rows >= h as usize {
                    let (w, h) = (w as usize, h as usize);
                    for y in 0..h {
                        clean[y * w..][..w].copy_from_slice(&data[y * stride..][..w]);
                    }
                    for y in 0..h / 2 {
                        clean[(h + y) * w..][..w].copy_from_slice(&data[(rows + y) * stride..][..w]);
                    }
                    // A seek may land a little late. The first picture then covers the gap.
                    let one = 10_000_000 / fps as i64;
                    let mut at = 0;
                    while !started && at + one / 2 < time - a {
                        out.video(&clean, at, one)?;
                        at += one;
                    }
                    started = true;
                    out.video(&clean, (time - a).max(0), length)
                } else {
                    Err("Windows gave a video picture of another size".into())
                }
            } else {
                // Cut at the exact sample.
                let skip = ((a - time).max(0) * 48000 / 10_000_000) as usize * 4;
                let keep = ((b - time) * 48000 / 10_000_000) as usize * 4;
                let part = &data[skip.min(data.len())..keep.min(data.len())];
                let pcm: Vec<i16> = part.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
                if pcm.is_empty() { Ok(()) } else { out.audio(&pcm, (time - a).max(0)) }
            };
            let _ = buf.Unlock();
            result?;
        }
        out.finish()
    }
}

/// Lets the capture screen show the window that will be recorded.
pub fn to_front(id: i64) {
    unsafe {
        let _ = SetForegroundWindow(HWND(id as *mut c_void));
    }
}



/// A picture or a piece of sound from a video. Times are in 100 ns from the start of the file.
pub enum Sample {
    /// NV12, exactly the size of the recording
    Video { time: i64, nv12: Vec<u8> },
    /// Left and right, 48 000 times a second
    Audio { time: i64, pcm: Vec<i16> },
}

/// Reads a video with Media Foundation, from the full picture just before `from` on.
/// Pictures and sound come mixed, in the order of the file.
pub struct Reader {
    r: IMFSourceReader,
    w: u32,
    h: u32,
    sound: bool,
    video_done: bool,
    audio_done: bool,
    _media: Media,
}

impl Reader {
    pub fn open(path: &Path, w: u32, h: u32, from: i64) -> R<Self> {
        let media = Media::start()?;
        let fail = why("Windows could not read the video");
        unsafe {
            let mut a = None;
            MFCreateAttributes(&mut a, 1).map_err(&fail)?;
            let a = a.unwrap();
            // Lets the graphics card decode, which is several times faster.
            a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).map_err(&fail)?;
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(&fail)?;
            let r = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &a).map_err(&fail)?;
            const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let t = MFCreateMediaType().map_err(&fail)?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(&fail)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(&fail)?;
            r.SetCurrentMediaType(VIDEO, None, &t).map_err(&fail)?;
            let sound = audio_type(&MFAudioFormat_PCM, 192000).and_then(|t| r.SetCurrentMediaType(AUDIO, None, &t)).is_ok();
            if from > 0 {
                r.SetCurrentPosition(&windows::core::GUID::zeroed(), &from.into()).map_err(&fail)?;
            }
            Ok(Self { r, w, h, sound, video_done: false, audio_done: !sound, _media: media })
        }
    }
    pub fn has_audio(&self) -> bool {
        self.sound
    }
    pub fn next(&mut self) -> R<Option<Sample>> {
        let fail = why("Windows could not read the video");
        unsafe {
            loop {
                if self.video_done && self.audio_done {
                    return Ok(None);
                }
                let (mut stream, mut flags, mut time, mut sample) = (0u32, 0u32, 0i64, None);
                self.r.ReadSample(MF_SOURCE_READER_ANY_STREAM.0 as u32, 0, Some(&mut stream), Some(&mut flags), Some(&mut time), Some(&mut sample)).map_err(&fail)?;
                let is_video = self.r.GetCurrentMediaType(stream).and_then(|t| t.GetGUID(&MF_MT_MAJOR_TYPE)).map_err(&fail)? == MFMediaType_Video;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    if is_video { self.video_done = true } else { self.audio_done = true }
                    continue;
                }
                let Some(sample) = sample else { continue };
                let buf = sample.ConvertToContiguousBuffer().map_err(&fail)?;
                let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
                buf.Lock(&mut p, None, Some(&mut n)).map_err(&fail)?;
                let data = std::slice::from_raw_parts(p, n as usize);
                let out = if is_video {
                    // Decoders add rows and columns, for example 1088 rows for 1080.
                    let t = self.r.GetCurrentMediaType(stream).map_err(&fail)?;
                    let size = t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(pair(self.w, self.h));
                    let stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or((size >> 32) as u32) as usize;
                    let rows = n as usize * 2 / 3 / stride.max(1);
                    let (w, h) = (self.w as usize, self.h as usize);
                    if stride < w || rows < h {
                        let _ = buf.Unlock();
                        return Err("Windows gave a video picture of another size".into());
                    }
                    let mut nv12 = vec![0u8; w * h * 3 / 2];
                    for y in 0..h {
                        nv12[y * w..][..w].copy_from_slice(&data[y * stride..][..w]);
                    }
                    for y in 0..h / 2 {
                        nv12[(h + y) * w..][..w].copy_from_slice(&data[(rows + y) * stride..][..w]);
                    }
                    Sample::Video { time, nv12 }
                } else {
                    Sample::Audio { time, pcm: data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect() }
                };
                let _ = buf.Unlock();
                return Ok(Some(out));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    /// A still screen is not copied again, and a change on it is never missed.
    #[test]
    fn a_still_screen_is_noticed() {
        let (x, y, w, h) = (200, 200, 320, 200);
        let mut g = Grabber::new([x, y], (w, h), (w, h), false).unwrap();
        let until = |g: &mut Grabber, want: bool| {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(4) {
                if g.grab(x, y, false, false).1 == want {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        };
        g.grab(x, y, false, false);
        if g.dup.is_none() {
            return println!("the quick copy is not available here");
        }
        assert!(until(&mut g, true), "a still screen counts as the same");
        // Another place is another picture, also when the screen is still.
        assert!(!g.grab(x + 8, y, false, false).1);
        assert!(until(&mut g, true));
        unsafe {
            let m = GetModuleHandleW(None).unwrap();
            let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("STATIC"), w!("change"), WS_POPUP | WS_VISIBLE, x, y, 300, 150, None, None, Some(m.into()), None).unwrap();
            let pump = || {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            };
            pump();
            assert!(until(&mut g, false), "the new window is noticed");
            for color in [0x3090F0, 0x20C040, 0xE04020] {
                let dc = GetDC(Some(win));
                let brush = CreateSolidBrush(COLORREF(color));
                FillRect(dc, &RECT { left: 0, top: 0, right: 300, bottom: 150 }, brush);
                let _ = GdiFlush();
                let _ = DeleteObject(brush.into());
                ReleaseDC(Some(win), dc);
                pump();
                // As in a recording that goes on: a look for each frame, and the change is there soon.
                std::thread::sleep(Duration::from_millis(200));
                for _ in 0..3 {
                    g.grab(x, y, false, false);
                    std::thread::sleep(Duration::from_millis(33));
                }
                assert!(until(&mut g, true));
                // A copy that starts from nothing has the newest picture of the screen for sure.
                let px = g.grab(x, y, false, false).0.to_vec();
                let mut new = Grabber::new([x, y], (w, h), (w, h), false).unwrap();
                let right = new.grab(x, y, false, false).0.to_vec();
                let slow = super::super::capture(x + 50, y + 50, 1, 1).unwrap();
                let at = (50 * w as usize + 50) * 4;
                println!("color {color:06x}: kept {:?}, new copy {:?}, GDI {:?}", &px[at..at + 3], &right[at..at + 3], slow.as_raw());
                let same = right.chunks_exact(4).zip(px.chunks_exact(4)).filter(|(a, b)| a[..3] == b[..3]).count();
                assert!(same as f64 >= (w * h) as f64 * 0.98, "{same} of {} pixels match", w * h);
            }
            let _ = DestroyWindow(win);
        }
    }
}
