//! Video editing: parts of recordings, each with its own speed and blurred rectangles, joined into one new MP4.
//! Shared by every system. Reading and writing video is in `platform`.
use crate::platform::{Encoder, Reader, Sample};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

type R<T> = Result<T, String>;
const SECOND: i64 = 10_000_000;
const RATE: i64 = 48_000;

#[derive(Clone, Debug, Deserialize)]
pub struct Part {
    pub id: i64,
    /// Thousandths of a second in the recording
    pub from: i64,
    pub to: i64,
    pub speed: f64,
    /// Left, top, width and height, as shares of the picture
    #[serde(default)]
    pub blur: Vec<[f64; 4]>,
}

/// What the edit needs to know about a recording.
pub struct Source {
    pub path: PathBuf,
    pub w: u32,
    pub h: u32,
}

/// Length of the finished video, in 100 ns.
pub fn length(parts: &[Part]) -> i64 {
    parts.iter().map(|p| ((p.to - p.from) as f64 * 10_000.0 / p.speed) as i64).sum()
}

/// Writes the edit to `out`, `w` × `h` at `fps`. `done` hears the share finished, from 0 to 1.
pub fn render(parts: &[Part], source: impl Fn(i64) -> R<Source>, out: &Path, (w, h): (u32, u32), fps: u32, stop: &AtomicBool, done: impl Fn(f64)) -> R<()> {
    if parts.is_empty() {
        return Err("There is nothing left to save".into());
    }
    let total = length(parts).max(1);
    let one = SECOND / fps as i64;
    let sources: Vec<Source> = parts.iter().map(|p| source(p.id)).collect::<R<_>>()?;
    let mut enc = Encoder::new(out, w, h, fps, true)?;
    let mut frame = Frame::black(w, h);
    let (mut start, mut n) = (0i64, 0i64);
    for (p, src) in parts.iter().zip(&sources) {
        let (from, to) = (p.from * 10_000, p.to * 10_000);
        let len = ((to - from) as f64 / p.speed) as i64;
        let mut reader = Reader::open(&src.path, src.w, src.h, from)?;
        let mut sound: Vec<i16> = Vec::new();
        // The newest picture at or before the moment that the next output frame shows.
        let mut shown: Option<Frame> = None;
        let sent = |enc: &mut Encoder, f: &Frame, n: &mut i64| -> R<()> {
            enc.video(&f.px, *n * one, one)?;
            *n += 1;
            Ok(())
        };
        let wanted = |n: i64| from + (((n * one) - start) as f64 * p.speed) as i64;
        loop {
            if stop.load(SeqCst) {
                return Err("Stopped.".into());
            }
            match reader.next()? {
                Some(Sample::Video { time, nv12 }) => {
                    if time >= to {
                        continue;
                    }
                    // Every output frame before this picture shows the one before it.
                    while n * one < start + len && wanted(n) < time {
                        let Some(f) = shown.as_ref() else { break };
                        sent(&mut enc, f, &mut n)?;
                    }
                    let mut f = Frame::fit(&nv12, src.w, src.h, w, h);
                    for b in &p.blur {
                        f.blur(*b, (src.w, src.h), (w, h));
                    }
                    shown = Some(f);
                    done(((n * one) as f64 / total as f64).min(1.0));
                }
                Some(Sample::Audio { time, pcm }) => {
                    // Cut at the exact sample, in pairs of left and right.
                    let first = (time * RATE / SECOND) * 2;
                    let (a, b) = ((from * RATE / SECOND) * 2, (to * RATE / SECOND) * 2);
                    let skip = (a - first).clamp(0, pcm.len() as i64) as usize;
                    let keep = (b - first).clamp(0, pcm.len() as i64) as usize;
                    if skip < keep {
                        sound.extend_from_slice(&pcm[skip..keep]);
                    }
                }
                None => break,
            }
        }
        if let Some(f) = shown.as_ref().or(Some(&frame)) {
            while n * one < start + len {
                sent(&mut enc, f, &mut n)?;
            }
        }
        if let Some(f) = shown {
            frame = f;
        }
        let pairs = (len * RATE / SECOND) as usize;
        let sound = stretch(&sound, pairs);
        if enc.has_audio() && !sound.is_empty() {
            for (i, chunk) in sound.chunks(RATE as usize / 10 * 2).enumerate() {
                enc.audio(chunk, start + i as i64 * SECOND / 10)?;
            }
        }
        start += len;
        done((start as f64 / total as f64).min(1.0));
    }
    enc.finish()
}

/// Makes stereo sound `pairs` long, which plays it faster or slower. Missing sound becomes silence.
pub fn stretch(pcm: &[i16], pairs: usize) -> Vec<i16> {
    let have = pcm.len() / 2;
    if have == 0 {
        return vec![0; pairs * 2];
    }
    if have == pairs {
        return pcm[..pairs * 2].to_vec();
    }
    let k = have as f64 / pairs.max(1) as f64;
    let mut out = Vec::with_capacity(pairs * 2);
    for i in 0..pairs {
        let at = i as f64 * k;
        let (j, f) = (at as usize, at.fract());
        for c in 0..2 {
            let a = pcm[(j.min(have - 1)) * 2 + c] as f64;
            let b = pcm[((j + 1).min(have - 1)) * 2 + c] as f64;
            out.push((a + (b - a) * f) as i16);
        }
    }
    out
}

/// One NV12 picture: all the brightness values, then color values for each 2 × 2 block.
#[derive(Clone)]
pub struct Frame {
    pub px: Vec<u8>,
    w: usize,
    h: usize,
}

impl Frame {
    pub fn black(w: u32, h: u32) -> Self {
        let (w, h) = (w as usize, h as usize);
        let mut px = vec![16u8; w * h * 3 / 2];
        px[w * h..].fill(128);
        Self { px, w, h }
    }

    /// Scales a picture into `w` × `h`, keeping its shape, with black bars where it does not fill.
    pub fn fit(src: &[u8], sw: u32, sh: u32, w: u32, h: u32) -> Self {
        if (sw, sh) == (w, h) && src.len() >= (w * h * 3 / 2) as usize {
            return Self { px: src[..(w * h * 3 / 2) as usize].to_vec(), w: w as usize, h: h as usize };
        }
        let mut f = Self::black(w, h);
        let k = (w as f64 / sw as f64).min(h as f64 / sh as f64);
        let (fw, fh) = (((sw as f64 * k) as usize) & !1, ((sh as f64 * k) as usize) & !1);
        let (ox, oy) = (((w as usize - fw) / 2) & !1, ((h as usize - fh) / 2) & !1);
        let (sw, sh) = (sw as usize, sh as usize);
        for y in 0..fh {
            let sy = (y * sh / fh).min(sh - 1);
            for x in 0..fw {
                f.px[(oy + y) * f.w + ox + x] = src[sy * sw + (x * sw / fw).min(sw - 1)];
            }
        }
        let (src_uv, uv) = (sw * sh, f.w * f.h);
        for y in 0..fh / 2 {
            let sy = (y * sh / fh).min(sh / 2 - 1);
            for x in 0..fw / 2 {
                let sx = (x * sw / fw).min(sw / 2 - 1);
                let o = uv + (oy / 2 + y) * f.w + (ox / 2 + x) * 2;
                let s = src_uv + sy * sw + sx * 2;
                f.px[o] = src[s];
                f.px[o + 1] = src[s + 1];
            }
        }
        f
    }

    /// Covers a rectangle of the source picture with large blocks of its average colors.
    pub fn blur(&mut self, [l, t, bw, bh]: [f64; 4], (sw, sh): (u32, u32), _: (u32, u32)) {
        // Where the source picture lies in this one.
        let k = (self.w as f64 / sw as f64).min(self.h as f64 / sh as f64);
        let (fw, fh) = (sw as f64 * k, sh as f64 * k);
        let (ox, oy) = ((self.w as f64 - fw) / 2.0, (self.h as f64 - fh) / 2.0);
        let x0 = ((ox + l * fw) as usize).min(self.w) & !1;
        let y0 = ((oy + t * fh) as usize).min(self.h) & !1;
        let x1 = ((ox + (l + bw) * fw).ceil() as usize).min(self.w);
        let y1 = ((oy + (t + bh) * fh).ceil() as usize).min(self.h);
        let block = (((self.h as f64 / 45.0).max(6.0)) as usize + 1) & !1;
        let mut by = y0;
        while by < y1 {
            let mut bx = x0;
            let ey = (by + block).min(y1);
            while bx < x1 {
                let ex = (bx + block).min(x1);
                let (mut sum, mut n) = (0u64, 0u64);
                for y in by..ey {
                    for x in bx..ex {
                        sum += self.px[y * self.w + x] as u64;
                        n += 1;
                    }
                }
                let avg = (sum / n.max(1)) as u8;
                for y in by..ey {
                    self.px[y * self.w + bx..y * self.w + ex].fill(avg);
                }
                let uv = self.w * self.h;
                let (mut su, mut sv, mut m) = (0u64, 0u64, 0u64);
                for y in by / 2..ey.div_ceil(2) {
                    for x in bx / 2..ex.div_ceil(2) {
                        su += self.px[uv + y * self.w + x * 2] as u64;
                        sv += self.px[uv + y * self.w + x * 2 + 1] as u64;
                        m += 1;
                    }
                }
                let (u, v) = ((su / m.max(1)) as u8, (sv / m.max(1)) as u8);
                for y in by / 2..ey.div_ceil(2) {
                    for x in bx / 2..ex.div_ceil(2) {
                        self.px[uv + y * self.w + x * 2] = u;
                        self.px[uv + y * self.w + x * 2 + 1] = v;
                    }
                }
                bx = ex;
            }
            by = ey;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_keeps_length_and_ends() {
        let pcm: Vec<i16> = (0..2000).map(|i| (i / 2) as i16).collect();
        let fast = stretch(&pcm, 500);
        assert_eq!(fast.len(), 1000);
        assert_eq!((fast[0], fast[1]), (0, 0));
        assert!(fast[998] > 990);
        assert_eq!(stretch(&[], 10), vec![0; 20]);
        assert_eq!(stretch(&pcm, 1000), pcm);
    }

    #[test]
    fn fit_letterboxes_and_keeps_same_size() {
        let src = Frame::black(64, 32);
        let mut white = src.clone();
        white.px[..64 * 32].fill(235);
        let same = Frame::fit(&white.px, 64, 32, 64, 32);
        assert_eq!(same.px, white.px);
        // A wide picture in a square: bars above and below.
        let f = Frame::fit(&white.px, 64, 32, 64, 64);
        assert_eq!(f.px[0], 16);
        assert_eq!(f.px[32 * 64 + 32], 235);
        assert_eq!(f.px[63 * 64], 16);
    }

    #[test]
    fn blur_averages_inside_only() {
        let (w, h) = (64u32, 64u32);
        let mut f = Frame::black(w, h);
        for (i, p) in f.px[..(w * h) as usize].iter_mut().enumerate() {
            *p = if i % 2 == 0 { 0 } else { 200 };
        }
        let before = f.px.clone();
        f.blur([0.5, 0.5, 0.5, 0.5], (w, h), (w, h));
        assert_eq!(f.px[0..32], before[0..32]);
        let inside = f.px[40 * 64 + 40];
        assert!((90..=110).contains(&inside), "{inside}");
    }

    #[test]
    fn length_follows_speed() {
        let p = |from, to, speed| Part { id: 1, from, to, speed, blur: vec![] };
        assert_eq!(length(&[p(0, 2000, 1.0), p(2000, 6000, 2.0)]), 4 * SECOND);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod render_tests {
    use super::*;

    /// A whole edit of a real file: two parts, one faster and one with a blurred box. Prints how long it took.
    #[test]
    fn renders_a_real_edit() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("in.mp4");
        let made = std::process::Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=1280x720:rate=30:duration=6", "-f", "lavfi", "-i", "sine=frequency=440:duration=6", "-pix_fmt", "yuv420p", "-shortest"]).arg(&src).status();
        if !made.is_ok_and(|s| s.success()) {
            return println!("no ffmpeg here");
        }
        let out = d.path().join("out.mp4");
        let parts = [Part { id: 1, from: 0, to: 3000, speed: 1.0, blur: vec![[0.1, 0.1, 0.3, 0.3]] }, Part { id: 1, from: 3000, to: 6000, speed: 2.0, blur: vec![] }];
        let shares = std::sync::Mutex::new(vec![]);
        let t = std::time::Instant::now();
        render(&parts, |_| Ok(Source { path: src.clone(), w: 1280, h: 720 }), &out, (1280, 720), 30, &AtomicBool::new(false), |s| shares.lock().unwrap().push(s)).unwrap();
        println!("6 s of 720p edited to 4.5 s in {:?}", t.elapsed());
        let shares = shares.into_inner().unwrap();
        assert!(shares.windows(2).all(|w| w[0] <= w[1]) && *shares.last().unwrap() > 0.95);
        let probe = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(&out).output().unwrap();
        let secs: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().unwrap();
        assert!((secs - 4.5).abs() < 0.3, "{secs}");
    }
}
