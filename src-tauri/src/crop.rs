//! Crop, straighten and quarter turns, on the finished picture (after the
//! detail tools), so the preview and the export are cut the same way. The
//! same geometry as RapidRetouch's crop: the photo is first turned by quarter
//! turns, then by `angle` degrees (positive clockwise) about its centre on a
//! canvas the same size, then x0..x1, y0..y1 (fractions of that canvas) kept.

use crate::detail::Channel;
use image::{ImageBuffer, Rgb};
#[cfg(test)]
use image::RgbImage;

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Crop {
    /// Quarter turns clockwise, 0-3 (for a photo that opened sideways).
    pub quarter: u8,
    /// Straighten, degrees, -45..45 (positive clockwise).
    pub angle: f32,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self { quarter: 0, angle: 0.0, x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 }
    }
}

impl Crop {
    /// No straighten and no cut (quarter turns aside).
    pub fn is_cut_free(&self) -> bool {
        self.angle == 0.0 && self.x0 <= 0.0 && self.y0 <= 0.0 && self.x1 >= 1.0 && self.y1 >= 1.0
    }

    pub fn is_none(&self) -> bool {
        self.quarter % 4 == 0 && self.angle == 0.0 && self.x0 <= 0.0 && self.y0 <= 0.0 && self.x1 >= 1.0 && self.y1 >= 1.0
    }
}

/// Bilinear sample of `img` at (x, y) in pixels; outside it is black.
pub fn sample<T: Channel>(img: &ImageBuffer<Rgb<T>, Vec<T>>, x: f32, y: f32) -> Rgb<T>
where
    Rgb<T>: image::Pixel<Subpixel = T>,
{
    let (w, h) = (img.width() as i64, img.height() as i64);
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let px = |xx: i64, yy: i64| -> [f32; 3] {
        let (cx, cy) = (xx.clamp(0, w - 1), yy.clamp(0, h - 1));
        let p = img.get_pixel(cx as u32, cy as u32);
        [p[0].to_f32(), p[1].to_f32(), p[2].to_f32()]
    };
    let (a, b, c, d) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
    let mut out = [T::from_f32(0.0); 3];
    for k in 0..3 {
        let top = a[k] + (b[k] - a[k]) * tx;
        let bottom = c[k] + (d[k] - c[k]) * tx;
        out[k] = T::from_f32(top + (bottom - top) * ty);
    }
    Rgb(out)
}

/// The picture turned, straightened and cut as `crop` says.
pub fn apply<T: Channel>(img: ImageBuffer<Rgb<T>, Vec<T>>, crop: &Crop, keystone: &crate::keystone::Keystone) -> ImageBuffer<Rgb<T>, Vec<T>>
where
    Rgb<T>: image::Pixel<Subpixel = T>,
{
    let img = match crop.quarter % 4 {
        1 => image::imageops::rotate90(&img),
        2 => image::imageops::rotate180(&img),
        3 => image::imageops::rotate270(&img),
        _ => img,
    };
    // Keystone on the upright photo, before the straighten and cut (Lightroom's order).
    let img = crate::keystone::apply(img, keystone);
    let full = crop.angle == 0.0 && crop.x0 <= 0.0 && crop.y0 <= 0.0 && crop.x1 >= 1.0 && crop.y1 >= 1.0;
    if full {
        return img;
    }
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (x0, x1) = (crop.x0.clamp(0.0, 1.0), crop.x1.clamp(0.0, 1.0));
    let (y0, y1) = (crop.y0.clamp(0.0, 1.0), crop.y1.clamp(0.0, 1.0));
    let ow = ((x1 - x0) * w).round().max(1.0) as u32;
    let oh = ((y1 - y0) * h).round().max(1.0) as u32;
    // Each output pixel's place on the turned canvas, then back to where it
    // came from on the photo (turned the other way about the centre).
    let t = (-crop.angle).to_radians();
    let (s, c) = t.sin_cos();
    // Row by row on all cores (one core took ~0.6 s a 24 MP export, 24 Oct); the same sums per pixel.
    use rayon::prelude::*;
    let mut out = vec![T::from_f32(0.0); ow as usize * oh as usize * 3];
    out.par_chunks_mut(ow as usize * 3).enumerate().for_each(|(oy, row)| {
        for (ox, px) in row.chunks_exact_mut(3).enumerate() {
            let x = x0 * w + ox as f32 + 0.5 - w / 2.0;
            let y = y0 * h + oy as f32 + 0.5 - h / 2.0;
            px.copy_from_slice(&sample(&img, x * c - y * s + w / 2.0, x * s + y * c + h / 2.0).0);
        }
    });
    ImageBuffer::from_raw(ow, oh, out).expect("one value per channel")
}

type Mat3 = [[f32; 3]; 3];

fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

/// The post-crop vignette's frame: where a point of the photo (w x h, upright as developed; u, v
/// each -1..1 across it) lands in the finished picture (quarter turns, keystone, straighten and cut
/// done, in `apply`'s order; u, v each -1..1 across the cut), as one homography, and the finished
/// picture's width / height. The inverse of `zoom::source_of`. None when the picture is the photo
/// itself or only turned by quarter turns (the oval then sits the same either way).
pub fn vignette_frame(crop: &Crop, keystone: &crate::keystone::Keystone, w: f32, h: f32) -> Option<(Mat3, f32)> {
    if crop.is_cut_free() && keystone.is_none() {
        return None;
    }
    let (w, h) = (w.max(1.0), h.max(1.0));
    let q = crop.quarter % 4;
    let (wq, hq) = if q % 2 == 1 { (h, w) } else { (w, h) };
    // u, v to the photo's pixels.
    let to_px: Mat3 = [[w / 2.0, 0.0, w / 2.0], [0.0, h / 2.0, h / 2.0], [0.0, 0.0, 1.0]];
    // Quarter turns clockwise (image rotate90 / 180 / 270).
    let turn: Mat3 = match q {
        1 => [[0.0, -1.0, h], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        2 => [[-1.0, 0.0, w], [0.0, -1.0, h], [0.0, 0.0, 1.0]],
        3 => [[0.0, 1.0, 0.0], [-1.0, 0.0, w], [0.0, 0.0, 1.0]],
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };
    let to_middle: Mat3 = [[1.0, 0.0, -wq / 2.0], [0.0, 1.0, -hq / 2.0], [0.0, 0.0, 1.0]];
    // Keystone on the turned photo, about its middle (`keystone::apply`).
    let warp: Mat3 = if keystone.is_none() { [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] } else { keystone.forward(wq.max(hq)) };
    // Straighten (the canvas turned by `angle` about its middle) and cut, as `apply` samples.
    let (x0, x1) = (crop.x0.clamp(0.0, 1.0), crop.x1.clamp(0.0, 1.0));
    let (y0, y1) = (crop.y0.clamp(0.0, 1.0), crop.y1.clamp(0.0, 1.0));
    let (x0, y0, cw, ch) = if crop.is_cut_free() { (0.0, 0.0, wq, hq) } else { (x0, y0, ((x1 - x0) * wq).max(1e-3), ((y1 - y0) * hq).max(1e-3)) };
    let (s, c) = crop.angle.to_radians().sin_cos();
    let straighten: Mat3 = [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]];
    let to_cut: Mat3 = [[1.0, 0.0, wq / 2.0 - x0 * wq], [0.0, 1.0, hq / 2.0 - y0 * hq], [0.0, 0.0, 1.0]];
    // The cut's pixels to u, v across it.
    let to_uv: Mat3 = [[2.0 / cw, 0.0, -1.0], [0.0, 2.0 / ch, -1.0], [0.0, 0.0, 1.0]];
    let m = [to_uv, to_cut, straighten, warp, to_middle, turn, to_px].iter().skip(1).fold(to_uv, |acc, b| mul(&acc, b));
    Some((m, cw / ch))
}

/// A point (u, v) through `vignette_frame`'s homography; far outside for a point the warp
/// sends behind the camera.
pub fn through(m: &Mat3, u: f32, v: f32) -> (f32, f32) {
    let z = m[2][0] * u + m[2][1] * v + m[2][2];
    if z <= 1e-6 {
        return (1e3, 1e3);
    }
    ((m[0][0] * u + m[0][1] * v + m[0][2]) / z, (m[1][0] * u + m[1][1] * v + m[1][2]) / z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_crop_keeps_the_pixels_it_covers() {
        let img = RgbImage::from_fn(10, 8, |x, y| Rgb([x as u8 * 20, y as u8 * 30, 0]));
        let out = apply(img.clone(), &Crop { x0: 0.2, y0: 0.25, x1: 0.7, y1: 0.75, ..Crop::default() }, &Default::default());
        assert_eq!((out.width(), out.height()), (5, 4));
        assert_eq!(out.get_pixel(0, 0), img.get_pixel(2, 2));
        assert_eq!(out.get_pixel(4, 3), img.get_pixel(6, 5));
    }

    #[test]
    fn a_quarter_turn_swaps_the_sides() {
        let img = RgbImage::new(10, 8);
        let out = apply(img, &Crop { quarter: 1, ..Crop::default() }, &Default::default());
        assert_eq!((out.width(), out.height()), (8, 10));
    }

    #[test]
    fn the_vignette_frame_undoes_where_each_shown_point_came_from() {
        let (w, h) = (3000usize, 2000usize);
        let cases = [
            (Crop { x0: 0.1, y0: 0.2, x1: 0.8, y1: 0.9, ..Crop::default() }, crate::keystone::Keystone::default()),
            (Crop { angle: 7.5, x0: 0.15, y0: 0.1, x1: 0.85, y1: 0.8, ..Crop::default() }, crate::keystone::Keystone::default()),
            (Crop { quarter: 1, angle: -4.0, x0: 0.05, y0: 0.3, x1: 0.7, y1: 0.95, ..Crop::default() }, crate::keystone::Keystone { vertical: 30.0, horizontal: -12.0, rotate: 2.0, scale: 110.0 }),
            (Crop { quarter: 3, ..Crop::default() }, crate::keystone::Keystone { vertical: -20.0, ..Default::default() }),
            (Crop { quarter: 2, x0: 0.2, x1: 0.6, ..Crop::default() }, crate::keystone::Keystone::default()),
        ];
        for (crop, keystone) in cases {
            let s = crate::pipeline::RenderSettings { crop, keystone, ..Default::default() };
            let (sw, sh) = crate::zoom::shown_size(&crop, w, h);
            let from = crate::zoom::source_of(&s, w, h);
            let (m, aspect) = vignette_frame(&crop, &keystone, w as f32, h as f32).unwrap();
            assert!((aspect - sw / sh).abs() < 0.01 * aspect, "{aspect} vs {}", sw / sh);
            for &(fx, fy) in &[(0.5f32, 0.5f32), (0.1, 0.1), (0.9, 0.2), (0.3, 0.85), (0.99, 0.99)] {
                let Some((px, py)) = from(fx * sw, fy * sh) else { continue };
                let (u, v) = through(&m, px / w as f32 * 2.0 - 1.0, py / h as f32 * 2.0 - 1.0);
                assert!((u - (fx * 2.0 - 1.0)).abs() < 2e-3 && (v - (fy * 2.0 - 1.0)).abs() < 2e-3, "{crop:?} {keystone:?} at {fx},{fy}: {u},{v}");
            }
        }
        assert!(vignette_frame(&Crop { quarter: 1, ..Crop::default() }, &Default::default(), 3000.0, 2000.0).is_none());
    }
}
