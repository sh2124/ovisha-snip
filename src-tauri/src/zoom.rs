//! Moves in on clicks while recording.

const IN: f32 = 1.7;
/// Seconds that it stays after the last click
const STAY: f32 = 1.9;

#[derive(Default)]
pub struct Zoom {
    /// 0 is the whole picture, 1 is all the way in
    level: f32,
    /// The middle, as a part of the picture
    at: (f32, f32),
    to: (f32, f32),
    click: Option<f32>,
}

fn soft(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl Zoom {
    /// `now` and `step` are in seconds, `click` is a part of the picture. Answers left, top, width and height to show, also as parts.
    pub fn next(&mut self, now: f32, step: f32, click: Option<(f32, f32)>) -> Option<[f32; 4]> {
        if let Some(p) = click {
            if self.level == 0.0 {
                self.at = p;
            }
            self.to = p;
            self.click = Some(now);
        }
        let on = self.click.is_some_and(|c| now - c < STAY);
        self.level = if on { (self.level + step / 0.45).min(1.0) } else { (self.level - step / 0.6).max(0.0) };
        if self.level == 0.0 {
            return None;
        }
        let k = 1.0 - (-step * 6.0).exp();
        self.at = (self.at.0 + (self.to.0 - self.at.0) * k, self.at.1 + (self.to.1 - self.at.1) * k);
        let size = 1.0 / (1.0 + (IN - 1.0) * soft(self.level));
        let edge = |c: f32| (c - size / 2.0).clamp(0.0, 1.0 - size);
        Some([edge(self.at.0), edge(self.at.1), size, size])
    }
}

/// Enlarges a part of a picture with four bytes for each pixel.
pub fn enlarge(src: &[u8], w: usize, h: usize, part: [f32; 4], out: &mut Vec<u8>) {
    out.resize(w * h * 4, 0);
    const ONE: f32 = 65536.0;
    let (x0, y0) = ((part[0] * w as f32 * ONE) as i64, (part[1] * h as f32 * ONE) as i64);
    let (dx, dy) = ((part[2] * ONE) as i64, (part[3] * ONE) as i64);
    let each = h.div_ceil(4).max(1);
    std::thread::scope(|s| {
        for (n, rows) in out.chunks_mut(each * w * 4).enumerate() {
            s.spawn(move || {
                for (i, row) in rows.chunks_exact_mut(w * 4).enumerate() {
                    let y = y0 + dy * (n * each + i) as i64;
                    let (a, fy) = (((y >> 16) as usize).min(h - 1), (y >> 8 & 255) as u32);
                    let b = (a + 1).min(h - 1);
                    let (up, low) = (&src[a * w * 4..][..w * 4], &src[b * w * 4..][..w * 4]);
                    let mut x = x0;
                    for o in row.chunks_exact_mut(4) {
                        let (l, fx) = (((x >> 16) as usize).min(w - 1), (x >> 8 & 255) as u32);
                        let r = (l + 1).min(w - 1);
                        for c in 0..3 {
                            let t = up[l * 4 + c] as u32 * (256 - fx) + up[r * 4 + c] as u32 * fx;
                            let u = low[l * 4 + c] as u32 * (256 - fx) + low[r * 4 + c] as u32 * fx;
                            o[c] = ((t * (256 - fy) + u * fy) >> 16) as u8;
                        }
                        x += dx;
                    }
                }
            });
        }
    });
}

/// A part that does not move: its middle, half its width and height, and how round its corners are, in pixels.
pub type Fixed = [i32; 5];

/// The first and last pixel of the part in this line
fn line([cx, cy, hw, hh, r]: Fixed, y: i32, w: usize) -> (usize, usize) {
    let into = ((y - cy).abs() - (hh - r)).max(0);
    let half = hw - r + ((r * r - into * into).max(0) as f32).sqrt() as i32;
    ((cx - half).clamp(0, w as i32) as usize, (cx + half).clamp(0, w as i32) as usize)
}

/// Paints the part over with the colours beside it, so that it does not also show up enlarged.
pub fn cover(px: &mut [u8], w: usize, h: usize, part: Fixed) {
    let [cx, cy, hw, hh, r] = part;
    // A little more, for the soft edge
    let part = [cx, cy, hw + 3, hh + 3, r + 3];
    for y in (cy - hh - 3).max(0)..(cy + hh + 3).min(h as i32) {
        let (a, b) = line(part, y, w);
        let row = &mut px[y as usize * w * 4..][..w * 4];
        let at = |row: &[u8], x: usize| [row[x * 4] as i32, row[x * 4 + 1] as i32, row[x * 4 + 2] as i32];
        let (left, right) = match (a > 0, b < w) {
            (true, true) => (at(row, a - 1), at(row, b)),
            (true, false) => (at(row, a - 1), at(row, a - 1)),
            (false, true) => (at(row, b), at(row, b)),
            _ => continue,
        };
        for x in a..b {
            for c in 0..3 {
                row[x * 4 + c] = (left[c] + (right[c] - left[c]) * (x - a) as i32 / (b - a) as i32) as u8;
            }
        }
    }
}

/// Puts a part of the untouched picture back, so that the camera and the shortcuts keep their place and size.
pub fn keep(src: &[u8], out: &mut [u8], w: usize, h: usize, part: Fixed) {
    let [_, cy, _, hh, _] = part;
    for y in (cy - hh).max(0)..(cy + hh).min(h as i32) {
        let (a, b) = line(part, y, w);
        if a < b {
            let at = y as usize * w;
            out[(at + a) * 4..(at + b) * 4].copy_from_slice(&src[(at + a) * 4..(at + b) * 4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_in_and_comes_back() {
        let (mut z, step) = (Zoom::default(), 1.0 / 30.0);
        assert_eq!(z.next(0.0, step, None), None);
        z.next(0.1, step, Some((0.9, 0.5)));
        let mut last = [0.0, 0.0, 1.0, 1.0];
        for i in 1..40 {
            let r = z.next(0.1 + i as f32 * step, step, None).unwrap();
            assert!(r[2] <= last[2] + 1e-6 && r[0] >= 0.0 && r[0] + r[2] <= 1.0001);
            last = r;
        }
        assert!((last[2] - 1.0 / IN).abs() < 0.001 && last[0] + last[2] > 0.999, "{last:?}");
        assert!((40..120).any(|i| z.next(0.1 + i as f32 * step, step, None).is_none()));
    }

    #[test]
    fn enlarges_the_right_part() {
        let (w, h) = (80, 60);
        let src: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 3) as u8, (i / w * 4) as u8, 7, 0]).collect();
        let mut out = vec![];
        enlarge(&src, w, h, [0.0, 0.0, 1.0, 1.0], &mut out);
        assert!(src.chunks(4).zip(out.chunks(4)).all(|(a, b)| a[..3] == b[..3]));
        enlarge(&src, w, h, [0.5, 0.5, 0.5, 0.5], &mut out);
        assert_eq!((out[0], out[1]), (120, 120));
        let end = &out[out.len() - 4..];
        assert!(end[0] >= 235 && end[1] >= 234, "{end:?}");
        keep(&src, &mut out, w, h, [0, 0, 10, 10, 10]);
        assert_eq!(out[..3], src[..3]);
        keep(&src, &mut out, w, h, [75, 55, 30, 12, 5]);
        assert_eq!(out[(50 * w + 60) * 4..][..3], src[(50 * w + 60) * 4..][..3]);
    }

    #[test]
    fn the_camera_does_not_show_twice() {
        let (w, h) = (100usize, 80usize);
        // White, with a red camera in the corner
        let mut px = vec![255u8; w * h * 4];
        let part = [20, 60, 14, 14, 14];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                if (x - 20).pow(2) + (y - 60).pow(2) <= 14 * 14 {
                    px[(y as usize * w + x as usize) * 4..][..3].copy_from_slice(&[0, 0, 255]);
                }
            }
        }
        let red = |p: &[u8]| p.chunks_exact(4).filter(|c| c[0] < 128).count();
        let (before, mut clean, mut out) = (red(&px), px.clone(), vec![]);
        cover(&mut clean, w, h, part);
        assert_eq!(red(&clean), 0);
        enlarge(&clean, w, h, [0.0, 0.4, 0.6, 0.6], &mut out);
        keep(&px, &mut out, w, h, part);
        let after = red(&out);
        assert!(after <= before && after > before * 9 / 10, "{before} {after}");
        // Parts outside the picture, and as wide as it
        cover(&mut clean, w, h, [-5, 200, 30, 30, 30]);
        cover(&mut clean, w, h, [50, 40, 80, 20, 0]);
    }
}
