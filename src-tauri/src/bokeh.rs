//! Lens-aware Bokeh: a thin-lens circle of confusion from the photo's metric depth, rendered with
//! a layered, occlusion-aware composite (our own code; Dr.Bokeh's paper and BokehMe's ideas only).
//!
//! The scene light goes in before the tone curve, so the blur is a light-space convolution and
//! bright highlights keep their energy. Distances come from `scene::Refined`'s control depth
//! (log distance between the scene's anchors) and its two surfaces at edges: every pixel's light
//! is split between its near and far surface by the edge coverage, so a hair line doesn't halo.
//!
//! Layers: one focus slab and six buckets each side of focus, each blurred at its own radius,
//! composited front to back with "over" and renormalised by the remaining coverage. Colour and
//! coverage are blurred together premultiplied (normalised convolution), so at a sharp edge the
//! blur gathers the light that is actually visible there, and the disocclusion behind an occluder
//! comes from the background's own surrounding pixels: no halo.

use crate::creative::{Bokeh, BokehMode, BokehShape};
use crate::gradient::Grid;
use crate::lensprofile::LensShot;
use crate::pipeline::{Frame, SceneImage};
use crate::scene::Refined;

/// Layers either side of the focus slab (the brief's ~6 each side; one more covers the soft edge
/// between the last two).
const SIDE_BUCKETS: usize = 7;
/// The focus slab's layer index (the near buckets come before it, the far ones after).
const FOCUS_LAYER: usize = SIDE_BUCKETS + 1;
/// The largest radius the composite works at, in pixels: bigger radii are processed on a smaller
/// copy (the pyramid level) and upsampled.
const MAX_WORK_RADIUS: f32 = 16.0;
/// The blur circle that still counts as sharp, as a share of the sensor's width (0.03 mm on full frame).
const SHARP_SHARE: f32 = 1.0 / 1200.0;
/// The most the blur may spread, as a fraction of the picture's long side (the brief's 4%).
pub const MAX_RADIUS_SHARE: f32 = 0.04;

/// The lens facts the maths needs, from a photo's EXIF (missing facts fall back sensibly).
#[derive(Clone, Copy, Debug)]
pub struct LensFacts {
    pub focal_mm: f32,
    pub f_number: f32,
    pub shot_focal_mm: f32,
    pub shot_f_number: f32,
    pub sensor_width_mm: f32,
    pub exif_focus_m: Option<f32>,
}

impl LensFacts {
    pub fn from_shot(shot: Option<&LensShot>) -> LensFacts {
        let focal = shot.map(|s| s.focal).filter(|f| *f > 0.0).unwrap_or(50.0);
        let f = shot.map(|s| s.fnumber).filter(|n| *n > 0.0).unwrap_or(4.0);
        let sensor = shot.and_then(|s| s.sensor_width_mm).filter(|w| *w > 1.0).unwrap_or(36.0);
        LensFacts {
            focal_mm: focal,
            f_number: f,
            shot_focal_mm: focal,
            shot_f_number: f,
            sensor_width_mm: sensor,
            exif_focus_m: shot.and_then(|s| s.focus_distance_m).filter(|d| *d > 0.0),
        }
    }
}

/// A thin-lens blurred diameter in sensor millimetres, signed: negative in front of the focus
/// distance `s`, positive behind it. `f` is the focal length and `n` the f-number (both mm / plain),
/// `s` and `z` are metres. This is the standard thin-lens circle of confusion
/// `c = f²/(N(s−f)) · (z−s)/z`.
pub fn coc_sensor_mm(f_mm: f32, n: f32, s_m: f32, z_m: f32) -> f32 {
    let (f, s, z) = (f_mm / 1000.0, s_m.max(1e-3), z_m.max(1e-3));
    if !(f > 0.0 && n > 0.0) || (s - f).abs() < 1e-6 {
        return 0.0;
    }
    let base = f * f / (n * (s - f));
    // At infinity c is f²/(N(s−f)): the sign of z−s is positive there.
    let diameter_m = if !z.is_finite() { base } else { base * (z - s) / z };
    diameter_m * 1000.0
}

/// A circle-of-confusion radius in pixels of a `width_px`-wide frame, from the sensor diameter.
pub fn coc_radius_px(diameter_mm: f32, sensor_width_mm: f32, width_px: f32) -> f32 {
    if !(sensor_width_mm > 0.0) {
        return 0.0;
    }
    diameter_mm / sensor_width_mm * width_px / 2.0
}

/// **Open up**: the extra blur only, added in quadrature to the shot's own, so an already-soft
/// background isn't blurred twice. Both radii are unsigned here; the sign comes from `z − s`.
pub fn open_up_radius(f_mm: f32, n_shot: f32, n_target: f32, s_m: f32, z_m: f32, sensor_mm: f32, width_px: f32) -> f32 {
    let r_shot = coc_radius_px(coc_sensor_mm(f_mm, n_shot, s_m, z_m), sensor_mm, width_px);
    let r_target = coc_radius_px(coc_sensor_mm(f_mm, n_target.max(0.5), s_m, z_m), sensor_mm, width_px);
    let sign = if z_m >= s_m { 1.0 } else { -1.0 };
    sign * (r_target * r_target - r_shot * r_shot).max(0.0).sqrt()
}

/// **Simulate another lens**: the same subject size, so the camera steps back: `s_t = s·f_t/f` and
/// the scene moves to `z_t = z + (s_t − s)`. Then the thin lens with the target lens, minus the
/// shot's own blur in quadrature.
pub fn simulate_radius(
    shot_f_mm: f32,
    shot_n: f32,
    f_target_mm: f32,
    n_target: f32,
    s_m: f32,
    z_m: f32,
    sensor_mm: f32,
    width_px: f32,
) -> f32 {
    let ratio = (f_target_mm / shot_f_mm.max(1e-3)).max(0.01);
    let s_t = s_m * ratio;
    let z_t = z_m + (s_t - s_m);
    let r_shot = coc_radius_px(coc_sensor_mm(shot_f_mm, shot_n, s_m, z_m), sensor_mm, width_px);
    let r_target = coc_radius_px(coc_sensor_mm(f_target_mm, n_target.max(0.5), s_t, z_t), sensor_mm, width_px);
    let sign = if z_m >= s_m { 1.0 } else { -1.0 };
    sign * (r_target * r_target - r_shot * r_shot).max(0.0).sqrt()
}

/// The thin lens's depth of field, metres: the nearest and farthest distances whose blur circle is
/// no wider than `c_mm` (infinite past the hyperfocal distance).
pub fn depth_of_field(f_mm: f32, n: f32, s_m: f32, c_mm: f32) -> (f32, f32) {
    let f = f_mm / 1000.0;
    if !(f > 0.0 && n > 0.0 && c_mm > 0.0) || s_m <= f {
        return (s_m, s_m);
    }
    let base = f * f / (n * (s_m - f)) * 1000.0;
    let far = if base > c_mm { s_m * base / (base - c_mm) } else { f32::INFINITY };
    (s_m * base / (base + c_mm), far)
}

/// The settings with the shot's own f-number and focal length where they're 0 (not moved yet).
fn with_shot(bokeh: &Bokeh, facts: &LensFacts) -> Bokeh {
    Bokeh {
        aperture: if bokeh.aperture > 0.0 { bokeh.aperture } else { facts.shot_f_number },
        focal: if bokeh.focal > 0.0 { bokeh.focal } else { facts.shot_focal_mm },
        ..bokeh.clone()
    }
}

/// The zone that renders sharp for a focus at `s_m`, metres: the target lens's depth of field,
/// never deeper than the shot's own (a blur can't be taken away). None in Manual (no lens maths).
pub fn sharp_zone(bokeh: &Bokeh, facts: &LensFacts, s_m: f32) -> Option<(f32, f32)> {
    let bokeh = &with_shot(bokeh, facts);
    let c = facts.sensor_width_mm * SHARP_SHARE;
    let shot = depth_of_field(facts.shot_focal_mm, facts.shot_f_number.max(0.5), s_m, c);
    let target = match bokeh.mode {
        BokehMode::Open => depth_of_field(facts.focal_mm, bokeh.aperture.max(0.5), s_m, c),
        BokehMode::Simulate => {
            // The camera steps back with the lens (`simulate_radius`): its zone in the shot's metres.
            let focal = bokeh.focal.max(1.0);
            let s_t = s_m * (focal / facts.shot_focal_mm.max(1e-3)).max(0.01);
            let (near, far) = depth_of_field(focal, bokeh.aperture.max(0.5), s_t, c);
            ((near - s_t + s_m).max(1e-3), far - s_t + s_m)
        }
        BokehMode::Manual => return None,
    };
    Some((shot.0.max(target.0), shot.1.min(target.1)))
}

/// **Manual**: no lens maths. The CoC grows with how far a point is from the focus plane in inverse
/// distance, normalised by the scene's own largest difference, up to `max_radius` at Amount 100.
/// Signed as the lens's: `inv_diff` is `1/s − 1/z`, negative in front of the focus (it was the
/// other way round until 28 Nov, so Simple put everything in front behind the subject).
pub fn manual_radius(inv_diff: f32, inv_max: f32, amount: f32, max_radius: f32) -> f32 {
    if inv_max <= 1e-9 {
        return 0.0;
    }
    let t = (inv_diff / inv_max).clamp(-1.0, 1.0);
    t * max_radius * (amount / 100.0).clamp(0.0, 1.0)
}

/// A blur kernel: offsets in pixels and normalised weights (they sum to 1, so energy is kept).
#[derive(Clone, Debug)]
pub struct Kernel {
    pub taps: Vec<(i32, i32, f32)>,
    pub radius: f32,
}

/// The aperture's outline at `theta` (radians), as a fraction of `radius`: a circle, or a regular
/// polygon of `blades` sides, with `rounding` 0..1 blending the polygon into the circle.
fn aperture_edge(theta: f32, blades: u32, rounding: f32) -> f32 {
    if blades < 3 || rounding >= 1.0 {
        return 1.0;
    }
    let n = blades as f32;
    let sector = std::f32::consts::TAU / n;
    let a = theta.rem_euclid(sector) - sector / 2.0;
    // A regular polygon's inradius is R·cos(pi/N): the outline's radius at its flat's middle.
    let polygon = (std::f32::consts::PI / n).cos() / a.cos().max(0.15);
    let round = rounding.clamp(0.0, 1.0);
    round + (1.0 - round) * polygon
}

/// The kernel's weight at radius fraction `t` (0 centre, 1 edge) along `theta`, before
/// normalisation: each shape's own radial profile.
fn profile(shape: BokehShape, t: f32, theta: f32, blades: u32, rounding: f32) -> f32 {
    if t > 1.0 {
        return 0.0;
    }
    match shape {
        BokehShape::Smooth => {
            // Apodised: flat inside 80% of the radius, easing to nothing at the edge.
            let e = ((1.0 - t) / 0.2).clamp(0.0, 1.0);
            e * e * (3.0 - 2.0 * e)
        }
        BokehShape::Blades => {
            let edge = aperture_edge(theta, blades.max(3), rounding.clamp(0.0, 1.0) / 100.0);
            if t <= edge * 0.92 {
                1.0
            } else if t <= edge {
                1.0 - (t - edge * 0.92) / (edge * 0.08).max(1e-4)
            } else {
                0.0
            }
        }
        // Soap bubble: a bright rim.
        BokehShape::Bubble => {
            if t > 0.98 {
                0.0
            } else {
                0.35 + 1.9 * t * t * t
            }
        }
        // Mirror lens: an annulus, nothing in the middle.
        BokehShape::Mirror => {
            if (0.55..=0.98).contains(&t) {
                1.0
            } else {
                0.0
            }
        }
        // Swirled: the disc itself; the render adds the tangential stretch (`swirl`).
        BokehShape::Swirl => {
            let e = ((1.0 - t) / 0.2).clamp(0.0, 1.0);
            e * e * (3.0 - 2.0 * e)
        }
    }
}

/// The kernel for `shape` at `radius` pixels: integer taps on a golden-angle spiral (at most 128,
/// as the brief allows), each weighted by its shape and normalised to sum to 1. `fringe_scale`
/// scales the radii per channel (1 = green, the reference).
pub fn kernel(shape: BokehShape, radius: f32, blades: u32, rounding: f32, fringe_scale: f32) -> Kernel {
    let r = (radius * fringe_scale).max(0.0);
    if r < 1.0 {
        return Kernel { taps: vec![(0, 0, 1.0)], radius: r };
    }
    let mut taps = Vec::new();
    // Two rings of fixed directions for small radii, the golden-angle spiral for large ones.
    if r <= 2.5 {
        for dy in -3..=3 {
            for dx in -3..=3 {
                let t = ((dx * dx + dy * dy) as f32).sqrt() / r;
                let w = profile(shape, t, (dy as f32).atan2(dx as f32), blades, rounding);
                if w > 0.0 {
                    taps.push((dx, dy, w));
                }
            }
        }
    } else {
        let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
        let n = (128.0f32).min((r * r * 1.6).max(24.0)) as usize;
        for i in 0..n {
            // sqrt spreads the samples evenly over the disc's area.
            let t = (((i as f32 + 0.5) / n as f32).sqrt()).min(0.999);
            let theta = i as f32 * golden;
            let w = profile(shape, t, theta, blades, rounding);
            if w <= 0.0 {
                continue;
            }
            let x = (t * theta.cos() * r).round() as i32;
            let y = (t * theta.sin() * r).round() as i32;
            taps.push((x, y, w));
        }
    }
    let sum: f32 = taps.iter().map(|t| t.2).sum();
    if sum <= 1e-9 {
        return Kernel { taps: vec![(0, 0, 1.0)], radius: r };
    }
    for t in &mut taps {
        t.2 /= sum;
    }
    Kernel { taps, radius: r }
}

/// Colour where `weight` says it is known, carried into the pixels around it where it isn't: a
/// normalised convolution at growing radii, the first radius that reaches enough known pixels
/// winning (so nearby colour is preferred). Pixels nothing reaches keep `fallback`.
fn fill_known(colour: &[[f32; 3]], weight: &[f32], w: usize, h: usize, radii: &[usize], fallback: &[[f32; 3]]) -> Vec<[f32; 3]> {
    // From the widest radius in to the nearest, each blending over the last by how much known
    // colour it reaches: no hard switch from one radius to the next (those drew square steps).
    let mut out = fallback.to_vec();
    for (n, &r) in radii.iter().enumerate().rev() {
        let bw = box_blur(weight, w, h, r);
        let chans: Vec<Vec<f32>> = (0..3).map(|ch| box_blur(&colour.iter().zip(weight).map(|(c, k)| c[ch] * k).collect::<Vec<f32>>(), w, h, r)).collect();
        let last = n + 1 == radii.len();
        for i in 0..w * h {
            if bw[i] <= 1e-4 {
                continue;
            }
            let q = if last { 1.0 } else { (bw[i] / 0.15).min(1.0) };
            let c = [chans[0][i] / bw[i], chans[1][i] / bw[i], chans[2][i] / bw[i]];
            out[i] = std::array::from_fn(|ch| out[i][ch] + (c[ch] - out[i][ch]) * q);
        }
    }
    out
}

/// A square box blur of one channel, radius `r`, edges clamped: the local mean the Boost gate and
/// the colour fill use.
fn box_blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0f32; w * h];
    let mut out = vec![0.0f32; w * h];
    use rayon::prelude::*;
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let line = &src[y * w..(y + 1) * w];
        for x in 0..w {
            let (lo, hi) = (x.saturating_sub(r), (x + r).min(w - 1));
            let mut sum = 0.0;
            for v in &line[lo..=hi] {
                sum += v;
            }
            row[x] = sum / (hi - lo + 1) as f32;
        }
    });
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let (lo, hi) = (y.saturating_sub(r), (y + r).min(h - 1));
        for x in 0..w {
            let mut sum = 0.0;
            for yy in lo..=hi {
                sum += tmp[yy * w + x];
            }
            row[x] = sum / (hi - lo + 1) as f32;
        }
    });
    out
}

/// Bilinear sample of a scalar map at pixel coordinates (pixel centres at +0.5), clamped.
fn sample_scalar(data: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let fx = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let top = data[y0 * w + x0] * (1.0 - tx) + data[y0 * w + x1] * tx;
    let bottom = data[y1 * w + x0] * (1.0 - tx) + data[y1 * w + x1] * tx;
    top * (1.0 - ty) + bottom * ty
}

/// Bilinear sample of a colour map, clamped.
fn sample_colour(data: &[[f32; 3]], w: usize, h: usize, x: f32, y: f32) -> [f32; 3] {
    let fx = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    std::array::from_fn(|c| {
        let top = data[y0 * w + x0][c] * (1.0 - tx) + data[y0 * w + x1][c] * tx;
        let bottom = data[y1 * w + x0][c] * (1.0 - tx) + data[y1 * w + x1][c] * tx;
        top * (1.0 - ty) + bottom * ty
    })
}

/// Bilinear resize of colour and coverage (both maps at `w` × `h`) by `k` (≤ 1: down).
fn downscale(colour: &[[f32; 3]], cover: &[f32], w: usize, h: usize, nw: usize, nh: usize) -> (Vec<[f32; 3]>, Vec<f32>) {
    if nw == w && nh == h {
        return (colour.to_vec(), cover.to_vec());
    }
    use rayon::prelude::*;
    let mut c = vec![[0.0f32; 3]; nw * nh];
    let mut a = vec![0.0f32; nw * nh];
    c.par_chunks_mut(nw).zip(a.par_chunks_mut(nw)).enumerate().for_each(|(y, (row, arow))| {
        // Box average over the source area each output pixel covers.
        let y0 = y * h / nh;
        let y1 = (((y + 1) * h / nh).max(y0 + 1)).min(h);
        for x in 0..nw {
            let x0 = x * w / nw;
            let x1 = (((x + 1) * w / nw).max(x0 + 1)).min(w);
            let mut acc = [0.0f32; 3];
            let mut ac = 0.0;
            let mut n = 0.0;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = yy * w + xx;
                    for ch in 0..3 {
                        acc[ch] += colour[i][ch];
                    }
                    ac += cover[i];
                    n += 1.0;
                }
            }
            row[x] = if n > 0.0 { acc.map(|v| v / n) } else { [0.0; 3] };
            arow[x] = if n > 0.0 { ac / n } else { 0.0 };
        }
    });
    (c, a)
}

/// A blur of one colour map and one coverage map with `kernel`, edges clamped, on all cores.
fn blur(colour: &[[f32; 3]], cover: &[f32], w: usize, h: usize, k: &Kernel) -> (Vec<[f32; 3]>, Vec<f32>) {
    use rayon::prelude::*;
    let mut out = vec![[0.0f32; 3]; w * h];
    let mut outa = vec![0.0f32; w * h];
    out.par_chunks_mut(w).zip(outa.par_chunks_mut(w)).enumerate().for_each(|(y, (row, arow))| {
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            let mut ac = 0.0;
            for &(dx, dy, wt) in &k.taps {
                let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                let i = yy * w + xx;
                for ch in 0..3 {
                    acc[ch] += colour[i][ch] * wt;
                }
                ac += cover[i] * wt;
            }
            row[x] = acc;
            arow[x] = ac;
        }
    });
    (out, outa)
}

/// The swirl's tangential smear: rotate samples around the frame's centre, more toward the corners,
/// for the Helios-style stretched bokeh. Applied to a layer's blurred colour and coverage.
fn swirl(c: &[[f32; 3]], a: &[f32], w: usize, h: usize, strength: f32) -> (Vec<[f32; 3]>, Vec<f32>) {
    if strength <= 1e-3 {
        return (c.to_vec(), a.to_vec());
    }
    use rayon::prelude::*;
    let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
    let max_r = (cx * cx + cy * cy).sqrt().max(1.0);
    let weights = [0.14f32, 0.2, 0.32, 0.2, 0.14];
    let angles = [-1.0f32, -0.5, 0.0, 0.5, 1.0];
    let mut oc = vec![[0.0f32; 3]; w * h];
    let mut oa = vec![0.0f32; w * h];
    oc.par_chunks_mut(w).zip(oa.par_chunks_mut(w)).enumerate().for_each(|(y, (row, arow))| {
        for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let rf = (dx * dx + dy * dy).sqrt() / max_r;
            let angle = strength * rf * 0.45;
            let mut acc = [0.0f32; 3];
            let mut ac = 0.0;
            for (wt, k) in weights.iter().zip(angles.iter()) {
                let an = angle * k;
                let (s, co) = an.sin_cos();
                let sx = cx + dx * co - dy * s + 0.5;
                let sy = cy + dx * s + dy * co + 0.5;
                let col = sample_colour(c, w, h, sx, sy);
                for ch in 0..3 {
                    acc[ch] += col[ch] * wt;
                }
                ac += sample_scalar(a, w, h, sx, sy) * wt;
            }
            row[x] = acc;
            arow[x] = ac;
        }
    });
    (oc, oa)
}

/// The cat's-eye squeeze: sample a layer's blurred colour and coverage offset toward the frame's
/// centre by an amount that grows with distance from it, as a real aperture's outline does toward
/// the corners. `amount` 0..1.
fn cats_eye(c: &[[f32; 3]], a: &[f32], w: usize, h: usize, amount: f32, radius: f32) -> (Vec<[f32; 3]>, Vec<f32>) {
    if amount <= 1e-3 || radius < 0.5 {
        return (c.to_vec(), a.to_vec());
    }
    use rayon::prelude::*;
    let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
    let max_r = (cx * cx + cy * cy).sqrt().max(1.0);
    let mut oc = vec![[0.0f32; 3]; w * h];
    let mut oa = vec![0.0f32; w * h];
    oc.par_chunks_mut(w).zip(oa.par_chunks_mut(w)).enumerate().for_each(|(y, (row, arow))| {
        for x in 0..w {
            let (dx, dy) = (cx - x as f32, cy - y as f32);
            let dist = (dx * dx + dy * dy).sqrt();
            let rf = dist / max_r;
            let push = amount * rf * radius * 0.55;
            let (ox, oy) = if dist > 1e-3 { (dx / dist * push, dy / dist * push) } else { (0.0, 0.0) };
            let sx = x as f32 + 0.5 + ox;
            let sy = y as f32 + 0.5 + oy;
            row[x] = sample_colour(c, w, h, sx, sy);
            arow[x] = sample_scalar(a, w, h, sx, sy);
        }
    });
    (oc, oa)
}

/// The mask refinement at the photo's own resolution (`w` x `h`, the part a `frame` places in the
/// whole photo): per pixel, how much is kept sharp (`keep`) and how much is sent to the background
/// (`blur`), 0..1 each. The painted strokes, the subject kept sharp, and Edge (a guided filter by
/// the photo's lightness, so a rough stroke round hair follows the strands). None when nothing is
/// set, so an unrefined Bokeh is exactly as before.
pub struct Refine {
    pub w: usize,
    pub h: usize,
    pub keep: Vec<f32>,
    pub blur: Vec<f32>,
    /// Edge's guided-filter radius (photo pixels) and its guide, for the sharp slab's own edge.
    pub edge: Option<(usize, Vec<f32>)>,
}

impl Refine {
    pub fn new(image: &SceneImage, bokeh: &Bokeh, subject: Option<&Grid>, frame: Option<&Frame>) -> Option<Refine> {
        if !bokeh.refined() {
            return None;
        }
        use rayon::prelude::*;
        let (w, h) = (image.width, image.height);
        let full_w = frame.map_or(w as f32, |f| f.full_w.max(1.0));
        let full_h = frame.map_or(h as f32, |f| f.full_h.max(1.0));
        let aspect = full_w / full_h;
        let paint = |strokes: &[crate::gradient::Stroke]| (!strokes.is_empty()).then(|| Grid::painted(strokes, aspect));
        let keep_grid = paint(&bokeh.keep_strokes);
        let blur_grid = paint(&bokeh.blur_strokes);
        let protect = (bokeh.protect_subject / 100.0).clamp(0.0, 1.0);
        let subject = subject.filter(|m| protect > 0.0 && m.w >= 2 && m.h >= 2);
        // Protect with no subject found (on by default since 29 Nov) and nothing else set: no
        // refinement at all, so the render is exactly the unrefined one.
        if keep_grid.is_none() && blur_grid.is_none() && subject.is_none() && bokeh.edge_refine <= 0.0 {
            return None;
        }
        let frac = |i: usize| frame.map_or((((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32), |f| f.frac(i, w));
        let mut keep: Vec<f32> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (u, v) = frac(i);
                let painted = keep_grid.as_ref().map_or(0.0, |g| g.at(u, v));
                let kept = subject.map_or(0.0, |m| protect * m.at(u, v));
                painted.max(kept).clamp(0.0, 1.0)
            })
            .collect();
        let mut blur: Vec<f32> = match &blur_grid {
            Some(g) => (0..w * h).into_par_iter().map(|i| {
                let (u, v) = frac(i);
                g.at(u, v).clamp(0.0, 1.0)
            }).collect(),
            None => vec![0.0; w * h],
        };
        let edge_share = (bokeh.edge_refine / 100.0).clamp(0.0, 1.0);
        let edge = (edge_share > 0.0).then(|| {
            // Up to 0.8% of the photo's long side (about 50 px on a 24 MP photo), at least 2 px.
            let r = ((edge_share * 0.008 * full_w.max(full_h)).round() as usize).max(2);
            // The guide: lightness on a perceptual scale, so a dark-haired head on a bright sky and
            // dark hair on a dark coat both have an edge to follow.
            let guide: Vec<f32> = image
                .px
                .par_iter()
                .map(|c| (0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2]).max(0.0).powf(1.0 / 2.4).min(1.5))
                .collect();
            (r, guide)
        });
        if let Some((r, guide)) = &edge {
            // The strokes follow the photo's edges (only where there is paint, so the rest is untouched).
            if keep_grid.is_some() || subject.is_some() {
                keep = crate::tools::guided_filter(guide, &keep, w, h, *r, 2e-3).into_iter().map(|v| v.clamp(0.0, 1.0)).collect();
            }
            if blur_grid.is_some() {
                blur = crate::tools::guided_filter(guide, &blur, w, h, *r, 2e-3).into_iter().map(|v| v.clamp(0.0, 1.0)).collect();
            }
        }
        Some(Refine { w, h, keep, blur, edge })
    }

    /// (keep, blur) at a fraction of the part (0..1 across this image, not the whole photo).
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let (fx, fy) = (x * self.w as f32, y * self.h as f32);
        (sample_scalar(&self.keep, self.w, self.h, fx, fy), sample_scalar(&self.blur, self.w, self.h, fx, fy))
    }
}

/// A control depth moved by the refinement: kept sharp pulls it to the focus, Blur pushes it to
/// `away` (the far end, or the near one when the focus is on the background).
pub fn refined_control(c: f32, focus: f32, away: f32, keep: f32, blur: f32) -> f32 {
    let c = c + (focus - c) * keep;
    c + (away - c) * blur
}

/// Where the focus is: the control depth (0..1, 1 nearest). The subject's matte's median when
/// `focus_auto` and a matte is there, else the picked point.
pub fn focus_control(depth: &Refined, subject: Option<&Grid>, bokeh: &Bokeh) -> f32 {
    if bokeh.focus_auto {
        if let Some(m) = subject.filter(|m| m.w >= 2 && m.h >= 2) {
            let mut values: Vec<f32> = Vec::new();
            let step = (m.w * m.h / 20_000).max(1);
            for i in (0..m.data.len()).step_by(step) {
                if m.data[i] > 0.5 {
                    let (u, v) = (((i % m.w) as f32 + 0.5) / m.w as f32, ((i / m.w) as f32 + 0.5) / m.h as f32);
                    values.push(depth.control.at(u, v));
                }
            }
            if !values.is_empty() {
                values.sort_by(f32::total_cmp);
                return values[values.len() / 2].clamp(0.0, 1.0);
            }
        }
    }
    depth.control.at(bokeh.focus_u.clamp(0.0, 1.0), bokeh.focus_v.clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

/// The bokeh render: `None` when it is off (so a photo without it stays bit-identical).
///
/// `image` is scene-linear light (after lens corrections, defringe and removals), `frame` where a
/// zoomed-in part sits in the whole photo (the CoC is in the whole photo's pixels, matching the
/// preview and the export), and `exposure` the stops the pipeline will apply afterwards, for the
/// Boost's mid-grey reference.
pub fn apply(
    image: &SceneImage,
    depth: &Refined,
    bokeh: &Bokeh,
    lens: Option<&LensShot>,
    subject: Option<&Grid>,
    frame: Option<&Frame>,
    exposure: f32,
) -> Option<SceneImage> {
    if !bokeh.enabled {
        return None;
    }
    let (w, h) = (image.width, image.height);
    if w < 4 || h < 4 {
        return None;
    }
    let facts = LensFacts::from_shot(lens);
    let bokeh = &with_shot(bokeh, &facts);
    let full_w = frame.map_or(w as f32, |f| f.full_w.max(1.0));
    let full_h = frame.map_or(h as f32, |f| f.full_h.max(1.0));
    let long_px = full_w.max(full_h);
    let max_radius = MAX_RADIUS_SHARE * long_px;
    let (d_near, d_far) = depth.anchors.unwrap_or((1.0, 10.0));
    let metric = depth.anchors.is_some();

    // The focus, and the metric rescale the brief asks for: when EXIF knows the focus distance,
    // the scene's own metres are scaled so the focus point sits at that distance.
    let focus = focus_control(depth, subject, bokeh);
    // Mask refinement (painted Keep sharp / Blur, the subject kept, Edge): None when unset.
    let refine = Refine::new(image, bokeh, subject, frame);
    // Where Blur sends a pixel: the far end, or the nearest when the focus is far back.
    let away = if focus > 0.5 { 0.0 } else { 1.0 };
    let focus_z = if metric { crate::scene::metres_of(focus, d_near, d_far) } else { 1.0 };
    let scale = facts.exif_focus_m.filter(|d| *d > 0.0).map(|d| d / focus_z.max(1e-3)).unwrap_or(1.0);
    let s_m = focus_z * scale;
    let range = (bokeh.focus_range / 100.0).clamp(0.0, 1.0);
    let ratio = (d_far / d_near).max(1.001);
    // The in-focus band, in the same units the CoC is worked in: metres when the scene has metric
    // anchors, else control depth.
    let manual_mode = bokeh.mode == BokehMode::Manual || !metric;
    // With a lens, the f-number's own depth of field, and Focus range kept sharp beyond it either side.
    let (band_lo, band_hi) = if metric {
        let (lo, hi) = sharp_zone(bokeh, &facts, s_m).unwrap_or((s_m, s_m));
        let grow = ratio.powf(0.5 * range);
        (lo / grow, hi * grow)
    } else {
        let half = 0.5 * range;
        (focus - half, focus + half)
    };
    let band_width = if band_hi.is_finite() { band_hi - band_lo } else { 2.0 * (s_m - band_lo) };
    let band_soft = (band_width * 0.35).max(if metric { 0.01 } else { 0.002 });
    // CoC at a distance, in full-photo pixels, signed. The sensor's width is the photo's long side,
    // upright or not.
    let radius_of = |z_m: f32| -> f32 {
        let z = if z_m.is_finite() { z_m * scale } else { f32::INFINITY };
        let r = match bokeh.mode {
            BokehMode::Open => open_up_radius(
                facts.focal_mm,
                facts.shot_f_number.max(0.5),
                bokeh.aperture,
                s_m,
                z,
                facts.sensor_width_mm,
                long_px,
            ),
            BokehMode::Simulate => simulate_radius(
                facts.shot_focal_mm,
                facts.shot_f_number.max(0.5),
                bokeh.focal.max(1.0),
                bokeh.aperture,
                s_m,
                z,
                facts.sensor_width_mm,
                long_px,
            ),
            BokehMode::Manual => 0.0,
        };
        // The manual mode (or a scene with no metric anchors) works in inverse-distance space,
        // filled in below once the map's largest difference is known.
        if r.is_finite() {
            r
        } else {
            0.0
        }
    };
    let inv_max = if bokeh.mode == BokehMode::Manual || !metric {
        // The scene's own largest inverse-distance difference from the focus, sampled over the map.
        let step = ((w * h) / 4096).max(1);
        let mut peak = 0.0f32;
        for i in (0..w * h).step_by(step) {
            let (fx, fy) = frame.map_or((((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32), |f| f.frac(i, w));
            let (n, fr, _) = depth.edges.as_ref().map_or((depth.control.at(fx, fy), depth.control.at(fx, fy), 1.0), |e| e.at(fx, fy));
            for c in [n, fr] {
                let z = if metric { crate::scene::metres_of(c, d_near, d_far) * scale } else { (1.0 - c) + 0.01 };
                peak = peak.max((1.0 / z - 1.0 / s_m).abs());
            }
        }
        peak.max(1e-6)
    } else {
        1.0
    };
    let manual_z = |c: f32| if metric { crate::scene::metres_of(c, d_near, d_far) * scale } else { (1.0 - c) + 0.01 };

    // How much the working copy is shrunk so the largest radius is at most MAX_WORK_RADIUS.
    let scene_long = w.max(h) as f32;
    let probe = [0.0f32, 0.25, 0.5, 0.75, 1.0];
    let mut r_max = if manual_mode { MAX_RADIUS_SHARE * long_px * (bokeh.amount / 100.0).clamp(0.0, 1.0) } else { 0.0 };
    for &c in &probe {
        let z = manual_z(c);
        r_max = r_max.max(radius_of(z).abs());
    }
    // The brief's cap: a radius past 4% of the long side is cut, so the largest radius (and with it
    // the working copy's shrink) can't run away on a near foreground.
    r_max = r_max.min(max_radius);
    let mut k = (MAX_WORK_RADIUS / r_max.max(1e-3)).min(1.0);
    // Also keep the working picture around a million pixels for the preview's budget.
    k = k.min((1_000_000.0 / (scene_long * scene_long)).sqrt().min(1.0));
    let (ww, wh) = (((w as f32) * k).round().max(1.0) as usize, ((h as f32) * k).round().max(1.0) as usize);

    // The working colour and coverage; the original colour for the focus slab's full-resolution fill.
    let (mut colour, _cover) = downscale(&image.px, &vec![1.0f32; w * h], w, h, ww, wh);
    // Boost: bright AND standing out from their surroundings gain up to ~3 stops; skies never.
    if bokeh.boost > 1e-3 {
        let gain_exposure = 2f32.powf(exposure);
        let luma: Vec<f32> = colour.iter().map(|c| (0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2]) * gain_exposure).collect();
        let mean = box_blur(&luma, ww, wh, ((ww.max(wh) / 100).max(1)) as usize);
        let strength = (2f32.powf(3.0 * bokeh.boost / 100.0) - 1.0).max(0.0);
        for i in 0..ww * wh {
            let (fx, fy) = frame.map_or(
                (((i % ww) as f32 + 0.5) / ww as f32, ((i / ww) as f32 + 0.5) / wh as f32),
                |f| {
                    let px = (i % ww) as f32 * w as f32 / ww as f32;
                    let py = (i / ww) as f32 * h as f32 / wh as f32;
                    ((f.x0 + px + 0.5) / f.full_w, (f.y0 + py + 0.5) / f.full_h)
                },
            );
            let sky = depth.sky.as_ref().map_or(0.0, |s| s.at(fx, fy));
            let bright = ((luma[i] - 0.72) / 0.36).clamp(0.0, 1.0);
            let stands = ((luma[i] - mean[i]) / mean[i].max(1e-4) - 1.0).clamp(0.0, 1.0);
            let gate = bright * stands * (1.0 - sky.clamp(0.0, 1.0));
            if gate > 0.0 {
                let f = 1.0 + strength * gate;
                colour[i] = colour[i].map(|v| v * f);
            }
        }
    }

    // The sharp slab's coverage, at the **photo's own** resolution and straight from the depth map:
    // taken from the shrunken working copy and stretched back up, it stepped at each of its pixels
    // (a quarter-size copy turned every 4 x 4 block of the outline into a stair, which read as a
    // jagged edge round a face as Bokeh grew). The band is in metres, so it goes to control depth
    // first; the two surfaces at a depth edge share it by the edge alpha, as the blur layers do.
    let (far_c, near_c, c_soft) = if metric {
        // The band is in the scene's metres scaled to EXIF's focus distance (`scale`), the depth
        // map's control in its own: back by the scale first, as `bokeh_zone` does (without it the
        // slab sat off the focus whenever the photo had a focus distance).
        let near_c = crate::scene::control_of(band_lo / scale, d_near, d_far);
        let far_c = if band_hi.is_finite() { crate::scene::control_of(band_hi / scale, d_near, d_far) } else { 0.0 };
        let soft = (crate::scene::control_of((band_lo + band_soft) / scale, d_near, d_far) - near_c).abs().max(0.004);
        (far_c.min(near_c), near_c.max(far_c), soft)
    } else {
        (band_lo, band_hi, band_soft)
    };
    let smooth = |lo: f32, hi: f32, x: f32| {
        let t = ((x - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let cover = |c: f32| smooth(far_c - c_soft, far_c, c) * (1.0 - smooth(near_c, near_c + c_soft, c));
    // Where a Blur stroke sends a pixel: the background around the brush (the depth map's farthest
    // within about 1.5% of the photo, or nearest when the focus is far back), so painted Blur takes
    // the blur of what's really behind there, not the far end's (Chris, 29 Nov: a stroke by a
    // sleeve against a bar just behind him came out a much blurrier patch). Where that background
    // is itself in the sharp zone, the far end as before.
    let blur_to = refine.as_ref().filter(|r| r.blur.iter().any(|&b| b > 0.0)).map(|_| {
        let (src, gw, gh) = match depth.edges.as_ref() {
            Some(e) => (if away < 0.5 { e.far.clone() } else { e.near.clone() }, e.w, e.h),
            None => (depth.control.data.clone(), depth.control.w, depth.control.h),
        };
        let r = ((0.015 * gw.max(gh) as f32).round() as usize).max(3);
        let data = if away < 0.5 {
            crate::tools::min_filter(&src, gw, gh, r)
        } else {
            let neg: Vec<f32> = src.iter().map(|v| -v).collect();
            crate::tools::min_filter(&neg, gw, gh, r).into_iter().map(|v| -v).collect()
        };
        Grid { w: gw, h: gh, data }
    });
    #[cfg(test)]
    let blur_to = if tests::OLD_BLUR.with(|o| o.get()) { None } else { blur_to };
    let away_at = |fx: f32, fy: f32| -> f32 {
        match &blur_to {
            Some(g) => {
                let t = g.at(fx, fy);
                let t = if cover(t) > 0.0 { away } else { t };
                // Depth on the brush: toward the far end, or back toward the sharp zone's edge.
                let d = (bokeh.blur_depth / 100.0).clamp(-1.0, 1.0);
                if d >= 0.0 {
                    t + (away - t) * d
                } else {
                    let edge = if away < 0.5 { far_c - c_soft } else { near_c + c_soft };
                    t + (edge - t) * -d
                }
            }
            None => away,
        }
    };
    use rayon::prelude::*;
    let focus_full: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (fx, fy) = frame.map_or((((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32), |f| f.frac(i, w));
            let (n, fr, a) = depth.edges.as_ref().map_or((depth.control.at(fx, fy), depth.control.at(fx, fy), 1.0), |e| e.at(fx, fy));
            let (n, fr) = match &refine {
                Some(rf) => {
                    let to = away_at(fx, fy);
                    (refined_control(n, focus, to, rf.keep[i], rf.blur[i]), refined_control(fr, focus, to, rf.keep[i], rf.blur[i]))
                }
                None => (n, fr),
            };
            let a = a.clamp(0.0, 1.0);
            (a * cover(n) + (1.0 - a) * cover(fr)).clamp(0.0, 1.0)
        })
        .collect();
    // Edge: the sharp slab's own outline snapped to the photo's edges too (a hair against the sky
    // stays sharp where it really is, not where the depth map's softer edge put it).
    // Always at least three of the depth map's cells: the map is coarser than the photo (2048 px on
    // the long side, so 3 photo pixels a cell on a 6000 px photo), and a slab cut from it straight
    // stepped at every cell, a staircase round a face (28 Nov). Snapped to the photo's own edges,
    // the outline follows the face's.
    let cell = {
        let (gw, gh) = depth.edges.as_ref().map_or((depth.control.w, depth.control.h), |e| (e.w, e.h));
        (full_w / gw.max(1) as f32).max(full_h / gh.max(1) as f32)
    };
    let snap_r = ((3.0 * cell).ceil() as usize).max(2);
    let focus_full: Vec<f32> = match refine.as_ref().and_then(|r| r.edge.as_ref()) {
        Some((r, guide)) => crate::tools::guided_filter(guide, &focus_full, w, h, (*r).max(snap_r), 2e-3).into_iter().map(|v| v.clamp(0.0, 1.0)).collect(),
        None => {
            let guide: Vec<f32> = image.px.par_iter().map(|c| (0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2]).max(0.0).powf(1.0 / 2.4).min(1.5)).collect();
            // Then a gentle contrast, so the snapped edge reaches all of the subject (the filter
            // leaves a stair's corner part way, a few pixels inside the face) without hardening
            // a real soft edge's middle.
            crate::tools::guided_filter(&guide, &focus_full, w, h, snap_r, 1e-3).into_iter().map(|v| {
                let t = ((v - 0.1) / 0.8).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }).collect()
        }
    };
    // Diagnostic (29 Nov, BOKEH_DUMP_DIR): the full-size sharp slab as a greyscale PNG. Off: nothing.
    if let Ok(dir) = std::env::var("BOKEH_DUMP_DIR") {
        let _ = std::fs::create_dir_all(&dir);
        let img = image::GrayImage::from_fn(w as u32, h as u32, |x, y| image::Luma([(focus_full[y as usize * w + x as usize].clamp(0.0, 1.0) * 255.0) as u8]));
        let _ = img.save(std::path::Path::new(&dir).join(format!("slab_{w}x{h}.png")));
        eprintln!("[dump] slab {w}x{h}: focus {focus:.4} near_c {near_c:.4} far_c {far_c:.4} soft {c_soft:.4} snap_r {snap_r} refine {}", refine.is_some());
    }
    // The slab on the working copy (each working pixel's share of it, averaged), so the blur
    // layers hold exactly the light the full-size slab doesn't: a face pixel the coarse depth map
    // called background no longer blooms into the background's blur round the face (28 Nov).
    let focus_work: Vec<f32> = {
        let (sx, sy) = (w as f32 / ww as f32, h as f32 / wh as f32);
        (0..ww * wh)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % ww, i / ww);
                let (x0, x1) = ((x as f32 * sx) as usize, (((x + 1) as f32 * sx).ceil() as usize).min(w).max(1));
                let (y0, y1) = ((y as f32 * sy) as usize, (((y + 1) as f32 * sy).ceil() as usize).min(h).max(1));
                let (x0, y0) = (x0.min(x1 - 1), y0.min(y1 - 1));
                let mut sum = 0.0f32;
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        sum += focus_full[yy * w + xx];
                    }
                }
                sum / ((x1 - x0) * (y1 - y0)) as f32
            })
            .collect()
    };
    // The nearby far surface (the depth map's farthest within a few cells), for the share of a
    // pixel outside the slab that the depth map put in focus: its own depth is the coarse map's
    // mistake, the background just beside it is the better guess.
    let far_near_by = {
        let (src, gw, gh) = match depth.edges.as_ref() {
            Some(e) => (e.far.clone(), e.w, e.h),
            None => (depth.control.data.clone(), depth.control.w, depth.control.h),
        };
        Grid { w: gw, h: gh, data: crate::tools::min_filter(&src, gw, gh, 3) }
    };

    // Layers, front to back: 7 nearer buckets (nearest first), the focus slab, 7 farther buckets.
    // Index 0 is unused so the arithmetic stays plain.
    let layers = 2 * SIDE_BUCKETS + 2;
    let mut lc = vec![vec![[0.0f32; 3]; ww * wh]; layers];
    let mut la = vec![vec![0.0f32; ww * wh]; layers];
    // Radii per layer: the focus slab is sharp; bucket b has the geometric mean of its range.
    let r0 = (r_max * k / 64.0).max(0.6);
    let mut lr = vec![0.0f32; layers];
    for b in 0..SIDE_BUCKETS {
        let r = r0 * 2f32.powi(b as i32) * 1.4142;
        // Nearer buckets: the far-in-front one (b = last) is nearest the camera and comes first.
        lr[SIDE_BUCKETS - b] = r;
        lr[FOCUS_LAYER + 1 + b] = r;
    }
    /// The layer for a signed radius, and the share going to the next bucket out: soft edges
    /// between buckets so a CoC that grows across a boundary isn't banded.
    fn bucket(r: f32, r0: f32) -> (usize, usize, f32) {
        let a = r.abs();
        if a <= r0 {
            return (FOCUS_LAYER, FOCUS_LAYER, 0.0);
        }
        let u = (a / r0).log2().clamp(0.0, (SIDE_BUCKETS as f32) - 0.001);
        let b = u.floor() as usize;
        let f = u - b as f32;
        if r < 0.0 {
            let z = SIDE_BUCKETS - b;
            let next = if b + 1 < SIDE_BUCKETS { z - 1 } else { z };
            (z, next, f)
        } else {
            let z = FOCUS_LAYER + 1 + b;
            let next = if b + 1 < SIDE_BUCKETS { z + 1 } else { z };
            (z, next, f)
        }
    }

    // The colour behind the slab's soft edge: a pixel part subject, part background gives its
    // background share the background's own colour (the pixels just outside the slab), not its
    // mixed one, or the subject's light blooms into the background's blur (cause 2 of the edge
    // report, 28 Nov).
    let behind_colour = {
        let wgt: Vec<f32> = focus_work.iter().map(|f| (1.0 - f).clamp(0.0, 1.0).powi(4)).collect();
        fill_known(&colour, &wgt, ww, wh, &[1, 2, 4], &colour)
    };
    let mut assign = |i: usize, layer: usize, wt: f32, c: [f32; 3]| {
        if wt <= 0.0 {
            return;
        }
        let a = &mut la[layer][i];
        let cur = *a;
        let next = cur + wt;
        if next > 1e-9 {
            for ch in 0..3 {
                lc[layer][i][ch] = (lc[layer][i][ch] * cur + c[ch] * wt) / next;
            }
        }
        *a = next;
    };
    for y in 0..wh {
        for x in 0..ww {
            let i = y * ww + x;
            let (fx, fy) = frame.map_or((((x as f32 + 0.5) / ww as f32), ((y as f32 + 0.5) / wh as f32)), |f| {
                // The working pixel's place in the whole photo, through the part's frame.
                let (px, py) = (x as f32 * w as f32 / ww as f32, y as f32 * h as f32 / wh as f32);
                (((f.x0 + px + 0.5) / f.full_w), ((f.y0 + py + 0.5) / f.full_h))
            });
            let (n, fr, alpha) = depth.edges.as_ref().map_or((depth.control.at(fx, fy), depth.control.at(fx, fy), 1.0), |e| e.at(fx, fy));
            let (n, fr) = match &refine {
                Some(rf) => {
                    let (kp, bl) = rf.at((x as f32 + 0.5) / ww as f32, (y as f32 + 0.5) / wh as f32);
                    let to = away_at(fx, fy);
                    (refined_control(n, focus, to, kp, bl), refined_control(fr, focus, to, kp, bl))
                }
                None => (n, fr),
            };
            let mut rn = radius_of(manual_z(n));
            let mut rf = radius_of(manual_z(fr));
            if bokeh.mode == BokehMode::Manual || !metric {
                let max_r = MAX_RADIUS_SHARE * long_px * (bokeh.amount / 100.0).clamp(0.0, 1.0);
                rn = manual_radius(1.0 / s_m - 1.0 / manual_z(n), inv_max, 100.0, max_r);
                rf = manual_radius(1.0 / s_m - 1.0 / manual_z(fr), inv_max, 100.0, max_r);
            }
            // Inside the focus band the CoC eases to zero, never steps (the brief's smooth ramp).
            let ease = |r: f32, value: f32| -> f32 {
                if range <= 1e-4 {
                    return r;
                }
                let outside = if value < band_lo {
                    (band_lo - value) / band_soft
                } else if value > band_hi {
                    (value - band_hi) / band_soft
                } else {
                    0.0
                };
                r * outside.clamp(0.0, 1.0)
            };
            let zn = manual_z(n);
            let zf = manual_z(fr);
            let ease_value = |c: f32, z: f32| if metric { z } else { c };
            rn = ease(rn, ease_value(n, zn)).clamp(-max_radius, max_radius) * k;
            rf = ease(rf, ease_value(fr, zf)).clamp(-max_radius, max_radius) * k;
            let c = colour[i];
            // The full-size slab's share goes to the focus layer as it is; the rest by depth, in
            // the background's own colour where the pixel is part subject.
            let fs = focus_work[i].clamp(0.0, 1.0);
            assign(i, FOCUS_LAYER, fs, c);
            let c = if fs > 0.02 { behind_colour[i] } else { c };
            // A share the slab doesn't hold but the depth map calls in focus: the background
            // beside it, as the slab's own edge (snapped to the photo) says it isn't the subject.
            let beside = || {
                let cb = far_near_by.at(fx, fy);
                let cb = match &refine {
                    Some(rf) => {
                        let (kp, bl) = rf.at((x as f32 + 0.5) / ww as f32, (y as f32 + 0.5) / wh as f32);
                        refined_control(cb, focus, away_at(fx, fy), kp, bl)
                    }
                    None => cb,
                };
                let mut r = radius_of(manual_z(cb));
                if bokeh.mode == BokehMode::Manual || !metric {
                    let max_r = MAX_RADIUS_SHARE * long_px * (bokeh.amount / 100.0).clamp(0.0, 1.0);
                    r = manual_radius(1.0 / s_m - 1.0 / manual_z(cb), inv_max, 100.0, max_r);
                }
                ease(r, ease_value(cb, manual_z(cb))).clamp(-max_radius, max_radius) * k
            };
            // The two surfaces: the nearer one's share is alpha.
            for (r, wt) in [(rf, 1.0 - alpha.clamp(0.0, 1.0)), (rn, alpha.clamp(0.0, 1.0))] {
                let wt = wt * (1.0 - fs);
                if wt <= 1e-4 {
                    continue;
                }
                let r = if r.abs() <= r0 { beside() } else { r };
                // Never the working copy's focus layer: that layer is the full-size slab's alone.
                // A share outside the slab whose blur is under r0 went there unblurred at the
                // working copy's size (a quarter or less), so where the slab ended inside a face
                // the face showed as blocky, coarse pixels with a stepped edge, and at Protect's
                // low values the band of such pixels grew (29 Nov, P1369511). It takes the
                // lightest blur on its own side instead.
                let r = if r.abs() <= r0 { if r < 0.0 { -r0 * 1.0001 } else { r0 * 1.0001 } } else { r };
                let (base, next, f) = bucket(r, r0);
                if f <= 1e-4 {
                    assign(i, base, wt, c);
                } else {
                    assign(i, base, wt * (1.0 - f), c);
                    assign(i, next, wt * f, c);
                }
            }
        }
    }

    // Blur every layer at its own radius (the focus slab stays sharp), then composite front to
    // back. Colour goes in premultiplied by its coverage, so a blur that reaches past an
    // occluder's edge takes the light of what is visible there (normalised convolution): the
    // "scatter as gather" the brief asks for, with no dark or bright ring round a sharp edge.
    let mut out_c = vec![[0.0f32; 3]; ww * wh];
    let mut out_a = vec![0.0f32; ww * wh];
    // The same composite without the focus slab: what lies behind the subject, for the pixels just
    // outside the full-resolution slab. Taken from the shrunken copy with the slab in it, the
    // subject's own light spread a working pixel or two past its outline (a bright rim round a
    // face on a dark background, 28 Nov).
    let mut back_c = vec![[0.0f32; 3]; ww * wh];
    let mut back_a = vec![0.0f32; ww * wh];
    // In depth order, as a lens sees it (28 Nov, the groom over the bride): the layers in front of
    // the focus are kept apart (premultiplied) and go **over** the full-size sharp slab at the end,
    // so a near, blurred shoulder veils the sharp subject behind it instead of being cut off by
    // it. `rest` is the focus slab and everything behind it.
    let mut front_c = vec![[0.0f32; 3]; ww * wh];
    let mut front_a = vec![0.0f32; ww * wh];
    let mut rest_c = vec![[0.0f32; 3]; ww * wh];
    let mut rest_a = vec![0.0f32; ww * wh];
    // The slab's coverage on the working copy, to find where it spills past the full-size slab.
    let slab_work = la[FOCUS_LAYER].clone();
    for layer in 0..layers {
        let (c, a) = (std::mem::take(&mut lc[layer]), &la[layer]);
        let premul: Vec<[f32; 3]> = c.iter().zip(a.iter()).map(|(c, w)| c.map(|v| v * w)).collect();
        let r = lr[layer];
        let fringe = bokeh.fringe / 100.0;
        let mut bc;
        let mut ba;
        if r >= 0.7 {
            let shape = bokeh.shape;
            let blades = bokeh.blades.clamp(3, 12);
            let rounding = bokeh.blade_rounding;
            // Longitudinal CA: in front of focus purple (red and blue spread more), behind green.
            let front = layer < FOCUS_LAYER;
            let scale_r = if fringe > 0.0 && front { 1.0 + 0.035 * fringe } else { 1.0 };
            let scale_b = scale_r;
            let scale_g = if fringe > 0.0 && !front { 1.0 + 0.035 * fringe } else { 1.0 };
            let kg = kernel(shape, r, blades, rounding, scale_g);
            if (scale_r - 1.0).abs() > 1e-6 || (scale_b - 1.0).abs() > 1e-6 {
                let kr = kernel(shape, r, blades, rounding, scale_r);
                let (cr, _) = blur(&premul, a, ww, wh, &kr);
                let (cg, ag) = blur(&premul, a, ww, wh, &kg);
                let (cb, _) = blur(&premul, a, ww, wh, &kr);
                bc = cg;
                for i in 0..ww * wh {
                    bc[i] = [cr[i][0], bc[i][1], cb[i][2]];
                }
                ba = ag;
            } else {
                let (cc, aa) = blur(&premul, a, ww, wh, &kg);
                bc = cc;
                ba = aa;
            }
            if shape == BokehShape::Swirl {
                let (sc, sa) = swirl(&bc, &ba, ww, wh, 1.0);
                bc = sc;
                ba = sa;
            }
            if bokeh.cats_eye > 1e-3 {
                let (cc, aa) = cats_eye(&bc, &ba, ww, wh, bokeh.cats_eye / 100.0, r);
                bc = cc;
                ba = aa;
            }
        } else {
            // The sharp slab: premultiplied directly (no blur, no resampling).
            bc = premul;
            ba = a.to_vec();
        }
        for i in 0..ww * wh {
            let keep = (1.0 - out_a[i]).max(0.0);
            let a = ba[i].clamp(0.0, 1.0) * keep;
            if a <= 0.0 {
                continue;
            }
            // bc is the layer's premultiplied light: its share is already the coverage `a`.
            for ch in 0..3 {
                out_c[i][ch] += bc[i][ch] * keep;
            }
            out_a[i] += a;
        }
        // Front to back "over" into one of the partial composites.
        let over = |acc_c: &mut [[f32; 3]], acc_a: &mut [f32]| {
            for i in 0..ww * wh {
                let keep = (1.0 - acc_a[i]).max(0.0);
                let a = ba[i].clamp(0.0, 1.0) * keep;
                if a <= 0.0 {
                    continue;
                }
                for ch in 0..3 {
                    acc_c[i][ch] += bc[i][ch] * keep;
                }
                acc_a[i] += a;
            }
        };
        if layer < FOCUS_LAYER {
            // Added, not stacked: one near surface coming towards the camera (a desk front) is
            // split across several near layers, and "over" between those parts left it partly
            // see-through, the hidden fill from far away showing as a box (28 Nov). Each pixel's
            // shares sum to one, so their blurs add back to full cover inside the surface.
            for i in 0..ww * wh {
                for ch in 0..3 {
                    front_c[i][ch] += bc[i][ch];
                }
                front_a[i] += ba[i].max(0.0);
            }
        } else {
            over(&mut rest_c, &mut rest_a);
            if layer > FOCUS_LAYER {
                over(&mut back_c, &mut back_a);
            }
        }
    }
    for i in 0..ww * wh {
        let a = back_a[i].max(1e-6);
        back_c[i] = back_c[i].map(|v| v / a);
    }
    for i in 0..ww * wh {
        if front_a[i] > 1.0 {
            let a = front_a[i];
            front_c[i] = front_c[i].map(|v| v / a);
            front_a[i] = 1.0;
        }
    }
    // What lies hidden behind a near object: the slab and the background carried in under its
    // edge from round about, so through a near object's soft blurred edge the subject shows,
    // as through a real lens, instead of the near object's own colour.
    let rest_filled = {
        let known: Vec<[f32; 3]> = (0..ww * wh).map(|i| rest_c[i].map(|v| v / rest_a[i].max(1e-6))).collect();
        let wgt: Vec<f32> = rest_a.iter().map(|a| ((a - 0.05) / 0.45).clamp(0.0, 1.0)).collect();
        let radii: Vec<usize> = [2usize, 4, 8, 16, 32].into_iter().filter(|r| *r < ww.max(wh)).collect();
        if front_a.iter().any(|a| *a > 1e-3) { fill_known(&known, &wgt, ww, wh, &radii, &known) } else { known }
    };
    // How surely something behind is known near enough to carry in (0..1, smooth: a tent about as
    // wide as the widest fill). Where nothing is, the near layers' own colour is taken as covering
    // the pixel wholly: before, their cover there fell a little or a lot short of full (a blurred,
    // see-through edge, or a surface split over several near layers), and what showed through was
    // the unreached fill's own colour, black, a dark block with a straight edge where the fill's
    // square window stopped reaching (29 Nov, P1368575: the hair over a mirror's frame).
    let reach: Vec<f32> = {
        let wgt: Vec<f32> = rest_a.iter().map(|a| ((a - 0.05) / 0.45).clamp(0.0, 1.0)).collect();
        let r = 16usize.min(ww.max(wh) / 2).max(1);
        box_blur(&box_blur(&wgt, ww, wh, r), ww, wh, r).into_iter().map(|v| (v / 0.05).clamp(0.0, 1.0)).collect()
    };
    for i in 0..ww * wh {
        let a = out_a[i].max(1e-6);
        out_c[i] = out_c[i].map(|v| v / a);
    }

    // Back up to the photo's size; the focus slab comes from the original at full resolution, so
    // in-focus detail is untouched.
    let px: Vec<[f32; 3]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (fx, fy) = (((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32);
            let (sx, sy) = (fx * ww as f32, fy * wh as f32);
            // The focus slab and what is behind it; where a near object hides it, carried in from
            // round about.
            let rest_cover = sample_scalar(&rest_a, ww, wh, sx, sy);
            let filled = sample_colour(&rest_filled, ww, wh, sx, sy);
            let b: [f32; 3] = if rest_cover > 1e-3 {
                let own = sample_colour(&rest_c, ww, wh, sx, sy).map(|v| v / rest_cover);
                let t = (rest_cover / 0.5).clamp(0.0, 1.0);
                std::array::from_fn(|ch| filled[ch] + (own[ch] - filled[ch]) * t)
            } else {
                filled
            };
            let f = focus_full[i];
            // Where the shrunken copy's slab reaches past the full-size one, what is behind the
            // subject instead of its spilled light (when there is something behind to show).
            let spill = (sample_scalar(&slab_work, ww, wh, fx * ww as f32, fy * wh as f32) - f).clamp(0.0, 1.0);
            let behind = sample_scalar(&back_a, ww, wh, fx * ww as f32, fy * wh as f32);
            let take = (spill * 4.0).min(1.0) * ((behind - 0.02) / 0.13).clamp(0.0, 1.0);
            let b = if take > 0.0 {
                let bb = sample_colour(&back_c, ww, wh, fx * ww as f32, fy * wh as f32);
                std::array::from_fn(|ch| b[ch] + (bb[ch] - b[ch]) * take)
            } else {
                b
            };
            // The blurred result where the focus slab doesn't reach; the original inside it; then
            // the near layers' blur over both.
            let orig = image.px[i];
            let mid: [f32; 3] = std::array::from_fn(|ch| b[ch] + (orig[ch] - b[ch]) * f);
            let front = sample_colour(&front_c, ww, wh, sx, sy);
            let front_cover = sample_scalar(&front_a, ww, wh, sx, sy).clamp(0.0, 1.0);
            // Nothing known behind to show through: the near layers' colour fills their shortfall.
            let known_behind = sample_scalar(&reach, ww, wh, sx, sy);
            let cover = front_cover + (1.0 - front_cover) * (1.0 - known_behind);
            let lift = if front_cover > 1e-4 { cover / front_cover } else { 1.0 };
            let cover = if front_cover > 1e-4 { cover } else { front_cover };
            std::array::from_fn(|ch| front[ch] * lift + mid[ch] * (1.0 - cover))
        })
        .collect();
    // Diagnostic (29 Nov, BOKEH_TRACE=1): each term of the final mix across the sharp slab's edge
    // inside the subject, for finding where a dark line comes from. Off: nothing.
    if std::env::var("BOKEH_TRACE").is_ok() {
        let luma = |p: [f32; 3]| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2];
        let matte_at = |i: usize| {
            let (u, v) = frame.map_or((((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32), |f| f.frac(i, w));
            subject.map_or(0.0, |m| m.at(u, v))
        };
        eprintln!("[trace] focus {focus:.4} near_c {near_c:.4} far_c {far_c:.4} soft {c_soft:.4} work {ww}x{wh} k {k:.4} r0 {r0:.3} snap_r {snap_r}");
        for y in (0..h).step_by((h / 24).max(1)) {
            // The first place along the row, inside the subject, where the slab falls through 0.5.
            let row = y * w;
            let Some(x) = (13..w - 13).find(|&x| matte_at(row + x) > 0.9 && matte_at(row + x + 1) > 0.9 && ((focus_full[row + x] - 0.5) * (focus_full[row + x + 1] - 0.5)) < 0.0) else { continue };
            eprintln!("[trace] row {y} edge at x {x} (slab {:.2} -> {:.2})", focus_full[row + x], focus_full[row + x + 1]);
            for xx in x - 12..=x + 12 {
                let i = row + xx;
                let (fx, fy) = ((xx as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                let (sx, sy) = (fx * ww as f32, fy * wh as f32);
                let rest_cover = sample_scalar(&rest_a, ww, wh, sx, sy);
                let own = sample_colour(&rest_c, ww, wh, sx, sy).map(|v| v / rest_cover.max(1e-6));
                let filled = sample_colour(&rest_filled, ww, wh, sx, sy);
                let f = focus_full[i];
                let spill = (sample_scalar(&slab_work, ww, wh, sx, sy) - f).clamp(0.0, 1.0);
                let behind = sample_scalar(&back_a, ww, wh, sx, sy);
                let take = (spill * 4.0).min(1.0) * ((behind - 0.02) / 0.13).clamp(0.0, 1.0);
                let bb = sample_colour(&back_c, ww, wh, sx, sy);
                let front_cover = sample_scalar(&front_a, ww, wh, sx, sy).clamp(0.0, 1.0);
                let front = sample_colour(&front_c, ww, wh, sx, sy);
                eprintln!(
                    "[trace]  x {xx} matte {:.2} slab {f:.2} orig {:.3} out {:.3} | rest_cover {rest_cover:.2} own {:.3} filled {:.3} | spill {spill:.2} behind {behind:.2} take {take:.2} back {:.3} | front_cover {front_cover:.2} front {:.3}",
                    matte_at(i), luma(image.px[i]), luma(px[i]), luma(own), luma(filled), luma(bb), luma(front)
                );
            }
        }
    }
    Some(SceneImage { width: w, height: h, px, source_long: image.source_long })
}

#[cfg(test)]
mod tests {
    thread_local! {
        /// Diagnostics only: Blur strokes sent to the far end, as before 29 Nov.
        pub static OLD_BLUR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    use super::*;
    use crate::edges::EdgeMaps;
    use std::sync::Arc;

    fn flat_depth(w: usize, h: usize, control: f32) -> Refined {
        let grid = Grid { w, h, data: vec![control; w * h] };
        Refined {
            control: Arc::new(grid.clone()),
            sky: None,
            edges: Some(Arc::new(EdgeMaps::flat(&grid))),
            anchors: Some((1.0, 100.0)),
            focal_px: Some(120.0),
            ground: None,
            normals: None,
        }
    }

    #[test]
    fn a_known_thin_lens_circle() {
        // 85 mm at f/1.8, focused at 2 m, a point at 3 m, a 36 mm sensor and a 2400 px frame:
        // sensor diameter 0.085² / (1.8 · 1.915) · 1/3 = 0.699 mm, 46.6 px across, radius 23.3 px.
        let d = coc_sensor_mm(85.0, 1.8, 2.0, 3.0);
        assert!((d - 0.6986).abs() < 0.005, "{d}");
        let r = coc_radius_px(d, 36.0, 2400.0);
        assert!((r - 23.29).abs() < 0.05, "{r}");
        // In front of focus is negative; at the focus distance it is zero.
        assert!(coc_sensor_mm(85.0, 1.8, 2.0, 1.5) < 0.0);
        assert!(coc_sensor_mm(85.0, 1.8, 2.0, 2.0).abs() < 1e-6);
        // At infinity it is the base diameter, positive.
        assert!((coc_sensor_mm(85.0, 1.8, 2.0, f32::INFINITY) - 2.096).abs() < 0.005);
    }

    #[test]
    fn opening_up_adds_only_the_extra_blur_in_quadrature() {
        let (f, s, z, sensor, w) = (85.0, 2.0, 5.0, 36.0, 2400.0);
        let shot = coc_radius_px(coc_sensor_mm(f, 4.0, s, z), sensor, w);
        let target = coc_radius_px(coc_sensor_mm(f, 1.4, s, z), sensor, w);
        let extra = open_up_radius(f, 4.0, 1.4, s, z, sensor, w);
        assert!((extra - (target * target - shot * shot).sqrt()).abs() < 1e-4);
        // Stopping down can't add blur.
        assert_eq!(open_up_radius(f, 4.0, 8.0, s, z, sensor, w), 0.0);
        // And a point already in focus gains blur behind it, none at it.
        assert!(open_up_radius(f, 4.0, 1.4, s, s, sensor, w).abs() < 1e-5);
    }

    #[test]
    fn simulating_the_same_lens_is_no_change_and_a_longer_one_blurs_more() {
        let (s, z, sensor, w) = (2.0, 6.0, 36.0, 2400.0);
        // The "step back" has nothing to remove when the lens is the shot's own.
        assert!(simulate_radius(50.0, 2.0, 50.0, 2.0, s, z, sensor, w).abs() < 1e-4);
        // 85 mm f/1.2 from a 50 mm f/2 frame: more blur.
        let more = simulate_radius(50.0, 2.0, 85.0, 1.2, s, z, sensor, w);
        assert!(more > 10.0, "{more}");
        // The focus point itself stays sharp whatever lens is simulated (the subject is kept the
        // same size by stepping back).
        assert!(simulate_radius(50.0, 2.0, 85.0, 1.2, s, s, sensor, w).abs() < 1e-4);
    }

    #[test]
    fn the_sharp_zone_follows_the_f_number() {
        // 85 mm at f/1.8 focused at 2 m, 0.03 mm: about 1.97 to 2.03 m.
        let (near, far) = depth_of_field(85.0, 1.8, 2.0, 0.03);
        assert!((near - 1.9718).abs() < 0.002 && (far - 2.0290).abs() < 0.002, "{near} {far}");
        // Its ends blur by exactly the circle that counts as sharp.
        assert!((coc_sensor_mm(85.0, 1.8, 2.0, far) - 0.03).abs() < 1e-3);
        assert!((coc_sensor_mm(85.0, 1.8, 2.0, near) + 0.03).abs() < 1e-3);
        // Past the hyperfocal distance it runs to infinity.
        assert!(depth_of_field(24.0, 11.0, 10.0, 0.03).1.is_infinite());

        let shot = LensFacts { focal_mm: 50.0, f_number: 4.0, shot_focal_mm: 50.0, shot_f_number: 4.0, sensor_width_mm: 36.0, exif_focus_m: None };
        let at = |mode: BokehMode, aperture: f32, focal: f32| sharp_zone(&Bokeh { mode, aperture, focal, ..Default::default() }, &shot, 3.0);
        let width = |z: Option<(f32, f32)>| z.map(|(a, b)| b - a).unwrap();
        // Opening up thins it, and it can't grow past the shot's own.
        assert!(width(at(BokehMode::Open, 1.4, 50.0)) < width(at(BokehMode::Open, 2.8, 50.0)));
        assert!(width(at(BokehMode::Open, 2.8, 50.0)) < width(at(BokehMode::Open, 4.0, 50.0)));
        assert_eq!(at(BokehMode::Open, 8.0, 50.0), at(BokehMode::Open, 4.0, 50.0));
        // Simulating the shot's own lens is its own zone, and the focus is always inside.
        let (a, b) = (at(BokehMode::Simulate, 4.0, 50.0).unwrap(), at(BokehMode::Open, 4.0, 50.0).unwrap());
        assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3);
        let z = at(BokehMode::Simulate, 1.2, 135.0).unwrap();
        assert!(z.0 < 3.0 && z.1 > 3.0 && z.1 - z.0 < width(Some(b)));
        assert!(at(BokehMode::Manual, 1.4, 50.0).is_none());
    }

    #[test]
    fn every_aperture_shape_keeps_its_energy() {
        for shape in [BokehShape::Smooth, BokehShape::Blades, BokehShape::Bubble, BokehShape::Swirl, BokehShape::Mirror] {
            for radius in [1.5f32, 4.0, 12.0] {
                let k = kernel(shape, radius, 7, 40.0, 1.0);
                let sum: f32 = k.taps.iter().map(|t| t.2).sum();
                assert!((sum - 1.0).abs() < 1e-3, "{shape:?} at {radius}: {sum}");
                assert!(k.taps.iter().all(|t| t.2 >= 0.0));
                let far = k.taps.iter().map(|t| ((t.0 * t.0 + t.1 * t.1) as f32).sqrt()).fold(0.0, f32::max);
                assert!(far <= radius * 1.5 + 2.0, "{shape:?} at {radius}: tap {far} px out");
            }
        }
        // Bubble brightens toward its rim; mirror has nothing in the middle.
        let bubble = kernel(BokehShape::Bubble, 8.0, 7, 0.0, 1.0);
        let centre = bubble.taps.iter().filter(|t| t.0.abs() + t.1.abs() <= 3).map(|t| t.2).sum::<f32>();
        let rim = bubble.taps.iter().filter(|t| ((t.0 * t.0 + t.1 * t.1) as f32).sqrt() > 6.0).map(|t| t.2).sum::<f32>();
        assert!(rim > centre * 2.0, "bubble: centre {centre}, rim {rim}");
        let mirror = kernel(BokehShape::Mirror, 8.0, 7, 0.0, 1.0);
        assert!(mirror.taps.iter().all(|t| ((t.0 * t.0 + t.1 * t.1) as f32).sqrt() > 3.0));
    }

    #[test]
    fn a_sharp_subject_over_a_bright_background_has_no_halo() {
        // 160 x 100: a dark subject square in the middle, a bright background, the subject in focus
        // and the background far behind. The blurred picture must not grow a bright ring round it.
        let (w, h) = (160usize, 100usize);
        let mut px = vec![[1.6f32, 1.6, 1.6]; w * h];
        for y in 30..70 {
            for x in 60..100 {
                px[y * w + x] = [0.05, 0.05, 0.05];
            }
        }
        let image = SceneImage { width: w, height: h, px: px.clone(), source_long: 160 };
        // Control depth: subject 0.9 (near), background 0.1 (far), hard at its edge.
        let mut data = vec![0.1f32; w * h];
        for y in 30..70 {
            for x in 60..100 {
                data[y * w + x] = 0.9;
            }
        }
        let grid = Grid { w, h, data };
        let depth = Refined {
            control: Arc::new(grid.clone()),
            sky: None,
            edges: Some(Arc::new(EdgeMaps::flat(&grid))),
            anchors: Some((1.0, 100.0)),
            focal_px: Some(120.0),
            ground: None,
            normals: None,
        };
        let bokeh = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_range: 0.0, focus_auto: false, focus_u: 0.5, focus_v: 0.5, ..Default::default() };
        let out = apply(&image, &depth, &bokeh, None, None, None, 0.0).unwrap();
        // After the render the subject is still dark, the background about its own brightness, and
        // just outside the subject's edge there is no ring brighter than the far background.
        let luma = |p: [f32; 3]| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2];
        let inside = luma(out.px[50 * w + 80]);
        assert!(inside < 0.4, "subject washed out: {inside}");
        let far = luma(out.px[5 * w + 5]);
        let mut ring = 0.0f32;
        for y in 26..74 {
            for x in 56..104 {
                let on_edge = (30..70).contains(&y) && (60..100).contains(&x);
                if on_edge {
                    continue;
                }
                let near_edge = y >= 26 && y < 30 && (60..100).contains(&x) || y >= 70 && y < 74 && (60..100).contains(&x);
                let near_side = x >= 56 && x < 60 && (30..70).contains(&y) || x >= 100 && x < 104 && (30..70).contains(&y);
                if near_edge || near_side {
                    ring = ring.max(luma(out.px[y * w + x]));
                }
            }
        }
        assert!(ring <= far * 1.06 + 0.02, "a bright ring: {ring} against the background {far}");
        // Inside the subject, away from the edge, the original light is kept (the focus slab).
        assert!((luma(out.px[50 * w + 80]) - 0.05).abs() < 0.03);
    }

    #[test]
    fn a_slider_not_moved_is_the_shots_own_lens() {
        let shot = LensFacts { focal_mm: 50.0, f_number: 2.8, shot_focal_mm: 50.0, shot_f_number: 2.8, sensor_width_mm: 36.0, exif_focus_m: None };
        let own = with_shot(&Bokeh::default(), &shot);
        assert_eq!((own.aperture, own.focal), (2.8, 50.0));
        assert_eq!(simulate_radius(50.0, 2.8, own.focal, own.aperture, 2.0, 6.0, 36.0, 2400.0), 0.0);
        let moved = with_shot(&Bokeh { aperture: 1.4, focal: 85.0, ..Default::default() }, &shot);
        assert_eq!((moved.aperture, moved.focal), (1.4, 85.0));
    }

    #[test]
    fn the_blur_scales_with_the_photo_upright_or_not() {
        // How far a hard edge behind the focus spreads, as a share of the long side.
        let spread = |w: usize, h: usize| {
            let control = crate::scene::control_of(10.0, 1.0, 100.0);
            let mut data = vec![control; w * h];
            for v in &mut data[w * (h * 9 / 10)..] {
                *v = crate::scene::control_of(2.6, 1.0, 100.0);
            }
            let grid = Grid { w, h, data };
            let depth = Refined { control: Arc::new(grid.clone()), sky: None, edges: Some(Arc::new(EdgeMaps::flat(&grid))), anchors: Some((1.0, 100.0)), focal_px: Some(120.0), ground: None, normals: None };
            let px = (0..w * h).map(|i| if i % w < w / 2 { [0.1; 3] } else { [0.5; 3] }).collect();
            let image = SceneImage { width: w, height: h, px, source_long: w.max(h) };
            let bokeh = Bokeh { enabled: true, aperture: 0.95, focus_auto: false, focus_u: 0.5, focus_v: 0.95, ..Default::default() };
            let out = apply(&image, &depth, &bokeh, None, None, None, 0.0).unwrap();
            let row = &out.px[w * (h * 2 / 5)..][..w];
            let at = |t: f32| row.iter().position(|p| p[0] >= 0.1 + 0.4 * t).unwrap() as f32;
            (at(0.9) - at(0.1)) / w.max(h) as f32
        };
        let wide = spread(1200, 800);
        assert!((spread(2400, 1600) / wide - 1.0).abs() < 0.2, "{wide} {}", spread(2400, 1600));
        assert!((spread(800, 1200) / wide - 1.0).abs() < 0.2, "{wide} {}", spread(800, 1200));
    }

    /// A fine checkerboard (detail a blur wipes out): the left half near (in focus), the right far.
    fn textured_two_planes(w: usize, h: usize) -> (SceneImage, Refined) {
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| if ((i % w) / 2 + (i / w) / 2) % 2 == 0 { [0.9; 3] } else { [0.1; 3] }).collect();
        let image = SceneImage { width: w, height: h, px, source_long: w.max(h) };
        let data: Vec<f32> = (0..w * h).map(|i| if i % w < w / 2 { 0.9 } else { 0.1 }).collect();
        let grid = Grid { w, h, data };
        let depth = Refined {
            control: Arc::new(grid.clone()),
            sky: None,
            edges: Some(Arc::new(EdgeMaps::flat(&grid))),
            anchors: Some((1.0, 100.0)),
            focal_px: Some(120.0),
            ground: None,
            normals: None,
        };
        (image, depth)
    }

    /// How much fine detail is left in a box (mean step between neighbours; 0.4 is the sharp board,
    /// whose 2 px squares change at every other step).
    fn detail(img: &SceneImage, x0: usize, x1: usize, y0: usize, y1: usize) -> f32 {
        let w = img.width;
        let mut sum = 0.0;
        let mut n = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                sum += (img.px[y * w + x][1] - img.px[y * w + x + 1][1]).abs() + (img.px[y * w + x][1] - img.px[(y + 1) * w + x][1]).abs();
                n += 2.0;
            }
        }
        sum / n
    }

    fn stroke_over(x0: f32, x1: f32, y: f32, size: f32) -> crate::gradient::Stroke {
        crate::gradient::Stroke { points: vec![[x0, y], [x1, y]], size, feather: 0.0, erase: false }
    }

    #[test]
    fn keep_sharp_strokes_keep_the_background_sharp_and_blur_strokes_blur_the_focus() {
        let (w, h) = (200usize, 120usize);
        let (image, depth) = textured_two_planes(w, h);
        let base = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: false, focus_u: 0.25, focus_v: 0.5, ..Default::default() };
        let plain = apply(&image, &depth, &base, None, None, None, 0.0).unwrap();
        // As found: the near half sharp, the far half blurred.
        assert!(detail(&plain, 20, 70, 40, 80) > 0.3, "focus side not sharp");
        assert!(detail(&plain, 130, 180, 40, 80) < 0.12, "background not blurred");
        // Keep sharp painted over a band of the background; Blur over a band of the focus side.
        let refined = Bokeh {
            keep_strokes: vec![stroke_over(0.62, 0.92, 0.5, 0.12)],
            blur_strokes: vec![stroke_over(0.08, 0.38, 0.5, 0.12)],
            ..base.clone()
        };
        let out = apply(&image, &depth, &refined, None, None, None, 0.0).unwrap();
        assert!(detail(&out, 135, 175, 52, 68) > 0.3, "Keep sharp didn't: {}", detail(&out, 135, 175, 52, 68));
        assert!(detail(&out, 25, 65, 52, 68) < 0.12, "Blur didn't: {}", detail(&out, 25, 65, 52, 68));
        // Away from the strokes nothing changed.
        assert!((detail(&out, 20, 70, 5, 20) - detail(&plain, 20, 70, 5, 20)).abs() < 0.05);
        assert!((detail(&out, 130, 180, 100, 115) - detail(&plain, 130, 180, 100, 115)).abs() < 0.05);
        // An erase stroke over the Keep sharp paint gives the background its blur back.
        let mut erased = refined.clone();
        erased.keep_strokes.push(crate::gradient::Stroke { erase: true, size: 0.2, ..stroke_over(0.6, 0.95, 0.5, 0.2) });
        let out = apply(&image, &depth, &erased, None, None, None, 0.0).unwrap();
        assert!(detail(&out, 135, 175, 52, 68) < 0.12, "erase didn't take the paint away");
    }

    /// Diagnostic (29 Nov, P-suit at a bar): a Blur stroke over a dark sleeve's edge against a
    /// mid-distance background. Prints how far the dark smears into the background on a row under
    /// the stroke and on a row away from it.
    #[test]
    #[ignore]
    fn blur_stroke_over_an_edge_diag() {
        let (w, h) = (300usize, 160usize);
        // Dark sleeve on the left; a fine checkerboard background (detail a blur wipes out).
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| if i % w < 150 { [0.02; 3] } else if ((i % w) / 2 + (i / w) / 2) % 2 == 0 { [0.9; 3] } else { [0.4; 3] }).collect();
        let image = SceneImage { width: w, height: h, px, source_long: w };
        // Sleeve near (0.9), background mid (0.6), a far strip at the top (0.02) so the range is deep.
        let data: Vec<f32> = (0..w * h).map(|i| if i / w < 12 { 0.02 } else if i % w < 150 { 0.9 } else { 0.6 }).collect();
        let grid = Grid { w, h, data };
        let depth = Refined { control: Arc::new(grid.clone()), sky: None, edges: Some(Arc::new(EdgeMaps::flat(&grid))), anchors: Some((1.0, 100.0)), focal_px: Some(300.0), ground: None, normals: None };
        let base = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 25.0, focus_auto: false, focus_u: 0.25, focus_v: 0.6, protect_subject: 0.0, ..Default::default() };
        let painted = Bokeh { blur_strokes: vec![stroke_over(0.45, 0.75, 0.5, 0.1)], ..base.clone() };
        let edged = Bokeh { edge_refine: 50.0, ..painted.clone() };
        for (name, b, old) in [("plain", &base, false), ("stroke old", &painted, true), ("stroke new", &painted, false), ("new+edge", &edged, false)] {
            OLD_BLUR.with(|o| o.set(old));
            let out = apply(&image, &depth, b, None, None, None, 0.0).unwrap();
            OLD_BLUR.with(|o| o.set(false));
            let line: Vec<String> = (130..230).step_by(6).map(|x| format!("{:.2}", out.px[80 * w + x][1])).collect();
            eprintln!("{name:11} row 80: {}", line.join(" "));
            eprintln!("{name:11} bg detail under stroke {:.3}, off stroke {:.3}", detail(&out, 200, 220, 72, 88), detail(&out, 200, 220, 130, 146));
        }
    }

    /// Diagnostic (29 Nov, bride's hair): a near, blurred head against a far wall, the focus on a
    /// mid-distance subject, a Blur stroke over the head's top. Writes the render with the stroke
    /// sending pixels to the far end (old) and to the nearby background (new) to BOKEH_DIAG_DIR.
    #[test]
    #[ignore]
    fn blur_stroke_square_block_diag() {
        let dir = std::env::var("BOKEH_DIAG_DIR").unwrap_or_else(|_| "/tmp/bokeh-diag".into());
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        let (w, h) = (900usize, 600usize);
        let (cx, cy, rad) = (300.0f32, 380.0f32, 200.0f32);
        let head = |x: f32, y: f32| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < rad;
        let subj = |x: f32, y: f32| (600.0..800.0).contains(&x) && y > 150.0;
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let chk = ((i % w) / 6 + (i / w) / 6) % 2 == 0;
            if head(x, y) { if chk { [0.8, 0.5, 0.3] } else { [0.3, 0.15, 0.05] } }
            else if subj(x, y) { if chk { [0.9; 3] } else { [0.5; 3] } }
            else if chk { [0.5, 0.5, 0.6] } else { [0.25, 0.25, 0.3] }
        }).collect();
        let image = SceneImage { width: w, height: h, px, source_long: w };
        let (dw, dh) = (w / 2, h / 2);
        let data: Vec<f32> = (0..dw * dh).map(|i| {
            let (x, y) = (((i % dw) as f32 + 0.5) * 2.0, ((i / dw) as f32 + 0.5) * 2.0);
            if head(x, y) { 0.95 } else if subj(x, y) { 0.5 } else { 0.15 }
        }).collect();
        let grid = Grid { w: dw, h: dh, data };
        let depth = Refined { control: Arc::new(grid.clone()), sky: None, edges: Some(Arc::new(EdgeMaps::flat(&grid))), anchors: Some((1.0, 100.0)), focal_px: Some(300.0), ground: None, normals: None };
        let base = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 60.0, focus_auto: false, focus_u: 0.78, focus_v: 0.6, protect_subject: 0.0, ..Default::default() };
        let painted = Bokeh { blur_strokes: vec![stroke_over(0.2, 0.5, 0.33, 0.12)], ..base.clone() };
        let save = |name: &str, img: &SceneImage| {
            let mut out = image::RgbImage::new(w as u32, h as u32);
            for (i, p) in img.px.iter().enumerate() {
                let v = |c: f32| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
                out.put_pixel((i % w) as u32, (i / w) as u32, image::Rgb([v(p[0]), v(p[1]), v(p[2])]));
            }
            out.save(dir.join(name)).unwrap();
        };
        save("plain.png", &apply(&image, &depth, &base, None, None, None, 0.0).unwrap());
        OLD_BLUR.with(|o| o.set(true));
        save("stroke_old.png", &apply(&image, &depth, &painted, None, None, None, 0.0).unwrap());
        OLD_BLUR.with(|o| o.set(false));
        save("stroke_new.png", &apply(&image, &depth, &painted, None, None, None, 0.0).unwrap());
    }

    /// Diagnostic (29 Nov, P1368575): a soft, out-of-focus head whose blurred edge spills over a
    /// strip the depth map puts at the focus distance (a mirror frame), the strip's top ramping
    /// into the far wall. Writes the render to BOKEH_DIAG_DIR and prints a row and a column across
    /// the strip's edges.
    #[test]
    #[ignore]
    fn soft_spill_over_an_in_focus_strip_diag() {
        let dir = std::env::var("BOKEH_DIAG_DIR").unwrap_or_else(|_| "/tmp/bokeh-diag".into());
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        let (w, h) = (1500usize, 1000usize);
        let (cx, cy, rad, soft) = (430.0f32, 330.0f32, 200.0f32, 120.0f32);
        let head_a = |x: f32, y: f32| (0.5 - (((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - rad) / soft).clamp(0.0, 1.0);
        let in_strip = |x: f32| (560.0..700.0).contains(&x);
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let bg = if in_strip(x) { [0.45, 0.42, 0.35] } else { [0.5, 0.5, 0.58] };
            let a = head_a(x, y);
            std::array::from_fn(|c| bg[c] + ([0.35, 0.18, 0.07][c] - bg[c]) * a)
        }).collect();
        let image = SceneImage { width: w, height: h, px, source_long: w };
        let (dw, dh) = (w / 3, h / 3);
        let data: Vec<f32> = (0..dw * dh).map(|i| {
            let (x, y) = (((i % dw) as f32 + 0.5) * 3.0, ((i / dw) as f32 + 0.5) * 3.0);
            if in_strip(x) { 0.1 + 0.4 * (y / 250.0).clamp(0.0, 1.0) } else if head_a(x, y) > 0.5 { 0.95 } else { 0.1 }
        }).collect();
        let grid = Grid { w: dw, h: dh, data };
        let depth = Refined { control: Arc::new(grid.clone()), sky: None, edges: Some(Arc::new(EdgeMaps::flat(&grid))), anchors: Some((1.0, 100.0)), focal_px: Some(300.0), ground: None, normals: None };
        let base = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 60.0, focus_auto: false, focus_u: 630.0 / w as f32, focus_v: 0.8, protect_subject: 0.0, ..Default::default() };
        let out = apply(&image, &depth, &base, None, None, None, 0.0).unwrap();
        let mut img = image::RgbImage::new(w as u32, h as u32);
        for (i, p) in out.px.iter().enumerate() {
            let v = |c: f32| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
            img.put_pixel((i % w) as u32, (i / w) as u32, image::Rgb([v(p[0]), v(p[1]), v(p[2])]));
        }
        img.save(dir.join("spill.png")).unwrap();
        let l = |p: [f32; 3]| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2];
        let row: Vec<String> = (520..620).step_by(4).map(|x| format!("{:.3}", l(out.px[200 * w + x]))).collect();
        eprintln!("row 400 x 520..620: {}", row.join(" "));
        let row_in: Vec<String> = (520..620).step_by(4).map(|x| format!("{:.3}", l(image.px[200 * w + x]))).collect();
        let col_in: Vec<String> = (0..400).step_by(10).map(|y| format!("{:.3}", l(image.px[y * w + 600]))).collect();
        eprintln!("input col 600:   {}", col_in.join(" "));
        eprintln!("input row 400:     {}", row_in.join(" "));
        let col: Vec<String> = (0..400).step_by(10).map(|y| format!("{:.3}", l(out.px[y * w + 600]))).collect();
        eprintln!("col 600 y 0..300: {}", col.join(" "));
    }

    #[test]
    fn protect_keeps_the_subject_sharp_wherever_its_depth_is() {
        let (w, h) = (200usize, 120usize);
        let (image, depth) = textured_two_planes(w, h);
        // The "subject" sits on the far half (the depth map put it in the background).
        let subject = Grid { w, h, data: (0..w * h).map(|i| if (130..180).contains(&(i % w)) && (30..90).contains(&(i / w)) { 1.0 } else { 0.0 }).collect() };
        let base = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: false, focus_u: 0.25, focus_v: 0.5, protect_subject: 0.0, ..Default::default() };
        let plain = apply(&image, &depth, &base, None, Some(&subject), None, 0.0).unwrap();
        assert!(detail(&plain, 140, 170, 45, 75) < 0.12);
        let kept = apply(&image, &depth, &Bokeh { protect_subject: 100.0, ..base.clone() }, None, Some(&subject), None, 0.0).unwrap();
        assert!(detail(&kept, 140, 170, 45, 75) > 0.3, "subject not kept sharp: {}", detail(&kept, 140, 170, 45, 75));
        // Edge on its own changes nothing where the depth map's edge is already the photo's.
        let edged = apply(&image, &depth, &Bokeh { edge_refine: 60.0, ..base.clone() }, None, None, None, 0.0).unwrap();
        assert!(detail(&edged, 20, 70, 40, 80) > 0.3);
        assert!(detail(&edged, 130, 180, 40, 80) < 0.12);
    }

    /// A bright round "face" in focus on a dark, far background, at a size where the blur works on
    /// a shrunken copy (as every real photo does), with its depth map at a third of the photo's
    /// resolution (as the 2048 px control map is on a 6000 px photo).
    fn face_on_dark(w: usize, h: usize) -> (SceneImage, Refined, Grid) {
        let (cx, cy, rad) = (w as f32 * 0.5, h as f32 * 0.5, h as f32 * 0.3);
        let inside = |x: f32, y: f32| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < rad;
        // The photo: anti-aliased at its own resolution.
        let px: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - rad;
                let a = (0.5 - d).clamp(0.0, 1.0);
                let v = 0.03 + (1.2 - 0.03) * a;
                [v, v, v]
            })
            .collect();
        let image = SceneImage { width: w, height: h, px, source_long: w.max(h) };
        // The depth map: a hard step at a third of the resolution.
        let (dw, dh) = (w / 3, h / 3);
        let data: Vec<f32> = (0..dw * dh)
            .map(|i| if inside(((i % dw) as f32 + 0.5) * 3.0, ((i / dw) as f32 + 0.5) * 3.0) { 0.9 } else { 0.1 })
            .collect();
        let grid = Grid { w: dw, h: dh, data };
        let depth = Refined {
            control: Arc::new(grid.clone()),
            sky: None,
            edges: Some(Arc::new(EdgeMaps::flat(&grid))),
            anchors: Some((1.0, 100.0)),
            focal_px: Some(120.0),
            ground: None,
            normals: None,
        };
        (image, depth, grid)
    }

    #[test]
    fn no_bright_rim_round_a_bright_subject_on_a_dark_background() {
        let (w, h) = (1500usize, 1000usize);
        let (image, depth, _) = face_on_dark(w, h);
        let bokeh = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: false, focus_u: 0.5, focus_v: 0.5, ..Default::default() };
        let out = apply(&image, &depth, &bokeh, None, None, None, 0.0).unwrap();
        let luma = |p: [f32; 3]| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2];
        // Just outside the face (4 to 12 px past its edge, all round): the background's own dark,
        // not the face's light spilled over it.
        let (cx, cy, rad) = (w as f32 * 0.5, h as f32 * 0.5, h as f32 * 0.3);
        let mut worst = 0.0f32;
        for k in 0..360 {
            let t = (k as f32).to_radians();
            for d in [4.0f32, 6.0, 8.0, 12.0] {
                let (x, y) = ((cx + (rad + d) * t.cos()) as usize, (cy + (rad + d) * t.sin()) as usize);
                worst = worst.max(luma(out.px[y * w + x]));
            }
        }
        assert!(worst < 0.1, "a bright rim round the face: {worst} (background 0.03, face 1.2)");
    }

    #[test]
    fn the_sharp_outline_is_smooth_not_a_staircase_of_the_depth_map() {
        let (w, h) = (1500usize, 1000usize);
        let (image, depth, _) = face_on_dark(w, h);
        let bokeh = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: false, focus_u: 0.5, focus_v: 0.5, ..Default::default() };
        let out = apply(&image, &depth, &bokeh, None, None, None, 0.0).unwrap();
        let luma = |p: [f32; 3]| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2];
        // Along the face's edge the result should match the photo's own anti-aliased edge: the
        // worst error 3 px inside it (a depth cell), all round, stays small.
        let (cx, cy, rad) = (w as f32 * 0.5, h as f32 * 0.5, h as f32 * 0.3);
        let mut worst = 0.0f32;
        for k in 0..720 {
            let t = (k as f32 * 0.5).to_radians();
            let (x, y) = ((cx + (rad - 3.0) * t.cos()) as usize, (cy + (rad - 3.0) * t.sin()) as usize);
            worst = worst.max((luma(out.px[y * w + x]) - luma(image.px[y * w + x])).abs());
        }
        assert!(worst < 0.12, "the face's own edge eaten into: {worst}");
    }

    /// Writes a crop of the face test's edge to `BOKEH_EDGE_PNG` (for looking at, not a check).
    #[test]
    #[ignore]
    fn write_face_edge_crop() {
        let Ok(path) = std::env::var("BOKEH_EDGE_PNG") else { return };
        let (w, h) = (1500usize, 1000usize);
        let (image, depth, _) = face_on_dark(w, h);
        let bokeh = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: false, focus_u: 0.5, focus_v: 0.5, ..Default::default() };
        let out = apply(&image, &depth, &bokeh, None, None, None, 0.0).unwrap();
        let (x0, y0, cw, ch) = (420usize, 280usize, 200usize, 140usize);
        let mut img = image::RgbImage::new((cw * 3) as u32, (ch * 3) as u32);
        for y in 0..ch * 3 {
            for x in 0..cw * 3 {
                let p = out.px[(y0 + y / 3) * w + x0 + x / 3];
                let v = |c: f32| ((c / 1.2).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
                img.put_pixel(x as u32, y as u32, image::Rgb([v(p[0]), v(p[1]), v(p[2])]));
            }
        }
        img.save(path).unwrap();
    }

    /// A dark, near, out-of-focus arm across the right of a bright in-focus subject on a mid-grey
    /// far background: the arm's blur spreads softly over the subject, as a real lens's does (it
    /// was cut off in one pixel by the sharp slab pasted on top, the groom over the bride, 28 Nov).
    #[test]
    fn a_near_blurred_object_veils_the_sharp_subject_behind_it() {
        let (w, h) = (1500usize, 1000usize);
        let arm = |x: usize| x >= 900;
        let subj = |x: usize, y: usize| (400..1200).contains(&x) && (200..800).contains(&y);
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); if arm(x) { [0.02; 3] } else if subj(x, y) { [1.0; 3] } else { [0.2; 3] } }).collect();
        let image = SceneImage { width: w, height: h, px, source_long: w };
        let (dw, dh) = (w / 3, h / 3);
        let data: Vec<f32> = (0..dw * dh).map(|i| { let (x, y) = ((i % dw) * 3, (i / dw) * 3); if arm(x) { 0.98 } else if subj(x, y) { 0.7 } else { 0.1 } }).collect();
        let grid = Grid { w: dw, h: dh, data };
        let depth = Refined { control: Arc::new(grid.clone()), sky: None, edges: Some(Arc::new(EdgeMaps::flat(&grid))), anchors: Some((1.0, 100.0)), focal_px: Some(120.0), ground: None, normals: None };
        // Simple, and Real lens opened to f/1.4 (the arm at about 1 m, the subject about 4 m).
        for bokeh in [
            Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: false, focus_u: 0.4, focus_v: 0.5, ..Default::default() },
            Bokeh { enabled: true, mode: BokehMode::Open, aperture: 1.4, focus_auto: false, focus_u: 0.4, focus_v: 0.5, ..Default::default() },
        ] {
            let out = apply(&image, &depth, &bokeh, None, None, None, 0.0).unwrap();
            let at = |x: usize| out.px[500 * w + x][1];
            // Away from the arm the subject is its own sharp self.
            assert!((at(700) - 1.0).abs() < 0.02, "subject changed: {}", at(700));
            // Approaching the arm the subject is veiled more and more: a soft fade, not a one-pixel cut.
            assert!(at(896) < 0.85, "the arm's blur doesn't reach over the subject: {}", at(896));
            assert!(at(888) > at(896) && at(880) > at(888), "not a fade: {} {} {}", at(880), at(888), at(896));
            // And through the arm's own soft edge the subject shows.
            assert!(at(904) > 0.03 && at(904) < 0.6, "the arm's edge isn't soft on its own side: {}", at(904));
        }
    }

    #[test]
    fn a_near_surface_spread_over_several_depths_keeps_its_own_colour() {
        // A desk front filling the bottom of the frame, coming towards the camera (its depth runs
        // through several near layers), under a bright subject in focus (28 Nov, the box on the
        // wedding photo's desk). Inside the desk nothing is hidden behind it: it must stay its own
        // colour, not take the subject's light carried in from far away.
        let (w, h) = (1500usize, 1000usize);
        let desk_top = 500usize;
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| if i / w >= desk_top { [0.3, 0.2, 0.1] } else { [0.9; 3] }).collect();
        let image = SceneImage { width: w, height: h, px, source_long: w };
        let (dw, dh) = (w / 3, h / 3);
        let data: Vec<f32> = (0..dw * dh)
            .map(|i| {
                let y = (i / dw) * 3;
                if y >= desk_top { 0.75 + 0.25 * (y - desk_top) as f32 / (h - desk_top) as f32 } else { 0.6 }
            })
            .collect();
        let grid = Grid { w: dw, h: dh, data };
        let depth = Refined { control: Arc::new(grid.clone()), sky: None, edges: Some(Arc::new(EdgeMaps::flat(&grid))), anchors: Some((1.0, 100.0)), focal_px: Some(120.0), ground: None, normals: None };
        for bokeh in [
            Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: false, focus_u: 0.5, focus_v: 0.3, ..Default::default() },
            Bokeh { enabled: true, mode: BokehMode::Open, aperture: 1.4, focus_auto: false, focus_u: 0.5, focus_v: 0.3, ..Default::default() },
        ] {
            let out = apply(&image, &depth, &bokeh, None, None, None, 0.0).unwrap();
            let mut worst = 0.0f32;
            for y in (700..h).step_by(7) {
                for x in (0..w).step_by(7) {
                    let p = out.px[y * w + x];
                    worst = worst.max((p[0] - 0.3).abs()).max((p[1] - 0.2).abs()).max((p[2] - 0.1).abs());
                }
            }
            assert!(worst < 0.03, "{:?}: the desk takes colour from elsewhere: {}", bokeh.mode, worst);
        }
    }

    #[test]
    fn nothing_refined_is_no_refinement() {
        let b = Bokeh { protect_subject: 0.0, ..Bokeh::default() };
        assert!(!b.refined());
        let (image, _) = textured_two_planes(40, 30);
        assert!(Refine::new(&image, &b, None, None).is_none());
        // Protect is on by default (29 Nov), but with no subject found it refines nothing.
        assert!(Refine::new(&image, &Bokeh::default(), None, None).is_none());
    }

    #[test]
    fn bokeh_off_returns_nothing() {
        let image = SceneImage { width: 8, height: 8, px: vec![[0.5; 3]; 64], source_long: 8 };
        let bokeh = Bokeh::default();
        assert!(!bokeh.enabled);
        assert!(apply(&image, &flat_depth(8, 8, 0.5), &bokeh, None, None, None, 0.0).is_none());
    }
}

#[cfg(test)]
mod edge_diag {
    //! Diagnostic only (29 Nov): how Protect and Refine change a subject's outline against a busy
    //! far background. Prints numbers and writes crops to BOKEH_DIAG_DIR. Not a check.
    use super::*;
    use crate::edges::EdgeMaps;
    use std::sync::Arc;

    fn refined_of(grid: Grid) -> Refined {
        Refined {
            control: Arc::new(grid.clone()),
            sky: None,
            edges: Some(Arc::new(EdgeMaps::flat(&grid))),
            anchors: Some((1.0, 100.0)),
            focal_px: Some(120.0),
            ground: None,
            normals: None,
        }
    }

    /// A bright disc subject (in focus) on a busy far background (a fine checker), with a
    /// depth map at a third of the resolution whose outline is `grow` photo px too big
    /// (a coarse map's halo), and a matte that is soft over `soft` px.
    fn scene(w: usize, h: usize, grow: f32, soft: f32) -> (SceneImage, Refined, Refined, Grid, Vec<f32>) {
        let (cx, cy, rad) = (w as f32 * 0.5, h as f32 * 0.5, h as f32 * 0.3);
        let dist = |x: f32, y: f32| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - rad;
        let mut alpha = vec![0.0f32; w * h];
        let px: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                let a = (0.5 - dist(x, y)).clamp(0.0, 1.0);
                alpha[i] = a;
                let bg = if ((i % w) / 3 + (i / w) / 3) % 2 == 0 { 0.6 } else { 0.05 };
                let v = bg + (0.9 - bg) * a;
                [v, v * 0.8, v * 0.7]
            })
            .collect();
        let image = SceneImage { width: w, height: h, px, source_long: w.max(h) };
        let (dw, dh) = (w / 3, h / 3);
        let coarse = Grid { w: dw, h: dh, data: (0..dw * dh).map(|i| if dist(((i % dw) as f32 + 0.5) * 3.0, ((i / dw) as f32 + 0.5) * 3.0) < grow { 0.9 } else { 0.1 }).collect() };
        let truth = Grid { w, h, data: alpha.iter().map(|a| 0.1 + 0.8 * a).collect() };
        let matte = Grid { w: w / 2, h: h / 2, data: (0..(w / 2) * (h / 2)).map(|i| {
            let d = dist(((i % (w / 2)) as f32 + 0.5) * 2.0, ((i / (w / 2)) as f32 + 0.5) * 2.0);
            (0.5 - d / soft.max(0.5)).clamp(0.0, 1.0)
        }).collect() };
        (image, refined_of(coarse), refined_of(truth), matte, alpha)
    }

    fn save(path: &std::path::Path, img: &SceneImage, x0: usize, y0: usize, cw: usize, ch: usize) {
        let mut out = image::RgbImage::new((cw * 3) as u32, (ch * 3) as u32);
        for y in 0..ch * 3 {
            for x in 0..cw * 3 {
                let p = img.px[(y0 + y / 3) * img.width + x0 + x / 3];
                let v = |c: f32| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
                out.put_pixel(x as u32, y as u32, image::Rgb([v(p[0]), v(p[1]), v(p[2])]));
            }
        }
        out.save(path).unwrap();
    }

    #[test]
    #[ignore]
    fn protect_and_refine_at_an_edge() {
        let dir = std::env::var("BOKEH_DIAG_DIR").unwrap_or_else(|_| "/tmp/bokeh-diag".into());
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        let (w, h) = (1500usize, 1000usize);
        for (grow, soft) in [(0.0f32, 2.0f32), (9.0, 2.0), (9.0, 8.0), (-6.0, 8.0)] {
            let (image, coarse, truth, matte, alpha) = scene(w, h, grow, soft);
            let base = Bokeh { enabled: true, mode: BokehMode::Manual, amount: 100.0, focus_auto: true, focus_u: 0.5, focus_v: 0.5, ..Default::default() };
            let reference = apply(&image, &truth, &base, None, Some(&matte), None, 0.0).unwrap();
            let (cx, cy, rad) = (w as f32 * 0.5, h as f32 * 0.5, h as f32 * 0.3);
            println!("\n== depth outline grown {grow} px, matte soft {soft} px");
            for (name, b) in [
                ("p0", base.clone()),
                ("p10", Bokeh { protect_subject: 10.0, ..base.clone() }),
                ("p50", Bokeh { protect_subject: 50.0, ..base.clone() }),
                ("p100", Bokeh { protect_subject: 100.0, ..base.clone() }),
                ("r50", Bokeh { edge_refine: 50.0, ..base.clone() }),
                ("p10r50", Bokeh { protect_subject: 10.0, edge_refine: 50.0, ..base.clone() }),
            ] {
                let out = apply(&image, &coarse, &b, None, Some(&matte), None, 0.0).unwrap();
                // Error against the true-depth render in rings at signed distances from the outline.
                let mut line = format!("{name:7}");
                for d in [-12.0f32, -6.0, -3.0, -1.0, 1.0, 3.0, 6.0, 12.0, 24.0] {
                    let mut err = 0.0;
                    for k in 0..720 {
                        let t = (k as f32 * 0.5).to_radians();
                        let (x, y) = ((cx + (rad + d) * t.cos()) as usize, (cy + (rad + d) * t.sin()) as usize);
                        let i = y * w + x;
                        err += (out.px[i][0] - reference.px[i][0]).abs();
                    }
                    line += &format!("  {d:+.0}:{:.3}", err / 720.0);
                }
                println!("{line}");
                let tag = format!("g{grow}_s{soft}_{name}.png");
                save(&dir.join(tag), &out, (cx + rad * 0.707) as usize - 60, (cy + rad * 0.707) as usize - 60, 120, 120);
            }
            let _ = alpha;
            save(&dir.join(format!("g{grow}_s{soft}_reference.png")), &reference, (cx + rad * 0.707) as usize - 60, (cy + rad * 0.707) as usize - 60, 120, 120);
        }
    }

    /// A turned head: a bright, softly textured face whose depth runs from in focus (left) to
    /// behind the focus (right), on a dark far background, depth map at a third of the resolution
    /// and stepped as a real coarse map is. Writes the result and prints the worst dark dip
    /// across the face (the stepped line round the older man's face, 29 Nov).
    #[test]
    #[ignore]
    fn a_turned_face_cut_by_the_sharp_zone() {
        let dir = std::env::var("BOKEH_DIAG_DIR").unwrap_or_else(|_| "/tmp/bokeh-diag".into());
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        let (w, h) = (1500usize, 1000usize);
        let (cx, cy, rad) = (w as f32 * 0.5, h as f32 * 0.5, h as f32 * 0.35);
        let dist = |x: f32, y: f32| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - rad;
        let mut seed = 1u32;
        let mut noise = || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as f32 / (1u32 << 24) as f32 };
        let mut alpha = vec![0.0f32; w * h];
        let px: Vec<[f32; 3]> = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let a = (0.5 - dist(x, y)).clamp(0.0, 1.0);
            alpha[i] = a;
            let skin = 0.45 + 0.25 * noise();
            let v = 0.02 + (skin - 0.02) * a;
            [v, v * 0.7, v * 0.55]
        }).collect();
        let image = SceneImage { width: w, height: h, px, source_long: w };
        // Depth: anchors 0.5..20 m. The face 2.05 m, but its front part (right of a slanted line,
        // nearer the camera) 1.90 m; the background 6 m. Cells of 3 px, so the slanted line steps.
        let ctl = |m: f32| crate::scene::control_of(m, 0.5, 20.0);
        let (dw, dh) = (w / 3, h / 3);
        let depth_of = |x: f32, y: f32| if dist(x, y) < 0.0 { if x - cx > 0.35 * (y - cy) { ctl(1.90) } else { ctl(2.05) } } else { ctl(6.0) };
        let coarse = Grid { w: dw, h: dh, data: (0..dw * dh).map(|i| depth_of(((i % dw) as f32 + 0.5) * 3.0, ((i / dw) as f32 + 0.5) * 3.0)).collect() };
        let mut depth = refined_of(coarse);
        depth.anchors = Some((0.5, 20.0));
        let matte = Grid { w: w / 2, h: h / 2, data: (0..(w / 2) * (h / 2)).map(|i| (0.5 - dist(((i % (w / 2)) as f32 + 0.5) * 2.0, ((i / (w / 2)) as f32 + 0.5) * 2.0) / 2.0).clamp(0.0, 1.0)).collect() };
        let lens = crate::lensprofile::LensShot { make: String::new(), lens: String::new(), focal: 50.0, fnumber: 1.8, focal_35: Some(50.0), sensor_width_mm: Some(36.0), focus_distance_m: None };
        let base = Bokeh { enabled: true, mode: BokehMode::Open, aperture: 1.05, focus_auto: true, ..Default::default() };
        let p0 = apply(&image, &depth, &base, Some(&lens), Some(&matte), None, 0.0).unwrap();
        for prot in [0.0f32, 10.0, 30.0, 100.0] {
            let b = Bokeh { protect_subject: prot, ..base.clone() };
            let out = apply(&image, &depth, &b, Some(&lens), Some(&matte), None, 0.0).unwrap();
            {
                // Signed difference from Protect 0, x20, grey = none, over the whole frame (a third size).
                let mut im = image::RgbImage::new((w / 2) as u32, (h / 2) as u32);
                let mut most = (0.0f32, 0usize);
                for y in 0..h / 2 {
                    for x in 0..w / 2 {
                        let i = (y * 2) * w + x * 2;
                        let d = out.px[i][0] - p0.px[i][0];
                        if -d > most.0 { most = (-d, i); }
                        let v = (128.0 + d * 20.0 * 255.0).clamp(0.0, 255.0) as u8;
                        im.put_pixel(x as u32, y as u32, image::Rgb([v, v, v]));
                    }
                }
                im.save(dir.join(format!("diff_p{prot}.png"))).unwrap();
                println!("protect {prot}: darkest change {:.4} at ({}, {})", most.0, most.1 % w, most.1 / w);
            }
            // Along rows inside the face: the largest drop below both neighbours 5 px away.
            let mut dip = 0.0f32;
            let mut at = (0, 0);
            for y in (cy - rad * 0.6) as usize..(cy + rad * 0.6) as usize {
                for x in (cx - rad * 0.6) as usize..(cx + rad * 0.6) as usize {
                    let l = |xx: usize| out.px[y * w + xx][0];
                    let d = l(x - 5).min(l(x + 5)) - l(x);
                    if d > dip { dip = d; at = (x, y); }
                }
            }
            println!("protect {prot:>3}: worst dip {dip:.4} at {at:?}");
            save(&dir.join(format!("face_p{prot}.png")), &out, (cx - 100.0) as usize, (cy - 70.0) as usize, 200, 140);
            save(&dir.join(format!("rim_p{prot}.png")), &out, 878, 160, 120, 100);
        }
        let _ = alpha;
    }
}
