//! Astro mode's Stretch (Chris, 1 Dec): the steps that take a linear stack (our 32-bit TIFF, a FITS, or
//! any image) to one you can see, run on a small copy for the live preview and on the whole picture
//! on the move to Edit:
//!
//! 1. **Gradient**: a smooth background (light pollution, moonlight) modelled from the sky between the
//!    stars and taken off (`strength` of it).
//! 2. **Colour**: the background made neutral, then white balanced on the stars, then Warmth/Tint.
//! 3. **Palette**: colour as shot, or HOO from a dual-band colour stack (Ha from red, OIII from green + blue).
//! 4. **Denoise**: a light smoothing of the background's noise while the data is still linear (stars
//!    and edges kept).
//! 5. **Stretch**: an automatic stretch (our own take on the usual Linked / Unlinked / Deep), then Levels.
//! 6. **Stars** (optional, after the stretch as AstroWizard does): StarNet 2 (run as its own program: its
//!    licence, `starnet` below) splits the stretched picture; the starless one can be pushed (Nebula), the
//!    stars go back at a strength and colour, screen-blended.
//!
//! The preview's copy (~1600 px) is read once per file and kept, as is StarNet's starless copy, so
//! moving a slider only re-runs the cheap steps.

use crate::astro::{read_fits_f32, stack_small};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Every Stretch setting, as the panel sends them.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StretchParams {
    /// Colour off, on screen only (Chris, 9 Dec: "a neutral preview on opening that doesn't affect the workflow"):
    /// the sky's three channels set level for the preview, the zoomed detail and the thumbnails. Never in
    /// the render (the move to Edit turns it off), so the file Edit gets is as the steps make it.
    pub preview_neutral: bool,
    /// Gradient removal, 0..100 (% of the modelled background taken off).
    pub gradient: f32,
    /// Colour balance on (neutral background, white balanced on the stars).
    pub balance: bool,
    /// Broadband's look (Chris, 17 Dec: Natural | Vivid): the colour's strength after the balance, 1.0 Natural
    /// (as balanced), above 1 Vivid (each pixel's colour pushed away from its own grey; the neutral sky stays grey).
    pub vivid: f32,
    /// HOO's quick first look (the simple HOO, without StarNet) while the full one is made.
    pub hoo_quick: bool,
    /// HOO / Hubble: how far OIII is lifted above the sky (1.0–2.0; 1.6 by default, Chris 9 Dec).
    pub oiii: f32,
    /// -50..50: warmer (+) or cooler; Tint: magenta (+) or green.
    pub warmth: f32,
    pub tint: f32,
    /// "natural" (as shot) or "hoo" (Ha from red, OIII from green and blue: a dual-band colour stack).
    pub palette: String,
    /// Noise reduction before the stretch, 0..100.
    pub denoise: f32,
    /// StarNet 2 on the stretched picture, always when it's there (Chris, 6 Dec: no on/off): the
    /// starless one pushed by `nebula` (0..100: brightness and saturation), the stars back at `stars`%
    /// with their colour at `star_colour` (-100..100), blended "exact" (screen) or "soft".
    pub stars: f32,
    pub nebula: f32,
    pub star_colour: f32,
    pub blend: String,
    /// Add Ha: the Ha stack's file (none: off), "classic" or "lighten", and its controls (0..100).
    pub ha_path: Option<String>,
    pub ha_mode: String,
    pub ha_strength: f32,
    pub ha_protect: f32,
    pub ha_detail: f32,
    pub ha_blue: f32,
    pub fix_magenta: f32,
    /// Blend If, 0..100: Ha's low point (two halves: a0, a1), high point (b1, b0), and the colour
    /// stack's high point (b1, b0). Open (0, 0, 100, 100, 100, 100): no effect.
    pub ha_blend_if: Vec<f32>,
    /// The automatic stretch ("none", "linked", "unlinked", "deep", "colours", "gentle"), then Levels.
    pub preset: String,
    pub black: f32,
    pub midtones: f32,
    pub white: f32,
    /// GraXpert (Chris, 7 Dec): Background's AI extraction (`bg_smoothing` 0..100) and Noise's AI denoising
    /// (`noise_strength` 0..100), each in place of our own Gradient / Reduce when on and installed.
    pub bg_ai: bool,
    pub bg_smoothing: f32,
    pub noise_ai: bool,
    pub noise_strength: f32,
    /// Remove stars in the preview (Chris, 7 Dec: a switch, off until wanted). The render always runs StarNet.
    pub starnet_preview: bool,
    /// Levels ARE the stretch (Chris, 7 Dec): Black and Midtones replace the preset's own black point and
    /// midtones (the panel sets them from the picked preset), White its top; no second Levels pass.
    pub levels_abs: bool,
    /// Stars' size and how many (Chris, 7 Dec), 0..100, 100 = as they are: Size shrinks each star (its faint
    /// edge falls away faster), Amount drops the faintest stars first. StarNet's starless fills behind.
    pub star_size: f32,
    pub star_amount: f32,
    /// StarNet's Accuracy mode (Chris, 8 Dec): its 2x upsampling (`-u`), better on small tight stars, much slower.
    pub starnet_upsample: bool,
    /// Deblur (Chris, 8 Dec; deblur.rs; from 9 Dec on the separated stars, after Noise and Stars),
    /// each 0..100, both 0 = off: how far the stars are tightened, and how much of the sharpening's added
    /// detail goes into everything else. The panel has the stars' slider only for now (Chris, 8 Dec: on his
    /// Iris stack the nebula's changed by a tenth of the noise, nothing to see), so the second stays 0.
    pub deblur_stars: f32,
    pub deblur_nebula: f32,
    /// RC Astro's tools in place of ours (Chris, 25 Dec; `rcastro`), each on its own. Noise: NoiseXTerminator at
    /// `rc_noise_strength` (0..100). Stars: StarXTerminator for StarNet. Deblur: BlurXTerminator on the whole picture,
    /// its stars (0..100), halos (-100..100) and nebula (0..100) amounts.
    pub rc_noise: bool,
    pub rc_noise_strength: f32,
    pub rc_stars: bool,
    pub rc_deblur: bool,
    pub rc_blur_stars: f32,
    pub rc_blur_halos: f32,
    pub rc_blur_nebula: f32,
    /// Combine for separate mono stacks (mono narrowband, Chris 8 Dec): the Ha, OIII and (optional) SII
    /// stacks, all stacked onto one grid. With Ha and OIII both given, Stretch works on the three put
    /// together (`narrowband` below) instead of `path`'s own picture.
    pub nb_ha: Option<String>,
    pub nb_oiii: Option<String>,
    pub nb_sii: Option<String>,
    /// "sho" (SII red, Ha green, OIII blue: the Hubble palette) or "hoo" (Ha red, OIII green and blue).
    /// SHO without an SII stack falls back to HOO.
    pub nb_palette: String,
    /// Each channel's strength, 0..100 (Ha, OIII, SII): how much of its signal (above its sky) goes in.
    pub nb_strength: Vec<f32>,
    /// Remove green (SCNR, average neutral) after the stretch: SHO's usual clean-up for the gold and teal look.
    pub nb_green: bool,
    /// The stacks were brought in by hand (Import and merge), maybe from other software: lined up by their
    /// stars first (seiza), not trusted to share one grid as a Stack run's do.
    pub nb_register: bool,
    /// One stretch for all (Chris, 8 Dec, for comparison only, not in the panel): the channels matched and
    /// mixed into colour on the linear data, then the colour picture stretched once. Off (the default):
    /// each channel stretched on its own, then mixed.
    pub nb_one_stretch: bool,
    /// Dynamic (Chris, 8 Dec: the default; "Blended" in the code) or Strict palette for mono narrowband. Strict: each filter in its
    /// own colour (SHO: SII red, Ha green, OIII blue). Blended: red and green also take Ha or OIII where the
    /// other filter is weak (see `blend_px`), so a weak SII or OIII doesn't leave the picture one colour.
    pub nb_blend: bool,
    /// Hubble colours (Chris, 8 Dec), Strict SHO only: greens and yellows turned gold, cyans and blues teal,
    /// after the stretch, in place of Remove green. `nb_vivid` (0..100, 50 standard) sets how far.
    pub nb_hubble: bool,
    pub nb_vivid: f32,
    /// A broadband (colour) stack shot with the narrowband set, on the same grid (Chris, 9 Dec: every Combine
    /// case). With it the set is either a palette (HOO / SHO from the lines) with the broadband stack's stars
    /// (`nb_rgb_stars`), or Natural (`nb_natural`): the broadband picture with the lines added into the colours
    /// they really are (research: "Narrowband and broadband combine.md").
    pub nb_rgb: Option<String>,
    /// SHO already mapped to colour (Chris, 10 Dec: "can a tif not hold sho if its been mapped to rgb already?"):
    /// `nb_ha` is one three-plane file, SII red, Ha green, OIII blue, made elsewhere. Its planes are read as the
    /// three lines (no combining, no lining up) and go through the same SHO look as separate stacks.
    pub nb_premapped: bool,
    /// HO from mono stacks (Ha + OIII, no SII), Chris 10 Dec: one HO for every source. The two put together as
    /// a dual-band colour picture (Ha red, OIII green and blue) and made into HOO or Dual band to Hubble by the
    /// dual-band method (`hoo`), as a dual-band filter's stack is.
    pub nb_as_dual: bool,
    pub nb_natural: bool,
    pub nb_rgb_stars: bool,
    /// Add lines (broadband + OIII and / or SII stacks, beside Add Ha's Ha): each stack's file.
    pub oiii_path: Option<String>,
    pub sii_path: Option<String>,
    /// Each added line's strength (Ha, OIII, SII), 0..200, 100 the standard: what goes in above the line's sky.
    pub line_amount: Vec<f32>,
    /// HOO / Hubble's Vivid (Chris, 9 Dec: the OIII came out too grey for Edit to select), -100..100: 0 is the
    /// settled colour (+30% away from the sky), up more (to about 2.5x the colour at 100), down less (none at -100).
    pub hoo_vivid: f32,
    /// HOO / Hubble's +30% standard colour (Chris, 10 Dec): only for a Seestar's stack (its faint, grey OIII);
    /// other cameras' standard is the colour as it is. The panel sends it from the stack (`StackPair::seestar`).
    pub hoo_boost: bool,
    /// Starlight out (Add Ha / Add lines): each line less the plain starlight its filter lets through, measured
    /// on the stars (`starlight_k`).
    pub starlight_out: bool,
    /// Broadband + HO (Chris, 17 Dec): each line's bright-end spread (99.5th percentile less its median), measured on
    /// the HO's lines WITH their stars, for lines that were made starless (`ho_split`): their match to the broadband
    /// channels then uses it, as for lines with stars, instead of the starless line's own (much smaller) spread,
    /// which blew a faint OIII up into a teal sky. Ha, OIII, SII; missing or 0: measured on the line as before.
    pub line_spread: Vec<f32>,
    /// Broadband + HO (Chris, 18 Dec: speckle and paleness, measured 17 Dec): the lines go in cleanly. Each line's
    /// signal is read from a copy smoothed over its own grain (`lines_grain`, full-size px) where it is faint (its raw
    /// pixels only where it's well above its noise), so the HO's grain no longer switches the glow on and off pixel by
    /// pixel; and each channel only gets the part of the glow the broadband doesn't already show above its sky
    /// (Lighten above the sky), so bright cores already in the broadband don't go pale.
    pub lines_clean: bool,
    /// With `lines_clean`: Lighten above the sky (only the glow the broadband doesn't show); off: added above the sky.
    pub lines_lighten: bool,
    /// The HO's grain size in full-size px (`ho_split::grain`: 1 for its own scale, more when it was enlarged).
    pub lines_grain: f32,
    /// HOO / Hubble: how far Ha is lifted above the sky (1.0–2.0; 1.0 = as recorded), as `oiii` is for OIII.
    pub ha_lift: f32,
    /// Quarter turns clockwise (0..3), Stretch's rotate buttons (Chris, 22 Dec): put on last, to the finished
    /// picture (preview, zoomed detail, thumbnails and every page of the 32-bit TIFF), so no step's cache changes.
    /// The stack's FITS is never turned.
    pub quarter: u8,
    /// Set by `effective`: which of the lines (Ha, OIII, SII) the lines file `ha_path` then names holds.
    #[serde(skip)]
    pub lines_on: [bool; 3],
    /// Set by `effective`: the lines' backgrounds are off already (GraXpert), so `line_gradient` leaves them.
    #[serde(skip)]
    pub lines_bg_done: bool,
}

impl StretchParams {
    /// Whether this is a mono narrowband set (Ha and OIII given).
    fn nb_on(&self) -> bool {
        self.nb_ha.is_some() && self.nb_oiii.is_some()
    }
    /// The palette used: SHO only with an SII stack.
    fn nb_sho(&self) -> bool {
        self.nb_palette == "sho" && self.nb_sii.is_some()
    }
    /// Hubble colours apply: Strict SHO with the switch on.
    fn nb_hubble_on(&self) -> bool {
        self.nb_on() && self.nb_hubble && self.nb_sho() && !self.nb_blend
    }
    /// Mono narrowband with each channel stretched on its own, mixed after the stretch.
    fn nb_late(&self) -> bool {
        self.nb_on() && !self.nb_one_stretch
    }
    /// Whether the stars can be separated: StarNet 2 is there, or StarXTerminator is picked for it (which says so
    /// itself when it can't run).
    fn can_separate(&self) -> bool {
        self.rc_stars || starnet::ready()
    }
    /// `rgb` (linear) with its stars taken off, by the tool picked for Stars.
    fn take_stars_off(&self, rgb: &[f32], w: usize, h: usize) -> Result<Vec<f32>, String> {
        if self.rc_stars {
            return rcastro::process(rcastro::Tool::Star, rgb, w, h, &[]);
        }
        starnet::starless_opts(rgb, w, h, self.starnet_upsample, true)
    }
    /// Which tool and mode a kept starless copy came from (StarNet's names unchanged, so copies kept before RC Astro
    /// are still used).
    fn separator(&self) -> String {
        if self.rc_stars { "sxt".into() } else { self.starnet_upsample.to_string() }
    }
}

impl Default for StretchParams {
    fn default() -> Self {
        Self {
            gradient: 0.0,
            balance: false,
            hoo_quick: false,
            oiii: 1.6,
            warmth: 0.0,
            tint: 0.0,
            palette: "natural".into(),
            denoise: 0.0,
            stars: 100.0,
            nebula: 0.0,
            star_colour: 0.0,
            blend: "exact".into(),
            ha_path: None,
            ha_mode: "classic".into(),
            ha_strength: 50.0,
            ha_protect: 70.0,
            ha_detail: 0.0,
            ha_blue: 0.0,
            fix_magenta: 0.0,
            ha_blend_if: vec![0.0, 0.0, 100.0, 100.0, 100.0, 100.0],
            preset: "linked".into(),
            black: 0.0,
            midtones: 0.5,
            white: 100.0,
            bg_ai: false,
            bg_smoothing: 0.0,
            noise_ai: false,
            noise_strength: 50.0,
            starnet_preview: false,
            levels_abs: false,
            star_size: 100.0,
            star_amount: 100.0,
            starnet_upsample: false,
            deblur_stars: 0.0,
            deblur_nebula: 0.0,
            rc_noise: false,
            rc_noise_strength: 0.0,
            rc_stars: false,
            rc_deblur: false,
            rc_blur_stars: 0.0,
            rc_blur_halos: 0.0,
            rc_blur_nebula: 0.0,
            preview_neutral: false,
            vivid: 1.0,
            nb_ha: None,
            nb_oiii: None,
            nb_sii: None,
            nb_palette: "hoo".into(),
            nb_strength: vec![100.0; 3],
            nb_green: false,
            nb_register: false,
            nb_one_stretch: false,
            nb_blend: true,
            nb_hubble: false,
            nb_vivid: 50.0,
            nb_rgb: None,
            nb_premapped: false,
            nb_as_dual: false,
            nb_natural: false,
            nb_rgb_stars: true,
            oiii_path: None,
            sii_path: None,
            line_amount: vec![100.0; 3],
            ha_lift: 1.0,
            quarter: 0,
            starlight_out: false,
            line_spread: Vec::new(),
            lines_clean: false,
            lines_lighten: false,
            lines_grain: 1.0,
            hoo_vivid: 0.0,
            hoo_boost: true,
            lines_on: [false; 3],
            lines_bg_done: false,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

fn is_fits(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "fit" | "fits" | "fts")
}

/// A linear picture as RGB floats, upright, cut to about `target` px on the long edge (0: full size).
pub(crate) fn load_linear(path: &Path, target: usize) -> Result<(Vec<f32>, usize, usize), String> {
    if is_fits(path) {
        let (v, w, h, planes) = read_fits_f32(path)?;
        let t = if target == 0 { w.max(h) as usize } else { target };
        let (mut rgb, tw, th) = stack_small(&v, w as usize, h as usize, planes as usize, t, rows_top_down(path));
        let peak = rgb.iter().copied().fold(0f32, f32::max);
        if peak > 1.5 {
            rgb.iter_mut().for_each(|x| *x /= peak);
        }
        return Ok((rgb, tw, th));
    }
    let img = image::ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.decode().map_err(|e| e.to_string())?;
    let rgb = img.to_rgb32f();
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let k = if target == 0 { 1 } else { (w.max(h) / target).max(1) };
    if k == 1 {
        return Ok((rgb.into_raw(), w, h));
    }
    let (tw, th) = (w / k, h / k);
    let src = rgb.as_raw();
    let mut out = vec![0f32; tw * th * 3];
    for ty in 0..th {
        for tx in 0..tw {
            let mut acc = [0f32; 3];
            for by in 0..k {
                let row = ((ty * k + by) * w + tx * k) * 3;
                for bx in 0..k {
                    for c in 0..3 {
                        acc[c] += src[row + bx * 3 + c];
                    }
                }
            }
            for c in 0..3 {
                out[(ty * tw + tx) * 3 + c] = acc[c] / (k * k) as f32;
            }
        }
    }
    Ok((out, tw, th))
}

// ---------------------------------------------------------------------------------------------
// Statistics
// ---------------------------------------------------------------------------------------------

fn nth(vals: &mut [f32], at: usize) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    let at = at.min(vals.len() - 1);
    *vals.select_nth_unstable_by(at, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1
}

/// Median and normalised MAD.
fn med_mad(vals: &mut [f32]) -> (f32, f32) {
    let mid = vals.len() / 2;
    let med = nth(vals, mid);
    let mut dev: Vec<f32> = vals.iter().map(|v| (v - med).abs()).collect();
    (med, nth(&mut dev, mid) * 1.4826)
}

/// One channel, sampled (at most ~200k values).
fn sample(rgb: &[f32], c: usize) -> Vec<f32> {
    let step = (rgb.len() / 3 / 200_000).max(1);
    rgb.chunks_exact(3).step_by(step).map(|p| p[c]).collect()
}

// ---------------------------------------------------------------------------------------------
// Where a block of pixels sits in the whole picture (the preview's small copy, a zoomed crop of the
// full-size picture, or the whole of it): the measurements are made once on the small copy and
// applied to any of these, so a zoomed crop matches the final render.
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Geo {
    /// The block's left and top, as fractions of the whole picture.
    x0: f64,
    y0: f64,
    /// One pixel of the block, as a fraction of the whole picture's width and height.
    sx: f64,
    sy: f64,
    /// Full-size pixels per pixel of the block (1 for a 100% crop, ~2.4 for the preview).
    scale: f32,
    /// The full-size picture's long edge (denoise's radius follows it).
    full_long: f32,
}

impl Geo {
    fn whole(w: usize, h: usize, full_w: usize, full_h: usize) -> Geo {
        Geo { x0: 0.0, y0: 0.0, sx: 1.0 / w as f64, sy: 1.0 / h as f64, scale: full_w as f32 / w as f32, full_long: full_w.max(full_h) as f32 }
    }
    /// Pixel (x, y) of the block in the whole picture's -1..1 coordinates.
    fn at(&self, x: usize, y: usize) -> (f64, f64) {
        ((self.x0 + (x as f64 + 0.5) * self.sx) * 2.0 - 1.0, (self.y0 + (y as f64 + 0.5) * self.sy) * 2.0 - 1.0)
    }
}

// ---------------------------------------------------------------------------------------------
// 1. Gradient
// ---------------------------------------------------------------------------------------------

/// Least squares for a small system (normal equations, Gaussian elimination).
fn solve(a: &mut [[f64; 7]; 6]) -> Option<[f64; 6]> {
    for col in 0..6 {
        let piv = (col..6).max_by(|&i, &j| a[i][col].abs().partial_cmp(&a[j][col].abs()).unwrap_or(std::cmp::Ordering::Equal))?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        for r in 0..6 {
            if r != col {
                let f = a[r][col] / a[col][col];
                for k in col..7 {
                    a[r][k] -= f * a[col][k];
                }
            }
        }
    }
    let mut x = [0f64; 6];
    for i in 0..6 {
        x[i] = a[i][6] / a[i][i];
    }
    Some(x)
}

/// The sky's background per channel: a second-order surface (in the whole picture's -1..1
/// coordinates) and its mean level, taken off at `strength`.
#[derive(Debug, Clone, Copy)]
struct Gradient {
    k: [[f64; 6]; 3],
    mean: [f64; 3],
    strength: f32,
}

/**
 * Measures the background: the picture cut into tiles, each tile's sky level (its 30th percentile:
 * stars and nebula are brighter), tiles well above the rest left out (an object, not sky), then a
 * second-order surface through what's left. (Our simple method for now; GraXpert's AI on demand later.)
 */
fn measure_gradient(rgb: &[f32], w: usize, h: usize, strength: f32) -> Option<Gradient> {
    if strength <= 0.0 || w < 32 || h < 32 {
        return None;
    }
    let nx = 16usize;
    let ny = ((16 * h) / w).clamp(8, 32);
    let (tw, th) = (w / nx, h / ny);
    let mut g = Gradient { k: [[0.0; 6]; 3], mean: [0.0; 3], strength };
    for c in 0..3 {
        let mut tiles: Vec<(f64, f64, f32)> = Vec::with_capacity(nx * ny);
        for ty in 0..ny {
            for tx in 0..nx {
                let mut v: Vec<f32> = Vec::with_capacity(tw * th / 4 + 1);
                for y in (ty * th..(ty + 1) * th).step_by(2) {
                    for x in (tx * tw..(tx + 1) * tw).step_by(2) {
                        v.push(rgb[(y * w + x) * 3 + c]);
                    }
                }
                let at = v.len() * 3 / 10;
                let sky = nth(&mut v, at);
                tiles.push((((tx as f64 + 0.5) / nx as f64) * 2.0 - 1.0, ((ty as f64 + 0.5) / ny as f64) * 2.0 - 1.0, sky));
            }
        }
        let mut skies: Vec<f32> = tiles.iter().map(|t| t.2).collect();
        let (med, mad) = med_mad(&mut skies);
        let keep: Vec<&(f64, f64, f32)> = tiles.iter().filter(|t| t.2 <= med + 2.5 * mad.max(1e-6)).collect();
        if keep.len() < 12 {
            return None;
        }
        let mut a = [[0f64; 7]; 6];
        for t in &keep {
            let f = [1.0, t.0, t.1, t.0 * t.0, t.0 * t.1, t.1 * t.1];
            for i in 0..6 {
                for j in 0..6 {
                    a[i][j] += f[i] * f[j];
                }
                a[i][6] += f[i] * t.2 as f64;
            }
        }
        g.k[c] = solve(&mut a)?;
        g.mean[c] = keep.iter().map(|t| t.2 as f64).sum::<f64>() / keep.len() as f64;
    }
    Some(g)
}

fn apply_gradient(g: &Gradient, rgb: &mut [f32], w: usize, h: usize, geo: &Geo) {
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = geo.at(x, y);
            let f = [1.0, fx, fy, fx * fx, fx * fy, fy * fy];
            for c in 0..3 {
                let model: f64 = (0..6).map(|i| g.k[c][i] * f[i]).sum();
                let i = (y * w + x) * 3 + c;
                rgb[i] = (rgb[i] - g.strength * (model - g.mean[c]) as f32).max(0.0);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 2. Colour and 3. Channels
// ---------------------------------------------------------------------------------------------

/// Per-channel: (x - offset) * gain + base, then the Warmth/Tint gains.
#[derive(Debug, Clone, Copy)]
struct Colour {
    offset: [f32; 3],
    gain: [f32; 3],
    base: f32,
    /// Broadband's Vivid (`StretchParams::vivid`): 1.0 none.
    vivid: f32,
}

impl Colour {
    fn none() -> Colour {
        Colour { offset: [0.0; 3], gain: [1.0; 3], base: 0.0, vivid: 1.0 }
    }
}

/**
 * Colour balance: each channel's background brought to the same level (a neutral sky), then the
 * channels scaled so the brighter, unclipped stars (99.0..99.8th percentile of brightness) average
 * white. `stars` false: the background only (a dual-band stack, where star colour means Ha vs OIII).
 */
fn measure_colour(rgb: &[f32], stars: bool) -> Colour {
    let bg: Vec<f32> = (0..3).map(|c| med_mad(&mut sample(rgb, c)).0).collect();
    let mut gain = [1f32; 3];
    if stars {
        let step = (rgb.len() / 3 / 200_000).max(1);
        let mut lum: Vec<f32> = rgb.chunks_exact(3).step_by(step).map(|p| p[0] + p[1] + p[2]).collect();
        let n = lum.len();
        let lo = nth(&mut lum, n * 990 / 1000);
        let hi = nth(&mut lum, n * 998 / 1000);
        let mut sum = [0f64; 3];
        let mut count = 0usize;
        for p in rgb.chunks_exact(3).step_by(step) {
            let l = p[0] + p[1] + p[2];
            if l >= lo && l <= hi && p.iter().all(|&v| v < 0.95) {
                for c in 0..3 {
                    sum[c] += (p[c] - bg[c]).max(0.0) as f64;
                }
                count += 1;
            }
        }
        if count > 20 && sum.iter().all(|&s| s > 1e-9) {
            gain = [((sum[1] / sum[0]) as f32).clamp(0.2, 5.0), 1.0, ((sum[1] / sum[2]) as f32).clamp(0.2, 5.0)];
        }
    }
    Colour { offset: [bg[0], bg[1], bg[2]], gain, base: bg.iter().sum::<f32>() / 3.0, vivid: 1.0 }
}

fn apply_colour(c: &Colour, rgb: &mut [f32]) {
    let vivid = c.vivid;
    for p in rgb.chunks_exact_mut(3) {
        for k in 0..3 {
            p[k] = ((p[k] - c.offset[k]) * c.gain[k] + c.base).max(0.0);
        }
        if vivid != 1.0 {
            // Vivid: the colour away from the pixel's own grey, scaled; the grey (and so a neutral sky) unchanged.
            let l = (p[0] + p[1] + p[2]) / 3.0;
            for k in 0..3 {
                p[k] = (l + (p[k] - l) * vivid).max(0.0);
            }
        }
    }
}

fn apply_warmth(rgb: &mut [f32], warmth: f32, tint: f32) {
    if warmth == 0.0 && tint == 0.0 {
        return;
    }
    let g = [1.0 + warmth * 0.006, 1.0 - tint * 0.006, 1.0 - warmth * 0.006];
    for p in rgb.chunks_exact_mut(3) {
        for c in 0..3 {
            p[c] = (p[c] * g[c]).max(0.0);
        }
    }
}

/**
 * HOO from a dual-band colour stack (a Seestar's LP filter, an L-eXtreme on a colour camera): Ha lands
 * on the red pixels, OIII on green and blue. Ha → red; OIII → green and blue, its background matched
 * to Ha's and its signal scaled to Ha's spread, so the weaker OIII still shows.
 */
#[derive(Debug, Clone, Copy)]
struct Hoo {
    ha_med: f32,
    o3_med: f32,
    k: f32,
}

fn measure_hoo(rgb: &[f32]) -> Hoo {
    let step = (rgb.len() / 3 / 200_000).max(1);
    let mut ha: Vec<f32> = rgb.chunks_exact(3).step_by(step).map(|p| p[0]).collect();
    let mut o3: Vec<f32> = rgb.chunks_exact(3).step_by(step).map(|p| (p[1] + p[2]) * 0.5).collect();
    let (hm, hs) = med_mad(&mut ha);
    let (om, os) = med_mad(&mut o3);
    Hoo { ha_med: hm, o3_med: om, k: if os > 1e-7 { (hs / os).clamp(0.2, 8.0) } else { 1.0 } }
}

fn apply_hoo(h: &Hoo, rgb: &mut [f32]) {
    for p in rgb.chunks_exact_mut(3) {
        let o = (((p[1] + p[2]) * 0.5 - h.o3_med) * h.k + h.ha_med).max(0.0);
        p[1] = o;
        p[2] = o;
    }
}

// ---------------------------------------------------------------------------------------------
// Combine for mono narrowband (Chris, 8 Dec): the picture's three planes are the Ha, OIII and SII stacks
// (`narrowband::channels_file`; no SII: OIII again, unused). Each channel's sky comes off first (Gradient,
// per channel), then each is matched to Ha: its background (median) to Ha's, and the spread of its bright
// end (median to the 99.5th percentile, as Add Ha matches Ha to red) to Ha's, so a weak OIII still shows
// and the stars come out about equal in all three. Then each channel's signal is scaled by its Strength,
// and the palette puts them into red, green and blue: SHO = SII, Ha, OIII; HOO = Ha, OIII, OIII.
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Mix {
    /// Per plane (Ha, OIII, SII): background and the gain matching it to Ha (strength included).
    med: [f32; 3],
    k: [f32; 3],
    /// Ha's background: every channel's sky ends up there.
    base: f32,
    sho: bool,
    /// The Blended palette (only on the stretched channels: One stretch per colour).
    blend: bool,
    /// `k` is each line's Strength alone (the stretched channels' mix): above 1 it lifts only what's above the sky.
    above_only: bool,
}

fn measure_mix(rgb: &[f32], p: &StretchParams) -> Mix {
    // (Tried on the Bubble test set, 8 Dec: matching on the noise (MAD), or on the 99.5th percentile with the
    // stars eroded out first, gave the same gains within ~20%: the stars and a bright star's glare, in every
    // filter alike, set the bright end either way.)
    let mut med = [0f32; 3];
    let mut hi = [0f32; 3];
    for c in 0..3 {
        let mut s: Vec<f32> = sample(rgb, c).into_iter().filter(|x| x.is_finite()).collect();
        med[c] = med_mad(&mut s).0;
        let n = s.len();
        hi[c] = nth(&mut s, n * 995 / 1000);
    }
    let spread = |c: usize| (hi[c] - med[c]).max(1e-7);
    let strength = |c: usize| (p.nb_strength.get(c).copied().unwrap_or(100.0) / 100.0).clamp(0.0, 2.0);
    let k: [f32; 3] = std::array::from_fn(|c| ((spread(0) / spread(c)).clamp(0.05, 50.0)) * strength(c));
    Mix { med, k, base: med[0], sho: p.nb_sho(), blend: false, above_only: false }
}

fn apply_mix(m: &Mix, rgb: &mut [f32]) {
    // A lift (k above 1) only goes on what's above the line's sky (Chris, 9 Dec: "lifts its signal above its
    // own sky"); below it the line keeps its recorded depth. Lifting the dark side too sank a lifted line under
    // the others wherever the nebula is darker than the sky's middle (10 Dec: Ha up turned the dark gulf pink).
    // On the stretched channels (`above_only`) a lift eases into white (`ease_white`).
    let lift = |d: f32, c: usize| {
        let k = m.k[c];
        if !m.above_only {
            d * k
        } else if d > 0.0 && k > 1.0 {
            ease_white(m.base + d * k, m.base + k * (1.0 - m.med[c])) - m.base
        } else {
            d * k.min(1.0)
        }
    };
    if m.blend {
        for q in rgb.chunks_exact_mut(3) {
            let [h, o, s]: [f32; 3] = std::array::from_fn(|c| (m.base + lift(q[c] - m.med[c], c)).clamp(0.0, 1.0));
            let out = blend_px(h, o, s, m.sho);
            q.copy_from_slice(&out);
        }
        return;
    }
    for q in rgb.chunks_exact_mut(3) {
        let s: [f32; 3] = std::array::from_fn(|c| lift(q[c] - m.med[c], c));
        let (r, g, b) = if m.sho { (s[2], s[0], s[1]) } else { (s[0], s[1], s[1]) };
        q[0] = (m.base + r).max(0.0);
        q[1] = (m.base + g).max(0.0);
        q[2] = (m.base + b).max(0.0);
    }
}

/// The finest detail a line lift leaves as recorded (Chris, 10 Dec: "2 pixel noise protection is fine"), in
/// full-size pixels: grain, Dwarf's smoothed noise and StarNet's ripples round big stars stay at ×1.
const LIFT_FINE_PX: f32 = 2.0;

/**
 * The stretched channels' mix with each line lift on the large-scale nebula only (Chris, 10 Dec: lifting
 * every pixel ×2 doubled SII's grain and showed StarNet's rings round big stars). What's above the line's
 * sky is split at `LIFT_FINE_PX` (a Gaussian of that size, in this block's pixels via `scale`): the smooth
 * part takes the lift, the fine part stays as recorded; nothing is taken away. Without a lift, `apply_mix`.
 */
fn apply_mix_scaled(m: &Mix, rgb: &mut [f32], w: usize, h: usize, scale: f32, zone: Option<&[f32]>) {
    if !m.above_only || m.k.iter().all(|&k| k <= 1.0) || w * h * 3 != rgb.len() {
        apply_mix(m, rgb);
        return;
    }
    let sigma = (LIFT_FINE_PX / scale.max(1e-3)).max(0.35);
    let keep: Vec<f32> = match zone {
        Some(z) if z.len() == w * h => z.to_vec(),
        _ => star_zone(rgb, w, h, scale),
    };
    for c in 0..3 {
        let k = m.k[c];
        if k <= 1.0 {
            continue;
        }
        let above: Vec<f32> = rgb.iter().skip(c).step_by(3).map(|&x| (x - m.med[c]).max(0.0)).collect();
        let smooth = gauss_blur(&above, w, h, sigma);
        // SII (plane 2) only where its own nebula is bright (Chris, 10 Dec; research: boost a weak line through a
        // mask made from it): weighted by its smoothed signal against its 90th percentile, so faint SII areas,
        // mostly noise, stay as recorded.
        let weight: Option<Vec<f32>> = (c == 2).then(|| {
            let big = gauss_blur(&smooth, w, h, (8.0 / scale.max(1e-3)).max(1.0));
            let mut s: Vec<f32> = big.iter().step_by(7).copied().collect();
            let n = s.len();
            let p90 = nth(&mut s, n * 9 / 10).max(1e-6);
            big.iter().map(|v| (v / p90).clamp(0.0, 1.0)).collect()
        });
        // Round the stars the lift follows the nebula's broad level instead (a wide median: stars, StarNet's rings
        // and its blotchy halo all drop out of it), so the nebula there is lifted like its surroundings, with no
        // darker patch, and the leftovers aren't (Chris, 10 Dec: "how can we make it more subtle").
        let broad = keep.iter().any(|&z| z > 0.0).then(|| broad_level(&above, w, h, scale));
        // The lift's extra (k - 1), on the smooth part away from stars and on the broad level round them; the mix then
        // takes k as 1 for this line.
        for (i, (px, s)) in rgb.chunks_exact_mut(3).zip(&smooth).enumerate() {
            let wgt = weight.as_ref().map(|w| w[i]).unwrap_or(1.0);
            let z = keep[i];
            let base = match &broad {
                Some(b) if z > 0.0 => s * (1.0 - z) + b[i].min(*s) * z,
                _ => *s,
            };
            let extra = (k - 1.0) * base * wgt;
            let d = px[c] - m.med[c];
            // Eased into white by this pixel's own lift: one left as recorded (a star) stays as it is.
            let own = if d > 0.0 { (1.0 + extra / d).min(k) } else { k };
            px[c] = ease_white(px[c] + extra, m.med[c] + own * (1.0 - m.med[c]));
        }
    }
    let flat = Mix { k: std::array::from_fn(|c| m.k[c].min(1.0)), ..*m };
    apply_mix(&flat, rgb);
}

/**
 * Where a line lift stays off (Chris, 10 Dec: at ×2 a blotchy halo StarNet leaves round the biggest stars was
 * lifted with the nebula; research: keep boosts out of a dilated star mask). Star cores are what stands well above
 * their surroundings (brightness less its blur over ~12 full-size px); each core then spreads over ~20 full-size px,
 * so the zone grows with the star: a big star keeps a wide feathered patch, a small one almost none. 0..1 per pixel
 * (1: no lift).
 */
fn star_zone(rgb: &[f32], w: usize, h: usize, scale: f32) -> Vec<f32> {
    let s = scale.max(1e-3);
    let lum: Vec<f32> = rgb.chunks_exact(3).map(|q| (q[0] + q[1] + q[2]) / 3.0).collect();
    let bg = gauss_blur(&lum, w, h, (12.0 / s).max(2.0));
    let core: Vec<f32> = lum.iter().zip(&bg).map(|(l, b)| ((l - b - 0.10) * 5.0).clamp(0.0, 1.0)).collect();
    let spread = gauss_blur(&core, w, h, (20.0 / s).max(3.0));
    spread.iter().map(|v| (v * 8.0).clamp(0.0, 1.0)).collect()
}

/**
 * The zone round the stars from StarNet's own star layer (Chris, 10 Dec: "3 sounds best"): what StarNet took off
 * (`picture` less `starless`, linear, the same block), so every real star counts, sized by its own light, not
 * guessed from brightness. Each star's light, scaled against the frame's brighter stars, spreads over ~14
 * full-size px (a big star's patch is wide, a faint one's small), then a soft fade over ~8 px, so the lift eases
 * off with no visible edge. Worked out before the Stars sliders, so shrinking stars keeps the zone where StarNet's
 * leftovers are. 0..1 per pixel (1: no lift).
 */
fn star_zone_from_layer(picture: &[f32], starless: &[f32], w: usize, h: usize, scale: f32) -> Vec<f32> {
    let s = scale.max(1e-3);
    let layer: Vec<f32> = picture
        .chunks_exact(3)
        .zip(starless.chunks_exact(3))
        .map(|(a, b)| ((a[0] - b[0]).max(0.0) + (a[1] - b[1]).max(0.0) + (a[2] - b[2]).max(0.0)) / 3.0)
        .map(|v| if v.is_finite() { v } else { 0.0 })
        .collect();
    let mut sample: Vec<f32> = layer.iter().step_by(5).copied().filter(|v| *v > 0.0).collect();
    if sample.is_empty() {
        return vec![0.0; w * h];
    }
    let n = sample.len();
    let ref_ = nth(&mut sample, n * 999 / 1000).max(1e-7);
    let norm: Vec<f32> = layer.iter().map(|v| (v / ref_).clamp(0.0, 1.0)).collect();
    let spread = gauss_blur(&norm, w, h, (14.0 / s).max(2.0));
    let zone: Vec<f32> = spread.iter().map(|v| (v * 6.0).clamp(0.0, 1.0)).collect();
    gauss_blur(&zone, w, h, (8.0 / s).max(1.5))
}

/// The broad level of a plane: medians of ~8 full-size px cells, then a 5×5 median of those (about 40 px across:
/// wider than a star and its leftover rings), brought back up bilinear.
fn broad_level(v: &[f32], w: usize, h: usize, scale: f32) -> Vec<f32> {
    let f = ((8.0 / scale.max(1e-3)).round() as usize).max(2);
    let (cw, ch) = (w.div_ceil(f), h.div_ceil(f));
    let mut cells = vec![0f32; cw * ch];
    let mut buf = Vec::with_capacity(f * f);
    for cy in 0..ch {
        for cx in 0..cw {
            buf.clear();
            for y in cy * f..((cy + 1) * f).min(h) {
                for x in cx * f..((cx + 1) * f).min(w) {
                    buf.push(v[y * w + x]);
                }
            }
            let n = buf.len();
            cells[cy * cw + cx] = if n == 0 { 0.0 } else { nth(&mut buf, n / 2) };
        }
    }
    let mut med = vec![0f32; cw * ch];
    for cy in 0..ch {
        for cx in 0..cw {
            buf.clear();
            for y in cy.saturating_sub(2)..(cy + 3).min(ch) {
                for x in cx.saturating_sub(2)..(cx + 3).min(cw) {
                    buf.push(cells[y * cw + x]);
                }
            }
            let n = buf.len();
            med[cy * cw + cx] = nth(&mut buf, n / 2);
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let fy = ((y as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (ch - 1) as f32);
        let (y0, ty) = (fy.floor() as usize, fy - fy.floor());
        let y1 = (y0 + 1).min(ch - 1);
        for x in 0..w {
            let fx = ((x as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (cw - 1) as f32);
            let (x0, tx) = (fx.floor() as usize, fx - fx.floor());
            let x1 = (x0 + 1).min(cw - 1);
            let a = med[y0 * cw + x0] * (1.0 - tx) + med[y0 * cw + x1] * tx;
            let b = med[y1 * cw + x0] * (1.0 - tx) + med[y1 * cw + x1] * tx;
            out[y * w + x] = a * (1.0 - ty) + b * ty;
        }
    }
    out
}

/// `star_zone_from_layer` for a full-size picture: worked out on a copy boxed down to about 1,024 px across (the
/// zone is smooth), then brought back up, so a zoomed-in detail or a render isn't slowed by full-size blurs.
fn star_zone_full(picture: &[f32], starless: &[f32], w: usize, h: usize) -> Vec<f32> {
    let f = (w.max(h) / 1024).max(1);
    if f == 1 {
        return star_zone_from_layer(picture, starless, w, h, 1.0);
    }
    let (sw, sh) = (w / f, h / f);
    let boxed = |v: &[f32]| -> Vec<f32> {
        let mut out = vec![0f32; sw * sh * 3];
        for y in 0..sh {
            for x in 0..sw {
                let mut acc = [0f32; 3];
                for dy in 0..f {
                    for dx in 0..f {
                        let i = ((y * f + dy) * w + x * f + dx) * 3;
                        for c in 0..3 {
                            acc[c] += v[i + c];
                        }
                    }
                }
                for c in 0..3 {
                    out[(y * sw + x) * 3 + c] = acc[c] / (f * f) as f32;
                }
            }
        }
        out
    };
    let z = star_zone_from_layer(&boxed(picture), &boxed(starless), sw, sh, f as f32);
    // Back up to full size, bilinear.
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let fy = ((y as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, ty) = (fy.floor() as usize, fy - fy.floor());
        let y1 = (y0 + 1).min(sh - 1);
        for x in 0..w {
            let fx = ((x as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, tx) = (fx.floor() as usize, fx - fx.floor());
            let x1 = (x0 + 1).min(sw - 1);
            let a = z[y0 * sw + x0] * (1.0 - tx) + z[y0 * sw + x1] * tx;
            let b = z[y1 * sw + x0] * (1.0 - tx) + z[y1 * sw + x1] * tx;
            out[y * w + x] = a * (1.0 - ty) + b * ty;
        }
    }
    out
}

/// A separable Gaussian blur of one plane (edges held).
fn gauss_blur(v: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil() as isize;
    let kern: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = kern.iter().sum();
    let kern: Vec<f32> = kern.iter().map(|k| k / sum).collect();
    use rayon::prelude::*;
    let mut tmp = vec![0f32; v.len()];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut a = 0.0;
            for (i, k) in kern.iter().enumerate() {
                let xx = (x as isize + i as isize - r).clamp(0, w as isize - 1) as usize;
                a += k * v[y * w + xx];
            }
            row[x] = a;
        }
    });
    let mut out = vec![0f32; v.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut a = 0.0;
            for (i, k) in kern.iter().enumerate() {
                let yy = (y as isize + i as isize - r).clamp(0, h as isize - 1) as usize;
                a += k * tmp[yy * w + x];
            }
            row[x] = a;
        }
    });
    out
}

/**
 * One stretch per colour (Chris, 8 Dec): the mix on the stretched channels. Each channel's own stretch has
 * already put its sky at the same brightness and lifted its faint signal, so here no matching: only each
 * channel's Strength (its signal above its sky) and the palette.
 */
fn measure_mix_late(stretched: &[f32], w: usize, h: usize, p: &StretchParams) -> Mix {
    // Each line's sky: its darkest real background, not its median (Chris, 10 Dec: in a frame full of nebula,
    // like the Dwarf's C 20, the median is Ha nebula, so neutralising there left the dark gulf magenta). The
    // usual way (BackgroundNeutralization's reference on true sky, research "SHO processing with Hubble gold"):
    // each plane smoothed first (so grain, which differs from line to line, doesn't pull its dark end down),
    // then its 5th percentile. A frame with no dark sky (all nebula) then neutralises its faintest nebula.
    let med: [f32; 3] = std::array::from_fn(|c| {
        if w * h * 3 != stretched.len() || w < 16 || h < 16 {
            let mut s: Vec<f32> = sample(stretched, c).into_iter().filter(|x| x.is_finite()).collect();
            return med_mad(&mut s).0;
        }
        let plane: Vec<f32> = stretched.iter().skip(c).step_by(3).map(|v| if v.is_finite() { *v } else { 0.0 }).collect();
        let smooth = gauss_blur(&plane, w, h, (w.max(h) as f32 / 400.0).max(2.0));
        let mut s: Vec<f32> = smooth.iter().step_by(7).copied().collect();
        let n = s.len();
        nth(&mut s, n * 5 / 100)
    });
    // 0..2 (Chris, 9 Dec): above 1 lifts a line's signal above its sky (the sky itself is `med`, kept).
    let k: [f32; 3] = std::array::from_fn(|c| (p.nb_strength.get(c).copied().unwrap_or(100.0) / 100.0).clamp(0.0, 2.0));
    Mix { med, k, base: med[0], sho: p.nb_sho(), blend: p.nb_blend, above_only: true }
}

/// One stretch per colour: each channel's own standard stretch at the preset's brightness ("none" stays none).
fn measure_stretch_per_channel(rgb: &[f32], preset: &str) -> Stretch {
    match measure_stretch(rgb, if preset == "none" { "none" } else { "unlinked" }) {
        Stretch::Unlinked { ch, clip, .. } => Stretch::Unlinked { ch, clip, target: preset_target(preset) },
        s => s,
    }
}

/**
 * The Dynamic (blended) palette on stretched Ha, OIII, SII (0..1), our own code after the dynamic-palette idea
 * astro editors share (Chris, 8 Dec). A weight w(x) = x^(1-x) grows with brightness: SHO's red is SII where
 * OIII is bright and Ha where it's weak; green is Ha where Ha and OIII are both bright and OIII where they're
 * faint; blue is OIII. HOO: red Ha, green the same Ha/OIII blend, blue OIII. Bright stars (bright in every
 * filter) come out white; a weak OIII or SII no longer leaves the nebula one colour.
 */
fn blend_px(h: f32, o: f32, s: f32, sho: bool) -> [f32; 3] {
    let w = |x: f32| x.max(1e-6).powf(1.0 - x);
    let b = w(o * h);
    let g = b * h + (1.0 - b) * o;
    if sho {
        let a = w(o);
        [a * s + (1.0 - a) * h, g, o]
    } else {
        [h, g, o]
    }
}

/**
 * Hubble colours (Chris, 8 Dec) on a stretched Strict SHO picture, our own code after the usual "green to
 * gold, blue to teal" curves: each pixel's hue is moved, brightness kept. Greens and yellows (Ha-led) go
 * gold, cyans and blues (OIII-led) go teal; reds, magentas and greys stay. The two meet by mixing the gold
 * and the teal colour (not by turning the hue round through green), so no green rim between them. `vivid`
 * 0..100 is the colour's strength: 0 half the saturation, 50 as it is, 100 +40%. (Moving the hues only part
 * way gave a yellow-green cloud: tried 8 Dec.)
 */
#[cfg_attr(not(test), allow(dead_code))]
fn hubble_colours(rgb: &mut [f32], vivid: f32) {
    let v = vivid.clamp(0.0, 100.0);
    let amount = 1.0;
    let sat = if v >= 50.0 { 1.0 + (v - 50.0) / 50.0 * 0.4 } else { 0.5 + v / 100.0 };
    let smooth = |x: f32, a: f32, b: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // A colour of hue `h` (degrees) with saturation `s` and value `mx`.
    let from_hsv = |h: f32, s: f32, mx: f32| -> [f32; 3] {
        let hh = (h.rem_euclid(360.0)) / 60.0;
        let i = hh.floor() as i32 % 6;
        let f = hh - hh.floor();
        let (p, q, t) = (mx * (1.0 - s), mx * (1.0 - s * f), mx * (1.0 - s * (1.0 - f)));
        match i {
            0 => [mx, t, p],
            1 => [q, mx, p],
            2 => [p, mx, t],
            3 => [p, q, mx],
            4 => [t, p, mx],
            _ => [mx, p, q],
        }
    };
    for px in rgb.chunks_exact_mut(3) {
        let (r, g, b) = (px[0].max(0.0), px[1].max(0.0), px[2].max(0.0));
        let mx = r.max(g).max(b);
        let d = mx - r.min(g).min(b);
        if d <= 1e-6 || mx <= 0.0 {
            continue;
        }
        let h = 60.0
            * if mx == r {
                ((g - b) / d).rem_euclid(6.0)
            } else if mx == g {
                (b - r) / d + 2.0
            } else {
                (r - g) / d + 4.0
            };
        let s = ((d / mx) * sat).min(1.0);
        // After SCNR the Ha/SII greens sit nearer yellow-olive (C 20's arc at 48°): the gold band starts at 35°.
        let wg = smooth(h, 35.0, 55.0) * (1.0 - smooth(h, 120.0, 145.0)) * amount;
        let wt = smooth(h, 120.0, 145.0) * (1.0 - smooth(h, 235.0, 265.0)) * amount;
        let own = from_hsv(h, s, mx);
        // Hubble gold (Chris, 10 Dec: the most popular method, not one maker's look): plain orange and blue, the
        // usual "sulfur is orange, oxygen is blue" (NASA 2014; research "SHO processing with Hubble gold"). No
        // source gives angles: 30° and 210° are ours. Was 38° and a teal 188°.
        let gold = from_hsv(30.0, s, mx);
        let teal = from_hsv(210.0, s, mx);
        for c in 0..3 {
            px[c] = own[c] * (1.0 - wg - wt) + gold[c] * wg + teal[c] * wt;
        }
    }
}

/// SCNR, Average Neutral (Siril's "Remove Green Noise" type 0 / PixInsight's SCNR, research "SHO processing with
/// Hubble gold"): green held at most to the mean of red and blue, at `amount` (0..1: forum practice for SHO is
/// 0.25–0.5, "almost never 1"), with Preserve lightness on (each pixel's luminance kept, so Ha's detail doesn't dim).
fn scnr_average_neutral(rgb: &mut [f32], amount: f32) {
    let a = amount.clamp(0.0, 1.0);
    let lum = |p: &[f32]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    for q in rgb.chunks_exact_mut(3) {
        let before = lum(q);
        let g = q[1].min((q[0] + q[2]) * 0.5);
        q[1] += a * (g - q[1]);
        let after = lum(q);
        if after > 1e-6 && before > 0.0 {
            let k = (before / after).min(4.0);
            for v in q.iter_mut() {
                *v = (*v * k).min(1.0);
            }
        }
    }
}

/// SCNR's amount in Hubble gold (Chris, 10 Dec: "1"): full, as Siril's Remove Green Noise does with Average
/// Neutral (its amount only applies to the mask types). 0.5 left C 20 and the Horse Head olive-green.
const GOLD_SCNR: f32 = 1.0;

/// Hubble gold (Chris, 10 Dec: "scnr", the hue pushed further in Edit's mixer if wanted): SCNR, Average Neutral
/// (full) with Preserve lightness, exactly the Siril / PixInsight step (research "SHO processing with Hubble gold"),
/// then Vivid as plain saturation (Siril's Color Saturation; 0 as it is). No hue moves of our own.
fn hubble_gold(rgb: &mut [f32], vivid: f32) {
    scnr_average_neutral(rgb, GOLD_SCNR);
    saturation(rgb, vivid);
}

/// Saturation round each pixel's own grey (its mean), `vivid` 0..100 with 50 as it is: 0 half, 100 +40%
/// (the old Hubble colours' Vivid scale, so saved settings mean the same strength).
fn saturation(rgb: &mut [f32], vivid: f32) {
    let v = vivid.clamp(0.0, 100.0);
    let k = if v >= 50.0 { 1.0 + (v - 50.0) / 50.0 * 0.4 } else { 0.5 + v / 100.0 };
    if (k - 1.0).abs() < 1e-6 {
        return;
    }
    for q in rgb.chunks_exact_mut(3) {
        let m = (q[0] + q[1] + q[2]) / 3.0;
        for v in q.iter_mut() {
            *v = (m + (*v - m) * k).clamp(0.0, 1.0);
        }
    }
}

/// Remove green (SCNR, average neutral) on the stretched picture: green held at most to the mean of red and blue.
fn remove_green(rgb: &mut [f32]) {
    for q in rgb.chunks_exact_mut(3) {
        q[1] = q[1].min((q[0] + q[2]) * 0.5);
    }
}

// ---------------------------------------------------------------------------------------------
// Add Ha (Colour + Ha: Chris, 1 Dec): an Ha stack blended into the colour stack, as the Photoshop
// Ha-layer method does, on the linear data. Ha gets its own gradient removal and is matched to the
// colour stack's red (background level and the spread of its bright end), then goes into red by
// Classic (Normal at Strength, as an opacity) or Lighten (only where Ha is brighter). Where it goes:
// Blend If (Ha's own brightness range, and the colour stack's: both feathered, as Photoshop's
// split sliders) and Protect stars (a star mask from the colour stack). Extras: Ha detail (Ha's
// structure into green and blue as brightness too), Blue lift (pink Ha areas pulled toward
// magenta-white), Fix magenta stars (star cores' green raised to meet red and blue).
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct AddHa {
    /// The broadband picture's sky level per channel (`lines_clean`: only glow above what it shows goes in).
    sky: [f32; 3],
    /// Ha's own gradient (in the whole picture's coordinates), if gradient removal is on.
    gradient: Option<Gradient>,
    /// Ha matched to red: (ha - ha_med) * k + red_med.
    ha_med: f32,
    red_med: f32,
    k: f32,
    /// Blend If's brightness scale: a pixel's "display brightness" is mtf(0.05, (x - med) / span).
    ha_span: f32,
    base_med: f32,
    base_span: f32,
    /// Ha's noise above its sky, matched to red (for the Above sky mode's threshold).
    ha_sigma: f32,
    /// The other lines added (Add lines, Chris 9 Dec): OIII into green and blue, SII into red.
    oiii: Option<LineMatch>,
    sii: Option<LineMatch>,
    /// Starlight out for Ha (against red): as `LineMatch::cont` / `cmed`.
    ha_cont: f32,
    ha_cmed: f32,
}

/**
 * One added line (OIII or SII) matched to the broadband channel it goes into, as Add Ha matches Ha to red:
 * its own gradient taken off, its sky level and the spread of its bright end matched to the channel's, so
 * `(x - med) * k` is its signal above its own sky in the channel's units. `sigma`: its noise in those units.
 */
#[derive(Debug, Clone, Copy)]
struct LineMatch {
    gradient: Option<Gradient>,
    med: f32,
    k: f32,
    sigma: f32,
    /// Starlight out: the line less `cont` × (its broadband channel less that channel's sky `cmed`).
    cont: f32,
    cmed: f32,
}

/// Each added line's colour weights (red, green, blue): OIII 0 / 0.75 / 1.0 and Ha 1 / 0 / 0 (NightPhotons'
/// published weights); SII into red only (it's deep red, beside Ha: no source adds it anywhere else).
const OIII_RGB: [f32; 3] = [0.0, 0.75, 1.0];
const SII_RGB: [f32; 3] = [1.0, 0.0, 0.0];
/// SII's standard strength in natural colour: half of Ha's and OIII's (ours: no source gives one; Ha already
/// fills red, so SII mostly adds detail there).
const SII_STANDARD: f32 = 0.5;

/// The "only above the sky" weight (ours, after the published "add only above a threshold"): 0 within half
/// the line's noise of its sky, rising smoothly to 1 at twice its noise, so the sky never changes.
fn above_sky(e: f32, sigma: f32) -> f32 {
    let (a, b) = (0.5 * sigma, 2.0 * sigma);
    let t = ((e - a) / (b - a).max(1e-9)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/**
 * A line's signal above its sky for `lines_clean` (Broadband + HO): `smooth` is the same signal averaged over the HO's
 * grain. Faint (up to 2x its noise): the smoothed value, gated as `above_sky` gates; from 2x to 6x its noise it blends
 * into the pixel's own value, which is used as it is above that (the nebula's fine detail kept where it's well
 * measured). So the grain no longer turns the glow on and off pixel by pixel (17 Dec: 38-48% of faint-nebula pixels
 * got any glow, varying 1.3-1.6x).
 */
fn clean_signal(raw: f32, smooth: f32, sigma: f32) -> f32 {
    let s = smooth.max(0.0);
    let t = ((s - 2.0 * sigma) / (4.0 * sigma).max(1e-9)).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    (s + (raw - s) * t) * above_sky(s, sigma)
}

/// One plane of an interleaved three-plane block.
fn plane_of(v: &[f32], c: usize) -> Vec<f32> {
    v.chunks_exact(3).map(|q| q[c]).collect()
}

/// A line's own gradient, measured on the small copy and always taken off in full (Chris, 9 Dec: every
/// source removes each line's gradient before adding it; with Background off, or GraXpert on the colour
/// stack only, an OIII stack's glowing edges went in as a teal frame round the picture).
fn line_gradient(line: &[f32], w: usize, h: usize, p: &StretchParams) -> (Option<Gradient>, Vec<f32>) {
    let mut l3: Vec<f32> = line.iter().flat_map(|&x| [x, x, x]).collect();
    let gradient = measure_gradient(&l3, w, h, if p.lines_bg_done { 0.0 } else { 1.0 });
    if let Some(g) = &gradient {
        apply_gradient(g, &mut l3, w, h, &Geo::whole(w, h, w, h));
    }
    (gradient, mono(&l3))
}

/**
 * Starlight out (Chris, 9 Dec; continuum subtraction, research "Narrowband and broadband combine.md"): a line
 * filter also lets through some plain starlight, which the broadband channel already shows, so the line is
 * added less that share of the channel. The share is MEASURED ON STARS (stars are pure starlight: the method
 * SASpro documents; never from filter widths, which come out several times too small): each clean,
 * unsaturated star's light in the line over its light in channel `c`, each above its own local sky; the
 * median of at least 30 stars. None when too few stars can be measured (then nothing is taken out).
 */
fn starlight_k(colour: &[f32], line: &[f32], c: usize, w: usize, h: usize) -> Option<f32> {
    const R: i32 = 2;
    const RING: (i32, i32) = (4, 7);
    if w < 32 || h < 32 {
        return None;
    }
    let ch: Vec<f32> = colour.chunks_exact(3).map(|q| q[c]).collect();
    let bg = blur(&ch, w, h, 6);
    let mut res: Vec<f32> = ch.iter().zip(&bg).step_by((ch.len() / 200_000).max(1)).map(|(a, b)| a - b).collect();
    let (_, sig) = med_mad(&mut res);
    let top_c = ch.iter().copied().filter(|x| x.is_finite()).fold(0f32, f32::max);
    let top_l = line.iter().copied().filter(|x| x.is_finite()).fold(0f32, f32::max);
    let mut ratios = Vec::new();
    let m = (RING.1 + 1) as usize;
    for y in m..h - m {
        for x in m..w - m {
            let i = y * w + x;
            let v = ch[i];
            // A clear star (20 σ above the local sky), below the brightest (saturated) level in both stacks, the brightest
            // pixel round it.
            if !(v - bg[i] > 20.0 * sig) || v > 0.8 * top_c || line[i] > 0.8 * top_l {
                continue;
            }
            let mut peak = true;
            'n: for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    if (dy, dx) != (0, 0) && ch[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize] > v {
                        peak = false;
                        break 'n;
                    }
                }
            }
            if !peak {
                continue;
            }
            let (mut rc, mut rl) = (Vec::new(), Vec::new());
            let (mut fc, mut fl, mut n) = (0f32, 0f32, 0f32);
            for dy in -RING.1..=RING.1 {
                for dx in -RING.1..=RING.1 {
                    let d2 = dy * dy + dx * dx;
                    let j = (y as i32 + dy) as usize * w + (x as i32 + dx) as usize;
                    if d2 <= R * R {
                        fc += ch[j];
                        fl += line[j];
                        n += 1.0;
                    } else if d2 >= RING.0 * RING.0 && d2 <= RING.1 * RING.1 {
                        rc.push(ch[j]);
                        rl.push(line[j]);
                    }
                }
            }
            let (sc, sl) = (med_mad(&mut rc).0, med_mad(&mut rl).0);
            let (fc, fl) = (fc - n * sc, fl - n * sl);
            if fc > 0.0 && fl.is_finite() {
                ratios.push(fl / fc);
            }
        }
    }
    if ratios.len() < 30 {
        return None;
    }
    let k = med_mad(&mut ratios).0;
    (k.is_finite() && k > 0.0).then_some(k.min(2.0))
}

/// A line less its starlight (`cont` × channel above the channel's sky `cmed`).
fn less_starlight(l: f32, c: f32, cont: f32, cmed: f32) -> f32 {
    l - cont * (c - cmed)
}

/// A line matched to channel `c` of the colour picture (its sky and the spread of its bright end), with its
/// starlight out first when asked (`p.starlight_out`).
fn match_line(colour: &[f32], line: &[f32], c: usize, idx: usize, w: usize, h: usize, p: &StretchParams) -> LineMatch {
    let (gradient, l) = line_gradient(line, w, h, p);
    let mut cs = sample(colour, c);
    let (cmed, _) = med_mad(&mut cs);
    let step = (l.len() / 200_000).max(1);
    // The bright-end spread the match uses: as given (`line_spread`, starless lines), else the line's own as it
    // comes, with its stars (Broadband + HO, 17 Dec: measured AFTER Starlight out, a faint OIII left with almost
    // nothing bright was matched up 34x and the sky turned teal; before it, as with Starlight out off).
    let spread = |v: &[f32]| {
        let mut s: Vec<f32> = v.iter().step_by(step).copied().filter(|x| x.is_finite()).collect();
        let (med, _) = med_mad(&mut s);
        let n = s.len();
        nth(&mut s, n * 995 / 1000) - med
    };
    let given = p.line_spread.get(idx).copied().filter(|s| *s > 0.0);
    let raw_spread = if given.is_none() && p.starlight_out { Some(spread(&l)) } else { None };
    let cont = if p.starlight_out { starlight_k(colour, &l, c, w, h).unwrap_or(0.0) } else { 0.0 };
    let l: Vec<f32> = l.iter().zip(colour.chunks_exact(3)).map(|(&x, q)| less_starlight(x, q[c], cont, cmed)).collect();
    let mut ls: Vec<f32> = l.iter().step_by(step).copied().filter(|x| x.is_finite()).collect();
    let (med, mad) = med_mad(&mut ls);
    let n = ls.len();
    let hi = nth(&mut ls, n * 995 / 1000);
    let n = cs.len();
    let chi = nth(&mut cs, n * 995 / 1000);
    let k = ((chi - cmed) / given.or(raw_spread).unwrap_or(hi - med).max(1e-7)).clamp(0.05, 50.0);
    LineMatch { gradient, med, k, sigma: (mad * k).max(1e-9), cont, cmed }
}

/// A line's block (one plane) with its gradient taken off, as a block of the whole picture.
fn line_block(lines: &[f32], c: usize, g: &Option<Gradient>, w: usize, h: usize, geo: &Geo) -> Vec<f32> {
    let mut l3: Vec<f32> = lines.chunks_exact(3).flat_map(|q| [q[c], q[c], q[c]]).collect();
    if let Some(g) = g {
        apply_gradient(g, &mut l3, w, h, geo);
    }
    l3.chunks_exact(3).map(|q| q[0]).collect()
}

/// A display-like brightness 0..1 of a linear value, for Blend If's ranges (a strong fixed stretch).
fn bright(x: f32, med: f32, span: f32) -> f32 {
    mtf(0.05, ((x - med) / span.max(1e-7)).clamp(0.0, 1.0))
}

/// Blend If's weight for a brightness `b` (0..1) between feathered points `a0 ≤ a1 … b1 ≤ b0`
/// (as fractions): 0 below a0, rising to 1 at a1, 1 up to b1, falling to 0 at b0.
fn blend_if(b: f32, a0: f32, a1: f32, b1: f32, b0: f32) -> f32 {
    let up = if b <= a0 { 0.0 } else if b >= a1 { 1.0 } else { (b - a0) / (a1 - a0).max(1e-6) };
    // Inside the range first (17 Dec, measured on the PC: with the default top b1 = b0 = 100%, a pixel AT 100% was
    // tested against b0 first and got weight 0, so the brightest Ha, and any pixel where the broadband is at its
    // top, got no Ha at all while OIII still went in: hard grey-teal patches).
    let down = if b <= b1 { 1.0 } else if b >= b0 { 0.0 } else { (b0 - b) / (b0 - b1).max(1e-6) };
    up * down
}

/// The Ha stack as one channel (an RGB file's mean), interleaved RGB given → mono.
fn mono(v: &[f32]) -> Vec<f32> {
    v.chunks_exact(3).map(|p| (p[0] + p[1] + p[2]) / 3.0).collect()
}

/// Add Ha and Add lines, measured on the small copy: `lines` is the lines file's block (Ha, OIII, SII
/// interleaved; `p.lines_on` says which are there).
fn measure_add_ha(colour: &[f32], lines: &[f32], w: usize, h: usize, p: &StretchParams) -> AddHa {
    let ha_small = plane_of(lines, 0);
    // Ha's own gradient, as the colour stack's (the same strength).
    let (gradient, ha) = line_gradient(&ha_small, w, h, p);
    // Starlight out: Ha less its share of red (measured on the stars).
    let mut reds = sample(colour, 0);
    let ha_cmed = med_mad(&mut reds).0;
    let step = (ha.len() / 200_000).max(1);
    // Ha's bright-end spread for its match to red: as given (starless lines), else with Starlight out its own before
    // the starlight comes off (as `match_line`), else as it is after.
    let given = p.line_spread.first().copied().filter(|s| *s > 0.0);
    let raw_spread = (given.is_none() && p.starlight_out).then(|| {
        let mut s: Vec<f32> = ha.iter().step_by(step).copied().collect();
        let (med, _) = med_mad(&mut s);
        let n = s.len();
        nth(&mut s, n * 995 / 1000) - med
    });
    let ha_cont = if p.starlight_out && p.lines_on[0] { starlight_k(colour, &ha, 0, w, h).unwrap_or(0.0) } else { 0.0 };
    let ha: Vec<f32> = ha.iter().zip(colour.chunks_exact(3)).map(|(&x, q)| less_starlight(x, q[0], ha_cont, ha_cmed)).collect();
    let mut hs: Vec<f32> = ha.iter().step_by(step).copied().collect();
    let (ha_med, ha_mad) = med_mad(&mut hs);
    let n = hs.len();
    let ha_hi = nth(&mut hs, n * 995 / 1000);
    let mut rs = sample(colour, 0);
    let (red_med, _) = med_mad(&mut rs);
    let n = rs.len();
    let red_hi = nth(&mut rs, n * 995 / 1000);
    let k = ((red_hi - red_med) / given.or(raw_spread).unwrap_or(ha_hi - ha_med).max(1e-7)).clamp(0.05, 50.0);
    let mut hs999: Vec<f32> = ha.iter().step_by(step).map(|x| (x - ha_med) * k + red_med).collect();
    let n = hs999.len();
    let ha_span = nth(&mut hs999, n * 999 / 1000) - red_med;
    let mut lum: Vec<f32> = colour.chunks_exact(3).step_by(step).map(|q| (q[0] + q[1] + q[2]) / 3.0).collect();
    let (base_med, _) = med_mad(&mut lum);
    let n = lum.len();
    let base_span = nth(&mut lum, n * 999 / 1000) - base_med;
    let oiii = p.lines_on[1].then(|| match_line(colour, &plane_of(lines, 1), 1, 1, w, h, p));
    let sii = p.lines_on[2].then(|| match_line(colour, &plane_of(lines, 2), 0, 2, w, h, p));
    let sky: [f32; 3] = std::array::from_fn(|c| med_mad(&mut sample(colour, c)).0);
    AddHa { sky, gradient, ha_med, red_med, k, ha_span: ha_span.max(1e-6), base_med, base_span: base_span.max(1e-6), ha_sigma: (ha_mad * k).max(1e-9), oiii, sii, ha_cont, ha_cmed }
}

/// A soft star mask (0..1) of a block: compact spots brighter than their surroundings (the luminance
/// against a blur of ~4 full-size pixels, above 4 σ of the noise), grown a little and feathered.
fn star_mask(rgb: &[f32], w: usize, h: usize, geo: &Geo, sigma_full: f32) -> Vec<f32> {
    let lum: Vec<f32> = rgb.chunks_exact(3).map(|p| (p[0] + p[1] + p[2]) / 3.0).collect();
    let r = ((4.0 / geo.scale).round() as usize).max(1);
    let bg = blur(&lum, w, h, r);
    let thr = 4.0 * sigma_full / geo.scale.max(1.0);
    let raw: Vec<f32> = lum.iter().zip(&bg).map(|(l, b)| ((l - b - thr) / (thr.max(1e-7) * 2.0)).clamp(0.0, 1.0)).collect();
    // Grow and feather: a blur, then lifted so the halo is covered.
    blur(&raw, w, h, ((2.0 / geo.scale).round() as usize).max(1)).into_iter().map(|m| (m * 3.0).min(1.0)).collect()
}

/// Add Ha and Add lines on a block: `lines` is the lines file's block (Ha, OIII, SII interleaved).
#[allow(clippy::too_many_arguments)]
fn apply_add_ha(a: &AddHa, rgb: &mut [f32], lines: &[f32], w: usize, h: usize, geo: &Geo, p: &StretchParams, noise: [f32; 3]) {
    let ha_on = p.lines_on[0];
    // Starlight out reads the broadband picture as it is before any line goes in.
    let base_rgb = rgb.to_vec();
    let ha: Vec<f32> = if ha_on {
        line_block(lines, 0, &a.gradient, w, h, geo)
            .into_iter()
            .zip(base_rgb.chunks_exact(3))
            .map(|(x, q)| ((less_starlight(x, q[0], a.ha_cont, a.ha_cmed) - a.ha_med) * a.k + a.red_med).max(0.0))
            .collect()
    } else {
        Vec::new()
    };
    // OIII's starlight is against green, SII's against red (their channels).
    let other = |m: &Option<LineMatch>, plane: usize, ch: usize| {
        m.as_ref().map(|m| line_block(lines, plane, &m.gradient, w, h, geo).into_iter().zip(base_rgb.chunks_exact(3)).map(|(x, q)| less_starlight(x, q[ch], m.cont, m.cmed)).collect::<Vec<f32>>())
    };
    let (oiii, sii) = (other(&a.oiii, 1, 1), other(&a.sii, 2, 0));
    // Above sky (Chris, 9 Dec, every Combine case): Ha's signal above its own sky added into red at its
    // line strength, so the sky never changes; Classic and Lighten as before.
    let above = p.ha_mode == "above";
    let amount = |i: usize| (p.line_amount.get(i).copied().unwrap_or(100.0) / 100.0).clamp(0.0, 2.0);
    let strength = if above { amount(0) } else { (p.ha_strength / 100.0).clamp(0.0, 1.0) };
    let protect = (p.ha_protect / 100.0).clamp(0.0, 1.0);
    let detail = (p.ha_detail / 100.0).clamp(0.0, 1.0);
    let blue = (p.ha_blue / 100.0).clamp(0.0, 1.0);
    let fix = (p.fix_magenta / 100.0).clamp(0.0, 1.0);
    let f = |i: usize| (p.ha_blend_if.get(i).copied().unwrap_or(0.0) / 100.0).clamp(0.0, 1.0);
    let (ha_a0, ha_a1, ha_b1, ha_b0) = (f(0), f(1).max(f(0)), f(2).max(f(1)), f(3).max(f(2)));
    let (base_b1, base_b0) = (f(4), f(5).max(f(4)));
    let mask = if protect > 0.0 || fix > 0.0 { star_mask(rgb, w, h, geo, noise[1]) } else { vec![0.0; w * h] };
    let (s_o, s_s) = (amount(1), amount(2) * SII_STANDARD);
    // Clean lines (Broadband + HO): each line's signal above its sky, smoothed over the HO's grain.
    let clean = p.lines_clean;
    let r_smooth = ((p.lines_grain.max(1.0) / geo.scale.max(1e-3)).round() as usize).max(1);
    let smooth = |e: Vec<f32>| if clean { blur(&e, w, h, r_smooth) } else { Vec::new() };
    let oiii_s = smooth(oiii.as_ref().zip(a.oiii.as_ref()).map(|(l, m)| l.iter().map(|x| (x - m.med) * m.k).collect()).unwrap_or_default());
    let ha_s = smooth(if ha_on { ha.iter().map(|x| x - a.red_med).collect() } else { Vec::new() });
    for (i, q) in rgb.chunks_exact_mut(3).enumerate() {
        let keep = 1.0 - protect * mask[i];
        let shown = &base_rgb[i * 3..i * 3 + 3];
        // OIII and SII: each one's signal above its own sky, at its strength, into its colours.
        for (m, l, s, wts, sm) in [(&a.oiii, &oiii, s_o, OIII_RGB, &oiii_s), (&a.sii, &sii, s_s, SII_RGB, &Vec::new())] {
            if let (Some(m), Some(l)) = (m, l) {
                let raw = ((l[i] - m.med) * m.k).max(0.0);
                if clean && !sm.is_empty() {
                    let e = clean_signal(raw, sm[i], m.sigma);
                    for c in 0..3 {
                        let shown_above = if p.lines_lighten { (shown[c] - a.sky[c]).max(0.0) } else { 0.0 };
                        q[c] += (s * e * wts[c] * keep - shown_above).max(0.0);
                    }
                } else {
                    let add = s * raw * above_sky(raw, m.sigma) * keep;
                    for c in 0..3 {
                        q[c] += add * wts[c];
                    }
                }
            }
        }
        if ha_on {
            let hv = ha[i];
            let base = (q[0] + q[1] + q[2]) / 3.0;
            let wgt = strength
                * blend_if(bright(hv, a.red_med, a.ha_span), ha_a0, ha_a1, ha_b1, ha_b0)
                * blend_if(bright(base, a.base_med, a.base_span), 0.0, 0.0, base_b1, base_b0)
                * keep;
            let r0 = q[0];
            if above && clean && !ha_s.is_empty() {
                let e = clean_signal((hv - a.red_med).max(0.0), ha_s[i], a.ha_sigma);
                let shown_above = if p.lines_lighten { (shown[0] - a.sky[0]).max(0.0) } else { 0.0 };
                q[0] = r0 + (wgt * e - shown_above).max(0.0);
            } else if above {
                let e = hv - a.red_med;
                q[0] = r0 + wgt * e.max(0.0) * above_sky(e, a.ha_sigma);
            } else {
                let target = if p.ha_mode == "lighten" { r0.max(hv) } else { hv };
                q[0] = r0 + (target - r0) * wgt;
            }
            let added = (q[0] - r0).max(0.0);
            // Ha detail: its structure as brightness too (into green and blue, as a luminance layer would).
            if detail > 0.0 {
                q[1] += added * detail * 0.5;
                q[2] += added * detail * 0.5;
            }
            // Blue lift: pink Ha areas toward magenta-white rather than deep red.
            if blue > 0.0 {
                q[2] += added * blue * 0.35;
            }
        }
        // Fix magenta stars: in star cores, green raised toward the lower of red and blue.
        if fix > 0.0 && mask[i] > 0.0 {
            let floor = q[0].min(q[2]);
            if floor > q[1] {
                q[1] += (floor - q[1]) * fix * mask[i];
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 4. Denoise
// ---------------------------------------------------------------------------------------------

/// A box blur of one channel (`r` px), run three times: close to a Gaussian.
fn blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = src.to_vec();
    let mut b = vec![0f32; src.len()];
    let r = r.min(w.saturating_sub(1)).min(h.saturating_sub(1)).max(1);
    for _ in 0..3 {
        for y in 0..h {
            let row = &a[y * w..(y + 1) * w];
            let mut s: f32 = row[..=r.min(w - 1)].iter().sum::<f32>() + row[0] * r as f32;
            for x in 0..w {
                b[y * w + x] = s / (2 * r + 1) as f32;
                s += row[(x + r + 1).min(w - 1)] - row[x.saturating_sub(r)];
            }
        }
        for x in 0..w {
            let mut s: f32 = (0..=r.min(h - 1)).map(|y| b[y * w + x]).sum::<f32>() + b[x] * r as f32;
            for y in 0..h {
                a[y * w + x] = s / (2 * r + 1) as f32;
                s += b[(y + r + 1).min(h - 1) * w + x] - b[y.saturating_sub(r) * w + x];
            }
        }
    }
    a
}

/**
 * Noise reduction on the linear data (`amount` 0..1): each channel blended toward a blurred copy where
 * it differs by about the noise (the background's grain), kept where it differs by much more (stars,
 * edges, nebula detail). The blur's size is set in full-size pixels, so a 100% crop and the final
 * render match; the preview, smaller, shows it scaled down.
 */
fn denoise_radius(amount: f32, geo: &Geo) -> usize {
    let r_full = (geo.full_long / 1600.0) * (1.0 + amount * 2.0);
    (r_full / geo.scale).round().max(1.0) as usize
}

/// The noise each channel shows against denoise's blur, at full size (from a 512 px patch in the
/// middle of the full-size picture), so every block uses the same threshold.
#[allow(clippy::too_many_arguments)]
fn measure_noise(full: &[f32], fw: usize, fh: usize, amount: f32, colour: &Colour, hoo: Option<&Hoo>, hoo_colour: Option<&Colour>, mix: Option<&Mix>, grad: Option<&Gradient>) -> [f32; 3] {
    let (pw, ph) = (fw.min(512), fh.min(512));
    let (x0, y0) = ((fw - pw) / 2, (fh - ph) / 2);
    let mut v = vec![0f32; pw * ph * 3];
    for y in 0..ph {
        let from = ((y0 + y) * fw + x0) * 3;
        v[y * pw * 3..(y + 1) * pw * 3].copy_from_slice(&full[from..from + pw * 3]);
    }
    let geo = Geo { x0: x0 as f64 / fw as f64, y0: y0 as f64 / fh as f64, sx: 1.0 / fw as f64, sy: 1.0 / fh as f64, scale: 1.0, full_long: fw.max(fh) as f32 };
    if let Some(g) = grad {
        apply_gradient(g, &mut v, pw, ph, &geo);
    }
    if let Some(m) = mix {
        apply_mix(m, &mut v);
    }
    apply_colour(colour, &mut v);
    if let Some(hh) = hoo {
        apply_hoo(hh, &mut v);
    }
    if let Some(c2) = hoo_colour {
        apply_colour(c2, &mut v);
    }
    let r = denoise_radius(amount, &geo);
    let mut sig = [1e-7f32; 3];
    for c in 0..3 {
        let ch: Vec<f32> = v.iter().skip(c).step_by(3).copied().collect();
        let sm = blur(&ch, pw, ph, r);
        let mut diff: Vec<f32> = ch.iter().zip(&sm).map(|(a, b)| a - b).collect();
        sig[c] = med_mad(&mut diff).1;
    }
    sig
}

fn denoise(rgb: &mut [f32], w: usize, h: usize, amount: f32, geo: &Geo, sigma_full: [f32; 3]) {
    if amount <= 0.0 || w < 4 || h < 4 {
        return;
    }
    let r = denoise_radius(amount, geo);
    for c in 0..3 {
        let ch: Vec<f32> = rgb.iter().skip(c).step_by(3).copied().collect();
        let sm = blur(&ch, w, h, r);
        // A smaller copy's noise is averaged down by its size (box-averaged pixels): scale the threshold.
        let k = (2.5 * sigma_full[c] / geo.scale.max(1.0)).max(1e-7);
        for (i, (&v, &s)) in ch.iter().zip(&sm).enumerate() {
            let d = (v - s) / k;
            rgb[i * 3 + c] = v + (s - v) * (-d * d).exp() * amount;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 5. Stretch and Levels
// ---------------------------------------------------------------------------------------------

fn mtf(m: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    ((m - 1.0) * x) / ((2.0 * m - 1.0) * x - m)
}


/// Where a lifted brightness starts to ease into white; below it a lift is exactly as set.
const EASE_FROM: f32 = 0.5;

/**
 * Highlight protection (Chris, 27 Dec: Ha and OIII up cut M 42's core off at flat white, gone from the 32-bit
 * TIFF too): a value `y` brightened by a slider, eased into white instead of cut off there. `top` is what the
 * same lift makes of white itself (above 1: the lift would clip). Up to `EASE_FROM` nothing changes; from there
 * a smooth curve (the same slope where it starts) reaches 1 only at `top`, so what was apart stays apart.
 */
fn ease_white(y: f32, top: f32) -> f32 {
    if top <= 1.0 || y <= EASE_FROM {
        return y;
    }
    let s = (top - EASE_FROM) / (1.0 - EASE_FROM);
    let u = ((y - EASE_FROM) / (top - EASE_FROM)).min(1.0);
    EASE_FROM + (1.0 - EASE_FROM) * s * u / (1.0 + (s - 1.0) * u)
}

/// `x` lifted `k` times above `sky` only, eased into white.
fn lift_above(x: f32, sky: f32, k: f32) -> f32 {
    if x > sky {
        ease_white(sky + k * (x - sky), sky + k * (1.0 - sky)).min(1.0)
    } else {
        x
    }
}

/**
 * The six presets, all the standard STF (Chris, 7 Dec: "as close to standard as possible"): Normal is
 * STF linked (each channel's median and noise averaged into one black point and midtones for all three,
 * so the colour Auto balance set is kept), Unlinked is STF per channel (takes a cast out, shifts
 * colours), Gentle / Aggressive / Deep only move the target sky brightness, and Keep colours is the
 * colour-preserving arcsinh stretch on brightness, set to Normal's sky brightness.
 */
#[derive(Debug, Clone)]
enum Stretch {
    None,
    /// Per channel: its sky (median) and noise (normalised MAD); the shadows clip and the target sky.
    Unlinked { ch: [(f32, f32); 3], clip: f32, target: f32 },
    /// The channels' sky and noise averaged.
    Linked { med: f32, mad: f32, clip: f32, target: f32, colours: bool },
}

const STF_CLIP: f32 = -2.8;

/// The sky brightness a preset aims for.
fn preset_target(preset: &str) -> f32 {
    match preset {
        "gentle" => 0.15,
        "aggressive" => 0.30,
        "deep" => 0.35,
        _ => 0.25,
    }
}

fn measure_stretch(rgb: &[f32], preset: &str) -> Stretch {
    if preset == "none" {
        return Stretch::None;
    }
    let target = preset_target(preset);
    let stats: Vec<(f32, f32)> = (0..3)
        .map(|c| {
            let (med, mad) = med_mad(&mut sample(rgb, c));
            (med, if mad > 0.0 { mad } else { 0.001 })
        })
        .collect();
    if preset == "unlinked" {
        return Stretch::Unlinked { ch: [stats[0], stats[1], stats[2]], clip: STF_CLIP, target };
    }
    let med = stats.iter().map(|s| s.0).sum::<f32>() / 3.0;
    let mad = stats.iter().map(|s| s.1).sum::<f32>() / 3.0;
    Stretch::Linked { med, mad, clip: STF_CLIP, target, colours: preset == "colours" }
}

/// Arcsinh's strength (beta) that brings `x` to `y`: asinh(beta x) / asinh(beta) = y (bisection).
fn asinh_beta(x: f32, y: f32) -> f32 {
    let x = x.clamp(1e-6, 0.999) as f64;
    let y = (y.clamp(1e-4, 0.999) as f64).max(x);
    let f = |b: f64| (b * x).asinh() / b.asinh() - y;
    let (mut lo, mut hi) = (1e-6f64, 1e7f64);
    if f(hi) < 0.0 {
        return hi as f32;
    }
    for _ in 0..100 {
        let mid = (lo * hi).sqrt();
        if f(mid) > 0.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    ((lo * hi).sqrt()) as f32
}

/**
 * The Blacks / Mids / Whites sliders (0..100) around the preset's standard at 50 (Chris, 7 Dec: "standard
 * in the middle for all 3"). Blacks: the shadows clip, from -8 noise below the sky (0) through the
 * preset's -2.8 (50) to the sky itself (100): up is darker. Mids: the target sky brightness, a quarter
 * of the preset's (0) to four times it (100): up is brighter. Whites: the top, 200% (0) through 100%
 * (50) to 50% (100): up brightens the bright parts.
 */
fn slider_clip(clip: f32, v: f32) -> f32 {
    let v = v.clamp(0.0, 100.0);
    if v <= 50.0 {
        -8.0 + (v / 50.0) * (clip + 8.0)
    } else {
        clip + ((v - 50.0) / 50.0) * (0.0 - clip)
    }
}

fn slider_target(target: f32, v: f32) -> f32 {
    (target * 2f32.powf((v.clamp(0.0, 100.0) - 50.0) / 25.0)).clamp(0.005, 0.9)
}

/// Whites act on the stretched picture (Chris, 7 Dec: on the linear data they did nothing, as only star
/// cores are that bright there): the output divided by 1.4 (0) .. 1 (50) .. 0.6 (100), eased into white (`ease_white`).
fn slider_white_gain(v: f32) -> f32 {
    let v = v.clamp(0.0, 100.0);
    let t = if v >= 50.0 { 1.0 - 0.4 * (v - 50.0) / 50.0 } else { 1.0 + 0.4 * (50.0 - v) / 50.0 };
    1.0 / t
}

/// One channel through the standard transfer: black point `c0`, top, and the midtones that put `sky` at `target`.
fn stf_px(v: f32, c0: f32, top: f32, m: f32) -> f32 {
    mtf(m, ((v - c0) / (top - c0).max(1e-6)).clamp(0.0, 1.0))
}

/// The stretch with the sliders (50, 50, 50: the preset as standard).
fn stretch_with_levels(s: &Stretch, rgb: &[f32], blacks: f32, mids: f32, whites: f32) -> Vec<f32> {
    let gain = slider_white_gain(whites);
    let mut out = stretch_core(s, rgb, blacks, mids);
    if gain != 1.0 {
        for x in out.iter_mut() {
            *x = ease_white(*x * gain, gain).min(1.0);
        }
    }
    out
}

fn stretch_core(s: &Stretch, rgb: &[f32], blacks: f32, mids: f32) -> Vec<f32> {
    let top = 1.0f32;
    match s {
        Stretch::None => rgb.iter().map(|v| (v / top).clamp(0.0, 1.0)).collect(),
        Stretch::Unlinked { ch, clip, target } => {
            let k = slider_clip(*clip, blacks);
            let t = slider_target(*target, mids);
            let per: Vec<(f32, f32)> = ch
                .iter()
                .map(|&(med, mad)| {
                    // Mids set from the preset's own black point, so Blacks then really darkens (Chris, 7 Dec:
                    // "down doesn't make the image black"); otherwise the sky is held at Mids' brightness.
                    let c_std = (med + clip * mad).clamp(0.0, 0.99);
                    let c0 = (med + k * mad).clamp(0.0, 0.99);
                    (c0, mtf(t, ((med - c_std) / (top - c_std).max(1e-6)).clamp(1e-6, 1.0)))
                })
                .collect();
            rgb.iter().enumerate().map(|(i, v)| stf_px(*v, per[i % 3].0, top, per[i % 3].1)).collect()
        }
        Stretch::Linked { med, mad, clip, target, colours } => {
            let c0 = (med + slider_clip(*clip, blacks) * mad).clamp(0.0, 0.99);
            let t = slider_target(*target, mids);
            let span = (top - c0).max(1e-6);
            // Mids from the preset's own black point (see Unlinked above), applied with the slider's.
            let c_std = (med + clip * mad).clamp(0.0, 0.99);
            let xs = ((med - c_std) / (top - c_std).max(1e-6)).clamp(1e-6, 1.0);
            let m = mtf(t, xs);
            let beta = colours.then(|| asinh_beta(xs, t));
            let mut out = vec![0f32; rgb.len()];
            for (o, p) in out.chunks_exact_mut(3).zip(rgb.chunks_exact(3)) {
                match beta {
                    None => {
                        for c in 0..3 {
                            o[c] = stf_px(p[c], c0, top, m);
                        }
                    }
                    Some(beta) => {
                        let x: [f32; 3] = std::array::from_fn(|c| ((p[c] - c0) / span).max(0.0));
                        let l = (x[0] + x[1] + x[2]) / 3.0;
                        let kk = if l > 1e-7 { (beta * l).asinh() / beta.asinh() / l } else { 0.0 };
                        for c in 0..3 {
                            o[c] = (x[c] * kk).clamp(0.0, 1.0);
                        }
                    }
                }
            }
            out
        }
    }
}

/// The preset as standard (all three sliders at 50).
/// Blacks, Mids and Whites on HOO / Hubble, which is stretched already (`hoo`): Blacks moves the black
/// point (down darker: the sky toward black at 0, lifted at 100), Mids moves the sky's brightness as the
/// stretch's Mids does, Whites the same gain. 50, 50, 50 leaves it as it is.
fn done_levels(v: &[f32], sky: f32, black: f32, mids: f32, whites: f32) -> Vec<f32> {
    // `black` is the Rust-side scale (100 − the slider): above 50 darker.
    let lo = sky * ((black - 50.0) / 50.0).clamp(-1.0, 1.0) * 0.9;
    let span = (1.0 - lo).max(1e-6);
    let sky_now = ((sky - lo) / span).clamp(1e-4, 0.9999);
    let want = slider_target(sky_now, mids);
    let m = mtf(want, sky_now);
    let gain = slider_white_gain(whites);
    v.iter().map(|&x| ease_white(mtf(m, ((x - lo) / span).clamp(0.0, 1.0)) * gain, gain).min(1.0)).collect()
}

fn apply_stretch(s: &Stretch, rgb: &[f32]) -> Vec<f32> {
    stretch_with_levels(s, rgb, 50.0, 50.0, 50.0)
}

/// The sliders a preset sets: always the standard, 50 each.
fn stretch_levels(_s: &Stretch) -> (f32, f32) {
    (0.5, 50.0)
}

/// Levels on a stretched picture: black and white points (% of the range), then the midtones balance.
fn levels(v: &mut [f32], black: f32, midtones: f32, white: f32) {
    let lo = (black / 100.0).clamp(0.0, 0.99);
    let hi = (white / 100.0).max(lo + 0.001);
    for x in v.iter_mut() {
        *x = mtf(midtones, ((*x - lo) / (hi - lo)).clamp(0.0, 1.0));
    }
}

// ---------------------------------------------------------------------------------------------
// 6. Stars (after the stretch, as AstroWizard: Chris, 1 Dec)
// ---------------------------------------------------------------------------------------------

/**
 * The stretched picture split by StarNet 2 into starless and stars (stars = what screens back onto the
 * starless to give the original: 1 - (1 - full) / (1 - starless)), the starless one pushed (Nebula:
 * brightness and saturation), the stars put back at `strength` with their colour scaled, by screen
 * ("exact", so cores don't clip) or a softer blend over bright nebula.
 */
fn stars_back(full: &[f32], starless: &[f32], p: &StretchParams) -> Vec<f32> {
    star_layers(full, starless, p).0
}

/**
 * The combined picture, and the two layers it's made of (for the optional three-file save, Chris 1 Dec):
 * the processed starless picture (Nebula applied) and the star layer (Stars strength and Colour
 * applied, on black), so screening the stars onto the nebula in Photoshop gives the combined one
 * (exactly, with the Exact blend).
 */
fn star_layers(full: &[f32], starless: &[f32], p: &StretchParams) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let k = (p.stars / 100.0).clamp(0.0, 1.5);
    let boost = p.nebula / 100.0;
    let sat = 1.0 + p.star_colour / 100.0;
    let amount_t = ((100.0 - p.star_amount.clamp(0.0, 100.0)) / 100.0) * 0.4;
    let size_g = 1.0 + ((100.0 - p.star_size.clamp(0.0, 100.0)) / 100.0) * 2.0;
    let mut out = vec![0f32; full.len()];
    let mut nebula = vec![0f32; full.len()];
    let mut stars = vec![0f32; full.len()];
    for (i, (f, s)) in full.chunks_exact(3).zip(starless.chunks_exact(3)).enumerate() {
        let o = &mut out[i * 3..i * 3 + 3];
        // The nebula: brighter (a gentle lift) and more saturated.
        let l = (s[0] + s[1] + s[2]) / 3.0;
        let mut neb = [0f32; 3];
        for c in 0..3 {
            let lifted = s[c] + boost * 0.5 * s[c] * (1.0 - s[c]);
            neb[c] = (l + (lifted - l) * (1.0 + boost)).clamp(0.0, 1.0);
        }
        let mut st = [0f32; 3];
        for c in 0..3 {
            st[c] = (1.0 - (1.0 - f[c]) / (1.0 - s[c]).max(1e-4)).clamp(0.0, 1.0);
        }
        let mut sl = (st[0] + st[1] + st[2]) / 3.0;
        // Amount: a threshold under the stars (faint ones and halo edges go first); Size: a power on the rest
        // (the edge drops faster than the core, so each star looks smaller). Colour kept.
        if (amount_t > 0.0 || size_g != 1.0) && sl > 1e-6 {
            let l2 = (((sl - amount_t) / (1.0 - amount_t)).max(0.0)).powf(size_g);
            let r = l2 / sl;
            for c in 0..3 {
                st[c] *= r;
            }
            sl = l2;
        }
        for c in 0..3 {
            let star = ((sl + (st[c] - sl) * sat) * k).clamp(0.0, 1.0);
            o[c] = if p.blend == "soft" { (neb[c] + star * (1.0 - neb[c]) * (1.0 - neb[c])).clamp(0.0, 1.0) } else { 1.0 - (1.0 - neb[c]) * (1.0 - star) };
            nebula[i * 3 + c] = neb[c];
            stars[i * 3 + c] = star;
        }
    }
    (out, nebula, stars)
}

// ---------------------------------------------------------------------------------------------
// The plan: everything measured once (on the preview's small copy), applied to any block
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Plan {
    gradient: Option<Gradient>,
    mix: Option<Mix>,
    colour: Colour,
    hoo: Option<Hoo>,
    hoo_colour: Option<Colour>,
    stretch: Stretch,
    noise: [f32; 3],
    add_ha: Option<AddHa>,
    /// HOO / Hubble made and stretched already (`hoo`): its sky brightness, for Blacks and Mids.
    done_sky: Option<f32>,
    /// One stretch per colour: the mix, on the stretched channels.
    mix_late: Option<Mix>,
}

impl Plan {
    /// Mono narrowband, mixed either way (Remove green applies).
    fn narrowband(&self) -> bool {
        self.mix.is_some() || self.mix_late.is_some()
    }
}

/// The stretch with the Levels sliders, as the panel has them.
fn stretch_out(s: &Stretch, v: &[f32], p: &StretchParams) -> Vec<f32> {
    if p.levels_abs {
        stretch_with_levels(s, v, p.black, p.midtones, p.white)
    } else {
        let mut o = apply_stretch(s, v);
        levels(&mut o, p.black, p.midtones, p.white);
        o
    }
}

/// Measures every step on the small copy, in order (each on the previous step's result).
fn measure(small: &[f32], ha_small: Option<&[f32]>, w: usize, h: usize, full: &[f32], full_w: usize, full_h: usize, p: &StretchParams) -> Plan {
    let geo = Geo::whole(w, h, full_w, full_h);
    let mut v = small.to_vec();
    let gradient = measure_gradient(&v, w, h, p.gradient / 100.0);
    if let Some(g) = &gradient {
        apply_gradient(g, &mut v, w, h, &geo);
    }
    // Mono narrowband: the channels matched and put into the palette, then (as a dual-band stack) only the
    // background made neutral: star colour means which filter, not a white balance.
    // One stretch per colour: nothing mixed (or balanced) here; the channels stay apart until after the stretch.
    let mix = if p.nb_on() && !p.nb_late() {
        let m = measure_mix(&v, p);
        apply_mix(&m, &mut v);
        Some(m)
    } else {
        None
    };
    let (colour, hoo, hoo_colour) = if p.palette == "done" {
        // HOO / Hubble already made and stretched (`hoo::run`): nothing more on its colour.
        (Colour::none(), None, None)
    } else if p.nb_late() {
        (Colour::none(), None, None)
    } else if mix.is_some() {
        let c = measure_colour(&v, false);
        apply_colour(&c, &mut v);
        (c, None, None)
    } else if p.palette == "hoo" || p.palette == "hubble" {
        let c = measure_colour(&v, false);
        apply_colour(&c, &mut v);
        let hh = measure_hoo(&v);
        apply_hoo(&hh, &mut v);
        let c2 = measure_colour(&v, false);
        apply_colour(&c2, &mut v);
        (c, Some(hh), Some(c2))
    } else if p.balance {
        let c = Colour { vivid: p.vivid.clamp(1.0, 3.0), ..measure_colour(&v, true) };
        apply_colour(&c, &mut v);
        (c, None, None)
    } else if p.preview_neutral {
        // On screen only: the sky's channels level (no white balance on the stars).
        let c = measure_colour(&v, false);
        apply_colour(&c, &mut v);
        (c, None, None)
    } else {
        (Colour::none(), None, None)
    };
    // The noise at full size: denoise's threshold, and Add Ha's star mask's.
    let ha_on = ha_small.is_some() && !p.palette.starts_with("hoo") && !p.nb_on();
    let noise = if p.denoise > 0.0 || ha_on {
        measure_noise(full, full_w, full_h, (p.denoise / 100.0).max(0.3), &colour, hoo.as_ref(), hoo_colour.as_ref(), mix.as_ref(), gradient.as_ref())
    } else {
        [1e-7; 3]
    };
    let add_ha = match ha_small {
        Some(hs) if ha_on => {
            let a = measure_add_ha(&v, hs, w, h, p);
            apply_add_ha(&a, &mut v, hs, w, h, &geo, p, noise);
            Some(a)
        }
        _ => None,
    };
    denoise(&mut v, w, h, p.denoise / 100.0, &geo, noise);
    let (stretch, done_sky, mix_late) = if p.palette == "done" {
        let mut l: Vec<f32> = v.chunks_exact(3).step_by((v.len() / 3 / 200_000).max(1)).map(|q| (q[0] + q[1] + q[2]) / 3.0).collect();
        let n = l.len();
        (Stretch::None, Some(nth(&mut l, n / 2)), None)
    } else if p.nb_late() {
        let s = measure_stretch_per_channel(&v, &p.preset);
        let m = measure_mix_late(&stretch_out(&s, &v, p), w, h, p);
        (s, None, Some(m))
    } else {
        (measure_stretch(&v, &p.preset), None, None)
    };
    Plan { gradient, mix, colour, hoo, hoo_colour, stretch, noise, add_ha, done_sky, mix_late }
}

/// The plan applied to a block of linear pixels: the stretched picture (before stars).
fn apply(plan: &Plan, px: &[f32], ha: Option<&[f32]>, w: usize, h: usize, geo: &Geo, p: &StretchParams) -> Vec<f32> {
    apply_z(plan, px, ha, w, h, geo, p, None)
}

/// `apply` with the zone round the stars where line lifts stay off, made from StarNet's star layer
/// (`star_zone_from_layer`); None: guessed from the picture's brightness (`star_zone`).
#[allow(clippy::too_many_arguments)]
fn apply_z(plan: &Plan, px: &[f32], ha: Option<&[f32]>, w: usize, h: usize, geo: &Geo, p: &StretchParams, zone: Option<&[f32]>) -> Vec<f32> {
    let mut v = px.to_vec();
    if let Some(g) = &plan.gradient {
        apply_gradient(g, &mut v, w, h, geo);
    }
    if let Some(m) = &plan.mix {
        apply_mix(m, &mut v);
    }
    if plan.colour.gain != [1.0; 3] || plan.colour.offset != [0.0; 3] {
        apply_colour(&plan.colour, &mut v);
    }
    if let Some(hh) = &plan.hoo {
        apply_hoo(hh, &mut v);
    }
    if let Some(c2) = &plan.hoo_colour {
        apply_colour(c2, &mut v);
    }
    if let (Some(a), Some(hb)) = (&plan.add_ha, ha) {
        apply_add_ha(a, &mut v, hb, w, h, geo, p, plan.noise);
    }
    denoise(&mut v, w, h, p.denoise / 100.0, geo, plan.noise);
    // Warmth and Tint on the stretched picture (Chris, 7 Dec: before the stretch, its per-channel
    // balancing took them straight back out, so they did nothing).
    let mut out = if let Some(sky) = plan.done_sky {
        done_levels(&v, sky, p.black, p.midtones, p.white)
    } else {
        stretch_out(&plan.stretch, &v, p)
    };
    if let Some(m) = &plan.mix_late {
        apply_mix_scaled(m, &mut out, w, h, geo.scale, zone);
    }
    if p.nb_hubble_on() {
        hubble_gold(&mut out, p.nb_vivid);
    } else if plan.narrowband() && p.nb_green {
        remove_green(&mut out);
    }
    apply_warmth(&mut out, p.warmth, p.tint);
    for x in out.iter_mut() {
        *x = x.min(1.0);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The preview, zoomed detail, and their caches
// ---------------------------------------------------------------------------------------------

type Pixels = Arc<Vec<f32>>;

/// The preview's small copies of the last few files: path, RGB, size, and the full-size picture's size.
/// A few (Chris, 9 Dec: stars first): the picture and its starless copy are read side by side.
static SOURCE: Mutex<Vec<(String, Pixels, usize, usize, usize, usize)>> = Mutex::new(Vec::new());
/// The last few files at full size (zoomed detail, the final render): path, RGB, size.
static FULL: Mutex<Vec<(String, Pixels, usize, usize)>> = Mutex::new(Vec::new());
// Five (Chris, 9 Dec: a palette with broadband stars reads the lines, the broadband stack and both starless copies).
const KEEP_FILES: usize = 5;

fn keep_newest<T>(v: &mut Vec<T>, item: T) {
    v.push(item);
    while v.len() > KEEP_FILES {
        v.remove(0);
    }
}

/// The newest preview and zoomed-detail asks: an older one doesn't start StarNet for settings already
/// left behind (Chris, 9 Dec: a drag queued run after run).
static PREVIEW_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DETAIL_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PRESETS_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The answer for an ask overtaken by a newer one (a newer one is on its way).
pub const SUPERSEDED: &str = "superseded";

/// What the engine is doing that takes a while, for the panel's line ("" for nothing slow). Chris, 9 Dec:
/// the panel used to name StarNet or Hubble from the settings, even for a quick Levels change.
static STAGE: Mutex<String> = Mutex::new(String::new());

/// Names a slow step for the panel while it runs (cleared when it ends).
pub(crate) struct Stage;
impl Stage {
    pub(crate) fn new(what: &str) -> Stage {
        if let Ok(mut g) = STAGE.lock() {
            *g = what.to_string();
        }
        Stage
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if let Ok(mut g) = STAGE.lock() {
            g.clear();
        }
    }
}

#[tauri::command]
pub fn astro_stretch_stage() -> String {
    STAGE.lock().map(|g| g.clone()).unwrap_or_default()
}

fn full_size(path: &str) -> Result<(Pixels, usize, usize), String> {
    if let Some(c) = FULL.lock().ok().and_then(|g| g.iter().find(|c| c.0 == path).map(|c| (c.1.clone(), c.2, c.3))) {
        return Ok(c);
    }
    // A HOO / Hubble result still being written: its pixels as made (the same as the file will read).
    let (v, w, h) = match hoo::pending(path) {
        Some(p) => p,
        None => {
            let (v, w, h) = load_linear(Path::new(path), 0)?;
            (Arc::new(v), w, h)
        }
    };
    if let Ok(mut g) = FULL.lock() {
        g.retain(|c| c.0 != path);
        keep_newest(&mut g, (path.to_string(), v.clone(), w, h));
    }
    Ok((v, w, h))
}

/// The lines file (Ha, OIII, SII planes) at full size, interleaved: path, pixels, size (must match the colour stack's).
static HA_FULL: Mutex<Option<(String, Pixels, usize, usize)>> = Mutex::new(None);
static HA_SMALL: Mutex<Option<(String, Pixels)>> = Mutex::new(None);

fn ha_full(path: &str, fw: usize, fh: usize) -> Result<Pixels, String> {
    if let Some(c) = HA_FULL.lock().ok().and_then(|g| g.as_ref().filter(|c| c.0 == path).map(|c| (c.1.clone(), c.2, c.3))) {
        if (c.1, c.2) != (fw, fh) {
            return Err("The Ha, OIII or SII stack isn't the same size as the colour stack (stack them all to one reference).".into());
        }
        return Ok(c.0);
    }
    let (v, w, h) = load_linear(Path::new(path), 0)?;
    if (w, h) != (fw, fh) {
        return Err(format!("The Ha, OIII and SII stacks are {w}×{h}, the colour stack {fw}×{fh}: stack them all to one reference so they line up."));
    }
    // The lines file (Ha, OIII, SII as three planes, `effective`): kept as it is, interleaved.
    let m = Arc::new(v);
    if let Ok(mut g) = HA_FULL.lock() {
        *g = Some((path.to_string(), m.clone(), w, h));
    }
    Ok(m)
}

/// The Ha stack cut down exactly as the colour stack's small copy (the same box size).
fn ha_small(path: &str, fw: usize, fh: usize, w: usize, h: usize) -> Result<Pixels, String> {
    if let Some(c) = HA_SMALL.lock().ok().and_then(|g| g.as_ref().filter(|c| c.0 == path && c.1.len() == w * h * 3).map(|c| c.1.clone())) {
        return Ok(c);
    }
    let full = ha_full(path, fw, fh)?;
    let k = fw / w;
    let mut v = vec![0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            for by in 0..k {
                let row = ((y * k + by) * fw + x * k) * 3;
                for bx in 0..k {
                    for c in 0..3 {
                        acc[c] += full[row + bx * 3 + c];
                    }
                }
            }
            for c in 0..3 {
                v[(y * w + x) * 3 + c] = acc[c] / (k * k) as f32;
            }
        }
    }
    let v = Arc::new(v);
    if let Ok(mut g) = HA_SMALL.lock() {
        *g = Some((path.to_string(), v.clone()));
    }
    Ok(v)
}

/// The small copy (and the full size's dimensions, read once with it).
fn source(path: &str) -> Result<(Pixels, usize, usize, usize, usize), String> {
    if let Some(c) = SOURCE.lock().ok().and_then(|g| g.iter().find(|c| c.0 == path).map(|c| (c.1.clone(), c.2, c.3, c.4, c.5))) {
        return Ok(c);
    }
    let (full, fw, fh) = full_size(path)?;
    let k = (fw.max(fh) / 1600).max(1);
    let (w, h) = (fw / k, fh / k);
    let mut v = vec![0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            for by in 0..k {
                let row = ((y * k + by) * fw + x * k) * 3;
                for bx in 0..k {
                    for c in 0..3 {
                        acc[c] += full[row + bx * 3 + c];
                    }
                }
            }
            for c in 0..3 {
                v[(y * w + x) * 3 + c] = acc[c] / (k * k) as f32;
            }
        }
    }
    let v = Arc::new(v);
    if let Ok(mut g) = SOURCE.lock() {
        g.retain(|c| c.0 != path);
        keep_newest(&mut g, (path.to_string(), v.clone(), w, h, fw, fh));
    }
    Ok((v, w, h, fw, fh))
}

/// The starless copy of the picture Stretch works from (`effective`'s), linear: stars first (Chris, 9 Dec:
/// "Background, Deblur, Noise, star separation, then colour, then stretch", in every mode). StarNet runs once
/// per Background / Deblur / Noise setting (kept on disk); Colour, the stretch, Levels and Warmth then go on
/// the picture and on this copy alike, so moving them never runs StarNet. HOO / Hubble (already made, palette
/// "done") has its own starless copy, made from the same separation.
fn starless_of(stack: &str, eff: &str, p: &StretchParams, stale: &dyn Fn() -> bool) -> Result<String, String> {
    if p.palette == "done" {
        return hoo::nebula_of(eff).ok_or_else(|| "HOO's starless copy is missing: move a slider to make it again.".to_string());
    }
    let _ = stack;
    stars::linear(eff, p, stale)
}

/// The preview's starless copy (its size): from the full-size one when that's made already (HOO / Hubble,
/// or once zoomed in or moved on), otherwise StarNet on the preview's own copy (Chris, 9 Dec: 3.3 s against
/// 10 s at full size), the full-size one waiting until it's needed.
fn starless_small(stack: &str, eff: &str, p: &StretchParams, stale: &dyn Fn() -> bool) -> Result<Pixels, String> {
    if p.palette == "done" {
        let sp = starless_of(stack, eff, p, stale)?;
        return Ok(source(&sp)?.0);
    }
    if let Some(full) = stars::made(eff, p) {
        return Ok(source(&full)?.0);
    }
    stars::small(eff, p, stale)
}

/**
 * A palette with the broadband stack's stars (Chris, 9 Dec: every Combine case; the usual way, "narrowband
 * nebula, RGB stars"): the broadband stack Stretched as itself (colour balanced, the same stretch), its stars
 * taken out of its starless copy by unscreen, as a star layer on black. `full`: the whole picture, else the
 * small copy. None when the set isn't a palette with broadband stars.
 */
fn broadband_star_layer(p: &StretchParams, full: bool, want: (usize, usize)) -> Result<Option<Vec<f32>>, String> {
    let Some(rgb) = p.nb_rgb.as_ref().filter(|_| p.nb_on() && !p.nb_natural && p.nb_rgb_stars) else {
        return Ok(None);
    };
    let q = StretchParams {
        nb_ha: None,
        nb_oiii: None,
        nb_sii: None,
        nb_rgb: None,
        palette: "natural".into(),
        ha_path: None,
        oiii_path: None,
        sii_path: None,
        lines_on: [false; 3],
        balance: true,
        deblur_stars: 0.0,
        deblur_nebula: 0.0,
        rc_deblur: false,
        rc_noise: false,
        bg_ai: false,
        noise_ai: false,
        denoise: 0.0,
        ..p.clone()
    };
    let (src, w, h, fw, fh) = source(rgb)?;
    let (big, _, _) = full_size(rgb)?;
    let plan = measure(&src, None, w, h, &big, fw, fh, &q);
    let sp = stars::linear(rgb, &q, &|| false)?;
    let (pic, sl, bw, bh, geo) = if full { (big.clone(), full_size(&sp)?.0, fw, fh, Geo::whole(fw, fh, fw, fh)) } else { (src.clone(), source(&sp)?.0, w, h, Geo::whole(w, h, fw, fh)) };
    if (bw, bh) != want || sl.len() != pic.len() {
        return Err("The broadband stack isn't the same size as the narrowband stacks: stack them all to one reference so they line up.".into());
    }
    let out = apply(&plan, &pic, None, bw, bh, &geo, &q);
    let s = starless_applied(&plan, &sl, None, bw, bh, &geo, &q, &out);
    Ok(Some(out.iter().zip(&s).map(|(&f, &t)| (1.0 - (1.0 - f) / (1.0 - t).max(1e-4)).clamp(0.0, 1.0)).collect()))
}

/// The picture with the broadband stars in place of its own: `starless` (stretched) with the star layer screened on.
fn with_stars(starless: &[f32], stars: &[f32]) -> Vec<f32> {
    starless.iter().zip(stars).map(|(&s, &t)| 1.0 - (1.0 - s) * (1.0 - t)).collect()
}

/// The plan applied to the starless copy too: never brighter than the picture (StarNet gives back a
/// little above it in places; the stars layer is what's left between the two).
fn starless_applied(plan: &Plan, starless: &[f32], ha: Option<&[f32]>, w: usize, h: usize, geo: &Geo, p: &StretchParams, picture: &[f32]) -> Vec<f32> {
    starless_applied_z(plan, starless, ha, w, h, geo, p, picture, None)
}

#[allow(clippy::too_many_arguments)]
fn starless_applied_z(plan: &Plan, starless: &[f32], ha: Option<&[f32]>, w: usize, h: usize, geo: &Geo, p: &StretchParams, picture: &[f32], zone: Option<&[f32]>) -> Vec<f32> {
    let mut s = apply_z(plan, starless, ha, w, h, geo, p, zone);
    for (x, &f) in s.iter_mut().zip(picture) {
        *x = x.min(f);
    }
    s
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StretchPreview {
    /// JPEG data: URL, 1600 px.
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// The stretched picture's histogram: 256 bins of red, then green, then blue.
    pub histogram: Vec<u32>,
    /// Whether the stars step used StarNet's starless copy (false when off or not installed/accepted).
    pub starless: bool,
}

/// An RGB picture turned by quarter turns clockwise (as `image::imageops::rotate90` / 180 / 270), and its new size.
fn turned(v: Vec<f32>, w: usize, h: usize, quarter: u8) -> (Vec<f32>, usize, usize) {
    let q = quarter % 4;
    if q == 0 {
        return (v, w, h);
    }
    let (tw, th) = if q == 2 { (w, h) } else { (h, w) };
    let mut out = Vec::with_capacity(v.len());
    for y in 0..th {
        for x in 0..tw {
            let (sx, sy) = match q {
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let at = (sy * w + sx) * 3;
            out.extend_from_slice(&v[at..at + 3]);
        }
    }
    (out, tw, th)
}

/// The part on screen (`rect` = left, top, right, bottom, fractions of the picture as shown, so turned) in
/// pixels of the unturned `w` × `h` picture: left, top, width, height (at least 1 px each way).
fn unturned_part(rect: [f64; 4], w: usize, h: usize, quarter: u8) -> (usize, usize, usize, usize) {
    let q = quarter % 4;
    let (tw, th) = if q % 2 == 1 { (h, w) } else { (w, h) };
    let x0 = ((rect[0] * tw as f64).floor().max(0.0) as usize).min(tw - 1);
    let y0 = ((rect[1] * th as f64).floor().max(0.0) as usize).min(th - 1);
    // The viewer's rect is left, top, RIGHT, BOTTOM (as Edit's render_detail takes it), not a width and
    // height: read as sizes, the part came out the wrong size and place, so zoom jumped about (7 Dec).
    let cw = (((rect[2] * tw as f64).ceil() as usize).min(tw).saturating_sub(x0)).max(1);
    let ch = (((rect[3] * th as f64).ceil() as usize).min(th).saturating_sub(y0)).max(1);
    match q {
        1 => (y0, h - x0 - cw, ch, cw),
        2 => (w - x0 - cw, h - y0 - ch, cw, ch),
        3 => (w - y0 - ch, x0, ch, cw),
        _ => (x0, y0, cw, ch),
    }
}

fn encode(out: &[f32], w: usize, h: usize, max: u32) -> Result<(String, Vec<u32>), String> {
    let mut hist = vec![0u32; 768];
    let px: Vec<u8> = out
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let b = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            hist[(i % 3) * 256 + b as usize] += 1;
            b
        })
        .collect();
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(w as u32, h as u32, px).ok_or("bad size")?);
    let (url, _, _) = crate::preview::make_thumb_base64_at(&img, 1, max, 88)?;
    Ok((url, hist))
}

/// One of Stretch's six presets: its thumbnail (a square from the picture's centre) and the Levels it sets.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetThumb {
    pub id: String,
    /// The preset's black point (% of the range) and midtones, for the Levels sliders.
    pub black: f32,
    pub midtones: f32,
    pub url: String,
}

/// The six presets on the picture as it is before the stretch (every earlier step applied; no stars),
/// each as a rough square thumbnail from the centre, with the Levels each one sets (Chris, 7 Dec).
#[tauri::command]
pub async fn astro_stretch_presets(path: String, params: StretchParams, ids: Vec<String>, size: u32) -> Result<Vec<PresetThumb>, String> {
    use std::sync::atomic::Ordering;
    let gen = PRESETS_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || {
        let stale = || PRESETS_GEN.load(Ordering::SeqCst) != gen;
        let path = stack_of(&path)?;
        // HOO / Hubble is its own stretch (`hoo`): each thumbnail is it at that preset's sky brightness.
        if (params.palette == "hoo" || params.palette == "hubble") && !params.hoo_quick && params.can_separate() {
            let mut out = Vec::new();
            for id in ids {
                let q = StretchParams { preset: id.clone(), ..params.clone() };
                let (fp, _) = effective_or(&path, &q, &stale)?;
                let (src, w, h, _, _) = source(&fp)?;
                let side = (w.min(h) / 2).max(16);
                let (x0, y0) = ((w - side) / 2, (h - side) / 2);
                let mut crop = vec![0f32; side * side * 3];
                for y in 0..side {
                    let from = ((y0 + y) * w + x0) * 3;
                    crop[y * side * 3..(y + 1) * side * 3].copy_from_slice(&src[from..from + side * 3]);
                }
                apply_warmth(&mut crop, params.warmth, params.tint);
                let (crop, _, _) = turned(crop, side, side, params.quarter);
                let (url, _) = encode(&crop, side, side, size.max(48))?;
                out.push(PresetThumb { id, black: 50.0, midtones: 0.5, url });
            }
            return Ok(out);
        }
        let (path, mut params) = effective_or(&path, &params, &stale)?;
        params.preset = "none".into();
        params.levels_abs = false;
        // Warmth and Tint go on after each thumbnail's stretch, as in the main view (on the linear picture
        // the stretch magnified them many times: Chris, 7 Dec).
        let (warmth, tint) = (params.warmth, params.tint);
        params.warmth = 0.0;
        params.tint = 0.0;
        params.black = 0.0;
        params.midtones = 0.5;
        params.white = 100.0;
        // Remove green, too, only after each thumbnail's stretch (and mix).
        let green = params.nb_green;
        params.nb_green = false;
        let (src, w, h, fw, fh) = source(&path)?;
        let (full, _, _) = full_size(&path)?;
        let ha = match &params.ha_path {
            Some(hp) => Some(ha_small(hp, fw, fh, w, h)?),
            None => None,
        };
        let mut plan = measure(&src, ha.as_deref().map(|v| &v[..]), w, h, &full, fw, fh, &params);
        // One stretch per colour: the channels kept apart here, each preset stretches and mixes them below.
        plan.mix_late = None;
        let geo = Geo::whole(w, h, fw, fh);
        // Before the stretch: the same steps as the preview, with no stretch ("none" only clamps to 0..1,
        // which linear data already is).
        let pre = apply(&plan, &src, ha.as_deref().map(|v| &v[..]), w, h, &geo, &params);
        // A square from the centre, half the short side.
        let side = (w.min(h) / 2).max(16);
        let (x0, y0) = ((w - side) / 2, (h - side) / 2);
        let mut crop = vec![0f32; side * side * 3];
        for y in 0..side {
            let from = ((y0 + y) * w + x0) * 3;
            crop[y * side * 3..(y + 1) * side * 3].copy_from_slice(&pre[from..from + side * 3]);
        }
        let mut out = Vec::new();
        for id in ids {
            let late = params.nb_late();
            let s = if late { measure_stretch_per_channel(&pre, &id) } else { measure_stretch(&pre, &id) };
            let (b, m) = stretch_levels(&s);
            let mut pic = apply_stretch(&s, &crop);
            if late {
                apply_mix(&measure_mix_late(&apply_stretch(&s, &pre), w, h, &params), &mut pic);
            }
            if params.nb_hubble_on() {
                hubble_gold(&mut pic, params.nb_vivid);
            } else if params.nb_on() && green {
                remove_green(&mut pic);
            }
            apply_warmth(&mut pic, warmth, tint);
            for x in pic.iter_mut() {
                *x = x.min(1.0);
            }
            let (pic, _, _) = turned(pic, side, side, params.quarter);
            let (url, _) = encode(&pic, side, side, size.max(48))?;
            out.push(PresetThumb { id, black: b * 100.0, midtones: m, url });
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stretch's preview of a linear picture with `params` (the whole picture, ~1600 px).
#[tauri::command]
pub async fn astro_stretch_preview(path: String, params: StretchParams) -> Result<StretchPreview, String> {
    use std::sync::atomic::Ordering;
    let gen = PREVIEW_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || {
        let stale = || PREVIEW_GEN.load(Ordering::SeqCst) != gen;
        let stack = stack_of(&path)?;
        let (path, params) = effective_or(&stack, &params, &stale)?;
        if stale() {
            return Err(SUPERSEDED.into());
        }
        let (src, w, h, fw, fh) = source(&path)?;
        let (full, _, _) = full_size(&path)?;
        let ha = match &params.ha_path {
            Some(hp) => Some(ha_small(hp, fw, fh, w, h)?),
            None => None,
        };
        let plan = measure(&src, ha.as_deref().map(|v| &v[..]), w, h, &full, fw, fh, &params);
        let geo = Geo::whole(w, h, fw, fh);
        // The separated stars first (when they are), so the line lifts' zone round them comes from StarNet's own
        // star layer.
        let ss = if params.starnet_preview && params.can_separate() { Some(starless_small(&stack, &path, &params, &stale)?).filter(|v| v.len() == src.len()) } else { None };
        let zone = ss.as_ref().filter(|_| plan.mix_late.is_some()).map(|v| star_zone_from_layer(&src, v, w, h, geo.scale));
        let mut out = apply_z(&plan, &src, ha.as_deref().map(|v| &v[..]), w, h, &geo, &params, zone.as_deref());
        let mut used = false;
        if let Some(ss) = &ss {
            {
                let s = starless_applied_z(&plan, ss, ha.as_deref().map(|v| &v[..]), w, h, &geo, &params, &out, zone.as_deref());
                if let Some(st) = broadband_star_layer(&params, false, (w, h))? {
                    out = with_stars(&s, &st);
                }
                out = stars_back(&out, &s, &params);
                used = true;
            }
        }
        let (out, w, h) = turned(out, w, h, params.quarter);
        let (url, histogram) = encode(&out, w, h, 1600)?;
        Ok(StretchPreview { url, width: w as u32, height: h as u32, histogram, starless: used })
    })
    .await
    .map_err(|e| e.to_string())?
}

/**
 * Zoomed in: the part on screen (`rect` = left, top, right, bottom as fractions of the picture) at full
 * resolution, `width` × `height` px, through the plan measured on the whole picture, so it's exactly what
 * the final render will have there. With Remove stars on, StarNet runs once on the whole full-size
 * picture (cached) and the crop is cut from that.
 */
#[tauri::command]
pub async fn astro_stretch_detail(path: String, params: StretchParams, rect: [f64; 4], width: u32, height: u32) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    let gen = DETAIL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || {
        // A newer zoomed (or Fit) ask: this one's settings are left behind, so it doesn't start StarNet.
        let stale = || DETAIL_GEN.load(Ordering::SeqCst) != gen;
        let stack = stack_of(&path)?;
        let (path, params) = effective_or(&stack, &params, &stale)?;
        if stale() {
            return Err(SUPERSEDED.into());
        }
        let (src, w, h, fw, fh) = source(&path)?;
        let (full, _, _) = full_size(&path)?;
        let (ha_s, ha_f) = match &params.ha_path {
            Some(hp) => (Some(ha_small(hp, fw, fh, w, h)?), Some(ha_full(hp, fw, fh)?)),
            None => (None, None),
        };
        let plan = measure(&src, ha_s.as_deref().map(|v| &v[..]), w, h, &full, fw, fh, &params);
        let (x0, y0, cw, ch) = unturned_part(rect, fw, fh, params.quarter);
        let out = if params.starnet_preview && params.can_separate() {
            // The whole picture and its starless copy through the plan, cropped.
            let geo = Geo::whole(fw, fh, fw, fh);
            let sp = starless_of(&stack, &path, &params, &stale)?;
            let (sf, _, _) = full_size(&sp)?;
            let zone = plan.mix_late.as_ref().filter(|_| sf.len() == full.len()).map(|_| star_zone_full(&full, &sf, fw, fh));
            let stretched = apply_z(&plan, &full, ha_f.as_deref().map(|v| &v[..]), fw, fh, &geo, &params, zone.as_deref());
            let s = starless_applied_z(&plan, &sf, ha_f.as_deref().map(|v| &v[..]), fw, fh, &geo, &params, &stretched, zone.as_deref());
            let stretched = match broadband_star_layer(&params, true, (fw, fh))? {
                Some(st) => with_stars(&s, &st),
                None => stretched,
            };
            let all = stars_back(&stretched, &s, &params);
            let mut crop = vec![0f32; cw * ch * 3];
            for y in 0..ch {
                let from = ((y0 + y) * fw + x0) * 3;
                crop[y * cw * 3..(y + 1) * cw * 3].copy_from_slice(&all[from..from + cw * 3]);
            }
            crop
        } else {
            // A margin round the visible area, cut off after: the blurs (denoise, Add Ha's star mask) see
            // the same neighbours as in the full render, so the crop's edge matches it too (no seam).
            let full_long = fw.max(fh) as f32;
            let m = ((3.0 * (full_long / 1600.0) * (1.0 + 2.0 * (params.denoise / 100.0)) + 24.0).ceil() as usize).min(96);
            let (mx0, my0) = (x0.saturating_sub(m), y0.saturating_sub(m));
            let (mx1, my1) = ((x0 + cw + m).min(fw), (y0 + ch + m).min(fh));
            let (mw, mh) = (mx1 - mx0, my1 - my0);
            let mut crop = vec![0f32; mw * mh * 3];
            for y in 0..mh {
                let from = ((my0 + y) * fw + mx0) * 3;
                crop[y * mw * 3..(y + 1) * mw * 3].copy_from_slice(&full[from..from + mw * 3]);
            }
            let ha_crop = ha_f.as_ref().map(|hf| {
                let mut c = vec![0f32; mw * mh * 3];
                for y in 0..mh {
                    let from = ((my0 + y) * fw + mx0) * 3;
                    c[y * mw * 3..(y + 1) * mw * 3].copy_from_slice(&hf[from..from + mw * 3]);
                }
                c
            });
            let geo = Geo { x0: mx0 as f64 / fw as f64, y0: my0 as f64 / fh as f64, sx: 1.0 / fw as f64, sy: 1.0 / fh as f64, scale: 1.0, full_long };
            let big = apply(&plan, &crop, ha_crop.as_deref(), mw, mh, &geo, &params);
            let (ox, oy) = (x0 - mx0, y0 - my0);
            let mut out = vec![0f32; cw * ch * 3];
            for y in 0..ch {
                let from = ((oy + y) * mw + ox) * 3;
                out[y * cw * 3..(y + 1) * cw * 3].copy_from_slice(&big[from..from + cw * 3]);
            }
            out
        };
        let (out, cw, ch) = turned(out, cw, ch, params.quarter);
        let (url, _) = encode(&out, cw, ch, width.max(height).max(64))?;
        Ok(url)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------------------------
// The move to Edit
// ---------------------------------------------------------------------------------------------

/// A FITS keyword card (80 characters).
fn card(key: &str, value: &str, comment: &str) -> String {
    let mut c = format!("{key:<8}= {value:>20}");
    if !comment.is_empty() {
        c += &format!(" / {comment}");
    }
    format!("{:<80}", &c[..c.len().min(80)])
}

fn text_card(key: &str, text: &str) -> String {
    let t: String = text.chars().filter(|c| c.is_ascii() && !c.is_control()).collect();
    format!("{:<80}", format!("{key:<8}{}", &t[..t.len().min(72)]))
}

/**
 * The linear stack as a 32-bit float FITS (3 planes, rows bottom-up as FITS has them), with what's
 * known about it in the header: the stack's details from its working json (frames, exposure,
 * object, instrument, dates) as standard keywords, the rest as HISTORY lines (Chris, 26 Nov: all the
 * json's details in the header, so no stray json is needed).
 */
fn write_fits(path: &Path, rgb: &[f32], w: usize, h: usize, report: Option<&serde_json::Value>) -> Result<(), String> {
    use std::io::Write;
    let mut cards = vec![
        card("SIMPLE", "T", "conforms to FITS"),
        card("BITPIX", "-32", "32-bit float"),
        card("NAXIS", "3", ""),
        card("NAXIS1", &w.to_string(), "width"),
        card("NAXIS2", &h.to_string(), "height"),
        card("NAXIS3", "3", "R, G, B"),
        card("BSCALE", "1", ""),
        card("BZERO", "0", ""),
        card("CREATOR", &format!("'{}'", crate::tiffout::software()), ""),
    ];
    if let Some(r) = report {
        let kept = r.get("accepted_frames").and_then(|v| v.as_u64());
        if let Some(n) = kept {
            cards.push(card("NCOMBINE", &n.to_string(), "frames stacked"));
        }
        // The reference frame's own header: what was shot, with what, when.
        let reference = r.get("reference").and_then(|v| v.get("path")).and_then(|v| v.as_str()).map(PathBuf::from);
        if let Some(h) = reference.as_deref().and_then(|p| crate::astro::read_header(p).ok()) {
            let q = |v: &str| if v.parse::<f64>().is_ok() || v == "T" || v == "F" { v.to_string() } else { format!("'{}'", v.replace('\'', "")) };
            for key in ["OBJECT", "FILTER", "GAIN", "EXPTIME", "DATE-OBS", "RA", "DEC", "FOCALLEN", "XPIXSZ", "BAYERPAT", "TELESCOP"] {
                if let Some(v) = h.get(key) {
                    cards.push(card(key, &q(v), ""));
                }
            }
            if let Some(v) = h.get("INSTRUME").or_else(|| h.get("CREATOR")) {
                cards.push(card("INSTRUME", &q(v), "camera"));
            }
            if let (Some(e), Some(n)) = (h.get("EXPTIME").and_then(|v| v.parse::<f64>().ok()), kept) {
                cards.push(card("TOTALEXP", &format!("{:.1}", e * n as f64), "seconds, all frames stacked"));
            }
        }
        let mut flat: Vec<(String, String)> = Vec::new();
        fn walk(v: &serde_json::Value, p: &str, out: &mut Vec<(String, String)>) {
            match v {
                serde_json::Value::Object(m) => m.iter().for_each(|(k, x)| walk(x, &if p.is_empty() { k.clone() } else { format!("{p}.{k}") }, out)),
                serde_json::Value::Array(a) if a.len() <= 4 && a.iter().all(|x| !x.is_object() && !x.is_array()) => {
                    out.push((p.to_string(), a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")))
                }
                serde_json::Value::Array(_) => {}
                x => out.push((p.to_string(), x.to_string())),
            }
        }
        // The report's own settings and summary (per-frame and per-pixel arrays are left out: too big).
        for part in ["calibration", "configuration", "post_stack", "output", "rejected_frames", "accepted_frames"] {
            if let Some(v) = r.get(part) {
                walk(v, part, &mut flat);
            }
        }
        for (k, v) in flat.into_iter().take(400) {
            cards.push(text_card("HISTORY", &format!("{k} = {v}")));
        }
    }
    cards.push(format!("{:<80}", "END"));
    let mut head = cards.concat();
    while head.len() % 2880 != 0 {
        head.push(' ');
    }
    let f = std::fs::File::create(path).map_err(|e| format!("couldn't write {}: {e}", path.display()))?;
    let mut f = std::io::BufWriter::new(f);
    f.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    let mut n = 0usize;
    for c in 0..3 {
        for y in (0..h).rev() {
            for x in 0..w {
                f.write_all(&rgb[(y * w + x) * 3 + c].to_be_bytes()).map_err(|e| e.to_string())?;
                n += 4;
            }
        }
    }
    let pad = (2880 - n % 2880) % 2880;
    f.write_all(&vec![0u8; pad]).map_err(|e| e.to_string())?;
    f.flush().map_err(|e| e.to_string())
}

/// The FITS copies' own folder beside the stacks, named after the target (Chris, 1 Dec: "M 45_stacked"
/// for M 45_stack.tif, to keep things organised).
/// The target's name from a stack's: "M 45_stack", "M 45_Ha", "M 45_stack-2" → "M 45" (the pair, and
/// the other filters, share its folders).
fn target_of(stem: &str) -> &str {
    let t = stem.rsplit_once('-').filter(|(_, n)| n.chars().all(|c| c.is_ascii_digit())).map(|(a, _)| a).unwrap_or(stem);
    ["_stack", "_Ha", "_OIII", "_SII", "_Lum", "_Red", "_Green", "_Blue", "_LRGB", "_RGB", "_HaOIII", "_SIIOIII"]
        .iter()
        .find_map(|sfx| t.len().checked_sub(sfx.len()).filter(|&i| t.is_char_boundary(i) && t[i..].eq_ignore_ascii_case(sfx)).map(|i| &t[..i]))
        .unwrap_or(t)
}

/// The shoot's folder for a file that may sit in one of Stretch's own folders (…_stacked, …_render).
fn shoot_dir(dir: &Path) -> &Path {
    let n = dir.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let up = if n.ends_with("_stacked") || n.ends_with("_render") { dir.parent().unwrap_or(dir) } else { dir };
    // Stacks made before 9 Dec sit inside a Seestar's `_sub` frames folder: their renders now go beside that
    // folder too (Chris, 9 Dec: "same for renders").
    if crate::astro::is_sub_folder(up) {
        up.parent().unwrap_or(up)
    } else {
        up
    }
}

/// The file Stretch really works from. A picture Stretch rendered (our layered 32-bit TIFF: stretched
/// already, three pages) is never stretched again: Stretch goes back to the stack's 32-bit FITS it was
/// made from (`…_stacked/<stack>.fits`). With no FITS found, it says so rather than handing the TIFF on
/// (Chris, 9 Dec: GraXpert can't read a layered TIFF, and "TIFs should not show in Stretch").
pub fn stack_of(path: &str) -> Result<String, String> {
    let p = Path::new(path);
    let tiff = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| e == "tif" || e == "tiff");
    if !tiff || !crate::layertiff::is_layered(p) {
        return Ok(path.to_string());
    }
    match fits_of_render(p) {
        Some(f) => Ok(f.to_string_lossy().to_string()),
        None => Err(format!(
            "{} is a finished render (already stretched), so Stretch can't use it. Open its stack (the .fits in the shoot's _stacked folder) instead.",
            p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        )),
    }
}

/// The stack FITS a render was made from: `<shoot>/<target>_stacked/<stem>.fits`, the stem as the render's
/// or without its "-2" (renders are numbered, never written over each other).
fn fits_of_render(tif: &Path) -> Option<PathBuf> {
    let dir = tif.parent()?;
    let stem = tif.file_stem()?.to_string_lossy().to_string();
    let base = stem.rsplit_once('-').filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).map(|(a, _)| a.to_string());
    // Beside the render folder, or (stacks made before 9 Dec) inside the target's `_sub` frames folder there.
    [Some(stem.clone()), base].into_iter().flatten().find_map(|s| {
        let t = target_of(&s);
        [shoot_dir(dir).join(format!("{t}_stacked")), shoot_dir(dir).join(format!("{t}_sub")).join(format!("{t}_stacked"))]
            .into_iter()
            .map(|d| d.join(format!("{s}.fits")))
            .find(|f| f.is_file())
    })
}

fn fits_dir(dir: &Path, stem: &str) -> Result<PathBuf, String> {
    let d = shoot_dir(dir).join(format!("{}_stacked", target_of(stem)));
    std::fs::create_dir_all(&d).map_err(|e| format!("couldn't make {}: {e}", d.display()))?;
    Ok(d)
}

/// What the move to Edit made.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StretchRender {
    /// The 32-bit float, two-layer TIFF Edit opens (layertiff.rs): the one file Stretch makes.
    pub tif: String,
    /// The 32-bit FITS copy, when asked for.
    pub fits: Option<String>,
}

/**
 * The move to Edit (decided 26 Nov): the whole stack through Stretch's settings, written over the stack
 * as one 32-bit float, two-layer TIFF in `<target>_render/` (Chris, 6 Dec); the 32-bit data always kept as FITS in
 * `<target>_stacked/` (stacks are FITS; an older TIFF stack is saved as one first, then removed). The
 * working json goes. Written to a temporary file first and swapped in, so a failure leaves all as it was.
 */
#[tauri::command]
pub async fn astro_stretch_render(path: String, params: StretchParams) -> Result<StretchRender, String> {
    tauri::async_runtime::spawn_blocking(move || render(&stack_of(&path)?, &params)).await.map_err(|e| e.to_string())?
}

fn render(path: &str, params: &StretchParams) -> Result<StretchRender, String> {
    // The screen-only neutral sky never reaches the file.
    let params = &StretchParams { preview_neutral: false, ..params.clone() };
    // StarNet 2 is compulsory (Chris, 6 Dec): its Nebula and Stars are the file's two layers. Checked
    // before anything is written or moved.
    if !params.can_separate() {
        return Err("StarNet 2 is needed to finish: its Nebula and Stars make the 32-bit TIFF's two layers. Install it from Stretch first".into());
    }
    {
        let src = Path::new(path);
        let (lin, w, h) = load_linear(src, 0)?;
        let dir = src.parent().ok_or("no folder")?;
        let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "stack".into());
        let report_path = dir.join("sidecars").join(format!("{stem}.json"));
        let report: Option<serde_json::Value> = std::fs::read_to_string(&report_path).ok().and_then(|t| serde_json::from_str(&t).ok());
        // Stretching again from the kept FITS (Chris, 1 Dec): a fresh render beside it, the FITS kept.
        let from_fits = is_fits(src);
        // The 32-bit data is always kept (Chris, 3 Dec): stacks are FITS already; an older TIFF stack is
        // saved as one first.
        let fits = if from_fits {
            Some(src.to_string_lossy().to_string())
        } else {
            let f = fits_dir(dir, &stem)?.join(format!("{stem}.fits"));
            write_fits(&f, &lin, w, h, report.as_ref())?;
            Some(f.to_string_lossy().to_string())
        };
        let render_dir = shoot_dir(dir).join(format!("{}_render", target_of(&stem)));
        std::fs::create_dir_all(&render_dir).map_err(|e| format!("couldn't make {}: {e}", render_dir.display()))?;
        // GraXpert's background extraction and denoising when on (the stack's own data kept above as it was).
        let (eff, eff_params) = effective(path, params)?;
        let params = &eff_params;
        let (lin, w, h) = if eff == path {
            (lin, w, h)
        } else if let Some((v, w, h)) = hoo::pending(&eff) {
            // A HOO / Hubble result still being written: its pixels as made (the same as the file reads).
            ((*v).clone(), w, h)
        } else {
            load_linear(Path::new(&eff), 0)?
        };
        let (small, sw, sh, _, _) = source(&eff)?;
        let (ha_s, ha_f) = match &params.ha_path {
            Some(hp) => (Some(ha_small(hp, w, h, sw, sh)?), Some(ha_full(hp, w, h)?)),
            None => (None, None),
        };
        let plan = measure(&small, ha_s.as_deref().map(|v| &v[..]), sw, sh, &lin, w, h, params);
        let geo = Geo::whole(w, h, w, h);
        // StarNet's split: the two layers of the 32-bit TIFF (Chris, 6 Dec). The separate starless and
        // stars files ("Star separation", 1 Dec) are gone: the layered TIFF holds both. Made first, so the line
        // lifts' zone round the stars comes from StarNet's star layer.
        let sp = starless_of(path, &eff, params, &|| false)?;
        let (sl, _, _) = full_size(&sp)?;
        let zone = plan.mix_late.as_ref().filter(|_| sl.len() == lin.len()).map(|_| star_zone_full(&lin, &sl, w, h));
        let mut out = apply_z(&plan, &lin, ha_f.as_deref().map(|v| &v[..]), w, h, &geo, params, zone.as_deref());
        let s = starless_applied_z(&plan, &sl, ha_f.as_deref().map(|v| &v[..]), w, h, &geo, params, &out, zone.as_deref());
        if let Some(st) = broadband_star_layer(params, true, (w, h))? {
            out = with_stars(&s, &st);
        }
        let (combined, nebula, stars) = star_layers(&out, &s, params);
        // Stretch's rotate buttons: every page turned alike, so Edit opens the file the way up Stretch showed it.
        let (nebula, _, _) = turned(nebula, w, h, params.quarter);
        let (stars, _, _) = turned(stars, w, h, params.quarter);
        let (out, w, h) = turned(combined, w, h, params.quarter);
        // Renders in their own folder, named after the target (Chris, 1 Dec: "M 45_render"), never
        // over an earlier one.
        let base = stem.rsplit_once('-').filter(|(_, n)| n.chars().all(|c| c.is_ascii_digit())).map(|(a, _)| a.to_string()).unwrap_or_else(|| stem.clone());
        // Mono narrowband: named after the target and palette ("Bubble_SHO"), not the Ha stack it opened from.
        let base = if params.nb_on() { format!("{}_{}", target_of(&base), if params.nb_sho() { "SHO" } else { "HOO" }) } else { base };
        let mut target = render_dir.join(format!("{base}.tif"));
        let mut n = 2;
        while target.exists() {
            target = render_dir.join(format!("{base}-{n}.tif"));
            n += 1;
        }
        // The one file Stretch makes (Chris, 6 Dec): a 32-bit float, multi-page TIFF (layertiff.rs),
        // the finished picture first (what apps reading one page show), then the Nebula (bottom) and
        // the Stars (top, Screen, or Soft when that blend was used).
        let blend = if params.blend == "soft" { "soft" } else { "screen" };
        let pages = [
            crate::layertiff::Page { name: "Nebula".into(), blend: "normal".into(), rgb: nebula },
            crate::layertiff::Page { name: "Stars".into(), blend: blend.into(), rgb: stars },
        ];
        crate::layertiff::write(&target, w as u32, h as u32, &out, &pages)?;
        // The 32-bit stack TIFF's data lives on in its FITS (always kept): the TIFF goes, so the shoot's
        // folder holds the frames, the FITS folder and the renders.
        if !from_fits && fits.is_some() {
            let _ = std::fs::remove_file(src);
        }
        let _ = std::fs::remove_file(&report_path);
        let _ = std::fs::remove_dir(dir.join("sidecars"));
        Ok(StretchRender { tif: target.to_string_lossy().to_string(), fits })
    }
}

/**
 * Leaving Stretch for a new stack (Chris, 1 Dec): the stack's 32-bit data saved beside it as
 * `<name>.fits` (with its details in the header), unless it's a FITS already or one is there.
 * Returns the FITS's path.
 */
#[tauri::command]
pub async fn astro_keep_fits(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let src = Path::new(&path);
        if is_fits(src) {
            return Ok(path);
        }
        let dir = src.parent().ok_or("no folder")?;
        let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "stack".into());
        let f = fits_dir(dir, &stem)?.join(format!("{stem}.fits"));
        if !f.exists() {
            let (lin, w, h) = load_linear(src, 0)?;
            let report: Option<serde_json::Value> = std::fs::read_to_string(dir.join("sidecars").join(format!("{stem}.json"))).ok().and_then(|t| serde_json::from_str(&t).ok());
            write_fits(&f, &lin, w, h, report.as_ref())?;
        }
        Ok(f.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A mono narrowband set from one Stack run (Chris, 8 Dec): its Ha, OIII and (optional) SII stacks.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NarrowbandSet {
    pub ha: String,
    pub oiii: String,
    pub sii: Option<String>,
    /// The broadband (colour) stack of the same run, when there's one (Chris, 9 Dec: every Combine case).
    pub rgb: Option<String>,
}

/// Whether a stack file holds one plane (a mono stack): its FITS header, or a TIFF with equal channels isn't
/// checked (Stack writes FITS).
fn is_mono_fits(path: &Path) -> bool {
    is_fits(path)
        && crate::astro::read_header(path)
            .ok()
            .map(|h| h.get("NAXIS").map(|v| v.trim() == "2").unwrap_or(false) || h.get("NAXIS3").map(|v| v.trim() == "1").unwrap_or(false))
            .unwrap_or(false)
}

/**
 * The narrowband set a stack belongs to: the stacks beside it with the same target and run number
 * ("Bubble_Ha-2", "Bubble_OIII-2", "Bubble_SII-2"), named by filter as Stack names them. Before 8 Dec Stack
 * saved mono narrowband's Ha (its first row) as "<target>_stack", so a single-plane "_stack" counts as Ha too.
 * Needs Ha and OIII; SII is optional. None for anything else (a colour stack, Colour + Ha).
 */
pub fn narrowband_set(path: &Path) -> Option<NarrowbandSet> {
    let dir = path.parent()?;
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let run = stem.rsplit_once('-').filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).map(|(_, n)| format!("-{n}")).unwrap_or_default();
    let target = target_of(&stem).to_string();
    let find = |filter: &str| -> Option<PathBuf> {
        let want = format!("{target}_{filter}{run}").to_ascii_lowercase();
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            matches!(ext.as_str(), "fits" | "fit" | "fts" | "tif" | "tiff")
                && p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase() == want).unwrap_or(false)
        })
    };
    let oiii = find("OIII")?;
    let ha = find("Ha").or_else(|| find("stack").filter(|p| is_mono_fits(p)))?;
    let s = |p: PathBuf| p.to_string_lossy().to_string();
    // The colour stack beside them ("<target>_stack", three planes): the broadband shot with the lines.
    let rgb = find("stack").filter(|p| !is_mono_fits(p)).map(s);
    Some(NarrowbandSet { ha: s(ha), oiii: s(oiii), sii: find("SII").map(s), rgb })
}

/**
 * Import and merge (Chris, 10 Dec): stacks made elsewhere, or on other nights, lined up by their stars onto the
 * first one's grid before anything else, so a set brought in by hand is then just a set on one grid (as a Stack
 * run's is). `reference` stays where it is; each of `others` (mono, or colour: three planes, each lined up on its
 * own) is moved onto it by seiza (`color narrowband`, which registers its OIII and SII inputs onto its Ha; only its
 * alignment is used, no scaling: `--normalization none`). Then every file is cut to the area all of them cover.
 * TIFFs are read as FITS first. Returns the lined-up files (in the cache, made once per set), reference first.
 */
#[tauri::command]
pub async fn astro_align_stacks(reference: String, others: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || align::stacks(&reference, &others)).await.map_err(|e| e.to_string())?
}

mod align {
    use super::*;
    use sha2::{Digest, Sha256};

    static RUN: Mutex<()> = Mutex::new(());

    fn id(path: &str) -> Result<String, String> {
        let m = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        Ok(format!("{path}|{}|{t}", m.len()))
    }

    /// A FITS's data as stored (rows in the file's order), its size and plane count.
    fn stored(path: &Path) -> Result<(Vec<f32>, usize, usize, usize), String> {
        let (v, w, h, n) = crate::astro::read_fits_f32(path)?;
        Ok((v, w as usize, h as usize, n as usize))
    }

    /// Planes as stored, as a 32-bit FITS, with `keep` (the reference's ROWORDER and camera cards) so it reads
    /// the same way up as the reference.
    fn write(out: &Path, planes: &[&[f32]], w: usize, h: usize, keep: &[String]) -> Result<(), String> {
        let n = planes.len();
        let mut cards = vec![card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", if n > 1 { "3" } else { "2" }, ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), "")];
        if n > 1 {
            cards.push(card("NAXIS3", &n.to_string(), ""));
        }
        cards.extend_from_slice(keep);
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        for pl in planes {
            for v in pl.iter() {
                bytes.extend_from_slice(&(if v.is_finite() { *v } else { 0.0 }).to_be_bytes());
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        let tmp = out.with_extension("part");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, out).map_err(|e| e.to_string())
    }

    /// The reference's cards that say which way up it is and what took it.
    fn keep_cards(path: &Path) -> Vec<String> {
        let h = crate::astro::read_header(path).unwrap_or_default();
        ["ROWORDER", "TELESCOP", "INSTRUME", "CREATOR", "FILTER", "OBJECT"]
            .iter()
            .filter_map(|k| h.get(*k).map(|v| format!("{:<80}", format!("{k:<8}= {}", v.trim())).chars().take(80).collect::<String>()))
            .collect()
    }

    /// A TIFF as a FITS (upright picture written bottom row first, as stacks are), in `dir`; a FITS as it is.
    fn as_fits(path: &str, dir: &Path) -> Result<PathBuf, String> {
        if is_fits(Path::new(path)) {
            return Ok(PathBuf::from(path));
        }
        let (rgb, w, h) = load_linear(Path::new(path), 0)?;
        let pl: Vec<Vec<f32>> = (0..3)
            .map(|c| {
                let mut v = Vec::with_capacity(w * h);
                for y in (0..h).rev() {
                    v.extend(rgb[y * w * 3..(y + 1) * w * 3].iter().skip(c).step_by(3));
                }
                v
            })
            .collect();
        let out = dir.join(format!("{}.fits", hash(&id(path)?)));
        write(&out, &[&pl[0], &pl[1], &pl[2]], w, h, &[card("ROWORDER", "'BOTTOM-UP'", "bottom row first")])?;
        Ok(out)
    }

    fn hash(s: &str) -> String {
        let mut h = Sha256::new();
        h.update(s);
        format!("{:x}", h.finalize())[..24].to_string()
    }

    /**
     * A stack's pixel scale in arcseconds per pixel, from its header (None: not there): a plate solve's CD matrix or
     * CDELT first, then a written scale (PIXSCALE, SCALE, SECPIX), then the camera's pixel size and the focal length
     * (XPIXSZ µm × XBINNING / FOCALLEN mm × 206.265).
     */
    pub(super) fn arcsec_per_px(path: &Path) -> Option<f64> {
        let h = crate::astro::read_header(path).ok()?;
        let num = |k: &str| h.get(k).and_then(|v| v.trim().trim_matches('\'').trim().parse::<f64>().ok()).filter(|x| x.is_finite());
        if let (Some(a), Some(c)) = (num("CD1_1"), num("CD2_1")) {
            let s = (a * a + c * c).sqrt() * 3600.0;
            if s > 0.0 {
                return Some(s);
            }
        }
        if let Some(d) = num("CDELT1").map(f64::abs).filter(|d| *d > 0.0) {
            return Some(d * 3600.0);
        }
        if let Some(s) = ["PIXSCALE", "SCALE", "SECPIX"].iter().find_map(|k| num(k)).filter(|s| *s > 0.0) {
            return Some(s);
        }
        let px = num("XPIXSZ").filter(|x| *x > 0.0)?;
        let bin = num("XBINNING").filter(|x| *x >= 1.0).unwrap_or(1.0);
        let fl = num("FOCALLEN").filter(|x| *x > 0.0)?;
        Some(px * bin / fl * 206.265)
    }

    /// Planes (as stored) resampled by `f` (new size = old × f), bilinear: a stack from a scope with another pixel
    /// scale brought to the reference's scale before seiza lines it up (seiza allows only about 8% between them).
    pub(super) fn rescale(v: &[f32], w: usize, h: usize, n: usize, f: f64) -> (Vec<f32>, usize, usize) {
        let (nw, nh) = (((w as f64) * f).round().max(1.0) as usize, ((h as f64) * f).round().max(1.0) as usize);
        let mut out = vec![0f32; nw * nh * n];
        let at = |p: &[f32], x: usize, y: usize| p[y.min(h - 1) * w + x.min(w - 1)];
        for c in 0..n {
            let p = &v[c * w * h..(c + 1) * w * h];
            let o = &mut out[c * nw * nh..(c + 1) * nw * nh];
            for y in 0..nh {
                let sy = (((y as f64) + 0.5) / f - 0.5).max(0.0);
                let (y0, ty) = (sy.floor() as usize, (sy - sy.floor()) as f32);
                for x in 0..nw {
                    let sx = (((x as f64) + 0.5) / f - 0.5).max(0.0);
                    let (x0, tx) = (sx.floor() as usize, (sx - sx.floor()) as f32);
                    let top = at(p, x0, y0) * (1.0 - tx) + at(p, x0 + 1, y0) * tx;
                    let bot = at(p, x0, y0 + 1) * (1.0 - tx) + at(p, x0 + 1, y0 + 1) * tx;
                    o[y * nw + x] = top * (1.0 - ty) + bot * ty;
                }
            }
        }
        (out, nw, nh)
    }

    /// `of` brought to the reference's pixel scale when both headers give one and they differ by more than seiza's
    /// own tolerance (8%); else `of` as it is (so every pair seiza lined up before is lined up exactly as before).
    /// Cross-scope Combine (Chris, 17 Dec: broadband from one scope, HO from another): seiza refused a 6.2x difference.
    fn to_scale(reference: &Path, original: &Path, of: &Path, tmp: &Path, i: usize) -> Result<PathBuf, String> {
        let (Some(rs), Some(os)) = (arcsec_per_px(reference), arcsec_per_px(original)) else {
            return Ok(of.to_path_buf());
        };
        let f = os / rs;
        if (f - 1.0).abs() <= 0.08 || !(0.05..=20.0).contains(&f) {
            return Ok(of.to_path_buf());
        }
        let (v, w, h, n) = stored(of)?;
        let (r, nw, nh) = rescale(&v, w, h, n, f);
        drop(v);
        let planes: Vec<&[f32]> = r.chunks_exact(nw * nh).collect();
        let out = tmp.join(format!("{i}-scaled.fits"));
        write(&out, &planes, nw, nh, &keep_cards(of))?;
        Ok(out)
    }

    fn seiza(args: &[&std::ffi::OsStr]) -> Result<String, String> {
        let res = crate::astro::seiza_command().args(args).output().map_err(|e| format!("couldn't start seiza to line up the stacks: {e}"))?;
        let all = format!("{}{}", String::from_utf8_lossy(&res.stdout), String::from_utf8_lossy(&res.stderr));
        if !res.status.success() {
            let last = all.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("stopped").to_string();
            return Err(format!("Couldn't line the stacks up by their stars (seiza: {last})"));
        }
        Ok(all)
    }

    /// Two mono files moved onto `reference`'s grid (the second optional): their planes, as stored.
    /// `free`: no limit on how far apart the two are (a stack brought to the reference's scale first: another scope,
    /// framed and turned its own way, Chris 17 Dec; tested on a 6.2x pair turned 90°, and pairs of different targets
    /// were still refused). Otherwise seiza's own limit, as before.
    fn onto(reference: &Path, a: &Path, b: Option<&Path>, tmp: &Path, free: bool) -> Result<(Vec<f32>, Option<Vec<f32>>), String> {
        let out = tmp.join("pair.fits");
        let mut args: Vec<&std::ffi::OsStr> = ["color", "narrowband", "--normalization", "none", "--crop", "none"].iter().map(std::ffi::OsStr::new).collect();
        if free {
            args.extend(["--max-registration-drift", "1000000"].iter().map(std::ffi::OsStr::new));
        }
        args.extend([std::ffi::OsStr::new("--ha"), reference.as_os_str(), std::ffi::OsStr::new("--oiii"), a.as_os_str()]);
        match b {
            Some(bp) => args.extend([std::ffi::OsStr::new("--sii"), bp.as_os_str(), std::ffi::OsStr::new("--palette"), std::ffi::OsStr::new("hos")]),
            None => args.extend([std::ffi::OsStr::new("--palette"), std::ffi::OsStr::new("hoo")]),
        }
        args.extend([std::ffi::OsStr::new("--output"), out.as_os_str()]);
        seiza(&args)?;
        let (v, w, h, n) = stored(&out)?;
        let _ = std::fs::remove_file(&out);
        let plane = w * h;
        if n < 3 || v.len() < plane * 3 {
            return Err("seiza's lined-up file has no OIII / SII planes".into());
        }
        Ok((v[plane..plane * 2].to_vec(), b.map(|_| v[plane * 2..plane * 3].to_vec())))
    }

    /// The largest box all the planes cover (finite, not 0): (x0, y0, x1, y1). Shrunk in from the edges all round;
    /// when one picture is tilted inside the other that gives up far too much (17 Dec, M 42 with a Seestar's LP at
    /// about 14 degrees: 24% of the frame kept where 58% was covered, and another such pair refused), so the largest
    /// covered rectangle is found too, trimmed the same way, and used when it keeps at least a tenth more. Only then:
    /// on ordinary pairs (two nights, one scope) it came out -0.6% to +6.7%, and those keep the box they always had.
    pub(super) fn covered(planes: &[&[f32]], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
        let ok = |i: usize| planes.iter().all(|p| p[i].is_finite() && p[i] != 0.0);
        let area = |b: &(usize, usize, usize, usize)| (b.2 - b.0) * (b.3 - b.1);
        let edges = trim(&ok, w, (0, 0, w, h));
        let inner = largest_rect(&ok, w, h).and_then(|b| trim(&ok, w, b));
        match (edges, inner) {
            (Some(e), Some(n)) => Some(if area(&n) * 10 >= area(&e) * 11 { n } else { e }),
            (e, n) => e.or(n),
        }
    }

    /// A box shrunk in from its edges until every edge is covered.
    fn trim(ok: &impl Fn(usize) -> bool, w: usize, (mut x0, mut y0, mut x1, mut y1): (usize, usize, usize, usize)) -> Option<(usize, usize, usize, usize)> {
        // A row or column counts as covered at 99.5% (a hot or dead pixel isn't a gap).
        let row = |y: usize, x0: usize, x1: usize| (x0..x1).filter(|&x| ok(y * w + x)).count() * 1000 >= (x1 - x0) * 995;
        let col = |x: usize, y0: usize, y1: usize| (y0..y1).filter(|&y| ok(y * w + x)).count() * 1000 >= (y1 - y0) * 995;
        loop {
            if x1 <= x0 + 16 || y1 <= y0 + 16 {
                return None;
            }
            let mut moved = false;
            if !row(y0, x0, x1) {
                y0 += 1;
                moved = true;
            }
            if !row(y1 - 1, x0, x1) {
                y1 -= 1;
                moved = true;
            }
            if !col(x0, y0, y1) {
                x0 += 1;
                moved = true;
            }
            if !col(x1 - 1, y0, y1) {
                x1 -= 1;
                moved = true;
            }
            if !moved {
                return Some((x0, y0, x1, y1));
            }
        }
    }

    /// The largest rectangle of covered 8 x 8 px cells (the largest rectangle under a histogram, row by row). A cell
    /// is covered when at least 8 of 9 samples across it are (a hot or dead pixel isn't a gap).
    fn largest_rect(ok: &impl Fn(usize) -> bool, w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
        const G: usize = 8;
        let (gw, gh) = (w / G, h / G);
        // How many covered cells stand above each column, this row included; the last one stays 0 and ends each run.
        let mut tall = vec![0usize; gw + 1];
        let mut best = (0usize, (0, 0, 0, 0));
        for gy in 0..gh {
            for gx in 0..gw {
                let n = (0..9).filter(|k| ok((gy * G + k / 3 * 3) * w + gx * G + k % 3 * 3)).count();
                tall[gx] = if n >= 8 { tall[gx] + 1 } else { 0 };
            }
            let mut open: Vec<usize> = Vec::new();
            for gx in 0..=gw {
                while let Some(&t) = open.last().filter(|&&t| tall[t] >= tall[gx]) {
                    open.pop();
                    let left = open.last().map_or(0, |v| v + 1);
                    let cells = tall[t] * (gx - left);
                    if cells > best.0 {
                        best = (cells, (left * G, (gy + 1 - tall[t]) * G, gx * G, (gy + 1) * G));
                    }
                }
                open.push(gx);
            }
        }
        (best.0 > 0).then_some(best.1)
    }

    fn crop(p: &[f32], w: usize, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> Vec<f32> {
        let mut out = Vec::with_capacity((x1 - x0) * (y1 - y0));
        for y in y0..y1 {
            out.extend_from_slice(&p[y * w + x0..y * w + x1]);
        }
        out
    }

    pub fn stacks(reference: &str, others: &[String]) -> Result<Vec<String>, String> {
        let cache = graxpert::cache_dir()?.parent().ok_or("no models folder")?.join("aligned-cache");
        std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        let mut key = format!("align 1|{}", id(reference)?);
        // Brought to the reference's pixel scale first (17 Dec): a pair that needs it gets its own key (every other
        // pair keeps the key, and the files, it had).
        if others.iter().any(|o| matches!((arcsec_per_px(Path::new(reference)), arcsec_per_px(Path::new(o))), (Some(r), Some(s)) if ((s / r) - 1.0).abs() > 0.08)) {
            key.push_str("|scaled 1");
        }
        for o in others {
            key.push('|');
            key.push_str(&id(o)?);
        }
        let set = hash(&key);
        let outs: Vec<PathBuf> = std::iter::once(reference).chain(others.iter().map(|s| s.as_str())).enumerate().map(|(i, _)| cache.join(format!("{set}-{i}.fits"))).collect();
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if outs.iter().all(|p| p.is_file()) {
            return Ok(outs.iter().map(|p| p.to_string_lossy().to_string()).collect());
        }
        let tmp = cache.join(format!("{set}-work"));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let result = (|| -> Result<Vec<String>, String> {
            let rf = as_fits(reference, &tmp)?;
            let (rv, w, h, rn) = stored(&rf)?;
            let plane = w * h;
            // seiza registers onto a mono reference: a colour reference's mean.
            let ref_mono = if rn >= 3 {
                let m: Vec<f32> = (0..plane).map(|i| (rv[i] + rv[plane + i] + rv[plane * 2 + i]) / 3.0).collect();
                let p = tmp.join("ref-mono.fits");
                write(&p, &[&m], w, h, &keep_cards(&rf))?;
                p
            } else {
                rf.clone()
            };
            // Each file's planes on the reference's grid.
            let mut moved: Vec<Vec<Vec<f32>>> = vec![(0..rn.min(3).max(1)).map(|c| rv[c * plane..(c + 1) * plane].to_vec()).collect()];
            for (i, o) in others.iter().enumerate() {
                let plain = as_fits(o, &tmp)?;
                let of = to_scale(Path::new(reference), Path::new(o), &plain, &tmp, i)?;
                let free = of != plain;
                // Refused, and a scale missing from either header: say so (a different scope can't be brought to scale).
                let unknown = arcsec_per_px(Path::new(reference)).is_none() || arcsec_per_px(Path::new(o)).is_none();
                let hint = |e: String| if unknown { format!("{e}. If they're from different scopes: their headers don't give the pixel scale, so they couldn't be brought to one scale first (stack them again in this version of RapidOne: its stacks keep it).") } else { e };
                let (_, ow, oh, on) = stored(&of)?;
                let _ = (ow, oh);
                if on >= 3 {
                    let [r, g, b] = [0, 1, 2].map(|c| tmp.join(format!("{i}-{c}.fits")));
                    seiza(&[std::ffi::OsStr::new("color"), std::ffi::OsStr::new("bands"), std::ffi::OsStr::new("--input"), of.as_os_str(), std::ffi::OsStr::new("--output"), r.as_os_str(), g.as_os_str(), b.as_os_str()])?;
                    let (rr, gg) = onto(&ref_mono, &r, Some(&g), &tmp, free).map_err(hint)?;
                    let (bb, _) = onto(&ref_mono, &b, None, &tmp, free).map_err(hint)?;
                    moved.push(vec![rr, gg.unwrap_or_default(), bb]);
                } else {
                    let (m, _) = onto(&ref_mono, &of, None, &tmp, free).map_err(hint)?;
                    moved.push(vec![m]);
                }
            }
            let all: Vec<&[f32]> = moved.iter().flatten().map(|p| p.as_slice()).collect();
            let bx = covered(&all, w, h).ok_or("The stacks hardly overlap once lined up: are they the same target?")?;
            let (cw, ch) = (bx.2 - bx.0, bx.3 - bx.1);
            let keep = keep_cards(&rf);
            for (planes, out) in moved.iter().zip(&outs) {
                let cut: Vec<Vec<f32>> = planes.iter().map(|p| crop(p, w, bx)).collect();
                let refs: Vec<&[f32]> = cut.iter().map(|p| p.as_slice()).collect();
                write(out, &refs, cw, ch, &keep)?;
            }
            Ok(outs.iter().map(|p| p.to_string_lossy().to_string()).collect())
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        graxpert::prune(&cache, 24);
        result
    }
}

/**
 * A Dwarf (Draco SHO edition) SHO session's file (Chris, 10 Dec): its HO stack (Ha + OIII through the HO filter)
 * as the main image and its SO stack (SII + OIII) as a second image in the same FITS (an IMAGE extension, FILTER
 * 'SO'), on the same grid. Verified on the C 20 test file: HO 20 frames, SO 39 frames, no offset between them.
 */
mod dwarf {
    use super::*;
    use sha2::{Digest, Sha256};

    /// Each image in a FITS: its header cards and where its data start.
    pub(super) fn hdus(path: &Path) -> Result<Vec<(std::collections::BTreeMap<String, String>, usize)>, String> {
        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let len = f.metadata().map_err(|e| e.to_string())?.len() as usize;
        let mut out = Vec::new();
        let mut pos = 0usize;
        let mut block = vec![0u8; 2880];
        use std::io::{Read, Seek, SeekFrom};
        while pos + 2880 <= len && out.len() < 8 {
            f.seek(SeekFrom::Start(pos as u64)).map_err(|e| e.to_string())?;
            let mut cards = std::collections::BTreeMap::new();
            let mut ended = false;
            for _ in 0..40 {
                f.read_exact(&mut block).map_err(|e| e.to_string())?;
                pos += 2880;
                for c in block.chunks(80) {
                    let t = String::from_utf8_lossy(c);
                    let k = t.get(..8).unwrap_or("").trim().to_string();
                    if k == "END" {
                        ended = true;
                        break;
                    }
                    if t.get(8..10) == Some("= ") && !k.is_empty() {
                        let v = t.get(10..).unwrap_or("").split('/').next().unwrap_or("").trim().trim_matches('\'').trim().to_string();
                        cards.insert(k, v);
                    }
                }
                if ended {
                    break;
                }
            }
            if !ended {
                break;
            }
            let num = |k: &str| cards.get(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            let naxis = num("NAXIS");
            let mut n: i64 = if naxis > 0 { 1 } else { 0 };
            for a in 1..=naxis {
                n *= num(&format!("NAXIS{a}"));
            }
            let bytes = (n * (num("BITPIX").abs() / 8)) as usize;
            out.push((cards, pos));
            pos += bytes.div_ceil(2880) * 2880;
        }
        Ok(out)
    }

    /// The file has an SO image beside its HO one.
    pub fn has_so(path: &Path) -> bool {
        is_fits(path)
            && hdus(path)
                .map(|h| h.len() >= 2 && h[0].0.get("FILTER").map(|f| f.eq_ignore_ascii_case("HO")).unwrap_or(false) && h[1..].iter().any(|(c, _)| c.get("FILTER").map(|f| f.eq_ignore_ascii_case("SO")).unwrap_or(false)))
                .unwrap_or(false)
    }

    /// One image's three planes, upright, each on 0..1 (the 16-bit range).
    fn planes(path: &Path, cards: &std::collections::BTreeMap<String, String>, at: usize, top_down: bool) -> Result<([Vec<f32>; 3], usize, usize), String> {
        let num = |k: &str| cards.get(k).and_then(|v| v.parse::<f64>().ok());
        let (w, h) = (num("NAXIS1").ok_or("no NAXIS1")? as usize, num("NAXIS2").ok_or("no NAXIS2")? as usize);
        if num("NAXIS3").unwrap_or(1.0) as usize != 3 {
            return Err("the Dwarf image isn't three planes".into());
        }
        let bitpix = num("BITPIX").unwrap_or(16.0) as i32;
        let (bzero, bscale) = (num("BZERO").unwrap_or(0.0), num("BSCALE").unwrap_or(1.0));
        let size = (bitpix.unsigned_abs() / 8) as usize;
        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        use std::io::{Read, Seek, SeekFrom};
        f.seek(SeekFrom::Start(at as u64)).map_err(|e| e.to_string())?;
        let mut raw = vec![0u8; w * h * 3 * size];
        f.read_exact(&mut raw).map_err(|e| format!("the Dwarf image is cut short: {e}"))?;
        let val = |c: &[u8]| -> f32 {
            let x = match bitpix {
                16 => i16::from_be_bytes([c[0], c[1]]) as f64,
                32 => i32::from_be_bytes([c[0], c[1], c[2], c[3]]) as f64,
                -32 => f32::from_be_bytes([c[0], c[1], c[2], c[3]]) as f64,
                _ => 0.0,
            };
            let v = x * bscale + bzero;
            (if bitpix == -32 { v } else { v / 65535.0 }) as f32
        };
        let plane = w * h;
        let out: [Vec<f32>; 3] = std::array::from_fn(|p| {
            let mut v = vec![0f32; plane];
            for y in 0..h {
                // Upright: a bottom-up file's last stored row is the top one.
                let sy = if top_down { y } else { h - 1 - y };
                for x in 0..w {
                    let i = (p * plane + sy * w + x) * size;
                    v[y * w + x] = val(&raw[i..i + size]);
                }
            }
            v
        });
        Ok((out, w, h))
    }

    fn median(v: &[f32]) -> f32 {
        let mut s: Vec<f32> = v.iter().step_by(17).copied().filter(|x| x.is_finite()).collect();
        if s.is_empty() {
            return 0.0;
        }
        let m = s.len() / 2;
        *s.select_nth_unstable_by(m, |a, b| a.total_cmp(b)).1
    }

    /// The SHO's three lines as one file (planes Ha, OIII, SII), in the cache: Ha the HO image's red, SII the SO
    /// image's red, OIII both images' green and blue, each above its own sky and weighted by its noise, the
    /// sky put back.
    pub fn sho_lines(path: &str) -> Result<String, String> {
        let cache = graxpert::cache_dir()?;
        let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        let mut hsh = Sha256::new();
        hsh.update(format!("dwarf sho 1|{path}|{}|{t}", m.len()));
        let out = cache.join(format!("{}.fits", &format!("{:x}", hsh.finalize())[..24]));
        if out.is_file() {
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().to_string());
        }
        let p = Path::new(path);
        let all = hdus(p)?;
        let so = all.iter().skip(1).find(|(c, _)| c.get("FILTER").map(|f| f.eq_ignore_ascii_case("SO")).unwrap_or(false)).ok_or("no SO image in the file")?;
        let td = rows_top_down(p);
        let (ho, w, h) = planes(p, &all[0].0, all[0].1, td)?;
        let (sop, sw, sh) = planes(p, &so.0, so.1, td)?;
        if (sw, sh) != (w, h) {
            return Err("The SO image isn't the same size as the HO one.".into());
        }
        // OIII from each image: the mean of green and blue, then the two put together by their noise.
        let o_of = |pl: &[Vec<f32>; 3]| -> Vec<f32> { pl[1].iter().zip(&pl[2]).map(|(g, b)| (g + b) * 0.5).collect() };
        let (o1, o2) = (o_of(&ho), o_of(&sop));
        let stats = |v: &[f32]| {
            let m = median(v);
            let d: Vec<f32> = v.iter().step_by(17).map(|x| (x - m).abs()).collect();
            (m, median(&d).max(1e-9))
        };
        let ((m1, d1), (m2, d2)) = (stats(&o1), stats(&o2));
        let (w1, w2) = (1.0 / (d1 * d1), 1.0 / (d2 * d2));
        let sky = (m1 * w1 + m2 * w2) / (w1 + w2);
        let oiii: Vec<f32> = o1.iter().zip(&o2).map(|(a, b)| sky + ((a - m1) * w1 + (b - m2) * w2) / (w1 + w2)).collect();
        drop((o1, o2));
        super::narrowband::write_planes_pub(&out, [&ho[0], &oiii, &sop[0]], w, h, "Ha (HO red), OIII (HO and SO), SII (SO red)")?;
        note_row_order(&out.to_string_lossy(), false);
        graxpert::prune(&cache, 8);
        Ok(out.to_string_lossy().to_string())
    }
}

/**
 * Broadband + HO (Chris, 17 Dec: "ok cool lets do that"): a one-shot colour stack shot through a dual-band Ha + OIII
 * filter (a Seestar's LP, L-eXtreme, Duo-Band …), already on the broadband stack's grid, split into its two lines as
 * the dual-band method does (`hoo::lines`, the research in reports/Dual band OSC HOO processing.md): Ha is the red,
 * OIII 0.65 green + 0.35 blue, blue first matched to green's noise. Each is kept at its own sky level (the lines go
 * in above their skies anyway). They then go into the broadband stack the way a mono Ha + OIII set does (Natural:
 * `effective`, Add lines, Starlight out), so the broadband stack stays the base and keeps its stars. No leak
 * unmixing (an OSC's green and blue pixels see a little Ha): left off, as HOO leaves it.
 *
 * Starless lines (17 Dec test: an HO from another scope has wider stars, and taking its starlight off pixel by pixel
 * left pink halos with teal centres on the broadband stars): when StarNet 2 is there the HO's stars come off first
 * (linear), so the lines bring only the nebula's glow and the broadband stack's stars stay exactly as shot. Their
 * match to the broadband channels then uses each line's bright-end spread WITH its stars (`spread`), measured on the
 * same small copy the preview measures on. Without StarNet: the lines with their stars (Starlight out takes them off).
 * Two mono 32-bit FITS in their own cache folder, made once per HO file.
 */
mod ho_split {
    use super::*;
    use sha2::{Digest, Sha256};

    static RUN: Mutex<()> = Mutex::new(());

    fn dir() -> Result<PathBuf, String> {
        let d = graxpert::cache_dir()?.parent().ok_or("no models folder")?.join("ho-split-cache");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        Ok(d)
    }

    /// One upright plane as a mono 32-bit FITS, bottom row first (as stacks are stored).
    fn write_mono(out: &Path, v: &[f32], w: usize, h: usize, what: &str) -> Result<(), String> {
        let cards = [card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "2", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), what), card("ROWORDER", "'BOTTOM-UP'", "bottom row first")];
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.reserve(w * h * 4 + 2880);
        for y in (0..h).rev() {
            for x in &v[y * w..(y + 1) * w] {
                let x = if x.is_finite() { *x } else { 0.0 };
                bytes.extend_from_slice(&x.to_be_bytes());
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        let tmp = out.with_extension("part");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, out).map_err(|e| e.to_string())
    }

    /// The split: the two lines' files, whether their stars are off, and each one's bright-end spread with its stars.
    #[derive(Debug, Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct HoLines {
        pub ha: String,
        pub oiii: String,
        pub starless: bool,
        /// Ha, OIII: the 99.5th percentile less the median, on the preview's small copy (`source`'s box), with stars.
        pub spread: [f32; 2],
        /// The HO's grain size in full-size px (`grain`).
        pub grain: f32,
        /// Ha's share taken out of green and blue (`leak_of`).
        pub leak: [f32; 2],
    }

    /**
     * How wide the line's grain is, in px (`grain_of`) (1: pixel to pixel, as a stack at its own scale; an HO enlarged onto a finer
     * broadband grid has blobs several px wide: neighbour correlation 0.87-0.91 measured on a 6.2x pair, 17 Dec): the
     * first step along the rows at which the fine detail (the line less a blur of it) is less than half alike, 1..24.
     */
    pub fn grain_of(v: &[f32], w: usize, h: usize) -> f32 {
        if w < 64 || h < 64 {
            return 1.0;
        }
        let mut fine: Vec<f32> = v.iter().zip(blur(v, w, h, 8)).map(|(a, b)| if a.is_finite() { a - b } else { 0.0 }).collect();
        // Stars and sharp edges held to 4x the grain's own spread, so the grain is what's measured.
        let lim = 4.0 * med_mad(&mut fine.iter().step_by((fine.len() / 200_000).max(1)).copied().collect::<Vec<f32>>()).1;
        fine.iter_mut().for_each(|x| *x = x.clamp(-lim, lim));
        let rows: Vec<usize> = (16..h - 16).step_by(((h - 32) / 200).max(1)).collect();
        let corr = |d: usize| {
            let (mut sxy, mut sxx) = (0f64, 0f64);
            for &y in &rows {
                let r = &fine[y * w..(y + 1) * w];
                for x in 16..w - 16 - d {
                    sxy += (r[x] * r[x + d]) as f64;
                    sxx += (r[x] * r[x]) as f64;
                }
            }
            if sxx > 0.0 { sxy / sxx } else { 0.0 }
        };
        (1..=24).find(|&d| corr(d) < 0.5).unwrap_or(24) as f32
    }

    /// A line's bright-end spread as the preview's match measures it: on a box-averaged copy at most 1600 px long.
    fn spread(v: &[f32], w: usize, h: usize) -> f32 {
        let k = (w.max(h) / 1600).max(1);
        let (sw, sh) = (w / k, h / k);
        let mut s = Vec::with_capacity(sw * sh);
        for y in 0..sh {
            for x in 0..sw {
                let mut acc = 0f32;
                for by in 0..k {
                    let row = (y * k + by) * w + x * k;
                    acc += v[row..row + k].iter().sum::<f32>();
                }
                s.push(acc / (k * k) as f32);
            }
        }
        let step = (s.len() / 200_000).max(1);
        let mut t: Vec<f32> = s.into_iter().step_by(step).filter(|x| x.is_finite()).collect();
        let (med, _) = med_mad(&mut t);
        let n = t.len();
        nth(&mut t, n * 995 / 1000) - med
    }

    /// A plane's pixel-to-pixel noise: the spread of the difference between pixels `grain` apart along the rows (so an
    /// enlarged HO's blobs don't hide it), over √2. Unlike the whole frame's spread, a nebula filling the frame doesn't
    /// count as noise.
    pub fn pixel_noise(v: &[f32], w: usize, h: usize, grain: f32) -> f32 {
        let d = (grain.round() as usize).clamp(1, w.saturating_sub(1).max(1));
        let step = ((w * h) / 400_000).max(1);
        let mut diffs: Vec<f32> = (0..w * h)
            .step_by(step)
            .filter(|i| i % w + d < w)
            .map(|i| v[i + d] - v[i])
            .filter(|x| x.is_finite())
            .collect();
        if diffs.is_empty() {
            return 0.0;
        }
        med_mad(&mut diffs).1 / std::f32::consts::SQRT_2
    }

    /// The two lines of an interleaved RGB dual-band picture: (Ha, OIII).
    /// `leak`: the share of Ha (red above its sky) in green and blue (`leak_of`), taken out of them first.
    pub fn lines_of(rgb: &[f32], leak: [f32; 2]) -> (Vec<f32>, Vec<f32>) {
        let step = (rgb.len() / 3 / 200_000).max(1);
        let stat = |c: usize| med_mad(&mut rgb.chunks_exact(3).step_by(step).map(|q| q[c]).filter(|x| x.is_finite()).collect::<Vec<f32>>());
        let (r, g, b) = (stat(0), stat(1), stat(2));
        // Blue matched to green's noise (`hoo::lines`'s kb).
        let kb = if b.1 > 1e-9 { g.1 / b.1 } else { 1.0 };
        let ha: Vec<f32> = rgb.chunks_exact(3).map(|q| q[0]).collect();
        let o3: Vec<f32> = rgb
            .chunks_exact(3)
            .map(|q| {
                let e = q[0] - r.0;
                g.0 + 0.65 * (q[1] - g.0 - leak[0] * e) + 0.35 * (q[2] - b.0 - leak[1] * e) * kb
            })
            .collect();
        (ha, o3)
    }

    /**
     * The share of the Ha that green and blue carry (Chris, 18 Dec: the glow came out pinkish-white, since the OIII
     * line carried Ha; in dark sky green and red don't correlate). Measured where Ha is well above its noise (5x its
     * PIXEL noise, `pixel_noise`: against the whole frame's spread only the white reflection nebula passed), as the
     * low end (20th percentile) of green's and blue's ratio to red on the picture averaged over the grain
     * (`leak_ratios`): Ha-only gas sits at the leak, real OIII and white light only add above it. [0, 0] with too
     * few such pixels; at most 1. `grain`: the HO's grain size (`grain_of`). Known: moves ~2x across targets for one
     * scope (S50 0.33-0.60). `leak_slope` (fine-detail slope) was tried and is NOT used: on starless HOs it read
     * 0.65-1.0, and it depends on the detail scale chosen (18 Dec).
     */
    pub fn leak_of(rgb: &[f32], w: usize, h: usize, grain: f32) -> [f32; 2] {
        let (mut rg, mut rb) = leak_ratios(rgb, w, h, grain, true);
        if rg.len() < 300 {
            return [0.0, 0.0];
        }
        [pct(&mut rg, 20).clamp(0.0, 1.0), pct(&mut rb, 20).clamp(0.0, 1.0)]
    }

    /**
     * The leak as the slope of green's (blue's) fine detail against red's, through zero (18 Dec: ratios of levels
     * moved ~2x for one scope from target to target, 0.33-0.60 on the S50, since smooth OIII or white glow adds to
     * them; this slope gave 0.41-0.60 S50, 0.22-0.35 S30 and matched a star-masked fit within ~0.05 wherever that had
     * thousands of pixels). Detail: the picture averaged over the grain less averaged over 4x it, on the pixels
     * `leak_ratios` picks. None with fewer than 300 pixels. Also the number of pixels used.
     */
    pub fn leak_slope(rgb: &[f32], w: usize, h: usize, grain: f32) -> Option<([f32; 2], usize)> {
        let step = (rgb.len() / 3 / 4_000_000).max(1);
        let stat = |c: usize| med_mad(&mut rgb.chunks_exact(3).step_by(step).map(|q| q[c]).filter(|x| x.is_finite()).collect::<Vec<f32>>());
        let sky = [stat(0).0, stat(1).0, stat(2).0];
        let plane = |c: usize| -> Vec<f32> { rgb.chunks_exact(3).map(|q| if q[c].is_finite() { q[c] } else { sky[c] }).collect() };
        let red = plane(0);
        let noise = pixel_noise(&red, w, h, grain);
        let rad = (grain.round() as usize).max(1);
        let fine = |v: &[f32]| -> (Vec<f32>, Vec<f32>) {
            let a = blur(v, w, h, rad);
            let b = blur(v, w, h, rad * 4);
            let d = a.iter().zip(&b).map(|(x, y)| x - y).collect();
            (a, d)
        };
        let (sr, fr) = fine(&red);
        drop(red);
        let (_, fg) = fine(&plane(1));
        let (_, fb) = fine(&plane(2));
        let (mut rr, mut rg, mut rb, mut n) = (0f64, 0f64, 0f64, 0usize);
        for (i, q) in rgb.chunks_exact(3).enumerate().step_by(step) {
            if q.iter().all(|x| x.is_finite()) && sr[i] - sky[0] > 5.0 * noise && q[0] < 0.95 {
                let r = fr[i] as f64;
                rr += r * r;
                rg += r * fg[i] as f64;
                rb += r * fb[i] as f64;
                n += 1;
            }
        }
        if n < 300 || rr <= 0.0 {
            return None;
        }
        Some(([((rg / rr) as f32).clamp(0.0, 1.0), ((rb / rr) as f32).clamp(0.0, 1.0)], n))
    }

    /// The `p`th percentile of `v`.
    pub fn pct(v: &mut [f32], p: usize) -> f32 {
        let n = v.len();
        nth(v, (n * p / 100).min(n.saturating_sub(1)))
    }

    /// Green's and blue's ratios to red above their skies, on pixels where red is >5x its pixel noise (`leak_of`).
    /// `smooth`: the ratios taken on the picture averaged over the HO's grain (18 Dec: on single pixels noise spreads
    /// the ratios, so their low end fell to 0.20-0.23 on the S50 Horsehead where the leak is ~0.4-0.6); the pixels
    /// picked are the same either way.
    pub fn leak_ratios(rgb: &[f32], w: usize, h: usize, grain: f32, smooth: bool) -> (Vec<f32>, Vec<f32>) {
        let step = (rgb.len() / 3 / 4_000_000).max(1);
        let stat = |c: usize| med_mad(&mut rgb.chunks_exact(3).step_by(step).map(|q| q[c]).filter(|x| x.is_finite()).collect::<Vec<f32>>());
        let (r, g, b) = (stat(0), stat(1), stat(2));
        let plane = |c: usize| -> Vec<f32> { rgb.chunks_exact(3).map(|q| if q[c].is_finite() { q[c] } else { [r.0, g.0, b.0][c] }).collect() };
        let red = plane(0);
        let noise = pixel_noise(&red, w, h, grain);
        let rad = (grain.round() as usize).max(1);
        let sm = |v: Vec<f32>| if smooth { blur(&v, w, h, rad) } else { v };
        let (sr, sg, sb) = (sm(red), sm(plane(1)), sm(plane(2)));
        let (mut rg, mut rb) = (Vec::new(), Vec::new());
        for (i, q) in rgb.chunks_exact(3).enumerate().step_by(step) {
            let e = q[0] - r.0;
            if q.iter().all(|x| x.is_finite()) && e > 5.0 * noise && q[0] < 0.95 {
                let es = (sr[i] - r.0).max(noise);
                rg.push((sg[i] - g.0) / es);
                rb.push((sb[i] - b.0) / es);
            }
        }
        (rg, rb)
    }

    pub fn split(path: &str) -> Result<HoLines, String> {
        let m = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        let mut starless = starnet::ready();
        let grain: f32;
        let leak: [f32; 2];
        let mut hsh = Sha256::new();
        hsh.update(format!("ho split 11|{path}|{}|{t}|{starless}", m.len()));
        let key = format!("{:x}", hsh.finalize())[..24].to_string();
        let d = dir()?;
        let (ha_out, o3_out, sp_out) = (d.join(format!("{key}-ha.fits")), d.join(format!("{key}-oiii.fits")), d.join(format!("{key}-spread.txt")));
        let s = |p: &Path| p.to_string_lossy().to_string();
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        let kept = std::fs::read_to_string(&sp_out).ok().and_then(|t| {
            let v: Vec<f32> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (v.len() == 6).then(|| ([v[0], v[1]], v[2] > 0.5, v[3], [v[4], v[5]]))
        });
        let spread_both = match kept.filter(|_| ha_out.is_file() && o3_out.is_file()) {
            Some((sp, sl, g, lk)) => {
                starless = sl;
                grain = g;
                leak = lk;
                for f in [&ha_out, &o3_out, &sp_out] {
                    let _ = std::fs::File::options().append(true).open(f).and_then(|f| f.set_modified(std::time::SystemTime::now()));
                }
                sp
            }
            None => {
                let planes = crate::astro::read_header(Path::new(path)).ok().and_then(|h| h.get("NAXIS3").and_then(|v| v.trim().parse::<u32>().ok())).unwrap_or(1);
                if planes < 3 {
                    return Err(format!("{} is a mono stack: an HO stack is a colour one (shot through a dual-band filter).", Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                }
                let (rgb, w, h) = load_linear(Path::new(path), 0)?;
                // StarNet failing (too small a picture …) leaves the lines with their stars, as without it.
                let sl = if starless {
                    let _stage = Stage::new("StarNet is taking the stars off the HO stack…");
                    let clipped: Vec<f32> = rgb.iter().map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }).collect();
                    starnet::starless_opts(&clipped, w, h, false, true).ok()
                } else {
                    None
                };
                starless = sl.is_some();
                // Ha's share in green and blue, measured on the starless copy when there is one (stars are white).
                let g0 = grain_of(&sl.as_deref().unwrap_or(&rgb).chunks_exact(3).map(|q| q[0]).collect::<Vec<f32>>(), w, h);
                leak = leak_of(sl.as_deref().unwrap_or(&rgb), w, h, g0);
                let (ha, o3) = lines_of(&rgb, leak);
                let sp = [spread(&ha, w, h), spread(&o3, w, h)];
                drop(rgb);
                let (mut ha, mut o3) = match sl {
                    Some(sl) => lines_of(&sl, leak),
                    None => (ha, o3),
                };
                grain = grain_of(&ha, w, h);
                // Each line spread over 0..1 (lowest 0, peak 1), its spread with it (17 Dec, measured on the PC: GraXpert's
                // blend maps its result back by the input's range, which only works for data spanning about 0..1, as
                // stacks do; a starless line came back at ~1%, and scaled to a peak of 1 alone, its sky at 0.5-0.75,
                // still lost 47%). The match takes out the scale and the offset anyway.
                let mut sp = sp;
                let [sp_ha, sp_o3] = &mut sp;
                for (line, s) in [(&mut ha, sp_ha), (&mut o3, sp_o3)] {
                    let (lo, hi) = line.iter().copied().filter(|x| x.is_finite()).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
                    if hi > lo {
                        line.iter_mut().for_each(|x| *x = (*x - lo) / (hi - lo));
                        *s /= hi - lo;
                    }
                }
                write_mono(&ha_out, &ha, w, h, if starless { "Ha (HO red), stars off" } else { "Ha (HO red)" })?;
                write_mono(&o3_out, &o3, w, h, if starless { "OIII (HO 0.65 green + 0.35 blue), stars off" } else { "OIII (HO 0.65 green + 0.35 blue)" })?;
                std::fs::write(&sp_out, format!("{} {} {} {} {} {}", sp[0], sp[1], u8::from(starless), grain, leak[0], leak[1])).map_err(|e| e.to_string())?;
                graxpert::prune(&d, 36);
                sp
            }
        };
        note_row_order(&s(&ha_out), false);
        note_row_order(&s(&o3_out), false);
        Ok(HoLines { ha: s(&ha_out), oiii: s(&o3_out), starless, spread: spread_both, grain, leak })
    }
}

/// Broadband + HO (Chris, 17 Dec): an HO stack (on the broadband stack's grid) as its Ha and OIII lines, (Ha, OIII).
#[tauri::command]
pub async fn astro_split_ho(path: String) -> Result<ho_split::HoLines, String> {
    tauri::async_runtime::spawn_blocking(move || ho_split::split(&path)).await.map_err(|e| e.to_string())?
}

/// Another stack in the same folder as the one opened, with a guess at what it is.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderStack {
    pub path: String,
    /// "rgb", "ha", "oiii", "sii", or (mono) "l", "r", "g", "b" when the name or header says; None: the user picks.
    pub kind: Option<String>,
}

/// What a stack is, from its header first (FILTER; three planes = colour), else its name (…_Ha, …_OIII, …_SII):
/// Chris, 15 Dec, "Yes, header first" (a FILTER names the filter the frames were shot through; a name can be anything).
fn stack_kind(path: &Path) -> Option<String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // TIFFs (and unreadable files) have no FITS header: their name alone says.
    let h = crate::astro::read_header(path).ok();
    // A calibration frame or master's FILTER says only where the filter wheel was (Bath M51's bias and darks: 'Ha'),
    // so for those the name says (IMAGETYP / FRAME: bias, dark, flat).
    let calibration = h.as_ref().is_some_and(|h| {
        ["IMAGETYP", "FRAME"].iter().filter_map(|k| h.get(*k)).any(|v| {
            let v = v.to_ascii_lowercase();
            v.contains("bias") || v.contains("dark") || v.contains("flat") || v.contains("offset")
        })
    });
    // FILTER, else the line Stack picked for the row (`RO_LINE`: frames with no FILTER, e.g. camera RAW, Chris 15 Dec).
    let f = if calibration {
        String::new()
    } else {
        h.as_ref()
            .and_then(|h| h.get("FILTER").map(|v| v.trim().trim_matches('\'').trim().to_ascii_lowercase()).filter(|v| !v.is_empty()).or_else(|| picked_line(h)))
            .unwrap_or_default()
    };
    match f.as_str() {
        "ha" | "h-alpha" | "halpha" | "h" => return Some("ha".into()),
        "oiii" | "o3" | "o" => return Some("oiii".into()),
        "sii" | "s2" | "s" => return Some("sii".into()),
        _ => {}
    }
    // A dual-band colour stack (Chris, 15 Dec: HO and SO in Import and merge), by its header before any name: a
    // file holding a whole SHO (HO + SO images) isn't one of the types; it opens as SHO by itself.
    if let (false, Some(h)) = (calibration, h.as_ref()) {
        if dwarf::has_so(path) {
            return None;
        }
        if let Some(l) = dual_line(path, h).filter(|_| !is_mono_fits(path)) {
            return Some(l.into());
        }
    }
    // Mono R, G, B and L stacks (Chris, 12 Dec), by FILTER or name ("M42_Red", "M42-L"); only a one-plane stack
    // (a colour camera's FILTER can name its filter wheel's L slot).
    if let Some(k) = channel_of_filter(&f).filter(|_| is_mono_fits(path)) {
        return Some(k.into());
    }
    if has_word(&name, &["oiii", "o3"]) {
        return Some("oiii".into());
    }
    if has_word(&name, &["sii", "s2"]) {
        return Some("sii".into());
    }
    if is_ha_name(&name) {
        return Some("ha".into());
    }
    if let Some(k) = channel_of_name(&name).filter(|_| is_mono_fits(path)) {
        return Some(k.into());
    }
    let h = h?;
    let colour = h.get("NAXIS").map(|v| v.trim() == "3").unwrap_or(false) && h.get("NAXIS3").map(|v| v.trim() == "3").unwrap_or(false);
    colour.then(|| "rgb".into())
}

/**
 * The other stacks in `path`'s folder (Chris, 10 Dec: "if there was more than 1 stack in a folder from a previous
 * session it would ask to include and then the combine menu would come up"): FITS (or TIFF) files that are stacks,
 * by name ("stack", "stacked") or header (STACKCNT, NCOMBINE), not calibration masters, StarNet's layers, or a
 * render folder's finished pictures; each with a guess at its type.
 */
#[tauri::command]
pub fn astro_folder_stacks(path: String) -> Vec<FolderStack> {
    let p = Path::new(&path);
    let Some(dir) = p.parent() else { return Vec::new() };
    if dir.file_name().map(|n| n.to_string_lossy().ends_with("_render")).unwrap_or(false) {
        return Vec::new();
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    // The file opened is an RGB / LRGB stack Combine made (`rgb_combine`).
    let from_mono = is_fits(p) && crate::astro::read_header(p).map(|h| h.contains_key("RO_SRCS")).unwrap_or(false);
    // The file opened holds a whole SHO (HO + SO images, Chris 15 Dec): its own HO and SO stacks aren't asked about.
    let whole_sho = is_fits(p) && dwarf::has_so(p);
    let mut out: Vec<FolderStack> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|f| f != p)
        .filter(|f| {
            let n = f.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let ext_ok = [".fit", ".fits", ".fts", ".tif", ".tiff"].iter().any(|e| n.ends_with(e));
            if !ext_ok || n.starts_with('.') || n.contains("master") || n.contains("_starless") || n.contains("_stars.") {
                return false;
            }
            // Mono R, G, B and L stacks are Import and merge's types too (Chris, 12 Dec), except beside an RGB / LRGB
            // file made from them: opening that one doesn't ask about its own parts again.
            if from_mono && channel_of_name(&n).is_some() {
                return false;
            }
            if n.contains("stack") || has_word(&n, &["rgb", "lrgb"]) {
                return true;
            }
            is_fits(f) && crate::astro::read_header(f).map(|h| h.contains_key("STACKCNT") || h.contains_key("NCOMBINE") || h.contains_key("RO_SRCS")).unwrap_or(false)
        })
        .map(|f| FolderStack { kind: stack_kind(&f), path: f.to_string_lossy().to_string() })
        .filter(|s| !(whole_sho && matches!(s.kind.as_deref(), Some("ho") | Some("so"))))
        // A whole SHO file opens as SHO by itself: not one of Import and merge's rows.
        .filter(|s| !(is_fits(Path::new(&s.path)) && dwarf::has_so(Path::new(&s.path))))
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    // A folder of hundreds of files is frames, not stacks: nothing to offer.
    if out.len() > 12 {
        return Vec::new();
    }
    out
}

/// What the stack opened is (the same guess), for Import and merge's first row.
#[tauri::command]
pub fn astro_stack_kind(path: String) -> Option<String> {
    stack_kind(Path::new(&path))
}

/// Stretch asks this on opening a stack: the mono narrowband set it belongs to, if it's one.
#[tauri::command]
pub fn astro_narrowband_set(path: String) -> Option<NarrowbandSet> {
    narrowband_set(Path::new(&path))
}

/// A stack and its Ha partner found in one folder (Colour + Ha): either may be the one opened.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StackPair {
    /// The colour (main) stack.
    pub colour: String,
    pub ha: Option<String>,
    /// OIII and SII stacks beside the colour one (Add lines, Chris 9 Dec: broadband + OIII or SII without a full
    /// Ha + OIII set, which `narrowband_set` takes instead).
    pub oiii: Option<String>,
    pub sii: Option<String>,
    /// The colour stack was shot through a dual-band filter (its FILTER: a Seestar's LP, an L-eXtreme, …):
    /// Stretch then shows Combine with HOO (Chris, 8 Dec: a Pacman shot with LP looked wrong as Natural).
    pub dual_band: bool,
    /// One file holding a whole SHO (Chris, 10 Dec: a Dwarf Draco's SHO session saves its HO stack and, as a
    /// second image in the same FITS, its SO stack): it opens as SHO.
    pub sho: bool,
    /// Shot with a Seestar (its header names one, or its frames do): HOO / Hubble's +30% colour.
    pub seestar: bool,
    /// An SO (SII + OIII) colour stack on its own (Chris, 15 Dec: "Stretch should only offer what's available"):
    /// no colour type fits it without its HO stack, so Stretch offers none and says to merge it with the HO.
    pub so_only: bool,
    /// The colour stack is broadband for certain (`broadband_filter`; Chris, 17 Dec: every broadband job): Stretch
    /// offers Broadband only.
    pub broadband: bool,
}

/**
 * A colour FITS stack whose header doesn't say how it was shot (no FILTER, no line picked in Stack, not a Dwarf SHO
 * file): its type read from its stars (`stackguess`), picked only when certain, else None and Stretch asks (Chris,
 * 15 Dec: "so it only shows the default if it's certain, otherwise a question"). `Ok(None)` when the header says (or
 * it isn't a colour FITS): nothing changes for those.
 */
#[tauri::command]
pub async fn astro_type_guess(path: String) -> Result<Option<crate::stackguess::TypeGuess>, String> {
    tauri::async_runtime::spawn_blocking(move || type_guess(Path::new(&path))).await.map_err(|e| e.to_string())?
}

pub(crate) fn type_guess(p: &Path) -> Result<Option<crate::stackguess::TypeGuess>, String> {
    if !matches!(p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref(), Some("fit" | "fits" | "fts")) {
        return Ok(None);
    }
    let Ok(h) = crate::astro::read_header(p) else { return Ok(None) };
    let filter = h.get("FILTER").map(|v| v.trim().trim_matches('\'').trim().to_string()).unwrap_or_default();
    let colour = h.get("NAXIS").map(|v| v.trim() == "3").unwrap_or(false) && h.get("NAXIS3").map(|v| v.trim() == "3").unwrap_or(false);
    if !filter.is_empty() || picked_line(&h).is_some() || !colour || dwarf::has_so(p) {
        return Ok(None);
    }
    crate::stackguess::guess(p).map(Some)
}

/// An SO (SII + OIII) colour stack, not a whole SHO file.
fn so_stack(path: &Path) -> bool {
    !dwarf::has_so(path) && crate::astro::read_header(path).ok().and_then(|h| dual_line(path, &h)) == Some("so") && !is_mono_fits(path)
}

/// Whether a FITS stack's FILTER names a dual-band (Ha + OIII) filter.
fn dual_band_filter(path: &Path) -> bool {
    crate::astro::read_header(path).ok().and_then(|h| dual_line(path, &h)) == Some("ho")
}

/**
 * A colour stack shot through a dual-band filter: "ho" (Ha + OIII) or "so" (SII + OIII, Chris 15 Dec), from the
 * line picked in Stack (`RO_LINE`) first, then FILTER. A bare "LP" is the Seestar's dual-band filter (Ha 20 nm /
 * OIII 30 nm); other gear can call a broadband light-pollution filter (L-Pro, CLS) "LP", so it counts only from a
 * Seestar (Chris, 8 Dec).
 */
fn dual_line(path: &Path, h: &std::collections::BTreeMap<String, String>) -> Option<&'static str> {
    match picked_line(h).as_deref() {
        Some("ho") => return Some("ho"),
        Some("so") => return Some("so"),
        _ => {}
    }
    let f = h.get("FILTER").map(|v| v.trim().trim_matches('\'').trim().to_ascii_lowercase()).unwrap_or_default();
    if f == "so" {
        return Some("so");
    }
    if f == "lp" {
        return (names_seestar(h) || shoot_from_seestar(path)).then_some("ho");
    }
    names_dual_band(&f).then_some("ho")
}

/// The line a stack's filter passes as picked in Stack (`RO_LINE`, written by a Manual Dual-band run), lower case.
fn picked_line(h: &std::collections::BTreeMap<String, String>) -> Option<String> {
    h.get("RO_LINE").map(|v| v.trim().trim_matches('\'').trim().to_ascii_lowercase()).filter(|v| !v.is_empty())
}

/// A FILTER (lower case, trimmed) that always means a dual-band (Ha + OIII) filter. A Dwarf (Draco, DWARF 3)
/// writes "HO" for its Ha + OIII filter (older firmware "Duo-Band"); Chris, 10 Dec.
fn names_dual_band(f: &str) -> bool {
    f == "ho" || ["extreme", "enhance", "duo", "dual", "ha+oiii", "haoiii", "nbz", "alp-t"].iter().any(|k| f.contains(k))
}

/**
 * Whether a colour FITS stack is broadband for certain, so Stretch offers Broadband only (Chris, 17 Dec: "this
 * broadband rule across all broadband jobs"):
 * - Stack picked it: a Manual Colour / Colour + Ha row, or a DwarfLab Broadband session (`RO_LINE` 'broadband').
 * - Combine made it from mono R, G, B (and L) stacks (FILTER 'RGB' / 'LRGB', `rgb_combine`).
 * - Its FILTER names a UV/IR-cut filter (a Seestar's IRCUT, a "UV/IR Cut", "UV-IR", …).
 * - A Dwarf's broadband filter: FILTER 'Astro' with a Dwarf named in its header (the line `dwarf_line_of` reads).
 * A dual-band FILTER or line still wins (`dual_line`, as before), and a whole SHO file is never broadband. Other
 * filters (light-pollution ones such as L-Pro or CLS) and no filter at all aren't read as broadband here, so they
 * keep every type.
 */
fn broadband_filter(path: &Path) -> bool {
    let Ok(h) = crate::astro::read_header(path) else { return false };
    let colour = h.get("NAXIS").map(|v| v.trim() == "3").unwrap_or(false) && h.get("NAXIS3").map(|v| v.trim() == "3").unwrap_or(false);
    if !colour || dual_line(path, &h).is_some() || dwarf::has_so(path) {
        return false;
    }
    match picked_line(&h).as_deref() {
        Some("broadband") => return true,
        Some(_) => return false,
        None => {}
    }
    let f = h.get("FILTER").map(|v| v.trim().trim_matches('\'').trim().to_string()).unwrap_or_default();
    names_broadband(&f) || (names_dwarf(&h) && f.eq_ignore_ascii_case("astro"))
}

/// A FILTER value that always means broadband: a UV/IR-cut filter, or RGB / LRGB (spaces, dashes, slashes and case
/// ignored).
fn names_broadband(f: &str) -> bool {
    let k: String = f.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    k.contains("ircut") || k.contains("uvir") || k == "rgb" || k == "lrgb"
}

/// Files Stretch made from a stack (GraXpert, Deblur, HOO in the cache): they keep the stack's own row
/// order, so they're read the same way round as the stack they came from.
static ROW_ORDER: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

fn note_row_order(path: &str, top_down: bool) {
    if let Ok(mut g) = ROW_ORDER.lock() {
        g.retain(|e| e.0 != path);
        g.push((path.to_string(), top_down));
        if g.len() > 64 {
            g.remove(0);
        }
    }
}

/**
 * Whether a FITS file's first row is the picture's top (Chris, 8 Dec: Seestar stacks came in upside
 * down). The FITS standard has the bottom row first, but a Seestar writes the top row first: its own
 * stack's plate solution confirms it (the CD matrix is mirrored when read bottom-first), and a seiza
 * stack of its frames keeps the frames' order. `ROWORDER` decides when a file has it; otherwise a
 * Seestar's file, or a stack (no camera named) made from a Seestar's frames.
 */
pub(crate) fn rows_top_down(path: &Path) -> bool {
    let key = path.to_string_lossy().to_string();
    if let Some(v) = ROW_ORDER.lock().ok().and_then(|g| g.iter().find(|e| e.0 == key).map(|e| e.1)) {
        return v;
    }
    let Ok(h) = crate::astro::read_header(path) else { return false };
    if let Some(v) = header_top_down(&h) {
        return v;
    }
    // A stack with no camera named (a seiza stack keeps its frames' row order and says nothing): its
    // first light frame decides (Chris, 9 Dec: "honour the orientation seiza delivers it").
    let names_camera = ["INSTRUME", "CREATOR", "TELESCOP"].iter().any(|k| h.get(*k).is_some_and(|v| !v.trim().trim_matches('\'').trim().is_empty()));
    !names_camera && frames_top_down(path).unwrap_or(false)
}

/**
 * What a header says about its row order, in order: `ROWORDER` (written by many capture programs); a
 * plate solution (the Seestar's and Dwarf's own stacks: its CD matrix is mirrored when read bottom row
 * first, so its sign tells the order, checked on a Seestar and a Dwarf stack 9 Dec); a Seestar or a
 * Dwarflab scope by name (their frames are stored top row first and carry neither). None: not known.
 */
pub(crate) fn header_top_down(h: &std::collections::BTreeMap<String, String>) -> Option<bool> {
    let num = |k: &str| h.get(k).and_then(|v| v.trim().trim_matches('\'').trim().parse::<f64>().ok());
    if let Some(r) = h.get("ROWORDER") {
        match r.trim().trim_matches('\'').trim().to_ascii_uppercase().as_str() {
            "TOP-DOWN" => return Some(true),
            "BOTTOM-UP" => return Some(false),
            _ => {}
        }
    }
    if let (Some(a), Some(d)) = (num("CD1_1"), num("CD2_2")) {
        let det = a * d - num("CD1_2").unwrap_or(0.0) * num("CD2_1").unwrap_or(0.0);
        if det != 0.0 {
            return Some(det > 0.0);
        }
    }
    if names_seestar(h) || names_dwarf(h) {
        return Some(true);
    }
    None
}

/// A Dwarflab scope by name (its frames name it in TELESCOP / INSTRUME: 'Draco', 'DWARF II', 'DWARF3' …).
fn names_dwarf(h: &std::collections::BTreeMap<String, String>) -> bool {
    ["INSTRUME", "CREATOR", "TELESCOP"].iter().any(|k| {
        h.get(*k).is_some_and(|v| {
            let v = v.trim().trim_matches('\'').trim().to_ascii_lowercase();
            v.contains("dwarf") || v.starts_with("draco")
        })
    })
}

/// The row order of the light frames a stack was made from (the first few FITS in its shoot's folder,
/// or beside it), when their headers say.
fn frames_top_down(stack: &Path) -> Option<bool> {
    for d in frame_dirs(stack) {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let frames: Vec<PathBuf> = rd.flatten().take(5000).map(|e| e.path()).filter(|p| is_fits(p) && p != stack).take(3).collect();
        for f in frames {
            if let Ok(h) = crate::astro::read_header(&f) {
                if let Some(v) = header_top_down(&h) {
                    return Some(v);
                }
            }
        }
    }
    None
}

/// A header naming a Seestar (it names itself in CREATOR, INSTRUME or TELESCOP: 'ZWO Seestar S30 Pro', 'S30 Pro_…').
/// A stack shot with a Seestar: its header names one, or (a seiza stack names no camera) its frames do.
fn is_seestar(path: &Path) -> bool {
    crate::astro::read_header(path).map(|h| names_seestar(&h)).unwrap_or(false) || shoot_from_seestar(path)
}

fn names_seestar(h: &std::collections::BTreeMap<String, String>) -> bool {
    ["INSTRUME", "CREATOR", "TELESCOP"].iter().any(|k| {
        h.get(*k).is_some_and(|v| {
            let v = v.trim().trim_matches('\'').trim().to_ascii_lowercase();
            v.contains("seestar") || v.starts_with("s30") || v.starts_with("s50")
        })
    })
}

/// The stack's own header doesn't say what took it (a seiza stack): the light frames in its shoot's folder do.
fn shoot_from_seestar(stack: &Path) -> bool {
    frame_dirs(stack).iter().any(|d| {
        let Ok(rd) = std::fs::read_dir(d) else { return false };
        rd.flatten()
            .take(5000)
            .map(|e| e.path())
            .filter(|p| is_fits(p) && p != stack)
            .take(3)
            .any(|p| crate::astro::read_header(&p).is_ok_and(|h| names_seestar(&h)))
    })
}

/**
 * Where a stack's light frames can be, nearest first: the folder its `…_stacked` folder sits in (stacks
 * made inside a Seestar's `<target>_sub`), the `<target>_sub` folder beside it (stacks made beside it, from 9
 * Dec, or moved there by hand), then the stack's own folder. Chris, 9 Dec: with the stack beside `_sub`, its
 * frames weren't found, so a Seestar stack read bottom row first (Pacman upside down) and wasn't taken as
 * dual-band.
 */
fn frame_dirs(stack: &Path) -> Vec<PathBuf> {
    let Some(dir) = stack.parent() else { return Vec::new() };
    let n = dir.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut out = Vec::new();
    if n.ends_with("_stacked") || n.ends_with("_render") {
        if let Some(up) = dir.parent() {
            out.push(up.to_path_buf());
            let stem = stack.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let sub = up.join(format!("{}_sub", target_of(&stem)));
            if sub.is_dir() {
                out.push(sub);
            }
        }
    }
    out.push(dir.to_path_buf());
    out
}

/// Whether a file name marks an Ha stack: "Ha" (or "H-alpha") as a word in it.
/// Whether a file's name has `words` (any of them) as a word: "M42_OIII.fits", "M42-sii.tif".
fn has_word(name: &str, words: &[&str]) -> bool {
    let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or(name).to_ascii_lowercase();
    stem.split(|c: char| c == '_' || c == '-' || c == ' ' || c == '.').any(|w| words.contains(&w))
}

/// A mono colour channel named in a file's name: "l", "r", "g" or "b" (Chris, 12 Dec: mono LRGB).
fn channel_of_name(name: &str) -> Option<&'static str> {
    if has_word(name, &["l", "lum", "luminance"]) {
        Some("l")
    } else if has_word(name, &["r", "red"]) {
        Some("r")
    } else if has_word(name, &["g", "green"]) {
        Some("g")
    } else if has_word(name, &["b", "blue"]) {
        Some("b")
    } else {
        None
    }
}

/// A FITS FILTER (lower case, trimmed) naming a mono colour filter: "l", "r", "g" or "b".
fn channel_of_filter(f: &str) -> Option<&'static str> {
    match f {
        "l" | "lum" | "luminance" | "clear" => Some("l"),
        "r" | "red" => Some("r"),
        "g" | "green" => Some("g"),
        "b" | "blue" => Some("b"),
        _ => None,
    }
}

fn is_ha_name(name: &str) -> bool {
    let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or(name).to_ascii_lowercase();
    let words: Vec<&str> = stem.split(|c: char| c == '_' || c == '-' || c == ' ' || c == '.').collect();
    words.iter().any(|w| *w == "ha" || *w == "halpha") || stem.contains("h-alpha") || stem.contains("h_alpha")
}

/**
 * Stretch's Open file (Chris, 1 Dec): the stacks beside the file opened, so Colour + Ha comes as a pair
 * whichever of the two was picked. Stacks are TIFFs and FITS; renders, star-separation layers and
 * Siril's own sub-stacks don't count. With several colour candidates, the one sharing most of its name
 * with the Ha (or the opened file) wins.
 */
#[tauri::command]
pub fn astro_stack_pair(path: String) -> Result<StackPair, String> {
    let p = Path::new(&path);
    let dir = p.parent().ok_or("no folder")?;
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let stackish = |n: &str| {
        let l = n.to_ascii_lowercase();
        (l.ends_with(".tif") || l.ends_with(".tiff") || l.ends_with(".fit") || l.ends_with(".fits") || l.ends_with(".fts"))
            && !l.contains("_starless")
            && !l.contains("_stars.")
            && !l.starts_with('.')
    };
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| stackish(n))
        .collect();
    files.sort();
    let common = |a: &str, b: &str| a.chars().zip(b.chars()).take_while(|(x, y)| x.eq_ignore_ascii_case(y)).count();
    let full = |n: &str| dir.join(n).to_string_lossy().to_string();
    // A mono narrowband set (Chris, 8 Dec): its Ha opens (Stretch combines the set), never paired as Colour + Ha.
    if let Some(nb) = narrowband_set(p) {
        return Ok(StackPair { colour: nb.ha, ha: None, oiii: None, sii: None, dual_band: false, sho: false, seestar: false, so_only: false, broadband: false });
    }
    // Each stack's line from its header first, else its name (`stack_kind`; Chris, 15 Dec: header first).
    let kinds: std::collections::HashMap<String, Option<String>> = files.iter().chain(std::iter::once(&name)).map(|n| (n.clone(), stack_kind(&dir.join(n)))).collect();
    let kind_is = |n: &str, k: &str| kinds.get(n).and_then(|x| x.as_deref()) == Some(k);
    let is_ha = |n: &str| kind_is(n, "ha");
    let is_o3 = |n: &str| kind_is(n, "oiii");
    let is_s2 = |n: &str| kind_is(n, "sii");
    let is_line = |n: &str| is_ha(n) || is_o3(n) || is_s2(n);
    // The colour stack: the one opened, or (a line opened) the other stack sharing most of its name.
    let colour = if is_line(&name) { files.iter().filter(|n| !is_line(n)).max_by_key(|n| common(n, &name)).map(|n| full(n)) } else { Some(path.clone()) };
    let Some(colour) = colour else {
        return Ok(StackPair { dual_band: dual_band_filter(p), sho: dwarf::has_so(p), seestar: is_seestar(p), so_only: so_stack(p), broadband: broadband_filter(p), colour: path, ha: None, oiii: None, sii: None });
    };
    let cname = Path::new(&colour).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let partner = |want: &dyn Fn(&str) -> bool| files.iter().filter(|n| want(n) && **n != cname).max_by_key(|n| common(n, &cname)).map(|n| full(n));
    Ok(StackPair { dual_band: dual_band_filter(Path::new(&colour)), sho: dwarf::has_so(Path::new(&colour)), seestar: is_seestar(Path::new(&colour)), so_only: so_stack(Path::new(&colour)), broadband: broadband_filter(Path::new(&colour)), ha: partner(&is_ha), oiii: partner(&is_o3), sii: partner(&is_s2), colour })
}

/**
 * A FITS stack as a picture for the library and Edit (Chris, 1 Dec: FITS in the library): Stretch's
 * default look (neutral background, white balanced on the stars, Linked auto stretch), 16-bit sRGB-ish.
 * Stretch itself still works on the linear data.
 */
pub fn fits_display(path: &Path) -> Result<image::DynamicImage, String> {
    let (lin, w, h) = load_linear(path, 0)?;
    // Measured on a small copy (fast), applied to the whole.
    let k = (w.max(h) / 1600).max(1);
    let (sw, sh) = (w / k, h / k);
    let mut small = vec![0f32; sw * sh * 3];
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0f32; 3];
            for by in 0..k {
                let row = ((y * k + by) * w + x * k) * 3;
                for bx in 0..k {
                    for c in 0..3 {
                        acc[c] += lin[row + bx * 3 + c];
                    }
                }
            }
            for c in 0..3 {
                small[(y * sw + x) * 3 + c] = acc[c] / (k * k) as f32;
            }
        }
    }
    let p = StretchParams { balance: true, ..Default::default() };
    let plan = measure(&small, None, sw, sh, &lin, w, h, &p);
    let out = apply(&plan, &lin, None, w, h, &Geo::whole(w, h, w, h), &p);
    let px: Vec<u16> = out.iter().map(|v| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16).collect();
    Ok(image::DynamicImage::ImageRgb16(image::ImageBuffer::from_raw(w as u32, h as u32, px).ok_or("bad size")?))
}

/// Whether a path is a FITS file (by extension).
pub fn is_fits_file(path: &Path) -> bool {
    is_fits(path)
}

// ---------------------------------------------------------------------------------------------
// StarNet 2
// ---------------------------------------------------------------------------------------------

/// RC Astro's tools, bought and installed by the user (Chris, 25 Dec).
pub mod rcastro;

pub mod starnet {
    //! StarNet 2 (Mikita Misiura, starnetastro.com), downloaded on demand from its official site and run
    //! as its own program. Its licence (revision 2026-09-07, section 2) allows an app to "help users
    //! download, install and update the Software directly from the official download sources", to run
    //! "the supplied CLI executable as a separate process", provided the app names StarNet 2 as doing
    //! the work, shows its full licence and gets the user's acceptance first. Bundling it in RapidOne,
    //! mirroring it or using its weights directly is NOT allowed (sections 2 and 5): never ship it.
    //!
    //! Flow: `prepare` downloads the official ZIP (checked against the published SHA-256) into
    //! `<models>/starnet2.download/` and returns its LICENSE.txt to show; `accept` unpacks it to
    //! `<models>/starnet2/` and records the acceptance (with the licence's revision, so a new revision
    //! asks again); `decline` deletes the download.
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Read;

    pub struct Package {
        pub url: &'static str,
        pub sha256: &'static str,
        /// The folder inside the ZIP.
        pub folder: &'static str,
        pub exe: &'static str,
    }

    /// The official 2.6.2 (build 0242) command-line packages (starnetastro.com/cli-tools/starnet/).
    #[cfg(target_os = "linux")]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://download.starnetastro.com/starnet2_linux_2.6.2-0242_ORT_x64_cli.zip",
        sha256: "066a7683f0321ae8400d3bc1023a48747ac228e1d14e76b5d39c4e48cbce4920",
        folder: "starnet2_linux_2.6.2-0242_ORT_x64_cli",
        exe: "starnet2",
    });
    #[cfg(target_os = "windows")]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://download.starnetastro.com/starnet2_win_2.6.2-0242_ORT_x64_cli.zip",
        sha256: "fbd5c7bdbbbee0cdbabf101b2c7ac2af3d33e3c477f9585f38f98b882f1551a0",
        folder: "starnet2_win_2.6.2-0242_ORT_x64_cli",
        exe: "starnet2.exe",
    });
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://download.starnetastro.com/starnet2_macos-arm64_2.6.2-0242_COREML_arm64_cli.zip",
        sha256: "dfeb471e983a9de1233b439a8c56d3e373ed26e37c85aababe737187d164d20f",
        folder: "starnet2_macos-arm64_2.6.2-0242_COREML_arm64_cli",
        exe: "starnet2",
    });
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://download.starnetastro.com/starnet2_macos-x64_2.6.2-0242_ORT_x64_cli.zip",
        sha256: "e0af667ae9d1a0e6d869d5fdef1738aa2c9077dc62bcbada706a88d9cc6a524a",
        folder: "starnet2_macos-x64_2.6.2-0242_ORT_x64_cli",
        exe: "starnet2",
    });
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    pub const PACKAGE: Option<Package> = None;

    fn root() -> Option<PathBuf> {
        crate::mask::user_models_dir()
    }

    fn installed_dir() -> Option<PathBuf> {
        root().map(|r| r.join("starnet2"))
    }

    fn exe() -> Option<PathBuf> {
        let p = PACKAGE.as_ref()?;
        let e = installed_dir()?.join(p.folder).join(p.exe);
        e.is_file().then_some(e)
    }

    /// The licence revision accepted, from `starnet2/ACCEPTED` (written on acceptance).
    fn accepted_revision() -> Option<String> {
        std::fs::read_to_string(installed_dir()?.join("ACCEPTED")).ok().map(|s| s.trim().to_string())
    }

    fn revision_of(licence: &str) -> String {
        licence.lines().find_map(|l| l.trim().strip_prefix("Revision:").map(|r| r.trim().to_string())).unwrap_or_default()
    }

    /// Installed, and its licence accepted.
    pub fn ready() -> bool {
        exe().is_some() && accepted_revision().is_some()
    }

    #[derive(Debug, Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Status {
        /// "ready", "not-installed", or "unsupported" (no package for this machine).
        pub state: String,
        pub revision: Option<String>,
    }

    pub fn status() -> Status {
        let state = if PACKAGE.is_none() {
            "unsupported"
        } else if ready() {
            "ready"
        } else {
            "not-installed"
        };
        Status { state: state.into(), revision: accepted_revision() }
    }

    fn zip_path() -> Option<PathBuf> {
        root().map(|r| r.join("starnet2.download").join("starnet2.zip"))
    }

    /// Downloads the official package (resumable; `progress(have, total)`) and returns its licence text.
    pub fn prepare(mut progress: impl FnMut(u64, u64)) -> Result<String, String> {
        let p = PACKAGE.as_ref().ok_or("StarNet 2 has no package for this kind of computer.")?;
        let zip = zip_path().ok_or("no folder for downloads")?;
        std::fs::create_dir_all(zip.parent().unwrap()).map_err(|e| e.to_string())?;
        let good = |z: &Path| -> bool {
            let Ok(mut f) = std::fs::File::open(z) else { return false };
            let mut h = Sha256::new();
            let mut buf = vec![0u8; 1 << 20];
            loop {
                match f.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => h.update(&buf[..n]),
                    Err(_) => return false,
                }
            }
            format!("{:x}", h.finalize()) == p.sha256
        };
        if !good(&zip) {
            let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
            let resp = agent.get(p.url).call().map_err(|e| format!("Couldn't reach starnetastro.com ({e}). Check the internet connection and try again."))?;
            let total = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0u64);
            let mut body = resp.into_body().into_reader();
            let mut out = std::fs::File::create(&zip).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 1 << 20];
            let mut have = 0u64;
            loop {
                let n = body.read(&mut buf).map_err(|e| format!("The download broke off ({e}). Try again."))?;
                if n == 0 {
                    break;
                }
                std::io::Write::write_all(&mut out, &buf[..n]).map_err(|e| format!("Couldn't save the download ({e}). Is the disk full?"))?;
                have += n as u64;
                progress(have, total);
            }
            drop(out);
            if !good(&zip) {
                let _ = std::fs::remove_file(&zip);
                return Err("The StarNet 2 download didn't match its official checksum, so it wasn't used. Try again.".into());
            }
        }
        let f = std::fs::File::open(&zip).map_err(|e| e.to_string())?;
        let mut a = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
        let mut licence = String::new();
        a.by_name(&format!("{}/LICENSE.txt", p.folder)).map_err(|e| e.to_string())?.read_to_string(&mut licence).map_err(|e| e.to_string())?;
        Ok(licence)
    }

    /// The licence accepted: unpacks the download and records the acceptance.
    pub fn accept() -> Result<Status, String> {
        let p = PACKAGE.as_ref().ok_or("unsupported")?;
        let zip = zip_path().ok_or("no folder")?;
        let dest = installed_dir().ok_or("no folder")?;
        let f = std::fs::File::open(&zip).map_err(|_| "Download StarNet 2 first.".to_string())?;
        let mut a = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
        let mut licence = String::new();
        a.by_name(&format!("{}/LICENSE.txt", p.folder)).map_err(|e| e.to_string())?.read_to_string(&mut licence).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        a.extract(&dest).map_err(|e| format!("Couldn't unpack StarNet 2 ({e})"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let e = dest.join(p.folder).join(p.exe);
            let _ = std::fs::set_permissions(&e, std::fs::Permissions::from_mode(0o755));
        }
        let rev = revision_of(&licence);
        std::fs::write(dest.join("ACCEPTED"), if rev.is_empty() { "accepted".to_string() } else { rev }).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(zip.parent().unwrap());
        Ok(status())
    }

    /// StarNet on the graphics card (Chris, 9 Dec: "default to GPU with CPU fallback"). StarNet's
    /// own README: "Advanced NVIDIA users can replace the bundled ONNX Runtime files with a compatible
    /// ONNX Runtime GPU runtime ... If CUDA is unavailable or incomplete, StarNet2 falls back to CPU
    /// execution from the same executable." StarNet's files are left as they are: Microsoft's official
    /// ONNX Runtime GPU build of the SAME version (its symbols are versioned: 1.26.0 only) goes in a folder
    /// of its own, put ahead of StarNet's on the library path. It needs the NVIDIA driver, CUDA 13 and
    /// cuDNN 9 on the machine; without them StarNet goes on with the CPU by itself. MIT licence (kept
    /// with it). Linux only so far: Windows and macOS keep StarNet's own runtime.
    pub mod gpu {
        use super::*;

        #[cfg(target_os = "linux")]
        const RUNTIME: Option<(&str, &str, &str)> = Some((
            "https://github.com/microsoft/onnxruntime/releases/download/v1.26.0/onnxruntime-linux-x64-gpu_cuda13-1.26.0.tgz",
            "aa619d5701bbe58046cc998b21e692d5b2aefac1479f375c4b988526cb80befa",
            "onnxruntime-linux-x64-gpu-1.26.0",
        ));
        #[cfg(not(target_os = "linux"))]
        const RUNTIME: Option<(&str, &str, &str)> = None;
        /// What StarNet needs from it, and the notices that go with it.
        const FILES: [(&str, &str); 5] = [
            ("lib/libonnxruntime.so.1.26.0", "libonnxruntime.so.1"),
            ("lib/libonnxruntime_providers_cuda.so", "libonnxruntime_providers_cuda.so"),
            ("lib/libonnxruntime_providers_shared.so", "libonnxruntime_providers_shared.so"),
            ("LICENSE", "LICENSE"),
            ("ThirdPartyNotices.txt", "ThirdPartyNotices.txt"),
        ];

        static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

        fn dir() -> Option<PathBuf> {
            root().map(|r| r.join("starnet2-gpu"))
        }

        /// An NVIDIA card with its driver loaded.
        fn nvidia() -> bool {
            Path::new("/proc/driver/nvidia/version").is_file()
        }

        /// The runtime's folder, when it's there and hasn't failed this session.
        pub fn lib_dir() -> Option<PathBuf> {
            if FAILED.load(std::sync::atomic::Ordering::Relaxed) || RUNTIME.is_none() || !nvidia() {
                return None;
            }
            let d = dir()?;
            FILES.iter().all(|(_, to)| d.join(to).is_file()).then_some(d)
        }

        pub fn failed(why: &str) {
            eprintln!("StarNet 2: the GPU runtime failed, so the CPU from now on this session: {}", why.lines().last().unwrap_or(""));
            FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
        }

        /// Fetches the runtime once, in the background (StarNet runs on the CPU meanwhile).
        pub fn ensure() {
            if RUNTIME.is_none() || !nvidia() || lib_dir().is_some() || STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            std::thread::spawn(|| match fetch() {
                Ok(()) => eprintln!("StarNet 2: GPU runtime ready"),
                Err(e) => eprintln!("StarNet 2: couldn't get the GPU runtime ({e}); staying on the CPU"),
            });
        }

        fn fetch() -> Result<(), String> {
            let (url, sha, folder) = RUNTIME.ok_or("none for this system")?;
            let d = dir().ok_or("no folder")?;
            let part = d.with_extension("download");
            let _ = std::fs::remove_dir_all(&part);
            std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
            let tgz = part.join("runtime.tgz");
            let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
            let resp = agent.get(url).call().map_err(|e| e.to_string())?;
            let mut body = resp.into_body().into_reader();
            let mut f = std::fs::File::create(&tgz).map_err(|e| e.to_string())?;
            let mut h = Sha256::new();
            let mut buf = vec![0u8; 1 << 20];
            loop {
                let n = body.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
                std::io::Write::write_all(&mut f, &buf[..n]).map_err(|e| e.to_string())?;
            }
            drop(f);
            if format!("{:x}", h.finalize()) != sha {
                let _ = std::fs::remove_dir_all(&part);
                return Err("the download didn't match Microsoft's published checksum".into());
            }
            let mut tar = std::process::Command::new("tar");
            tar.arg("-xzf").arg(&tgz).arg("-C").arg(&part);
            for (from, _) in FILES {
                tar.arg(format!("{folder}/{from}"));
            }
            let st = tar.status().map_err(|e| format!("tar: {e}"))?;
            if !st.success() {
                let _ = std::fs::remove_dir_all(&part);
                return Err("couldn't unpack it".into());
            }
            let ready = part.join("ready");
            std::fs::create_dir_all(&ready).map_err(|e| e.to_string())?;
            for (from, to) in FILES {
                std::fs::rename(part.join(folder).join(from), ready.join(to)).map_err(|e| e.to_string())?;
            }
            let _ = std::fs::remove_dir_all(&d);
            std::fs::rename(&ready, &d).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir_all(&part);
            Ok(())
        }
    }

    /// After a run: the graphics card's runtime fetched in the background if this machine can use it.
    fn ensure_gpu() {
        gpu::ensure();
    }

    pub fn decline() {
        if let Some(z) = zip_path() {
            let _ = std::fs::remove_dir_all(z.parent().unwrap());
        }
    }

    /// StarNet 2's starless version of a stretched RGB picture (its own program).
    pub fn starless(rgb: &[f32], w: usize, h: usize, upsample: bool) -> Result<Vec<f32>, String> {
        starless_opts(rgb, w, h, upsample, false)
    }

    /// `linear`: a linear picture (on 0..1), which StarNet brightens itself for its network (per-channel
    /// MTF) and gives back linear (its `--linear`).
    pub fn starless_opts(rgb: &[f32], w: usize, h: usize, upsample: bool, linear: bool) -> Result<Vec<f32>, String> {
        let exe = exe().ok_or("StarNet 2 isn't installed.")?;
        if w < 512 || h < 512 {
            return Err("StarNet 2 needs a picture at least 512 px each way.".into());
        }
        let tmp = std::env::temp_dir().join(format!("rapidone-starnet-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let input = tmp.join("in.fits");
        let output = tmp.join("out.fits");
        // Float FITS in [0, 1].
        let clipped: Vec<f32> = rgb.iter().map(|v| v.clamp(0.0, 1.0)).collect();
        super::write_fits(&input, &clipped, w, h, None)?;
        let lib = exe.parent().unwrap().join("lib");
        let run = |gpu: Option<&Path>| {
            let mut cmd = std::process::Command::new(&exe);
            // A stretched picture (after Stretch's stretch, as AstroWizard removes stars), as float FITS in [0, 1].
            // (Not --quiet: its log names the backend it used, for the line below.)
            cmd.arg("--input").arg(&input).arg("--output").arg(&output);
            if upsample {
                cmd.arg("--upsample");
            }
            if linear {
                cmd.arg("--linear");
            }
            // The graphics card's ONNX Runtime (`gpu`) ahead of StarNet's own, which it then loads instead.
            #[cfg(target_os = "linux")]
            cmd.env("LD_LIBRARY_PATH", match gpu {
                Some(g) => std::env::join_paths([g, lib.as_path()]).unwrap_or_else(|_| lib.clone().into_os_string()),
                None => lib.clone().into_os_string(),
            });
            #[cfg(target_os = "macos")]
            cmd.env("DYLD_LIBRARY_PATH", &lib);
            let _ = (&lib, gpu);
            cmd.output().map_err(|e| format!("couldn't start StarNet 2 ({e})"))
        };
        ensure_gpu();
        let _stage = super::Stage::new("StarNet 2 is separating the stars…");
        let t = std::time::Instant::now();
        let gpu = gpu::lib_dir();
        let mut out = run(gpu.as_deref())?;
        let mut on = "";
        // The graphics card's runtime failed (StarNet itself goes on with the CPU when CUDA can't start;
        // this is for anything else): the CPU, and not the graphics card again this session.
        if gpu.is_some() && !out.status.success() {
            gpu::failed(&String::from_utf8_lossy(&out.stderr));
            out = run(None)?;
            on = " (the GPU runtime failed)";
        }
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let backend = log.lines().find_map(|l| l.split_once("Backend: ").map(|(_, b)| b.trim().to_string())).unwrap_or_else(|| "backend not named".into());
        eprintln!("StarNet 2: {w}x{h}{} in {:.1} s on {backend}{on}", if upsample { " upsampled" } else { "" }, t.elapsed().as_secs_f32());
        if !out.status.success() {
            let _ = std::fs::remove_dir_all(&tmp);
            let msg = String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("stopped").to_string();
            return Err(format!("StarNet 2: {msg}"));
        }
        let (v, ow, oh, planes) = read_fits_f32(&output)?;
        let _ = std::fs::remove_dir_all(&tmp);
        if (ow as usize, oh as usize) != (w, h) {
            return Err("StarNet 2 gave back a different size.".into());
        }
        // Back to interleaved RGB, rows top-down (we wrote them bottom-up, as FITS has them).
        let plane = w * h;
        let mut res = vec![0f32; rgb.len()];
        for c in 0..3 {
            let pl = if planes as usize >= 3 { c } else { 0 };
            for y in 0..h {
                for x in 0..w {
                    res[(y * w + x) * 3 + c] = v[pl * plane + (h - 1 - y) * w + x];
                }
            }
        }
        Ok(res)
    }
}

#[tauri::command]
pub fn starnet_status() -> starnet::Status {
    starnet::status()
}

/// Downloads StarNet 2 from its official site (progress as `starnet-download` events) and returns its
/// licence to show; nothing is installed or run until `starnet_accept`.
#[tauri::command]
pub async fn starnet_prepare(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Emitter;
    tauri::async_runtime::spawn_blocking(move || {
        starnet::prepare(|have, total| {
            let _ = app.emit("starnet-download", (have, total));
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn starnet_accept() -> Result<starnet::Status, String> {
    tauri::async_runtime::spawn_blocking(starnet::accept).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn starnet_decline() {
    starnet::decline();
}

pub mod graxpert {
    //! GraXpert (github.com/Dark-Matters-Astro/GraXpert, GPL-3.0), downloaded on demand from its official
    //! GitHub release and run as its own program for Stretch's Background (AI background extraction) and
    //! Noise (AI denoising) (Chris, 6-7 Dec: AstroWizard's order). Its AI models are CC BY-NC-SA 4.0 and
    //! GraXpert fetches them itself on first use. The user reads both licences and accepts first, as with
    //! StarNet 2. Our own Gradient and Reduce stay as the fallback (no GraXpert, or not accepted).
    //!
    //! Flow: `prepare` downloads the release ZIP (checked against GitHub's SHA-256) and the licence texts
    //! from the same release tag into `<models>/graxpert.download/`, returning the licences to show;
    //! `accept` unpacks to `<models>/graxpert/` and records the acceptance; `decline` deletes the download.
    //! Each platform gets the release's own package (1.3.3): Linux the ZIP, Windows the .msi (unpacked with
    //! `msiexec /a`, an administrative copy: nothing is installed in Windows' list of programs), macOS the
    //! .dmg (mounted read-only with `hdiutil`, GraXpert.app copied out with `ditto`, then detached).
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Read;

    pub struct Package {
        pub url: &'static str,
        pub sha256: &'static str,
        pub tag: &'static str,
        /// The folder the program is in, once unpacked.
        pub folder: &'static str,
        pub exe: &'static str,
        /// The package's kind, and the downloaded file's extension: "zip", "msi" or "dmg".
        pub kind: &'static str,
    }

    // SHA-256s of the files on the 4.0.0 release, measured on the downloads (16 Dec 2026; the Linux one matches
    // the value pinned on 8 Dec).
    #[cfg(target_os = "linux")]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://github.com/Dark-Matters-Astro/GraXpert/releases/download/4.0.0/GraXpert-linux.zip",
        sha256: "bbefcfe43f29482d3f0a78fc87fed6818fdb9c1627aeb22a3b4cfaae9aacb8aa",
        tag: "4.0.0",
        folder: "GraXpert-linux",
        exe: "GraXpert",
        kind: "zip",
    });
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://github.com/Dark-Matters-Astro/GraXpert/releases/download/4.0.0/GraXpert-amd64.msi",
        sha256: "0858f7d84172370de20260ede018d559f6299e1277738be2ee55f19e89af0b47",
        tag: "4.0.0",
        folder: "",
        exe: "GraXpert.exe",
        kind: "msi",
    });
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://github.com/Dark-Matters-Astro/GraXpert/releases/download/4.0.0/GraXpert-macos-arm64.dmg",
        sha256: "9fedfd8e446cc25818fc3715675437a9d6e747d4f1da626f521a31a3d97b36b2",
        tag: "4.0.0",
        folder: "GraXpert.app/Contents/MacOS",
        exe: "GraXpert",
        kind: "dmg",
    });
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    pub const PACKAGE: Option<Package> = Some(Package {
        url: "https://github.com/Dark-Matters-Astro/GraXpert/releases/download/4.0.0/GraXpert-macos-x86_64.dmg",
        sha256: "fcb2c34b8a0fbb6abe5551fbb3ab3ecb60bae9a0f8ff1549572c0ef2ea33fc75",
        tag: "4.0.0",
        folder: "GraXpert.app/Contents/MacOS",
        exe: "GraXpert",
        kind: "dmg",
    });
    #[cfg(not(any(target_os = "linux", all(target_os = "windows", target_arch = "x86_64"), target_os = "macos")))]
    pub const PACKAGE: Option<Package> = None;

    /// The licence files shown before installing, from the release's own tag.
    const LICENCES: [(&str, &str); 3] = [
        ("GraXpert (GPL-3.0)", "License.md"),
        ("Background Extraction AI models", "licenses/BGE-Model-LICENSE.html"),
        ("Denoising AI models", "licenses/Denoise-Model-LICENSE.html"),
    ];

    fn root() -> Option<PathBuf> {
        crate::mask::user_models_dir()
    }

    fn installed_dir() -> Option<PathBuf> {
        root().map(|r| r.join("graxpert"))
    }

    fn download_dir() -> Option<PathBuf> {
        root().map(|r| r.join("graxpert.download"))
    }

    fn exe() -> Option<PathBuf> {
        let p = PACKAGE.as_ref()?;
        let e = installed_dir()?.join(p.folder).join(p.exe);
        e.is_file().then_some(e)
    }

    fn accepted() -> Option<String> {
        std::fs::read_to_string(installed_dir()?.join("ACCEPTED")).ok().map(|s| s.trim().to_string())
    }

    /// Installed, and its licences accepted.
    pub fn ready() -> bool {
        exe().is_some() && accepted().is_some()
    }

    pub fn status() -> starnet::Status {
        let state = if PACKAGE.is_none() {
            "unsupported"
        } else if ready() {
            "ready"
        } else {
            "not-installed"
        };
        starnet::Status { state: state.into(), revision: accepted() }
    }

    fn agent() -> ureq::Agent {
        ureq::Agent::config_builder().build().into()
    }

    /// HTML licence pages as plain text (tags out, entities back).
    fn plain(html: &str) -> String {
        let mut out = String::new();
        let mut tag = false;
        for ch in html.chars() {
            match ch {
                '<' => tag = true,
                '>' => {
                    tag = false;
                    out.push(' ');
                }
                c if !tag => out.push(c),
                _ => {}
            }
        }
        let out = out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'");
        out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// Downloads the official package (`progress(have, total)`) and the licences; returns the licences' text.
    pub fn prepare(mut progress: impl FnMut(u64, u64)) -> Result<String, String> {
        let p = PACKAGE.as_ref().ok_or("GraXpert has no package for this kind of computer yet.")?;
        let dir = download_dir().ok_or("no folder for downloads")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let zip = dir.join(format!("graxpert.{}", p.kind));
        let good = |z: &Path| -> bool {
            let Ok(mut f) = std::fs::File::open(z) else { return false };
            let mut h = Sha256::new();
            let mut buf = vec![0u8; 1 << 20];
            loop {
                match f.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => h.update(&buf[..n]),
                    Err(_) => return false,
                }
            }
            format!("{:x}", h.finalize()) == p.sha256
        };
        // The licences first (small), so a broken connection fails before the big download.
        let mut text = String::new();
        for (name, file) in LICENCES {
            let url = format!("https://raw.githubusercontent.com/Dark-Matters-Astro/GraXpert/{}/{}", p.tag, file);
            let body = agent()
                .get(&url)
                .call()
                .map_err(|e| format!("Couldn't reach GitHub for GraXpert's licence ({e}). Check the internet connection and try again."))?
                .into_body()
                .read_to_string()
                .map_err(|e| e.to_string())?;
            let body = if file.ends_with(".html") { plain(&body) } else { body };
            text.push_str(&format!("==== {name} ====\n{}\n\n", body.trim()));
        }
        std::fs::write(dir.join("LICENCES.txt"), &text).map_err(|e| e.to_string())?;
        if !good(&zip) {
            let resp = agent().get(p.url).call().map_err(|e| format!("Couldn't reach GitHub ({e}). Check the internet connection and try again."))?;
            let total = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0u64);
            let mut body = resp.into_body().into_reader();
            let mut out = std::fs::File::create(&zip).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 1 << 20];
            let mut have = 0u64;
            loop {
                let n = body.read(&mut buf).map_err(|e| format!("The download broke off ({e}). Try again."))?;
                if n == 0 {
                    break;
                }
                std::io::Write::write_all(&mut out, &buf[..n]).map_err(|e| format!("Couldn't save the download ({e}). Is the disk full?"))?;
                have += n as u64;
                progress(have, total);
            }
            drop(out);
            if !good(&zip) {
                let _ = std::fs::remove_file(&zip);
                return Err("The GraXpert download didn't match its official checksum, so it wasn't used. Try again.".into());
            }
        }
        Ok(text)
    }

    /// The licences accepted: unpacks the download and records the acceptance.
    pub fn accept() -> Result<starnet::Status, String> {
        let p = PACKAGE.as_ref().ok_or("unsupported")?;
        let dir = download_dir().ok_or("no folder")?;
        let dest = installed_dir().ok_or("no folder")?;
        let pkg = dir.join(format!("graxpert.{}", p.kind));
        if !pkg.is_file() {
            return Err("Download GraXpert first.".into());
        }
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        unpack(p, &pkg, &dest)?;
        if !dest.join(p.folder).join(p.exe).is_file() {
            return Err("GraXpert unpacked, but its program wasn't where expected.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dest.join(p.folder).join(p.exe), std::fs::Permissions::from_mode(0o755));
        }
        let _ = std::fs::copy(dir.join("LICENCES.txt"), dest.join("LICENCES.txt"));
        std::fs::write(dest.join("ACCEPTED"), p.tag).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&dir);
        Ok(status())
    }

    /// Unpacks the downloaded package into `dest`.
    fn unpack(p: &Package, pkg: &Path, dest: &Path) -> Result<(), String> {
        match p.kind {
            "zip" => {
                let f = std::fs::File::open(pkg).map_err(|e| e.to_string())?;
                let mut a = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
                a.extract(dest).map_err(|e| format!("Couldn't unpack GraXpert ({e})"))
            }
            // An administrative copy: the files only, unpacked into `dest`, no install (no admin rights).
            "msi" => {
                let mut c = std::process::Command::new("msiexec");
                c.arg("/a").arg(pkg).arg("/qn");
                // msiexec wants PROPERTY="value", quotes round the value only. Rust's own quoting wraps the
                // whole argument ("TARGETDIR=C:\Users\Some Name\...") when the path has a space, which
                // msiexec refuses with exit code 1639 and its help window (1.3.3 dev test on Windows).
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    c.raw_arg(format!("TARGETDIR=\"{}\"", dest.display()));
                }
                #[cfg(not(windows))]
                c.arg(format!("TARGETDIR={}", dest.display()));
                let st = c.status().map_err(|e| format!("couldn't start msiexec ({e})"))?;
                if !st.success() {
                    return Err(format!("Couldn't unpack GraXpert (msiexec {st})"));
                }
                // msiexec /a leaves a copy of the .msi beside the files: not needed.
                if let Ok(rd) = std::fs::read_dir(dest) {
                    for e in rd.flatten() {
                        if e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("msi")) {
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
                Ok(())
            }
            // Mounted read-only out of sight, GraXpert.app copied out (ditto keeps the framework's links and
            // signatures), then detached whatever happened.
            "dmg" => {
                let mnt = pkg.with_extension("mnt");
                let _ = std::fs::create_dir_all(&mnt);
                let st = std::process::Command::new("hdiutil")
                    .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
                    .arg(&mnt)
                    .arg(pkg)
                    .status()
                    .map_err(|e| format!("couldn't start hdiutil ({e})"))?;
                if !st.success() {
                    return Err(format!("Couldn't open GraXpert's disk image (hdiutil {st})"));
                }
                let copied = std::process::Command::new("ditto").arg(mnt.join("GraXpert.app")).arg(dest.join("GraXpert.app")).status();
                let _ = std::process::Command::new("hdiutil").args(["detach", "-quiet"]).arg(&mnt).status();
                let _ = std::fs::remove_dir(&mnt);
                match copied {
                    Ok(s) if s.success() => Ok(()),
                    Ok(s) => Err(format!("Couldn't copy GraXpert out of its disk image (ditto {s})")),
                    Err(e) => Err(format!("couldn't start ditto ({e})")),
                }
            }
            k => Err(format!("unknown package kind {k}")),
        }
    }

    pub fn decline() {
        if let Some(d) = download_dir() {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// `amount` of GraXpert's background extraction: its result is on 0..1 (the input's whole range, its
    /// lowest value to its highest, measured on the Iris stack: back in the stack's units the two differ only
    /// by the smooth background), so it's mapped back and blended with the input. Kept in the cache too.
    pub fn blend(input: &str, gx: &str, amount: f32) -> Result<String, String> {
        mix(input, gx, amount, false)
    }

    /// GraXpert's denoise at `strength` (0..1) from ONE run at full strength (Chris, 9 Dec: each Noise
    /// change ran GraXpert again, 20 s). Its strength is exactly a mix of the input (on 0..1, its lowest
    /// value to its highest) and the full-strength result: measured on the Pacman stack at 25 and 50%
    /// against GraXpert's own, the largest difference 6e-8 (float rounding). Kept in the cache.
    pub fn denoise(input: &str, strength: f32) -> Result<String, String> {
        let full = run(input, "denoising", &[("-strength", "1.00".into())])?;
        if strength >= 0.995 {
            return Ok(full);
        }
        mix(input, &full, strength, true)
    }

    /// `amount` of `gx` over `input` (`gx` on 0..1 of the input's range). The result in the input's own
    /// units, or (`normalised`) on 0..1 as GraXpert's results are.
    fn mix(input: &str, gx: &str, amount: f32, normalised: bool) -> Result<String, String> {
        let cache = cache_dir()?;
        let mut h = Sha256::new();
        if normalised {
            h.update(format!("mix01|{input}|{gx}|{amount:.3}"));
        } else {
            h.update(format!("blend|{input}|{gx}|{amount:.3}"));
        }
        let out = cache.join(format!("{}.fits", &format!("{:x}", h.finalize())[..24]));
        if out.is_file() {
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().to_string());
        }
        let (a, w, hh, planes) = read_fits_f32(Path::new(input))?;
        let (b, bw, bh, bplanes) = read_fits_f32(Path::new(gx))?;
        if (w, hh, planes) != (bw, bh, bplanes) {
            return Err("GraXpert gave back a different size.".into());
        }
        let finite = a.iter().copied().filter(|x| x.is_finite());
        let (mn, mx) = finite.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let range = (mx - mn).max(1e-12);
        let res: Vec<f32> = a
            .iter()
            .zip(&b)
            .map(|(&x, &y)| {
                if !x.is_finite() {
                    x
                } else if normalised {
                    let xn = (x - mn) / range;
                    xn + amount * (y - xn)
                } else {
                    x + amount * ((y * range + mn) - x)
                }
            })
            .collect();
        // The same layout as read (planes, rows as stored), so it reads back the same way up.
        let mut cards = vec![
            card("SIMPLE", "T", ""),
            card("BITPIX", "-32", ""),
            card("NAXIS", if planes >= 3 { "3" } else { "2" }, ""),
            card("NAXIS1", &w.to_string(), ""),
            card("NAXIS2", &hh.to_string(), ""),
        ];
        if planes >= 3 {
            cards.push(card("NAXIS3", &planes.to_string(), ""));
        }
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.reserve(res.len() * 4);
        for v in &res {
            bytes.extend_from_slice(&v.to_be_bytes());
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        write_cached(&out, &bytes)?;
        prune(&cache, 8);
        Ok(out.to_string_lossy().to_string())
    }

    /// GraXpert's results (and their blends): on disk beside the models, not in the temp folder (often
    /// memory), each a full-size 32-bit picture, so only the newest few are kept.
    pub(super) fn cache_dir() -> Result<PathBuf, String> {
        let d = root().ok_or("no folder for GraXpert's results")?.join("graxpert-cache");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        Ok(d)
    }

    pub(super) fn prune(dir: &Path, keep: usize) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            let mut all: Vec<(std::time::SystemTime, PathBuf)> =
                rd.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
            all.sort_by(|a, b| b.0.cmp(&a.0));
            // Never one used in the last few minutes: the preview, the zoomed detail and the thumbnails ask
            // at the same time, and one pruning a file another was about to read gave "No such file" (7 Dec).
            let recent = std::time::SystemTime::now() - std::time::Duration::from_secs(300);
            for (t, p) in all.into_iter().skip(keep) {
                if t < recent {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }

    /// A cache file written whole: through a temporary file of this writer's own, then renamed into place. The
    /// preview, the zoomed detail and the thumbnails ask for the same file at once; with one shared temporary
    /// name, the second writer's rename found it already moved and the preview showed "No such file or
    /// directory" under Gradient (Chris, 8 Dec).
    pub fn write_cached(out: &Path, bytes: &[u8]) -> Result<(), String> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = out.with_extension(format!("{}.{n}.part", std::process::id()));
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, out).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
    }

    /// One GraXpert run at a time (the preview and the zoomed detail can ask together).
    static RUN: Mutex<()> = Mutex::new(());
    /// Runs that failed, by their key (input, its size and time, command, settings): asked again, the same
    /// error at once. A changed setting or file is a new key, so it runs again.
    static FAILED: std::sync::LazyLock<Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

    /// The line of GraXpert's output that says what went wrong. Its log prefixes every line with
    /// "<date> <time> MainProcess root ERROR", and the last line is often that prefix alone (Chris, 9 Dec:
    /// the panel showed just "… MainProcess root ERROR"). The last line naming an error or exception wins,
    /// without the prefix; otherwise the last line with something after the prefix.
    pub(super) fn error_line(out: &str) -> String {
        let body = |l: &str| -> String {
            let t = l.trim();
            for lvl in ["ERROR", "CRITICAL", "WARNING", "INFO"] {
                if let Some(i) = t.find(&format!("root {lvl}")) {
                    return t[i + 5 + lvl.len()..].trim().to_string();
                }
            }
            t.to_string()
        };
        let lines: Vec<String> = out.lines().map(body).filter(|l| !l.is_empty()).collect();
        let named = lines.iter().rev().find(|l| {
            let low = l.to_ascii_lowercase();
            !l.starts_with("File ") && !l.starts_with("Traceback") && (low.contains("error") || low.contains("exception"))
        });
        named.or(lines.last()).cloned().unwrap_or_else(|| "no message".into())
    }

    /// GraXpert's `cmd` on `input` with `args`, its result kept as a FITS in a cache folder (the same
    /// input and settings again: the kept file). Returns the result's path.
    pub fn run(input: &str, cmd: &str, args: &[(&str, String)]) -> Result<String, String> {
        let exe = exe().ok_or("GraXpert isn't installed.")?;
        let meta = std::fs::metadata(input).map_err(|e| format!("{input}: {e}"))?;
        // A file of our own cache is named by its contents' settings already; its time changes as it's
        // reused (kept from pruning), and keying on that re-ran GraXpert on every slider move (7 Dec).
        let ours = cache_dir().map(|d| Path::new(input).starts_with(&d)).unwrap_or(false);
        let mtime = if ours { 0 } else { meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0) };
        let mut h = Sha256::new();
        h.update(format!("{input}|{}|{mtime}|{cmd}|{args:?}", meta.len()));
        let key = format!("{:x}", h.finalize());
        let cache = cache_dir()?;
        let out = cache.join(format!("{}.fits", &key[..24]));
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if out.is_file() {
            // Used again: newest, so pruning keeps it.
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().to_string());
        }
        // The same input and settings failed already: the same answer, not another run (Chris, 9 Dec: the
        // preview, the zoomed detail and the six thumbnails each ran it again, about once a second).
        if let Some(e) = FAILED.lock().ok().and_then(|f| f.get(&key).cloned()) {
            return Err(e);
        }
        prune(&cache, 7);
        let _stage = Stage::new(if cmd == "denoising" { "GraXpert is taking the noise out…" } else { "GraXpert is taking the gradient out…" });
        let stem = cache.join(format!("{}.part", &key[..24]));
        // Empty (NaN) pixels made GraXpert's whole result empty, a black picture (Chris, 9 Dec: a stack's
        // uncovered edge pixels): it gets a copy with them as 0, the file's layout otherwise unchanged.
        let clean = cache.join(format!("{}.in.fits", &key[..24]));
        let input = if without_nan(Path::new(input), &clean)? { clean.to_string_lossy().to_string() } else { input.to_string() };
        let mut c = std::process::Command::new(&exe);
        c.arg("-cli").arg("-cmd").arg(cmd).arg(&input).arg("-output").arg(&stem).arg("-gpu").arg("true");
        for (k, v) in args {
            c.arg(k).arg(v);
        }
        let res = c.output().map_err(|e| format!("couldn't start GraXpert ({e})"))?;
        let made = cache.join(format!("{}.part.fits", &key[..24]));
        if !res.status.success() || !made.is_file() {
            let _ = std::fs::remove_file(&made);
            let all = format!("{}{}", String::from_utf8_lossy(&res.stdout), String::from_utf8_lossy(&res.stderr));
            let msg = format!("GraXpert stopped: {}", error_line(&all));
            if let Ok(mut f) = FAILED.lock() {
                f.insert(key, msg.clone());
            }
            return Err(msg);
        }
        std::fs::rename(&made, &out).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&clean);
        Ok(out.to_string_lossy().to_string())
    }

    /// A 32/64-bit float FITS with empty (NaN) pixels: a copy at `out` with them as 0 (header and layout as they
    /// were), and true. False (nothing written) when there are none or it isn't float data.
    pub(super) fn without_nan(input: &Path, out: &Path) -> Result<bool, String> {
        if !is_fits(input) {
            return Ok(false);
        }
        let mut b = std::fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
        let mut i = 0usize;
        let mut bitpix = 0i64;
        let end = loop {
            if i + 80 > b.len() {
                return Ok(false);
            }
            let card = String::from_utf8_lossy(&b[i..i + 80]).to_string();
            if card.starts_with("BITPIX") {
                bitpix = card[10..].split('/').next().unwrap_or("").trim().parse().unwrap_or(0);
            }
            i += 80;
            if card.starts_with("END") && card[3..].trim().is_empty() {
                break i;
            }
        };
        let start = end.div_ceil(2880) * 2880;
        let size = match bitpix {
            -32 => 4,
            -64 => 8,
            _ => return Ok(false),
        };
        let mut any = false;
        for c in b.get_mut(start..).unwrap_or_default().chunks_exact_mut(size) {
            let nan = if size == 4 { f32::from_be_bytes([c[0], c[1], c[2], c[3]]).is_nan() } else { f64::from_be_bytes(c.try_into().unwrap_or([0; 8])).is_nan() };
            if nan {
                c.iter_mut().for_each(|x| *x = 0);
                any = true;
            }
        }
        if any {
            std::fs::write(out, &b).map_err(|e| e.to_string())?;
        }
        Ok(any)
    }
}

/// The picture Stretch works from: the stack, after GraXpert's background extraction and denoising when
/// they're on (each kept, so moving a later slider doesn't run them again), and the settings with our own
/// Gradient and Reduce left out where GraXpert does that step.
fn effective(path: &str, p: &StretchParams) -> Result<(String, StretchParams), String> {
    effective_or(path, p, &|| false)
}

/// `effective`, giving up (`SUPERSEDED`) before it starts one of RC Astro's runs when a newer ask has come (`stale`):
/// theirs run again at every strength, so a dragged slider would otherwise queue one for each step.
fn effective_or(path: &str, p: &StretchParams, stale: &dyn Fn() -> bool) -> Result<(String, StretchParams), String> {
    let mut q = p.clone();
    let mut cur = path.to_string();
    // A narrowband set with its broadband stack, Natural (Chris, 9 Dec: every Combine case): the broadband
    // picture is what's stretched, and the set's lines go into it above their skies, each at its strength.
    if let (true, true, Some(rgb)) = (p.nb_on(), p.nb_natural, &p.nb_rgb) {
        q.ha_path = p.nb_ha.clone();
        q.oiii_path = p.nb_oiii.clone();
        q.sii_path = p.nb_sii.clone();
        q.ha_mode = "above".into();
        q.line_amount = p.nb_strength.clone();
        q.nb_ha = None;
        q.nb_oiii = None;
        q.nb_sii = None;
        q.nb_rgb = None;
        q.palette = "natural".into();
        cur = rgb.clone();
    }
    // Add Ha and Add lines: the lines (any of Ha, OIII, SII) as one three-plane file, read beside the picture.
    if q.palette == "natural" && !q.nb_on() && (q.ha_path.is_some() || q.oiii_path.is_some() || q.sii_path.is_some()) {
        q.lines_on = [q.ha_path.is_some(), q.oiii_path.is_some(), q.sii_path.is_some()];
        let mut lines = narrowband::lines_file(q.ha_path.as_deref(), q.oiii_path.as_deref(), q.sii_path.as_deref())?;
        // Each line's own background off first, as the colour stack's (Chris, 9 Dec): with GraXpert, GraXpert
        // on the lines too (each plane on its own), at the same amount; else our model, in full (`line_gradient`).
        if p.bg_ai && p.gradient > 0.0 && graxpert::ready() {
            let smoothing = format!("{:.2}", (p.bg_smoothing / 100.0).clamp(0.0, 1.0));
            let gx = graxpert::run(&lines, "background-extraction", &[("-correction", "Subtraction".into()), ("-smoothing", smoothing)])?;
            lines = graxpert::blend(&lines, &gx, (p.gradient / 100.0).clamp(0.0, 1.0))?;
            note_row_order(&lines, false);
            q.lines_bg_done = true;
        }
        q.ha_path = Some(lines);
    } else {
        q.ha_path = None;
    }
    let p = &q.clone();
    // Mono narrowband (Chris, 8 Dec): the Ha, OIII and SII stacks as one three-plane picture, so every
    // later step (GraXpert, Deblur, the caches, the render) works on it as on a colour stack. Written bottom
    // row first from upright planes; lined up by seiza (Import and merge), it keeps the Ha stack's own order.
    // HO from mono stacks: put together as a dual-band colour picture (Ha red, OIII green and blue), then
    // handled from here on exactly as a dual-band filter's stack (HOO or Dual band to Hubble, `hoo` below).
    if let (true, true, Some(ha), Some(o3)) = (p.nb_as_dual, p.nb_on(), p.nb_ha.clone(), p.nb_oiii.clone()) {
        cur = narrowband::channels_file(&ha, &o3, None, p.nb_register)?;
        let td = p.nb_register && rows_top_down(Path::new(&ha));
        note_row_order(&cur, td);
        q.nb_ha = None;
        q.nb_oiii = None;
        q.nb_sii = None;
        q.nb_as_dual = false;
        if q.palette != "hoo" && q.palette != "hubble" {
            q.palette = "hubble".into();
        }
    }
    let p = &q.clone();
    let nb_top_down = if let (true, true, Some(file)) = (p.nb_premapped, p.nb_on(), &p.nb_ha) {
        cur = if dwarf::has_so(Path::new(file)) { dwarf::sho_lines(file)? } else { narrowband::premapped_file(file)? };
        q.palette = "natural".into();
        q.ha_path = None;
        note_row_order(&cur, false);
        Some(false)
    } else if let (true, Some(ha), Some(o3)) = (p.nb_on(), &p.nb_ha, &p.nb_oiii) {
        cur = narrowband::channels_file(ha, o3, p.nb_sii.as_deref(), p.nb_register)?;
        q.palette = "natural".into();
        q.ha_path = None;
        let td = p.nb_register && rows_top_down(Path::new(ha));
        note_row_order(&cur, td);
        Some(td)
    } else {
        None
    };
    // Which way up each file Stretch makes is: GraXpert's (and the blend) keep the file's own row order;
    // Deblur's and HOO's are written the standard way (bottom row first) from the upright picture.
    // Each is noted as soon as it's made, so the next step reads it the right way up (Chris, 9 Dec:
    // Deblur flipped the picture).
    let mut top_down = nb_top_down.unwrap_or_else(|| rows_top_down(Path::new(&cur)));
    // The picture before Grad remove: what the kept stars belong to (with Noise's settings and StarNet's mode).
    let mut start = cur.clone();
    let mut before_denoise: Option<String> = None;
    // Gradient is the amount with GraXpert too (Chris, 7 Dec: back to 0 must show the stack as it was):
    // 0 runs nothing; otherwise GraXpert's result, mapped back to the stack's own units, blended in.
    if p.bg_ai && p.gradient > 0.0 && graxpert::ready() {
        let smoothing = format!("{:.2}", (p.bg_smoothing / 100.0).clamp(0.0, 1.0));
        let gx = graxpert::run(&cur, "background-extraction", &[("-correction", "Subtraction".into()), ("-smoothing", smoothing)])?;
        cur = graxpert::blend(&cur, &gx, (p.gradient / 100.0).clamp(0.0, 1.0))?;
        note_row_order(&cur, top_down);
        q.gradient = 0.0;
    }
    // The picture the stars come off: after Grad remove and Noise, before Deblur (Chris, 9 Dec: Grad remove,
    // Noise, Stars, Deblur, Colour, Stretch), so a Deblur change never runs StarNet: the stars layer is then the
    // deblurred picture less this one's starless copy.
    // BlurXTerminator (Chris, 25 Dec) goes here, not where our Deblur is: RC Astro ask for it on the linear picture
    // before any noise reduction (their FAQ), and it works on the whole picture, not the separated stars. The stars
    // are then the sharpened picture's, so they're found again when it (or Grad remove before it) changes.
    if let Some(args) = p.rc_deblur.then(|| rcastro::blur_args(p.rc_blur_stars * 0.007, p.rc_blur_halos * 0.005, p.rc_blur_nebula * 0.01)).flatten() {
        cur = rcastro::run(rcastro::Tool::Blur, &cur, &args, stale)?;
        top_down = false;
        note_row_order(&cur, top_down);
        start = cur.clone();
    }
    if p.rc_noise {
        // NoiseXTerminator in Noise's place (0: none, and none of ours either).
        if let Some(args) = rcastro::noise_args(p.rc_noise_strength * 0.01) {
            before_denoise = Some(cur.clone());
            cur = rcastro::run(rcastro::Tool::Noise, &cur, &args, stale)?;
            top_down = false;
            note_row_order(&cur, top_down);
        }
        q.denoise = 0.0;
    } else if p.noise_ai && graxpert::ready() {
        before_denoise = Some(cur.clone());
        cur = graxpert::denoise(&cur, (p.noise_strength / 100.0).clamp(0.0, 1.0))?;
        note_row_order(&cur, top_down);
        q.denoise = 0.0;
    }
    let separated = cur.clone();
    stars::note(&separated, &start, &separated);
    // Deblur (ours, deblur.rs; Chris, 9 Dec: after the noise step and the star separation). It tightens the
    // stars on the separated stars layer (the picture less its starless copy) and puts them back on the
    // same starless copy, which stays the new picture's starless copy too (`stars::note`: the stars come off
    // the picture before Deblur): StarNet and GraXpert don't run again as its slider moves. Without StarNet,
    // or on a picture it can't work on (too few stars), the picture goes on as it is; the panel says why
    // (`astro_deblur_report`).
    let mut stars_of: Option<String> = None;
    if p.deblur_stars > 0.0 && !p.rc_deblur {
        if !p.can_separate() {
            sharpen::failed("Deblur works on the separated stars: it needs StarNet (the Stars group).".into());
        } else {
            let starless = stars::linear(&separated, &q, &|| false)?;
            match sharpen::run(&cur, &starless, (p.deblur_stars / 100.0).clamp(0.0, 1.0)) {
                Ok(done) => {
                    stars_of = Some(std::mem::replace(&mut cur, done));
                    top_down = false;
                    note_row_order(&cur, top_down);
                }
                Err(e) => sharpen::failed(e),
            }
        }
    }
    stars::note(&cur, &start, &separated);
    // HOO / Hubble (Chris, 9 Dec): the standard dual-band method (`hoo`), when StarNet is there. It's the
    // stretch itself (at the preset's sky brightness), so what follows only takes Blacks, Mids and Whites.
    // `hoo_quick` is the preview's first look while it runs (the simple HOO in `measure`).
    if (p.palette == "hoo" || p.palette == "hubble") && !p.hoo_quick && p.can_separate() {
        let starless = stars::linear(&cur, &q, &|| false)?;
        let done = hoo::run(&cur, &starless, &p.separator(), hoo::target_for(&p.preset), p.palette == "hubble", [p.ha_lift, p.oiii], p.hoo_vivid, p.hoo_boost, before_denoise.as_deref(), stars_of.as_deref())?;
        note_row_order(&done, false);
        cur = done;
        q.palette = "done".into();
    }
    Ok((cur, q))
}

/// What Deblur found and did on the last picture it ran on, for the panel.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeblurReport {
    pub stars_found: u32,
    pub stars_measured: u32,
    pub stars_tightened: u32,
    /// The stars' middle width before (green, px) and how long they are for their width (1 = round).
    pub width: f32,
    pub elongation: f32,
    /// The re-blur check: the sharpened nebula blurred again against the stack, in units of the stack's
    /// noise (the worst of the three colours; about 1 or under = explained to within the noise).
    pub reblur: f32,
    /// "GPU" or "CPU", and which or why.
    pub engine: String,
    /// Why it couldn't run (too few stars), when it couldn't.
    pub error: Option<String>,
}

/// Mono narrowband (Chris, 8 Dec): the separate Ha, OIII and SII stacks of one Stack run.
mod narrowband {
    use super::*;
    use sha2::{Digest, Sha256};

    /// One set made at a time (the preview, the zoomed detail and the thumbnails ask together).
    static RUN: Mutex<()> = Mutex::new(());

    /**
     * Stacks brought in by hand, lined up by their stars: seiza's `color narrowband` registers OIII and SII onto
     * Ha's grid and writes the three as one picture. Asked for planes in Ha, OIII, SII order ("hos"; "hoo"
     * without SII) with no scaling of its own, and cut to the area all of them cover, so only the alignment is
     * seiza's: the matching and the palette stay ours (`Mix`).
     */
    fn aligned(ha: &str, oiii: &str, sii: Option<&str>, out: &Path) -> Result<String, String> {
        let part = out.with_extension("part.fits");
        let mut c = crate::astro::seiza_command();
        c.args(["color", "narrowband", "--normalization", "none", "--crop", "inscribed"]);
        c.arg("--ha").arg(ha).arg("--oiii").arg(oiii);
        match sii {
            Some(sp) => {
                c.arg("--sii").arg(sp).args(["--palette", "hos"]);
            }
            None => {
                c.args(["--palette", "hoo"]);
            }
        }
        c.arg("--output").arg(&part);
        let res = c.output().map_err(|e| format!("couldn't start seiza to line up the stacks: {e}"))?;
        if !res.status.success() || !part.is_file() {
            let _ = std::fs::remove_file(&part);
            let all = format!("{}{}", String::from_utf8_lossy(&res.stdout), String::from_utf8_lossy(&res.stderr));
            let last = all.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("stopped").to_string();
            return Err(format!("Couldn't line the stacks up by their stars (seiza: {last})"));
        }
        std::fs::rename(&part, out).map_err(|e| e.to_string())?;
        graxpert::prune(&graxpert::cache_dir()?, 8);
        Ok(out.to_string_lossy().to_string())
    }

    fn id(path: &str) -> Result<String, String> {
        let m = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        Ok(format!("{path}|{}|{t}", m.len()))
    }

    /// One channel as a single plane (a mono stack reads as three equal planes; a colour file's mean).
    fn plane(path: &str) -> Result<(Vec<f32>, usize, usize), String> {
        let (v, w, h) = load_linear(Path::new(path), 0)?;
        Ok((mono(&v), w, h))
    }

    /// Any of the Ha, OIII and SII stacks as one three-plane file (missing ones 0), for Add Ha / Add lines.
    pub fn lines_file(ha: Option<&str>, oiii: Option<&str>, sii: Option<&str>) -> Result<String, String> {
        let cache = graxpert::cache_dir()?;
        let ids = [ha, oiii, sii].map(|x| x.map(id).transpose());
        let mut hsh = Sha256::new();
        hsh.update(format!("lines 1|{:?}|{:?}|{:?}", ids[0].clone()?, ids[1].clone()?, ids[2].clone()?));
        let out = cache.join(format!("{}.fits", &format!("{:x}", hsh.finalize())[..24]));
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if out.is_file() {
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().to_string());
        }
        let mut planes: Vec<Option<Vec<f32>>> = Vec::new();
        let mut size: Option<(usize, usize, String)> = None;
        for f in [ha, oiii, sii] {
            match f {
                Some(fp) => {
                    let (v, w, h) = plane(fp)?;
                    let name = Path::new(fp).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if let Some((sw, sh, sn)) = &size {
                        if (*sw, *sh) != (w, h) {
                            return Err(format!("{name} is {w}×{h} and {sn} is {sw}×{sh}: the stacks must line up (stack them all to one reference)."));
                        }
                    } else {
                        size = Some((w, h, name));
                    }
                    planes.push(Some(v));
                }
                None => planes.push(None),
            }
        }
        let (w, h, _) = size.ok_or("no Ha, OIII or SII stack")?;
        // A missing line's plane is a copy of one that's there (never read: `lines_on`), not zeros, which
        // GraXpert turns into NaN (it scales each plane by its own range).
        let first = planes.iter().flatten().next().cloned().unwrap_or_default();
        let pl: Vec<&[f32]> = planes.iter().map(|x| x.as_deref().unwrap_or(&first)).collect();
        write_planes(&out, [pl[0], pl[1], pl[2]], w, h, "Ha, OIII, SII (lines)")?;
        // The first file each one is opened from keeps its row order: these are written bottom row first.
        note_row_order(&out.to_string_lossy(), false);
        graxpert::prune(&cache, 8);
        Ok(out.to_string_lossy().to_string())
    }

    pub fn write_planes_pub(out: &Path, planes: [&[f32]; 3], w: usize, h: usize, what: &str) -> Result<(), String> {
        write_planes(out, planes, w, h, what)
    }

    /// Three upright planes as a 32-bit FITS, bottom row first (as stacks are stored); NaN written as 0.
    fn write_planes(out: &Path, planes: [&[f32]; 3], w: usize, h: usize, what: &str) -> Result<(), String> {
        let cards = [card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", what), card("ROWORDER", "'BOTTOM-UP'", "bottom row first")];
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.reserve(w * h * 12 + 2880);
        for pl in planes {
            for y in (0..h).rev() {
                for v in &pl[y * w..(y + 1) * w] {
                    let v = if v.is_finite() { *v } else { 0.0 };
                    bytes.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        let tmp = out.with_extension("part");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, out).map_err(|e| e.to_string())
    }

    /// An SHO already mapped to colour (SII red, Ha green, OIII blue) as the three lines' file (planes Ha,
    /// OIII, SII), in the cache, made once per file.
    pub fn premapped_file(path: &str) -> Result<String, String> {
        let cache = graxpert::cache_dir()?;
        let mut hsh = Sha256::new();
        hsh.update(format!("premapped sho 1|{}", id(path)?));
        let out = cache.join(format!("{}.fits", &format!("{:x}", hsh.finalize())[..24]));
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if out.is_file() {
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().to_string());
        }
        let (rgb, w, h) = load_linear(Path::new(path), 0)?;
        let pl: [Vec<f32>; 3] = std::array::from_fn(|c| rgb.iter().skip(c).step_by(3).copied().collect());
        drop(rgb);
        // Ha is green, OIII blue, SII red.
        write_planes(&out, [&pl[1], &pl[2], &pl[0]], w, h, "Ha, OIII, SII (from an SHO file)")?;
        note_row_order(&out.to_string_lossy(), false);
        graxpert::prune(&cache, 8);
        Ok(out.to_string_lossy().to_string())
    }

    /**
     * The three stacks as one three-plane 32-bit FITS in the cache (planes Ha, OIII, SII; without SII, OIII
     * again, which the palette then leaves out), made once per set of files. They must be the same size:
     * Stack puts every row onto the first row's grid, so a set from one run always is.
     */
    pub fn channels_file(ha: &str, oiii: &str, sii: Option<&str>, register: bool) -> Result<String, String> {
        let cache = graxpert::cache_dir()?;
        let mut hsh = Sha256::new();
        hsh.update(format!("narrowband 1|{}|{}|{}|{register}", id(ha)?, id(oiii)?, sii.map(id).transpose()?.unwrap_or_default()));
        let out = cache.join(format!("{}.fits", &format!("{:x}", hsh.finalize())[..24]));
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if out.is_file() {
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().to_string());
        }
        if register {
            return aligned(ha, oiii, sii, &out);
        }
        let (h_px, w, h) = plane(ha)?;
        let name = |p: &str| Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let same = |p: &str, (_, pw, ph): &(Vec<f32>, usize, usize)| -> Result<(), String> {
            if (*pw, *ph) != (w, h) {
                return Err(format!("{} is {pw}×{ph} and {} is {w}×{h}: the stacks must line up (stack them in one run, so they share one grid).", name(p), name(ha)));
            }
            Ok(())
        };
        let o = plane(oiii)?;
        same(oiii, &o)?;
        let s = match sii {
            Some(sp) => {
                let s = plane(sp)?;
                same(sp, &s)?;
                Some(s.0)
            }
            None => None,
        };
        let planes: [&[f32]; 3] = [&h_px, &o.0, s.as_deref().unwrap_or(&o.0)];
        // A stack's uncovered corner pixels can be NaN (seen in seiza's SII stack of the Bubble test set): written as 0.
        let cards = [card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", "Ha, OIII, SII"), card("ROWORDER", "'BOTTOM-UP'", "bottom row first")];
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.reserve(w * h * 12 + 2880);
        // The bottom row first, as stacks are stored (`load_linear` turns it the right way up).
        for pl in planes {
            for y in (0..h).rev() {
                for v in &pl[y * w..(y + 1) * w] {
                    let v = if v.is_finite() { *v } else { 0.0 };
                    bytes.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        let tmp = out.with_extension("part");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
        graxpert::prune(&cache, 8);
        Ok(out.to_string_lossy().to_string())
    }
}

/**
 * Mono R, G and B stacks (and an L stack) put together into one colour stack (Chris, 12 Dec: "ah ok you can fix
 * that"), the way Siril's and PixInsight's documented LRGB workflows start:
 *
 * - **RGB** (Siril's RGB composition, PixInsight's ChannelCombination): the three linear stacks as the three
 *   planes of one picture, nothing scaled. Their colour balance (background neutral, white balanced on the stars)
 *   is Stretch's Colour step, as it is for a one-shot colour camera's stack (both documents: colour calibration on
 *   the linear RGB picture).
 * - **LRGB**: L added while still linear, by the method imagers use with PixInsight's LinearFit (fit L to the
 *   RGB's own brightness, then scale R, G and B by L over that brightness), so every later step of Stretch
 *   (GraXpert, StarNet, Deblur, the stretch) sees one colour stack whose brightness and detail are L's and whose
 *   colour is RGB's. The RGB's brightness is R + G + B as shot (an L filter passes about what R, G and B pass
 *   together), fitted to L by least squares on the pixels below the brightest 1 % (stars and clipped cores left
 *   out of the fit). Where the RGB is near its sky level a ratio would turn noise into colour noise, so both are
 *   taken from a floor of ten times the RGB sky's noise: well above the sky this is the plain ratio (L's
 *   brightness, RGB's colour), in the faint sky it adds L's difference evenly to the three channels. The sum of
 *   the result's three planes is L (fitted) exactly.
 *
 * The result is a three-plane 32-bit FITS beside the R stack, `<target>_RGB.fits` / `<target>_LRGB.fits` (never
 * over another file), which Stretch then opens as any colour stack. The same inputs give the same file back
 * (their names, sizes and times are in its header, RO_SRCS).
 */
mod rgb_combine {
    use super::*;
    use sha2::{Digest, Sha256};

    static RUN: Mutex<()> = Mutex::new(());

    fn id(path: &str) -> Result<String, String> {
        let m = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        Ok(format!("{path}|{}|{t}", m.len()))
    }

    /// One mono stack, upright, as a single plane.
    fn plane(path: &str) -> Result<(Vec<f32>, usize, usize), String> {
        let (v, w, h) = load_linear(Path::new(path), 0)?;
        Ok((mono(&v), w, h))
    }

    /// What the LRGB step measured, for the header and the tests.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Fit {
        /// L = a * (R + G + B) + b.
        pub a: f32,
        pub b: f32,
        /// The floor under the ratio (in R + G + B units).
        pub floor: f32,
    }

    /// The least-squares line L = a * S + b over the pixels both cover, below the brightest 1 % of either.
    pub fn fit(l: &[f32], s: &[f32]) -> Option<(f32, f32)> {
        let step = (l.len() / 400_000).max(1);
        let ok = |i: usize| l[i].is_finite() && s[i].is_finite() && l[i] != 0.0 && s[i] != 0.0;
        let mut ls: Vec<f32> = (0..l.len()).step_by(step).filter(|&i| ok(i)).map(|i| l[i]).collect();
        let mut ss: Vec<f32> = (0..s.len()).step_by(step).filter(|&i| ok(i)).map(|i| s[i]).collect();
        if ls.len() < 100 {
            return None;
        }
        let n = ls.len();
        let lc = nth(&mut ls, n * 99 / 100);
        let sc = nth(&mut ss, n * 99 / 100);
        let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for i in (0..l.len()).step_by(step) {
            if !ok(i) || l[i] > lc || s[i] > sc {
                continue;
            }
            let (x, y) = (s[i] as f64, l[i] as f64);
            n += 1.0;
            sx += x;
            sy += y;
            sxx += x * x;
            sxy += x * y;
        }
        let d = n * sxx - sx * sx;
        if n < 100.0 || d.abs() < 1e-30 {
            return None;
        }
        let a = (n * sxy - sx * sy) / d;
        let b = (sy - a * sx) / n;
        (a.is_finite() && a > 0.0).then_some((a as f32, b as f32))
    }

    /// L put into R, G, B (all upright planes, one size): see the module's note. Returns the fit used.
    pub fn lrgb(r: &mut [f32], g: &mut [f32], b: &mut [f32], l: &[f32]) -> Result<Fit, String> {
        let s: Vec<f32> = (0..r.len()).map(|i| r[i] + g[i] + b[i]).collect();
        let (a, b0) = fit(l, &s).ok_or("Couldn't match the L stack to the R, G and B stacks' brightness (are they the same target, lined up?)")?;
        // The RGB sky's level and noise (median, MAD) on a sample.
        let step = (s.len() / 400_000).max(1);
        let mut sample: Vec<f32> = s.iter().step_by(step).copied().filter(|v| v.is_finite() && *v != 0.0).collect();
        // `med_mad`'s spread is a standard deviation already (MAD × 1.4826).
        let (med, sigma) = med_mad(&mut sample);
        let floor = (10.0 * sigma - med).max(0.0);
        let p = floor / 3.0;
        for i in 0..s.len() {
            // Pixels outside any stack's cover (0 or NaN) stay as they are.
            if !(l[i].is_finite() && s[i].is_finite()) || l[i] == 0.0 || s[i] == 0.0 {
                continue;
            }
            let lf = (l[i] - b0) / a;
            let den = s[i] + floor;
            if den <= 1e-12 {
                continue;
            }
            let k = (lf + floor) / den;
            r[i] = (r[i] + p) * k - p;
            g[i] = (g[i] + p) * k - p;
            b[i] = (b[i] + p) * k - p;
        }
        Ok(Fit { a, b: b0, floor })
    }

    /// The stack's cards worth keeping (what took it and what it is of).
    fn keep_cards(path: &str) -> Vec<String> {
        let h = crate::astro::read_header(Path::new(path)).unwrap_or_default();
        ["OBJECT", "TELESCOP", "INSTRUME", "DATE-OBS", "FOCALLEN", "XPIXSZ", "XBINNING"]
            .iter()
            .filter_map(|k| h.get(*k).map(|v| format!("{:<80}", format!("{k:<8}= {}", v.trim())).chars().take(80).collect::<String>()))
            .collect()
    }

    fn write(out: &Path, planes: [&[f32]; 3], w: usize, h: usize, extra: &[String]) -> Result<(), String> {
        let mut cards = vec![card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", "R, G, B"), card("ROWORDER", "'BOTTOM-UP'", "bottom row first")];
        cards.extend_from_slice(extra);
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.reserve(w * h * 12 + 2880);
        for pl in planes {
            for y in (0..h).rev() {
                for v in &pl[y * w..(y + 1) * w] {
                    let v = if v.is_finite() { *v } else { 0.0 };
                    bytes.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        let tmp = out.with_extension("part");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, out).map_err(|e| format!("couldn't write {}: {e}", out.display()))
    }

    /// The file named in a header card, as written (quotes off).
    fn card_value(path: &Path, key: &str) -> Option<String> {
        crate::astro::read_header(path).ok()?.get(key).map(|v| v.trim().trim_matches('\'').trim().to_string())
    }

    /**
     * `red`, `green`, `blue` (and `lum`): the stacks to put together, on one grid already (one Stack run, or lined
     * up by Import and merge first); `named_after`: the R stack as the user picked it, whose folder and target
     * name the new file takes.
     */
    pub fn combine(red: &str, green: &str, blue: &str, lum: Option<&str>, named_after: &str) -> Result<String, String> {
        let mut hsh = Sha256::new();
        hsh.update(format!("rgb 1|{}|{}|{}|{}", id(red)?, id(green)?, id(blue)?, lum.map(id).transpose()?.unwrap_or_default()));
        let key = format!("{:x}", hsh.finalize())[..24].to_string();
        let src = Path::new(named_after);
        let dir = src.parent().ok_or("no folder")?;
        let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "stack".into());
        let base = format!("{}_{}", target_of(&stem), if lum.is_some() { "LRGB" } else { "RGB" });
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        // The same stacks put together before: that file again.
        let taken = |s: &str| ["fits", "fit", "tif"].iter().any(|e| dir.join(format!("{s}.{e}")).exists());
        let mut name = base.clone();
        let mut n = 2;
        while taken(&name) {
            let f = dir.join(format!("{name}.fits"));
            if f.is_file() && card_value(&f, "RO_SRCS").as_deref() == Some(key.as_str()) {
                return Ok(f.to_string_lossy().to_string());
            }
            name = format!("{base}-{n}");
            n += 1;
        }
        let out = dir.join(format!("{name}.fits"));
        let nm = |p: &str| Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (mut r, w, h) = plane(red)?;
        let same = |p: &str| -> Result<Vec<f32>, String> {
            let (v, pw, ph) = plane(p)?;
            if (pw, ph) != (w, h) {
                return Err(format!("{} is {pw}×{ph} and {} is {w}×{h}: the stacks must line up (stack them in one run, or bring them in with Import and merge).", nm(p), nm(red)));
            }
            Ok(v)
        };
        let mut g = same(green)?;
        let mut b = same(blue)?;
        let mut extra = keep_cards(lum.unwrap_or(red));
        extra.push(card("FILTER", if lum.is_some() { "'LRGB'" } else { "'RGB'" }, "mono stacks put together"));
        extra.push(card("RO_SRCS", &format!("'{key}'"), "the stacks it was made from"));
        extra.push(text_card("HISTORY", &format!("R {}", nm(red))));
        extra.push(text_card("HISTORY", &format!("G {}", nm(green))));
        extra.push(text_card("HISTORY", &format!("B {}", nm(blue))));
        if let Some(lp) = lum {
            let l = same(lp)?;
            let f = lrgb(&mut r, &mut g, &mut b, &l)?;
            extra.push(text_card("HISTORY", &format!("L {}", nm(lp))));
            extra.push(text_card("HISTORY", &format!("L fitted to R+G+B: L = {:.5} * S + {:.6}, floor {:.6}", f.a, f.b, f.floor)));
        }
        write(&out, [&r, &g, &b], w, h, &extra)?;
        note_row_order(&out.to_string_lossy(), false);
        Ok(out.to_string_lossy().to_string())
    }

    /**
     * Import and merge's HO + SO (Chris, 15 Dec): a dual-band Ha+OIII and an SII+OIII colour stack, on one grid
     * already (lined up first), saved as one SHO file laid out as a Draco's (`write_dwarf_sho`: HO image, SO image
     * as an extension), which Stretch opens as SHO. Beside the HO stack as picked (`named_after`), named
     * `<target>_SHO`; the same two stacks again give the same file back (RO_SRCS).
     */
    /// The `RO_SRCS` key of an SHO file made from these two stacks (also stamped by Stack's own SHO file, so
    /// Import and merge of the same two finds it instead of writing a copy).
    pub fn sho_key(ho: &str, so: &str) -> Result<String, String> {
        let mut hsh = Sha256::new();
        hsh.update(format!("sho 1|{}|{}", id(ho)?, id(so)?));
        Ok(format!("{:x}", hsh.finalize())[..24].to_string())
    }

    pub fn sho(ho: &str, so: &str, named_after: &str) -> Result<String, String> {
        let key = sho_key(ho, so)?;
        let src = Path::new(named_after);
        let dir = src.parent().ok_or("no folder")?;
        let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "stack".into());
        let t = target_of(&stem);
        let t = ["_HO", "_SO"].iter().find_map(|sfx| t.len().checked_sub(sfx.len()).filter(|&i| t.is_char_boundary(i) && t[i..].eq_ignore_ascii_case(sfx)).map(|i| &t[..i])).unwrap_or(t);
        let base = format!("{t}_SHO");
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        let taken = |s: &str| ["fits", "fit", "tif"].iter().any(|e| dir.join(format!("{s}.{e}")).exists());
        let mut name = base.clone();
        let mut n = 2;
        while taken(&name) {
            let f = dir.join(format!("{name}.fits"));
            if f.is_file() && card_value(&f, "RO_SRCS").as_deref() == Some(key.as_str()) {
                return Ok(f.to_string_lossy().to_string());
            }
            name = format!("{base}-{n}");
            n += 1;
        }
        let out = dir.join(format!("{name}.fits"));
        let tmp = dir.join(format!("{name}.part"));
        crate::astro::write_dwarf_sho(Path::new(ho), Path::new(so), &tmp)?;
        crate::astro::add_cards(&tmp, &[card("RO_SRCS", &format!("'{key}'"), "the stacks it was made from")])?;
        std::fs::rename(&tmp, &out).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("couldn't write {}: {e}", out.display())
        })?;
        Ok(out.to_string_lossy().to_string())
    }
}

/// Stack's own SHO file noted as made from its HO and SO stacks (`RO_SRCS`, as Import and merge's).
pub(crate) fn stamp_sho_sources(sho: &Path, ho: &str, so: &str) -> Result<(), String> {
    let key = rgb_combine::sho_key(ho, so)?;
    crate::astro::add_cards(sho, &[card("RO_SRCS", &format!("'{key}'"), "the stacks it was made from")])
}

/// Import and merge (Chris, 15 Dec): an HO and an SO stack, lined up, as one SHO file (`rgb_combine::sho`).
#[tauri::command]
pub async fn astro_combine_sho(ho: String, so: String, named_after: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || rgb_combine::sho(&ho, &so, &named_after)).await.map_err(|e| e.to_string())?
}

/// Import and merge / Stack's Mono LRGB (Chris, 12 Dec): mono R, G, B (and L) stacks as one colour stack (`rgb_combine`).
#[tauri::command]
pub async fn astro_combine_rgb(red: String, green: String, blue: String, lum: Option<String>, named_after: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || rgb_combine::combine(&red, &green, &blue, lum.as_deref(), &named_after)).await.map_err(|e| e.to_string())?
}

/// Deblur (deblur.rs) as one of Stretch's steps, after Noise and the star separation: the stars layer worked
/// out once per picture and kept (each star measured and its own light cut out: seconds), then mixed at the
/// slider's strength (quick) back on the starless copy, into a file in the cache the later steps read, as
/// GraXpert's results are.
mod sharpen {
    use super::*;
    use sha2::{Digest, Sha256};

    /// The last picture worked out: its files (paths, sizes, times) and the work.
    static WORK: Mutex<Option<(String, Arc<crate::deblur::LayerWork>)>> = Mutex::new(None);
    /// One run at a time (the preview, the zoomed detail and the thumbnails ask together).
    static RUN: Mutex<()> = Mutex::new(());
    pub static LAST: Mutex<Option<DeblurReport>> = Mutex::new(None);

    pub fn failed(why: String) {
        if let Ok(mut g) = LAST.lock() {
            *g = Some(DeblurReport { error: Some(why), ..Default::default() });
        }
    }

    fn report_of(r: &crate::deblur::Report) -> DeblurReport {
        DeblurReport {
            stars_found: r.stars_found as u32,
            stars_measured: r.stars_measured as u32,
            stars_tightened: r.stars_placed as u32,
            width: r.fwhm[1],
            elongation: r.elongation,
            reblur: r.reblur.iter().copied().fold(0f32, f32::max),
            engine: r.engine.clone(),
            error: None,
        }
    }

    /// The report as kept in a result's header (a result found again after a restart still has it).
    fn report_cards(r: &DeblurReport) -> Vec<String> {
        vec![
            card("DBFOUND", &r.stars_found.to_string(), "Deblur: stars found"),
            card("DBMEAS", &r.stars_measured.to_string(), "Deblur: stars the blur was measured from"),
            card("DBTIGHT", &r.stars_tightened.to_string(), "Deblur: stars tightened"),
            card("DBWIDTH", &format!("{:.3}", r.width), "Deblur: star width before, px"),
            card("DBELONG", &format!("{:.3}", r.elongation), "Deblur: star length / width before"),
            card("DBREBLUR", &format!("{:.3}", r.reblur), "Deblur: re-blur check, in noise units"),
            card("DBGPU", if r.engine.starts_with("CPU") { "F" } else { "T" }, "Deblur: ran on the GPU"),
        ]
    }

    fn report_from(path: &Path) -> Option<DeblurReport> {
        let h = crate::astro::read_header(path).ok()?;
        let num = |k: &str| h.get(k).and_then(|v| v.trim().parse::<f32>().ok());
        Some(DeblurReport {
            stars_found: num("DBFOUND")? as u32,
            stars_measured: num("DBMEAS")? as u32,
            stars_tightened: num("DBTIGHT")? as u32,
            width: num("DBWIDTH")?,
            elongation: num("DBELONG")?,
            reblur: num("DBREBLUR")?,
            engine: if h.get("DBGPU").map(|v| v.trim() == "T").unwrap_or(false) { "GPU".into() } else { "CPU".into() },
            error: None,
        })
    }

    /// `input` with its stars tightened at this strength (0..1): the result's path (a FITS in the cache,
    /// made once per picture and strength). `starless`: `input` with its stars taken off (`stars::linear`).
    /// The stars layer between the two is worked out once per picture and kept (each star's own light cut
    /// out: seconds); a strength is then a quick mix, on the same starless copy.
    pub fn run(input: &str, starless: &str, strength: f32) -> Result<String, String> {
        let meta = std::fs::metadata(input).map_err(|e| format!("{input}: {e}"))?;
        let cache = graxpert::cache_dir()?;
        // A file of our own cache is named by what made it; its time changes as it's reused (see `graxpert::run`).
        let ours = Path::new(input).starts_with(&cache);
        let mtime = if ours { 0 } else { meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0) };
        let id = format!("{input}|{}|{mtime}|{starless}", meta.len());
        let mut hsh = Sha256::new();
        // "stars layer 2" (10 Dec): Deblur on the separated stars (9 Dec rebuild); results made while a moved
        // Seestar stack read upside down are not used again.
        hsh.update(format!("deblur stars layer 2|{id}|{strength:.3}"));
        let out = cache.join(format!("{}.fits", &format!("{:x}", hsh.finalize())[..24]));
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if out.is_file() {
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            if let (Some(r), Ok(mut g)) = (report_from(&out), LAST.lock()) {
                *g = Some(r);
            }
            return Ok(out.to_string_lossy().to_string());
        }
        let (sl, sw, sh) = load_linear(Path::new(starless), 0)?;
        let kept = WORK.lock().ok().and_then(|g| g.as_ref().filter(|c| c.0 == id).map(|c| c.1.clone()));
        let work = match kept {
            Some(wk) => wk,
            None => {
                // Let go of the last picture's work first (two at once is a lot of memory).
                if let Ok(mut g) = WORK.lock() {
                    *g = None;
                }
                let _stage = Stage::new("Deblur is measuring the stars…");
                let (rgb, w, h) = load_linear(Path::new(input), 0)?;
                if (sw, sh) != (w, h) {
                    return Err("The starless copy isn't the same size as the picture.".into());
                }
                // The stars layer, and the picture's grain (the starless copy's: the layer has none of its
                // own, and what counts as a star is set against the picture it goes back on).
                let layer: [Vec<f32>; 3] = std::array::from_fn(|c| rgb.iter().zip(&sl).skip(c).step_by(3).map(|(a, b)| a - b).collect());
                drop(rgb);
                let noise: [f32; 3] = std::array::from_fn(|c| {
                    let plane: Vec<f32> = sl.iter().skip(c).step_by(3).copied().collect();
                    crate::deblur::level_noise(&plane, w, h).1
                });
                let wk = Arc::new(crate::deblur::prepare_layer([&layer[0], &layer[1], &layer[2]], w, h, noise, crate::deblur::Settings::default().target)?);
                if let Ok(mut g) = WORK.lock() {
                    *g = Some((id, wk.clone()));
                }
                wk
            }
        };
        let report = report_of(&work.report);
        let (w, h) = (work.w, work.h);
        // The tightened stars back on the starless copy.
        let mut mixed = work.mix(strength);
        for (c, plane) in mixed.iter_mut().enumerate() {
            for (v, s) in plane.iter_mut().zip(sl.iter().skip(c).step_by(3)) {
                *v += s;
            }
        }
        drop(sl);
        // Three planes, the bottom row first (as stacks are stored; `load_linear` turns it the right way up).
        let mut cards = vec![card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", "")];
        cards.extend(report_cards(&report));
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.reserve(w * h * 12 + 2880);
        for plane in &mixed {
            for y in (0..h).rev() {
                for v in &plane[y * w..(y + 1) * w] {
                    bytes.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        graxpert::write_cached(&out, &bytes)?;
        graxpert::prune(&cache, 8);
        if let Ok(mut g) = LAST.lock() {
            *g = Some(report);
        }
        Ok(out.to_string_lossy().to_string())
    }
}

/// The one star separation (Chris, 9 Dec: stars first, in every mode): StarNet 2 on the linear picture
/// after Background, Deblur and Noise, with its own `--linear` (it brightens the picture for its network,
/// takes the stars off, and undoes the brightening). Kept on disk per picture, so Colour, the stretch,
/// Levels and Warmth never run it again.
mod stars {
    use super::*;
    use sha2::{Digest, Sha256};

    static RUN: Mutex<()> = Mutex::new(());
    /// The preview's starless copies (its size), by picture; and the star layers by `star_key`.
    static SMALL: Mutex<Vec<(String, Pixels)>> = Mutex::new(Vec::new());
    static STARS_SMALL: Mutex<Vec<(String, Pixels)>> = Mutex::new(Vec::new());
    /// For each picture Stretch works from (`effective`'s): the picture before Grad remove, and the one the
    /// stars come off (after Grad remove and Noise, before Deblur).
    static NOTES: std::sync::LazyLock<Mutex<std::collections::HashMap<String, (String, String)>>> = std::sync::LazyLock::new(Default::default);

    pub fn note(picture: &str, start: &str, separated: &str) {
        if let Ok(mut g) = NOTES.lock() {
            if g.len() > 256 {
                g.clear();
            }
            g.insert(picture.to_string(), (start.to_string(), separated.to_string()));
        }
    }

    /// (the picture before Grad remove, the picture the stars come off) for `input`.
    fn noted(input: &str) -> (String, String) {
        NOTES.lock().ok().and_then(|g| g.get(input).cloned()).unwrap_or_else(|| (input.to_string(), input.to_string()))
    }

    fn dir() -> Result<PathBuf, String> {
        let d = graxpert::cache_dir()?.parent().ok_or("no models folder")?.join("starless-cache");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        Ok(d)
    }

    fn file_id(path: &str) -> Result<String, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        let ours = graxpert::cache_dir().map(|d| Path::new(path).starts_with(&d)).unwrap_or(false);
        let mtime = if ours { 0 } else { meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0) };
        Ok(format!("{path}|{}|{mtime}", meta.len()))
    }

    fn hash(s: &str) -> String {
        let mut h = Sha256::new();
        h.update(s);
        format!("{:x}", h.finalize())[..24].to_string()
    }

    /// What the stars depend on: the picture before Grad remove, Noise (it changes the stars themselves) and
    /// StarNet's mode. Not Grad remove (Chris, 9 Dec): it takes off a smooth glow under the stars, so the
    /// stars found once are taken off its every setting again without StarNet (star light adds, linear).
    /// Not Deblur either: it comes after the separation.
    fn star_key(start: &str, q: &StretchParams) -> Result<String, String> {
        let (ai, strength) = if q.rc_noise { ("nxt".to_string(), q.rc_noise_strength) } else { (q.noise_ai.to_string(), q.noise_strength) };
        Ok(format!("stars 3|{}|{ai}|{strength:.1}|{}", file_id(start)?, q.separator()))
    }

    fn out_path(input: &str, separator: &str) -> Result<PathBuf, String> {
        Ok(dir()?.join(format!("{}.fits", hash(&format!("starless linear 2|{}|{separator}", file_id(input)?)))))
    }

    /// The full-size starless copy of `input`, when it's made already.
    pub fn made(input: &str, q: &StretchParams) -> Option<String> {
        let out = out_path(&noted(input).1, &q.separator()).ok()?;
        out.is_file().then(|| out.to_string_lossy().to_string())
    }

    /// `pic` less `stars`, never below 0 or above `pic`.
    fn minus(pic: &[f32], stars: &[f32]) -> Vec<f32> {
        pic.iter().zip(stars).map(|(&x, &st)| (x - st).clamp(0.0, x.max(0.0))).collect()
    }

    /// The star layer: what StarNet took off.
    fn layer(pic: &[f32], starless: &[f32]) -> Vec<f32> {
        pic.iter().zip(starless).map(|(&x, &s)| (x - s).max(0.0)).collect()
    }

    /// `input` (Stretch's picture after Grad remove, Deblur and Noise) with its stars taken off, linear, full
    /// size, on the same 0..1 scale `load_linear` reads `input` on; kept on disk. `stale`: a newer ask came
    /// while this one waited (it stops rather than run StarNet).
    /// With Deblur on, `input` is the deblurred picture and the stars come off the one before it.
    pub fn linear(input: &str, q: &StretchParams, stale: &dyn Fn() -> bool) -> Result<String, String> {
        let (start, sep) = noted(input);
        let input = sep.as_str();
        let out = out_path(input, &q.separator())?;
        let stars = dir()?.join(format!("stars-{}.fits", hash(&star_key(&start, q)?)));
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if out.is_file() {
            let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(out.to_string_lossy().to_string());
        }
        let (rgb, w, h) = load_linear(Path::new(input), 0)?;
        let clipped: Vec<f32> = rgb.iter().map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }).collect();
        drop(rgb);
        // The stars found already for this stack, Deblur and Noise: taken off again (a Grad remove change).
        let kept = if stars.is_file() { load_linear(&stars, 0).ok().filter(|(v, sw, sh)| (*sw, *sh) == (w, h) && v.len() == clipped.len()) } else { None };
        let s = match kept {
            Some((st, _, _)) => minus(&clipped, &st),
            None => {
                if stale() {
                    return Err(SUPERSEDED.into());
                }
                let s = q.take_stars_off(&clipped, w, h)?;
                graxpert::write_cached(&stars, &hoo::fits_bytes(&layer(&clipped, &s), w, h))?;
                note_row_order(&stars.to_string_lossy(), false);
                s
            }
        };
        graxpert::write_cached(&out, &hoo::fits_bytes(&s, w, h))?;
        note_row_order(&out.to_string_lossy(), false);
        graxpert::prune(&dir()?, 8);
        Ok(out.to_string_lossy().to_string())
    }

    fn keep(v: &Mutex<Vec<(String, Pixels)>>, k: String, px: Pixels) {
        if let Ok(mut g) = v.lock() {
            g.retain(|e| e.0 != k);
            g.push((k, px));
            while g.len() > 4 {
                g.remove(0);
            }
        }
    }

    /// The preview's starless copy (its own size), in memory: StarNet on the preview's copy, or the stars
    /// found already taken off again.
    pub fn small(input: &str, q: &StretchParams, stale: &dyn Fn() -> bool) -> Result<Pixels, String> {
        let (start, sep) = noted(input);
        let input = sep.as_str();
        let (src, w, h, _, _) = source(input)?;
        let k = format!("{}|{}", file_id(input)?, q.separator());
        let sk = star_key(&start, q)?;
        let find = |v: &Mutex<Vec<(String, Pixels)>>, key: &str| v.lock().ok().and_then(|g| g.iter().find(|e| e.0 == key).map(|e| e.1.clone()));
        if let Some(s) = find(&SMALL, &k) {
            return Ok(s);
        }
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        if let Some(s) = find(&SMALL, &k) {
            return Ok(s);
        }
        let clipped: Vec<f32> = src.iter().map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }).collect();
        let s = match find(&STARS_SMALL, &sk).filter(|st| st.len() == clipped.len()) {
            Some(st) => minus(&clipped, &st),
            None => {
                if stale() {
                    return Err(SUPERSEDED.into());
                }
                let s = q.take_stars_off(&clipped, w, h)?;
                keep(&STARS_SMALL, sk, Arc::new(layer(&clipped, &s)));
                s
            }
        };
        let s = Arc::new(s);
        keep(&SMALL, k, s.clone());
        Ok(s)
    }
}

/**
 * HOO and Hubble from a dual-band colour stack, the standard way (Chris, 9 Dec; the research in
 * reports/Dual band OSC HOO processing.md, methods only, our own code): StarNet takes the stars off (on a
 * stretch it can undo, so the starless stack comes back linear), the gradient and each channel's sky
 * level come out, Ha is the red and OIII 0.65 green + 0.35 blue (blue matched to green's noise), each is
 * stretched on its own to the same dark sky (`target`), OIII lifted a little above the sky only, then
 * HOO (red Ha; green and blue OIII) or Hubble (green the average of Ha and OIII: Ha gold, OIII blue),
 * saturation away from the sky, and the stars put back as shot (magenta taken out of them). No Ha leak
 * removal and no linear OIII boost (both clipped: 8 Dec). The result is the stretched picture, in the cache.
 */
pub(crate) mod hoo {
    use super::*;
    use sha2::{Digest, Sha256};

    static RUN: Mutex<()> = Mutex::new(());
    /// Saturation added away from the sky.
    const SATURATION: f32 = 0.30;
    /// The stars' strength as they go back.
    const STARS: f32 = 0.8;

    /// Vivid (-100..100) as the colour added away from the sky: 0 the settled `SATURATION` (+30%); 100 makes
    /// the colour about 2.5x it (measured on the Pacman: the OIII core from 0.025 to 0.061 OKLab chroma, the
    /// sky unchanged); -100 none.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn saturation(vivid: f32) -> f32 {
        saturation_from(vivid, SATURATION)
    }

    /// Vivid on a given standard: `base` the colour added at 0 (Chris, 10 Dec: the +30% only for a Seestar's
    /// stack, whose wide dual-band filter gives a faint, grey OIII; other cameras' standard is the colour as it is).
    pub fn saturation_from(vivid: f32, base: f32) -> f32 {
        const MOST: f32 = 2.25;
        let v = (vivid / 100.0).clamp(-1.0, 1.0);
        if v >= 0.0 { base + v * (MOST - base) } else { base * (1.0 + v) }
    }

    /// The standard colour added for a stack: +30% for a Seestar's, none for other cameras.
    pub fn base_for(boost: bool) -> f32 {
        if boost { SATURATION } else { 0.0 }
    }

    /// The sky brightness for a Stretch preset: half the preset's own (Normal 0.12; at 0.25 HOO is grey).
    pub fn target_for(preset: &str) -> f32 {
        let t = match preset {
            "gentle" => 0.15,
            "aggressive" => 0.30,
            "deep" => 0.35,
            _ => 0.25,
        };
        t * 0.48
    }

    /// HOO's own folder beside GraXpert's: its many files (a preview and six thumbnails per change) pushed
    /// GraXpert's results out of the shared one, so GraXpert could run again (Chris, 9 Dec).
    fn dir() -> Result<PathBuf, String> {
        let d = graxpert::cache_dir()?.parent().ok_or("no models folder")?.join("hoo-cache");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        Ok(d)
    }

    fn cache_path(key: &str) -> Result<PathBuf, String> {
        let mut hsh = Sha256::new();
        hsh.update(key);
        Ok(dir()?.join(format!("{}.fits", &format!("{:x}", hsh.finalize())[..24])))
    }

    fn input_id(input: &str) -> Result<String, String> {
        let meta = std::fs::metadata(input).map_err(|e| format!("{input}: {e}"))?;
        let ours = Path::new(input).starts_with(graxpert::cache_dir()?);
        let mtime = if ours { 0 } else { meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0) };
        Ok(format!("{input}|{}|{mtime}", meta.len()))
    }

    /// Each HOO / Hubble result's starless copy (the same picture with no stars screened back), by result.
    static NEBULA: std::sync::LazyLock<Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

    /// The starless copy of a HOO / Hubble result `run` made (this session).
    pub fn nebula_of(done: &str) -> Option<String> {
        // (Still being written counts: `pending`.)
        NEBULA.lock().ok()?.get(done).filter(|p| Path::new(p.as_str()).is_file() || pending(p).is_some()).cloned()
    }

    /// `input` as HOO (or Hubble) at this sky brightness: the result's path (a FITS in the cache), and its
    /// starless copy beside it (`nebula_of`). `starless`: `input` with its stars taken off, linear (the one
    /// separation Stretch makes, `stars::linear`: Chris, 9 Dec, stars first, so HOO doesn't run StarNet itself).
    /// `lifts`: Ha and OIII each lifted above the sky (1.0 as recorded; the published OIII range is 1.0–1.6; the sliders go to 2.0).
    /// `before_denoise`: the stack as it was before GraXpert's denoise, when it ran: the stretch is worked
    /// out on that and applied to the denoised one, so denoise cleans the grain without changing the look
    /// (Chris, 9 Dec: with the stretch measured on the denoised stack, its lower grain made it far harsher).
    /// Its starless copy is it less the same stars (star light adds, linear), not a second StarNet run.
    /// `stars_of`: the picture `starless` was separated from, when `input` isn't it (Deblur tightened the
    /// stars since): the stars to take off the stack before denoise are that picture's, as shot.
    #[allow(clippy::too_many_arguments)]
    pub fn run(input: &str, starless: &str, separator: &str, target: f32, hubble: bool, lifts: [f32; 2], vivid: f32, boost: bool, before_denoise: Option<&str>, stars_of: Option<&str>) -> Result<String, String> {
        let id = input_id(input)?;
        // Both from ×0.5 (Chris, 10 Dec: their sliders go below ×1.0 too).
        let lift = [lifts[0].clamp(0.5, 2.0), lifts[1].clamp(0.5, 2.0)];
        let pre_id = match before_denoise { Some(b) if b != input => Some(input_id(b)?), _ => None };
        let sat = saturation_from(vivid, base_for(boost));
        // 14: the lifts ease into white (`ease_white`).
        // 13: Vivid joined the key, and results made while a moved Seestar stack read upside down are not reused.
        let key = format!("hoo 14|{id}|{separator}|{target:.4}|{hubble}|{:.3}|{:.3}|{sat:.3}|{pre_id:?}", lift[0], lift[1]);
        let out = cache_path(&key)?;
        let neb = cache_path(&format!("{key}|nebula"))?;
        let _g = RUN.lock().map_err(|e| e.to_string())?;
        let remember = |out: &Path, neb: &Path| {
            if let Ok(mut m) = NEBULA.lock() {
                m.insert(out.to_string_lossy().to_string(), neb.to_string_lossy().to_string());
            }
        };
        let waiting = |p: &Path| PENDING.lock().map(|m| m.contains_key(&p.to_string_lossy().to_string())).unwrap_or(false);
        if (waiting(&out) || out.is_file()) && (waiting(&neb) || neb.is_file()) {
            for f in [&out, &neb] {
                let _ = std::fs::File::options().append(true).open(f).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            }
            remember(&out, &neb);
            return Ok(out.to_string_lossy().to_string());
        }
        // The slow part (the lines and stars) once per stack; the sky brightness, lifts and Vivid on it each time.
        let stars_id = match stars_of { Some(f) if f != input => Some(input_id(f)?), _ => None };
        // Each file's row order in the key too: a picture read the other way up is never reused (Chris, 10 Dec:
        // the moved Seestar stack that read upside down, 9 Dec).
        let rows = [Some(input), Some(starless), before_denoise, stars_of].map(|f| f.map(|f| rows_top_down(Path::new(f))));
        let base_key = format!("{id}|{starless}|{pre_id:?}|{stars_id:?}|{rows:?}");
        let kept = BASE.lock().ok().and_then(|g| g.as_ref().filter(|b| b.0 == base_key).map(|b| b.1.clone()));
        let base = match kept {
            Some(b) => b,
            None => {
                // Let go of the last stack's first (two at once is a lot of memory).
                if let Ok(mut g) = BASE.lock() {
                    *g = None;
                }
                let _stage = Stage::new(if hubble { "making the Hubble colours…" } else { "making the HOO colours…" });
                let b = std::sync::Arc::new(base_for_stack(input, starless, before_denoise, pre_id.is_some(), stars_of)?);
                if let Ok(mut g) = BASE.lock() {
                    *g = Some((base_key, b.clone()));
                }
                b
            }
        };
        let (w, h) = (base.w, base.h);
        let (res, nebula) = finish(&base.lines, target, hubble, lift, sat, base.curves_at(target));
        drop(base);
        note_row_order(&out.to_string_lossy(), false);
        note_row_order(&neb.to_string_lossy(), false);
        // Read from memory (`pending`) while the files are written behind (writing 300 MB took as long as
        // making them: Chris, 10 Dec, slider moves).
        let files = [(out.clone(), Arc::new(res)), (neb.clone(), Arc::new(nebula))];
        if let Ok(mut m) = PENDING.lock() {
            for (p, v) in &files {
                m.insert(p.to_string_lossy().to_string(), (v.clone(), w, h));
            }
        }
        remember(&out, &neb);
        let folder = dir()?;
        std::thread::spawn(move || {
            let _w = WRITE.lock();
            for (p, v) in &files {
                if let Err(e) = graxpert::write_cached(p, &fits_bytes(v, w, h)) {
                    eprintln!("HOO: couldn't write {}: {e}", p.display());
                }
                if let Ok(mut m) = PENDING.lock() {
                    m.remove(&p.to_string_lossy().to_string());
                }
            }
            prune(&folder);
        });
        Ok(out.to_string_lossy().to_string())
    }

    /// The newest results kept: the preview's, the zoomed detail's and the four preset thumbnails' (each a
    /// picture and its starless copy).
    const KEEP: usize = 12;

    /// The folder cut to its newest `KEEP` files. Every slider move writes a result (about 150 MB a file for a
    /// 12 MP stack), and GraXpert's rule of keeping all used in the last 5 minutes filled 14 GB (Chris, 10 Dec).
    /// One only seconds old stays too: the caller that asked for it may be about to read it (`graxpert::prune`).
    fn prune(dir: &Path) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut all: Vec<(std::time::SystemTime, PathBuf)> = rd.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        all.sort_by(|a, b| b.0.cmp(&a.0));
        let recent = std::time::SystemTime::now() - std::time::Duration::from_secs(5);
        for (t, p) in all.into_iter().skip(KEEP) {
            if t < recent {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    /// A stack's lines and stars (`lines`), and the samples its stretch is measured on at any sky brightness:
    /// the stack before denoise's when there is one (see `run`), else its own.
    pub(super) struct Base {
        lines: Lines,
        w: usize,
        h: usize,
        kb: f32,
        ha_s: Vec<f32>,
        o3_s: Vec<f32>,
    }

    impl Base {
        /// The stretch at this sky brightness (as `make` works it out).
        fn curves_at(&self, target: f32) -> Curves {
            Curves { kb: self.kb, ha: curve_for(&self.ha_s, target), o3: curve_for(&self.o3_s, target) }
        }
    }

    /// Results still being written (`run`), by path: read from here until they're on disk.
    static PENDING: std::sync::LazyLock<Mutex<std::collections::HashMap<String, (Arc<Vec<f32>>, usize, usize)>>> = std::sync::LazyLock::new(Default::default);
    /// One writer at a time (the disk's speed is the limit; two at once only share it).
    static WRITE: Mutex<()> = Mutex::new(());

    /// A result `run` made that may not be on disk yet: its pixels (top row first, as `load_linear` reads it).
    pub fn pending(path: &str) -> Option<(Arc<Vec<f32>>, usize, usize)> {
        PENDING.lock().ok()?.get(path).cloned()
    }

    /// The last stack's `Base` (one at a time: about 20 bytes a pixel).
    static BASE: Mutex<Option<(String, std::sync::Arc<Base>)>> = Mutex::new(None);

    fn base_for_stack(input: &str, starless: &str, before_denoise: Option<&str>, pre: bool, stars_of: Option<&str>) -> Result<Base, String> {
        let (rgb, w, h) = load_linear(Path::new(input), 0)?;
        let (sl_lin, sw, sh) = load_linear(Path::new(starless), 0)?;
        if (sw, sh) != (w, h) {
            return Err("The starless copy isn't the same size as the picture.".into());
        }
        // The stretch from the stack before denoise, when there is one: its starless copy is it less the
        // stars (the denoised picture less its starless copy).
        let measured = match before_denoise {
            Some(b) if pre => {
                let (brgb, bw, bh) = load_linear(Path::new(b), 0)?;
                if (bw, bh) != (w, h) {
                    return Err("The stack before denoise isn't the same size.".into());
                }
                let shot = match stars_of {
                    Some(f) if f != input => {
                        let (v, fw, fh) = load_linear(Path::new(f), 0)?;
                        if (fw, fh) != (w, h) {
                            return Err("The picture the stars were separated from isn't the same size.".into());
                        }
                        Some(v)
                    }
                    _ => None,
                };
                let bsl: Vec<f32> = brgb.iter().zip(shot.as_ref().unwrap_or(&rgb).iter().zip(&sl_lin)).map(|(&x, (&d, &s))| (x - (d - s).max(0.0)).min(x)).collect();
                drop(shot);
                let prep = prepare(&brgb);
                drop(brgb);
                let sl = stretched_like(&prep, &bsl);
                drop(bsl);
                let l = lines(&prep, &sl, w, h, None)?;
                Some((l.kb, sample_of(&l.ha), sample_of(&l.o3)))
            }
            _ => None,
        };
        let prep = prepare(&rgb);
        drop(rgb);
        let sl = stretched_like(&prep, &sl_lin);
        drop(sl_lin);
        let lines = lines(&prep, &sl, w, h, measured.as_ref().map(|m| m.0))?;
        let (kb, ha_s, o3_s) = measured.unwrap_or_else(|| (lines.kb, sample_of(&lines.ha), sample_of(&lines.o3)));
        Ok(Base { lines, w, h, kb, ha_s, o3_s })
    }

    /// A linear starless copy through `prepare`'s neutral sky and fixed stretch, as `make` takes it.
    pub(super) fn stretched_like(prep: &Prep, starless: &[f32]) -> Vec<f32> {
        let mut v = starless.to_vec();
        apply_colour(&prep.colour, &mut v);
        v.iter().zip(&prep.stretched).map(|(&x, &f)| mtf(prep.m, ((x - prep.c0) / (1.0 - prep.c0)).clamp(0.0, 1.0)).min(f)).collect()
    }

    /// The stretch HOO used: blue's match to green, and each line's curve (shadows, span, midtones).
    #[derive(Debug, Clone, Copy)]
    pub(super) struct Curves {
        #[cfg_attr(not(test), allow(dead_code))]
        kb: f32,
        ha: (f32, f32, f32),
        o3: (f32, f32, f32),
    }

    pub(super) struct Prep {
        v: Vec<f32>,
        pub(super) stretched: Vec<f32>,
        c0: f32,
        m: f32,
        colour: Colour,
    }

    /// A neutral sky, and the standard linked stretch of it (one fixed curve, so it can be undone).
    pub(super) fn prepare(rgb: &[f32]) -> Prep {
        let mut v = rgb.to_vec();
        let colour = measure_colour(&v, false);
        apply_colour(&colour, &mut v);
        let stats: Vec<(f32, f32)> = (0..3).map(|c| med_mad(&mut sample(&v, c))).collect();
        let med = stats.iter().map(|s| s.0).sum::<f32>() / 3.0;
        let mad = (stats.iter().map(|s| s.1).sum::<f32>() / 3.0).max(1e-6);
        let c0 = (med + STF_CLIP * mad).max(0.0);
        let m = mtf(0.25, (med - c0) / (1.0 - c0));
        let stretched = v.iter().map(|&x| mtf(m, ((x - c0) / (1.0 - c0)).clamp(0.0, 1.0))).collect();
        Prep { v, stretched, c0, m, colour }
    }

    /// One channel's own stretch: shadows at median − 2.8 MAD, the median brought to `target`.
    fn curve_for(x: &[f32], target: f32) -> (f32, f32, f32) {
        let step = (x.len() / 200_000).max(1);
        let (med, mad) = med_mad(&mut x.iter().step_by(step).copied().collect::<Vec<_>>());
        let c = med + STF_CLIP * mad;
        let span = (1.0 - c).max(1e-6);
        (c, span, mtf(target, ((med - c) / span).clamp(1e-6, 1.0)))
    }

    /// `curves`: the stretch to use (from the stack before denoise); None works it out here.
    /// The HOO / Hubble picture, the curves it used, and the same picture without its stars (the nebula).
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn make(p: &Prep, sl: &[f32], w: usize, h: usize, target: f32, hubble: bool, lift: [f32; 2], sat: f32, curves: Option<Curves>) -> Result<(Vec<f32>, Curves, Vec<f32>), String> {
        let l = lines(p, sl, w, h, curves.map(|c| c.kb))?;
        let used = curves.unwrap_or(Curves { kb: l.kb, ha: curve_for(&l.ha, target), o3: curve_for(&l.o3, target) });
        let (out, nebula) = finish(&l, target, hubble, lift, sat, used);
        Ok((out, used, nebula))
    }

    /// What a HOO / Hubble picture is made from before its sky brightness, lifts and Vivid: the two lines
    /// (sky out, not yet stretched), the stars as shot, and blue's match to green. The slow part, so it's
    /// kept (`BASE`) while those sliders move (Chris, 10 Dec: each move rebuilt it all, about a second).
    pub(super) struct Lines {
        ha: Vec<f32>,
        o3: Vec<f32>,
        stars: Vec<f32>,
        kb: f32,
    }

    /// `kb_from`: blue's match to green to use (the stack before denoise's); None measures it here.
    pub(super) fn lines(p: &Prep, sl: &[f32], w: usize, h: usize, kb_from: Option<f32>) -> Result<Lines, String> {
        if sl.len() != p.v.len() {
            return Err("StarNet 2 gave back a different size.".into());
        }
        let n = w * h;
        let back = |y: f32| mtf(1.0 - p.m, y.clamp(0.0, 1.0)) * (1.0 - p.c0) + p.c0;
        // The starless stack, linear again (below the curve's black point it keeps the stack's value).
        let mut lin: Vec<f32> = p.v.iter().zip(&p.stretched).zip(sl).map(|((&x, &s), &t)| if t >= s || x <= p.c0 { x } else { back(t).min(x) }).collect();
        // The stars as shot (the screen blend undone on the stretched picture).
        let stars: Vec<f32> = p.stretched.iter().zip(sl).map(|(&s, &t)| { let t = t.min(s); ((s - t) / (1.0 - t).max(1e-4)).clamp(0.0, 1.0) }).collect();
        // Gradient, then each channel's sky level, out.
        if let Some(g) = measure_gradient(&lin, w, h, 1.0) {
            apply_gradient(&g, &mut lin, w, h, &Geo::whole(w, h, w, h));
        }
        let step = (n / 200_000).max(1);
        let stats: Vec<(f32, f32)> = (0..3).map(|c| med_mad(&mut lin.chunks_exact(3).step_by(step).map(|q| q[c]).collect::<Vec<_>>())).collect();
        let kb = match kb_from {
            Some(k) => k,
            None => if stats[2].1 > 1e-9 { stats[1].1 / stats[2].1 } else { 1.0 },
        };
        // The lines (an offset keeps them positive for the stretch; it cancels in it).
        const OFF: f32 = 0.1;
        let ha: Vec<f32> = lin.chunks_exact(3).map(|q| q[0] - stats[0].0 + OFF).collect();
        let o3: Vec<f32> = lin.chunks_exact(3).map(|q| 0.65 * (q[1] - stats[1].0) + 0.35 * (q[2] - stats[2].0) * kb + OFF).collect();
        Ok(Lines { ha, o3, stars, kb })
    }

    /// A line's sample its stretch is measured on: `curve_for`'s own sampling, so `curve_for` of it is the
    /// same curve as of the whole line.
    fn sample_of(x: &[f32]) -> Vec<f32> {
        let step = (x.len() / 200_000).max(1);
        x.iter().step_by(step).copied().collect()
    }

    /// The picture from its lines at this sky brightness, with the lifts and Vivid: it, and it without its stars.
    pub(super) fn finish(l: &Lines, target: f32, hubble: bool, lift: [f32; 2], sat: f32, used: Curves) -> (Vec<f32>, Vec<f32>) {
        let n = l.ha.len();
        let stars = &l.stars[..];
        // (The two stacks, before and after denoise, read on the same scale: checked on a Seestar stack,
        // 9 Dec, the lines' 99.9th percentiles 0.1019 / 0.1020.)
        use rayon::prelude::*;
        let curve = |x: f32, (c, span, m): (f32, f32, f32)| mtf(m, ((x - c) / span).clamp(0.0, 1.0));
        let mut out = vec![0f32; n * 3];
        let mut nebula = vec![0f32; n * 3];
        // Pixel by pixel, on all cores (each move makes this again: Chris, 10 Dec).
        out.par_chunks_mut(3).zip(nebula.par_chunks_mut(3)).enumerate().for_each(|(i, (out, nebula))| {
            let (ha_i, o3_i) = (curve(l.ha[i], used.ha), curve(l.o3[i], used.o3));
            // Each line lifted above the sky only (Ha: Chris 9 Dec, as OIII's): 1.0 leaves it as recorded.
            let hs = lift_above(ha_i, target, lift[0]);
            let os = lift_above(o3_i, target, lift[1]);
            let g = if hubble { (hs + os) * 0.5 } else { os };
            let mut c = [hs, g, os];
            // Saturation, faded in from the sky up (a smoothstep over target..target + 0.15).
            let l = (c[0] + c[1] + c[2]) / 3.0;
            let t = ((l - target) / 0.15).clamp(0.0, 1.0);
            let k = 1.0 + sat * t * t * (3.0 - 2.0 * t);
            for x in c.iter_mut() {
                *x = (l + (*x - l) * k).clamp(0.0, 1.0);
            }
            nebula.copy_from_slice(&c);
            // The stars back: magenta taken out (a dual-band filter makes them pink), then screened.
            let st: [f32; 3] = std::array::from_fn(|j| stars[i * 3 + j] * STARS);
            let sl_ = (st[0] + st[1] + st[2]) / 3.0;
            let mag = if sl_ > 1e-4 { ((st[0].min(st[2]) - st[1]) / sl_ * 3.0).clamp(0.0, 1.0) } else { 0.0 };
            for j in 0..3 {
                let s = (sl_ + (st[j] - sl_) * (1.0 - 0.7 * mag)).clamp(0.0, 1.0);
                out[j] = 1.0 - (1.0 - c[j]) * (1.0 - s);
            }
        });
        (out, nebula)
    }

    pub(super) fn fits_bytes(rgb: &[f32], w: usize, h: usize) -> Vec<u8> {
        let cards = [card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", "")];
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.reserve(w * h * 12 + 2880);
        // Three planes, the bottom row first (as stacks are stored; `load_linear` turns it the right way up).
        for c in 0..3 {
            for y in (0..h).rev() {
                for x in 0..w {
                    bytes.extend_from_slice(&rgb[(y * w + x) * 3 + c].to_be_bytes());
                }
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        bytes
    }
}

/// What Deblur found and did on the last picture it ran on (none: it hasn't run).
#[tauri::command]
pub fn astro_deblur_report() -> Option<DeblurReport> {
    sharpen::LAST.lock().ok().and_then(|g| g.clone())
}

#[tauri::command]
pub fn graxpert_status() -> starnet::Status {
    graxpert::status()
}

/// Downloads GraXpert's release from GitHub (progress as `graxpert-download` events) and returns its
/// licences to show; nothing is installed or run until `graxpert_accept`.
#[tauri::command]
pub async fn graxpert_prepare(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Emitter;
    tauri::async_runtime::spawn_blocking(move || {
        graxpert::prepare(|have, total| {
            let _ = app.emit("graxpert-download", (have, total));
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn graxpert_accept() -> Result<starnet::Status, String> {
    tauri::async_runtime::spawn_blocking(graxpert::accept).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn graxpert_decline() {
    graxpert::decline();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Broadband's Vivid (Chris, 17 Dec): a grey pixel (the neutral sky) stays grey, a coloured one's distance from
    /// its own grey is scaled, and its grey level kept; 1.0 changes nothing.
    #[test]
    fn broadband_vivid_keeps_grey_and_scales_colour() {
        let mut px = vec![0.2, 0.2, 0.2, 0.3, 0.2, 0.1];
        apply_colour(&Colour { vivid: 1.5, ..Colour::none() }, &mut px);
        assert_eq!(&px[..3], &[0.2, 0.2, 0.2]);
        for (got, want) in px[3..].iter().zip([0.35, 0.2, 0.05]) {
            assert!((got - want).abs() < 1e-6, "{got} vs {want}");
        }
        let mut same = vec![0.3, 0.2, 0.1];
        apply_colour(&Colour::none(), &mut same);
        assert_eq!(same, vec![0.3, 0.2, 0.1]);
    }

    /// GraXpert's real complaint is shown, not its bare log prefix (Chris, 9 Dec). Lines as its log had them.
    #[test]
    fn graxpert_error_line_names_the_error() {
        let out = "2026-12-09 09:32:45,889 MainProcess root INFO     Executing background extraction\n\
2026-12-09 09:32:45,909 MainProcess root ERROR    Traceback (most recent call last):\n\
2026-12-09 09:32:45,909 MainProcess root ERROR      File \"graxpert/background_extraction.py\", line 92, in extract_background\n\
2026-12-09 09:32:45,909 MainProcess root ERROR    cv2.error: OpenCV(5.0.0) matrix_wrap.cpp:511: error: (-215:Assertion failed) m->dims <= 2 in function 'size'\n\
2026-12-09 09:32:45,909 MainProcess root ERROR    \n";
        let l = graxpert::error_line(out);
        assert!(l.starts_with("cv2.error: OpenCV(5.0.0)"), "{l}");
        assert_eq!(graxpert::error_line("just stopped\n"), "just stopped");
        assert_eq!(graxpert::error_line(""), "no message");
    }

    /// A render (our layered TIFF) goes back to the stack's FITS it was made from, numbered or not; one
    /// with no FITS to go back to is refused; any other file is left as it is (Chris, 9 Dec).
    #[test]
    fn stretch_works_from_the_stack_not_its_render() {
        let shoot = std::env::temp_dir().join(format!("rapidone-stack-of-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&shoot);
        let (stacked, render) = (shoot.join("M 1_stacked"), shoot.join("M 1_render"));
        std::fs::create_dir_all(&stacked).unwrap();
        std::fs::create_dir_all(&render).unwrap();
        let fits = stacked.join("M 1_stack.fits");
        std::fs::write(&fits, b"x").unwrap();
        let px = vec![0.5f32; 4 * 4 * 3];
        let page = |n: &str| crate::layertiff::Page { name: n.into(), blend: "normal".into(), rgb: px.clone() };
        for name in ["M 1_stack.tif", "M 1_stack-2.tif", "Other.tif"] {
            crate::layertiff::write(&render.join(name), 4, 4, &px, &[page("Nebula"), page("Stars")]).unwrap();
        }
        let s = |p: &Path| p.to_string_lossy().to_string();
        assert_eq!(stack_of(&s(&render.join("M 1_stack.tif"))).unwrap(), s(&fits));
        assert_eq!(stack_of(&s(&render.join("M 1_stack-2.tif"))).unwrap(), s(&fits));
        assert!(stack_of(&s(&render.join("Other.tif"))).unwrap_err().contains("finished render"));
        assert_eq!(stack_of(&s(&fits)).unwrap(), s(&fits));
        let _ = std::fs::remove_dir_all(&shoot);
    }

    /// Mono narrowband through Stretch's preview steps (no StarNet): `ASTRO_NB_DIR=<folder with <t>_Ha/_OIII/_SII
    /// stacks> ASTRO_TEST_OUT=<dir> … -- --ignored --nocapture`. Writes one PNG per palette, and Ha alone.
    #[test]
    #[ignore]
    fn narrowband_previews() {
        let dir = std::env::var("ASTRO_NB_DIR").expect("set ASTRO_NB_DIR");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        // The app sets its data folder at startup; here the cache goes in the output folder.
        crate::mask::set_user_models_dir(PathBuf::from(&out));
        let ha = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.file_stem().map(|s| s.to_string_lossy().ends_with("_Ha")).unwrap_or(false)).expect("an _Ha stack");
        let set = narrowband_set(&ha).expect("the set");
        println!("{set:?}");
        let ha_path = set.ha.clone();
        let save = |name: &str, p: &StretchParams| {
            let (path, p) = effective(&ha_path, p).unwrap();
            let (src, w, h, fw, fh) = source(&path).unwrap();
            let (full, _, _) = full_size(&path).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &p);
            println!("{name}: {:?}", plan.mix);
            let px = apply(&plan, &src, None, w, h, &Geo::whole(w, h, fw, fh), &p);
            let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
            image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}.png")).unwrap();
        };
        let base = StretchParams { gradient: 50.0, preset: "linked".into(), ..Default::default() };
        save("ha-alone", &base);
        let nb = StretchParams { nb_ha: Some(set.ha.clone()), nb_oiii: Some(set.oiii.clone()), nb_sii: set.sii.clone(), ..base.clone() };
        save("hoo", &StretchParams { nb_palette: "hoo".into(), ..nb.clone() });
        save("sho", &StretchParams { nb_palette: "sho".into(), ..nb.clone() });
        save("sho-remove-green", &StretchParams { nb_palette: "sho".into(), nb_green: true, ..nb.clone() });
        save("sho-remove-green-oiii-50", &StretchParams { nb_palette: "sho".into(), nb_green: true, nb_strength: vec![100.0, 50.0, 100.0], ..nb.clone() });
        save("sho-unlinked", &StretchParams { nb_palette: "sho".into(), preset: "unlinked".into(), ..nb.clone() });
        save("sho-unlinked-remove-green", &StretchParams { nb_palette: "sho".into(), nb_green: true, preset: "unlinked".into(), ..nb.clone() });
        save("hoo-unlinked", &StretchParams { nb_palette: "hoo".into(), preset: "unlinked".into(), ..nb.clone() });
        save("sho-hubble", &StretchParams { nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, ..nb.clone() });
        save("sho-hubble-vivid-100", &StretchParams { nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_vivid: 100.0, ..nb.clone() });
        save("sho-hubble-vivid-0", &StretchParams { nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_vivid: 0.0, ..nb.clone() });
        save("sho-strict", &StretchParams { nb_palette: "sho".into(), nb_green: true, nb_blend: false, ..nb.clone() });
        save("hoo-strict", &StretchParams { nb_palette: "hoo".into(), nb_blend: false, ..nb.clone() });
        save("hoo-strict-remove-green", &StretchParams { nb_palette: "hoo".into(), nb_green: true, nb_blend: false, ..nb.clone() });
        save("hoo-remove-green", &StretchParams { nb_palette: "hoo".into(), nb_green: true, ..nb.clone() });
        // One stretch for all (mixed on the linear data, then stretched once), for the comparison.
        save("hoo-one-stretch", &StretchParams { nb_palette: "hoo".into(), nb_one_stretch: true, ..nb.clone() });
        save("sho-remove-green-one-stretch", &StretchParams { nb_palette: "sho".into(), nb_green: true, nb_one_stretch: true, ..nb.clone() });
        if std::env::var("ASTRO_NB_REGISTER").is_ok() {
            save("sho-remove-green-imported", &StretchParams { nb_palette: "sho".into(), nb_green: true, nb_register: true, ..nb });
        }
    }

    /// Every Combine case on one set (Chris, 9 Dec): the preview's steps with StarNet, one PNG each.
    /// `ASTRO_COMBINE_DIR=<folder with <t>_stack (colour) and <t>_Ha/_OIII/_SII> ASTRO_MODELS=<models folder
    /// with starnet2> ASTRO_TEST_OUT=<dir> … combine_cases -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn combine_cases() {
        let dir = std::env::var("ASTRO_COMBINE_DIR").expect("set ASTRO_COMBINE_DIR");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        crate::mask::set_user_models_dir(PathBuf::from(std::env::var("ASTRO_MODELS").expect("set ASTRO_MODELS")));
        assert!(starnet::ready(), "StarNet 2 isn't ready in ASTRO_MODELS");
        let ha = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.file_stem().map(|s| s.to_string_lossy().ends_with("_Ha")).unwrap_or(false)).expect("an _Ha stack");
        let set = narrowband_set(&ha).expect("the set");
        println!("{set:?}");
        let only: Option<String> = std::env::var("ASTRO_ONLY").ok();
        let save = |name: &str, open: &str, p: &StretchParams| {
            if only.as_ref().map(|o| !name.contains(o.as_str())).unwrap_or(false) {
                return;
            }
            let t = std::time::Instant::now();
            let (path, params) = effective(open, p).unwrap();
            let (src, w, h, fw, fh) = source(&path).unwrap();
            let (full, _, _) = full_size(&path).unwrap();
            let ha = params.ha_path.as_ref().map(|hp| ha_small(hp, fw, fh, w, h).unwrap());
            let plan = measure(&src, ha.as_deref().map(|v| &v[..]), w, h, &full, fw, fh, &params);
            if let Some(a) = &plan.add_ha {
                println!("{name}: starlight Ha {:.3} OIII {:?} SII {:?}", a.ha_cont, a.oiii.map(|m| m.cont), a.sii.map(|m| m.cont));
            }
            let geo = Geo::whole(w, h, fw, fh);
            let mut px = apply(&plan, &src, ha.as_deref().map(|v| &v[..]), w, h, &geo, &params);
            let sp = starless_of(open, &path, &params, &|| false).unwrap();
            let (ss, _, _, _, _) = source(&sp).unwrap();
            let sl = starless_applied(&plan, &ss, ha.as_deref().map(|v| &v[..]), w, h, &geo, &params, &px);
            if let Some(st) = broadband_star_layer(&params, false, (w, h)).unwrap() {
                px = with_stars(&sl, &st);
            }
            let px = stars_back(&px, &sl, &params);
            let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
            image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}.png")).unwrap();
            println!("{name}: {:.1} s", t.elapsed().as_secs_f32());
        };
        let rgb = set.rgb.clone().expect("a colour _stack beside the lines");
        let base = StretchParams { gradient: 100.0, bg_ai: std::env::var("ASTRO_NO_GRAXPERT").is_err(), balance: true, preset: "linked".into(), starnet_preview: true, ..Default::default() };
        save("01-broadband", &rgb, &base);
        let nb = StretchParams { nb_ha: Some(set.ha.clone()), nb_oiii: Some(set.oiii.clone()), nb_sii: set.sii.clone(), nb_rgb: Some(rgb.clone()), ..base.clone() };
        save("02-natural", &set.ha, &StretchParams { nb_natural: true, ..nb.clone() });
        save("03-natural-lines-up", &set.ha, &StretchParams { nb_natural: true, nb_strength: vec![150.0, 200.0, 200.0], ..nb.clone() });
        save("04-hoo-broadband-stars", &set.ha, &StretchParams { nb_palette: "hoo".into(), nb_blend: false, ..nb.clone() });
        save("05-sho-broadband-stars", &set.ha, &StretchParams { nb_palette: "sho".into(), ..nb.clone() });
        save("06-sho-line-stars", &set.ha, &StretchParams { nb_palette: "sho".into(), nb_rgb_stars: false, ..nb.clone() });
        save("07-sho-oiii-up", &set.ha, &StretchParams { nb_palette: "sho".into(), nb_strength: vec![100.0, 160.0, 100.0], ..nb.clone() });
        save("08-hubble-broadband-stars", &set.ha, &StretchParams { nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, ..nb.clone() });
        save("09-broadband-plus-oiii", &rgb, &StretchParams { oiii_path: Some(set.oiii.clone()), ..base.clone() });
        save("10-broadband-plus-sii", &rgb, &StretchParams { sii_path: set.sii.clone(), ..base.clone() });
        save("11-broadband-plus-ha-classic", &rgb, &StretchParams { ha_path: Some(set.ha.clone()), ..base.clone() });
        save("12-natural-starlight-out", &set.ha, &StretchParams { nb_natural: true, starlight_out: true, ..nb.clone() });
        save("13-broadband-plus-oiii-starlight-out", &rgb, &StretchParams { oiii_path: Some(set.oiii.clone()), starlight_out: true, ..base.clone() });
        save("14-broadband-plus-ha-starlight-out", &rgb, &StretchParams { ha_path: Some(set.ha.clone()), starlight_out: true, ..base.clone() });
    }

    /// Broadband + HO (Chris, 17 Dec), as Import and merge runs it: the HO lined up onto the broadband stack, split,
    /// and added Natural with Starlight out. `ASTRO_BROAD=<colour stack> ASTRO_HO=<dual-band colour stack>
    /// ASTRO_MODELS=<models folder with starnet2> ASTRO_TEST_OUT=<dir> [ASTRO_NO_ALIGN=1] … broadband_ho_cases --
    /// --ignored --nocapture`. Writes one PNG per case (full size) and prints what was measured.
    #[test]
    #[ignore]
    fn broadband_ho_cases() {
        let broad = std::env::var("ASTRO_BROAD").expect("set ASTRO_BROAD");
        let ho = std::env::var("ASTRO_HO").expect("set ASTRO_HO");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        crate::mask::set_user_models_dir(PathBuf::from(std::env::var("ASTRO_MODELS").expect("set ASTRO_MODELS")));
        let t = std::time::Instant::now();
        let (base_file, ho_file) = if std::env::var("ASTRO_NO_ALIGN").is_ok() {
            (broad.clone(), ho.clone())
        } else {
            let lined = align::stacks(&broad, std::slice::from_ref(&ho)).expect("lined up");
            (lined[0].clone(), lined[1].clone())
        };
        println!("lined up in {:.1} s: {base_file} / {ho_file}", t.elapsed().as_secs_f32());
        let split = ho_split::split(&ho_file).expect("split");
        println!("split: {split:?}");
        {
            let (rgb, w, h) = load_linear(Path::new(&ho_file), 0).unwrap();
            let g = ho_split::grain_of(&rgb.chunks_exact(3).map(|q| q[0]).collect::<Vec<f32>>(), w, h);
            for sm in [false, true] {
                let (mut rg, mut rb) = ho_split::leak_ratios(&rgb, w, h, g, sm);
                let n = rg.len();
                let (a, b) = (ho_split::pct(&mut rg, 20), ho_split::pct(&mut rb, 20));
                let (c, d) = (ho_split::pct(&mut rg, 50), ho_split::pct(&mut rb, 50));
                println!("leak (with stars) smooth {sm}: {n} px, 20th pct {a:.3}/{b:.3}, median {c:.3}/{d:.3}");
            }
            println!("leak (with stars) detail slope: {:?}", ho_split::leak_slope(&rgb, w, h, g));
        }
        let (ha, oiii) = (split.ha.clone(), split.oiii.clone());
        let save = |name: &str, open: &str, p: &StretchParams| {
            let t = std::time::Instant::now();
            let (path, params) = effective(open, p).unwrap();
            let (src, w, h, fw, fh) = source(&path).unwrap();
            let (full, _, _) = full_size(&path).unwrap();
            let hs = params.ha_path.as_ref().map(|hp| ha_small(hp, fw, fh, w, h).unwrap());
            let plan = measure(&src, hs.as_deref().map(|v| &v[..]), w, h, &full, fw, fh, &params);
            if let Some(a) = &plan.add_ha {
                println!("{name}: starlight Ha {:.3} OIII {:?}", a.ha_cont, a.oiii.map(|m| m.cont));
            }
            let geo = Geo::whole(w, h, fw, fh);
            let px = apply(&plan, &src, hs.as_deref().map(|v| &v[..]), w, h, &geo, &params);
            let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
            image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}.png")).unwrap();
            println!("{name}: {w}x{h} {:.1} s", t.elapsed().as_secs_f32());
        };
        let base = StretchParams { gradient: 100.0, bg_ai: std::env::var("ASTRO_NO_GRAXPERT").is_err(), balance: true, preset: "linked".into(), ..Default::default() };
        save("01-broadband", &base_file, &base);
        // Broadband's Vivid (PR 110, stretch.ts BROADBAND_VIVID 1.5): alone and with the HO lines.
        save("01b-broadband-vivid", &base_file, &StretchParams { vivid: 1.5, ..base.clone() });
        let nb = StretchParams { nb_ha: Some(ha.clone()), nb_oiii: Some(oiii.clone()), nb_rgb: Some(base_file.clone()), nb_natural: true, nb_strength: vec![100.0, 100.0, 100.0], ..base.clone() };
        // As the app sends it (stretch.ts): starless lines with their spreads, or (no StarNet) Starlight out.
        let app = if split.starless { StretchParams { line_spread: vec![split.spread[0], split.spread[1], 0.0], ..nb.clone() } } else { StretchParams { starlight_out: true, ..nb.clone() } };
        let app = StretchParams { lines_clean: true, lines_lighten: std::env::var("ASTRO_LIGHTEN").is_ok(), lines_grain: split.grain, ..app };
        // 17 Dec's version (before the clean lines), for the before/after.
        let before = StretchParams { lines_clean: false, ..app.clone() };
        save("02-broadband-plus-ho", &ha, &app);
        save("02v-broadband-plus-ho-vivid", &ha, &StretchParams { vivid: 1.5, ..app.clone() });
        save("02vb-broadband-plus-ho-vivid-half", &ha, &StretchParams { vivid: 1.5, nb_strength: vec![50.0, 50.0, 100.0], ..app.clone() });
        save("02b-broadband-plus-ho-half", &ha, &StretchParams { nb_strength: vec![50.0, 50.0, 100.0], ..app.clone() });
        save("02c-broadband-plus-ho-17dec", &ha, &before);
        // The lines with their stars, Starlight out (the no-StarNet fallback), for comparison.
        if split.starless {
            let l = [ha_with_stars(&ho_file, 0), ha_with_stars(&ho_file, 1)];
            save("03-broadband-plus-ho-lines-with-stars-starlight-out", &l[0], &StretchParams { nb_ha: Some(l[0].clone()), nb_oiii: Some(l[1].clone()), starlight_out: true, ..nb.clone() });
        }
        save("04-ho-alone", &ho_file, &StretchParams { palette: "hoo".into(), ..base.clone() });
    }

    /// Test only: one line of an HO stack with its stars (0 Ha, 1 OIII) as a mono FITS beside the test output.
    fn ha_with_stars(ho: &str, which: usize) -> String {
        let (rgb, w, h) = load_linear(Path::new(ho), 0).unwrap();
        let (ha, o3) = ho_split::lines_of(&rgb, [0.0, 0.0]);
        let out = std::env::temp_dir().join(format!("rapidone-ho-test-{which}.fits"));
        let v = if which == 0 { ha } else { o3 };
        // Bottom row first, as `write_planes` (three equal planes: read back as the same mono line).
        narrowband::write_planes_pub(&out, [&v, &v, &v], w, h, "test line").unwrap();
        note_row_order(&out.to_string_lossy(), false);
        out.to_string_lossy().to_string()
    }

    #[test]
    fn blend_if_top_is_inside() {
        // The default range (to 100%, no feather): a pixel at the very top still takes the line in full.
        assert_eq!(blend_if(1.0, 0.0, 0.0, 1.0, 1.0), 1.0);
        assert_eq!(blend_if(0.5, 0.0, 0.0, 0.8, 0.9), 1.0);
        assert!((blend_if(0.85, 0.0, 0.0, 0.8, 0.9) - 0.5).abs() < 1e-5);
        assert_eq!(blend_if(0.95, 0.0, 0.0, 0.8, 0.9), 0.0);
    }

    #[test]
    fn covered_box_straight_and_tilted() {
        // A w x h frame covered by a bw x bh picture turned by `deg` about its middle.
        let mask = |w: usize, h: usize, bw: f32, bh: f32, deg: f32| -> Vec<f32> {
            let (s, c) = deg.to_radians().sin_cos();
            (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as f32 + 0.5 - w as f32 / 2.0, (i / w) as f32 + 0.5 - h as f32 / 2.0);
                    let (u, v) = (x * c + y * s, y * c - x * s);
                    if u.abs() < bw / 2.0 && v.abs() < bh / 2.0 { 1.0 } else { 0.0 }
                })
                .collect()
        };
        // Straight: the box as always (it may give up a few pixels at the corners), nothing uncovered in it.
        let mut m = vec![0f32; 400 * 300];
        for y in 13..291 {
            m[y * 400 + 21..y * 400 + 387].fill(1.0);
        }
        let (x0, y0, x1, y1) = align::covered(&[&m], 400, 300).expect("a straight picture overlaps");
        assert!(x0 >= 20 && y0 >= 12 && x1 <= 388 && y1 <= 292, "{x0},{y0}..{x1},{y1}");
        assert!((x1 - x0) * (y1 - y0) * 100 > (387 - 21) * (291 - 13) * 90, "{x0},{y0}..{x1},{y1}");
        // Covered everywhere but for a dead pixel: the whole frame.
        let mut m = vec![1f32; 400 * 300];
        m[150 * 400 + 200] = 0.0;
        assert_eq!(align::covered(&[&m], 400, 300), Some((0, 0, 400, 300)));
        // A narrow picture tilted 14 degrees across the frame: a good part of it is kept, and all of it is covered.
        let m = mask(550, 367, 243.0, 432.0, -14.0);
        let (x0, y0, x1, y1) = align::covered(&[&m], 550, 367).expect("a tilted picture still overlaps");
        assert!((x1 - x0) * (y1 - y0) > 550 * 367 / 4, "kept {x0},{y0}..{x1},{y1}");
        let gaps = (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * 550 + x)).filter(|&i| m[i] == 0.0).count();
        assert!(gaps * 100 <= (x1 - x0) * (y1 - y0), "{gaps} uncovered");
        // Nothing covered: no box.
        assert_eq!(align::covered(&[&vec![0f32; 400 * 300]], 400, 300), None);
    }

    #[test]
    fn align_rescale_doubles() {
        // A 4x2 plane doubled: 8x4, the corners kept, a constant plane stays constant.
        let v: Vec<f32> = (0..8).map(|i| i as f32).collect();
        let (r, w, h) = align::rescale(&v, 4, 2, 1, 2.0);
        assert_eq!((w, h), (8, 4));
        assert_eq!(r[0], 0.0);
        assert_eq!(r[w * h - 1], 7.0);
        let (c, _, _) = align::rescale(&[0.3; 12], 3, 4, 1, 0.5);
        assert!(c.iter().all(|x| (x - 0.3).abs() < 1e-6));
    }

    #[test]
    fn ho_grain_own_scale_and_enlarged() {
        // White noise: grain 1. The same noise enlarged 6x (bilinear): several px.
        let (w, h) = (300, 300);
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let v: Vec<f32> = (0..w * h).map(|_| 0.1 + 0.01 * rnd()).collect();
        assert_eq!(ho_split::grain_of(&v, w, h), 1.0);
        let small: Vec<f32> = (0..60 * 60).map(|_| 0.1 + 0.01 * rnd()).collect();
        let (big, bw, bh) = align::rescale(&small, 60, 60, 1, 6.0);
        let g = ho_split::grain_of(&big, bw, bh);
        assert!((3.0..=8.0).contains(&g), "enlarged grain {g}");
    }

    #[test]
    fn ho_leak_measured_and_taken_out() {
        // A 200x100 frame: Ha-only gas on the left 30% whose green and blue carry 0.5x and 0.3x of it, real OIII in its
        // top 10 rows, sky on the right; a little pixel noise everywhere.
        let (w, h) = (200usize, 100usize);
        let mut rgb = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let n = ((i * 7919) % 101) as f32 / 100.0 - 0.5;
                let ha = if x < 60 { 0.2 + 0.1 * (((x * 13 + y * 7) % 17) as f32 / 17.0) } else { 0.0 };
                // OIII inside the Ha, its edges away from Ha's (where the two share an edge, the slope counts the
                // OIII's step as leak: +0.04 here).
                let o3 = if (15..45).contains(&x) && y < 10 { 0.1 } else { 0.0 };
                rgb.extend_from_slice(&[0.05 + ha + 0.001 * n, 0.04 + 0.5 * ha + o3 + 0.001 * n, 0.03 + 0.3 * ha + o3 + 0.001 * n]);
            }
        }
        let leak = ho_split::leak_of(&rgb, w, h, 1.0);
        assert!((leak[0] - 0.5).abs() < 0.03 && (leak[1] - 0.3).abs() < 0.03, "leak {leak:?}");
        let (_, o3) = ho_split::lines_of(&rgb, leak);
        let (gas, sky, oiii) = (o3[50 * w + 30], o3[50 * w + 150], o3[5 * w + 30]);
        // Ha-only gas: no OIII left; real OIII keeps it.
        assert!((gas - sky).abs() < 0.01, "Ha-only {gas} vs sky {sky}");
        assert!(oiii - sky > 0.07, "OIII {}", oiii - sky);
    }

    #[test]
    fn ho_split_lines() {
        // A dual-band pixel: red = Ha; green and blue both OIII, blue twice as noisy (matched to green first).
        let mut rgb = Vec::new();
        for i in 0..4000 {
            let n = ((i * 7919) % 101) as f32 / 100.0 - 0.5;
            let (ha, o3) = if i % 10 == 0 { (0.3, 0.2) } else { (0.0, 0.0) };
            rgb.extend_from_slice(&[0.10 + ha + 0.01 * n, 0.05 + o3 + 0.01 * n, 0.04 + 2.0 * o3 + 0.02 * n]);
        }
        let (ha, o3) = ho_split::lines_of(&rgb, [0.0, 0.0]);
        assert_eq!(ha.len(), 4000);
        // Ha is red as it is.
        assert!((ha[0] - rgb[0]).abs() < 1e-6);
        // OIII sits at green's sky; blue's half weight comes in at green's scale: 0.2 above the sky where OIII is.
        assert!((o3[1] - 0.05).abs() < 0.02, "sky {}", o3[1]);
        assert!((o3[0] - o3[1] - 0.2).abs() < 0.03, "line {}", o3[0] - o3[1]);
    }

    #[test]
    fn starlight_measured_on_stars() {
        // 60 stars in red on a sky with a little noise; the line holds 0.2 of red's starlight plus its own sky.
        let (w, h) = (400usize, 300usize);
        let mut rgb = vec![0.05f32; w * h * 3];
        let mut line = vec![0.02f32; w * h];
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        for i in 0..w * h {
            let n = (rnd() - 0.5) * 0.002;
            rgb[i * 3] += n;
            line[i] += (rnd() - 0.5) * 0.001;
        }
        for k in 0..60 {
            let (cx, cy) = (20 + (k % 10) * 36, 20 + (k / 10) * 45);
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let v = (0.05 + 0.004 * k as f32) * (-((dx * dx + dy * dy) as f32) / 2.0).exp();
                    let i = (cy as i32 + dy) as usize * w + (cx as i32 + dx) as usize;
                    rgb[i * 3] += v;
                    line[i] += 0.2 * v;
                }
            }
        }
        let k = starlight_k(&rgb, &line, 0, w, h).expect("enough stars");
        assert!((k - 0.2).abs() < 0.02, "{k}");
        // Too few stars: nothing measured, so nothing is taken out.
        let blank = vec![0.05f32; w * h * 3];
        assert!(starlight_k(&blank, &vec![0.02; w * h], 0, w, h).is_none());
    }

    #[test]
    fn graxpert_gets_no_empty_pixels() {
        let d = std::env::temp_dir().join(format!("rapidone-nan-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (w, h) = (8usize, 6usize);
        let mut v: Vec<f32> = (0..w * h * 3).map(|i| i as f32 / 200.0).collect();
        v[5] = f32::NAN;
        v[100] = f32::NAN;
        let (a, b) = (d.join("a.fits"), d.join("b.fits"));
        write_fits(&a, &v, w, h, None).unwrap();
        assert!(graxpert::without_nan(&a, &b).unwrap());
        let (x, _, _, _) = crate::astro::read_fits_f32(&a).unwrap();
        let (y, _, _, _) = crate::astro::read_fits_f32(&b).unwrap();
        assert_eq!(x.len(), y.len());
        assert!(y.iter().all(|v| v.is_finite()));
        assert!(x.iter().zip(&y).all(|(p, q)| if p.is_nan() { *q == 0.0 } else { p == q }));
        // Nothing empty: no copy.
        let c = d.join("c.fits");
        write_fits(&c, &vec![0.1; w * h * 3], w, h, None).unwrap();
        assert!(!graxpert::without_nan(&c, &d.join("d.fits")).unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn above_sky_keeps_the_sky() {
        assert_eq!(above_sky(0.0, 1.0), 0.0);
        assert_eq!(above_sky(0.4, 1.0), 0.0);
        assert!((above_sky(2.5, 1.0) - 1.0).abs() < 1e-6);
        assert!(above_sky(1.2, 1.0) > 0.0 && above_sky(1.2, 1.0) < 1.0);
    }

    #[test]
    fn line_names() {
        assert!(has_word("M42_OIII.fits", &["oiii", "o3"]) && has_word("m42-s2.tif", &["sii", "s2"]));
        assert!(!has_word("M42_stack.fits", &["oiii", "o3"]) && !has_word("SIIRIUS.fits", &["sii"]));
    }

    #[test]
    fn mix_matches_and_maps() {
        // Ha, OIII, SII planes: different skies and spreads; after the mix all skies sit at Ha's and SHO puts
        // SII red, Ha green, OIII blue.
        let n = 4000;
        let mut v = Vec::with_capacity(n * 3);
        for i in 0..n {
            let t = (i % 100) as f32 / 100.0;
            v.extend_from_slice(&[0.10 + 0.2 * t, 0.30 + 0.05 * t, 0.05 + 0.1 * t]);
        }
        let p = StretchParams { nb_ha: Some("h".into()), nb_oiii: Some("o".into()), nb_sii: Some("s".into()), nb_palette: "sho".into(), ..Default::default() };
        let m = measure_mix(&v, &p);
        let mut w = v.clone();
        apply_mix(&m, &mut w);
        for (a, b) in v.chunks_exact(3).zip(w.chunks_exact(3)) {
            // Each channel's signal above its sky is scaled to Ha's spread: here all three ramps become Ha's.
            assert!((b[1] - a[0]).abs() < 1e-3, "green = Ha");
            assert!((b[0] - a[0]).abs() < 2e-3 && (b[2] - a[0]).abs() < 2e-3);
        }
        // HOO without SII, and SHO asked for without SII falls back to HOO.
        let p2 = StretchParams { nb_sii: None, ..p.clone() };
        assert!(!p2.nb_sho());
        // Strength 0 leaves a channel out (its plane sits at the sky).
        let p3 = StretchParams { nb_strength: vec![100.0, 0.0, 100.0], ..p };
        let m3 = measure_mix(&v, &p3);
        let mut w3 = v.clone();
        apply_mix(&m3, &mut w3);
        assert!(w3.chunks_exact(3).all(|q| (q[2] - m3.base).abs() < 1e-6));
    }

    #[test]
    fn blended_palette() {
        // A bright star (bright in every filter) stays white, in SHO and HOO.
        for sho in [true, false] {
            let q = blend_px(0.98, 0.97, 0.96, sho);
            assert!(q.iter().all(|v| (v - 0.97).abs() < 0.03), "{q:?}");
        }
        // Ha cloud with weak OIII and SII (stretched sky 0.25): SHO's red leans on Ha, so the cloud isn't one colour.
        let q = blend_px(0.6, 0.27, 0.27, true);
        assert!(q[0] > 0.4 && q[0] > q[2], "{q:?}");
        // Strong OIII: SHO's red is mostly SII, blue is OIII.
        let q = blend_px(0.5, 0.9, 0.3, true);
        assert!((q[0] - 0.3).abs() < 0.05 && (q[2] - 0.9).abs() < 1e-6, "{q:?}");
    }

    #[test]
    fn hubble_colours_gold_and_teal() {
        // Green (Ha-led) goes gold, cyan (OIII-led) teal, red and white stay; brightness kept.
        let mut v = vec![0.2, 0.8, 0.2, 0.2, 0.7, 0.8, 0.8, 0.2, 0.2, 0.9, 0.9, 0.9];
        hubble_colours(&mut v, 50.0);
        assert!(v[0] > v[1] && v[1] > v[2] && (v[0] - 0.8).abs() < 1e-4, "gold {v:?}");
        assert!(v[5] >= v[4] && v[4] > v[3], "teal {v:?}");
        assert!((v[6] - 0.8).abs() < 1e-4 && (v[7] - 0.2).abs() < 1e-4, "red {v:?}");
        assert!(v[9..].iter().all(|x| (x - 0.9).abs() < 1e-6), "white {v:?}");
        // Vivid 0: still gold, half as saturated (brightness kept).
        let mut w = vec![0.2, 0.8, 0.2];
        hubble_colours(&mut w, 0.0);
        assert!((w[0] - 0.8).abs() < 1e-4 && w[0] > w[1] && w[2] > 0.45, "{w:?}");
    }

    #[test]
    fn remove_green_caps_green() {
        let mut v = vec![0.2, 0.9, 0.4, 0.5, 0.1, 0.3];
        remove_green(&mut v);
        assert!((v[1] - 0.3).abs() < 1e-6 && (v[4] - 0.1).abs() < 1e-6);
    }

    /// A one-plane 32-bit FITS (upright plane, written bottom row first) with a FILTER card, for the LRGB tests.
    fn mono_fits_file(path: &Path, v: &[f32], w: usize, h: usize, filter: &str) {
        let cards = [card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "2", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("ROWORDER", "'BOTTOM-UP'", ""), card("FILTER", &format!("'{filter}'"), ""), card("NCOMBINE", "10", "")];
        let mut head = cards.concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        for y in (0..h).rev() {
            for x in &v[y * w..(y + 1) * w] {
                bytes.extend_from_slice(&x.to_be_bytes());
            }
        }
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        std::fs::write(path, bytes).unwrap();
    }

    /// Mono LRGB (Chris, 12 Dec): L fitted to R + G + B and put in as brightness, RGB's colour kept.
    #[test]
    fn lrgb_puts_l_in_keeps_colour() {
        let (w, h) = (64usize, 64usize);
        let n = w * h;
        // A red nebula with a blue core on a grey sky at 0.01 a channel, a little noise (a fixed pattern).
        let noise = |i: usize, k: u32| ((((i as u32).wrapping_mul(2654435761).wrapping_add(k * 97)) >> 8) % 1000) as f32 / 1000.0 - 0.5;
        let neb = |x: usize, y: usize| (-(((x as f32 - 32.0).powi(2) + (y as f32 - 32.0).powi(2)) / 200.0)).exp();
        let (mut r, mut g, mut b) = (vec![0f32; n], vec![0f32; n], vec![0f32; n]);
        let mut l = vec![0f32; n];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let e = neb(x, y);
                r[i] = 0.01 + 0.30 * e + 0.0005 * noise(i, 1);
                g[i] = 0.01 + 0.10 * e + 0.0005 * noise(i, 2);
                b[i] = 0.01 + 0.15 * e * e + 0.0005 * noise(i, 3);
                // L: twice the R + G + B light with its own offset, less noisy.
                l[i] = 0.004 + 2.0 * (r[i] + g[i] + b[i] - 0.0005 * (noise(i, 1) + noise(i, 2) + noise(i, 3))) + 0.0001 * noise(i, 4);
            }
        }
        let (r0, g0, b0) = (r.clone(), g.clone(), b.clone());
        let f = rgb_combine::lrgb(&mut r, &mut g, &mut b, &l).unwrap();
        assert!((f.a - 2.0).abs() < 0.02, "fit slope {}", f.a);
        assert!((f.b - 0.004).abs() < 0.002, "fit offset {}", f.b);
        for i in 0..n {
            // The sum is L, fitted.
            let lf = (l[i] - f.b) / f.a;
            assert!((r[i] + g[i] + b[i] - lf).abs() < 1e-4);
        }
        // In the bright nebula the colour (each channel's share) is the RGB's.
        let c = 32 * w + 32;
        let share = |a: f32, s: f32| a / s;
        assert!((share(r[c], r[c] + g[c] + b[c]) - share(r0[c], r0[c] + g0[c] + b0[c])).abs() < 0.01);
        assert!((share(b[c], r[c] + g[c] + b[c]) - share(b0[c], r0[c] + g0[c] + b0[c])).abs() < 0.01);
        // The sky stays where it was (grey, ~0.01 a channel).
        assert!((r[0] - 0.01).abs() < 0.002 && (b[0] - 0.01).abs() < 0.002, "sky {} {} {}", r[0], g[0], b[0]);
    }

    /// The whole Combine step on files: names, types, the same file back for the same stacks, the folder offer.
    #[test]
    fn rgb_combine_files() {
        let d = std::env::temp_dir().join(format!("rapidone-lrgb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (w, h) = (40usize, 30usize);
        let plane = |k: f32| -> Vec<f32> { (0..w * h).map(|i| 0.01 + k * ((i % w) as f32 / w as f32)).collect() };
        let names = [("M42_Red.fits", "Red", 0.3f32), ("M42_Green.fits", "Green", 0.2), ("M42_Blue.fits", "Blue", 0.1), ("M42_Lum.fits", "L", 1.2)];
        for (f, filt, k) in names {
            mono_fits_file(&d.join(f), &plane(k), w, h, filt);
        }
        // Named by the filter in the file name or its FILTER card.
        mono_fits_file(&d.join("frame0001.fits"), &plane(0.1), w, h, "Blue");
        assert_eq!(stack_kind(&d.join("frame0001.fits")).as_deref(), Some("b"));
        let _ = std::fs::remove_file(d.join("frame0001.fits"));
        let p = |f: &str| d.join(f).to_string_lossy().to_string();
        assert_eq!(stack_kind(&d.join("M42_Red.fits")).as_deref(), Some("r"));
        assert_eq!(stack_kind(&d.join("M42_Green.fits")).as_deref(), Some("g"));
        assert_eq!(stack_kind(&d.join("M42_Blue.fits")).as_deref(), Some("b"));
        assert_eq!(stack_kind(&d.join("M42_Lum.fits")).as_deref(), Some("l"));
        let rgb = rgb_combine::combine(&p("M42_Red.fits"), &p("M42_Green.fits"), &p("M42_Blue.fits"), None, &p("M42_Red.fits")).unwrap();
        assert!(rgb.ends_with("M42_RGB.fits"), "{rgb}");
        let (v, rw, rh) = load_linear(Path::new(&rgb), 0).unwrap();
        assert_eq!((rw, rh), (w, h));
        // Upright and in R, G, B order: the top-right pixel of each plane.
        let i = w - 1;
        assert!((v[i * 3] - plane(0.3)[i]).abs() < 1e-6 && (v[i * 3 + 1] - plane(0.2)[i]).abs() < 1e-6 && (v[i * 3 + 2] - plane(0.1)[i]).abs() < 1e-6);
        assert_eq!(stack_kind(Path::new(&rgb)).as_deref(), Some("rgb"));
        let lrgb = rgb_combine::combine(&p("M42_Red.fits"), &p("M42_Green.fits"), &p("M42_Blue.fits"), Some(&p("M42_Lum.fits")), &p("M42_Red.fits")).unwrap();
        assert!(lrgb.ends_with("M42_LRGB.fits"), "{lrgb}");
        // The same stacks again: the same file, not a "-2".
        assert_eq!(rgb_combine::combine(&p("M42_Red.fits"), &p("M42_Green.fits"), &p("M42_Blue.fits"), Some(&p("M42_Lum.fits")), &p("M42_Red.fits")).unwrap(), lrgb);
        // Renders are named after the target.
        assert_eq!(target_of("M42_LRGB"), "M42");
        // Opening the R stack offers the others with their types; opening the LRGB file doesn't offer its parts.
        let offered = astro_folder_stacks(p("M42_Red.fits"));
        let kinds: Vec<(String, Option<String>)> = offered.iter().map(|o| (Path::new(&o.path).file_name().unwrap().to_string_lossy().to_string(), o.kind.clone())).collect();
        assert!(kinds.contains(&("M42_Lum.fits".into(), Some("l".into()))), "{kinds:?}");
        assert!(kinds.contains(&("M42_LRGB.fits".into(), Some("rgb".into()))), "{kinds:?}");
        let from_lrgb = astro_folder_stacks(lrgb.clone());
        assert!(from_lrgb.iter().all(|o| !o.path.contains("_Red") && !o.path.contains("_Lum")), "{from_lrgb:?}");
        // A different size is turned away with a plain message.
        mono_fits_file(&d.join("M42_Blue-small.fits"), &vec![0.01; 20 * 10], 20, 10, "Blue");
        let e = rgb_combine::combine(&p("M42_Red.fits"), &p("M42_Green.fits"), &p("M42_Blue-small.fits"), None, &p("M42_Red.fits")).unwrap_err();
        assert!(e.contains("must line up"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn narrowband_set_by_name() {
        let d = std::env::temp_dir().join(format!("rapidone-nbset-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in ["M16_Ha.fits", "M16_OIII.fits", "M16_SII.fits", "M16_Ha-2.fits", "M16_OIII-2.fits", "M42_stack.fits", "M42_Ha.fits"] {
            std::fs::write(d.join(f), b"").unwrap();
        }
        let s = narrowband_set(&d.join("M16_OIII.fits")).unwrap();
        assert!(s.ha.ends_with("M16_Ha.fits") && s.oiii.ends_with("M16_OIII.fits") && s.sii.as_deref().unwrap().ends_with("M16_SII.fits"));
        let s2 = narrowband_set(&d.join("M16_Ha-2.fits")).unwrap();
        assert!(s2.ha.ends_with("M16_Ha-2.fits") && s2.oiii.ends_with("M16_OIII-2.fits") && s2.sii.is_none());
        // Colour + Ha is not a narrowband set.
        assert!(narrowband_set(&d.join("M42_Ha.fits")).is_none());
        // A colour "_stack" beside Ha and OIII comes with the set as its broadband stack (empty files read as
        // not mono, as a colour stack would).
        std::fs::write(d.join("M16_stack.fits"), b"").unwrap();
        assert!(narrowband_set(&d.join("M16_Ha.fits")).unwrap().rgb.unwrap().ends_with("M16_stack.fits"));
        assert!(narrowband_set(&d.join("M16_Ha-2.fits")).unwrap().rgb.is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The rotate buttons: turned as `image`'s own rotations, and the zoomed part cut from the unturned picture,
    /// then turned, is the same pixels as that part of the whole turned picture, whichever the turn.
    #[test]
    fn quarter_turns() {
        let (w, h) = (7usize, 5usize);
        let v: Vec<f32> = (0..w * h * 3).map(|i| i as f32).collect();
        let img = image::Rgb32FImage::from_raw(w as u32, h as u32, v.clone()).unwrap();
        for q in 0..4u8 {
            let want = match q {
                1 => image::imageops::rotate90(&img),
                2 => image::imageops::rotate180(&img),
                3 => image::imageops::rotate270(&img),
                _ => img.clone(),
            };
            let (whole, tw, th) = turned(v.clone(), w, h, q);
            assert_eq!((tw as u32, th as u32), want.dimensions());
            assert_eq!(&whole, want.as_raw(), "turn {q}");
            // Each part on screen, in whole pixels of the picture as shown.
            for (l, t, r, b) in [(0, 0, tw, th), (1, 2, 3, 5), (2, 0, 5, 1), (tw - 1, th - 1, tw, th)] {
                let rect = [l as f64 / tw as f64, t as f64 / th as f64, r as f64 / tw as f64, b as f64 / th as f64];
                let (x0, y0, cw, ch) = unturned_part(rect, w, h, q);
                let part: Vec<f32> = (y0..y0 + ch).flat_map(|y| v[(y * w + x0) * 3..(y * w + x0 + cw) * 3].to_vec()).collect();
                let (part, pw, ph) = turned(part, cw, ch, q);
                // The part as asked for (rounding may take in a pixel more, never fewer).
                let (l0, t0) = ((rect[0] * tw as f64).floor() as usize, (rect[1] * th as f64).floor() as usize);
                assert!(l0 <= l && t0 <= t && l0 + pw >= r && t0 + ph >= b, "turn {q}");
                let cut: Vec<f32> = (t0..t0 + ph).flat_map(|y| whole[(y * tw + l0) * 3..(y * tw + l0 + pw) * 3].to_vec()).collect();
                assert_eq!(part, cut, "turn {q}, part {l},{t},{r},{b}");
            }
        }
    }

    /// Several asks for the same blend at once (preview, zoom, thumbnails) all succeed (Chris, 8 Dec: "file not
    /// found" under Gradient). With one shared temporary name this failed for all but one.
    #[test]
    fn same_blend_asked_at_once() {
        let dir = std::env::temp_dir().join(format!("rapidone-blend-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("models")).unwrap();
        crate::mask::set_user_models_dir(dir.join("models"));
        let (w, h) = (256usize, 192usize);
        let a: Vec<f32> = (0..w * h * 3).map(|i| (i % 97) as f32 / 97.0).collect();
        let b: Vec<f32> = (0..w * h * 3).map(|i| (i % 89) as f32 / 89.0).collect();
        let (pa, pb) = (dir.join("a.fits"), dir.join("b.fits"));
        write_fits(&pa, &a, w, h, None).unwrap();
        write_fits(&pb, &b, w, h, None).unwrap();
        let (sa, sb) = (pa.to_string_lossy().to_string(), pb.to_string_lossy().to_string());
        let threads: Vec<_> = (0..6)
            .map(|_| {
                let (sa, sb) = (sa.clone(), sb.clone());
                std::thread::spawn(move || graxpert::blend(&sa, &sb, 0.5))
            })
            .collect();
        let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        for r in &results {
            assert!(r.is_ok(), "{r:?}");
        }
        assert!(Path::new(results[0].as_ref().unwrap()).is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Lab pictures for the Deblur rebuild (9 Dec): a stack as Stretch loads it, GraXpert-denoised at half
    /// strength, and the denoised one's linear starless copy, each written as three planes (top row first)
    /// into `LAB_OUT`. `LAB_STACK=<fits> LAB_OUT=<folder> LAB_MODELS=<a models folder of its own> … --ignored`.
    #[test]
    #[ignore]
    fn lab_layers() {
        let (Ok(stack), Ok(out), Ok(models)) = (std::env::var("LAB_STACK"), std::env::var("LAB_OUT"), std::env::var("LAB_MODELS")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let name = Path::new(&stack).file_stem().unwrap().to_string_lossy().to_string();
        let save = |tag: &str, path: &str| {
            let (rgb, w, h) = load_linear(Path::new(path), 0).unwrap();
            let mut head = [card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", "")].concat();
            head.push_str(&format!("{:<80}", "END"));
            while head.len() % 2880 != 0 {
                head.push(' ');
            }
            let mut bytes = head.into_bytes();
            for c in 0..3 {
                for v in rgb.iter().skip(c).step_by(3) {
                    bytes.extend_from_slice(&v.to_be_bytes());
                }
            }
            while bytes.len() % 2880 != 0 {
                bytes.push(0);
            }
            std::fs::write(Path::new(&out).join(format!("{name}_{tag}.fits")), bytes).unwrap();
        };
        save("orig", &stack);
        let t = std::time::Instant::now();
        let strength: f32 = std::env::var("LAB_STRENGTH").ok().and_then(|v| v.parse().ok()).unwrap_or(0.5);
        let den = graxpert::denoise(&stack, strength).unwrap();
        note_row_order(&den, rows_top_down(Path::new(&stack)));
        println!("{name}: denoise {:.1?}", t.elapsed());
        save(&format!("den{}", (strength * 100.0).round() as u32), &den);
        if std::env::var("LAB_DENOISE_ONLY").is_ok() {
            return;
        }
        let t = std::time::Instant::now();
        let sl = stars::linear(&den, &StretchParams::default(), &|| false).unwrap();
        println!("{name}: StarNet linear {:.1?}", t.elapsed());
        save(&format!("starless{}", (strength * 100.0).round() as u32), &sl);
        let t = std::time::Instant::now();
        let sl0 = stars::linear(&stack, &StretchParams::default(), &|| false).unwrap();
        println!("{name}: StarNet linear on the stack as it is {:.1?}", t.elapsed());
        save("starless0", &sl0);
    }

    /// Deblur as a step of Stretch, on a real stack: `DEBLUR_TEST_STACK=<a stack's FITS> … -- --ignored
    /// --nocapture`. Its results go in a folder of their own (not the app's cache); the stack is only read.
    #[test]
    #[ignore]
    fn deblur_in_stretch() {
        let Ok(stack) = std::env::var("DEBLUR_TEST_STACK") else { return };
        // StarNet's model has to be there: `LAB_MODELS=<a models folder with starnet2 in it>` (its caches go
        // there too, not in the app's).
        let Ok(models) = std::env::var("LAB_MODELS") else { return };
        let dir = PathBuf::from(models);
        crate::mask::set_user_models_dir(dir.clone());
        assert!(starnet::ready(), "StarNet isn't in LAB_MODELS");
        let off = StretchParams::default();
        let (same, _) = effective(&stack, &off).unwrap();
        assert_eq!(same, stack, "both at 0: the stack itself, untouched");
        let widths = |path: &str| {
            let (rgb, w, h) = load_linear(Path::new(path), 0).unwrap();
            let p: [Vec<f32>; 3] = std::array::from_fn(|c| rgb.iter().skip(c).step_by(3).copied().collect());
            let lum: Vec<f32> = (0..w * h).map(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0).collect();
            let stars = crate::deblur::find_stars([&p[0], &p[1], &p[2]], w, h);
            let m = crate::deblur::PsfMap::measure(&stars, [&p[0], &p[1], &p[2], &lum], w, h).expect("stars").overall[3];
            let noise = crate::deblur::level_noise(&p[1], w, h).1;
            (w, h, m.fa, m.fb, noise)
        };
        let before = widths(&stack);
        let t = std::time::Instant::now();
        let starless = stars::linear(&stack, &off, &|| false).unwrap();
        println!("star separation (kept from then on) {:.2?}", t.elapsed());
        let t = std::time::Instant::now();
        let on = StretchParams { deblur_stars: 100.0, ..Default::default() };
        let (first, q) = effective(&stack, &on).unwrap();
        let first_time = t.elapsed();
        assert_ne!(first, stack);
        assert_eq!(q.deblur_stars, 100.0);
        let report = astro_deblur_report().expect("a report");
        assert!(report.error.is_none(), "{:?}", report.error);
        let after = widths(&first);
        let t = std::time::Instant::now();
        let half = StretchParams { deblur_stars: 50.0, ..Default::default() };
        let (second, _) = effective(&stack, &half).unwrap();
        let second_time = t.elapsed();
        let mid = widths(&second);
        let t = std::time::Instant::now();
        let (again, _) = effective(&stack, &on).unwrap();
        let again_time = t.elapsed();
        assert_eq!(again, first, "the same settings: the kept file");
        // Its starless copy is the one already made: no second separation, whatever the strength.
        for f in [&first, &second] {
            assert_eq!(starless_of(&stack, f, &q, &|| true).unwrap(), starless);
        }
        if let Ok(out) = std::env::var("LAB_OUT") {
            let (rgb, w, h) = load_linear(Path::new(&first), 0).unwrap();
            let planes: Vec<Vec<f32>> = (0..3).map(|c| rgb.iter().skip(c).step_by(3).copied().collect()).collect();
            let mut bytes = format!("{:<80}{:<80}{:<80}{:<80}{:<80}{:<80}{:<80}", "SIMPLE  =                    T", "BITPIX  =                  -32", "NAXIS   =                    3", format!("NAXIS1  = {w:>20}"), format!("NAXIS2  = {h:>20}"), "NAXIS3  =                    3", "END").into_bytes();
            bytes.resize(2880, b' ');
            for p in &planes {
                for v in p {
                    bytes.extend_from_slice(&v.to_be_bytes());
                }
            }
            std::fs::write(out, bytes).unwrap();
        }
        println!("{report:?}");
        println!("first run {first_time:.2?}, other strengths {second_time:.2?}, same again {again_time:.2?}");
        println!("stars (long x short, px) and green noise: before {:.2} x {:.2}, {:.5}; stars 50 {:.2} x {:.2}, {:.5}; both 100 {:.2} x {:.2}, {:.5}", before.2, before.3, before.4, mid.2, mid.3, mid.4, after.2, after.3, after.4);
        assert_eq!((before.0, before.1), (after.0, after.1));
        assert!(after.2 < before.2 && mid.2 < before.2 && mid.2 > after.2, "stars tighten with the slider");
        // (The grain may not grow. This measure can fall on a field crowded with faint stars, where it is
        // mostly their light, as they shrink: 33% on a Pacman stack whose sky between stars changed by under one noise.)
        assert!(after.4 / before.4 - 1.0 < 0.08, "noise {} -> {}", before.4, after.4);
        // The whole of Stretch after it still runs (the preview's steps on the deblurred picture).
        let (src, w, h, fw, fh) = source(&first).unwrap();
        let (full, _, _) = full_size(&first).unwrap();
        let plan = measure(&src, None, w, h, &full, fw, fh, &q);
        let out = apply(&plan, &src, None, w, h, &Geo::whole(w, h, fw, fh), &q);
        assert!(out.iter().all(|v| v.is_finite()));
    }

    /// The move to Edit on a COPY of a stack: `ASTRO_TEST_COPY=<copied tif> … -- --ignored`.
    #[test]
    fn fits_folder_names() {
        let d = std::env::temp_dir().join(format!("rapidone-fitsdir-{}", std::process::id()));
        for (stem, want) in [("M 45_stack", "M 45_stacked"), ("M 45_Ha", "M 45_stacked"), ("M 45_stack-2", "M 45_stacked"), ("final", "final_stacked")] {
            assert_eq!(fits_dir(&d, stem).unwrap().file_name().unwrap().to_string_lossy(), want);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A FITS shown as the library and Edit show it: `ASTRO_TEST_FRAME=<tif> ASTRO_TEST_OUT=<dir> … -- --ignored`.
    #[test]
    #[ignore]
    fn fits_in_library() {
        let f = std::env::var("ASTRO_TEST_FRAME").expect("set ASTRO_TEST_FRAME");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        let (lin, w, h) = load_linear(Path::new(&f), 0).unwrap();
        let fp = format!("{out}/lib.fits");
        write_fits(Path::new(&fp), &lin, w, h, None).unwrap();
        let t = std::time::Instant::now();
        let img = fits_display(Path::new(&fp)).unwrap();
        println!("fits_display {}x{} in {:?}", img.width(), img.height(), t.elapsed());
        let found = crate::library::find_photos(Path::new(&out)).unwrap();
        assert!(found.iter().any(|p| p.raw_path.ends_with("lib.fits")));
        img.resize(400, 400, image::imageops::FilterType::Triangle).to_rgb8().save(format!("{out}/lib_fits.jpg")).unwrap();
        let _ = std::fs::remove_file(&fp);
    }

    #[test]
    fn ha_names() {
        assert!(is_ha_name("M42_Ha.tif"));
        assert!(is_ha_name("M42 H-alpha.fits"));
        assert!(is_ha_name("ha.fit"));
        assert!(!is_ha_name("M42_stack.tif"));
        assert!(!is_ha_name("Halo.tif"));
        assert!(!is_ha_name("shark.fits"));
    }

    #[test]
    #[ignore]
    fn render_copy() {
        let f = std::env::var("ASTRO_TEST_COPY").expect("set ASTRO_TEST_COPY");
        let t = std::time::Instant::now();
        let p = StretchParams { gradient: 80.0, balance: true, denoise: 30.0, ..Default::default() };
        let r = render(&f, &p).unwrap();
        println!("{:?} in {:?}", r, t.elapsed());
    }

    /// Add Ha with a made-up Ha stack (the red channel plus a soft "nebula" glow), to see each control:
    /// `ASTRO_TEST_FRAME=<tif> ASTRO_TEST_OUT=<dir> … -- --ignored`.
    #[test]
    #[ignore]
    fn add_ha_controls() {
        use base64::Engine as _;
        let f = std::env::var("ASTRO_TEST_FRAME").expect("set ASTRO_TEST_FRAME");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        let (full, fw, fh) = full_size(&f).unwrap();
        let mut ha = vec![0f32; full.len()];
        for y in 0..fh {
            for x in 0..fw {
                let (dx, dy) = (x as f32 / fw as f32 - 0.55, y as f32 / fh as f32 - 0.45);
                let glow = 0.02 * (-(dx * dx + dy * dy) / 0.02).exp();
                let i = (y * fw + x) * 3;
                let v = full[i] + glow;
                ha[i] = v;
                ha[i + 1] = v;
                ha[i + 2] = v;
            }
        }
        let hp = format!("{out}/fake_ha.fits");
        write_fits(Path::new(&hp), &ha, fw, fh, None).unwrap();
        // write_fits stores rows bottom-up and load_linear's FITS path turns them upright again.
        let (src, w, h, fw, fh) = source(&f).unwrap();
        let base = StretchParams { gradient: 100.0, balance: true, ..Default::default() };
        for (name, p) in [
            ("ha_off", base.clone()),
            ("ha_classic", StretchParams { ha_path: Some(hp.clone()), ..base.clone() }),
            ("ha_lighten_detail", StretchParams { ha_path: Some(hp.clone()), ha_mode: "lighten".into(), ha_strength: 100.0, ha_detail: 60.0, ..base.clone() }),
            ("ha_noprotect", StretchParams { ha_path: Some(hp.clone()), ha_protect: 0.0, ha_strength: 100.0, ..base.clone() }),
        ] {
            // Through `effective`, which makes the lines file Add Ha reads (Ha, OIII, SII planes).
            let (_, p) = effective(&f, &p).unwrap();
            let hs = p.ha_path.as_ref().map(|lp| ha_small(lp, fw, fh, w, h).unwrap());
            let plan = measure(&src, hs.as_deref().map(|v| &v[..]), w, h, &full, fw, fh, &p);
            let o = apply(&plan, &src, hs.as_deref().map(|v| &v[..]), w, h, &Geo::whole(w, h, fw, fh), &p);
            let url = encode(&o, w, h, 800).unwrap().0;
            std::fs::write(format!("{out}/{name}.jpg"), base64::engine::general_purpose::STANDARD.decode(url.split(',').next_back().unwrap()).unwrap()).unwrap();
        }
        let _ = std::fs::remove_file(&hp);
    }

    /// The chain on a real stack, and a 100% crop against the same place in the full render:
    /// `ASTRO_TEST_FRAME=<tif> ASTRO_TEST_OUT=<dir> … -- --ignored`.
    #[test]
    #[ignore]
    fn stretch_chain() {
        use base64::Engine as _;
        let f = std::env::var("ASTRO_TEST_FRAME").expect("set ASTRO_TEST_FRAME");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        let save = |name: &str, url: &str| std::fs::write(format!("{out}/{name}.jpg"), base64::engine::general_purpose::STANDARD.decode(url.split(',').next_back().unwrap()).unwrap()).unwrap();
        let (src, w, h, fw, fh) = source(&f).unwrap();
        for (name, p) in [
            ("plain", StretchParams::default()),
            ("balanced", StretchParams { gradient: 100.0, balance: true, ..Default::default() }),
            ("denoised", StretchParams { gradient: 100.0, balance: true, denoise: 60.0, ..Default::default() }),
        ] {
            let t = std::time::Instant::now();
            let (full, _, _) = full_size(&f).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &p);
            let o = apply(&plan, &src, None, w, h, &Geo::whole(w, h, fw, fh), &p);
            save(name, &encode(&o, w, h, 1600).unwrap().0);
            println!("{name} {:?}", t.elapsed());
        }
        // A 100% crop vs the full render's same pixels: they must agree.
        let p = StretchParams { gradient: 100.0, balance: true, denoise: 60.0, ..Default::default() };
        let (full, fw, fh) = full_size(&f).unwrap();
        let plan = measure(&src, None, w, h, &full, fw, fh, &p);
        let all = apply(&plan, &full, None, fw, fh, &Geo::whole(fw, fh, fw, fh), &p);
        let (x0, y0, cw, ch) = (900usize, 1700usize, 400usize, 400usize);
        let mut crop = vec![0f32; cw * ch * 3];
        for y in 0..ch {
            let from = ((y0 + y) * fw + x0) * 3;
            crop[y * cw * 3..(y + 1) * cw * 3].copy_from_slice(&full[from..from + cw * 3]);
        }
        let geo = Geo { x0: x0 as f64 / fw as f64, y0: y0 as f64 / fh as f64, sx: 1.0 / fw as f64, sy: 1.0 / fh as f64, scale: 1.0, full_long: fw.max(fh) as f32 };
        let c = apply(&plan, &crop, None, cw, ch, &geo, &p);
        let mut worst = 0f32;
        for y in 20..ch - 20 {
            for x in 20..cw - 20 {
                for k in 0..3 {
                    worst = worst.max((c[(y * cw + x) * 3 + k] - all[((y0 + y) * fw + x0 + x) * 3 + k]).abs());
                }
            }
        }
        save("crop100", &encode(&c, cw, ch, 400).unwrap().0);
        println!("crop vs full render, worst difference (away from the crop's edge): {worst}");
    }

    /// Highlight protection: a lift changes nothing up to `EASE_FROM`, never reaches white below the top, keeps the
    /// order of brightnesses, has no step where the easing starts, and no lift means no change.
    #[test]
    fn lifts_ease_into_white() {
        let xs: Vec<f32> = (0..=1000).map(|i| i as f32 / 1000.0).collect();
        for k in [1.0f32, 1.2, 1.5, 1.74, 2.0] {
            for sky in [0.072f32, 0.12, 0.168] {
                let mut last = -1.0;
                for &x in &xs {
                    let y = lift_above(x, sky, k);
                    let straight = if x > sky { sky + k * (x - sky) } else { x };
                    if straight <= EASE_FROM || k == 1.0 {
                        assert!((y - straight).abs() < 1e-6, "k {k} x {x}: {y}, not {straight}");
                    }
                    assert!(y > last && (x == 0.0 || y - last < 0.0021), "k {k} x {x}: {last} then {y}");
                    assert!(x >= 1.0 || y < 1.0, "k {k} x {x} is white");
                    last = y;
                }
                assert!((last - 1.0).abs() < 1e-6);
            }
        }
        // Whites, on a plain stretch and on a finished HOO: up keeps every step apart; 0 and down are as before.
        let grey: Vec<f32> = xs.iter().flat_map(|&x| [x; 3]).collect();
        for w in [0.0f32, 25.0, 50.0, 75.0, 100.0] {
            for v in [stretch_with_levels(&Stretch::None, &grey, 50.0, 50.0, w), done_levels(&grey, 0.12, 50.0, 50.0, w)] {
                let g = slider_white_gain(w);
                for (i, q) in v.chunks_exact(3).enumerate() {
                    assert!(i == 0 || q[0] > v[i * 3 - 3], "Whites {w}: step {i} lost");
                    if g <= 1.0 || xs[i] * g < EASE_FROM {
                        assert!((q[0] - xs[i] * g).abs() < 1e-4, "Whites {w}: {} at {}", q[0], xs[i]);
                    }
                }
            }
        }
        // The mono lines' mix: the lift eases, a line at x1 is left as recorded.
        let m = Mix { med: [0.25; 3], k: [1.5, 1.0, 1.0], base: 0.25, sho: true, blend: false, above_only: true };
        let mut v = grey.clone();
        apply_mix(&m, &mut v);
        for (i, q) in v.chunks_exact(3).enumerate().skip(1) {
            assert!(q[1] > v[i * 3 - 2] && q[1] <= 1.0 + 1e-6, "Ha step {i} lost");
            assert!((q[2] - xs[i]).abs() < 1e-6, "OIII changed at {}", xs[i]);
        }
    }

    /// HOO / Hubble (`hoo::make`): nothing clipped in a bright Ha cloud, the sky neutral, Hubble's Ha gold.
    #[test]
    fn hoo_standard_no_clipping() {
        let (w, h) = (256usize, 256usize);
        let mut rng = 12345u32;
        let mut noise = || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        let mut rgb = vec![0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let d = (((x as f32 - 100.0).powi(2) + (y as f32 - 128.0).powi(2)).sqrt() / 15.0).min(3.0);
                let ha = 0.04 * (-d * d).exp();
                let i = (y * w + x) * 3;
                rgb[i] = 0.02 + ha + noise() * 0.002;
                rgb[i + 1] = 0.02 + 0.18 * ha + noise() * 0.002;
                rgb[i + 2] = 0.02 + 0.08 * ha + noise() * 0.002;
            }
        }
        let prep = hoo::prepare(&rgb);
        // "StarNet": no stars to take off.
        let sl = prep.stretched.clone();
        for hubble in [false, true] {
            let out = hoo::make(&prep, &sl, w, h, 0.12, hubble, [1.0, 1.6], hoo::saturation(0.0), None).unwrap().0;
            let px = |x: usize, y: usize| { let i = (y * w + x) * 3; [out[i], out[i + 1], out[i + 2]] };
            let cloud = px(100, 128);
            let sky = px(230, 230);
            assert!(cloud[1] > 0.02 && cloud[2] > 0.02, "green/blue clipped in the cloud: {cloud:?}");
            assert!((sky[0] - sky[1]).abs() < 0.06 && (sky[1] - sky[2]).abs() < 0.06, "sky {sky:?}");
            if hubble {
                assert!(cloud[1] > cloud[2], "Hubble's Ha should lean gold: {cloud:?}");
            } else {
                assert!(cloud[0] > cloud[1], "HOO's Ha should be red: {cloud:?}");
            }
        }
    }

    /// Row order from a header: ROWORDER first, then a plate solution's handedness, then Seestar/Dwarf by name.
    #[test]
    fn row_order_from_header() {
        let mut h = std::collections::BTreeMap::new();
        assert_eq!(header_top_down(&h), None);
        // A Dwarf stack's own plate solution (Veil sample, 9 Dec): mirrored read bottom-first, so top-first.
        for (k, v) in [("CD1_1", "-0.00031213447534"), ("CD1_2", "-0.000255310249892"), ("CD2_1", "0.000255324643804"), ("CD2_2", "-0.000312172710034")] {
            h.insert(k.to_string(), v.to_string());
        }
        assert_eq!(header_top_down(&h), Some(true));
        // North up, east left, bottom row first (the FITS standard): CD1_1 < 0, CD2_2 > 0.
        h.insert("CD1_2".into(), "0".into());
        h.insert("CD2_1".into(), "0".into());
        h.insert("CD2_2".into(), "0.0003".into());
        assert_eq!(header_top_down(&h), Some(false));
        h.insert("ROWORDER".into(), "'TOP-DOWN'".into());
        assert_eq!(header_top_down(&h), Some(true));
        let mut d = std::collections::BTreeMap::new();
        d.insert("TELESCOP".to_string(), "'Draco   '".to_string());
        assert_eq!(header_top_down(&d), Some(true));
    }


    /// A bare "LP" filter counts as dual-band only from a Seestar.
    #[test]
    fn lp_is_dual_band_only_from_a_seestar() {
        let mut h = std::collections::BTreeMap::new();
        assert!(!names_seestar(&h));
        h.insert("TELESCOP".to_string(), "'S30 Pro_5713c04b'".to_string());
        assert!(names_seestar(&h));
        h.insert("TELESCOP".to_string(), "Optolong L-Pro on RedCat".to_string());
        assert!(!names_seestar(&h));
        h.insert("CREATOR".to_string(), "ZWO Seestar S50".to_string());
        assert!(names_seestar(&h));
    }

    /// An SHO already mapped to colour (SII red, Ha green, OIII blue) is read back as the lines Ha, OIII, SII.
    #[test]
    fn premapped_sho_planes() {
        let root = std::env::temp_dir().join(format!("rapidone-premapped-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        crate::mask::set_user_models_dir(root.join("models"));
        let (w, h) = (4usize, 3usize);
        // Red 0.1 (SII), green 0.5 (Ha), blue 0.3 (OIII); the top row a little brighter, to see it stays on top.
        let px = |c: usize, y: usize| [0.1f32, 0.5, 0.3][c] + if y == 0 { 0.05 } else { 0.0 };
        let mut head = [card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", ""), card("ROWORDER", "'TOP-DOWN'", "")].concat();
        head.push_str(&format!("{:<80}", "END"));
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut b = head.into_bytes();
        for c in 0..3 {
            for y in 0..h {
                for _ in 0..w {
                    b.extend_from_slice(&px(c, y).to_be_bytes());
                }
            }
        }
        while b.len() % 2880 != 0 {
            b.push(0);
        }
        let f = root.join("sho.fits");
        std::fs::write(&f, b).unwrap();
        let (src, _, _) = load_linear(&f, 0).unwrap();
        let out = narrowband::premapped_file(&f.to_string_lossy()).unwrap();
        let (lines, lw, lh) = load_linear(Path::new(&out), 0).unwrap();
        assert_eq!((lw, lh), (w, h));
        for i in 0..w * h {
            assert!((lines[i * 3] - src[i * 3 + 1]).abs() < 1e-6, "Ha from green");
            assert!((lines[i * 3 + 1] - src[i * 3 + 2]).abs() < 1e-6, "OIII from blue");
            assert!((lines[i * 3 + 2] - src[i * 3]).abs() < 1e-6, "SII from red");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An HO colour stack through the dual-band method (Dual band to Hubble, HOO) at OIII lifts 1.0 / 1.6:
    /// `LAB_MODELS`, `HO_FILE`, `ASTRO_TEST_OUT`.
    #[test]
    #[ignore]
    fn ho_lab() {
        let (Ok(models), Ok(f), Ok(out)) = (std::env::var("LAB_MODELS"), std::env::var("HO_FILE"), std::env::var("ASTRO_TEST_OUT")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        for (name, pal, oiii, vivid) in [("hubble-oiii16", "hubble", 1.6f32, 0.0f32), ("hoo-oiii16", "hoo", 1.6, 0.0), ("hubble-oiii10", "hubble", 1.0, 0.0), ("hoo-oiii10", "hoo", 1.0, 0.0), ("hubble-oiii10-vivid50", "hubble", 1.0, 50.0), ("hoo-oiii10-vivid50", "hoo", 1.0, 50.0)] {
            let boost = std::env::var("HO_BOOST").map(|v| v != "0").unwrap_or(true);
            let q = StretchParams { preset: "linked".into(), palette: pal.into(), oiii: oiii, ha_lift: 1.0, hoo_vivid: vivid, hoo_boost: boost, ..Default::default() };
            let (eff, q) = effective(&f, &q).unwrap();
            let (src, w, h, fw, fh) = source(&eff).unwrap();
            let (full, _, _) = full_size(&eff).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &q);
            let px = apply(&plan, &src, None, w, h, &Geo::whole(w, h, fw, fh), &q);
            let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
            image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}.png")).unwrap();
        }
    }

    /// The other stacks Stretch would offer beside a stack: `FOLDER_OF=<fits>` (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn folder_stacks_lab() {
        let Ok(f) = std::env::var("FOLDER_OF") else { return };
        println!("this: {:?}", stack_kind(Path::new(&f)));
        for s in astro_folder_stacks(f) {
            println!("other: {} {:?}", s.path, s.kind);
        }
    }

    /// A stack's line from its FITS FILTER first, its name only when FILTER is missing (Chris, 15 Dec: header first);
    /// a calibration master's FILTER (where the wheel was) is ignored.
    #[test]
    fn stack_kind_header_first() {
        let d = std::env::temp_dir().join(format!("rapidone-kind-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let fits = |name: &str, cards: &[&str]| {
            let mut h: String = ["SIMPLE  = T", "BITPIX  = 16", "NAXIS   = 2", "NAXIS1  = 2", "NAXIS2  = 2"].iter().chain(cards).chain(["END"].iter()).map(|c| format!("{c:<80}")).collect();
            while !h.len().is_multiple_of(2880) {
                h.push(' ');
            }
            let mut b = h.into_bytes();
            b.resize(b.len() + 2880, 0);
            std::fs::write(d.join(name), b).unwrap();
            d.join(name)
        };
        assert_eq!(stack_kind(&fits("M42_OIII.fits", &["FILTER  = 'Ha'"])).as_deref(), Some("ha"));
        assert_eq!(stack_kind(&fits("M42_Ha.fits", &[])).as_deref(), Some("ha"));
        assert_eq!(stack_kind(&fits("M42_whatever.fits", &["FILTER  = 'SII'"])).as_deref(), Some("sii"));
        assert_eq!(stack_kind(&fits("M51_Blue_bias.fits", &["IMAGETYP= 'MASTER BIAS'", "FILTER  = 'Ha'"])).as_deref(), Some("b"));
        // No FILTER: the line Stack wrote for the row (`RO_LINE`).
        assert_eq!(stack_kind(&fits("shoot_whatever.fits", &["RO_LINE = 'Ha'"])).as_deref(), Some("ha"));
        assert_eq!(stack_kind(&fits("shoot_x.fits", &["FILTER  = 'OIII'", "RO_LINE = 'Ha'"])).as_deref(), Some("oiii"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stretch's reading of many stacks at once, one line each (kind, pair, the folder's other stacks), to compare
    /// before and after a change: `KIND_LIST=<file of paths, one per line>` (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn kind_list_lab() {
        let Ok(list) = std::env::var("KIND_LIST") else { return };
        for f in std::fs::read_to_string(list).unwrap().lines().filter(|l| !l.trim().is_empty()) {
            let pair = astro_stack_pair(f.to_string()).map(|p| format!("colour={} ha={:?} oiii={:?} sii={:?} dual={} sho={} seestar={}", p.colour, p.ha, p.oiii, p.sii, p.dual_band, p.sho, p.seestar)).unwrap_or_else(|e| format!("err {e}"));
            let others: Vec<String> = astro_folder_stacks(f.to_string()).into_iter().map(|s| format!("{}:{:?}", s.path, s.kind)).collect();
            println!("KIND\t{f}\t{:?}\t{pair}\t{}", stack_kind(Path::new(f)), others.join(" | "));
        }
    }

    /// What Stretch makes of a stack (`astro_stack_pair`): `PAIR_FILE=<fits>` (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn pair_lab() {
        let Ok(f) = std::env::var("PAIR_FILE") else { return };
        let p = astro_stack_pair(f.clone()).unwrap();
        println!("dual_band {} sho {} seestar {} top_down {}", p.dual_band, p.sho, p.seestar, rows_top_down(Path::new(&f)));
    }

    /// A Dwarf SHO file's lines: `DWARF_SHO=<fits> LAB_MODELS=<folder>` (`--ignored`).
    #[test]
    #[ignore]
    fn dwarf_sho_lab() {
        let (Ok(f), Ok(models)) = (std::env::var("DWARF_SHO"), std::env::var("LAB_MODELS")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        assert!(dwarf::has_so(Path::new(&f)));
        let t = std::time::Instant::now();
        let out = dwarf::sho_lines(&f).unwrap();
        println!("lines in {:.1?}: {out}", t.elapsed());
        let pair = astro_stack_pair(f.clone()).unwrap();
        println!("pair: sho {} dual {}", pair.sho, pair.dual_band);
    }

    /// The simple Colour panel's routes through Stretch's steps: `LAB_MODELS=<folder with starnet2>`,
    /// `HH_DIR=<folder with HorseHead_Ha/_OIII/_SII/_stack>`, `DWARF_SHO=<fits>`, `ASTRO_TEST_OUT=<dir>`.
    #[test]
    #[ignore]
    fn colour_routes_lab() {
        let (Ok(models), Ok(hh), Ok(dw), Ok(out)) = (std::env::var("LAB_MODELS"), std::env::var("HH_DIR"), std::env::var("DWARF_SHO"), std::env::var("ASTRO_TEST_OUT")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let save = |name: &str, path: &str, p: &StretchParams| {
            let t = std::time::Instant::now();
            let (eff, p) = effective(path, p).unwrap();
            let (src, w, h, fw, fh) = source(&eff).unwrap();
            let (full, _, _) = full_size(&eff).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &p);
            let px = apply(&plan, &src, None, w, h, &Geo::whole(w, h, fw, fh), &p);
            let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
            image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}.png")).unwrap();
            println!("{name}: {:.1?} (palette now {})", t.elapsed(), p.palette);
        };
        let f = |n: &str| format!("{hh}/HorseHead_{n}.fits");
        let base = StretchParams { preset: "linked".into(), ..Default::default() };
        // HO from mono Ha + OIII: through the dual-band method.
        let ho = StretchParams { nb_ha: Some(f("Ha")), nb_oiii: Some(f("OIII")), nb_as_dual: true, ..base.clone() };
        save("hh-ho-dual-band-to-hubble", &f("Ha"), &StretchParams { palette: "hubble".into(), ..ho.clone() });
        save("hh-ho-hoo", &f("Ha"), &StretchParams { palette: "hoo".into(), ..ho.clone() });
        // SHO from mono: Strict + Hubble colours.
        let sho = StretchParams { nb_ha: Some(f("Ha")), nb_oiii: Some(f("OIII")), nb_sii: Some(f("SII")), nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_green: false, ..base.clone() };
        save("hh-sho", &f("Ha"), &sho);
        // Broadband with the lines: Natural.
        save("hh-broadband-natural", &f("Ha"), &StretchParams { nb_rgb: Some(f("stack")), nb_natural: true, ..sho.clone() });
        // The Dwarf SHO file, as SHO and as HO.
        save("dwarf-sho", &dw, &StretchParams { nb_ha: Some(dw.clone()), nb_oiii: Some(dw.clone()), nb_sii: Some(dw.clone()), nb_premapped: true, nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_green: false, ..base.clone() });
        save("dwarf-ho-dual-band-to-hubble", &dw, &StretchParams { palette: "hubble".into(), ..base.clone() });
        // SHO as the preview makes it with the stars separated and put back neutral (star colour -100).
        let q = StretchParams { nb_ha: Some(dw.clone()), nb_oiii: Some(dw.clone()), nb_sii: Some(dw.clone()), nb_premapped: true, nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_green: false, starnet_preview: true, star_colour: -100.0, stars: 100.0, star_size: 100.0, star_amount: 100.0, ..base.clone() };
        let (eff, q) = effective(&dw, &q).unwrap();
        let (src, w, h, fw, fh) = source(&eff).unwrap();
        let (full, _, _) = full_size(&eff).unwrap();
        let plan = measure(&src, None, w, h, &full, fw, fh, &q);
        let geo = Geo::whole(w, h, fw, fh);
        let px = apply(&plan, &src, None, w, h, &geo, &q);
        let ss = starless_small(&dw, &eff, &q, &|| false).unwrap();
        let sl = starless_applied(&plan, &ss, None, w, h, &geo, &q, &px);
        let px = stars_back(&px, &sl, &q);
        let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
        image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/dwarf-sho-neutral-stars.png")).unwrap();
    }

    /// Hubble standard and gold on a mono SHO set (Horse Head): `LAB_MODELS`, `HH_DIR`, `ASTRO_TEST_OUT`.
    #[test]
    #[ignore]
    fn mono_sho_gold_lab() {
        let (Ok(models), Ok(hh), Ok(out)) = (std::env::var("LAB_MODELS"), std::env::var("HH_DIR"), std::env::var("ASTRO_TEST_OUT")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let f = |n: &str| format!("{hh}/HorseHead_{n}.fits");
        for (name, gold) in [("hh-standard", false), ("hh-gold", true)] {
            let q = StretchParams { preset: "linked".into(), gradient: 0.0, nb_ha: Some(f("Ha")), nb_oiii: Some(f("OIII")), nb_sii: Some(f("SII")), nb_palette: "sho".into(), nb_blend: false, nb_hubble: gold, nb_green: false, ..Default::default() };
            let (eff, q) = effective(&f("Ha"), &q).unwrap();
            let (src, w, h, fw, fh) = source(&eff).unwrap();
            let (full, _, _) = full_size(&eff).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &q);
            let px = apply(&plan, &src, None, w, h, &Geo::whole(w, h, fw, fh), &q);
            let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
            image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}.png")).unwrap();
        }
    }

    /// The line lifts' star zone, guessed (brightness) vs from StarNet's star layer, as the preview makes it:
    /// `LAB_MODELS`, `DWARF_SHO`, `ASTRO_TEST_OUT`. All lines at x1.5, stars as they are and shrunk.
    #[test]
    #[ignore]
    fn star_zone_lab() {
        let (Ok(models), Ok(dw), Ok(out)) = (std::env::var("LAB_MODELS"), std::env::var("DWARF_SHO"), std::env::var("ASTRO_TEST_OUT")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let base = StretchParams { preset: "linked".into(), nb_ha: Some(dw.clone()), nb_oiii: Some(dw.clone()), nb_sii: Some(dw.clone()), nb_premapped: true, nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_green: false, starnet_preview: true, star_colour: -100.0, stars: 100.0, star_amount: 100.0, nb_strength: vec![150.0; 3], ..Default::default() };
        for (size, tag) in [(100.0f32, "stars"), (40.0, "shrunk")] {
            let q = StretchParams { star_size: size, ..base.clone() };
            let (eff, q) = effective(&dw, &q).unwrap();
            let (src, w, h, fw, fh) = source(&eff).unwrap();
            let (full, _, _) = full_size(&eff).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &q);
            let geo = Geo::whole(w, h, fw, fh);
            let ss = starless_small(&dw, &eff, &q, &|| false).unwrap();
            for (z, name) in [(None, "guessed"), (Some(star_zone_from_layer(&src, &ss, w, h, geo.scale)), "layer")] {
                let px = apply_z(&plan, &src, None, w, h, &geo, &q, z.as_deref());
                let sl = starless_applied_z(&plan, &ss, None, w, h, &geo, &q, &px, z.as_deref());
                let fin = stars_back(&px, &sl, &q);
                let b: Vec<u8> = fin.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
                image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}-{tag}.png")).unwrap();
                if let (Some(z), "stars") = (&z, tag) {
                    let b: Vec<u8> = z.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect();
                    image::GrayImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/zone.png")).unwrap();
                }
            }
            // No lift, for reference.
            let q0 = StretchParams { nb_strength: vec![100.0; 3], ..q.clone() };
            let px = apply(&plan, &src, None, w, h, &geo, &q0);
            let sl = starless_applied(&plan, &ss, None, w, h, &geo, &q0, &px);
            let fin = stars_back(&px, &sl, &q0);
            let b: Vec<u8> = fin.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
            image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/nolift-{tag}.png")).unwrap();
        }
    }

    /// Colour palettes from each line's own colour (Chris, 10 Dec: Ha pinky red, SII maroon …, NBColourMapper's
    /// idea): each line, stretched on its own and above its darkest sky, times its colour, summed. Test sheet only.
    /// `LAB_MODELS`, `DWARF_SHO`, `HH_DIR`, `ASTRO_TEST_OUT`.
    #[test]
    #[ignore]
    fn colour_palette_lab() {
        let (Ok(models), Ok(dw), Ok(hh), Ok(out)) = (std::env::var("LAB_MODELS"), std::env::var("DWARF_SHO"), std::env::var("HH_DIR"), std::env::var("ASTRO_TEST_OUT")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let hsv = |h: f32, s: f32, v: f32| -> [f32; 3] {
            let hh = (h.rem_euclid(360.0)) / 60.0;
            let i = hh.floor() as i32 % 6;
            let f = hh - hh.floor();
            let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
            match i { 0 => [v, t, p], 1 => [q, v, p], 2 => [p, v, t], 3 => [p, q, v], 4 => [t, p, v], _ => [v, p, q] }
        };
        let teal = hsv(185.0, 0.8, 1.0);
        // (name, Ha colour, OIII colour, SII colour, SCNR after)
        let palettes: Vec<(&str, [f32; 3], [f32; 3], [f32; 3], bool)> = vec![
            ("1-hubble-standard", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], false),
            ("2-hubble-gold", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], true),
            ("3-pink-red", hsv(330.0, 0.5, 1.0), teal, hsv(0.0, 1.0, 1.0), false),
            ("4-pinkyred-maroon", hsv(350.0, 0.75, 1.0), teal, hsv(0.0, 0.9, 0.55), false),
            ("5-orange-maroon", hsv(25.0, 0.85, 1.0), teal, hsv(0.0, 0.9, 0.55), false),
            // Chris, 10 Dec: "teal that's close to blue, orange for Ha and maroon for sulphur" (blue and orange complementary).
            ("6-orange-maroon-teal195", hsv(25.0, 0.85, 1.0), hsv(195.0, 0.9, 1.0), hsv(0.0, 0.9, 0.55), false),
            ("7-orange-maroon-teal205", hsv(25.0, 0.85, 1.0), hsv(205.0, 0.9, 1.0), hsv(0.0, 0.9, 0.55), false),
            ("8-orange-maroon-teal212", hsv(25.0, 0.85, 1.0), hsv(212.0, 0.9, 1.0), hsv(0.0, 0.9, 0.55), false),
            // Foraxx-style (dynamic): Ha gives way where OIII is bright, so the teal survives in OIII areas.
            ("9-dyn-orange-maroon-teal205", hsv(25.0, 0.85, 1.0), hsv(205.0, 0.9, 1.0), hsv(0.0, 0.9, 0.55), false),
            // Chris, 10 Dec: "blue instead of teal, brighter orange and maroon".
            ("10-blue-brightorange-brightmaroon", hsv(30.0, 1.0, 1.0), hsv(222.0, 0.9, 1.0), hsv(355.0, 0.85, 0.75), false),
            ("9-dyn-blue-brightorange-brightmaroon", hsv(30.0, 1.0, 1.0), hsv(222.0, 0.9, 1.0), hsv(355.0, 0.85, 0.75), false),
            // Chris, 10 Dec: "no not brighter maroon": bright orange, the first maroon.
            ("9-dyn-brightorange-maroon-teal205", hsv(30.0, 1.0, 1.0), hsv(205.0, 0.9, 1.0), hsv(0.0, 0.9, 0.55), false),
            ("9-dyn-brightorange-maroon-teal210", hsv(30.0, 1.0, 1.0), hsv(210.0, 0.9, 1.0), hsv(0.0, 0.9, 0.55), false),
            ("9-dyn-brightorange-maroon-blue222", hsv(30.0, 1.0, 1.0), hsv(222.0, 0.9, 1.0), hsv(0.0, 0.9, 0.55), false),
        ];
        let sets: Vec<(&str, StretchParams, String)> = vec![
            ("c20", StretchParams { nb_ha: Some(dw.clone()), nb_oiii: Some(dw.clone()), nb_sii: Some(dw.clone()), nb_premapped: true, ..Default::default() }, dw.clone()),
            ("hh", StretchParams { nb_ha: Some(format!("{hh}/HorseHead_Ha.fits")), nb_oiii: Some(format!("{hh}/HorseHead_OIII.fits")), nb_sii: Some(format!("{hh}/HorseHead_SII.fits")), ..Default::default() }, format!("{hh}/HorseHead_Ha.fits")),
        ];
        for (set, sp, path) in sets {
            let q = StretchParams { preset: "linked".into(), nb_palette: "sho".into(), nb_blend: false, nb_hubble: false, nb_green: false, ..sp };
            let (eff, q) = effective(&path, &q).unwrap();
            let (src, w, h, fw, fh) = source(&eff).unwrap();
            let (full, _, _) = full_size(&eff).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &q);
            let m = plan.mix_late.unwrap();
            // The lines stretched on their own (planes Ha, OIII, SII), before any mix.
            let lines = stretch_out(&plan.stretch, &src, &q);
            for (name, ch, co, cs, scnr) in &palettes {
                let cols = [*ch, *co, *cs];
                // Brightest the three colours can sum to in any channel: the sum is scaled back by it.
                let norm = (0..3).map(|c| cols.iter().map(|k| k[c]).sum::<f32>()).fold(1.0f32, f32::max);
                let mut pic = vec![0f32; lines.len()];
                for (o, l) in pic.chunks_exact_mut(3).zip(lines.chunks_exact(3)) {
                    for c in 0..3 {
                        let mut v = 0.0;
                        let dyn_ = name.starts_with("9-");
                        for i in 0..3 {
                            let mut d = l[i] - m.med[i];
                            if dyn_ && i == 0 {
                                // Foraxx's weight x^(1-x) on OIII's stretched value: Ha's share falls where OIII is bright.
                                let o = l[1].clamp(1e-6, 1.0);
                                d *= 1.0 - o.powf(1.0 - o);
                            }
                            v += d * cols[i][c];
                        }
                        // Each line's darkest sky sits at Ha's (as the mix does); the colours spread above it.
                        o[c] = v / norm;
                    }
                }
                // The same overall brightness as the plain mapping (its mean above the sky), so only colour differs.
                let mean = |p: &[f32]| p.iter().map(|v| v.max(0.0) as f64).sum::<f64>() / p.len() as f64;
                let target = {
                    let mut t = 0f64;
                    for l in lines.chunks_exact(3) {
                        t += (0..3).map(|i| (l[i] - m.med[i]).max(0.0) as f64).sum::<f64>();
                    }
                    t / lines.len() as f64
                };
                let gain = (target / mean(&pic).max(1e-9)) as f32;
                for v in pic.iter_mut() {
                    *v = (m.base + *v * gain).clamp(0.0, 1.0);
                }
                if *scnr {
                    scnr_average_neutral(&mut pic, 1.0);
                }
                let b: Vec<u8> = pic.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
                image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{set}-{name}.png")).unwrap();
            }
        }
    }

    /// Stars' Brightness on a Dwarf SHO file (Chris, 10 Dec: "star brightening no longer does anything"): the
    /// preview's steps at Brightness 50 / 100 / 150, each one's star pixels' mean printed.
    #[test]
    #[ignore]
    fn star_brightness_lab() {
        let (Ok(models), Ok(dw)) = (std::env::var("LAB_MODELS"), std::env::var("DWARF_SHO")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let base = StretchParams { preset: "linked".into(), nb_ha: Some(dw.clone()), nb_oiii: Some(dw.clone()), nb_sii: Some(dw.clone()), nb_premapped: true, nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_green: false, starnet_preview: true, star_colour: -100.0, star_size: 100.0, star_amount: 100.0, ..Default::default() };
        for (colour, label) in [(-100.0f32, "neutral (SHO default)"), (0.0, "colour as recorded")] {
            let mut means = Vec::new();
            for k in [50.0f32, 100.0, 150.0] {
                let q = StretchParams { stars: k, star_colour: colour, ..base.clone() };
                let (eff, q) = effective(&dw, &q).unwrap();
                let (src, w, h, fw, fh) = source(&eff).unwrap();
                let (full, _, _) = full_size(&eff).unwrap();
                let plan = measure(&src, None, w, h, &full, fw, fh, &q);
                let geo = Geo::whole(w, h, fw, fh);
                let px = apply(&plan, &src, None, w, h, &geo, &q);
                let ss = starless_small(&dw, &eff, &q, &|| false).unwrap();
                let sl = starless_applied(&plan, &ss, None, w, h, &geo, &q, &px);
                let fin = stars_back(&px, &sl, &q);
                // Star pixels: where the picture stands clearly above its starless copy.
                let (mut sum, mut n, mut layer) = (0f64, 0usize, 0f64);
                for i in 0..w * h {
                    let d: f32 = (0..3).map(|c| px[i * 3 + c] - sl[i * 3 + c]).sum::<f32>() / 3.0;
                    if d > 0.05 {
                        sum += (0..3).map(|c| fin[i * 3 + c] as f64).sum::<f64>() / 3.0;
                        layer += d as f64;
                        n += 1;
                    }
                }
                means.push(format!("Brightness {k}: star pixels {n}, mean {:.4}, layer {:.4}", sum / n.max(1) as f64, layer / n.max(1) as f64));
            }
            println!("{label}: {}", means.join(" | "));
        }
    }

    /// Line strengths on a Dwarf SHO file, as the preview makes it (stars separated, neutral):
    /// `LAB_MODELS`, `DWARF_SHO`, `ASTRO_TEST_OUT` (`--ignored`). One PNG per strength set.
    #[test]
    #[ignore]
    fn sho_strength_lab() {
        let (Ok(models), Ok(dw), Ok(out)) = (std::env::var("LAB_MODELS"), std::env::var("DWARF_SHO"), std::env::var("ASTRO_TEST_OUT")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let base = StretchParams { preset: "linked".into(), nb_ha: Some(dw.clone()), nb_oiii: Some(dw.clone()), nb_sii: Some(dw.clone()), nb_premapped: true, nb_palette: "sho".into(), nb_blend: false, nb_hubble: true, nb_green: false, starnet_preview: true, star_colour: -100.0, stars: 100.0, star_size: 100.0, star_amount: 100.0, ..Default::default() };
        for (name, st, gold) in [("base", [100.0, 100.0, 100.0], true), ("standard", [100.0, 100.0, 100.0], false), ("ha150", [150.0, 100.0, 100.0], true), ("oiii150", [100.0, 150.0, 100.0], true), ("sii150", [100.0, 100.0, 150.0], true), ("all150", [150.0, 150.0, 150.0], true)] {
            let q = StretchParams { nb_strength: st.to_vec(), nb_hubble: gold, ..base.clone() };
            let (eff, q) = effective(&dw, &q).unwrap();
            let (src, w, h, fw, fh) = source(&eff).unwrap();
            let (full, _, _) = full_size(&eff).unwrap();
            let plan = measure(&src, None, w, h, &full, fw, fh, &q);
            let geo = Geo::whole(w, h, fw, fh);
            let px = apply(&plan, &src, None, w, h, &geo, &q);
            let ss = starless_small(&dw, &eff, &q, &|| false).unwrap();
            let sl = starless_applied(&plan, &ss, None, w, h, &geo, &q, &px);
            let fin = stars_back(&px, &sl, &q);
            if name == "standard" {
                // The gold variants from the same plain picture: SCNR only (+ saturation), and SCNR + hue moves.
                for (tag, f) in [("scnr-only", 0), ("scnr-hue", 1), ("hue-only", 2)] {
                    let mut v = fin.clone();
                    match f {
                        0 => { scnr_average_neutral(&mut v, GOLD_SCNR); }
                        1 => hubble_gold(&mut v, 50.0),
                        _ => hubble_colours(&mut v, 50.0),
                    }
                    let b: Vec<u8> = v.iter().map(|x| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
                    image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/variant-{tag}.png")).unwrap();
                }
            }
            for (tag, img) in [("final", &fin), ("nostars", &sl), ("mixed", &px)] {
                let b: Vec<u8> = img.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
                image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/{name}-{tag}.png")).unwrap();
            }
        }
    }

    /// Import and merge's lining up on real stacks: `ALIGN_REF=<mono FITS> ALIGN_OTHERS=<a;b> LAB_MODELS=<folder>`
    /// (`--ignored`); the files it wrote are printed.
    #[test]
    #[ignore]
    fn align_lab() {
        let (Ok(r), Ok(o), Ok(models)) = (std::env::var("ALIGN_REF"), std::env::var("ALIGN_OTHERS"), std::env::var("LAB_MODELS")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        let others: Vec<String> = o.split(';').map(String::from).collect();
        let t = std::time::Instant::now();
        let out = align::stacks(&r, &others).unwrap();
        println!("lined up in {:.1?}", t.elapsed());
        for f in &out {
            println!("{f}");
        }
    }

    /// A Dwarf's dual-band stack: FILTER 'HO' (current firmware) or 'Duo-Band' (older); its Astro and VIS
    /// filters are broadband (Chris, 10 Dec: the Draco C 20 stack opened as broadband).
    #[test]
    fn dwarf_ho_is_dual_band() {
        assert!(names_dual_band("ho"));
        assert!(names_dual_band("duo-band"));
        assert!(!names_dual_band("astro"));
        assert!(!names_dual_band("vis"));
        assert!(!names_dual_band("hoya"));
        assert!(!names_dual_band("photo"));
    }







    /// A Seestar stack with no row order in its own header is read the right way up whether its `_stacked`
    /// folder is inside the frames' `_sub` folder or beside it (Chris, 9 Dec: Pacman upside down again).
    #[test]
    fn seestar_stack_row_order_inside_or_beside_sub() {
        let root = std::env::temp_dir().join(format!("rapidone-roworder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // A FITS with these extra cards (a seiza stack names no camera; a Seestar frame does).
        let fits = |path: &Path, extra: &[String]| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut cards = vec![card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "2", ""), card("NAXIS1", "4", ""), card("NAXIS2", "4", "")];
            cards.extend_from_slice(extra);
            let mut head = cards.concat();
            head.push_str(&format!("{:<80}", "END"));
            while head.len() % 2880 != 0 {
                head.push(' ');
            }
            let mut b = head.into_bytes();
            b.extend(std::iter::repeat_n(0u8, 2880));
            std::fs::write(path, b).unwrap();
        };
        let frame = |dir: &Path| fits(&dir.join("Light_M 1_30.0s_LP_1.fit"), &[card("CREATOR", "'ZWO Seestar S30 Pro'", "")]);
        // Inside: <shoot>/M 1_sub/M 1_stacked/M 1_stack.fits
        let a = root.join("a");
        frame(&a.join("M 1_sub"));
        let sa = a.join("M 1_sub").join("M 1_stacked").join("M 1_stack.fits");
        fits(&sa, &[]);
        // Beside: <shoot>/M 1_stacked/M 1_stack.fits next to <shoot>/M 1_sub
        let b = root.join("b");
        frame(&b.join("M 1_sub"));
        let sb = b.join("M 1_stacked").join("M 1_stack.fits");
        fits(&sb, &[]);
        for s in [&sa, &sb] {
            assert!(rows_top_down(s), "{} should read top row first", s.display());
            assert!(shoot_from_seestar(s), "{} should be taken as a Seestar's", s.display());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A new stack carries its frames' scope name and row order in its own header, so it reads the right way
    /// up and as a Seestar's wherever it's moved; its data is unchanged (Chris, 9 Dec).
    #[test]
    fn stack_header_stamped_from_frames() {
        let root = std::env::temp_dir().join(format!("rapidone-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let fits = |path: &Path, extra: &[String], data: &[u8]| {
            let mut cards = vec![card("SIMPLE", "T", ""), card("BITPIX", "-32", ""), card("NAXIS", "2", ""), card("NAXIS1", "4", ""), card("NAXIS2", "4", "")];
            cards.extend_from_slice(extra);
            let mut head = cards.concat();
            head.push_str(&format!("{:<80}", "END"));
            while head.len() % 2880 != 0 {
                head.push(' ');
            }
            let mut b = head.into_bytes();
            b.extend_from_slice(data);
            std::fs::write(path, b).unwrap();
        };
        let data: Vec<u8> = (0..2880u32).map(|i| (i % 251) as u8).collect();
        let frame = root.join("Light_1.fit");
        fits(&frame, &[card("CREATOR", "'ZWO Seestar S30 Pro'", ""), card("TELESCOP", "'S30 Pro_5713c04b'", "")], &data);
        // The stack alone in a folder with no frames: as a seiza stack, no scope and no row order.
        let alone = root.join("elsewhere");
        std::fs::create_dir_all(&alone).unwrap();
        let stack = alone.join("M 1_stack.fits");
        fits(&stack, &[card("STACKCNT", "10", "")], &data);
        assert!(!rows_top_down(&stack));
        crate::astro::stamp_stack_header(&stack, &frame).unwrap();
        let h = crate::astro::read_header(&stack).unwrap();
        assert_eq!(h.get("ROWORDER").map(|s| s.trim()), Some("TOP-DOWN"));
        assert_eq!(h.get("TELESCOP").map(|s| s.trim()), Some("S30 Pro_5713c04b"));
        assert_eq!(h.get("STACKCNT").map(|s| s.trim()), Some("10"));
        let b = std::fs::read(&stack).unwrap();
        assert_eq!(&b[b.len() - data.len()..], &data[..], "the data is untouched");
        assert_eq!(b.len() % 2880, 0);
        // A fresh look (nothing remembered): the header says it all.
        assert_eq!(header_top_down(&h), Some(true));
        // Twice: nothing added again.
        crate::astro::stamp_stack_header(&stack, &frame).unwrap();
        assert_eq!(std::fs::read(&stack).unwrap(), b);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A Manual Dual-band stack (Chris, 15 Dec): its frames' FILTER may be empty or unknown, so Stack notes the
    /// pick (`RO_LINE` 'HO') and Stretch opens it as dual-band; Import and merge types it HO (15 Dec). Header only: the data stays the same, and a second note isn't added.
    #[test]
    fn manual_dual_band_stack_opens_as_ho() {
        let root = std::env::temp_dir().join(format!("rapidone-line-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let data: Vec<u8> = (0..2880u32 * 2).map(|i| (i % 253) as u8).collect();
        let write = |name: &str, filter: Option<&str>| {
            let mut cards = vec![card("SIMPLE", "T", ""), card("BITPIX", "8", ""), card("NAXIS", "3", ""), card("NAXIS1", "40", ""), card("NAXIS2", "48", ""), card("NAXIS3", "3", ""), card("STACKCNT", "12", "")];
            if let Some(f) = filter {
                cards.push(card("FILTER", &format!("'{f}'"), ""));
            }
            let mut head = cards.concat();
            head.push_str(&format!("{:<80}", "END"));
            while head.len() % 2880 != 0 {
                head.push(' ');
            }
            let mut b = head.into_bytes();
            b.extend_from_slice(&data);
            let p = root.join(name);
            std::fs::write(&p, b).unwrap();
            p
        };
        // No FILTER, and a name Stretch doesn't know (a 3 nm Ha+OIII filter's name): both read as broadband.
        for (name, filter) in [("none_stack.fits", None), ("other_stack.fits", Some("L-Ultimate"))] {
            let p = write(name, filter);
            assert!(!dual_band_filter(&p), "{name}: broadband before");
            assert!(!broadband_filter(&p), "{name}: no UV/IR-cut name, so every type stays");
            assert_eq!(stack_kind(&p).as_deref(), Some("rgb"));
            crate::astro::stamp_stack_line(&p, "HO").unwrap();
            assert!(dual_band_filter(&p), "{name}: dual-band once noted");
            assert_eq!(stack_kind(&p).as_deref(), Some("ho"), "{name}: offered as HO, not broadband");
            let b = std::fs::read(&p).unwrap();
            assert_eq!(&b[b.len() - data.len()..], &data[..], "the data is untouched");
            assert_eq!(b.len() % 2880, 0);
            let h = crate::astro::read_header(&p).unwrap();
            assert_eq!(h.get("FILTER").map(|s| s.trim()), filter, "FILTER left as it was");
            crate::astro::stamp_stack_line(&p, "HO").unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), b, "noted once");
        }
        // A stack nobody picked a line for is unchanged in meaning.
        let plain = write("plain_stack.fits", Some("IRCUT"));
        assert!(!dual_band_filter(&plain));
        // A UV/IR-cut filter (Chris, 17 Dec): Broadband only; once a line is picked in Stack, not any more.
        assert!(broadband_filter(&plain), "IRCUT is broadband");
        for f in ["UV/IR Cut", "uv-ir", "UVIR"] {
            assert!(broadband_filter(&write("uvir_stack.fits", Some(f))), "{f} is broadband");
        }
        assert!(!broadband_filter(&write("lpro_stack.fits", Some("L-Pro"))), "a light-pollution filter isn't read as broadband");
        crate::astro::stamp_stack_line(&plain, "HO").unwrap();
        assert!(!broadband_filter(&plain), "a line picked in Stack wins");
        // Every broadband job (Chris, 17 Dec): a Manual Colour row or a DwarfLab Broadband session (RO_LINE
        // 'broadband'), whatever the frames' FILTER said or if they had none (camera RAW).
        for (name, filter) in [("manual_stack.fits", None), ("dwarf_stack.fits", Some("Astro")), ("lpro2_stack.fits", Some("L-Pro"))] {
            let p = write(name, filter);
            crate::astro::stamp_stack_line(&p, "broadband").unwrap();
            assert!(broadband_filter(&p), "{name}: picked as broadband in Stack");
            assert!(!dual_band_filter(&p), "{name}: not HO");
        }
        // A dual-band FILTER still wins over a picked broadband (as before), so nothing changes for those.
        let duo = write("duo_stack.fits", Some("L-eXtreme"));
        crate::astro::stamp_stack_line(&duo, "broadband").unwrap();
        assert!(!broadband_filter(&duo) && dual_band_filter(&duo));
        // Combine's RGB / LRGB from mono stacks (FILTER 'RGB' / 'LRGB').
        assert!(broadband_filter(&write("M42_RGB.fits", Some("RGB"))));
        assert!(broadband_filter(&write("M42_LRGB.fits", Some("LRGB"))));
        // A Dwarf's Astro filter only with a Dwarf named: another camera's "Astro" keeps every type.
        assert!(!broadband_filter(&write("astro_stack.fits", Some("Astro"))), "Astro without a Dwarf named");
        let dwarf = write("draco_stack.fits", Some("Astro"));
        crate::astro::add_cards(&dwarf, &[card("INSTRUME", "'DWARF3'", "")]).unwrap();
        assert!(broadband_filter(&dwarf), "a Dwarf's Astro filter");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Dual-band SHO (Chris, 15 Dec: "build it anyway"): an HO and an SO colour stack are typed HO and SO for Import
    /// and merge, put together as one `<target>_SHO` file laid out as a Draco's (HO image, SO extension) that
    /// Stretch opens as SHO; the same two again give the same file back, and the folder offer leaves the SHO file
    /// out beside its parts (and the parts out beside it). Made-up data, as no real SO frames exist.
    #[test]
    fn ho_and_so_stacks_make_one_sho_file() {
        let root = std::env::temp_dir().join(format!("rapidone-sho-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (w, h) = (24usize, 20usize);
        let write = |name: &str, filter: Option<&str>, planes: usize, seed: i16| {
            let mut cards = vec![card("SIMPLE", "T", ""), card("BITPIX", "16", "")];
            if planes == 3 {
                cards.extend([card("NAXIS", "3", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), ""), card("NAXIS3", "3", "")]);
            } else {
                cards.extend([card("NAXIS", "2", ""), card("NAXIS1", &w.to_string(), ""), card("NAXIS2", &h.to_string(), "")]);
            }
            cards.push(card("STACKCNT", "9", ""));
            cards.push(card("ROWORDER", "'TOP-DOWN'", ""));
            if let Some(f) = filter {
                cards.push(card("FILTER", &format!("'{f}'"), ""));
            }
            let mut head = cards.concat();
            head.push_str(&format!("{:<80}", "END"));
            while head.len() % 2880 != 0 {
                head.push(' ');
            }
            let mut b = head.into_bytes();
            for i in 0..w * h * planes {
                b.extend_from_slice(&(seed + (i % 97) as i16).to_be_bytes());
            }
            while b.len() % 2880 != 0 {
                b.push(0);
            }
            let p = root.join(name);
            std::fs::write(&p, b).unwrap();
            p
        };
        // As Stack's Dual-band SHO saves them: camera RAW frames have no FILTER, the pick says which line.
        let ho = write("Veil_HO.fits", None, 3, 100);
        let so = write("Veil_SO.fits", None, 3, 300);
        crate::astro::stamp_stack_line(&ho, "HO").unwrap();
        crate::astro::stamp_stack_line(&so, "SO").unwrap();
        assert_eq!(stack_kind(&ho).as_deref(), Some("ho"));
        assert_eq!(stack_kind(&so).as_deref(), Some("so"));
        assert!(dual_band_filter(&ho), "HO opens as dual-band");
        assert!(!dual_band_filter(&so), "SO isn't Ha + OIII");
        assert!(so_stack(&so) && !so_stack(&ho), "SO alone is told apart");
        let pair = astro_stack_pair(so.to_string_lossy().to_string()).unwrap();
        assert!(pair.so_only && !pair.dual_band && !pair.sho, "SO opened alone: no colour type offered");
        // By FILTER too (a Draco's SO stack), and a mono frame with a dual-band name isn't a colour HO.
        let so_filter = write("other_so.fits", Some("SO"), 3, 5);
        assert_eq!(stack_kind(&so_filter).as_deref(), Some("so"));
        let mono = write("mono_stack.fits", Some("L-eXtreme"), 1, 5);
        assert_eq!(stack_kind(&mono), None);
        std::fs::remove_file(&so_filter).unwrap();
        std::fs::remove_file(&mono).unwrap();

        // Stack's own SHO file (run_manual: written, then noted with its sources) is the one Import and merge finds.
        let stacked = root.join("Veil_SHO.fits");
        crate::astro::write_dwarf_sho(&ho, &so, &stacked).unwrap();
        stamp_sho_sources(&stacked, &ho.to_string_lossy(), &so.to_string_lossy()).unwrap();
        let sho = rgb_combine::sho(&ho.to_string_lossy(), &so.to_string_lossy(), &ho.to_string_lossy()).unwrap();
        assert_eq!(Path::new(&sho), stacked.as_path(), "Stack's SHO file reused, not a copy");
        assert_eq!(Path::new(&sho).file_name().unwrap().to_string_lossy(), "Veil_SHO.fits");
        assert!(dwarf::has_so(Path::new(&sho)), "laid out as a Draco SHO");
        assert_eq!(stack_kind(Path::new(&sho)), None, "a whole SHO isn't one of the types");
        let again = rgb_combine::sho(&ho.to_string_lossy(), &so.to_string_lossy(), &ho.to_string_lossy()).unwrap();
        assert_eq!(again, sho, "the same two stacks give the same file back");
        assert!(!root.join("Veil_SHO-2.fits").exists());
        // The planes are the two stacks' data (HO's, then SO's).
        let (hv, ..) = crate::astro::read_fits_f32(&ho).unwrap();
        let (sv, ..) = crate::astro::read_fits_f32(&so).unwrap();
        let (sho_v, sw, sh, sp) = crate::astro::read_fits_f32(Path::new(&sho)).unwrap();
        assert_eq!((sw as usize, sh as usize, sp), (w, h, 3));
        assert_eq!(sho_v, hv, "the HO image first");
        let hd = dwarf::hdus(Path::new(&sho)).unwrap();
        assert_eq!(hd.len(), 2);
        let bytes = std::fs::read(&sho).unwrap();
        let at = hd[1].1;
        let so_back: Vec<f32> = bytes[at..at + sv.len() * 4].chunks_exact(4).map(|c| f32::from_be_bytes([c[0], c[1], c[2], c[3]])).collect();
        assert_eq!(so_back, sv, "the SO image as the extension");

        // Opening the SHO doesn't ask about its own parts; opening the HO doesn't offer the SHO file.
        let from_sho: Vec<String> = astro_folder_stacks(sho.clone()).into_iter().map(|s| s.path).collect();
        assert!(from_sho.is_empty(), "{from_sho:?}");
        let from_ho: Vec<(String, Option<String>)> = astro_folder_stacks(ho.to_string_lossy().to_string()).into_iter().map(|s| (s.path, s.kind)).collect();
        assert_eq!(from_ho, vec![(so.to_string_lossy().to_string(), Some("so".to_string()))]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A broadband (natural colour) stack through the whole of Stretch as the app finishes it: GraXpert's
    /// background and noise, StarNet, Deblur (stars 100), then the full-size render to the layered 32-bit TIFF
    /// (`render`, as `astro_stretch_render`). `BROADBAND_STACK=<a COPY of a stack's FITS, in a folder of its own>
    /// LAB_MODELS=<models folder with starnet2 and graxpert> ASTRO_TEST_OUT=<dir> … broadband_render -- --ignored --nocapture`.
    /// ASTRO_NO_DEBLUR=1 leaves Deblur off. Writes a preview PNG of the same settings and prints the TIFF's path.
    #[test]
    #[ignore]
    fn broadband_render() {
        let (Ok(stack), Ok(models), Ok(out)) = (std::env::var("BROADBAND_STACK"), std::env::var("LAB_MODELS"), std::env::var("ASTRO_TEST_OUT")) else { return };
        crate::mask::set_user_models_dir(PathBuf::from(models));
        assert!(starnet::ready(), "StarNet isn't in LAB_MODELS");
        println!("GraXpert ready: {}", graxpert::ready());
        let deblur = if std::env::var("ASTRO_NO_DEBLUR").is_ok() { 0.0 } else { std::env::var("ASTRO_DEBLUR").ok().and_then(|v| v.parse().ok()).unwrap_or(100.0) };
        let p = StretchParams {
            gradient: 100.0,
            bg_ai: graxpert::ready(),
            noise_ai: graxpert::ready(),
            balance: true,
            preset: "linked".into(),
            palette: "natural".into(),
            starnet_preview: true,
            deblur_stars: deblur,
            ..Default::default()
        };
        // The preview's steps, as combine_cases runs them.
        let t = std::time::Instant::now();
        let (path, params) = effective(&stack, &p).unwrap();
        println!("effective (GraXpert{}) {:.1} s -> {path}", if deblur > 0.0 { " + Deblur" } else { "" }, t.elapsed().as_secs_f32());
        if deblur > 0.0 {
            if let Some(r) = astro_deblur_report() {
                println!("deblur report: {r:?}");
            }
        }
        let t = std::time::Instant::now();
        let (src, w, h, fw, fh) = source(&path).unwrap();
        let (full, _, _) = full_size(&path).unwrap();
        let plan = measure(&src, None, w, h, &full, fw, fh, &params);
        let geo = Geo::whole(w, h, fw, fh);
        let mut px = apply(&plan, &src, None, w, h, &geo, &params);
        let sp = starless_of(&stack, &path, &params, &|| false).unwrap();
        let (ss, _, _, _, _) = source(&sp).unwrap();
        let sl = starless_applied(&plan, &ss, None, w, h, &geo, &params, &px);
        if let Some(st) = broadband_star_layer(&params, false, (w, h)).unwrap() {
            px = with_stars(&sl, &st);
        }
        let px = stars_back(&px, &sl, &params);
        let b: Vec<u8> = px.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
        image::RgbImage::from_raw(w as u32, h as u32, b).unwrap().save(format!("{out}/preview.png")).unwrap();
        let sb: Vec<u8> = sl.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
        image::RgbImage::from_raw(w as u32, h as u32, sb).unwrap().save(format!("{out}/preview-starless.png")).unwrap();
        println!("preview {w}x{h} (full {fw}x{fh}) {:.1} s", t.elapsed().as_secs_f32());
        let t = std::time::Instant::now();
        let r = render(&stack, &p).unwrap();
        println!("render {:.1} s -> {} (FITS kept: {:?})", t.elapsed().as_secs_f32(), r.tif, r.fits);
    }
}
