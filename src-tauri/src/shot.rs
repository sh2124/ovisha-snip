//! Cutting a snip out of the frozen screen.
use crate::platform::WinRect;
use image::{Rgba, RgbaImage};

/// The part of a window that is on one monitor, in pixels of that monitor.
pub fn on_monitor(w: &WinRect, ox: i32, oy: i32, mw: i32, mh: i32) -> Option<WinRect> {
    let (x0, y0) = ((w.x - ox).max(0), (w.y - oy).max(0));
    let (x1, y1) = ((w.x - ox + w.w).min(mw), (w.y - oy + w.h).min(mh));
    (x1 > x0 && y1 > y0).then(|| WinRect { id: w.id, x: x0, y: y0, w: x1 - x0, h: y1 - y0, title: w.title.clone() })
}

/// `rect` is x, y, width, height. With `outline`, everything outside it becomes white.
pub fn cut(img: &RgbaImage, rect: [i32; 4], outline: Option<&[[f32; 2]]>) -> Option<RgbaImage> {
    let (iw, ih) = (img.width() as i32, img.height() as i32);
    let (x0, y0) = (rect[0].clamp(0, iw), rect[1].clamp(0, ih));
    let (x1, y1) = (rect[0].saturating_add(rect[2]).clamp(0, iw), rect[1].saturating_add(rect[3]).clamp(0, ih));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut out = image::imageops::crop_imm(img, x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
    if let Some(p) = outline.filter(|p| p.len() > 2) {
        for (row, y) in out.rows_mut().zip(y0..) {
            let y = y as f32 + 0.5;
            let mut cross: Vec<f32> = (0..p.len())
                .filter_map(|i| {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    ((a[1] > y) != (b[1] > y)).then(|| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
                })
                .collect();
            cross.sort_by(f32::total_cmp);
            for (px, x) in row.zip(x0..) {
                let left = cross.partition_point(|&c| c <= x as f32 + 0.5);
                if left % 2 == 0 {
                    *px = Rgba([255, 255, 255, 255]);
                }
            }
        }
    }
    Some(out)
}

/// Uncompressed, because it only travels inside the computer and must be instant.
pub fn bmp(img: &RgbaImage) -> Vec<u8> {
    let size = img.as_raw().len() as u32;
    let mut v = Vec::with_capacity(54 + size as usize);
    v.extend(b"BM");
    v.extend((54 + size).to_le_bytes());
    v.extend([0; 4]);
    v.extend(54u32.to_le_bytes());
    v.extend(40u32.to_le_bytes());
    v.extend((img.width() as i32).to_le_bytes());
    v.extend((-(img.height() as i32)).to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(32u16.to_le_bytes());
    v.extend(0u32.to_le_bytes());
    v.extend(size.to_le_bytes());
    v.extend([0; 16]);
    v.extend(img.as_raw().chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn img() -> RgbaImage {
        RgbaImage::from_fn(20, 10, |x, y| Rgba([x as u8, y as u8, 0, 255]))
    }

    #[test]
    fn cuts_the_exact_pixels_and_stays_inside() {
        let c = cut(&img(), [3, 2, 5, 4], None).unwrap();
        assert_eq!((c.dimensions(), c.get_pixel(0, 0).0[..2].to_vec(), c.get_pixel(4, 3).0[..2].to_vec()), ((5, 4), vec![3, 2], vec![7, 5]));
        assert_eq!(cut(&img(), [-5, -5, 100, 100], None).unwrap().dimensions(), (20, 10));
        assert!(cut(&img(), [30, 0, 5, 5], None).is_none());
    }

    #[test]
    fn freeform_is_white_outside() {
        let c = cut(&img(), [0, 0, 10, 10], Some(&[[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]])).unwrap();
        assert_eq!(c.get_pixel(1, 1).0, [1, 1, 0, 255]);
        assert_eq!(c.get_pixel(9, 9).0, [255; 4]);
    }

    #[test]
    fn window_on_second_monitor() {
        let w = WinRect { id: 1, x: 1900, y: 10, w: 100, h: 50, title: String::new() };
        let a = on_monitor(&w, 0, 0, 1920, 1080).unwrap();
        let b = on_monitor(&w, 1920, 0, 1920, 1080).unwrap();
        assert_eq!((a.x, a.w, b.x, b.w), (1900, 20, 0, 80));
        assert!(on_monitor(&w, -1920, 0, 1920, 1080).is_none());
    }

    #[test]
    fn bmp_opens() {
        let v = bmp(&img());
        assert_eq!((v.len(), &v[54..58]), (54 + 800, &[0u8, 0, 0, 255][..]));
    }
}
