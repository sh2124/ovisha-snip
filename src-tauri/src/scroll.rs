//! Scrolling capture: turns the wheel over an area and joins what appears into one long picture.
use crate::record::{Control, Target};
use crate::*;

const PARTS: usize = 64;
/// The scroll bar is at the right edge. It moves the other way, so that part is not compared.
const COMPARED: usize = PARTS - 4;
/// Longer pictures are too much for most programs to paste.
const LONGEST: usize = 24_000;

/// The brightness along one row of pixels.
type Row = [u8; PARTS];

fn rows(img: &RgbaImage) -> Vec<Row> {
    let w = img.width() as usize;
    img.as_raw()
        .chunks_exact(w * 4)
        .map(|r| {
            let mut sum = [0u32; PARTS];
            let mut n = [0u32; PARTS];
            for (x, p) in r.chunks_exact(4).enumerate() {
                let i = x * PARTS / w;
                sum[i] += (p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10;
                n[i] += 1;
            }
            std::array::from_fn(|i| (sum[i] / n[i].max(1)) as u8)
        })
        .collect()
}
fn same(a: &Row, b: &Row) -> bool {
    a[..COMPARED].iter().zip(&b[..COMPARED]).all(|(x, y)| x.abs_diff(*y) <= 2)
}
/// Has something on it. Empty rows look alike everywhere, so they prove nothing.
fn busy(a: &Row) -> bool {
    let (lo, hi) = a[..COMPARED].iter().fold((255, 0), |(l, h), v| (l.min(*v), h.max(*v)));
    hi - lo > 5
}

#[derive(Debug, PartialEq)]
pub enum Moved {
    /// The same picture: this is the end
    Not,
    By(usize),
    /// Nothing fits: it scrolled too far, or everything changed
    Lost,
}

/// How far `b` has scrolled down compared to `a`, and how many rows at the bottom stay in place.
fn compare(a: &[Row], b: &[Row], expect: usize) -> (Moved, usize) {
    let h = a.len();
    let top = a.iter().zip(b).take_while(|(x, y)| same(x, y)).count();
    if top == h {
        return (Moved::Not, 0);
    }
    let bottom = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| same(x, y)).count();
    let (a, b) = (&a[top..h - bottom], &b[top..h - bottom]);
    let n = a.len();
    let full: Vec<bool> = b.iter().map(busy).collect();
    let mut best: Option<(f32, usize)> = None;
    for d in 1..n {
        let (mut all, mut good, mut bad) = (0, 0, 0);
        for i in 0..n - d {
            if full[i] || busy(&a[i + d]) {
                all += 1;
                if same(&b[i], &a[i + d]) { good += 1 } else { bad += 1 }
                if bad > 12 && bad * 6 > n - d {
                    break;
                }
            }
        }
        let score = good as f32 / all.max(1) as f32;
        if good >= 8 && score > 0.85 {
            let better = best.is_none_or(|(s, at)| score > s + 0.01 || (score > s - 0.01 && d.abs_diff(expect) < at.abs_diff(expect)));
            if better {
                best = Some((score, d));
            }
        }
    }
    (best.map_or(Moved::Lost, |x| Moved::By(x.1)), bottom)
}

pub struct Long {
    w: usize,
    px: Vec<u8>,
    last: Vec<Row>,
}

impl Long {
    pub fn new(first: &RgbaImage) -> Self {
        Self { w: first.width() as usize, px: first.as_raw().clone(), last: rows(first) }
    }
    pub fn height(&self) -> usize {
        self.px.len() / self.w / 4
    }
    /// `expect` helps to choose when a pattern repeats. It may be 0.
    pub fn add(&mut self, next: &RgbaImage, expect: usize) -> Moved {
        let r = rows(next);
        if r.len() != self.last.len() || next.width() as usize != self.w {
            return Moved::Lost;
        }
        let (m, bottom) = compare(&self.last, &r, expect);
        if let Moved::By(d) = m {
            // A bar that stays at the bottom is taken off and comes back under the new part.
            let line = self.w * 4;
            self.px.truncate(self.px.len() - bottom * line);
            self.px.extend_from_slice(&next.as_raw()[(r.len() - bottom - d) * line..]);
            self.last = r;
        }
        m
    }
    pub fn finish(self) -> Option<RgbaImage> {
        let h = self.height() as u32;
        RgbaImage::from_raw(self.w as u32, h, self.px)
    }
}

/// Waits until nothing moves any more. Many programs scroll smoothly.
fn still(t: &Target) -> R<RgbaImage> {
    std::thread::sleep(Duration::from_millis(110));
    let mut old = platform::capture(t.x, t.y, t.w, t.h)?;
    for _ in 0..14 {
        std::thread::sleep(Duration::from_millis(55));
        let new = platform::capture(t.x, t.y, t.w, t.h)?;
        if new.as_raw() == old.as_raw() {
            break;
        }
        old = new;
    }
    Ok(old)
}

/// Runs until the end of the page, or until the person chooses Done.
pub fn run(t: &Target, control: &Control, grown: impl Fn(usize)) -> R<RgbaImage> {
    platform::may_scroll()?;
    let middle = (t.x + t.w as i32 / 2, t.y + t.h as i32 / 2);
    platform::point_at(middle.0, middle.1);
    std::thread::sleep(Duration::from_millis(250));
    let mut long = Long::new(&still(t)?);
    let (mut by, mut each, mut ends) = (1i32, 0usize, 0);
    while !control.stop.load(SeqCst) && long.height() < LONGEST {
        platform::wheel(middle.0, middle.1, by);
        match long.add(&still(t)?, each * by as usize) {
            Moved::By(d) => {
                ends = 0;
                each = (d / by as usize).max(1);
                // A good part of the old picture has to stay in view, to find the right place.
                by = ((t.h as f32 * 0.55 / each as f32) as i32).clamp(1, 12);
                grown(long.height());
            }
            Moved::Not if ends > 0 => break,
            Moved::Not => {
                // Some pages load more when the end is reached.
                ends += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
            Moved::Lost if by > 1 => {
                platform::wheel(middle.0, middle.1, -by);
                let _ = still(t)?;
                by = 1;
            }
            Moved::Lost => break,
        }
    }
    long.finish().ok_or("The picture could not be joined".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page with words of different lengths, and a view on it with a bar at the top, one at the bottom and a scroll bar.
    fn view(at: u32, bars: bool) -> RgbaImage {
        RgbaImage::from_fn(400, 300, |x, y| {
            let dark = image::Rgba([30, 30, 34, 255]);
            if bars && (y < 40 || y >= 270) {
                return if (x / 9 + y / 7) % 3 == 0 { dark } else { image::Rgba([200, 210, 230, 255]) };
            }
            if x >= 390 {
                return if y.abs_diff(at / 5 + 40) < 20 { dark } else { image::Rgba([230; 4]) };
            }
            page(x, y + at)
        })
    }
    fn page(x: u32, y: u32) -> image::Rgba<u8> {
        let (line, row) = (y / 22, y % 22);
        let word = x / 30;
        let on = (5..15).contains(&row) && x > 20 && x < 120 + (line * 7919 % 230) && (line * 31 + word * 17 + line * word) % 4 != 0 && x % 30 < 22;
        if on { image::Rgba([40, 44, 52, 255]) } else { image::Rgba([255; 4]) }
    }

    #[test]
    fn joins_a_page() {
        let mut l = Long::new(&view(0, false));
        for (i, at) in [60, 180, 330, 480].into_iter().enumerate() {
            let was = [0, 60, 180, 330][i];
            assert_eq!(l.add(&view(at, false), 0), Moved::By((at - was) as usize));
        }
        assert_eq!(l.add(&view(480, false), 0), Moved::Not);
        let img = l.finish().unwrap();
        assert_eq!(img.dimensions(), (400, 780));
        for y in 0..780 {
            for x in (0..388).step_by(7) {
                assert_eq!(*img.get_pixel(x, y), page(x, y), "{x} {y}");
            }
        }
    }

    #[test]
    fn bars_appear_once() {
        let mut l = Long::new(&view(0, true));
        assert_eq!(l.add(&view(110, true), 0), Moved::By(110));
        assert_eq!(l.add(&view(200, true), 0), Moved::By(90));
        let img = l.finish().unwrap();
        assert_eq!(img.height(), 500);
        assert_eq!(*img.get_pixel(50, 300), page(50, 300));
        assert_eq!(*img.get_pixel(50, 460), page(50, 460));
        assert_eq!(*img.get_pixel(50, 480), *view(0, true).get_pixel(50, 280));
    }

    #[test]
    fn another_page_is_not_joined() {
        let mut l = Long::new(&view(0, false));
        assert_eq!(l.add(&view(5000, false), 0), Moved::Lost);
        assert_eq!(l.height(), 300);
    }
}
