//! People parts masks (Edit's Parts mask): face skin, body skin, hair, clothes and the whole
//! person, from MediaPipe's Multi-class Selfie Segmentation (Google, Apache-2.0), the model
//! Retouch uses for the same job. Retouch runs it in its Python engine; here it runs in the app
//! (ONNX Runtime on the CPU), converted from Google's .tflite by `scripts/convert-selfie-parts.py`
//! as `selfie-multiclass-256.onnx` (checked against MediaPipe's own output: the same within 1e-5,
//! 7 Dec 2026). The model file sits in the models folder (`mask::find_model`), never in git.
//!
//! The model sees 256 x 256, so it's run on the people (the subject mask's box, a little bigger)
//! rather than the whole frame, and its edge is then snapped to the photo's own edges as the
//! subject mask's is (`gradient::refine_rough`).

use crate::gradient::Grid;
use crate::pipeline::SceneImage;
use std::sync::{Mutex, OnceLock};

/// The model's classes, in its output's order (MediaPipe's names: background, hair, body skin,
/// face skin, clothes, others = accessories).
pub const CLASSES: [&str; 6] = ["background", "hair", "bodySkin", "faceSkin", "clothes", "others"];
/// The model's input, square (the picture stretched to it).
pub(crate) const SIZE: usize = 256;
const MODEL_FILE: &str = "selfie-multiclass-256.onnx";
/// How much bigger than the people's box the part the model sees is, each side (a share of the box).
const CROP_PAD: f32 = 0.12;

fn session() -> Option<&'static Mutex<ort::session::Session>> {
    static S: OnceLock<Option<Mutex<ort::session::Session>>> = OnceLock::new();
    S.get_or_init(|| {
        let path = crate::mask::find_model(MODEL_FILE)?;
        let env = crate::mask::ort_env()?;
        Some(Mutex::new(crate::ortgpu::build(env, &path, None)?))
    })
    .as_ref()
}

/// Whether the parts model is installed.
pub fn available() -> bool {
    crate::mask::find_model(MODEL_FILE).is_some()
}

/// Each class's share (softmax) at each of the model's 256 x 256 cells over `crop` (pixels of
/// `img`: x0, y0, x1, y1), or None without the model.
fn classes(img: &SceneImage, crop: [usize; 4]) -> Option<Vec<[f32; 6]>> {
    let session = session()?;
    let [x0, y0, x1, y1] = crop;
    let (cw, ch) = ((x1 - x0).max(1), (y1 - y0).max(1));
    // A rough display rendering, as the subject model gets (`mask::subject`): the 99th percentile
    // of the brightness near white, then gamma; the model takes -1..1, channels last.
    let mut lums: Vec<f32> = img.px.iter().step_by(7).map(|p| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2]).collect();
    lums.sort_by(f32::total_cmp);
    let white = lums.get(lums.len() * 99 / 100).copied().unwrap_or(1.0).max(1e-4);
    let mut input = vec![0.0f32; SIZE * SIZE * 3];
    for y in 0..SIZE {
        // Each cell the average of the pixels it covers (a crop can be thousands of pixels across).
        let (sy0, sy1) = (y0 + y * ch / SIZE, (y0 + (y + 1) * ch / SIZE).max(y0 + y * ch / SIZE + 1).min(img.height));
        for x in 0..SIZE {
            let (sx0, sx1) = (x0 + x * cw / SIZE, (x0 + (x + 1) * cw / SIZE).max(x0 + x * cw / SIZE + 1).min(img.width));
            let mut sum = [0.0f32; 3];
            let mut n = 0.0f32;
            for yy in sy0..sy1.max(sy0 + 1).min(img.height) {
                for xx in sx0..sx1.max(sx0 + 1).min(img.width) {
                    let p = img.px[yy * img.width + xx];
                    for c in 0..3 {
                        sum[c] += p[c];
                    }
                    n += 1.0;
                }
            }
            for c in 0..3 {
                let v = (sum[c] / n.max(1.0) / white).clamp(0.0, 1.0).powf(1.0 / 2.2);
                input[(y * SIZE + x) * 3 + c] = v * 2.0 - 1.0;
            }
        }
    }
    let tensor = ort::value::Tensor::from_array(([1usize, SIZE, SIZE, 3], input.into_boxed_slice())).ok()?;
    let mut session = session.lock().ok()?;
    let out = session.run(ort::inputs![tensor]).ok()?;
    let (_, logits) = out[0].try_extract_tensor::<f32>().ok()?;
    if logits.len() != SIZE * SIZE * 6 {
        return None;
    }
    // The converted model gives the scores before MediaPipe's softmax.
    Some(
        logits
            .chunks_exact(6)
            .map(|l| {
                let m = l.iter().copied().fold(f32::MIN, f32::max);
                let e: [f32; 6] = std::array::from_fn(|k| (l[k] - m).exp());
                let s: f32 = e.iter().sum();
                e.map(|v| v / s)
            })
            .collect(),
    )
}

/// The part of the photo the model sees: the people's box (where the subject mask is over half),
/// a little bigger; the whole frame without a subject mask or when it's empty.
fn crop_of(img: &SceneImage, subject: Option<&crate::mask::Mask>) -> [usize; 4] {
    let whole = [0, 0, img.width, img.height];
    let Some(m) = subject else { return whole };
    let n = m.size;
    let (mut x0, mut y0, mut x1, mut y1) = (n, n, 0usize, 0usize);
    for (i, &v) in m.data.iter().enumerate() {
        if v > 0.5 {
            let (x, y) = (i % n, i / n);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return whole;
    }
    let (fx0, fy0, fx1, fy1) = (x0 as f32 / n as f32, y0 as f32 / n as f32, x1 as f32 / n as f32, y1 as f32 / n as f32);
    let (px, py) = ((fx1 - fx0) * CROP_PAD, (fy1 - fy0) * CROP_PAD);
    let (w, h) = (img.width as f32, img.height as f32);
    [((fx0 - px).max(0.0) * w) as usize, ((fy0 - py).max(0.0) * h) as usize, (((fx1 + px).min(1.0) * w) as usize).max(1), (((fy1 + py).min(1.0) * h) as usize).max(1)]
}

/// How much of `wanted` (class names, `CLASSES`; "person": everything but the background) a
/// cell's class shares make up, 0..1.
pub fn share(p: &[f32; 6], wanted: &[String]) -> f32 {
    if wanted.iter().any(|w| w == "person") {
        return (1.0 - p[0]).clamp(0.0, 1.0);
    }
    CLASSES.iter().zip(p).filter(|(c, _)| wanted.iter().any(|w| w == *c)).map(|(_, &v)| v).sum::<f32>().clamp(0.0, 1.0)
}

/// The people parts `wanted` on the photo `img` (its subject mask, if it has one, for where the
/// people are): a mask over the whole frame, refined against the photo; None without the model.
pub fn parts_mask(img: &SceneImage, subject: Option<&crate::mask::Mask>, wanted: &[String]) -> Option<Grid> {
    let crop = crop_of(img, subject);
    let cells = classes(img, crop)?;
    let (w, h) = (img.width as f32, img.height as f32);
    let [x0, y0, x1, y1] = crop.map(|v| v as f32);
    let (cw, ch) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let shares: Vec<f32> = cells.iter().map(|p| share(p, wanted)).collect();
    // The model's cells bilinear over the crop, nothing outside it.
    let rough = |fx: f32, fy: f32| {
        let (u, v) = ((fx * w - x0) / cw, (fy * h - y0) / ch);
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return 0.0;
        }
        let gx = (u * SIZE as f32 - 0.5).clamp(0.0, (SIZE - 1) as f32);
        let gy = (v * SIZE as f32 - 0.5).clamp(0.0, (SIZE - 1) as f32);
        let (ax, ay) = (gx as usize, gy as usize);
        let (bx, by) = ((ax + 1).min(SIZE - 1), (ay + 1).min(SIZE - 1));
        let (tx, ty) = (gx - ax as f32, gy - ay as f32);
        let at = |x: usize, y: usize| shares[y * SIZE + x];
        let top = at(ax, ay) * (1.0 - tx) + at(bx, ay) * tx;
        let bottom = at(ax, by) * (1.0 - tx) + at(bx, by) * tx;
        top * (1.0 - ty) + bottom * ty
    };
    Some(crate::gradient::refine_rough(rough, img))
}

// ---------------------------------------------------------------------------------------------
// TRIAL (8 Dec, not used by the app yet): a better parts mask, for Chris to compare with the one
// above (`examples/parts_compare.rs`). Three changes, each for something seen wrong:
// 1. The model sees a SQUARE part of the photo round the people (the box above is stretched to
//    256 x 256, which squashes a standing person), and a second, close-up look at the head (hair
//    and face, where 256 cells over the whole body are too few).
// 2. Everything is kept inside the person as the subject mask (BiRefNet, 1024 px, refined) finds
//    them, so no background gets in.
// 3. Where the subject mask says person but the parts model said background (fine hair at the
//    edge, often), the part is taken from the parts round about.

/// Each class's share over a square `crop` (pixels: x0, y0, side), which may run off the photo
/// (the photo's edge pixels repeat there).
pub(crate) fn classes_square(img: &SceneImage, x0: f32, y0: f32, side: f32) -> Option<Vec<[f32; 6]>> {
    let session = session()?;
    let mut lums: Vec<f32> = img.px.iter().step_by(7).map(|p| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2]).collect();
    lums.sort_by(f32::total_cmp);
    let white = lums.get(lums.len() * 99 / 100).copied().unwrap_or(1.0).max(1e-4);
    let cell = side / SIZE as f32;
    // A few samples per cell each way (up to 4), averaged.
    let k = (cell.ceil() as usize).clamp(1, 4);
    let mut input = vec![0.0f32; SIZE * SIZE * 3];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut sum = [0.0f32; 3];
            for j in 0..k {
                for i in 0..k {
                    let sx = (x0 + (x as f32 + (i as f32 + 0.5) / k as f32) * cell).clamp(0.0, (img.width - 1) as f32) as usize;
                    let sy = (y0 + (y as f32 + (j as f32 + 0.5) / k as f32) * cell).clamp(0.0, (img.height - 1) as f32) as usize;
                    let p = img.px[sy * img.width + sx];
                    for c in 0..3 {
                        sum[c] += p[c];
                    }
                }
            }
            for c in 0..3 {
                let v = (sum[c] / (k * k) as f32 / white).clamp(0.0, 1.0).powf(1.0 / 2.2);
                input[(y * SIZE + x) * 3 + c] = v * 2.0 - 1.0;
            }
        }
    }
    let tensor = ort::value::Tensor::from_array(([1usize, SIZE, SIZE, 3], input.into_boxed_slice())).ok()?;
    let mut session = session.lock().ok()?;
    let out = session.run(ort::inputs![tensor]).ok()?;
    let (_, logits) = out[0].try_extract_tensor::<f32>().ok()?;
    if logits.len() != SIZE * SIZE * 6 {
        return None;
    }
    Some(
        logits
            .chunks_exact(6)
            .map(|l| {
                let m = l.iter().copied().fold(f32::MIN, f32::max);
                let e: [f32; 6] = std::array::from_fn(|k| (l[k] - m).exp());
                let s: f32 = e.iter().sum();
                e.map(|v| v / s)
            })
            .collect(),
    )
}

/// One look of the model: its cells over a square of the photo.
pub(crate) struct Look {
    pub x0: f32,
    pub y0: f32,
    pub side: f32,
    pub cells: Vec<[f32; 6]>,
}

impl Look {
    /// The class shares at photo pixel (px, py), bilinear; None outside the square.
    pub(crate) fn at(&self, px: f32, py: f32) -> Option<[f32; 6]> {
        let (u, v) = ((px - self.x0) / self.side, (py - self.y0) / self.side);
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        let gx = (u * SIZE as f32 - 0.5).clamp(0.0, (SIZE - 1) as f32);
        let gy = (v * SIZE as f32 - 0.5).clamp(0.0, (SIZE - 1) as f32);
        let (ax, ay) = (gx as usize, gy as usize);
        let (bx, by) = ((ax + 1).min(SIZE - 1), (ay + 1).min(SIZE - 1));
        let (tx, ty) = (gx - ax as f32, gy - ay as f32);
        let c = |x: usize, y: usize| self.cells[y * SIZE + x];
        let (a, b, cc, d) = (c(ax, ay), c(bx, ay), c(ax, by), c(bx, by));
        Some(std::array::from_fn(|k| (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (cc[k] * (1.0 - tx) + d[k] * tx) * ty))
    }

    /// The square round the cells where `classes` (indices) are over half, `pad` bigger each side
    /// (a share of the box), in photo pixels; None when there are none.
    fn square_round(&self, classes: &[usize], pad: f32) -> Option<(f32, f32, f32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (SIZE, SIZE, 0usize, 0usize);
        for (i, p) in self.cells.iter().enumerate() {
            if classes.iter().map(|&k| p[k]).sum::<f32>() > 0.5 {
                let (x, y) = (i % SIZE, i / SIZE);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let cell = self.side / SIZE as f32;
        let (bw, bh) = ((x1 - x0) as f32 * cell, (y1 - y0) as f32 * cell);
        let side = bw.max(bh) * (1.0 + 2.0 * pad);
        let (cx, cy) = (self.x0 + (x0 + x1) as f32 * 0.5 * cell, self.y0 + (y0 + y1) as f32 * 0.5 * cell);
        Some((cx - side / 2.0, cy - side / 2.0, side))
    }
}

/// The square round the people (the subject mask's box, `CROP_PAD` bigger), or the whole frame's.
fn square_of(img: &SceneImage, subject: Option<&crate::mask::Mask>) -> (f32, f32, f32) {
    let [x0, y0, x1, y1] = crop_of(img, subject).map(|v| v as f32);
    let side = (x1 - x0).max(y1 - y0);
    ((x0 + x1 - side) / 2.0, (y0 + y1 - side) / 2.0, side)
}

/// The trial parts mask (see above): `subject` the model's subject mask, `person` the same
/// refined against the photo (`gradient::refine_subject`). `steps`: which of the three changes to
/// make (square + head look, inside the person, edges from round about), for the comparison.
pub fn parts_mask_trial(img: &SceneImage, subject: Option<&crate::mask::Mask>, person: Option<&Grid>, wanted: &[String], steps: [bool; 3]) -> Option<Grid> {
    let (sx, sy, side) = if steps[0] { square_of(img, subject) } else {
        // The app's crop, as it is now (stretched to the model's square).
        return trial_finish(img, person, wanted, steps, &|_, _| None, Some(crop_of(img, subject)));
    };
    let body = Look { x0: sx, y0: sy, side, cells: classes_square(img, sx, sy, side)? };
    // The close-up look at the head (hair 1, face skin 3), when the head is small in the body look.
    let head = body.square_round(&[1, 3], 0.35).filter(|&(_, _, s)| s < side * 0.6).and_then(|(hx, hy, hs)| Some(Look { x0: hx, y0: hy, side: hs, cells: classes_square(img, hx, hy, hs)? }));
    let at = |px: f32, py: f32| -> Option<[f32; 6]> {
        let b = body.at(px, py);
        match head.as_ref().and_then(|l| l.at(px, py).map(|p| (l, p))) {
            // The head look wins in its middle, fading to the body look at its edge.
            Some((l, p)) => {
                let (u, v) = ((px - l.x0) / l.side, (py - l.y0) / l.side);
                let edge = u.min(1.0 - u).min(v).min(1.0 - v);
                let t = (edge / 0.12).clamp(0.0, 1.0);
                Some(match b { Some(b) => std::array::from_fn(|k| p[k] * t + b[k] * (1.0 - t)), None => p })
            }
            None => b,
        }
    };
    trial_finish(img, person, wanted, steps, &at, None)
}

fn trial_finish(img: &SceneImage, person: Option<&Grid>, wanted: &[String], steps: [bool; 3], at: &dyn Fn(f32, f32) -> Option<[f32; 6]>, stretched: Option<[usize; 4]>) -> Option<Grid> {
    let (w, h) = (img.width as f32, img.height as f32);
    // The class shares on a coarse grid over the frame (the refine below works at REFINED_LONG).
    let (gw, gh) = if w >= h { (512usize, ((512.0 * h / w) as usize).max(1)) } else { (((512.0 * w / h) as usize).max(1), 512usize) };
    let stretched_cells = match stretched { Some(c) => Some((c, classes(img, c)?)), None => None };
    let cells: Vec<Option<[f32; 6]>> = (0..gw * gh)
        .map(|i| {
            let (px, py) = (((i % gw) as f32 + 0.5) / gw as f32 * w, ((i / gw) as f32 + 0.5) / gh as f32 * h);
            match &stretched_cells {
                Some(([x0, y0, x1, y1], c)) => {
                    let (u, v) = ((px - *x0 as f32) / (*x1 - *x0).max(1) as f32, (py - *y0 as f32) / (*y1 - *y0).max(1) as f32);
                    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) { return None; }
                    Some(c[((v * SIZE as f32) as usize).min(SIZE - 1) * SIZE + ((u * SIZE as f32) as usize).min(SIZE - 1)])
                }
                None => at(px, py),
            }
        })
        .collect();
    let mut shares: Vec<f32> = cells.iter().map(|p| p.map(|p| share(&p, wanted)).unwrap_or(0.0)).collect();
    if steps[2] {
        // Edges from round about: the part's share among the person's parts (not background),
        // averaged nearby, weighted by how much each cell is person.
        let person_w: Vec<f32> = cells.iter().map(|p| p.map(|p| 1.0 - p[0]).unwrap_or(0.0)).collect();
        let part_w: Vec<f32> = cells.iter().zip(&shares).map(|(p, &s)| if p.is_some() { s } else { 0.0 }).collect();
        let r = (gw.max(gh) / 64).max(2);
        let (bp, bs) = (crate::gradient::box_blur(&person_w, gw, gh, r), crate::gradient::box_blur(&part_w, gw, gh, r));
        for i in 0..gw * gh {
            let own = if person_w[i] > 1e-3 { (shares[i] / person_w[i]).clamp(0.0, 1.0) } else { 0.0 };
            let near = if bp[i] > 1e-3 { (bs[i] / bp[i]).clamp(0.0, 1.0) } else { 0.0 };
            // Where the model is sure it's person, its own answer; where it said background, nearby.
            shares[i] = own * person_w[i] + near * (1.0 - person_w[i]);
        }
    }
    let grid = Grid { w: gw, h: gh, data: shares };
    let rough = crate::gradient::refine_rough(|x, y| grid.at(x, y), img);
    if !steps[1] {
        return Some(rough);
    }
    let Some(person) = person else { return Some(rough) };
    let data = rough.data.iter().enumerate().map(|(i, &v)| {
        let (x, y) = (((i % rough.w) as f32 + 0.5) / rough.w as f32, ((i / rough.w) as f32 + 0.5) / rough.h as f32);
        if steps[2] { person.at(x, y).clamp(0.0, 1.0) * v } else { v.min(person.at(x, y).clamp(0.0, 1.0)) }
    }).collect();
    Some(Grid { w: rough.w, h: rough.h, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_add_the_parts_asked_for() {
        let p = [0.1, 0.2, 0.05, 0.4, 0.2, 0.05];
        assert!((share(&p, &["faceSkin".into()]) - 0.4).abs() < 1e-6);
        assert!((share(&p, &["faceSkin".into(), "hair".into()]) - 0.6).abs() < 1e-6);
        assert!((share(&p, &["person".into()]) - 0.9).abs() < 1e-6);
        assert_eq!(share(&p, &[]), 0.0);
    }

    #[test]
    fn the_crop_is_round_the_people() {
        let img = SceneImage { width: 3000, height: 2000, px: vec![[0.1; 3]; 6], source_long: 3000 };
        // A subject in the middle third.
        let n = 30;
        let data = (0..n * n).map(|i| { let (x, y) = (i % n, i / n); if (10..20).contains(&x) && (10..20).contains(&y) { 1.0 } else { 0.0 } }).collect();
        let m = crate::mask::Mask { size: n, data };
        let [x0, y0, x1, y1] = crop_of(&img, Some(&m));
        assert!(x0 > 800 && x0 < 1000 && x1 > 2000 && x1 < 2200, "{x0} {x1}");
        assert!(y0 > 500 && y0 < 667 && y1 > 1333 && y1 < 1500, "{y0} {y1}");
        assert_eq!(crop_of(&img, None), [0, 0, 3000, 2000]);
    }
}
