//! 3D Fly-through's second style, "Cube effect" (Chris, 28 Dec 2026): the Nebula as a glowing cloud with
//! real depth inside a thin outline box, its stars hanging all through it, turned once all the way round.
//! It starts square on, where it looks like Edit's picture, tilts to look down a little, and comes back.
//!
//! One picture holds no depth, so the depth is made up, the same way for every picture:
//! - The box goes round the gas (`framing`), never outside the picture.
//! - The gas's outline is blown up like a balloon (`inflate`): deep where it is wide, thin where it is
//!   narrow. Its light sits mostly on the back wall of that body, some on the front, brighter gas nearer.
//! - The light is split by the size of its detail (`bands`), neutral light and colour apart. Each size gets a
//!   thickness like its own, so a knot becomes a knot and not a rod, and 3D turbulence breaks it up.
//! - Each column of the cloud follows the opening camera's line of sight and is scaled so that what the
//!   eye adds up along it is the picture (`column`): the first frame is the picture.
//!
//! The cloud is kept as small blocks, empty ones left out (`Cloud`), and drawn by walking each pixel's ray
//! through it, adding up light and taking away what the dust in front hides (`Cloud::walk`).

use std::sync::atomic::Ordering;
use std::sync::OnceLock;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::{gaussian, sample_linear, Output, Rng, Source, CANCEL};

/// The Cube effect's own settings (the dialog's), beside the fly-through's Depth, Length, shape and quality.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// How far above the cloud the camera goes: 1 as designed, 0 level, 2 twice as far.
    pub tilt: f64,
    /// How big the cloud is in the video: 1 as designed.
    pub zoom: f64,
    /// The thin box round it.
    pub outline: bool,
}

/// The cloud's half depth and the camera's distance, in half widths of the box.
const ZH: f32 = 0.85;
const DIST: f32 = 8.0;
/// The camera's angle above the cloud at Tilt 1 (radians).
const TILT: f32 = 0.42;
/// The picture's light in the cloud is display value ^ GAMMA, and back again in the frame.
const GAMMA: f32 = 1.6;
/// The maps' width in pixels (the box's width), and their height at most `YH_MAX` times it.
const MAP_W: usize = 900;
const YH_MIN: f64 = 0.62;
const YH_MAX: f64 = 1.35;
/// How many samples across the preview's cloud has.
pub const PREVIEW_SAMPLES: usize = 400;
/// The most stars drawn (the brightest).
const MAX_STARS: usize = 6000;

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn grey(p: &[f32]) -> f32 {
    0.35 * p[0] + 0.45 * p[1] + 0.2 * p[2]
}

fn percentile(v: &mut [f32], p: f64) -> f32 {
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    *v.select_nth_unstable_by(i, |a, b| a.total_cmp(b)).1
}

// ---------------------------------------------------------------------------------------------
// Turbulence
// ---------------------------------------------------------------------------------------------

/// A block of 3D turbulence that repeats without a seam, about −3..3 (standard deviation 1).
struct Noise(Vec<f32>);
const NOISE_N: usize = 128;

impl Noise {
    fn get() -> &'static Noise {
        static NOISE: OnceLock<Noise> = OnceLock::new();
        NOISE.get_or_init(Noise::new)
    }

    /// Random lattices from coarse to fine, each half the size and weaker than the last, smoothly joined.
    fn new() -> Noise {
        let n = NOISE_N;
        let mut out = vec![0f32; n * n * n];
        let mut rng = Rng(4);
        for (cells, amp) in [(4usize, 0.75f32), (8, 0.8), (16, 0.5), (32, 0.3), (64, 0.17)] {
            let lattice: Vec<f32> = (0..cells * cells * cells).map(|_| ((0..4).map(|_| rng.next()).sum::<f64>() - 2.0) as f32 * 1.73).collect();
            // Cubic B-spline weights for every position along one axis.
            let w: Vec<(usize, [f32; 4])> = (0..n)
                .map(|i| {
                    let x = i as f32 * cells as f32 / n as f32;
                    let f = x.fract();
                    let g = 1.0 - f;
                    (x as usize + cells - 1, [g * g * g / 6.0, (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0, (3.0 * g * g * g - 6.0 * g * g + 4.0) / 6.0, f * f * f / 6.0])
                })
                .collect();
            out.par_chunks_mut(n * n).enumerate().for_each(|(z, plane)| {
                let (bz, wz) = w[z];
                // This plane's lattice, blended along z, then along y, then along x.
                let mut flat = vec![0f32; cells * cells];
                for (k, wk) in wz.iter().enumerate() {
                    let l = (bz + k) % cells * cells * cells;
                    flat.iter_mut().zip(&lattice[l..l + cells * cells]).for_each(|(f, v)| *f += wk * v);
                }
                for (y, row) in plane.chunks_mut(n).enumerate() {
                    let (by, wy) = w[y];
                    let line: Vec<f32> = (0..cells).map(|x| (0..4).map(|k| wy[k] * flat[(by + k) % cells * cells + x]).sum()).collect();
                    for (v, (bx, wx)) in row.iter_mut().zip(&w) {
                        *v += amp * (0..4).map(|k| wx[k] * line[(bx + k) % cells]).sum::<f32>();
                    }
                }
            });
        }
        let sd = (out.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / out.len() as f64).sqrt() as f32;
        out.iter_mut().for_each(|v| *v /= sd);
        Noise(out)
    }

    /// At a place in space; the block repeats every 1.
    #[inline]
    fn at(&self, x: f32, y: f32, z: f32) -> f32 {
        const N: f32 = NOISE_N as f32;
        const M: usize = NOISE_N - 1;
        let split = |v: f32| {
            let v = (v - v.floor()) * N;
            let i = v as usize;
            (i & M, (i + 1) & M, v - i as f32)
        };
        let ((x0, x1, fx), (y0, y1, fy), (z0, z1, fz)) = (split(x), split(y), split(z));
        let p = |z: usize, y: usize, x: usize| self.0[(z * NOISE_N + y) * NOISE_N + x];
        let line = |z: usize, y: usize| p(z, y, x0) * (1.0 - fx) + p(z, y, x1) * fx;
        let plane = |z: usize| line(z, y0) * (1.0 - fy) + line(z, y1) * fy;
        plane(z0) * (1.0 - fz) + plane(z1) * fz
    }
}

// ---------------------------------------------------------------------------------------------
// From the picture to the cloud's maps
// ---------------------------------------------------------------------------------------------

/// The part of the picture that goes in the box: its centre and half width in picture pixels, and its
/// half height in half widths.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Framing {
    cx: f64,
    cy: f64,
    half: f64,
    yh: f64,
}

/// The box round the gas in `gas` (a small brightness map, `scale` map pixels per picture pixel).
fn framing(gas: &[f32], w: usize, h: usize, scale: f64) -> Framing {
    let (pw, ph) = (w as f64 / scale, h as f64 / scale);
    let peak = percentile(&mut gas.to_vec(), 0.995);
    let floor = (peak * 0.10).max(0.012);
    // The connected pieces of gas; specks much fainter than the main one don't stretch the box.
    let mut piece = vec![0u32; w * h];
    let mut light = vec![0f64];
    let mut stack = Vec::new();
    for start in 0..w * h {
        if piece[start] != 0 || gas[start] <= floor {
            continue;
        }
        let id = light.len() as u32;
        light.push(0.0);
        piece[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            light[id as usize] += gas[i] as f64;
            let (x, y) = (i % w, i / w);
            for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                if ok && piece[j] == 0 && gas[j] > floor {
                    piece[j] = id;
                    stack.push(j);
                }
            }
        }
    }
    let most = light.iter().cloned().fold(0.0, f64::max);
    if most <= 0.0 {
        // No gas to speak of: the picture's middle.
        let half = (pw / 2.0).min(ph / 2.0 / YH_MIN);
        return Framing { cx: pw / 2.0, cy: ph / 2.0, half, yh: (ph / 2.0 / half).clamp(YH_MIN, YH_MAX) };
    }
    let (mut across, mut down) = (vec![0f64; w], vec![0f64; h]);
    for (i, &p) in piece.iter().enumerate() {
        if p != 0 && light[p as usize] > 0.03 * most {
            across[i % w] += gas[i] as f64;
            down[i / w] += gas[i] as f64;
        }
    }
    // All but the outermost 1.5% of the light each side.
    let extent = |v: &[f64]| {
        let total: f64 = v.iter().sum();
        let mut sum = 0.0;
        let (mut a, mut b) = (0, v.len());
        for (i, x) in v.iter().enumerate() {
            sum += x;
            if sum < 0.015 * total {
                a = i + 1;
            }
            if sum >= 0.985 * total {
                b = i + 1;
                break;
            }
        }
        (a as f64 / scale, b as f64 / scale)
    };
    let ((x0, x1), (y0, y1)) = (extent(&across), extent(&down));
    let (mut hw, mut hh) = ((x1 - x0) / 2.0 * 1.45, (y1 - y0) / 2.0 * 1.45);
    let shape = (hh / hw).clamp(YH_MIN, YH_MAX);
    if hh / hw > shape {
        hw = hh / shape;
    } else {
        hh = hw * shape;
    }
    let too_big = (hw / (pw * 0.5)).max(hh / (ph * 0.5)).max(1.0);
    let (hw, hh) = (hw / too_big, hh / too_big);
    Framing { cx: ((x0 + x1) / 2.0).clamp(hw, pw - hw), cy: ((y0 + y1) / 2.0).clamp(hh, ph - hh), half: hw, yh: shape }
}

/// `src` (`w` × `h`) shrunk by a whole number, each pixel the average of the ones it covers.
fn shrink(src: &[f32], w: usize, h: usize, by: usize) -> (Vec<f32>, usize, usize) {
    if by == 1 {
        return (src.to_vec(), w, h);
    }
    let (sw, sh) = (w.div_ceil(by), h.div_ceil(by));
    (resize(src, w, h, sw, sh), sw, sh)
}

/// `src` at another size: averaged going down, straight lines between pixels going up.
fn resize(src: &[f32], w: usize, h: usize, nw: usize, nh: usize) -> Vec<f32> {
    // Each new pixel's old ones and their weights, along one axis.
    let weights = |n: usize, m: usize| -> Vec<(usize, Vec<f32>)> {
        let step = n as f64 / m as f64;
        let reach = step.max(1.0);
        (0..m)
            .map(|i| {
                let c = (i as f64 + 0.5) * step - 0.5;
                let (a, b) = ((c - reach).ceil().max(0.0) as usize, ((c + reach).floor() as usize).min(n - 1));
                let mut v: Vec<f32> = (a..=b).map(|j| (1.0 - (j as f64 - c).abs() / reach).max(0.0) as f32).collect();
                let s: f32 = v.iter().sum();
                if s > 0.0 {
                    v.iter_mut().for_each(|x| *x /= s);
                } else {
                    v = vec![1.0];
                }
                (a, v)
            })
            .collect()
    };
    let (wx, wy) = (weights(w, nw), weights(h, nh));
    let mut tmp = vec![0f32; nw * h];
    tmp.par_chunks_mut(nw).zip(src.par_chunks(w)).for_each(|(o, s)| {
        for (o, (a, v)) in o.iter_mut().zip(&wx) {
            *o = v.iter().zip(&s[*a..]).map(|(k, x)| k * x).sum();
        }
    });
    let mut out = vec![0f32; nw * nh];
    out.par_chunks_mut(nw).zip(&wy).for_each(|(o, (a, v))| {
        for (k, j) in v.iter().zip(*a..) {
            o.iter_mut().zip(&tmp[j * nw..(j + 1) * nw]).for_each(|(o, x)| *o += k * x);
        }
    });
    out
}

/// The smallest (or with `most`, the largest) value within `r` pixels of each pixel.
fn reach(src: &[f32], w: usize, h: usize, r: isize, most: bool) -> Vec<f32> {
    let spans: Vec<(isize, isize)> = (-r..=r).map(|dy| (dy, ((r * r - dy * dy) as f64).sqrt().round() as isize)).collect();
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let mut v = if most { f32::MIN } else { f32::MAX };
            for &(dy, half) in &spans {
                let yy = y as isize + dy;
                if yy < 0 || yy >= h as isize {
                    continue;
                }
                let (a, b) = ((x as isize - half).max(0) as usize, ((x as isize + half) as usize).min(w - 1));
                let line = &src[yy as usize * w + a..=yy as usize * w + b];
                v = if most { line.iter().fold(v, |m, &q| m.max(q)) } else { line.iter().fold(v, |m, &q| m.min(q)) };
            }
            *o = v;
        }
    });
    out
}

/// `v` split by the size of its detail, fine to broad; the four add back up to it and none goes below 0.
fn bands(v: Vec<f32>, w: usize, h: usize) -> [Vec<f32>; 4] {
    let mut rest = v;
    let mut take = |by: usize, r: isize| {
        // What is wider than the size, smoothed (worked out small: it is broad), and what that leaves.
        let (s, sw, sh) = shrink(&rest, w, h, by);
        let open = reach(&reach(&s, sw, sh, r, false), sw, sh, r, true);
        let mut wide = resize(&gaussian(&open, sw, sh, r as f64 * 0.6), sw, sh, w, h);
        wide.par_iter_mut().zip(rest.par_iter()).for_each(|(a, b)| *a = a.min(*b).max(0.0));
        let fine = rest.par_iter().zip(wide.par_iter()).map(|(a, b)| a - b).collect();
        rest = wide;
        fine
    };
    let (a, b, c) = (take(1, 3), take(2, 5), take(4, 8));
    [a, b, c, rest]
}

/// The gas's outline blown up: how far its body bulges, in half widths (a disc gives half a ball). `mask`
/// is 1 on gas, 0 off it. Solves ∇²u = −1 on the gas, held near 0 off it, by over-relaxation.
fn inflate(mask: &[f32], w: usize, h: usize) -> Vec<f32> {
    let dx2 = (2.0 / w as f32).powi(2);
    let mut u = vec![0f32; w * h];
    for _ in 0..500 {
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let l = if x > 0 { u[i - 1] } else { 0.0 };
                let r = if x + 1 < w { u[i + 1] } else { 0.0 };
                let a = if y > 0 { u[i - w] } else { 0.0 };
                let b = if y + 1 < h { u[i + w] } else { 0.0 };
                let to = (l + r + a + b + mask[i] * dx2) / (4.0 + 900.0 * (1.0 - mask[i]) * dx2);
                u[i] += 1.9 * (to - u[i]);
            }
        }
    }
    u.iter().map(|v| (4.0 * v.max(0.0)).sqrt().min(0.62)).collect()
}

struct Star {
    at: [f32; 3],
    light: f32,
    colour: [f32; 3],
}

/// What the cloud is built from: maps of the box's part of the picture, and the stars.
pub struct Maps {
    w: usize,
    h: usize,
    yh: f32,
    /// Light by size of detail: neutral, then the colour over it (R, G, B).
    neutral: [Vec<f32>; 4],
    colour: [[Vec<f32>; 3]; 4],
    /// Where the back wall and the front of the gas sit, how much it has a front, and its dust.
    back: Vec<f32>,
    front: Vec<f32>,
    fronted: Vec<f32>,
    dust: Vec<f32>,
    stars: Vec<Star>,
}

impl Maps {
    pub fn new(src: &Source) -> Maps {
        let (sw, sh) = (src.width, src.height);
        // The gas: the Nebula with what the star layer holds that isn't a star.
        let gas = |i: usize, c: usize| super::blend_one(src.nebula[i * 3 + c], src.residual[i * 3 + c], &src.blend);

        // The sky's own level, taken off so that space is clear, and the light put back to where it was.
        let step = (sw * sh / 200_000).max(1);
        let picks: Vec<usize> = (0..sw * sh).step_by(step).collect();
        let sky: [f32; 3] = std::array::from_fn(|c| percentile(&mut picks.iter().map(|&i| gas(i, c)).collect::<Vec<_>>(), 0.15));
        let clear = |v: f32, c: usize| ((v - sky[c]) / (1.0 - sky[c]).max(0.05)).clamp(0.0, 1.0);
        let was = percentile(&mut picks.iter().map(|&i| grey(&[gas(i, 0), gas(i, 1), gas(i, 2)])).collect::<Vec<_>>(), 0.997);
        let now = percentile(&mut picks.iter().map(|&i| grey(&[clear(gas(i, 0), 0), clear(gas(i, 1), 1), clear(gas(i, 2), 2)])).collect::<Vec<_>>(), 0.997);
        let gain = (was / now.max(0.05)).clamp(1.0, 1.5);
        let mut picture = vec![0f32; sw * sh * 3];
        picture.par_chunks_mut(3).enumerate().for_each(|(i, p)| (0..3).for_each(|c| p[c] = (clear(gas(i, c), c) * gain).min(1.0)));

        // The box.
        let scale = (600.0 / sw.max(sh) as f64).min(1.0);
        let (gw, gh) = (((sw as f64 * scale) as usize).max(1), ((sh as f64 * scale) as usize).max(1));
        let light: Vec<f32> = picture.par_chunks(3).map(grey).collect();
        let small = gaussian(&resize(&light, sw, sh, gw, gh), gw, gh, 4.0);
        drop(light);
        let f = framing(&small, gw, gh, gw as f64 / sw as f64);

        // Its part of the picture, the picture's own edges worn away raggedly so that no straight cut
        // shows from the side.
        let (w, h) = (MAP_W, (MAP_W as f64 * f.yh).round() as usize);
        let half = w as f32 / 2.0;
        let yh = h as f32 / w as f32;
        let place = |x: usize, y: usize| ((x as f32 + 0.5) / half - 1.0, (y as f32 + 0.5) / half - yh);
        let mut seed = Rng(21);
        let mut wobble = |size: f64| -> Vec<f32> {
            let (nw, nh) = (w / 8 + 1, h / 8 + 1);
            let raw: Vec<f32> = (0..nw * nh).map(|_| ((0..4).map(|_| seed.next()).sum::<f64>() - 2.0) as f32).collect();
            let n = gaussian(&raw, nw, nh, size * w as f64 / 16.0);
            let sd = (n.iter().map(|v| v * v).sum::<f32>() / n.len() as f32).sqrt().max(1e-9);
            let mut n = resize(&n, nw, nh, w, h);
            n.iter_mut().for_each(|v| *v /= sd);
            n
        };
        let (edge_a, edge_b) = (wobble(0.07), wobble(0.09));
        let per = 2.0 * f.half / w as f64;
        let taps = per.ceil().max(1.0) as usize;
        let mut inside = vec![0f32; w * h * 3];
        inside.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let (xu, yu) = place(x, y);
                let i = y * w + x;
                let corner = 1.0 - ((xu.abs() - 0.45).max(0.0) / 0.55).powi(2) - ((yu.abs() / yh - 0.45).max(0.0) / 0.55).powi(2);
                let keep = smooth(0.02, 0.30, (1.0 - xu.abs()).min(yh - yu.abs()) + 0.05 * edge_a[i]) * smooth(0.0, 0.35, corner + 0.10 * edge_b[i]);
                let mut sum = [0f32; 3];
                for ty in 0..taps {
                    for tx in 0..taps {
                        let px = f.cx + ((x as f64 + (tx as f64 + 0.5) / taps as f64) - w as f64 / 2.0) * per;
                        let py = f.cy + ((y as f64 + (ty as f64 + 0.5) / taps as f64) - h as f64 / 2.0) * per;
                        let p = sample_linear(&picture, sw, sh, px, py);
                        (0..3).for_each(|c| sum[c] += p[c]);
                    }
                }
                for c in 0..3 {
                    row[x * 3 + c] = (sum[c] / (taps * taps) as f32 * 1.08).clamp(0.0, 1.1).powf(GAMMA) * keep;
                }
            }
        });
        drop(picture);

        // The gas's body, and where its walls are.
        let light: Vec<f32> = inside.par_chunks(3).map(grey).collect();
        let (mw, mh) = (90, (90.0 * yh).round() as usize);
        let soft = resize(&gaussian(&light.iter().map(|v| v.powf(1.0 / GAMMA)).collect::<Vec<_>>(), w, h, 12.0), w, h, mw, mh);
        let top = percentile(&mut soft.clone(), 0.995).max(1e-4);
        let mask: Vec<f32> = soft.iter().map(|v| smooth(0.06, 0.22, v / top)).collect();
        let body = gaussian(&resize(&inflate(&mask, mw, mh), mw, mh, w, h), w, h, 10.0);
        let near = gaussian(&light, w, h, 6.0);
        let (n1, n2, n3, n4) = (wobble(0.28), wobble(0.14), wobble(0.06), wobble(0.12));
        let back: Vec<f32> = (0..w * h).map(|i| 0.10 - 0.72 * body[i] + 0.10 * n1[i] + 0.06 * n2[i] + 0.04 * n3[i] + 0.11 * (near[i].clamp(0.0, 1.0).sqrt() - 0.3)).collect();
        let back: Vec<f32> = gaussian(&back, w, h, 3.0).iter().map(|v| v.clamp(-0.62, 0.5)).collect();
        let front = (0..w * h).map(|i| (back[i] + 1.15 * body[i] + 0.06 * n4[i]).max(back[i]).min(0.62)).collect();
        let fronted = body.iter().map(|&t| smooth(0.12, 0.35, t)).collect();

        // Dust: what is darker than the gas round it.
        let shade: Vec<f32> = inside.par_chunks(3).map(|p| ((p[0] + p[1] + p[2]) / 3.0).clamp(0.0, 1.0).powf(0.6)).collect();
        let shade = gaussian(&shade, w, h, 1.3);
        let (s, qw, qh) = shrink(&shade, w, h, 4);
        let around = resize(&gaussian(&reach(&reach(&s, qw, qh, 8, true), qw, qh, 8, false), qw, qh, 3.5), qw, qh, w, h);
        let dust = shade.iter().zip(&around).map(|(a, b)| (b - a - 0.05).clamp(0.0, 1.0)).collect();

        let neutral = bands(inside.par_chunks(3).map(|p| p[0].min(p[1]).min(p[2])).collect(), w, h);
        let mut colour: [[Vec<f32>; 3]; 4] = Default::default();
        for c in 0..3 {
            let over = inside.par_chunks(3).map(|p| p[c] - p[0].min(p[1]).min(p[2])).collect();
            for (into, b) in colour.iter_mut().zip(bands(over, w, h)) {
                into[c] = b;
            }
        }
        let stars = place_stars(src, &f);
        Maps { w, h, yh, neutral, colour, back, front, fronted, dust, stars }
    }
}

/// The picture's stars in the box, each at a depth of its own (fixed seed), lined up with the opening view.
fn place_stars(src: &Source, f: &Framing) -> Vec<Star> {
    let mut found: Vec<(f32, f64, f64, [f32; 3])> = src
        .sprites
        .iter()
        .filter_map(|s| {
            let (mut sum, mut peak, mut at) = ([0f32; 3], 0f32, 0);
            for (i, p) in s.rgb.chunks(3).enumerate() {
                (0..3).for_each(|c| sum[c] += p[c]);
                let v = p[0] + p[1] + p[2];
                if v > peak {
                    (peak, at) = (v, i);
                }
            }
            let most = sum[0].max(sum[1]).max(sum[2]);
            if most <= 0.0 {
                return None;
            }
            // A flat patch of one pure colour is left over from taking the stars out, not a star.
            let p = &s.rgb[at * 3..at * 3 + 3];
            let pure = p[0].min(p[1]).min(p[2]) < 0.15 * p[0].max(p[1]).max(p[2]);
            let (lit, full) = s.rgb.chunks(3).fold((0, 0), |(a, b), q| {
                let v = q[0] + q[1] + q[2];
                (a + (v > 0.1 * peak) as usize, b + (v > 0.8 * peak) as usize)
            });
            if pure && lit > 80 && full * 2 > lit {
                return None;
            }
            // Its colour, a little stronger than in the picture: small bright dots look white.
            let mean = (sum[0] + sum[1] + sum[2]) / 3.0 / most;
            let col = sum.map(|v| (mean + (v / most - mean) * 2.2).clamp(0.12, 1.0));
            let top = col[0].max(col[1]).max(col[2]);
            Some(((sum[0] + sum[1] + sum[2]) / 3.0, s.cx, s.cy, col.map(|v| v / top)))
        })
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    // By the same measure whatever the stack's scale: one star in ten is brighter than this.
    let bright = percentile(&mut found.iter().map(|s| s.0).collect::<Vec<_>>(), 0.90).max(1e-4);
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)));
    let mut rng = Rng(28);
    let mut stars: Vec<Star> = found
        .iter()
        .filter_map(|&(light, x, y, colour)| {
            let z = rng.next() as f32 * 2.0 - 1.0;
            let along = (DIST - z) / DIST;
            let at = [((x - f.cx) / f.half) as f32 * along, ((y - f.cy) / f.half) as f32 * along, z];
            (at[0].abs() < 1.0 && at[1].abs() < f.yh as f32 * 1.11).then_some(Star { at, light: (light / bright * 39.0).min(900.0), colour })
        })
        .take(MAX_STARS)
        .collect();
    stars.reverse();
    stars
}

// ---------------------------------------------------------------------------------------------
// The cloud
// ---------------------------------------------------------------------------------------------

/// A block of the cloud: 8 steps a side, 9 samples (the last shared with the next block), each its light
/// (R, G, B) and how much it hides, as the square root over the block's largest, 8 bits.
struct Block {
    light: f32,
    hides: f32,
    v: [[u8; 4]; 729],
}

pub struct Cloud {
    n: [usize; 3],
    yh: f32,
    blocks: Vec<Option<Box<Block>>>,
    b: [usize; 3],
}

/// Below this a block is empty.
const FAINT: f32 = 7e-4;
/// How many blocks across are worked out together.
const TILE: usize = 6;

impl Cloud {
    /// The cloud `nx` samples across. None when cancelled (`stop`).
    pub fn new(maps: &Maps, nx: usize, stop: &(dyn Fn() -> bool + Sync)) -> Option<Cloud> {
        let ny = (nx as f32 * maps.yh).round() as usize;
        let nz = (nx as f32 * ZH).round() as usize;
        let small = |v: &Vec<f32>| resize(v, maps.w, maps.h, nx, ny);
        let mut cols: Vec<Vec<f32>> = maps.neutral.iter().map(small).collect();
        maps.colour.iter().for_each(|b| cols.extend(b.iter().map(small)));
        for v in [&maps.back, &maps.front, &maps.fronted, &maps.dust] {
            cols.push(small(v));
        }
        let grid = Columns { nx, ny, nz, yh: maps.yh, m: cols, noise: Noise::get() };
        let b = [nx / 8 + 1, ny / 8 + 1, nz / 8 + 1];
        let mut blocks: Vec<Option<Box<Block>>> = (0..b[0] * b[1] * b[2]).map(|_| None).collect();
        // Blocks are kept column by column (z fastest): a tile's are together, row by row.
        blocks.par_chunks_mut(TILE * b[2]).enumerate().for_each(|(t, out)| {
            if stop() {
                return;
            }
            let first = t * TILE;
            let mut column = vec![[0f32; 4]; nz];
            let mut work = Work::new(nz);
            // The tile can run over the end of a row of blocks: each block column on its own row.
            let mut buf = vec![[0f32; 4]; 81 * nz];
            for (k, out) in out.chunks_mut(b[2]).enumerate() {
                let (bx, by) = ((first + k) % b[0], (first + k) / b[0]);
                let mut any = false;
                for y in 0..9 {
                    for x in 0..9 {
                        let (i, j) = (bx * 8 + x, by * 8 + y);
                        let into = &mut buf[(y * 9 + x) * nz..(y * 9 + x + 1) * nz];
                        if i < nx && j < ny && grid.column(i, j, &mut column, &mut work) {
                            into.copy_from_slice(&column);
                            any = true;
                        } else {
                            into.fill([0.0; 4]);
                        }
                    }
                }
                if !any {
                    continue;
                }
                for (bz, out) in out.iter_mut().enumerate() {
                    let at = |x: usize, y: usize, z: usize| buf[(y * 9 + x) * nz..].get(z).copied().filter(|_| z < nz).unwrap_or_default();
                    let (mut light, mut hides) = (0f32, 0f32);
                    for c in 0..81 {
                        for z in bz * 8..(bz * 8 + 9).min(nz) {
                            let v = buf[c * nz + z];
                            light = light.max(v[0]).max(v[1]).max(v[2]);
                            hides = hides.max(v[3]);
                        }
                    }
                    if light < FAINT && hides < FAINT {
                        continue;
                    }
                    let (light, hides) = (light.max(FAINT), hides.max(FAINT));
                    let mut block = Box::new(Block { light: light / 65025.0, hides: hides / 65025.0, v: [[0; 4]; 729] });
                    for z in 0..9 {
                        for y in 0..9 {
                            for x in 0..9 {
                                let v = at(x, y, bz * 8 + z);
                                let e = |v: f32, m: f32| ((v / m).sqrt() * 255.0 + 0.5) as u8;
                                block.v[(z * 9 + y) * 9 + x] = [e(v[0], light), e(v[1], light), e(v[2], light), e(v[3], hides)];
                            }
                        }
                    }
                    *out = Some(block);
                }
            }
        });
        (!stop()).then_some(Cloud { n: [nx, ny, nz], yh: maps.yh, blocks, b })
    }

    /// Along a ray from `o` towards `d` (unit) as far as `far`: the light it gathers, and how much of what
    /// lies beyond still gets through. `depth` stretches the cloud front to back.
    fn walk(&self, o: [f32; 3], d: [f32; 3], far: f32, start: f32, depth: f32) -> ([f32; 3], f32) {
        // The same code, built a second time for the wider instructions nearly every PC has (it checks).
        #[cfg(target_arch = "x86_64")]
        {
            #[target_feature(enable = "avx2,fma")]
            unsafe fn wide(c: &Cloud, o: [f32; 3], d: [f32; 3], far: f32, start: f32, depth: f32) -> ([f32; 3], f32) {
                c.walk_any(o, d, far, start, depth)
            }
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                // Safe: the processor has both.
                return unsafe { wide(self, o, d, far, start, depth) };
            }
        }
        self.walk_any(o, d, far, start, depth)
    }

    #[inline(always)]
    fn walk_any(&self, o: [f32; 3], d: [f32; 3], far: f32, start: f32, depth: f32) -> ([f32; 3], f32) {
        // The columns lean with the opening view, so the cloud's far side is a little wider than its box.
        let lean = 1.0 + ZH * depth / DIST;
        let bounds = [lean, self.yh * lean, ZH * depth];
        let (mut t0, mut t1) = (0.02f32, far);
        for c in 0..3 {
            let inv = 1.0 / if d[c].abs() < 1e-9 { 1e-9 } else { d[c] };
            let (a, b) = ((-bounds[c] - o[c]) * inv, (bounds[c] - o[c]) * inv);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
        let mut light = [0f32; 3];
        let mut through = 1f32;
        if t0 >= t1 {
            return (light, through);
        }
        let s = self.n[0] as f32 / 2.0;
        let sz = self.n[2] as f32 / 2.0 / ZH / depth;
        let mid = [s - 0.5, self.n[1] as f32 / 2.0 - 0.5, self.n[2] as f32 / 2.0 - 0.5];
        let last = [self.n[0] as f32 - 1.0, self.n[1] as f32 - 1.0, self.n[2] as f32 - 1.0];
        // One sample a step, finer when the cloud is pressed flat. Its light goes with it.
        let h = depth.clamp(0.4, 1.0) / s;
        let dense = h / depth;
        let mut t = t0 + start * h;
        while t < t1 {
            let z = o[2] + d[2] * t;
            let out = DIST / (DIST - z);
            let g = [(o[0] + d[0] * t) * out * s + mid[0], (o[1] + d[1] * t) * out * s + mid[1], z * sz + mid[2]];
            if g[0] < 0.0 || g[1] < 0.0 || g[2] < 0.0 || g[0] >= last[0] || g[1] >= last[1] || g[2] >= last[2] {
                t += h;
                continue;
            }
            let b = [g[0] as usize >> 3, g[1] as usize >> 3, g[2] as usize >> 3];
            match &self.blocks[(b[1] * self.b[0] + b[0]) * self.b[2] + b[2]] {
                None => {
                    // Nothing here: as many steps as surely stay in this block, at once.
                    let lean = d[2] * out / DIST;
                    let speed = [(d[0] + (o[0] + d[0] * t) * lean) * out * s * h, (d[1] + (o[1] + d[1] * t) * lean) * out * s * h, d[2] * sz * h];
                    let mut steps = f32::MAX;
                    for c in 0..3 {
                        let in_block = g[c] - (b[c] * 8) as f32;
                        let left = if speed[c] > 0.0 { 8.0 - in_block } else { in_block };
                        steps = steps.min(left / speed[c].abs().max(1e-4));
                    }
                    t += h * steps.floor().max(1.0);
                }
                Some(block) => {
                    let v = block.at(g[0] - (b[0] * 8) as f32, g[1] - (b[1] * 8) as f32, g[2] - (b[2] * 8) as f32);
                    let hides = v[3] * v[3] * block.hides * dense;
                    let passes = (1.0 - hides).max(0.02);
                    let k = through * dense * block.light * (1.0 + passes) * 0.5;
                    for c in 0..3 {
                        light[c] += v[c] * v[c] * k;
                    }
                    through *= passes;
                    if through < 0.01 {
                        break;
                    }
                    t += h;
                }
            }
        }
        (light, through)
    }
}

impl Block {
    /// Between the samples (x, y, z in 0..8 steps).
    #[inline(always)]
    fn at(&self, x: f32, y: f32, z: f32) -> [f32; 4] {
        let (i, j, k) = ((x as i32 & 7) as usize, (y as i32 & 7) as usize, (z as i32 & 7) as usize);
        let (fx, fy, fz) = (x - i as f32, y - j as f32, z - k as f32);
        let p = (k * 9 + j) * 9 + i;
        // The square in front and the one behind, mixed as one: 4 corners of 4 values each.
        let (near, far) = (&self.v[p..p + 11], &self.v[p + 81..p + 92]);
        let corners = |v: &[[u8; 4]]| -> [u8; 16] {
            let mut o = [0; 16];
            o[..8].copy_from_slice(v[..2].as_flattened());
            o[8..].copy_from_slice(v[9..11].as_flattened());
            o
        };
        let (a, b) = (corners(near), corners(far));
        let v: [f32; 16] = std::array::from_fn(|c| a[c] as f32 + (b[c] as f32 - a[c] as f32) * fz);
        let v: [f32; 8] = std::array::from_fn(|c| v[c] + (v[c + 8] - v[c]) * fy);
        std::array::from_fn(|c| v[c] + (v[c + 4] - v[c]) * fx)
    }
}

/// The maps at the cloud's size, for working out one column of it at a time.
struct Columns {
    nx: usize,
    ny: usize,
    nz: usize,
    yh: f32,
    /// Neutral light by size (0–3), colour by size (4–15, RGB together), back, front, fronted, dust.
    m: Vec<Vec<f32>>,
    noise: &'static Noise,
}

struct Work {
    slow: Vec<f32>,
    fine: Vec<f32>,
    share: Vec<f32>,
    from: Vec<(isize, isize)>,
}

impl Work {
    fn new(n: usize) -> Work {
        Work { slow: vec![0.0; n], fine: vec![0.0; n], share: vec![0.0; n], from: vec![(0, 0); n] }
    }
}

impl Columns {
    /// The column behind map pixel (i, j) into `out`; false when there is nothing in it.
    fn column(&self, i: usize, j: usize, out: &mut [[f32; 4]], work: &mut Work) -> bool {
        // Each size of detail's thickness, and the turbulence's hold on it.
        const THICK: [f32; 4] = [0.016, 0.034, 0.062, 0.11];
        const HOLD: [f32; 4] = [0.6, 1.1, 1.5, 1.5];
        const SHIFT: [f32; 4] = [0.03, 0.03, 0.05, 0.05];
        // The share of the light on the front of the body: neutral, colour.
        const FRONT: [[f32; 4]; 2] = [[0.0, 0.05, 0.08, 0.12], [0.0, 0.05, 0.16, 0.24]];
        let q = j * self.nx + i;
        let want: [f32; 3] = std::array::from_fn(|c| (0..4).map(|b| self.m[b][q] + self.m[4 + b * 3 + c][q]).sum());
        if want[0] + want[1] + want[2] < 2e-4 {
            return false;
        }
        out.fill([0.0; 4]);
        let (nz, dz) = (self.nz, 2.0 * ZH / self.nz as f32);
        let (back, front, fronted, dust) = (self.m[16][q], self.m[17][q], self.m[18][q], self.m[19][q]);
        let (px, py) = ((i as f32 + 0.5) / self.nx as f32 * 2.0 - 1.0, ((j as f32 + 0.5) / self.ny as f32 * 2.0 - 1.0) * self.yh);
        let z_of = |k: usize| (k as f32 + 0.5) * dz - ZH;
        let k_of = |z: f32| (((z + ZH) / dz - 0.5).max(0.0) as usize).min(nz);
        // Only where this column can hold anything.
        let (k0, k1) = (k_of(back - 0.75), k_of(if fronted > 0.0 { front.max(back) + 0.6 } else { back + 0.75 }) + 1);
        let k1 = k1.min(nz);
        // Turbulence along it. Slow swirls bend the finer ones, and away from the back wall they pull in
        // light from beside the column, so that nothing runs straight front to back.
        let swirl = |k: usize| {
            let z = z_of(k);
            let along = (DIST - z) / DIST;
            let (x, y) = (px * along * 0.35, py * along * 0.35);
            (0.10 * self.noise.at(x + 0.3, y, z * 0.35), 0.10 * self.noise.at(x, y + 0.6, z * 0.35 + 0.2))
        };
        const EVERY: usize = 6;
        let (mut a, mut b) = (swirl(k0), swirl(k0 + EVERY));
        for k in k0..k1 {
            let f = (k - k0) % EVERY;
            if f == 0 && k > k0 {
                (a, b) = (b, swirl(k + EVERY));
            }
            let f = f as f32 / EVERY as f32;
            let (wx, wy) = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
            let z = z_of(k);
            let along = (DIST - z) / DIST;
            let (x, y) = (px * along, py * along);
            work.slow[k] = self.noise.at((x + wx) * 0.55, (y + wy) * 0.55, (z + wx - wy) * 0.55);
            // Bright threads where a second field crosses zero.
            let threads = self.noise.at((x + wx) * 0.8 + 0.7, (y - wy) * 0.8 + 0.2, (z + wy) * 0.8);
            work.fine[k] = 0.6 * self.noise.at((x + wy) * 1.3 + 0.4, (y + wx) * 1.3, z * 1.3 + 0.1) + 1.9 * (0.62 - threads.abs());
            let pull = smooth(0.0, 0.22, (z - back).abs()) * 0.75 * self.nx as f32 * 0.5;
            work.from[k] = ((wx * pull).round() as isize, (wy * pull).round() as isize);
        }
        let ends = |z: f32| smooth(ZH, ZH - 0.12, z.abs());
        for (kind, share_front) in FRONT.iter().enumerate() {
            for size in 0..4 {
                let here = if kind == 0 { self.m[size][q] } else { (0..3).map(|c| self.m[4 + size * 3 + c][q]).sum() };
                if here < 1e-5 {
                    continue;
                }
                let thick = THICK[size] * if kind == 0 { 1.25 } else { 1.0 };
                let wall = back + if kind == 0 { 0.05 } else { -0.02 };
                let f = fronted * share_front[size];
                let mut sum = 0f32;
                for k in k0..k1 {
                    let z = z_of(k);
                    let slow = work.slow[k];
                    let mut g = 0.0;
                    let d = (z - wall - SHIFT[size] * slow) / thick;
                    if d * d < 16.0 {
                        g += (1.0 - f) * (-0.5 * d * d).exp();
                    }
                    let d = (z - front - SHIFT[size] * 1.3 * slow) / (thick * 0.8);
                    if f > 0.0 && d * d < 16.0 {
                        g += f * 1.25 * (-0.5 * d * d).exp();
                    }
                    if size == 3 && front - back > 0.05 {
                        g += 0.025 * fronted * smooth(back, back + 0.05, z) * smooth(front, front - 0.05, z);
                    }
                    if g > 0.0 {
                        g *= (HOLD[size] * (0.8 * slow + 0.55 * work.fine[k])).exp() * ends(z);
                    }
                    work.share[k] = g;
                    sum += g;
                }
                if sum <= 0.0 {
                    continue;
                }
                let per = 1.0 / (sum * dz);
                for k in k0..k1 {
                    let g = work.share[k] * per;
                    if g <= 0.0 {
                        continue;
                    }
                    let q = if size == 0 {
                        q
                    } else {
                        let (dx, dy) = work.from[k];
                        let x = (i as isize + dx).clamp(0, self.nx as isize - 1) as usize;
                        let y = (j as isize + dy).clamp(0, self.ny as isize - 1) as usize;
                        y * self.nx + x
                    };
                    for c in 0..3 {
                        out[k][c] += g * self.m[if kind == 0 { size } else { 4 + size * 3 + c }][q];
                    }
                }
            }
        }
        // Dust in front of the back wall, and the gas hiding a little of what is behind it.
        for (k, o) in out.iter_mut().enumerate().take(k1).skip(k0) {
            let d = (z_of(k) - back - 0.05 - 0.03 * work.slow[k]) / 0.035;
            let s = if d * d < 16.0 { dust * 14.0 * (-0.5 * d * d).exp() * (0.6 * work.fine[k]).exp() } else { 0.0 };
            o[3] = s + 0.20 * o[0].clamp(0.0, 6.0);
        }
        // Seen from the front, what is left after the dust is the picture.
        let (mut got, mut through) = ([0f32; 3], 1f32);
        for o in out.iter().rev() {
            through *= (-o[3] * dz).exp();
            (0..3).for_each(|c| got[c] += o[c] * through * dz);
        }
        let gain: [f32; 3] = std::array::from_fn(|c| (want[c] / (got[c] + 1e-6)).clamp(0.3, 3.0));
        out.iter_mut().for_each(|o| (0..3).for_each(|c| o[c] *= gain[c]));
        true
    }
}

// ---------------------------------------------------------------------------------------------
// The camera and the frame
// ---------------------------------------------------------------------------------------------

pub struct Shot {
    pub w: usize,
    pub h: usize,
    /// A half width of the box in output pixels: square on at the start, and while it turns.
    open: f32,
    turning: f32,
    tilt: f32,
    depth: f32,
    outline: bool,
}

impl Shot {
    pub fn new(out: Output, uhd: bool, depth: f64, look: &Look, maps: &Maps) -> Shot {
        let (w, h) = out.size(uhd);
        let tilt = TILT * look.tilt.clamp(0.0, 2.0) as f32;
        let zoom = look.zoom.clamp(0.5, 1.5) as f32;
        let tall = maps.yh * 1.13;
        // At the start the box's front fills the frame; drawn back, the whole box fits while it turns.
        // Top to bottom, the box's lowest corner is the one that swings nearest the camera; side to side in a
        // tall frame, only its outermost corners pass the edge for a moment.
        let (sp, cp) = tilt.sin_cos();
        let lowest = (tall * cp + 1.443 * sp) * DIST / (DIST - 1.443 * cp + tall * sp);
        let turning = (0.355 * w as f32).min(0.48 * h as f32 / lowest);
        let open = (0.50 * w as f32).min(0.47 * h as f32 / tall).max(turning);
        // Depth: as designed at 1, nearly flat at 0, a good third deeper at 2.
        let d = depth.clamp(0.0, 2.0) as f32;
        let depth = if d < 1.0 { 0.25 + 0.75 * d } else { 1.0 + 0.35 * (d - 1.0) };
        Shot { w, h, open: open * zoom, turning: turning * zoom, tilt, depth, outline: look.outline }
    }

    /// The same view at a share of the size.
    pub fn at_size(mut self, k: f32) -> Shot {
        self.w = (self.w as f32 * k).round() as usize;
        self.h = (self.h as f32 * k).round() as usize;
        self.open *= k;
        self.turning *= k;
        self
    }

    /// How many samples across the cloud needs to look sharp in this shot, held to what `room` bytes hold.
    pub fn samples(&self, room: u64, maps: &Maps) -> usize {
        let wanted = (self.open * 2.0 * 0.85).clamp(320.0, MAP_W as f32);
        // A filled block is 2.9 KB for 512 samples; allow for two thirds of them filled.
        let most = (room as f32 / (maps.yh * ZH * 0.67 * 5.8)).cbrt();
        wanted.min(most).max(240.0) as usize / 8 * 8
    }

    /// The frame at `t` (0..1 of the turn), RGB 0..1 display values.
    pub fn frame(&self, cloud: &Cloud, maps: &Maps, t: f64) -> Vec<f32> {
        let (w, h) = (self.w, self.h);
        let u = t.clamp(0.0, 1.0) as f32;
        // Square on at both ends, tilted and drawn back in between; the turn itself is steady.
        let settled = smooth(0.0, 0.17, u) * smooth(1.0, 0.83, u);
        let turn = std::f32::consts::TAU * (u - 0.05 * (std::f32::consts::TAU * u).sin());
        let (sy, cy) = turn.sin_cos();
        let (sp, cp) = (self.tilt * settled).sin_cos();
        // y runs down the picture.
        let ahead = [-sy * cp, sp, -cy * cp];
        let right = [cy, 0.0, -sy];
        let down = [sy * sp, cp, cy * sp];
        let eye = ahead.map(|v| -v * DIST);
        let focal = DIST * (self.turning + (self.open - self.turning) * (1.0 - settled));
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        // A place in space on the frame, and how far ahead it is.
        let project = |p: [f32; 3]| {
            let v = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
            let z = dot(v, ahead);
            (dot(v, right) / z * focal + w as f32 / 2.0, dot(v, down) / z * focal + h as f32 / 2.0, z)
        };

        let ray = |x: f32, y: f32| -> [f32; 3] {
            let (a, b) = ((x - w as f32 / 2.0) / focal, (y - h as f32 / 2.0) / focal);
            let d: [f32; 3] = std::array::from_fn(|c| ahead[c] + right[c] * a + down[c] * b);
            let l = dot(d, d).sqrt();
            d.map(|v| v / l)
        };
        // In 4K the cloud itself holds no more than half the frame's detail: gathered at half the size, then
        // enlarged. The stars and the box are drawn over it at full size.
        let share = if self.open * 2.0 > 1.6 * cloud.n[0] as f32 { 2 } else { 1 };
        let (gw, gh) = (w.div_ceil(share), h.div_ceil(share));
        let mut gas = vec![0f32; gw * gh * 3];
        // Small squares of pixels at a time: their rays pass the same blocks, which stay in the cache.
        const SIDE: usize = 16;
        gas.par_chunks_mut(gw * 3 * SIDE).enumerate().for_each(|(band, rows)| {
            for left in (0..gw).step_by(SIDE) {
                for (y, row) in rows.chunks_mut(gw * 3).enumerate() {
                    let j = band * SIDE + y;
                    for i in left..(left + SIDE).min(gw) {
                        let d = ray((i as f32 + 0.5) * share as f32, (j as f32 + 0.5) * share as f32);
                        // Each ray starts a different part of a step in, so the steps never show as rings.
                        let start = (52.982_918 * (0.067_110_56 * i as f32 + 0.005_837_15 * j as f32).fract()).fract();
                        let (light, _) = cloud.walk(eye, d, 99.0, start, self.depth);
                        row[i * 3..i * 3 + 3].copy_from_slice(&light);
                    }
                }
            }
        });
        let mut px = if share == 1 { gas } else { enlarge(&gas, gw, gh, share, w, h) };

        let short = w.min(h) as f32;
        let unit = short / 1080.0;
        // The stars, dimmed by the gas and dust in front of them.
        let seen: Vec<f32> = maps
            .stars
            .par_iter()
            .map(|s| {
                let v: [f32; 3] = std::array::from_fn(|c| s.at[c] - eye[c]);
                let l = dot(v, v).sqrt();
                0.25 + 0.75 * cloud.walk(eye, v.map(|x| x / l), l, 0.5, self.depth).1
            })
            .collect();
        for (s, seen) in maps.stars.iter().zip(seen) {
            let (x, y, z) = project(s.at);
            draw_star(&mut px, w, h, (x, y), focal / z / (0.4 * short), unit, s, seen);
        }
        if self.outline {
            self.draw_box(&mut px, eye, &project, maps.yh * 1.13, unit, smooth(0.1, 0.75, settled));
        }

        // Highlights ease off instead of clipping, the very brightest towards white.
        px.par_chunks_mut(3).for_each(|p| {
            let top = p[0].max(p[1]).max(p[2]);
            if top > 0.6 {
                let held = 0.6 + 0.42 * (1.0 - (-(top - 0.6) / 0.42).exp());
                let white = ((top - 0.9) * 0.35).clamp(0.0, 0.75);
                p.iter_mut().for_each(|v| *v = *v / top * held * (1.0 - white) + held * white);
            }
            p.iter_mut().for_each(|v| *v = v.max(0.0).powf(1.0 / GAMMA).min(1.0));
        });
        px
    }

    /// The box's outline (only the edges at its silhouette, so nothing crosses the cloud), with small marks
    /// along it and brighter corners.
    fn draw_box(&self, px: &mut [f32], eye: [f32; 3], project: &dyn Fn([f32; 3]) -> (f32, f32, f32), tall: f32, unit: f32, strength: f32) {
        if strength <= 0.0 {
            return;
        }
        let half = [1.02, tall, 1.02];
        let corner = |k: usize| project(std::array::from_fn(|c| if k >> c & 1 == 1 { half[c] } else { -half[c] }));
        let g = 0.10 * strength;
        let (w, h) = (self.w, self.h);
        for a in 0..8usize {
            for axis in (0..3).filter(|axis| a >> axis & 1 == 0) {
                // An edge is on the silhouette when one of its two faces looks at the camera and one away.
                let facing = (0..3).filter(|&c| c != axis && eye[c] * (if a >> c & 1 == 1 { 1.0 } else { -1.0 }) > half[c]).count();
                if facing != 1 {
                    continue;
                }
                let (p, q) = (corner(a), corner(a | 1 << axis));
                let on = |t: f32| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
                draw_line(px, w, h, on(0.0), on(1.0), g, 0.8 * unit);
                draw_line(px, w, h, on(0.0), on(0.06), g * 4.0, 0.9 * unit);
                draw_line(px, w, h, on(1.0), on(0.94), g * 4.0, 0.9 * unit);
                let l = (q.0 - p.0).hypot(q.1 - p.1).max(1e-6);
                let mut n = (-(q.1 - p.1) / l, (q.0 - p.0) / l);
                let m = on(0.5);
                if (w as f32 / 2.0 - m.0) * n.0 + (h as f32 / 2.0 - m.1) * n.1 < 0.0 {
                    n = (-n.0, -n.1);
                }
                for e in 1..20 {
                    let c = on(e as f32 / 20.0);
                    let len = if e % 5 == 0 { 8.0 } else { 3.0 } * unit;
                    draw_line(px, w, h, c, (c.0 + n.0 * len, c.1 + n.1 * len), g * 2.0, 0.8 * unit);
                }
            }
        }
    }
}

/// An RGB picture `by` times the size (cut to `w` × `h`), smoothly between its pixels.
fn enlarge(src: &[f32], sw: usize, sh: usize, by: usize, w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0f32; w * h * 3];
    let place = |i: usize, n: usize| {
        let p = ((i as f32 + 0.5) / by as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        (p as usize, (p as usize + 1).min(n - 1), p.fract())
    };
    out.par_chunks_mut(w * 3).enumerate().for_each(|(j, row)| {
        let (y0, y1, fy) = place(j, sh);
        for i in 0..w {
            let (x0, x1, fx) = place(i, sw);
            for c in 0..3 {
                let at = |x: usize, y: usize| src[(y * sw + x) * 3 + c];
                let (a, b) = (at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx, at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx);
                row[i * 3 + c] = a + (b - a) * fy;
            }
        }
    });
    out
}

fn draw_line(px: &mut [f32], w: usize, h: usize, a: (f32, f32), b: (f32, f32), bright: f32, wide: f32) {
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    if !(0.5..20_000.0).contains(&l) {
        return;
    }
    let wide = wide.max(0.5);
    let n = (l * 2.0) as usize + 1;
    let r = (wide * 1.8).ceil() as isize;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        for j in y as isize - r..=y as isize + r {
            for k in x as isize - r..=x as isize + r {
                if j < 0 || k < 0 || j >= h as isize || k >= w as isize {
                    continue;
                }
                let d = (j as f32 + 0.5 - y).powi(2) + (k as f32 + 0.5 - x).powi(2);
                let v = bright * 0.5 * (-d / (wide * wide)).exp() * l / n as f32 / wide;
                let o = (j as usize * w + k as usize) * 3;
                px[o] += v * 0.85;
                px[o + 1] += v * 0.93;
                px[o + 2] += v * 1.05;
            }
        }
    }
}

/// A star: a small bright disc with a faint glow, and a fine cross of light on the brightest. `near` is
/// its size for its distance (1 in the box's middle while it turns), `unit` output pixels per pixel at 1080.
#[allow(clippy::too_many_arguments)]
fn draw_star(px: &mut [f32], w: usize, h: usize, at: (f32, f32), near: f32, unit: f32, s: &Star, seen: f32) {
    let size = near.sqrt() * unit;
    let mut bright = s.light.powf(0.62) * 0.30 * seen;
    let mut r = (0.72 + 0.17 * s.light.powf(0.27)) * size;
    if r < 0.62 {
        // Smaller than a pixel: kept at a pixel's size and dimmed instead, so it never flickers.
        bright *= r * r / 0.384;
        r = 0.62;
    }
    let bright = bright.min(6.0);
    let cross = if s.light > 55.0 { (0.10 * (s.light / 55.0).powf(0.6)).min(0.5) * seen } else { 0.0 };
    let arm = (11.0 + 7.0 * (s.light / 55.0).powf(0.45)) * size;
    let reach = if cross > 0.0 { arm * 2.6 + 2.0 } else { r * 5.0 + 2.0 };
    let thin = (0.62 * size).max(0.6);
    let (x0, x1) = ((at.0 - reach).floor().max(0.0) as usize, (at.0 + reach).ceil().clamp(0.0, w as f32) as usize);
    let (y0, y1) = ((at.1 - reach).floor().max(0.0) as usize, (at.1 + reach).ceil().clamp(0.0, h as f32) as usize);
    for j in y0..y1 {
        for i in x0..x1 {
            let (dx, dy) = (i as f32 + 0.5 - at.0, j as f32 + 0.5 - at.1);
            let d2 = dx * dx + dy * dy;
            let d = d2.sqrt();
            if d >= reach {
                continue;
            }
            let disc = bright * (-d2 / (r * r)).exp();
            let mut glow = bright * 0.035 / (1.0 + d2 / (r * r * 2.2)) * smooth(reach, reach * 0.45, d);
            if cross > 0.0 {
                let ray = |along: f32, off: f32| (-along.abs() / arm * 2.2 - off * off / (thin * thin)).exp();
                glow += cross * (ray(dx, dy) + ray(dy, dx)) * smooth(reach, reach * 0.6, d);
            }
            let o = (j * w + i) * 3;
            for c in 0..3 {
                px[o + c] += disc * (0.45 + 0.55 * s.colour[c]) + glow * s.colour[c] * s.colour[c];
            }
        }
    }
}

/// Whether Cancel was pressed.
pub fn cancelled() -> bool {
    CANCEL.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::super::{blend_one, Options};
    use super::*;

    /// A made-up nebula, a bright ball in fainter gas on a black sky, with some stars.
    fn source() -> Source {
        let (w, h) = (480, 360);
        let (mut neb, mut still) = (vec![0f32; w * h * 3], vec![0f32; w * h * 3]);
        for y in 0..h {
            for x in 0..w {
                let (xf, yf) = (x as f32, y as f32);
                let r2 = (xf - 250.0).powi(2) + (yf - 170.0).powi(2);
                let g = 0.35 * (-r2 / 9000.0).exp() + 0.4 * (-r2 / 900.0).exp();
                let st: f32 = (0..12).map(|k| 0.8 * (-((xf - 30.0 - 36.0 * k as f32).powi(2) + (yf - 40.0 - (k * 97 % 280) as f32).powi(2)) / 4.0).exp()).sum();
                for c in 0..3 {
                    let i = (y * w + x) * 3 + c;
                    neb[i] = g * [1.0, 0.5, 0.6][c];
                    still[i] = blend_one(neb[i], st.min(1.0), "screen");
                }
            }
        }
        Source::new(w, h, still, neb, None, "screen")
    }

    const LOOK: Look = Look { tilt: 1.0, zoom: 1.0, outline: true };

    fn shot(out: Output, look: &Look, maps: &Maps) -> Shot {
        Shot::new(out, false, 1.0, look, maps).at_size(0.2)
    }

    fn furthest(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn it_opens_as_the_picture_and_ends_where_it_began() {
        let src = source();
        let maps = Maps::new(&src);
        let cloud = Cloud::new(&maps, 240, &|| false).unwrap();
        let shot = shot(Output::Landscape, &LOOK, &maps);
        let first = shot.frame(&cloud, &maps, 0.0);
        // The brightest gas is where the picture has it: reddest there, and brighter than half way out.
        let f = framing_of(&src);
        let place = |x: f64, y: f64| {
            let (px, py) = ((x - f.cx) / f.half * shot.open as f64 + shot.w as f64 / 2.0, (y - f.cy) / f.half * shot.open as f64 + shot.h as f64 / 2.0);
            let i = (py as usize * shot.w + px as usize) * 3;
            [first[i], first[i + 1], first[i + 2]]
        };
        let (core, out) = (place(250.0, 170.0), place(250.0, 230.0));
        assert!(core[0] > 0.55 && core[0] > core[1] && core[2] > core[1], "{core:?}");
        assert!(out[0] > 0.1 && out[0] < core[0] * 0.7, "{out:?}");
        assert!(furthest(&first, &shot.frame(&cloud, &maps, 1.0)) < 0.02);
        // And it does turn in between.
        assert!(furthest(&first, &shot.frame(&cloud, &maps, 0.5)) > 0.2);
        // The same settings give the same frame, cloud and all.
        let again = Cloud::new(&Maps::new(&source()), 240, &|| false).unwrap();
        assert!(first == shot.frame(&again, &maps, 0.0));
    }

    fn framing_of(src: &Source) -> Framing {
        let gas: Vec<f32> = src.nebula.chunks_exact(3).map(grey).collect();
        framing(&gas, src.width, src.height, 1.0)
    }

    #[test]
    fn the_whole_box_shows_in_landscape_as_it_turns() {
        let src = source();
        let maps = Maps::new(&src);
        // Only the box: a cloud of nothing.
        let nothing = Cloud { n: [8, 8, 8], yh: maps.yh, blocks: (0..8).map(|_| None).collect(), b: [2, 2, 2] };
        let maps = Maps { stars: Vec::new(), ..maps };
        for tilt in [0.0, 1.0, 2.0] {
            let shot = shot(Output::Landscape, &Look { tilt, ..LOOK }, &maps);
            for i in 0..=20 {
                let px = shot.frame(&nothing, &maps, 0.2 + 0.6 * i as f64 / 20.0);
                assert!(px.iter().any(|&v| v > 0.0));
                let lit = |x: usize, y: usize| px[(y * shot.w + x) * 3] > 0.05;
                assert!((0..shot.w).all(|x| !lit(x, 0) && !lit(x, shot.h - 1)), "tilt {tilt}, {i}: top or bottom");
                assert!((0..shot.h).all(|y| !lit(0, y) && !lit(shot.w - 1, y)), "tilt {tilt}, {i}: sides");
            }
        }
        // Without its outline, nothing at all.
        let off = shot(Output::Landscape, &Look { outline: false, ..LOOK }, &maps);
        assert!(off.frame(&nothing, &maps, 0.5).iter().all(|&v| v == 0.0));
    }

    #[test]
    fn plain_pictures_and_odd_shapes_dont_fail() {
        for (w, h, v) in [(64, 64, 0.0), (64, 64, 1.0), (300, 40, 0.3), (40, 300, 0.3)] {
            let px = vec![v; w * h * 3];
            let src = Source::new(w, h, px.clone(), px, None, "screen");
            let maps = Maps::new(&src);
            let cloud = Cloud::new(&maps, 240, &|| false).unwrap();
            for out in [Output::Landscape, Output::Portrait] {
                assert!(shot(out, &LOOK, &maps).frame(&cloud, &maps, 0.3).iter().all(|v| v.is_finite()));
            }
        }
    }

    #[test]
    fn cancel_stops_the_cloud() {
        assert!(Cloud::new(&Maps::new(&source()), 240, &|| true).is_none());
    }

    #[test]
    fn options_without_a_cube_are_the_fly_through() {
        let plain = r#"{"landscape":true,"portrait":false,"uhd":false,"duration":20,"depth":1,"push":1,"focus":null,"reveal":false,"quality":"high"}"#;
        assert!(serde_json::from_str::<Options>(plain).unwrap().cube.is_none());
        let cube = plain.replace("\"quality\"", r#""cube":{"tilt":0.5,"zoom":1.2,"outline":false},"quality""#);
        let look = serde_json::from_str::<Options>(&cube).unwrap().cube.unwrap();
        assert!(look.tilt == 0.5 && look.zoom == 1.2 && !look.outline);
    }
}
