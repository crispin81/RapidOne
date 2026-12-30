//! Astro Edit's "3D Fly-through" (Chris, 13 Dec 2026): the edited layered TIFF (Nebula + Stars) turned
//! into a 2.5D parallax video, a slow push in while the camera pans across, nearer gas and stars sliding
//! faster than what lies behind. One landscape (YouTube) and one portrait (TikTok, Reels, Shorts) MP4.
//!
//! Method from Chris's handover and prototype (13 Dec), written here in Rust:
//! - The picture is Edit's, as Export renders it: every layer with its own edit, Both on top, the
//!   hidden ones left out. The Nebula picture is that same render with the Stars layer hidden, and the
//!   star picture the Stars layer rendered on its own; with Both on top (which edits the two put
//!   together) the star picture is what undoes the Stars layer's blend between Edit's picture and the
//!   Nebula. Either way, at the first frame the two put back together are Edit's picture (`Source::new`).
//! - Depth of the gas: the Nebula's brightness, small, blurred and normalised (`depth_map`). Brighter,
//!   structured gas sits nearer.
//! - Stars as sprites, each with its own depth (brighter more likely near, a fixed seed), so a star's
//!   place follows the parallax but its size grows more slowly than the gas (`find_stars`).
//! - Per frame: the gas by inverse mapping (cubic), the stars placed forward, far to near, then the
//!   Stars layer's blend (`render_frame`). Piped to ffmpeg as raw frames.
//! Export only: the TIFF and the stack are never written.
//!
//! Its second style, "Cube effect" (Chris, 28 Dec), turns the same picture into a cloud in a box: cube.rs.
//! It shares the picture, the reveal, the encoder and the commands here; the fly-through's own frames don't
//! change with it.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

mod cube;

const FPS: u32 = 30;
/// The lateral parallax at Depth 1: the offset per source pixel of pan, for the nearest gas.
const PARALLAX: f64 = 0.10;
/// The forward dolly at Push in 1 and Depth 1, over the whole clip: near things grow this much faster.
const DOLLY: f64 = 0.18;
/// Past this many output pixels per source pixel the video gets soft (the dialog says so).
const SOFT_MAGNIFICATION: f64 = 3.0;
/// The reveal at the end: its length, and the crossfade into it.
const REVEAL_SECONDS: f64 = 5.0;
const REVEAL_FADE_SECONDS: f64 = 0.5;

// ---------------------------------------------------------------------------------------------
// The options (the dialog's)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub landscape: bool,
    pub portrait: bool,
    /// Landscape at 3840×2160 instead of 1920×1080.
    #[serde(default)]
    pub uhd: bool,
    /// Seconds of fly-through (8–60).
    pub duration: f64,
    /// Scales the parallax and the stars' depth spread (0 = flat).
    pub depth: f64,
    /// Scales the zoom curve and the dolly.
    pub push: f64,
    /// The focus point, as fractions of the picture's width and height (0..1), or none.
    #[serde(default)]
    pub focus: Option<[f64; 2]>,
    /// Zoom back out after the zoom in, while the pan carries on (Chris, 28 Dec); off, it only moves in.
    #[serde(default)]
    pub zoom_out: bool,
    /// The 5 s "Original" reveal at the end.
    #[serde(default)]
    pub reveal: bool,
    /// "high" (CRF 16) or "standard" (CRF 18).
    #[serde(default)]
    pub quality: String,
    /// The Cube effect's settings, or none for the fly-through itself. `depth`, `duration`, `reveal`, `uhd`
    /// and `quality` are for both; `push` and `focus` only for the fly-through.
    #[serde(default)]
    pub cube: Option<cube::Look>,
    /// All 3 in one video (Chris, 28 Dec): a fly-through with this Cube effect after it, before the reveal.
    #[serde(default)]
    pub then_cube: Option<ThenCube>,
}

/// The Cube effect's own settings when it follows the fly-through in the same video.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThenCube {
    pub duration: f64,
    pub depth: f64,
    pub look: cube::Look,
}

impl Options {
    /// What the video shows before the reveal, in order: the fly-through, the Cube effect, or both.
    fn parts(&self) -> Vec<Options> {
        let first = Options { then_cube: None, ..self.clone() };
        let then = self.then_cube.as_ref().filter(|_| self.cube.is_none());
        let after = then.map(|c| Options { duration: c.duration, depth: c.depth, cube: Some(c.look.clone()), ..first.clone() });
        std::iter::once(first).chain(after).collect()
    }
    fn duration(&self) -> f64 {
        self.duration.clamp(8.0, 60.0)
    }
    fn depth(&self) -> f64 {
        self.depth.clamp(0.0, 2.0)
    }
    fn push(&self) -> f64 {
        self.push.clamp(0.0, 2.0)
    }
    fn crf(&self) -> u32 {
        if self.quality == "high" {
            16
        } else {
            18
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    Landscape,
    Portrait,
}

impl Output {
    fn size(self, uhd: bool) -> (usize, usize) {
        match (self, uhd) {
            (Output::Landscape, false) => (1920, 1080),
            (Output::Landscape, true) => (3840, 2160),
            (Output::Portrait, _) => (1080, 1920),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Output::Landscape => "landscape",
            Output::Portrait => "portrait",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The source: the Nebula, the stars as sprites, the depth map, Edit's picture
// ---------------------------------------------------------------------------------------------

/// A star cut out of the star picture: its pixels (RGB) in its box, its centre in source pixels
/// (continuous, pixel i spanning i..i+1) and its depth (`ns`, 0.2–2.8 at Depth 1).
struct Sprite {
    // Where its box sat in the picture (the tests put the stars back with it).
    #[cfg_attr(not(test), allow(dead_code))]
    x0: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    y0: usize,
    w: usize,
    h: usize,
    cx: f64,
    cy: f64,
    ns: f64,
    rgb: Vec<f32>,
}

pub struct Source {
    pub width: usize,
    pub height: usize,
    /// The Nebula (Edit's picture with the Stars layer hidden), RGB display values 0..1.
    nebula: Vec<f32>,
    /// The star picture's faint rest that belongs to no star (it moves with the gas, so nothing is lost).
    residual: Vec<f32>,
    sprites: Vec<Sprite>,
    /// The Cube effect's maps and its preview's cloud, made when first shown; they go with the picture.
    cube_maps: OnceLock<cube::Maps>,
    cube_preview: OnceLock<Option<cube::Cloud>>,
    /// The depth of the gas, small (`depth_w` × `depth_h`), 0 far .. 1 near.
    depth: Vec<f32>,
    depth_w: usize,
    depth_h: usize,
    /// The Stars layer's blend: "screen" or "soft".
    blend: String,
    /// Edit's picture as it is (the reveal at the end shows it).
    still: Vec<f32>,
}

/// `top` put onto `b` by the Stars layer's blend (as `layertiff::composite`).
fn blend_one(b: f32, t: f32, blend: &str) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let b = b.clamp(0.0, 1.0);
    if blend == "soft" {
        (b + t * (1.0 - b) * (1.0 - b)).clamp(0.0, 1.0)
    } else {
        1.0 - (1.0 - b) * (1.0 - t)
    }
}

/// The star value that `blend_one` puts onto `b` to make `f`: Edit's picture `f` over the Nebula `b`.
/// Used only when Both edits the layers together (otherwise the Stars layer is rendered on its own).
/// Over bright gas the division magnifies every small difference between the two renders (Both's
/// own edit on the gas), which then rides along with the star as coloured blotches when it moves:
/// the room is never taken as less than a quarter, so over near-white gas a star is a little fainter
/// in the video than in Edit (where it barely shows anyway).
fn unblend_one(f: f32, b: f32, blend: &str) -> f32 {
    let f = f.clamp(0.0, 1.0);
    let b = b.clamp(0.0, 1.0);
    let room = if blend == "soft" { (1.0 - b) * (1.0 - b) } else { 1.0 - b };
    ((f - b) / room.max(MIN_ROOM)).clamp(0.0, 1.0)
}

/// The least room `unblend_one` divides by.
const MIN_ROOM: f32 = 0.25;

impl Source {
    /// From Edit's picture (`still`), the same with the Stars layer hidden (`nebula`), and the Stars
    /// layer on its own (`stars`, None when Both edits the layers together: then it's worked out from
    /// the two), all RGB 0..1.
    pub fn new(width: usize, height: usize, still: Vec<f32>, nebula: Vec<f32>, stars: Option<Vec<f32>>, blend: &str) -> Source {
        let blend = if blend == "soft" { "soft" } else { "screen" }.to_string();
        let stars = stars.unwrap_or_else(|| still.par_iter().zip(nebula.par_iter()).map(|(&f, &b)| unblend_one(f, b, &blend)).collect());
        let (depth, depth_w, depth_h) = depth_map(&nebula, width, height);
        let (sprites, residual) = find_stars(&stars, width, height);
        Source { width, height, nebula, residual, sprites, cube_maps: OnceLock::new(), cube_preview: OnceLock::new(), depth, depth_w, depth_h, blend, still }
    }

    fn cube_maps(&self) -> &cube::Maps {
        self.cube_maps.get_or_init(|| cube::Maps::new(self))
    }

    pub fn star_count(&self) -> usize {
        self.sprites.len()
    }

    /// Edit's picture, small, as a JPEG data URL (the dialog's picture to click a focus point on).
    pub fn still_jpeg(&self, long: usize) -> Result<String, String> {
        let f = long as f64 / self.width.max(self.height) as f64;
        let (w, h) = (((self.width as f64 * f).round() as usize).max(1), ((self.height as f64 * f).round() as usize).max(1));
        let mut out = vec![0f32; w * h * 3];
        out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                // Box average over the source pixels this one covers.
                let (sx0, sx1) = ((x as f64 / f) as usize, (((x + 1) as f64 / f).ceil() as usize).min(self.width));
                let (sy0, sy1) = ((y as f64 / f) as usize, (((y + 1) as f64 / f).ceil() as usize).min(self.height));
                let mut acc = [0f32; 3];
                let mut n = 0f32;
                for sy in sy0..sy1.max(sy0 + 1).min(self.height) {
                    for sx in sx0..sx1.max(sx0 + 1).min(self.width) {
                        let i = (sy * self.width + sx) * 3;
                        acc[0] += self.still[i];
                        acc[1] += self.still[i + 1];
                        acc[2] += self.still[i + 2];
                        n += 1.0;
                    }
                }
                for c in 0..3 {
                    row[x * 3 + c] = acc[c] / n.max(1.0);
                }
            }
        });
        jpeg_data_url(&to_rgb8(&out, 0), w, h)
    }
}

/// Rec. 709 brightness of display RGB.
fn luma(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The gas's depth: the Nebula's brightness at about 512 px wide, blurred (σ 6 there), normalised
/// between its 5th and 99.5th percentiles, gamma 0.8. Smooth, so the remap never tears.
fn depth_map(nebula: &[f32], w: usize, h: usize) -> (Vec<f32>, usize, usize) {
    let mw = w.min(512).max(1);
    let mh = ((h as f64 * mw as f64 / w as f64).round() as usize).max(1);
    let mut small = vec![0f32; mw * mh];
    small.par_chunks_mut(mw).enumerate().for_each(|(y, row)| {
        let sy0 = y * h / mh;
        let sy1 = ((y + 1) * h / mh).max(sy0 + 1).min(h);
        for (x, v) in row.iter_mut().enumerate() {
            let sx0 = x * w / mw;
            let sx1 = ((x + 1) * w / mw).max(sx0 + 1).min(w);
            let mut acc = 0f32;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let i = (sy * w + sx) * 3;
                    acc += luma(nebula[i], nebula[i + 1], nebula[i + 2]);
                }
            }
            *v = acc / ((sy1 - sy0) * (sx1 - sx0)) as f32;
        }
    });
    let blurred = gaussian(&small, mw, mh, 6.0);
    let mut sorted = blurred.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let pct = |p: f64| sorted[((sorted.len() - 1) as f64 * p).round() as usize];
    let (lo, hi) = (pct(0.05), pct(0.995));
    let span = (hi - lo).max(1e-6);
    let depth = blurred.iter().map(|&v| ((v - lo) / span).clamp(0.0, 1.0).powf(0.8)).collect();
    (depth, mw, mh)
}

/// The depth map with its slope held to at most `slope` (depth per depth-map pixel; diagonal steps
/// count √2): the lowest map under `depth` that never climbs faster (a chamfer lower envelope, two
/// passes). Where the gas's edge climbs faster than that, the remap would fold the picture over itself
/// and smear it into streaks along the pan (1.3.3 test on Windows, a dark band beside the Veil's edge,
/// gone at Depth 0). Flat sky keeps its depth; only the steepest edges get a gentler ramp.
fn limit_slope(depth: &[f32], w: usize, h: usize, slope: f32) -> Vec<f32> {
    let mut d = depth.to_vec();
    let diag = slope * std::f32::consts::SQRT_2;
    for y in 0..h {
        for x in 0..w {
            let mut v = d[y * w + x];
            if x > 0 { v = v.min(d[y * w + x - 1] + slope); }
            if y > 0 {
                v = v.min(d[(y - 1) * w + x] + slope);
                if x > 0 { v = v.min(d[(y - 1) * w + x - 1] + diag); }
                if x + 1 < w { v = v.min(d[(y - 1) * w + x + 1] + diag); }
            }
            d[y * w + x] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let mut v = d[y * w + x];
            if x + 1 < w { v = v.min(d[y * w + x + 1] + slope); }
            if y + 1 < h {
                v = v.min(d[(y + 1) * w + x] + slope);
                if x + 1 < w { v = v.min(d[(y + 1) * w + x + 1] + diag); }
                if x > 0 { v = v.min(d[(y + 1) * w + x - 1] + diag); }
            }
            d[y * w + x] = v;
        }
    }
    d
}

/// Separable Gaussian blur, edges mirrored.
fn gaussian(src: &[f32], w: usize, h: usize, sigma: f64) -> Vec<f32> {
    let r = (sigma * 3.0).ceil() as isize;
    let kernel: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp() as f32).collect();
    let sum: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / sum).collect();
    let mut tmp = vec![0f32; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, v) in row.iter_mut().enumerate() {
            let mut acc = 0f32;
            for (k, kv) in kernel.iter().enumerate() {
                acc += kv * src[y * w + reflect(x as isize + k as isize - r, w)];
            }
            *v = acc;
        }
    });
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, v) in row.iter_mut().enumerate() {
            let mut acc = 0f32;
            for (k, kv) in kernel.iter().enumerate() {
                acc += kv * tmp[reflect(y as isize + k as isize - r, h) * w + x];
            }
            *v = acc;
        }
    });
    out
}

/// Index `i` mirrored into 0..n (edge pixel not repeated: …2 1 0 1 2…).
fn reflect(i: isize, n: usize) -> usize {
    if n == 1 {
        return 0;
    }
    let n = n as isize;
    let period = 2 * (n - 1);
    let mut i = i.rem_euclid(period);
    if i >= n {
        i = period - i;
    }
    i as usize
}

/// A small fixed-seed generator (SplitMix64), so a re-render gives the same stars the same depths.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The stars: connected pieces (8 neighbours) of the star picture above a threshold over its
/// background, each cut out with its box and a margin (its faint halo below the threshold too), every
/// pixel to one star only, the brightest first. What no star takes stays as the residual.
fn find_stars(stars: &[f32], w: usize, h: usize) -> (Vec<Sprite>, Vec<f32>) {
    let lum: Vec<f32> = stars.par_chunks(3).map(|p| p[0].max(p[1]).max(p[2])).collect();
    // The threshold: the background's level and spread (median, MAD) plus a floor, so a faint stars
    // layer still gives its stars and noise doesn't become stars.
    let mut sample: Vec<f32> = lum.iter().step_by((lum.len() / 200_000).max(1)).copied().collect();
    sample.sort_by(|a, b| a.total_cmp(b));
    let median = sample[sample.len() / 2];
    let mut dev: Vec<f32> = sample.iter().map(|v| (v - median).abs()).collect();
    dev.sort_by(|a, b| a.total_cmp(b));
    let mad = dev[dev.len() / 2];
    let threshold = median + 6.0 * 1.4826 * mad + 0.02;

    // The pieces, in scan order (that order feeds the depths, so they never change between renders).
    let mut owner = vec![-1i32; w * h];
    struct Piece {
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        peak: f32,
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut areas: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if owner[start] >= 0 || lum[start] <= threshold {
            continue;
        }
        let id = pieces.len() as i32;
        let mut p = Piece { x0: usize::MAX, y0: usize::MAX, x1: 0, y1: 0, peak: 0.0 };
        let mut area = 0usize;
        owner[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            area += 1;
            let (x, y) = (i % w, i / w);
            p.x0 = p.x0.min(x);
            p.y0 = p.y0.min(y);
            p.x1 = p.x1.max(x + 1);
            p.y1 = p.y1.max(y + 1);
            p.peak = p.peak.max(lum[i]);
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if owner[j] < 0 && lum[j] > threshold {
                        owner[j] = id;
                        stack.push(j);
                    }
                }
            }
        }
        pieces.push(p);
        areas.push(area);
    }
    // Only star-shaped pieces become stars: round enough (fills at least 35% of its box, box no more
    // than 2.5 times as long one way as the other). Anything else (gas detail left in the star
    // layer, a trail) stays in the residual and moves with the gas, never torn off at its own depth.
    let is_star: Vec<bool> = pieces
        .iter()
        .zip(&areas)
        .map(|(p, &a)| {
            let (bw, bh) = ((p.x1 - p.x0) as f64, (p.y1 - p.y0) as f64);
            a as f64 >= 0.35 * bw * bh && bw.max(bh) <= 2.5 * bw.min(bh).max(1.0)
        })
        .collect();
    for o in owner.iter_mut() {
        if *o >= 0 && !is_star[*o as usize] {
            *o = -2;
        }
    }

    // The margins, brightest star first: a box half its size again round it (3 to 48 px), the
    // pixels below the threshold no other star has taken.
    let mut order: Vec<usize> = (0..pieces.len()).filter(|&i| is_star[i]).collect();
    order.sort_by(|&a, &b| pieces[b].peak.total_cmp(&pieces[a].peak).then(a.cmp(&b)));
    let mut boxes = vec![(0usize, 0usize, 0usize, 0usize); pieces.len()];
    for &id in &order {
        let p = &pieces[id];
        let pad = ((p.x1 - p.x0).max(p.y1 - p.y0) / 2).clamp(3, 48);
        let (x0, y0) = (p.x0.saturating_sub(pad), p.y0.saturating_sub(pad));
        let (x1, y1) = ((p.x1 + pad).min(w), (p.y1 + pad).min(h));
        boxes[id] = (x0, y0, x1, y1);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * w + x;
                if owner[i] == -1 {
                    owner[i] = id as i32;
                }
            }
        }
    }

    let mut rng = Rng(11);
    let mut sprites: Vec<Sprite> = pieces
        .iter()
        .enumerate()
        .filter(|&(id, _)| is_star[id])
        .map(|(id, p)| {
            let (x0, y0, x1, y1) = boxes[id];
            let (sw, sh) = (x1 - x0, y1 - y0);
            let mut rgb = vec![0f32; sw * sh * 3];
            for y in 0..sh {
                for x in 0..sw {
                    let i = (y0 + y) * w + x0 + x;
                    if owner[i] == id as i32 {
                        rgb[(y * sw + x) * 3..(y * sw + x) * 3 + 3].copy_from_slice(&stars[i * 3..i * 3 + 3]);
                    }
                }
            }
            // Brighter stars more likely near (the handover's rule, 0.2–2.8).
            let b = p.peak.clamp(0.0, 1.0) as f64;
            let ns = 0.2 + 2.6 * rng.next().powf(2.2 - 1.8 * b);
            Sprite { x0, y0, w: sw, h: sh, cx: (p.x0 + p.x1) as f64 / 2.0, cy: (p.y0 + p.y1) as f64 / 2.0, ns, rgb }
        })
        .collect();
    // Far to near: the order they're drawn in.
    sprites.sort_by(|a, b| a.ns.total_cmp(&b.ns));

    // What no star took (below the threshold away from stars, and the pieces that aren't stars).
    let residual: Vec<f32> = stars.par_chunks(3).zip(owner.par_iter()).flat_map_iter(|(p, &o)| if o < 0 { [p[0], p[1], p[2]] } else { [0.0; 3] }).collect();
    (sprites, residual)
}

// ---------------------------------------------------------------------------------------------
// The camera
// ---------------------------------------------------------------------------------------------

/// One frame's camera: centre (source px), scale (output px per source px), dolly, parallax offset.
#[derive(Clone, Copy, Debug)]
struct View {
    cx: f64,
    cy: f64,
    s: f64,
    dolly: f64,
    offx: f64,
    offy: f64,
    /// The stars' size scale before their own depth: grows more slowly than the gas.
    star_s: f64,
    /// Depth: scales every depth (the gas's 0..1 and the stars' 0.2..2.8), so the parallax and the
    /// dolly's difference between near and far both follow it; 0 is a flat pan and zoom.
    depth: f64,
}

/// The path over the whole clip for one output size.
pub struct Plan {
    w: usize,
    h: usize,
    sw: f64,
    sh: f64,
    s0: f64,
    zbase: f64,
    k: f64,
    depth: f64,
    push: f64,
    zoom_out: bool,
    /// Along which axis the camera pans (0 = left to right, 1 = top to bottom).
    axis: usize,
    mid: [f64; 2],
    /// Half the pan, along `axis`.
    half_pan: f64,
    margin: [f64; 2],
    focus: Option<Focus>,
    landscape: bool,
}

/// The focus point's keyframes (monotone cubic, so nothing overshoots): x, y, zoom.
struct Focus {
    px: Pchip,
    py: Pchip,
    pz: Pchip,
}

/// Fractions of the clip the focus keyframes sit at (the handover's 0, 20, 34, 50, 68, 82, 100 %).
const FOCUS_T: [f64; 7] = [0.0, 0.2, 0.34, 0.5, 0.68, 0.82, 1.0];
/// The zoom at those keyframes, at Push in 1: up to 1.85 over the target, then on in slowly to 2,
/// never back out (Chris, 16 Dec: the camera only ever moves in; the handover's 1.6 → 1.15 → 1 dropped).
const FOCUS_Z: [f64; 7] = [1.0, 1.1, 1.55, 1.85, 1.9, 1.95, 2.0];
/// With "Zoom back out" the zoom over the target, at Push in 1: one slow, even swell over the whole clip,
/// less far in than without it (Chris, 28 Dec: the first one, to 1.85 along those keyframes, was too aggressive).
const OUT_ZOOM: f64 = 1.6;

fn ease(t: f64) -> f64 {
    0.5 - 0.5 * (std::f64::consts::PI * t.clamp(0.0, 1.0)).cos()
}

impl Plan {
    pub fn new(out: Output, opts: &Options, sw: usize, sh: usize) -> Plan {
        let (w, h) = out.size(opts.uhd);
        let (swf, shf) = (sw as f64, sh as f64);
        let depth = opts.depth();
        let push = opts.push();
        let k = PARALLAX * depth;
        // A small margin each side that the view never reaches (with the parallax on top, below).
        let margin = [(swf * 0.01).max(2.0), (shf * 0.01).max(2.0)];
        // Fill the frame, a little over, and never so small that the view reaches the margins.
        let fill = (w as f64 / swf).max(h as f64 / shf) * 1.02;
        let inside = (w as f64 / (swf - 2.0 * margin[0]).max(1.0)).max(h as f64 / (shf - 2.0 * margin[1]).max(1.0));
        let s0 = fill.max(inside);
        let mid = [swf / 2.0, shf / 2.0];
        // Landscape's window is nearly the whole picture: start zoomed in a little, so there's
        // something to pan across (the handover's ~1.15).
        let room = |z: f64, a: usize| -> f64 {
            let half = [w as f64 / 2.0 / (s0 * z), h as f64 / 2.0 / (s0 * z)][a];
            let size = [swf, shf][a];
            ((size / 2.0 - half - margin[a]) / (1.0 + k)).max(0.0)
        };
        let zbase = if out == Output::Landscape { 1.15 } else { 1.0 };
        // Pan left to right (the handover; Chris, 16 Dec: a 3:2 picture in a landscape video panned
        // downwards, having a little more room that way). Only a picture with almost no room across
        // (a tall stack in a landscape video) pans top to bottom instead.
        let axis = if room(zbase, 0) >= 0.25 * room(zbase, 1) { 0 } else { 1 };
        let half_pan = room(zbase, axis);
        let mut plan = Plan { w, h, sw: swf, sh: shf, s0, zbase, k, depth, push, zoom_out: opts.zoom_out, axis, mid, half_pan, margin, focus: None, landscape: out == Output::Landscape };
        if let Some([fx, fy]) = opts.focus {
            plan.focus = Some(plan.focus_keys([fx.clamp(0.0, 1.0) * swf, fy.clamp(0.0, 1.0) * shf]));
        }
        plan
    }

    fn zoom_of(&self, z: f64) -> f64 {
        self.zbase * (1.0 + self.push * (z - 1.0))
    }

    fn focus_keys(&self, target: [f64; 2]) -> Focus {
        let a = self.axis;
        let b = 1 - a;
        let start = self.mid[a] - self.half_pan;
        let end = self.mid[a] + self.half_pan;
        // On the pan axis: start → approach → the target → past it → the end. Kept between start and
        // end so the camera never turns back.
        // Zooming back out, some of the pan (30%) is always kept for after the target, and before it: a
        // point near the edge is passed a little off centre instead of the camera stopping there.
        let keep = if self.zoom_out { 0.3 * (end - start) } else { 0.0 };
        let t = target[a].clamp(start + keep, end - keep);
        let along = [start, start + 0.55 * (t - start), start + 0.85 * (t - start), t, t + 0.16 * (end - t), t + 0.56 * (end - t), end];
        // Across: eases towards the target and back; a landscape video panning left to right stays
        // centred top to bottom (Chris, 16 Dec), the zoom passing over the target's column.
        let weights = match (self.landscape && a == 0, self.zoom_out) {
            (true, _) => [0.0; 7],
            (_, false) => [0.0, 0.1, 0.55, 1.0, 0.85, 0.25, 0.0],
            // Zooming out there is less room to be off centre: back with the zoom.
            (_, true) => [0.0, 0.1, 0.55, 1.0, 0.5, 0.1, 0.0],
        };
        let across: Vec<f64> = weights.iter().map(|wt| self.mid[b] + wt * (target[b] - self.mid[b])).collect();
        let zooms: Vec<f64> = FOCUS_Z.iter().map(|&z| self.zoom_of(z)).collect();
        let (xs, ys) = if a == 0 { (along.to_vec(), across) } else { (across, along.to_vec()) };
        Focus { px: Pchip::new(&FOCUS_T, &xs), py: Pchip::new(&FOCUS_T, &ys), pz: Pchip::new(&FOCUS_T, &zooms) }
    }

    /// The camera at `t` (0..1 over the fly-through).
    fn view(&self, t: f64) -> View {
        let t = t.clamp(0.0, 1.0);
        // How far in the camera is: all the way at the end, or half way through and back.
        let there_and_back = 0.5 - 0.5 * (std::f64::consts::TAU * t).cos();
        let (mut c, z) = match &self.focus {
            Some(f) => {
                let z = if self.zoom_out { self.zoom_of(1.0 + (OUT_ZOOM - 1.0) * there_and_back) } else { f.pz.at(t) };
                ([f.px.at(t), f.py.at(t)], z)
            }
            None => {
                let mut c = self.mid;
                c[self.axis] = self.mid[self.axis] + self.half_pan * (2.0 * ease(t) - 1.0);
                (c, self.zoom_of(1.0 + 0.25 * if self.zoom_out { there_and_back } else { ease(t) }))
            }
        };
        let s = self.s0 * z;
        // Keep the view and the parallax inside the picture: |c - mid| (1 + K) ≤ size/2 - half - margin.
        for a in 0..2 {
            let half = [self.w as f64 / 2.0 / s, self.h as f64 / 2.0 / s][a];
            let size = [self.sw, self.sh][a];
            let lim = ((size / 2.0 - half - self.margin[a]) / (1.0 + self.k)).max(0.0);
            c[a] = c[a].clamp(self.mid[a] - lim, self.mid[a] + lim);
        }
        View {
            cx: c[0],
            cy: c[1],
            s,
            dolly: DOLLY * if self.zoom_out { there_and_back } else { t } * self.push,
            offx: PARALLAX * (c[0] - self.mid[0]),
            offy: PARALLAX * (c[1] - self.mid[1]),
            star_s: self.s0 * self.zbase * (z / self.zbase).max(1e-6).powf(0.45),
            depth: self.depth,
        }
    }

    /// The steepest the gas's depth (0..1) may climb per source pixel over this clip without the remap
    /// folding (`render_frame`): a source point moves by u·n with |u| ≤ |parallax offset| + the view's
    /// half-diagonal × dolly (times Depth), against a scale of at least 1 / (1 + dolly × Depth), so it
    /// folds once |u|·|∇n| reaches that scale. Half of it, for bilinear sampling and margin. None at
    /// Depth 0 (no parallax, nothing to fold).
    fn depth_slope(&self) -> Option<f64> {
        if self.depth <= 0.0 {
            return None;
        }
        (0..=200).map(|i| {
            let v = self.view(i as f64 / 200.0);
            let half_diag = (self.w as f64).hypot(self.h as f64) / 2.0 / v.s;
            let reach = (v.offx.hypot(v.offy) + half_diag * v.dolly) * v.depth;
            let scale = 1.0 / (1.0 + v.dolly * v.depth);
            if reach > 0.0 { 0.5 * scale / reach } else { f64::INFINITY }
        }).reduce(f64::min)
    }

    /// The gas's depth map for this clip: the source's, its slope limited so nothing folds.
    fn depth_for<'a>(&self, src: &'a Source) -> std::borrow::Cow<'a, [f32]> {
        match self.depth_slope() {
            Some(s) if s.is_finite() => {
                // Per depth-map pixel: a depth-map pixel spans sw / depth_w source pixels.
                let per_px = (s * src.width as f64 / src.depth_w as f64) as f32;
                std::borrow::Cow::Owned(limit_slope(&src.depth, src.depth_w, src.depth_h, per_px))
            }
            _ => std::borrow::Cow::Borrowed(&src.depth),
        }
    }

    /// The most magnification over the clip (output px per source px, the nearest gas at the end).
    pub fn max_magnification(&self) -> f64 {
        (0..=100).map(|i| {
            let v = self.view(i as f64 / 100.0);
            v.s * (1.0 + v.dolly * v.depth)
        }).fold(0.0, f64::max)
    }
}

/// Monotone cubic interpolation (Fritsch–Carlson): through the points, never past them.
struct Pchip {
    x: Vec<f64>,
    y: Vec<f64>,
    d: Vec<f64>,
}

impl Pchip {
    fn new(x: &[f64], y: &[f64]) -> Pchip {
        let n = x.len();
        let hk: Vec<f64> = (0..n - 1).map(|i| x[i + 1] - x[i]).collect();
        let dk: Vec<f64> = (0..n - 1).map(|i| (y[i + 1] - y[i]) / hk[i]).collect();
        let mut d = vec![0f64; n];
        for i in 1..n - 1 {
            if dk[i - 1] * dk[i] > 0.0 {
                let w1 = 2.0 * hk[i] + hk[i - 1];
                let w2 = hk[i] + 2.0 * hk[i - 1];
                d[i] = (w1 + w2) / (w1 / dk[i - 1] + w2 / dk[i]);
            }
        }
        // Ends: the three-point formula, kept monotone.
        let end = |h0: f64, h1: f64, m0: f64, m1: f64| -> f64 {
            let e = ((2.0 * h0 + h1) * m0 - h0 * m1) / (h0 + h1);
            if e.signum() != m0.signum() {
                0.0
            } else if m0.signum() != m1.signum() && e.abs() > 3.0 * m0.abs() {
                3.0 * m0
            } else {
                e
            }
        };
        if n > 2 {
            d[0] = end(hk[0], hk[1], dk[0], dk[1]);
            d[n - 1] = end(hk[n - 2], hk[n - 3], dk[n - 2], dk[n - 3]);
        } else {
            d[0] = dk[0];
            d[n - 1] = dk[0];
        }
        Pchip { x: x.to_vec(), y: y.to_vec(), d }
    }

    fn at(&self, t: f64) -> f64 {
        let n = self.x.len();
        let t = t.clamp(self.x[0], self.x[n - 1]);
        let i = (0..n - 1).find(|&i| t <= self.x[i + 1]).unwrap_or(n - 2);
        let h = self.x[i + 1] - self.x[i];
        let s = (t - self.x[i]) / h;
        let (s2, s3) = (s * s, s * s * s);
        (2.0 * s3 - 3.0 * s2 + 1.0) * self.y[i] + (s3 - 2.0 * s2 + s) * h * self.d[i] + (-2.0 * s3 + 3.0 * s2) * self.y[i + 1] + (s3 - s2) * h * self.d[i + 1]
    }
}

// ---------------------------------------------------------------------------------------------
// One frame
// ---------------------------------------------------------------------------------------------

/// Catmull-Rom weights for a fractional offset.
#[inline]
fn cubic_weights(f: f32) -> [f32; 4] {
    let f2 = f * f;
    let f3 = f2 * f;
    [
        -0.5 * f3 + f2 - 0.5 * f,
        1.5 * f3 - 2.5 * f2 + 1.0,
        -1.5 * f3 + 2.0 * f2 + 0.5 * f,
        0.5 * f3 - 0.5 * f2,
    ]
}

/// RGB at continuous source position (x, y) (pixel centres at i + 0.5), cubic, edges mirrored.
#[inline]
fn sample_cubic(img: &[f32], w: usize, h: usize, x: f64, y: f64) -> [f32; 3] {
    let fx = x - 0.5;
    let fy = y - 0.5;
    let ix = fx.floor();
    let iy = fy.floor();
    let wx = cubic_weights((fx - ix) as f32);
    let wy = cubic_weights((fy - iy) as f32);
    let (ix, iy) = (ix as isize, iy as isize);
    let mut acc = [0f32; 3];
    for (j, wyj) in wy.iter().enumerate() {
        let row = reflect(iy + j as isize - 1, h) * w;
        let mut r = [0f32; 3];
        for (i, wxi) in wx.iter().enumerate() {
            let p = (row + reflect(ix + i as isize - 1, w)) * 3;
            r[0] += wxi * img[p];
            r[1] += wxi * img[p + 1];
            r[2] += wxi * img[p + 2];
        }
        acc[0] += wyj * r[0];
        acc[1] += wyj * r[1];
        acc[2] += wyj * r[2];
    }
    [acc[0].clamp(0.0, 1.0), acc[1].clamp(0.0, 1.0), acc[2].clamp(0.0, 1.0)]
}

/// RGB at (x, y), bilinear, edges mirrored.
#[inline]
fn sample_linear(img: &[f32], w: usize, h: usize, x: f64, y: f64) -> [f32; 3] {
    let fx = x - 0.5;
    let fy = y - 0.5;
    let ix = fx.floor();
    let iy = fy.floor();
    let (ax, ay) = ((fx - ix) as f32, (fy - iy) as f32);
    let (ix, iy) = (ix as isize, iy as isize);
    let (x0, x1) = (reflect(ix, w), reflect(ix + 1, w));
    let (y0, y1) = (reflect(iy, h), reflect(iy + 1, h));
    let mut out = [0f32; 3];
    for c in 0..3 {
        let a = img[(y0 * w + x0) * 3 + c] * (1.0 - ax) + img[(y0 * w + x1) * 3 + c] * ax;
        let b = img[(y1 * w + x0) * 3 + c] * (1.0 - ax) + img[(y1 * w + x1) * 3 + c] * ax;
        out[c] = a * (1.0 - ay) + b * ay;
    }
    out
}

/// One channel, bilinear (the depth map).
#[inline]
fn sample_one(img: &[f32], w: usize, h: usize, x: f64, y: f64) -> f32 {
    let fx = x - 0.5;
    let fy = y - 0.5;
    let ix = fx.floor();
    let iy = fy.floor();
    let (ax, ay) = ((fx - ix) as f32, (fy - iy) as f32);
    let (ix, iy) = (ix as isize, iy as isize);
    let (x0, x1) = (reflect(ix, w), reflect(ix + 1, w));
    let (y0, y1) = (reflect(iy, h), reflect(iy + 1, h));
    let a = img[y0 * w + x0] * (1.0 - ax) + img[y0 * w + x1] * ax;
    let b = img[y1 * w + x0] * (1.0 - ax) + img[y1 * w + x1] * ax;
    a * (1.0 - ay) + b * ay
}

/// The frame at `view`, `w` × `h`, RGB 0..1. `depth`: the gas's depth map for this clip
/// (`Plan::depth_for`, the size of `src.depth`).
fn render_frame(src: &Source, depth: &[f32], view: &View, w: usize, h: usize) -> Vec<f32> {
    let (sw, sh) = (src.width, src.height);
    let dscale_x = src.depth_w as f64 / sw as f64;
    let dscale_y = src.depth_h as f64 / sh as f64;
    let mut neb = vec![0f32; w * h * 3];
    let mut star = vec![0f32; w * h * 3];
    // The gas, by inverse mapping: where each output pixel looks in the source, nearer gas magnified
    // more by the dolly and shifted more by the parallax.
    neb.par_chunks_mut(w * 3).zip(star.par_chunks_mut(w * 3)).enumerate().for_each(|(oy, (nrow, srow))| {
        let dy = oy as f64 + 0.5 - h as f64 / 2.0;
        for ox in 0..w {
            let dx = ox as f64 + 0.5 - w as f64 / 2.0;
            let x0 = view.cx + dx / view.s;
            let y0 = view.cy + dy / view.s;
            let n = sample_one(depth, src.depth_w, src.depth_h, x0 * dscale_x, y0 * dscale_y) as f64 * view.depth;
            let f = view.s * (1.0 + view.dolly * n);
            let x = view.cx + dx / f + view.offx * n;
            let y = view.cy + dy / f + view.offy * n;
            let p = sample_cubic(&src.nebula, sw, sh, x, y);
            nrow[ox * 3..ox * 3 + 3].copy_from_slice(&p);
            let r = sample_linear(&src.residual, sw, sh, x, y);
            srow[ox * 3..ox * 3 + 3].copy_from_slice(&r);
        }
    });
    // The stars, placed forward, far to near, each at its own depth; screened onto each other.
    for sp in &src.sprites {
        let ns = sp.ns * view.depth;
        let fs = view.s * (1.0 + view.dolly * ns);
        let sx = w as f64 / 2.0 + fs * (sp.cx - view.cx - view.offx * ns);
        let sy = h as f64 / 2.0 + fs * (sp.cy - view.cy - view.offy * ns);
        let sc = view.star_s * (1.0 + 0.35 * view.dolly * ns + 0.08 * ns).powf(0.8);
        let (hw, hh) = (sp.w as f64 / 2.0, sp.h as f64 / 2.0);
        let (rw, rh) = (hw * sc + 2.0, hh * sc + 2.0);
        let (x0, y0) = ((sx - rw).floor() as isize, (sy - rh).floor() as isize);
        let (x1, y1) = ((sx + rw).ceil() as isize, (sy + rh).ceil() as isize);
        if x1 <= 0 || y1 <= 0 || x0 >= w as isize || y0 >= h as isize {
            continue;
        }
        for oy in y0.max(0)..y1.min(h as isize) {
            // Sprite coordinates (continuous, pixel j spanning j..j+1) of this output pixel's centre.
            let v = (oy as f64 + 0.5 - sy) / sc + hh - 0.5;
            let vy = v.floor();
            let ay = (v - vy) as f32;
            let vy = vy as isize;
            for ox in x0.max(0)..x1.min(w as isize) {
                let u = (ox as f64 + 0.5 - sx) / sc + hw - 0.5;
                let ux = u.floor();
                let ax = (u - ux) as f32;
                let ux = ux as isize;
                let px = |xx: isize, yy: isize, c: usize| -> f32 {
                    if xx < 0 || yy < 0 || xx >= sp.w as isize || yy >= sp.h as isize {
                        0.0
                    } else {
                        sp.rgb[(yy as usize * sp.w + xx as usize) * 3 + c]
                    }
                };
                let o = (oy as usize * w + ox as usize) * 3;
                for c in 0..3 {
                    let a = px(ux, vy, c) * (1.0 - ax) + px(ux + 1, vy, c) * ax;
                    let b = px(ux, vy + 1, c) * (1.0 - ax) + px(ux + 1, vy + 1, c) * ax;
                    let val = a * (1.0 - ay) + b * ay;
                    if val > 0.0 {
                        star[o + c] = 1.0 - (1.0 - star[o + c]) * (1.0 - val.min(1.0));
                    }
                }
            }
        }
    }
    // The Stars layer's blend, as in Edit.
    neb.par_iter_mut().zip(star.par_iter()).for_each(|(b, &t)| *b = blend_one(*b, t, &src.blend));
    neb
}

/// RGB 0..1 to 8-bit, with a light fixed dither (by pixel and frame, so a re-render is identical)
/// that keeps smooth gas from banding at 8 bits.
fn to_rgb8(px: &[f32], frame: u64) -> Vec<u8> {
    let mut out = vec![0u8; px.len()];
    out.par_iter_mut().zip(px.par_iter()).enumerate().for_each(|(i, (o, &v))| {
        let mut z = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ frame.wrapping_mul(0xD1B5_4A32_D192_ED03);
        z = (z ^ (z >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z ^= z >> 32;
        let a = (z & 0xFFFF) as f32 / 65535.0;
        let b = ((z >> 16) & 0xFFFF) as f32 / 65535.0;
        let d = a + b - 1.0; // triangular, −1..1 levels
        *o = (v.clamp(0.0, 1.0) * 255.0 + d * 0.5 + 0.5).floor().clamp(0.0, 255.0) as u8;
    });
    out
}

fn jpeg_data_url(rgb: &[u8], w: usize, h: usize) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 88)
        .encode(rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(&bytes)))
}

// ---------------------------------------------------------------------------------------------
// The "Original" reveal
// ---------------------------------------------------------------------------------------------

/// Where the still goes in the reveal's frame: its box (x, y, w, h in output px), whether it's turned
/// 90° clockwise (a landscape picture in a portrait video), and the label band (y, h).
struct RevealLayout {
    bx: f64,
    by: f64,
    bw: f64,
    bh: f64,
    rotated: bool,
    band_y: f64,
    band_h: f64,
}

fn reveal_layout(w: usize, h: usize, sw: usize, sh: usize, portrait: bool) -> RevealLayout {
    let rotated = portrait && sw > sh;
    let (rw, rh) = if rotated { (sh as f64, sw as f64) } else { (sw as f64, sh as f64) };
    let (wf, hf) = (w as f64, h as f64);
    let top = if portrait { (hf * 0.02).round() } else { 0.0 };
    let band_min = (hf * if portrait { 0.07 } else { 0.09 }).round();
    let scale = (wf / rw).min((hf - top - band_min) / rh);
    let (bw, bh) = (rw * scale, rh * scale);
    let bx = (wf - bw) / 2.0;
    // Portrait: under the thin top bar; landscape: centred above the band.
    let by = if portrait { top } else { ((hf - band_min - bh) / 2.0).max(0.0) };
    let band_y = by + bh;
    RevealLayout { bx, by, bw, bh, rotated, band_y, band_h: hf - band_y }
}

/// The reveal frame at `u` (0..1 of the reveal): Edit's picture, a slow 1.0 → 1.10 zoom, the label.
fn render_reveal(src: &Source, lay: &RevealLayout, label: Option<&image::RgbaImage>, w: usize, h: usize, u: f64) -> Vec<f32> {
    let zoom = 1.0 + 0.10 * ease(u);
    let (sw, sh) = (src.width as f64, src.height as f64);
    let mut out = vec![0f32; w * h * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(oy, row)| {
        let y = oy as f64 + 0.5;
        if y < lay.by || y >= lay.by + lay.bh {
            return;
        }
        for ox in 0..w {
            let x = ox as f64 + 0.5;
            if x < lay.bx || x >= lay.bx + lay.bw {
                continue;
            }
            // Box coordinates 0..1, zoomed about the centre.
            let bu = 0.5 + ((x - lay.bx) / lay.bw - 0.5) / zoom;
            let bv = 0.5 + ((y - lay.by) / lay.bh - 0.5) / zoom;
            // Turned 90° clockwise: the box's top-left shows the picture's bottom-left.
            let (px, py) = if lay.rotated { (bv * sw, (1.0 - bu) * sh) } else { (bu * sw, bv * sh) };
            let p = sample_cubic(&src.still, src.width, src.height, px, py);
            row[ox * 3..ox * 3 + 3].copy_from_slice(&p);
        }
    });
    if let Some(label) = label {
        // The label, centred in the band, about 40% of its height (never wider than 80% of the frame).
        let target_h = (lay.band_h * 0.4).max(1.0);
        let k = (target_h / label.height() as f64).min(w as f64 * 0.8 / label.width() as f64);
        let (lw, lh) = (label.width() as f64 * k, label.height() as f64 * k);
        let (lx, ly) = ((w as f64 - lw) / 2.0, lay.band_y + (lay.band_h - lh) / 2.0);
        for oy in ly.floor().max(0.0) as usize..((ly + lh).ceil() as usize).min(h) {
            for ox in lx.floor().max(0.0) as usize..((lx + lw).ceil() as usize).min(w) {
                let u = ((ox as f64 + 0.5 - lx) / k).floor();
                let v = ((oy as f64 + 0.5 - ly) / k).floor();
                if u < 0.0 || v < 0.0 || u >= label.width() as f64 || v >= label.height() as f64 {
                    continue;
                }
                // Box filter over the label pixels this output pixel covers (the label is larger).
                let (u0, v0) = (u as u32, v as u32);
                let (u1, v1) = (((ox as f64 + 1.0 - lx) / k).ceil().min(label.width() as f64) as u32, ((oy as f64 + 1.0 - ly) / k).ceil().min(label.height() as f64) as u32);
                let mut acc = [0f32; 4];
                let mut n = 0f32;
                for vv in v0..v1.max(v0 + 1).min(label.height()) {
                    for uu in u0..u1.max(u0 + 1).min(label.width()) {
                        let p = label.get_pixel(uu, vv);
                        let a = p[3] as f32 / 255.0;
                        acc[0] += p[0] as f32 / 255.0 * a;
                        acc[1] += p[1] as f32 / 255.0 * a;
                        acc[2] += p[2] as f32 / 255.0 * a;
                        acc[3] += a;
                        n += 1.0;
                    }
                }
                let o = (oy * w + ox) * 3;
                let a = acc[3] / n;
                for c in 0..3 {
                    out[o + c] = out[o + c] * (1.0 - a) + acc[c] / n;
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// ffmpeg
// ---------------------------------------------------------------------------------------------

/// Where ffmpeg is: `RAPIDONE_FFMPEG`, `rapidone-ffmpeg` next to RapidOne (bundled), the source tree's
/// `binaries/rapidone-ffmpeg-<target>` (development, scripts/build-ffmpeg.sh), or ffmpeg on the PATH.
/// None when there is none.
pub fn ffmpeg_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("RAPIDONE_FFMPEG") {
        return Some(p.into());
    }
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    // Bundled (tauri.release.conf.json externalBin): its own name, so it never clashes with a system ffmpeg.
    let bundled = if cfg!(windows) { "rapidone-ffmpeg.exe" } else { "rapidone-ffmpeg" };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(bundled);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // Development: what scripts/build-ffmpeg.sh made for this machine, else the system's. Not in a release:
    // there the build machine's source tree would make a missing bundled copy look fine (1.3.3 check).
    #[cfg(debug_assertions)]
    {
        let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        if let Ok(list) = std::fs::read_dir(&dev) {
            if let Some(p) = list.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("rapidone-ffmpeg-"))) {
                return Some(p);
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

fn command(bin: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// An ffmpeg encoding raw RGB frames into an H.264 MP4 (30 fps, yuv420p, BT.709, fast start, no audio).
pub(crate) struct Encoder {
    child: std::process::Child,
}

impl Encoder {
    pub(crate) fn start(bin: &Path, w: usize, h: usize, crf: u32, out: &Path) -> Result<Encoder, String> {
        Encoder::start_at(bin, w, h, crf, FPS, out)
    }

    /// As `start`, at `fps` frames a second (timelapse Render's choice; the fly-through is always 30).
    pub(crate) fn start_at(bin: &Path, w: usize, h: usize, crf: u32, fps: u32, out: &Path) -> Result<Encoder, String> {
        let child = command(bin)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s"])
            .arg(format!("{w}x{h}"))
            .args(["-r", &fps.to_string()])
            // The frames are the edit's sRGB pixels (Rec.709's primaries): tagged on the way in too, or
            // FFmpeg 8 (the bundled one) writes primaries and transfer as "unspecified", the output
            // options alone not reaching the encoder (checked in the H.264 headers, 16 Dec).
            .args(["-color_primaries", "bt709", "-color_trc", "bt709"])
            // "medium", not "veryfast": veryfast files smeared in mpv's Vulkan decoder (382 of 600 frames
            // in a test on the Linux PC, 16 Dec); medium gave none in 3 tests, about the same size and
            // quality, encoding about twice as slow (still seconds). Fly-through and timelapse Render both.
            .args(["-i", "-", "-an", "-c:v", "libx264", "-preset", "medium", "-crf"])
            .arg(crf.to_string())
            // RGB to video YUV with the HD matrix, and say so in the file, so phones show the colours right.
            .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-pix_fmt", "yuv420p"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"])
            .args(["-movflags", "+faststart"])
            .arg(out)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("Couldn't start ffmpeg: {e}"))?;
        Ok(Encoder { child })
    }

    /// One frame. Should ffmpeg have stopped, its own message is the error (it says why).
    pub(crate) fn frame(mut self, rgb: &[u8]) -> Result<Self, String> {
        let ok = self.child.stdin.as_mut().is_some_and(|i| i.write_all(rgb).is_ok());
        if ok {
            return Ok(self);
        }
        match self.finish() {
            Err(e) => Err(e),
            Ok(()) => Err("ffmpeg stopped taking frames".into()),
        }
    }

    pub(crate) fn finish(mut self) -> Result<(), String> {
        drop(self.child.stdin.take());
        let out = self.child.wait_with_output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
        }
    }

    pub(crate) fn kill(mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Joins the segments into `out` without encoding again (the concat demuxer, `-c copy`).
fn concat(bin: &Path, parts: &[PathBuf], list: &Path, out: &Path) -> Result<(), String> {
    let mut text = String::new();
    for p in parts {
        // The list's quoting: single quotes, a quote inside as '\''.
        text.push_str(&format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''")));
    }
    std::fs::write(list, text).map_err(|e| e.to_string())?;
    let res = command(bin)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(list)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(out)
        .output()
        .map_err(|e| format!("Couldn't start ffmpeg: {e}"))?;
    if res.status.success() {
        Ok(())
    } else {
        Err(format!("ffmpeg couldn't join the parts: {}", String::from_utf8_lossy(&res.stderr).trim()))
    }
}

// ---------------------------------------------------------------------------------------------
// Rendering a video
// ---------------------------------------------------------------------------------------------

/// Set by Cancel; checked between frames.
static CANCEL: AtomicBool = AtomicBool::new(false);

/// The file next to the TIFF: `<name>_<style>_<output>.mp4` (style: flythrough, cube or all3), never over an earlier one (`-2`, `-3`…).
fn out_path(tif: &Path, out: Output, style: &str) -> PathBuf {
    let dir = tif.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = tif.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "astro".into());
    let mut p = dir.join(format!("{stem}_{style}_{}.mp4", out.name()));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem}_{style}_{}-{n}.mp4", out.name()));
        n += 1;
    }
    p
}

/// Removes these files when dropped (a stopped or failed render leaves nothing that plays).
struct Cleanup(Vec<PathBuf>);
impl Drop for Cleanup {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Renders one output: the fly-through or the Cube effect (or one after the other), then the reveal if
/// asked, joined; `progress(fraction, building the cloud)`.
/// Written under temporary names in the same folder and renamed only when ffmpeg finished well.
pub fn render_video(
    src: &Source,
    out_kind: Output,
    opts: &Options,
    label: Option<&image::RgbaImage>,
    tif: &Path,
    target: Option<&Path>,
    progress: &dyn Fn(f64, bool),
) -> Result<PathBuf, String> {
    let bin = ffmpeg_bin().ok_or("ffmpeg wasn't found, so the video can't be made.")?;
    let (w, h) = out_kind.size(opts.uhd);
    // Where the save dialog said (it asked about replacing a file already there), else next to the TIFF
    // with -2, -3 ... rather than over an earlier one.
    let out = match target {
        Some(t) if t.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) => t.to_path_buf(),
        Some(t) => t.with_extension("mp4"),
        None => out_path(tif, out_kind, if opts.cube.is_some() { "cube" } else if opts.then_cube.is_some() { "all3" } else { "flythrough" }),
    };
    let dir = out.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = out.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = |part: &str| dir.join(format!(".{stem}.{part}.rapidone-tmp.mp4"));
    let parts = opts.parts();
    // One file per part: "fly" and, after it in the same video, "cube".
    let part_paths: Vec<PathBuf> = ["fly", "cube"].iter().take(parts.len()).map(|p| tmp(p)).collect();
    let reveal_path = tmp("reveal");
    let joined = tmp("joined");
    let list = dir.join(format!(".{stem}.rapidone-tmp.txt"));
    let _cleanup = Cleanup(part_paths.iter().cloned().chain([reveal_path.clone(), joined.clone(), list.clone()]).collect());

    let part_frames: Vec<usize> = parts.iter().map(|p| (p.duration() * FPS as f64).round().max(2.0) as usize).collect();
    let frames: usize = part_frames.iter().sum();
    let reveal_frames = if opts.reveal { (REVEAL_SECONDS * FPS as f64).round() as usize } else { 0 };
    let total = (frames + reveal_frames) as f64;
    let fade = (REVEAL_FADE_SECONDS * FPS as f64).round() as usize;
    // The crossfade into a part from the last frame of the one before it, inside the new part.
    let fade_from = |last: &[f32], px: &mut [f32], i: usize| {
        if i < fade && !last.is_empty() {
            let a = (i + 1) as f32 / (fade + 1) as f32;
            px.par_iter_mut().zip(last.par_iter()).for_each(|(p, &l)| *p = l * (1.0 - a) + *p * a);
        }
    };

    let mut last = Vec::new();
    let mut done = 0;
    for ((part, path), &count) in parts.iter().zip(&part_paths).zip(&part_frames) {
        // The frame at a moment (0..1) of this part: the fly-through's, or the Cube effect's.
        let frame_at: Box<dyn Fn(f64) -> Vec<f32>> = match &part.cube {
            None => {
                let plan = Plan::new(out_kind, part, src.width, src.height);
                let depth = plan.depth_for(src);
                Box::new(move |t| render_frame(src, &depth, &plan.view(t), w, h))
            }
            Some(look) => {
                progress(done as f64 / total, true);
                let maps = src.cube_maps();
                let shot = cube::Shot::new(out_kind, part.uhd, part.depth(), look, maps);
                let mut sys = sysinfo::System::new();
                sys.refresh_memory();
                // At most a third of the memory that's free now.
                let cloud = cube::Cloud::new(maps, shot.samples(sys.available_memory() / 3, maps), &cube::cancelled).ok_or("cancelled")?;
                Box::new(move |t| shot.frame(&cloud, maps, t))
            }
        };
        // The cube's turn ends where it began: on its own, one step short of it, so the video loops.
        let loops = part.cube.is_some() && parts.len() == 1 && reveal_frames == 0;
        let last_moment = if loops { count } else { count - 1 } as f64;
        let mut enc = Encoder::start(&bin, w, h, opts.crf(), path)?;
        for i in 0..count {
            if CANCEL.load(Ordering::Relaxed) {
                enc.kill();
                return Err("cancelled".into());
            }
            let mut px = frame_at(i as f64 / last_moment);
            fade_from(&last, &mut px, i);
            enc = enc.frame(&to_rgb8(&px, (done + i) as u64))?;
            if i == count - 1 {
                last = px;
            }
            progress((done + i + 1) as f64 / total, false);
        }
        enc.finish()?;
        done += count;
    }

    let mut files = part_paths.clone();
    if reveal_frames > 0 {
        let lay = reveal_layout(w, h, src.width, src.height, out_kind == Output::Portrait);
        let mut enc = Encoder::start(&bin, w, h, opts.crf(), &reveal_path)?;
        for i in 0..reveal_frames {
            if CANCEL.load(Ordering::Relaxed) {
                enc.kill();
                return Err("cancelled".into());
            }
            let mut px = render_reveal(src, &lay, label, w, h, i as f64 / (reveal_frames - 1) as f64);
            fade_from(&last, &mut px, i);
            enc = enc.frame(&to_rgb8(&px, (frames + i) as u64))?;
            progress((frames + i + 1) as f64 / total, false);
        }
        enc.finish()?;
        files.push(reveal_path);
    }
    let finished = if files.len() > 1 {
        concat(&bin, &files, &list, &joined)?;
        joined
    } else {
        files.remove(0)
    };
    std::fs::rename(&finished, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------------------------

/// The source made last (the dialog's preview and render use it), by its key.
static PREPARED: Mutex<Option<(String, Arc<Source>)>> = Mutex::new(None);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    pub key: String,
    pub width: usize,
    pub height: usize,
    pub stars: usize,
    /// Edit's picture, small (a JPEG data URL), to click a focus point on.
    pub still: String,
}

/// Edit's picture of the layered TIFF at full size, as Export renders it; again with the Stars layer
/// hidden (the Nebula); and, when Both isn't editing the layers together, the Stars layer on its own
/// (the other layers hidden). RGB 0..1. The Both entry is renamed for the Nebula's render, so the
/// picture Edit keeps for it (by name) isn't taken for this one.
#[allow(clippy::type_complexity)]
fn render_pair(path: &str, layers: &[crate::commands::LayerRender]) -> Result<(usize, usize, Vec<f32>, Vec<f32>, Option<Vec<f32>>, String), String> {
    let full = |p: &str| crate::develop::develop_scene_export(Path::new(p), 1 << 20).map(Arc::new);
    let (pictures, both) = crate::layertiff::split_adjust(layers);
    // The Stars layer: the picture layer screened (or soft) on top of the others.
    let stars = pictures.iter().rposition(|l| l.blend == "screen" || l.blend == "soft").ok_or("This TIFF has no Stars layer.")?;
    let blend = pictures[stars].blend.clone();
    let f = |img: image::DynamicImage| img.to_rgb32f().into_raw();
    let (still, _) = crate::commands::render_layered_kept(path, layers, true, false, full)?;
    let (w, h) = (still.width() as usize, still.height() as usize);
    let mut without: Vec<crate::commands::LayerRender> = layers.to_vec();
    without[stars].visible = false;
    if let Some(top) = without.last_mut().filter(|l| l.blend == crate::layertiff::ADJUST) {
        top.name = format!("{}|flythrough-nebula", top.name);
    }
    let (nebula, _) = crate::commands::render_layered_kept(path, &without, true, false, full)?;
    if (nebula.width() as usize, nebula.height() as usize) != (w, h) {
        return Err("the layers rendered at different sizes".into());
    }
    let star_layer = if both.is_none() {
        if pictures[stars].visible {
            // Only the Stars layer's eye on: screened onto black, it is itself.
            let only: Vec<crate::commands::LayerRender> = pictures.iter().enumerate().map(|(i, l)| crate::commands::LayerRender { visible: i == stars, ..l.clone() }).collect();
            let (img, _) = crate::commands::render_layered_kept(path, &only, true, false, full)?;
            if (img.width() as usize, img.height() as usize) != (w, h) {
                return Err("the layers rendered at different sizes".into());
            }
            Some(f(img))
        } else {
            Some(vec![0f32; w * h * 3])
        }
    } else {
        None
    };
    Ok((w, h, f(still), f(nebula), star_layer, blend))
}

#[tauri::command]
pub async fn flythrough_prepare(path: String, layers: Vec<crate::commands::LayerRender>) -> Result<Prepared, String> {
    tauri::async_runtime::spawn_blocking(move || {
        // Keyed by the file and its layers' edits (their debug text, hashed: it can be long).
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            format!("{layers:?}").hash(&mut h);
            format!("{path}|{:016x}", h.finish())
        };
        let kept = PREPARED.lock().unwrap().as_ref().filter(|(k, _)| *k == key).map(|(_, s)| s.clone());
        let src = match kept {
            Some(s) => s,
            None => {
                // The last one goes first: at full size it is big.
                *PREPARED.lock().unwrap() = None;
                let (w, h, still, nebula, stars, blend) = render_pair(&path, &layers)?;
                let s = Arc::new(Source::new(w, h, still, nebula, stars, &blend));
                *PREPARED.lock().unwrap() = Some((key.clone(), s.clone()));
                crate::memtrim::trim();
                s
            }
        };
        Ok(Prepared { key, width: src.width, height: src.height, stars: src.star_count(), still: src.still_jpeg(640)? })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn prepared(key: &str) -> Result<Arc<Source>, String> {
    PREPARED.lock().unwrap().as_ref().filter(|(k, _)| k == key).map(|(_, s)| s.clone()).ok_or_else(|| "The fly-through's picture is no longer prepared; open the dialog again.".to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFrame {
    pub image: String,
    /// The most magnification over the clip (output px per source px); over 3 gets soft.
    pub magnification: f64,
    pub soft: bool,
    /// The part of the picture this frame shows, as fractions of its width and height (left, top,
    /// right, bottom), for the far gas (no parallax): the dialog turns a click on the preview into
    /// a focus point with it, and places the focus mark.
    pub view: [f64; 4],
}

/// One frame at `t` (0..1 of the fly-through), at half the output's size, for the scrubber.
#[tauri::command]
pub async fn flythrough_preview(key: String, output: Output, options: Options, t: f64) -> Result<PreviewFrame, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let src = prepared(&key)?;
        if let Some(look) = &options.cube {
            return cube_preview(&src, output, &options, look, t);
        }
        let plan = Plan::new(output, &options, src.width, src.height);
        let magnification = plan.max_magnification();
        // The same view at half the size (a 1080p one; 4K's is shown the same): every scale follows
        // the output's size.
        let small = Plan::new(output, &Options { uhd: false, ..options.clone() }, src.width, src.height);
        let (w, h) = (small.w / 2, small.h / 2);
        let k = w as f64 / small.w as f64;
        let mut v = small.view(t);
        let (hx, hy) = (small.w as f64 / 2.0 / v.s, small.h as f64 / 2.0 / v.s);
        let (fw, fh) = (src.width as f64, src.height as f64);
        let view = [(v.cx - hx) / fw, (v.cy - hy) / fh, (v.cx + hx) / fw, (v.cy + hy) / fh];
        v.s *= k;
        v.star_s *= k;
        let px = render_frame(&src, &small.depth_for(&src), &v, w, h);
        Ok(PreviewFrame { image: jpeg_data_url(&to_rgb8(&px, 0), w, h)?, magnification, soft: magnification > SOFT_MAGNIFICATION, view })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The Cube effect's frame at `t`, at half the output's size, from a smaller cloud than the video's.
fn cube_preview(src: &Source, output: Output, options: &Options, look: &cube::Look, t: f64) -> Result<PreviewFrame, String> {
    let maps = src.cube_maps();
    let cloud = src.cube_preview.get_or_init(|| cube::Cloud::new(maps, cube::PREVIEW_SAMPLES, &|| false)).as_ref().ok_or("the cloud couldn't be made")?;
    let shot = cube::Shot::new(output, false, options.depth(), look, maps).at_size(0.5);
    let px = shot.frame(cloud, maps, t);
    Ok(PreviewFrame { image: jpeg_data_url(&to_rgb8(&px, 0), shot.w, shot.h)?, magnification: 1.0, soft: false, view: [0.0, 0.0, 1.0, 1.0] })
}

#[derive(Clone, Serialize)]
struct Progress<'a> {
    fraction: f64,
    message: &'a str,
}

/// Renders the chosen outputs one after another, next to the TIFF. `label` is the reveal's
/// "O R I G I N A L" (a PNG data URL the dialog draws in the app's font). Returns the files written.
#[tauri::command]
pub async fn flythrough_render(app: tauri::AppHandle, key: String, path: String, options: Options, label: Option<String>, save_to: Option<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Emitter;
        CANCEL.store(false, Ordering::Relaxed);
        let src = prepared(&key)?;
        let label = match label {
            Some(url) => {
                use base64::{engine::general_purpose::STANDARD, Engine};
                let b64 = url.split_once(',').map(|(_, b)| b).unwrap_or(&url);
                let bytes = STANDARD.decode(b64).map_err(|e| e.to_string())?;
                Some(image::load_from_memory(&bytes).map_err(|e| e.to_string())?.to_rgba8())
            }
            None => None,
        };
        let outputs: Vec<Output> = [(options.landscape, Output::Landscape), (options.portrait, Output::Portrait)].into_iter().filter(|(on, _)| *on).map(|(_, o)| o).collect();
        if outputs.is_empty() {
            return Err("Pick Landscape or Portrait.".into());
        }
        let mut written = Vec::new();
        for (i, &o) in outputs.iter().enumerate() {
            let message = format!("Rendering the {} video…", o.name());
            let progress = |f: f64, building: bool| {
                let message = if building { "Building the cloud…" } else { &message };
                let _ = app.emit("flythrough-progress", Progress { fraction: (i as f64 + f) / outputs.len() as f64, message });
            };
            // A chosen file is for the one video being made (the dialog makes one at a time).
            let target = save_to.as_deref().filter(|_| outputs.len() == 1).map(Path::new);
            let out = render_video(&src, o, &options, label.as_ref(), Path::new(&path), target, &progress)?;
            written.push(out.to_string_lossy().to_string());
        }
        Ok(written)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The dialog closed: its full-size pictures go (they are big).
#[tauri::command]
pub fn flythrough_release() {
    *PREPARED.lock().unwrap() = None;
    crate::memtrim::trim();
}

#[tauri::command]
pub fn flythrough_cancel() {
    CANCEL.store(true, Ordering::Relaxed);
}

/// Whether ffmpeg is there (the dialog says so before a render is tried).
#[tauri::command]
pub fn flythrough_ffmpeg() -> bool {
    ffmpeg_bin().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small made-up sky: smooth gas and a few Gaussian stars screened on.
    fn sky(w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
        let mut neb = vec![0f32; w * h * 3];
        let mut still = vec![0f32; w * h * 3];
        let stars = [(40.0, 30.0, 0.9, 1.6), (120.0, 80.0, 0.6, 1.2), (200.0, 50.0, 0.3, 1.0), (90.0, 140.0, 0.8, 2.0)];
        for y in 0..h {
            for x in 0..w {
                let (xf, yf) = (x as f64, y as f64);
                let g = 0.15 + 0.25 * (-(((xf - w as f64 * 0.6).powi(2) + (yf - h as f64 * 0.5).powi(2)) / 3000.0)).exp();
                let mut st = 0.0;
                for &(sx, sy, a, sg) in &stars {
                    st += a * (-((xf + 0.5 - sx).powi(2) + (yf + 0.5 - sy).powi(2)) / (2.0 * sg * sg)).exp();
                }
                let i = (y * w + x) * 3;
                for c in 0..3 {
                    let n = (g * [1.0, 0.7, 0.8][c]) as f32;
                    neb[i + c] = n;
                    still[i + c] = blend_one(n, (st as f32).min(1.0), "screen");
                }
            }
        }
        (still, neb)
    }

    fn opts() -> Options {
        Options { landscape: true, portrait: true, uhd: false, duration: 10.0, depth: 1.0, push: 1.0, focus: None, zoom_out: false, reveal: true, quality: "standard".into(), cube: None, then_cube: None }
    }

    #[test]
    fn all_three_is_the_fly_through_then_the_cube() {
        let look: cube::Look = serde_json::from_str(r#"{"tilt":0.5,"zoom":1.2,"outline":true}"#).unwrap();
        assert_eq!(opts().parts().len(), 1);
        let all = Options { depth: 1.4, then_cube: Some(ThenCube { duration: 12.0, depth: 0.6, look }), ..opts() }.parts();
        assert_eq!(all.len(), 2);
        assert!(all[0].cube.is_none() && all[0].duration == 10.0 && all[0].depth == 1.4);
        assert!(all[1].cube.as_ref().unwrap().zoom == 1.2 && all[1].duration == 12.0 && all[1].depth == 0.6);
    }

    #[test]
    fn stars_and_rest_put_back_make_the_picture() {
        let (w, h) = (256, 180);
        let (still, neb) = sky(w, h);
        let src = Source::new(w, h, still.clone(), neb, None, "screen");
        assert_eq!(src.star_count(), 4);
        // Sprites + residual back in place give the star picture, and that over the Nebula, the still.
        let mut stars = src.residual.clone();
        for sp in &src.sprites {
            for y in 0..sp.h {
                for x in 0..sp.w {
                    for c in 0..3 {
                        stars[((sp.y0 + y) * w + sp.x0 + x) * 3 + c] += sp.rgb[(y * sp.w + x) * 3 + c];
                    }
                }
            }
        }
        let worst = still.iter().zip(src.nebula.iter().zip(&stars)).map(|(&f, (&b, &t))| (blend_one(b, t, "screen") - f).abs()).fold(0f32, f32::max);
        assert!(worst < 1e-5, "{worst}");
    }

    #[test]
    fn the_view_stays_inside_the_picture() {
        let (w, h) = (300, 200);
        for out in [Output::Landscape, Output::Portrait] {
            for (focus, zoom_out) in [None, Some([0.02, 0.98]), Some([0.5, 0.5])].into_iter().flat_map(|f| [(f, false), (f, true)]) {
                let o = Options { focus, zoom_out, depth: 2.0, push: 2.0, ..opts() };
                let plan = Plan::new(out, &o, w, h);
                for i in 0..=200 {
                    let v = plan.view(i as f64 / 200.0);
                    // The corners of the frame for the nearest and the farthest gas.
                    for n in [0.0, v.depth] {
                        let f = v.s * (1.0 + v.dolly * n);
                        for (dx, dy) in [(-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                            let x = v.cx + dx * plan.w as f64 / 2.0 / f + v.offx * n;
                            let y = v.cy + dy * plan.h as f64 / 2.0 / f + v.offy * n;
                            assert!(x >= 0.0 && x <= w as f64 && y >= 0.0 && y <= h as f64, "{out:?} {focus:?} t={i} n={n}: {x},{y}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_pan_moves_one_way() {
        let plan = Plan::new(Output::Portrait, &Options { focus: Some([0.4, 0.3]), ..opts() }, 2048, 1285);
        let xs: Vec<f64> = (0..=300).map(|i| plan.view(i as f64 / 300.0).cx).collect();
        assert!(xs.windows(2).all(|p| p[1] >= p[0] - 1e-9));
        assert!(xs[300] - xs[0] > 500.0);
    }

    #[test]
    fn landscape_pans_across_and_only_moves_in() {
        // A 3:2 picture (more room top to bottom in a 16:9 window) still pans left to right.
        for focus in [None, Some([0.5, 0.5]), Some([0.8, 0.2])] {
            let plan = Plan::new(Output::Landscape, &Options { focus, ..opts() }, 6000, 4000);
            assert_eq!(plan.axis, 0);
            let vs: Vec<View> = (0..=300).map(|i| plan.view(i as f64 / 300.0)).collect();
            assert!(vs.windows(2).all(|p| p[1].cx >= p[0].cx - 1e-9 && p[1].s >= p[0].s - 1e-9), "{focus:?}");
            assert!(vs[300].cx - vs[0].cx > 300.0);
            assert!(vs.iter().all(|v| (v.cy - 2000.0).abs() < 1e-9), "{focus:?}: not centred top to bottom");
        }
        // A tall stack has almost no room across: top to bottom.
        assert_eq!(Plan::new(Output::Landscape, &opts(), 3000, 6000).axis, 1);
    }

    #[test]
    fn zooming_back_out_ends_wide_and_keeps_panning() {
        for out in [Output::Landscape, Output::Portrait] {
            for focus in [None, Some([0.5, 0.5]), Some([0.3, 0.9]), Some([0.7, 0.1])] {
                let o = Options { focus, zoom_out: true, ..opts() };
                let (plan, plain) = (Plan::new(out, &o, 6000, 4000), Plan::new(out, &Options { zoom_out: false, ..o.clone() }, 6000, 4000));
                let vs: Vec<View> = (0..=300).map(|i| plan.view(i as f64 / 300.0)).collect();
                let what = format!("{out:?} {focus:?}");
                // In as far as half way, out after it, back to where it began.
                assert!(vs[..=150].windows(2).all(|p| p[1].s >= p[0].s - 1e-9), "{what}");
                assert!(vs[150..].windows(2).all(|p| p[1].s <= p[0].s + 1e-9), "{what}");
                assert!((vs[300].s - vs[0].s).abs() < 1e-6 && vs[150].s > vs[0].s * 1.2, "{what}");
                assert!(vs[300].dolly.abs() < 1e-9);
                // The pan goes one way all along, and moves on after the zoom in.
                assert!(vs.windows(2).all(|p| p[1].cx >= p[0].cx - 1e-9), "{what}");
                assert!(vs[300].cx - vs[150].cx > 100.0, "{what}");
                // No jolt: the camera's speed never jumps.
                let jolt = |f: fn(&View) -> f64| vs.windows(3).map(|p| (f(&p[2]) - 2.0 * f(&p[1]) + f(&p[0])).abs()).fold(0.0, f64::max);
                let pv: Vec<View> = (0..=300).map(|i| plain.view(i as f64 / 300.0)).collect();
                let plain_jolt = pv.windows(3).map(|p| (p[2].cy - 2.0 * p[1].cy + p[0].cy).abs()).fold(0.0, f64::max);
                assert!(jolt(|v| v.cy) <= plain_jolt * 1.5 + 0.5, "{what}: {} {plain_jolt}", jolt(|v| v.cy));
                // The zoom's fastest moment is gentler than the zoom in without it.
                if focus.is_some() {
                    let fastest = |v: &[View]| v.windows(2).map(|p| (p[1].s / p[0].s).ln().abs()).fold(0.0, f64::max);
                    assert!(fastest(&vs) < 0.7 * fastest(&pv), "{what}: {} {}", fastest(&vs), fastest(&pv));
                }
            }
        }
    }

    #[test]
    fn same_settings_same_frames() {
        let (w, h) = (256, 180);
        let (still, neb) = sky(w, h);
        let a = Source::new(w, h, still.clone(), neb.clone(), None, "screen");
        let b = Source::new(w, h, still, neb, None, "screen");
        let plan = Plan::new(Output::Portrait, &opts(), w, h);
        let v = plan.view(0.37);
        assert_eq!(to_rgb8(&render_frame(&a, &plan.depth_for(&a), &v, 108, 192), 5), to_rgb8(&render_frame(&b, &plan.depth_for(&b), &v, 108, 192), 5));
    }

    /// Whether the gas's remap (`render_frame`) folds anywhere at `v`: the Jacobian's determinant of
    /// output position to source position, measured by finite differences over the output.
    fn folds(src: &Source, depth: &[f32], v: &View, w: usize, h: usize) -> bool {
        let (dsx, dsy) = (src.depth_w as f64 / src.width as f64, src.depth_h as f64 / src.height as f64);
        let at = |ox: f64, oy: f64| -> (f64, f64) {
            let (dx, dy) = (ox - w as f64 / 2.0, oy - h as f64 / 2.0);
            let (x0, y0) = (v.cx + dx / v.s, v.cy + dy / v.s);
            let n = sample_one(depth, src.depth_w, src.depth_h, x0 * dsx, y0 * dsy) as f64 * v.depth;
            let f = v.s * (1.0 + v.dolly * n);
            (v.cx + dx / f + v.offx * n, v.cy + dy / f + v.offy * n)
        };
        (0..h).step_by(4).any(|oy| (0..w).step_by(4).any(|ox| {
            let (ox, oy) = (ox as f64 + 0.5, oy as f64 + 0.5);
            let p = at(ox, oy);
            let (px, py) = (at(ox + 1.0, oy), at(ox, oy + 1.0));
            let (ax, ay, bx, by) = (px.0 - p.0, px.1 - p.1, py.0 - p.0, py.1 - p.1);
            ax * by - ay * bx <= 0.0
        }))
    }

    #[test]
    fn a_sharp_gas_edge_never_folds_the_picture() {
        // A bright band with a hard edge across a big picture, panned top to bottom at full Depth and
        // Push in: the raw depth folds the remap at the edge (the 1.3.3 streaks), the limited one never.
        let (w, h) = (1200, 2400);
        let mut neb = vec![0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let v = if y > h / 2 && y < h / 2 + 300 { 0.9 } else { 0.01 };
                neb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[v, v, v]);
            }
        }
        let src = Source::new(w, h, neb.clone(), neb, None, "screen");
        let plan = Plan::new(Output::Landscape, &Options { depth: 2.0, push: 2.0, ..opts() }, w, h);
        assert_eq!(plan.axis, 1);
        let limited = plan.depth_for(&src);
        let mut raw_folded = false;
        for i in 0..=40 {
            let v = plan.view(i as f64 / 40.0);
            raw_folded |= folds(&src, &src.depth, &v, plan.w, plan.h);
            assert!(!folds(&src, &limited, &v, plan.w, plan.h), "folds at t={}", i as f64 / 40.0);
        }
        assert!(raw_folded, "the test picture should fold without the limit");
        // Flat sky keeps its depth.
        assert_eq!(limited[0], src.depth[0]);
    }

    #[test]
    fn no_stars_when_the_layer_is_hidden() {
        let (w, h) = (256, 180);
        let (_, neb) = sky(w, h);
        let src = Source::new(w, h, neb.clone(), neb, None, "screen");
        assert_eq!(src.star_count(), 0);
        assert!(src.residual.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn pchip_never_overshoots() {
        let p = Pchip::new(&FOCUS_T, &FOCUS_Z);
        for i in 0..=1000 {
            let v = p.at(i as f64 / 1000.0);
            assert!((1.0 - 1e-9..=2.0 + 1e-9).contains(&v), "{v}");
        }
    }
}
