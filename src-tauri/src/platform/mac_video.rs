//! Mac: frames and sound from ScreenCaptureKit, and MP4 files written and read by AVFoundation.
use super::mac::{is_out, may_look, mouse, presses, screen_at, screens, Awake, Screen, OUT_NEWS};
use super::Sample;
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use image::RgbaImage;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_av_foundation::*;
use objc2_avf_audio::{AVEncoderBitRateKey, AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey, AVLinearPCMIsFloatKey, AVLinearPCMIsNonInterleaved, AVNumberOfChannelsKey, AVSampleRateKey};
use objc2_core_audio_types::*;
use objc2_core_foundation::{CFRetained, CFString, CGPoint, CGRect, CGSize};
use objc2_core_graphics::kCGColorSpaceSRGB;
use objc2_core_media::*;
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_screen_capture_kit::*;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type R<T> = Result<T, String>;

/// Objects of ScreenCaptureKit and AVFoundation may be used on any thread, but only on one at a time.
struct Any<T>(T);
unsafe impl<T> Send for Any<T> {}
unsafe impl<T> Sync for Any<T> {}

fn words(e: *mut NSError) -> String {
    unsafe { e.as_ref() }.map_or("The Mac gave no reason".into(), |e| e.localizedDescription().to_string())
}

// ---------- what can be seen ----------

/// The screens and windows that there are now
pub struct Content(Any<Retained<SCShareableContent>>);

pub fn content() -> R<Content> {
    let (tx, rx) = channel();
    let done = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
        let _ = tx.send(unsafe { Retained::retain(c) }.map(Any).ok_or_else(|| words(e)));
    });
    unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false, false, &done) };
    let c = rx.recv_timeout(Duration::from_secs(8)).map_err(|_| "The screen did not answer")?;
    c.map(Content).map_err(|e| format!("The screen could not be captured. {e}"))
}

fn even(v: i32) -> usize {
    v.max(2) as usize
}

impl Content {
    /// Everything on one screen, without our own controls.
    fn filter(&self, s: &Screen) -> R<Retained<SCContentFilter>> {
        unsafe {
            let screen = self.0 .0.displays().iter().find(|d| d.displayID() == s.id).ok_or("This screen is gone")?;
            let out: Vec<_> = self.0 .0.windows().iter().filter(|w| is_out(w.windowID())).collect();
            Ok(SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &screen, &NSArray::from_retained_slice(&out)))
        }
    }

    /// A picture of a part of a screen, in pixels from its corner.
    pub fn shot(&self, s: &Screen, [x, y, w, h]: [i32; 4]) -> R<RgbaImage> {
        unsafe {
            let c = setup(even(w), even(h), false);
            let k = s.k;
            c.setSourceRect(CGRect::new(CGPoint::new(x as f64 / k, y as f64 / k), CGSize::new(even(w) as f64 / k, even(h) as f64 / k)));
            c.setCaptureResolution(SCCaptureResolutionType::Best);
            let (tx, rx) = channel();
            let done = RcBlock::new(move |b: *mut CMSampleBuffer, e: *mut NSError| {
                let img = b.as_ref().and_then(|b| b.image_buffer()).and_then(|i| read(&i, [0, 0, w, h]));
                let _ = tx.send(img.ok_or_else(|| words(e)));
            });
            SCScreenshotManager::captureSampleBufferWithFilter_configuration_completionHandler(&*self.filter(s)?, &c, Some(&done));
            let img = rx.recv_timeout(Duration::from_secs(8)).map_err(|_| "The screen did not answer")?;
            img.map_err(|e| format!("The screen could not be captured. {e}"))
        }
    }
}

fn setup(w: usize, h: usize, pointer: bool) -> Retained<SCStreamConfiguration> {
    unsafe {
        let c = SCStreamConfiguration::new();
        c.setWidth(w);
        c.setHeight(h);
        c.setPixelFormat(kCVPixelFormatType_32BGRA);
        c.setColorSpaceName(kCGColorSpaceSRGB);
        c.setShowsCursor(pointer);
        c.setMinimumFrameInterval(CMTime::new(1, 60));
        c.setQueueDepth(6);
        c
    }
}

/// Gives each row of the wanted part to `row`, as far as the picture has it: number of the row, first column, pixels.
fn rows(b: &CVPixelBuffer, [x, y, w, h]: [i32; 4], mut row: impl FnMut(usize, usize, &[u8])) {
    unsafe {
        if CVPixelBufferLockBaseAddress(b, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return;
        }
        let (bw, bh, line) = (CVPixelBufferGetWidth(b) as i32, CVPixelBufferGetHeight(b) as i32, CVPixelBufferGetBytesPerRow(b));
        let at = CVPixelBufferGetBaseAddress(b) as *const u8;
        let (x0, x1, y0, y1) = (x.max(0), (x + w).min(bw), y.max(0), (y + h).min(bh));
        if !at.is_null() && x1 > x0 {
            for r in y0..y1 {
                row((r - y) as usize, (x0 - x) as usize, std::slice::from_raw_parts(at.add(r as usize * line + x0 as usize * 4), (x1 - x0) as usize * 4));
            }
        }
        CVPixelBufferUnlockBaseAddress(b, CVPixelBufferLockFlags::ReadOnly);
    }
}

fn read(b: &CVPixelBuffer, at: [i32; 4]) -> Option<RgbaImage> {
    let (w, h) = (at[2] as usize, at[3] as usize);
    let mut px = [0, 0, 0, 255].repeat(w * h);
    rows(b, at, |r, c, line| {
        for (o, p) in px[(r * w + c) * 4..].chunks_exact_mut(4).zip(line.chunks_exact(4)) {
            o.copy_from_slice(&[p[2], p[1], p[0], 255]);
        }
    });
    RgbaImage::from_raw(w as u32, h as u32, px)
}

// ---------- a stream ----------

type Take = Box<dyn Fn(&CMSampleBuffer, SCStreamOutputType) + Send + Sync>;

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "OvishaSnipOutput"]
    #[ivars = Take]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}

    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        unsafe fn output(&self, _: &SCStream, b: &CMSampleBuffer, kind: SCStreamOutputType) {
            (self.ivars())(b, kind);
        }
    }
);

struct Running {
    stream: Retained<SCStream>,
    _output: Retained<Output>,
    _queue: DispatchRetained<DispatchQueue>,
}
impl Running {
    fn start(f: &SCContentFilter, c: &SCStreamConfiguration, kind: SCStreamOutputType, take: Take) -> R<Self> {
        unsafe {
            let output: Retained<Output> = msg_send![super(Output::alloc().set_ivars(take)), init];
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), f, c, None);
            let queue = DispatchQueue::new("com.ovishatech.snip.stream", None);
            stream.addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*output), kind, Some(&queue)).map_err(|e| e.localizedDescription().to_string())?;
            let (tx, rx) = channel();
            let done = RcBlock::new(move |e: *mut NSError| drop(tx.send(if e.is_null() { Ok(()) } else { Err(words(e)) })));
            stream.startCaptureWithCompletionHandler(Some(&done));
            rx.recv_timeout(Duration::from_secs(8)).map_err(|_| "The screen did not answer")?.map_err(|e| format!("The screen could not be recorded. {e}"))?;
            Ok(Self { stream, _output: output, _queue: queue })
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let (tx, rx) = channel();
        let done = RcBlock::new(move |_: *mut NSError| { let _ = tx.send(()); });
        unsafe { self.stream.stopCaptureWithCompletionHandler(Some(&done)) };
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
}

#[derive(Default)]
struct Last {
    frame: Mutex<Option<Any<CFRetained<CVImageBuffer>>>>,
    /// How many different pictures came
    count: AtomicU64,
}

/// Follows one whole screen and always has its newest picture.
pub struct Stream {
    run: Arc<Any<Running>>,
    last: Arc<Last>,
    id: u32,
    ended: Arc<AtomicBool>,
}

impl Stream {
    /// `k` makes the pictures smaller.
    pub fn start(s: &Screen, k: f64, pointer: bool) -> R<Self> {
        may_look()?;
        let (w, h) = s.size();
        let size = |v: i32| even((v as f64 * k).round() as i32);
        let news = OUT_NEWS.load(SeqCst);
        let last: Arc<Last> = Arc::default();
        let l = last.clone();
        let take: Take = Box::new(move |b, _| {
            // A still screen sends messages without a picture.
            if let Some(i) = unsafe { b.image_buffer() } {
                *l.frame.lock().unwrap() = Some(Any(i));
                l.count.fetch_add(1, SeqCst);
            }
        });
        let run = Arc::new(Any(Running::start(&*content()?.filter(s)?, &setup(size(w), size(h), pointer), SCStreamOutputType::Screen, take)?));
        let end = Instant::now() + Duration::from_secs(4);
        while last.count.load(SeqCst) == 0 {
            if Instant::now() > end {
                return Err("The screen gave no picture".into());
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let ended: Arc<AtomicBool> = Arc::default();
        keep_out(run.clone(), *s, news, ended.clone());
        Ok(Self { run, last, id: s.id, ended })
    }
    pub fn picture(&self, at: [i32; 4]) -> Option<RgbaImage> {
        read(&self.last.frame.lock().unwrap().as_ref()?.0, at)
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.ended.store(true, SeqCst);
        let _ = &self.run;
    }
}

/// Our controls that open later are also kept out of the video.
fn keep_out(run: Arc<Any<Running>>, s: Screen, mut news: u64, ended: Arc<AtomicBool>) {
    let run = Arc::downgrade(&run);
    std::thread::spawn(move || {
        while !ended.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(60));
            let now = OUT_NEWS.load(SeqCst);
            if now == news {
                continue;
            }
            news = now;
            // The list of windows can be a moment late.
            for wait in [30, 400] {
                std::thread::sleep(Duration::from_millis(wait));
                let (Some(run), Ok(Ok(f))) = (run.upgrade(), content().map(|c| c.filter(&s))) else { continue };
                unsafe { run.0.stream.updateContentFilter_completionHandler(&f, None) };
            }
        }
    });
}

// ---------- frames for a video ----------

/// Copies the same size of the screen again and again.
pub struct Grabber {
    src: (i32, i32),
    out: (i32, i32),
    pointer: bool,
    stream: Stream,
    screen: Screen,
    clean: Vec<u8>,
    at: Option<(i32, i32)>,
    count: u64,
    px: Vec<u8>,
    drawn: Option<(i32, i32)>,
    clicked: Option<Instant>,
    presses: u32,
    _awake: Awake,
}

impl Grabber {
    /// `at` is where it starts, `src` the size on the screen, `out` the size of the pictures.
    pub fn new(at: [i32; 2], src: (u32, u32), out: (u32, u32), pointer: bool) -> R<Self> {
        // The thread that records wakes on time, also on a busy Mac.
        unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
        let (src, out) = ((src.0 as i32, src.1 as i32), (out.0 as i32, out.1 as i32));
        let screen = screen_at(at[0] + src.0 / 2, at[1] + src.1 / 2).ok_or("No screen was found")?;
        let stream = Stream::start(&screen, out.0 as f64 / src.0 as f64, pointer)?;
        let n = (out.0 * out.1 * 4) as usize;
        Ok(Self { src, out, pointer, stream, screen, clean: vec![0; n], at: None, count: 0, px: vec![0; n], drawn: None, clicked: None, presses: presses(false), _awake: Awake::new() })
    }

    /// Copies the screen, and answers whether it is another picture than before.
    fn look(&mut self, x0: i32, y0: i32) -> bool {
        // A window can be moved to another screen while it is recorded.
        if self.at != Some((x0, y0)) {
            if let Some(s) = screen_at(x0 + self.src.0 / 2, y0 + self.src.1 / 2).filter(|s| s.id != self.stream.id) {
                if let Ok(new) = Stream::start(&s, self.out.0 as f64 / self.src.0 as f64, self.pointer) {
                    (self.stream, self.screen, self.count) = (new, s, 0);
                }
            }
        }
        let n = self.stream.last.count.load(SeqCst);
        if self.at.replace((x0, y0)) == Some((x0, y0)) && n == self.count {
            return false;
        }
        self.count = n;
        let (w, h) = self.out;
        let k = w as f64 / self.src.0 as f64;
        let part = [((x0 - self.screen.at[0]) as f64 * k).round() as i32, ((y0 - self.screen.at[1]) as f64 * k).round() as i32, w, h];
        let frame = self.stream.last.frame.lock().unwrap().as_ref().map(|f| f.0.clone());
        if let Some(f) = frame {
            let z = self.screen.size();
            if part[0] < 0 || part[1] < 0 || x0 + self.src.0 > self.screen.at[0] + z.0 || y0 + self.src.1 > self.screen.at[1] + z.1 {
                self.clean.fill(0);
            }
            let clean = &mut self.clean;
            rows(&f, part, |r, c, line| {
                let at = (r * w as usize + c) * 4;
                clean[at..at + line.len()].copy_from_slice(line);
            });
        }
        true
    }

    /// Blue, green, red, unused for each pixel, and whether this is exactly the same picture as the last time.
    pub fn grab(&mut self, x0: i32, y0: i32, _: bool, clicks: bool) -> (&[u8], bool) {
        let news = self.look(x0, y0);
        let m = if clicks { mouse() } else { None };
        let n = presses(false);
        if m.is_some_and(|m| m.2) || n != self.presses {
            self.presses = n;
            self.clicked = Some(Instant::now());
        }
        // Stays a moment, so that a quick click can be seen too.
        let ring = m.filter(|_| self.clicked.is_some_and(|t| t.elapsed().as_millis() < 250)).map(|m| (m.0, m.1));
        if !news && ring == self.drawn {
            return (&self.px, true);
        }
        self.drawn = ring;
        self.px.copy_from_slice(&self.clean);
        if let Some((x, y)) = ring {
            let (w, h) = self.out;
            super::draw_ring(&mut self.px, w, h, (x - x0) * w / self.src.0, (y - y0) * h / self.src.1);
        }
        (&self.px, false)
    }
}

// ---------- sound ----------

/// What the Mac plays: small numbers, left and right, 48 000 times a second. It comes with the permission to see the screen.
pub struct Ear(#[allow(dead_code)] Any<Running>);
impl Ear {
    pub fn open(heard: impl FnMut(&[f32]) + Send + 'static) -> Option<Self> {
        let heard = Mutex::new(heard);
        let take: Take = Box::new(move |b, kind| {
            if kind == SCStreamOutputType::Audio {
                if let Some(s) = stereo(b) {
                    (heard.lock().unwrap())(&s);
                }
            }
        });
        let f = content().ok()?.filter(screens().first()?).ok()?;
        let c = setup(16, 16, false);
        unsafe {
            c.setMinimumFrameInterval(CMTime::new(1, 1));
            c.setCapturesAudio(true);
            c.setSampleRate(48_000);
            c.setChannelCount(2);
        }
        Running::start(&f, &c, SCStreamOutputType::Audio, take).ok().map(|r| Self(Any(r)))
    }
}

fn bytes(b: &CMSampleBuffer) -> Option<Vec<u8>> {
    unsafe {
        let d = b.data_buffer()?;
        let mut v = vec![0u8; d.data_length()];
        (d.copy_data_bytes(0, v.len(), NonNull::new(v.as_mut_ptr())?.cast()) == 0).then_some(v)
    }
}
fn stereo(b: &CMSampleBuffer) -> Option<Vec<f32>> {
    let apart = unsafe {
        let f = b.format_description()?;
        CMAudioFormatDescriptionGetStreamBasicDescription(&f).as_ref()?.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0
    };
    let v: Vec<f32> = bytes(b)?.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if !apart {
        return Some(v);
    }
    // First all of the left, then all of the right.
    let (l, r) = v.split_at(v.len() / 2);
    Some(l.iter().zip(r).flat_map(|(l, r)| [*l, *r]).collect())
}

// ---------- MP4 ----------

/// Times in this app are in 100 ns.
fn time(t: i64) -> CMTime {
    unsafe { CMTime::new(t, 10_000_000) }
}
fn hundred_ns(t: CMTime) -> i64 {
    (unsafe { t.seconds() } * 1e7).round() as i64
}

type Dict = Retained<NSDictionary<NSString, AnyObject>>;
fn dict(of: &[(&NSString, Retained<AnyObject>)]) -> Dict {
    let (k, v): (Vec<&NSString>, Vec<&AnyObject>) = of.iter().map(|(k, v)| (*k, &**v)).unzip();
    NSDictionary::from_slices(&k, &v)
}
fn num(n: u32) -> Retained<AnyObject> {
    Retained::into_super(Retained::into_super(Retained::into_super(NSNumber::new_u32(n))))
}
fn text(s: &NSString) -> Retained<AnyObject> {
    Retained::into_super(Retained::into_super(s.retain_it()))
}
trait Keep {
    fn retain_it(&self) -> Retained<NSString>;
}
impl Keep for NSString {
    fn retain_it(&self) -> Retained<NSString> {
        NSString::from_str(&self.to_string())
    }
}
fn cf(s: &CFString) -> Retained<NSString> {
    NSString::from_str(&s.to_string())
}
/// A name that every Mac since version 14 has
fn has<T: ?Sized>(t: Option<&'static T>) -> &'static T {
    t.expect("part of AVFoundation")
}
fn file(p: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()))
}

pub struct AvEncoder {
    writer: Retained<AVAssetWriter>,
    video: Retained<AVAssetWriterInput>,
    into: Retained<AVAssetWriterInputPixelBufferAdaptor>,
    audio: Option<(Retained<AVAssetWriterInput>, CFRetained<CMFormatDescription>)>,
    /// Sound that the writer was not ready for, and when it starts
    waiting: (Vec<i16>, i64),
    size: (usize, usize),
    end: i64,
    path: PathBuf,
}
unsafe impl Send for AvEncoder {}

impl AvEncoder {
    /// Sizes must be even. Times are in units of 100 nanoseconds.
    pub fn new(path: &Path, w: u32, h: u32, fps: u32, audio: bool) -> R<Self> {
        let _ = std::fs::remove_file(path);
        unsafe {
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&file(path), has(AVFileTypeMPEG4)).map_err(|e| format!("The video could not be written. {}", e.localizedDescription()))?;
            let colors = dict(&[
                (has(AVVideoColorPrimariesKey), text(has(AVVideoColorPrimaries_ITU_R_709_2))),
                (has(AVVideoTransferFunctionKey), text(has(AVVideoTransferFunction_ITU_R_709_2))),
                (has(AVVideoYCbCrMatrixKey), text(has(AVVideoYCbCrMatrix_ITU_R_709_2))),
            ]);
            let how = dict(&[
                (has(AVVideoAverageBitRateKey), num(super::bitrate(w, h, fps))),
                (has(AVVideoMaxKeyFrameIntervalKey), num(fps)),
                (has(AVVideoProfileLevelKey), text(has(AVVideoProfileLevelH264HighAutoLevel))),
            ]);
            let set = dict(&[
                (has(AVVideoCodecKey), text(has(AVVideoCodecTypeH264))),
                (has(AVVideoWidthKey), num(w)),
                (has(AVVideoHeightKey), num(h)),
                (has(AVVideoColorPropertiesKey), Retained::into_super(Retained::into_super(colors))),
                (has(AVVideoCompressionPropertiesKey), Retained::into_super(Retained::into_super(how))),
            ]);
            let video = AVAssetWriterInput::initWithMediaType_outputSettings(AVAssetWriterInput::alloc(), has(AVMediaTypeVideo), Some(&set));
            video.setExpectsMediaDataInRealTime(true);
            let px = dict(&[(&cf(kCVPixelBufferPixelFormatTypeKey), num(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)), (&cf(kCVPixelBufferWidthKey), num(w)), (&cf(kCVPixelBufferHeightKey), num(h))]);
            let into = AVAssetWriterInputPixelBufferAdaptor::initWithAssetWriterInput_sourcePixelBufferAttributes(AVAssetWriterInputPixelBufferAdaptor::alloc(), &video, Some(&px));
            writer.addInput(&video);
            let audio = audio
                .then(|| {
                    let set = dict(&[(has(AVFormatIDKey), num(kAudioFormatMPEG4AAC)), (has(AVSampleRateKey), num(48_000)), (has(AVNumberOfChannelsKey), num(2)), (has(AVEncoderBitRateKey), num(128_000))]);
                    let a = AVAssetWriterInput::initWithMediaType_outputSettings(AVAssetWriterInput::alloc(), has(AVMediaTypeAudio), Some(&set));
                    a.setExpectsMediaDataInRealTime(true);
                    writer.addInput(&a);
                    let mut d = AudioStreamBasicDescription { mSampleRate: 48_000.0, mFormatID: kAudioFormatLinearPCM, mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked, mBytesPerPacket: 4, mFramesPerPacket: 1, mBytesPerFrame: 4, mChannelsPerFrame: 2, mBitsPerChannel: 16, mReserved: 0 };
                    let mut f: *const CMFormatDescription = null();
                    CMAudioFormatDescriptionCreate(None, NonNull::from(&mut d), 0, null(), 0, null(), None, NonNull::from(&mut f));
                    Some((a, CFRetained::from_raw(NonNull::new(f as *mut _)?)))
                })
                .flatten();
            writer.setShouldOptimizeForNetworkUse(true);
            let me = Self { writer, video, into, audio, waiting: (vec![], 0), size: (w as usize, h as usize), end: 0, path: path.into() };
            if !me.writer.startWriting() {
                return Err(me.why());
            }
            me.writer.startSessionAtSourceTime(time(0));
            Ok(me)
        }
    }
    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }
    fn why(&self) -> String {
        let e = unsafe { self.writer.error() }.map_or(String::new(), |e| e.localizedDescription().to_string());
        format!("The video could not be written. {e}").trim().into()
    }
    fn wait(&self, i: &AVAssetWriterInput) -> R<()> {
        let end = Instant::now() + Duration::from_secs(15);
        while !unsafe { i.isReadyForMoreMediaData() } {
            if unsafe { self.writer.status() } != AVAssetWriterStatus::Writing || Instant::now() > end {
                return Err(self.why());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
    pub fn video(&mut self, nv12: &[u8], at: i64, length: i64) -> R<()> {
        // The writer takes no more pictures while it misses the sound that goes with them.
        while !self.waiting.0.is_empty() && !unsafe { self.video.isReadyForMoreMediaData() } && unsafe { self.writer.status() } == AVAssetWriterStatus::Writing {
            self.audio(&[], 0)?;
            std::thread::sleep(Duration::from_millis(1));
        }
        self.wait(&self.video)?;
        let (w, h) = self.size;
        autoreleasepool(|_| unsafe {
            let pool = self.into.pixelBufferPool().ok_or_else(|| self.why())?;
            let mut b: *mut CVPixelBuffer = null_mut();
            CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut b));
            let b = CFRetained::from_raw(NonNull::new(b).ok_or("There is not enough memory for the video")?);
            CVPixelBufferLockBaseAddress(&b, CVPixelBufferLockFlags(0));
            for (plane, from, high) in [(0, 0, h), (1, w * h, h / 2)] {
                let (to, line) = (CVPixelBufferGetBaseAddressOfPlane(&b, plane) as *mut u8, CVPixelBufferGetBytesPerRowOfPlane(&b, plane));
                for (r, row) in nv12[from..from + w * high].chunks_exact(w).enumerate() {
                    std::ptr::copy_nonoverlapping(row.as_ptr(), to.add(r * line), w);
                }
            }
            CVPixelBufferUnlockBaseAddress(&b, CVPixelBufferLockFlags(0));
            for (k, v) in [(kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2), (kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2), (kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2)] {
                b.set_attachment(k, v, CVAttachmentMode::ShouldPropagate);
            }
            if !self.into.appendPixelBuffer_withPresentationTime(&b, time(at)) {
                return Err(self.why());
            }
            Ok(())
        })?;
        self.end = at + length;
        Ok(())
    }
    /// Left and right, 48 000 times a second.
    pub fn audio(&mut self, pcm: &[i16], at: i64) -> R<()> {
        if self.waiting.0.is_empty() && !pcm.is_empty() {
            self.waiting.1 = at;
        }
        self.waiting.0.extend_from_slice(pcm);
        // Waiting here would hold up the pictures. What is left goes with the next part.
        if self.audio.as_ref().is_some_and(|a| unsafe { a.0.isReadyForMoreMediaData() }) { self.hand_over() } else { Ok(()) }
    }
    fn hand_over(&mut self) -> R<()> {
        let (pcm, at) = (std::mem::take(&mut self.waiting.0), self.waiting.1);
        let Some((input, format)) = self.audio.as_ref().filter(|_| !pcm.is_empty()) else { return Ok(()) };
        unsafe {
            let n = pcm.len() * 2;
            let mut d: *mut CMBlockBuffer = null_mut();
            CMBlockBuffer::create_with_memory_block(None, null_mut(), n, None, null(), 0, n, kCMBlockBufferAssureMemoryNowFlag, NonNull::from(&mut d));
            let d = CFRetained::from_raw(NonNull::new(d).ok_or("There is not enough memory for the sound")?);
            CMBlockBuffer::replace_data_bytes(NonNull::new(pcm.as_ptr() as *mut i16).unwrap().cast(), &d, 0, n);
            let mut b: *mut CMSampleBuffer = null_mut();
            CMAudioSampleBufferCreateReadyWithPacketDescriptions(None, &d, format, pcm.len() as isize / 2, CMTime::new(at * 48 / 10_000, 48_000), null(), NonNull::from(&mut b));
            let b = CFRetained::from_raw(NonNull::new(b).ok_or("The sound could not be written")?);
            if input.appendSampleBuffer(&b) { Ok(()) } else { Err(self.why()) }
        }
    }
    pub fn finish(mut self) -> R<()> {
        unsafe {
            self.video.markAsFinished();
            if let Some((a, _)) = &self.audio {
                self.wait(a)?;
            }
            self.hand_over()?;
            if let Some((a, _)) = &self.audio {
                a.markAsFinished();
            }
            self.writer.endSessionAtSourceTime(time(self.end));
            let (tx, rx): (Sender<()>, _) = channel();
            let done = RcBlock::new(move || { let _ = tx.send(()); });
            self.writer.finishWritingWithCompletionHandler(&done);
            let _ = rx.recv_timeout(Duration::from_secs(120));
            if self.writer.status() == AVAssetWriterStatus::Completed { Ok(()) } else { Err(self.why()) }
        }
    }
}
impl Drop for AvEncoder {
    fn drop(&mut self) {
        // Stopped by an error: what there is cannot be played.
        if unsafe { self.writer.status() } == AVAssetWriterStatus::Writing {
            unsafe { self.writer.cancelWriting() };
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// One track of a video, piece by piece
struct Track {
    reader: Retained<AVAssetReader>,
    out: Retained<AVAssetReaderTrackOutput>,
    next: Option<Sample>,
}
impl Track {
    fn open(asset: &AVURLAsset, kind: &AVMediaType, set: &NSDictionary<NSString, AnyObject>, from: i64) -> Option<Self> {
        unsafe {
            #[allow(deprecated)]
            let track = asset.tracksWithMediaType(kind).firstObject()?;
            let reader = AVAssetReader::assetReaderWithAsset_error(asset).ok()?;
            let out = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, Some(set));
            out.setAlwaysCopiesSampleData(false);
            reader.setTimeRange(CMTimeRange::new(time(from), kCMTimePositiveInfinity));
            reader.addOutput(&out);
            reader.startReading().then_some(Self { reader, out, next: None })
        }
    }
    /// The next part that has something in it
    fn step(&mut self, (w, h): (usize, usize)) {
        self.next = autoreleasepool(|_| loop {
            let b = unsafe { self.out.copyNextSampleBuffer() }?;
            let at = hundred_ns(unsafe { b.presentation_time_stamp() });
            if let Some(i) = unsafe { b.image_buffer() } {
                return Some(Sample::Video { time: at, nv12: planes(&i, w, h)? });
            }
            if let Some(d) = bytes(&b).filter(|d| !d.is_empty()) {
                return Some(Sample::Audio { time: at, pcm: d.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect() });
            }
        });
    }
    fn at(&self) -> i64 {
        match &self.next {
            Some(Sample::Video { time, .. } | Sample::Audio { time, .. }) => *time,
            None => i64::MAX,
        }
    }
}
fn planes(b: &CVPixelBuffer, w: usize, h: usize) -> Option<Vec<u8>> {
    let mut all = Vec::with_capacity(w * h * 3 / 2);
    unsafe {
        if CVPixelBufferGetWidth(b) < w || CVPixelBufferGetHeight(b) < h || CVPixelBufferLockBaseAddress(b, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
        for (plane, high) in [(0, h), (1, h / 2)] {
            let (at, line) = (CVPixelBufferGetBaseAddressOfPlane(b, plane) as *const u8, CVPixelBufferGetBytesPerRowOfPlane(b, plane));
            for r in 0..high {
                all.extend_from_slice(std::slice::from_raw_parts(at.add(r * line), w));
            }
        }
        CVPixelBufferUnlockBaseAddress(b, CVPixelBufferLockFlags::ReadOnly);
    }
    Some(all)
}

/// Reads a video from `from` (100 ns) on. Each track has its own reader, so that neither can wait for the other.
pub struct Reader {
    video: Track,
    audio: Option<Track>,
    size: (usize, usize),
}
unsafe impl Send for Reader {}

impl Reader {
    pub fn open(path: &Path, w: u32, h: u32, from: i64) -> R<Self> {
        unsafe {
            let asset = AVURLAsset::URLAssetWithURL_options(&file(path), None);
            let px = dict(&[(&cf(kCVPixelBufferPixelFormatTypeKey), num(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)), (&cf(kCVPixelBufferWidthKey), num(w)), (&cf(kCVPixelBufferHeightKey), num(h))]);
            let pcm = dict(&[
                (has(AVFormatIDKey), num(kAudioFormatLinearPCM)),
                (has(AVSampleRateKey), num(48_000)),
                (has(AVNumberOfChannelsKey), num(2)),
                (has(AVLinearPCMBitDepthKey), num(16)),
                (has(AVLinearPCMIsFloatKey), num(0)),
                (has(AVLinearPCMIsBigEndianKey), num(0)),
                (has(AVLinearPCMIsNonInterleaved), num(0)),
            ]);
            let size = (w as usize, h as usize);
            let mut video = Track::open(&asset, has(AVMediaTypeVideo), &px, from).ok_or("This video could not be read")?;
            video.step(size);
            let mut audio = Track::open(&asset, has(AVMediaTypeAudio), &pcm, from);
            if let Some(a) = audio.as_mut() {
                a.step(size);
            }
            Ok(Self { video, audio, size })
        }
    }
    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }
    pub fn next(&mut self) -> R<Option<Sample>> {
        let t = match self.audio.as_mut() {
            Some(a) if a.at() < self.video.at() => a,
            _ => &mut self.video,
        };
        let s = t.next.take();
        if s.is_some() {
            t.step(self.size);
        }
        if s.is_none() && unsafe { t.reader.status() } == AVAssetReaderStatus::Failed {
            return Err("This video could not be read to its end".into());
        }
        Ok(s)
    }
}
