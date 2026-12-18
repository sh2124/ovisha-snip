//! GIF files. Only what changed between two pictures is stored, which keeps screen recordings small.
use gif::{DisposalMethod, Encoder, Frame, Repeat};

pub struct Anim {
    enc: Encoder<Vec<u8>>,
    w: usize,
    h: usize,
    last: Vec<u8>,
    /// Waits until we know how long it stays, in hundredths of a second
    open: Option<Frame<'static>>,
}

impl Anim {
    pub fn new(w: u16, h: u16) -> Result<Self, String> {
        let mut enc = Encoder::new(vec![], w, h, &[]).map_err(|e| e.to_string())?;
        enc.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
        Ok(Self { enc, w: w as usize, h: h as usize, last: vec![], open: None })
    }

    pub fn add(&mut self, rgba: &[u8], time: u16) -> Result<(), String> {
        if rgba.len() != self.w * self.h * 4 {
            return Err("A picture of the GIF has the wrong size".into());
        }
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        if self.last.is_empty() {
            (x0, y0, x1, y1) = (0, 0, self.w, self.h);
        } else {
            for y in 0..self.h {
                let (a, b) = (&rgba[y * self.w * 4..][..self.w * 4], &self.last[y * self.w * 4..][..self.w * 4]);
                if a == b {
                    continue;
                }
                let differs = |x: &usize| a[x * 4..x * 4 + 4] != b[x * 4..x * 4 + 4];
                x0 = x0.min((0..self.w).find(differs).unwrap_or(0));
                x1 = x1.max((0..self.w).rfind(differs).unwrap_or(0) + 1);
                y0 = y0.min(y);
                y1 = y + 1;
            }
        }
        if x1 <= x0 {
            if let Some(f) = &mut self.open {
                f.delay = f.delay.saturating_add(time);
            }
            return Ok(());
        }
        self.flush()?;
        let (w, h) = (x1 - x0, y1 - y0);
        let mut part: Vec<u8> = (y0..y1).flat_map(|y| rgba[(y * self.w + x0) * 4..][..w * 4].iter().copied()).collect();
        let mut f = Frame::from_rgba_speed(w as u16, h as u16, &mut part, 10);
        (f.left, f.top, f.delay, f.dispose) = (x0 as u16, y0 as u16, time, DisposalMethod::Keep);
        self.open = Some(f);
        self.last = rgba.to_vec();
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        self.open.take().map_or(Ok(()), |f| self.enc.write_frame(&f)).map_err(|e| e.to_string())
    }

    pub fn finish(mut self) -> Result<Vec<u8>, String> {
        self.flush()?;
        self.enc.into_inner().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_only_changes() {
        let mut a = Anim::new(20, 10).unwrap();
        let mut px = [255u8; 20 * 10 * 4];
        a.add(&px, 10).unwrap();
        a.add(&px, 10).unwrap();
        px[(3 * 20 + 5) * 4] = 0;
        a.add(&px, 10).unwrap();
        let data = a.finish().unwrap();
        let mut d = gif::DecodeOptions::new().read_info(&data[..]).unwrap();
        let f = d.read_next_frame().unwrap().unwrap();
        assert_eq!((f.delay, f.width), (20, 20));
        let f = d.read_next_frame().unwrap().unwrap();
        assert_eq!((f.left, f.top, f.width, f.height), (5, 3, 1, 1));
        assert!(d.read_next_frame().unwrap().is_none());
    }
}
