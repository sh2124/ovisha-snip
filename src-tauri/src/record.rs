//! The recording itself: frames and sound on one clock, written to an MP4.
use crate::audio::Mixer;
use crate::platform::{self, Encoder, Grabber};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

pub const FPS: u32 = 30;
const SECOND: i64 = 10_000_000;

#[derive(Clone, Debug)]
pub struct Target {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    /// Follow this window when it moves
    pub window: Option<i64>,
    /// From the corner of the window to the corner of the area. Not zero when a part of the window was off the screen.
    pub shift: (i32, i32),
    pub full: bool,
}

#[derive(Default)]
pub struct Control {
    pub paused: AtomicBool,
    pub stop: AtomicBool,
    pub grab: AtomicBool,
    pub millis: AtomicU64,
}

pub struct Options {
    pub mic: bool,
    pub system: bool,
    pub pointer: bool,
    pub clicks: bool,
    pub zoom: bool,
}

pub struct Done {
    pub first: RgbaImage,
    pub millis: u64,
    pub w: u32,
    pub h: u32,
}

/// Video needs even sizes, and the Windows encoder takes at most 4096 x 2304.
pub fn size(w: u32, h: u32) -> (u32, u32) {
    let k = (4096.0 / w as f64).min(2304.0 / h as f64).min(1.0);
    let even = |v: u32| ((v as f64 * k) as u32 & !1).max(2);
    (even(w), even(h))
}

/// To the colours that video uses (BT.709, NV12). Large pictures are split over the processor's cores.
pub fn to_nv12(bgra: &[u8], w: usize, h: usize, out: &mut Vec<u8>) {
    out.resize(w * h * 3 / 2, 0);
    let (luma, chroma) = out.split_at_mut(w * h);
    let parts = if w * h >= 1 << 20 { std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) } else { 1 };
    // Bands of an even number of rows, so that each band has whole rows of colour.
    let band = (h / 2).div_ceil(parts) * 2;
    if parts == 1 || band == 0 {
        return nv12_band(bgra, w, luma, chroma);
    }
    std::thread::scope(|s| {
        for ((src, y), c) in bgra.chunks(band * w * 4).zip(luma.chunks_mut(band * w)).zip(chroma.chunks_mut(band / 2 * w)) {
            s.spawn(move || nv12_band(src, w, y, c));
        }
    });
}

fn nv12_band(bgra: &[u8], w: usize, luma: &mut [u8], chroma: &mut [u8]) {
    for (row, y) in bgra.chunks_exact(w * 4).zip(luma.chunks_exact_mut(w)) {
        for (p, o) in row.chunks_exact(4).zip(y) {
            *o = ((16 * p[0] as u32 + 157 * p[1] as u32 + 47 * p[2] as u32 + 4224) >> 8) as u8;
        }
    }
    for (rows, c) in bgra.chunks_exact(w * 8).zip(chroma.chunks_exact_mut(w)) {
        let (top, low) = rows.split_at(w * 4);
        for ((a, b), o) in top.chunks_exact(8).zip(low.chunks_exact(8)).zip(c.chunks_exact_mut(2)) {
            let m = |i: usize| a[i] as i32 + a[i + 4] as i32 + b[i] as i32 + b[i + 4] as i32;
            let (b, g, r) = (m(0), m(1), m(2));
            o[0] = ((112 * b - 86 * g - 26 * r + (128 << 10) + 512) >> 10) as u8;
            o[1] = ((-10 * b - 102 * g + 112 * r + (128 << 10) + 512) >> 10) as u8;
        }
    }
}

/// Time spent in each part of a recording, to find what is slow.
#[derive(Default)]
struct Spent {
    grab: Duration,
    zoom: Duration,
    convert: Duration,
    encode: Duration,
    frames: u64,
    /// Frames that came later than their time, so the one before was shown longer
    late: u64,
    /// The system woke us later than asked
    overslept: Duration,
    sound: Duration,
    /// Frames that were the same as the one before, so that nothing had to be worked out again
    same: u64,
}

impl Spent {
    fn report(&self, total: Duration, w: u32, h: u32) -> String {
        let avg = |d: Duration| format!("{:.1} ms", d.as_secs_f64() * 1000.0 / self.frames.max(1) as f64);
        format!("{w}x{h}, {} frames, {} late, {} without a change; per frame: copy {}, zoom {}, colours {}, encoder {}, sound {}, overslept {}; {:.1} s", self.frames, self.late, self.same, avg(self.grab), avg(self.zoom), avg(self.convert), avg(self.encode), avg(self.sound), avg(self.overslept), total.as_secs_f64())
    }
}

pub fn to_image(bgra: &[u8], w: u32, h: u32) -> RgbaImage {
    let px = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    RgbaImage::from_raw(w, h, px).expect("the size matches")
}

pub fn record(t: &Target, o: &Options, c: &Control, path: &PathBuf, warn: impl Fn(&str), frame: impl Fn(RgbaImage, u64), fixed: impl Fn() -> Vec<crate::zoom::Fixed>) -> Result<Done, String> {
    let ready = Instant::now();
    let (w, h) = size(t.w, t.h);
    let full = if (w, h) == (t.w & !1, t.h & !1) { (w, h) } else { (t.w, t.h) };
    let mut grab = Grabber::new([t.x, t.y], full, (w, h), o.pointer)?;
    let (sound, missing) = Mixer::open(o.mic, o.system);
    if !missing.is_empty() {
        warn(&missing.join(" and "));
    }
    let with_sound = o.mic || o.system;
    let mut enc = Encoder::new(path, w, h, FPS, with_sound)?;
    if with_sound && !enc.has_audio() && missing.is_empty() {
        warn("sound encoder");
    }
    let with_sound = enc.has_audio();
    crate::timing::note("getting ready to record", ready.elapsed(), if with_sound { "with sound" } else { "no sound" });
    let (mut zoom, mut held, mut large, mut clean) = (crate::zoom::Zoom::default(), false, vec![], Vec::<u8>::new());
    let (mut nv12, mut first, mut last) = (vec![], None, None::<i64>);
    let (mut x, mut y) = (t.x, t.y);
    // The last frame was made from an enlarged picture
    let mut near = false;
    let mut samples = 0i64;
    let mut paused = Duration::ZERO;
    let mut spent = Spent::default();
    sound.clear();
    let start = Instant::now();
    loop {
        if c.paused.load(SeqCst) {
            let from = Instant::now();
            while c.paused.load(SeqCst) && !c.stop.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(15));
            }
            paused += from.elapsed();
            sound.clear();
        }
        let now = start.elapsed() - paused;
        let n = (now.as_micros() as i64 * FPS as i64) / 1_000_000;
        if last.is_some_and(|l| n <= l) {
            let next = Duration::from_micros(((last.unwrap() + 1) * 1_000_000 / FPS as i64) as u64);
            let (nap, slept) = (next.saturating_sub(now).clamp(Duration::from_millis(1), Duration::from_millis(40)), Instant::now());
            std::thread::sleep(nap);
            spent.overslept += slept.elapsed().saturating_sub(nap);
            if !c.stop.load(SeqCst) {
                continue;
            }
        }
        let mut closed = false;
        if let Some(id) = t.window {
            match platform::window_at(id) {
                Some(Some(p)) => (x, y) = (p.0 + t.shift.0, p.1 + t.shift.1),
                Some(None) => {} // minimised: keep recording the same place
                None => closed = true,
            }
        }
        let n = n.max(last.map_or(0, |l| l + 1));
        if last.is_some_and(|l| n > l + 1) {
            spent.late += 1;
        }
        let took = Instant::now();
        // Asked before the grab, which also looks at the button.
        let mouse = if o.zoom { platform::mouse() } else { None };
        let (mut px, mut same) = grab.grab(x, y, o.pointer, o.clicks);
        same &= !near && !nv12.is_empty();
        near = false;
        spent.grab += took.elapsed();
        let took = Instant::now();
        if o.zoom {
            let part = |v: i32, from: i32, size: u32| (v - from) as f32 / size as f32;
            let down = mouse.filter(|m| m.2).map(|m| (part(m.0, x, t.w), part(m.1, y, t.h))).filter(|p| (0.0..1.0).contains(&p.0) && (0.0..1.0).contains(&p.1));
            // While the button is held it follows, as when something is dragged.
            let news = down.filter(|_| !held || n % 6 == 0);
            held = down.is_some();
            if let Some(r) = zoom.next(n as f32 / FPS as f32, (n - last.unwrap_or(n - 1)) as f32 / FPS as f32, news) {
                let k = w as f32 / t.w as f32;
                let s = |v: i32| (v as f32 * k) as i32;
                let parts: Vec<_> = fixed().into_iter().map(|[cx, cy, hw, hh, cr]| [s(cx - x), s(cy - y), s(hw), s(hh), s(cr)]).collect();
                let from = if parts.is_empty() {
                    px
                } else {
                    clean.clear();
                    clean.extend_from_slice(px);
                    for p in &parts {
                        crate::zoom::cover(&mut clean, w as usize, h as usize, *p);
                    }
                    &clean
                };
                crate::zoom::enlarge(from, w as usize, h as usize, r, &mut large);
                for p in parts {
                    crate::zoom::keep(px, &mut large, w as usize, h as usize, p);
                }
                px = &large;
                (near, same) = (true, false);
            }
        }
        spent.zoom += took.elapsed();
        let took = Instant::now();
        // On a still screen the colours are right already. The video gets a frame all the same.
        if same {
            spent.same += 1;
        } else {
            to_nv12(px, w as usize, h as usize, &mut nv12);
        }
        spent.convert += took.elapsed();
        if first.is_none() {
            first = Some(to_image(px, w, h));
        }
        let ms = n as u64 * 1000 / FPS as u64;
        if c.grab.swap(false, SeqCst) {
            frame(to_image(px, w, h), ms);
        }
        let took = Instant::now();
        enc.video(&nv12, n * SECOND / FPS as i64, SECOND / FPS as i64)?;
        spent.encode += took.elapsed();
        spent.frames += 1;
        last = Some(n);
        c.millis.store(ms, SeqCst);
        if with_sound {
            let want = (n + 1) * 48000 / FPS as i64 - samples;
            let took = Instant::now();
            let pcm = sound.take(want.max(0) as usize);
            enc.audio(&pcm, samples * SECOND / 48000)?;
            spent.sound += took.elapsed();
            samples += want.max(0);
        }
        if closed || c.stop.load(SeqCst) {
            break;
        }
    }
    let took = Instant::now();
    enc.finish()?;
    crate::timing::note("recording", start.elapsed(), &spent.report(start.elapsed(), w, h));
    crate::timing::note("finishing the file", took.elapsed(), "");
    Ok(Done { first: first.ok_or("Nothing was recorded")?, millis: (last.unwrap_or(0) as u64 + 1) * 1000 / FPS as u64, w, h })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_even_and_fit_the_encoder() {
        assert_eq!((size(641, 481), size(1920, 1080)), ((640, 480), (1920, 1080)));
        let (w, h) = size(5120, 1440);
        assert!(w <= 4096 && h % 2 == 0 && (w as f32 / h as f32 - 5120.0 / 1440.0).abs() < 0.01);
    }

    #[test]
    fn colours_are_right() {
        let mut o = vec![];
        let one = |p: [u8; 4], o: &mut Vec<u8>| {
            to_nv12(&p.repeat(4), 2, 2, o);
            [o[0], o[4], o[5]]
        };
        let near = |a: [u8; 3], b: [u8; 3]| assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2), "{a:?} {b:?}");
        assert_eq!(one([255, 255, 255, 0], &mut o), [235, 128, 128]);
        near(one([0, 0, 0, 0], &mut o), [16, 128, 128]);
        near(one([0, 0, 255, 0], &mut o), [63, 102, 240]);
        near(one([255, 0, 0, 0], &mut o), [32, 240, 118]);
    }

    #[test]
    fn colours_split_over_cores_match() {
        let (w, h) = (1922, 1082);
        let px: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        let (mut one, mut many) = (vec![0; w * h * 3 / 2], vec![]);
        let (y, c) = one.split_at_mut(w * h);
        nv12_band(&px, w, y, c);
        let t = Instant::now();
        to_nv12(&px, w, h, &mut many);
        println!("colours for {w}x{h}: {:?}", t.elapsed());
        assert!(one == many);
    }

    /// Records the real screen for a moment, trims it, and checks the files.
    #[test]
    fn records_and_trims() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a.mp4"), d.path().join("b.mp4"));
        let c = Control::default();
        let (done, stopped) = std::thread::scope(|s| {
            let stop = s.spawn(|| {
                // Counted from the first picture: a slow machine needs seconds to get the encoder and the sound ready.
                let end = Instant::now() + Duration::from_secs(30);
                while c.millis.load(SeqCst) == 0 && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(2));
                }
                std::thread::sleep(Duration::from_millis(1700));
                c.stop.store(true, SeqCst);
                c.millis.load(SeqCst)
            });
            let t = Target { x: 60, y: 100, w: 401, h: 300, window: None, shift: (0, 0), full: false };
            let done = record(&t, &Options { mic: true, system: true, pointer: true, clicks: true, zoom: true }, &c, &a, |m| println!("no {m}"), |_, _| {}, || vec![[100, 150, 30, 30, 30]]).unwrap();
            (done, stop.join().unwrap())
        });
        println!("{} ms, {} bytes", done.millis, std::fs::metadata(&a).unwrap().len());
        // As long as it ran, apart from the frame that was being made when it stopped.
        assert!(stopped >= 1500 && (stopped - 50..stopped + 1500).contains(&done.millis), "stopped at {stopped} ms, the file has {} ms", done.millis);
        assert_eq!((done.w, done.h), (400, 300));
        platform::trim(&a, &b, 400, 300, FPS, SECOND / 2, SECOND * 3 / 2).unwrap();
        assert!(std::fs::metadata(&b).unwrap().len() > 2000);
        if let Ok(keep) = std::env::var("SNIP_TEST_OUT") {
            std::fs::copy(&a, format!("{keep}/a.mp4")).unwrap();
            std::fs::copy(&b, format!("{keep}/b.mp4")).unwrap();
        }
    }
}
