//! The subject-aware vignette's weights: how much to darken each part of the
//! frame (0 = not at all, 1 = fully), from the subject mask (`mask.rs`).
//!
//! Nothing inside the subject. Outside, the darkening fades in with distance
//! from the subject's edge over a fixed falloff, and is a little fuller
//! towards the frame's edges, so it hugs the people rather than an oval.

use crate::mask::Mask;

/// Long edge of the weight grid: plenty for a smooth falloff, and fast.
const GRID: usize = 256;
/// How far from the subject's edge the darkening takes to reach full, as a
/// share of the frame's long edge (long, for a gradual feather).
const FALLOFF: f32 = 0.55;
/// Shape of the feather: the darkening starts right at the subject's edge
/// and eases towards full (higher = darker sooner).
const EASE: f32 = 2.2;

#[derive(Clone, Debug, PartialEq)]
pub struct VignetteMap {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) data: Vec<f32>,
    /// Post-crop: the photo's (u, v) to the finished picture's (`crop::vignette_frame`), whose grid
    /// the weights are on, so the darkening follows the crop, straighten and keystone. None: the
    /// weights are on the whole photo.
    pub(crate) frame: Option<[[f32; 3]; 3]>,
}

impl VignetteMap {
    /// The weight at the photo's (u, v), each -1..1 across the whole photo: through `frame` to the
    /// finished picture first when the weights are on it.
    pub fn at_photo(&self, u: f32, v: f32) -> f32 {
        match &self.frame {
            Some(m) => {
                let (u, v) = crate::crop::through(m, u, v);
                self.at(u, v)
            }
            None => self.at(u, v),
        }
    }

    /// The weight at (u, v), each -1..1 across the frame, bilinear.
    pub fn at(&self, u: f32, v: f32) -> f32 {
        let x = ((u + 1.0) * 0.5 * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let y = ((v + 1.0) * 0.5 * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let p = |x: usize, y: usize| self.data[y * self.w + x];
        let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
        let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

fn smoothstep(x: f32, from: f32, to: f32) -> f32 {
    let t = ((x - from) / (to - from).max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The weights for a frame `width` x `height` from its subject mask, or None
/// when there's no clear subject (nothing found, or it fills the frame), so
/// the plain oval vignette is used.
pub fn from_mask(mask: &Mask, width: usize, height: usize) -> Option<VignetteMap> {
    from_mask_framed(mask, width, height, None)
}

/// The Adaptive vignette's frame for a render (`from_mask_framed`): the finished picture's, from the
/// shown photo's crop, straighten, quarter turns and keystone (a zoomed part carries them in its
/// region), as the Legacy vignette's (`crop::vignette_frame`). None: on the whole photo (no
/// geometry, only quarter turns, or an edit saved before: `adaptive_whole_frame`).
pub fn frame_for(s: &crate::pipeline::RenderSettings, width: usize, height: usize) -> Option<([[f32; 3]; 3], f32)> {
    // An edit saved before then keeps it on the whole photo (Chris, 16 Dec: old photos keep their look).
    if s.tools.adaptive_whole_frame > 0.5 {
        return None;
    }
    let (crop, keystone) = s.region.as_ref().map_or((s.crop, s.keystone), |r| r.geometry);
    crate::crop::vignette_frame(&crop, &keystone, width as f32, height as f32)
}

/// `from_mask` on the finished picture (post-crop): `frame` is `crop::vignette_frame`'s homography
/// (the photo's u, v to the finished picture's) and the finished picture's width / height. The
/// subject is looked for, measured and darkened around within the finished picture alone, as if it
/// were the photo. None: on the whole photo (`from_mask`).
pub fn from_mask_framed(mask: &Mask, width: usize, height: usize, frame: Option<([[f32; 3]; 3], f32)>) -> Option<VignetteMap> {
    let (w, h, soft) = match frame {
        None => {
            let scale = width.max(height) as f32 / GRID as f32;
            let w = ((width as f32 / scale).round() as usize).max(2);
            let h = ((height as f32 / scale).round() as usize).max(2);
            let soft: Vec<f32> = (0..w * h).map(|i| mask.at(((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32)).collect();
            (w, h, soft)
        }
        Some((m, aspect)) => {
            let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { width as f32 / height.max(1) as f32 };
            let (w, h) = if aspect >= 1.0 { (GRID, ((GRID as f32 / aspect).round() as usize).max(2)) } else { (((GRID as f32 * aspect).round() as usize).max(2), GRID) };
            // The finished picture's u, v back to the photo's (outside the photo: no subject).
            let back = crate::whitebalance::invert3(&m);
            let soft: Vec<f32> = (0..w * h)
                .map(|i| {
                    let (u, v) = (((i % w) as f32 + 0.5) / w as f32 * 2.0 - 1.0, ((i / w) as f32 + 0.5) / h as f32 * 2.0 - 1.0);
                    let (pu, pv) = crate::crop::through(&back, u, v);
                    if (-1.0..=1.0).contains(&pu) && (-1.0..=1.0).contains(&pv) { mask.at((pu + 1.0) * 0.5, (pv + 1.0) * 0.5) } else { 0.0 }
                })
                .collect();
            (w, h, soft)
        }
    };
    let area = soft.iter().filter(|&&m| m > 0.5).count() as f32 / (w * h) as f32;
    if !(0.005..=0.85).contains(&area) {
        return None;
    }

    // Distance from each pixel to the nearest subject pixel (two-pass
    // chamfer, in grid pixels).
    const BIG: f32 = 1e9;
    let mut d: Vec<f32> = soft.iter().map(|&m| if m > 0.5 { 0.0 } else { BIG }).collect();
    let (a, b) = (1.0f32, std::f32::consts::SQRT_2);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = d[i];
            if x > 0 { v = v.min(d[i - 1] + a); }
            if y > 0 {
                v = v.min(d[i - w] + a);
                if x > 0 { v = v.min(d[i - w - 1] + b); }
                if x + 1 < w { v = v.min(d[i - w + 1] + b); }
            }
            d[i] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = d[i];
            if x + 1 < w { v = v.min(d[i + 1] + a); }
            if y + 1 < h {
                v = v.min(d[i + w] + a);
                if x + 1 < w { v = v.min(d[i + w + 1] + b); }
                if x > 0 { v = v.min(d[i + w - 1] + b); }
            }
            d[i] = v;
        }
    }

    let long = w.max(h) as f32;
    let data = (0..w * h)
        .map(|i| {
            let (u, v) = (((i % w) as f32 + 0.5) / w as f32 * 2.0 - 1.0, ((i / w) as f32 + 0.5) / h as f32 * 2.0 - 1.0);
            // Fuller towards the frame's edges and corners: 0.7x inwards, 1.2x there.
            let edge = smoothstep((u * u + v * v).sqrt(), 0.35, 1.4);
            // Starts at the subject's edge (tight), then eases gradually to full.
            let t = (d[i] / long / FALLOFF).clamp(0.0, 1.0);
            let away = 1.0 - (1.0 - t).powf(EASE);
            // The soft edge of the mask itself (hair, fingers) blends in too.
            away * (0.7 + 0.5 * edge * edge) * (1.0 - soft[i])
        })
        .collect();
    Some(VignetteMap { w, h, data, frame: frame.map(|f| f.0) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crop::Crop;
    use crate::keystone::Keystone;

    /// A round subject at (cx, cy) (fractions of the photo), radius r of its width.
    fn disc(cx: f32, cy: f32, r: f32) -> Mask {
        let n = 512;
        let data = (0..n * n)
            .map(|i| {
                let (x, y) = (((i % n) as f32 + 0.5) / n as f32, ((i / n) as f32 + 0.5) / n as f32);
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                (1.0 - smoothstep(d, r * 0.9, r * 1.1)).clamp(0.0, 1.0)
            })
            .collect();
        Mask { size: n, data }
    }

    #[test]
    fn no_crop_or_only_quarter_turns_keeps_the_whole_photo() {
        let mut s = crate::pipeline::RenderSettings::default();
        assert!(frame_for(&s, 3000, 2000).is_none());
        s.crop = Crop { quarter: 1, ..Crop::default() };
        assert!(frame_for(&s, 3000, 2000).is_none());
        // Cut: post-crop, unless the edit was saved before (it keeps the whole photo).
        s.crop = Crop { x0: 0.1, x1: 0.8, ..Crop::default() };
        assert!(frame_for(&s, 3000, 2000).is_some());
        s.tools.adaptive_whole_frame = 1.0;
        assert!(frame_for(&s, 3000, 2000).is_none());
        let mask = disc(0.4, 0.5, 0.1);
        assert_eq!(from_mask_framed(&mask, 3000, 2000, None), from_mask(&mask, 3000, 2000));
    }

    /// The Adaptive vignette on a cut photo darkens just as it would on a photo the cut's size
    /// showing the same subject (post-crop), and not as on the whole photo.
    #[test]
    fn a_cut_photo_darkens_as_the_cut_alone() {
        let (w, h) = (3000usize, 2000usize);
        let crop = Crop { x0: 0.1, y0: 0.2, x1: 0.6, y1: 0.9, ..Crop::default() };
        let mask = disc(0.32, 0.5, 0.06);
        let frame = crate::crop::vignette_frame(&crop, &Keystone::default(), w as f32, h as f32);
        let framed = from_mask_framed(&mask, w, h, frame).expect("a subject in the cut");
        let whole = from_mask(&mask, w, h).expect("a subject in the photo");
        // The cut alone: its own mask, the cut's size.
        let n = mask.size;
        let cut = Mask {
            size: n,
            data: (0..n * n)
                .map(|i| {
                    let (fx, fy) = (((i % n) as f32 + 0.5) / n as f32, ((i / n) as f32 + 0.5) / n as f32);
                    mask.at(crop.x0 + fx * (crop.x1 - crop.x0), crop.y0 + fy * (crop.y1 - crop.y0))
                })
                .collect(),
        };
        let (cw, ch) = (((crop.x1 - crop.x0) * w as f32) as usize, ((crop.y1 - crop.y0) * h as f32) as usize);
        let alone = from_mask(&cut, cw, ch).expect("a subject in the cut alone");
        let (mut worst, mut moved) = (0.0f32, 0.0f32);
        for j in 0..40 {
            for i in 0..40 {
                let (fx, fy) = ((i as f32 + 0.5) / 40.0, (j as f32 + 0.5) / 40.0);
                // Where that point of the cut is on the whole photo (u, v each -1..1).
                let (pu, pv) = ((crop.x0 + fx * (crop.x1 - crop.x0)) * 2.0 - 1.0, (crop.y0 + fy * (crop.y1 - crop.y0)) * 2.0 - 1.0);
                let want = alone.at(fx * 2.0 - 1.0, fy * 2.0 - 1.0);
                worst = worst.max((framed.at_photo(pu, pv) - want).abs());
                moved = moved.max((whole.at(pu, pv) - want).abs());
            }
        }
        assert!(worst < 0.03, "post-crop weights {worst} apart from the cut alone");
        assert!(moved > 0.1, "the whole photo's weights should differ here ({moved})");
    }
}
