//! Linear and radial gradients, and the subject, brush and depth masks: local
//! adjustments that fade across the photo, Lightroom-style. A subject mask is a
//! recipe (its sliders, Feather and Invert), not a shape: each photo's own
//! subject (the subject model, `mask`) is found for it, so it pastes onto a
//! batch as Lightroom's Select Subject does. A depth mask is a recipe too: each
//! photo's own depth map (`depth`) is found for it, and its band is set between
//! a near and a far end. RapidOne's own formulas (not matched to Lightroom's
//! local sliders yet). Positions are fractions of the upright, uncropped photo,
//! like removals, so a crop doesn't move them.
//!
//! Exposure, Temperature and Tint act on scene light (before the tone
//! controls, as the global sliders do); Contrast, Highlights, Shadows and
//! Saturation on the rendered colour.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Linear,
    Radial,
    /// The photo's main subject (its subject mask), softened by `feather`.
    Subject,
    /// Painted by hand (`strokes`).
    Brush,
    /// Everything between `far` and `near` in the photo's depth map (1 = nearest, 0 = farthest),
    /// with a smooth fade of `fade` either side.
    Depth,
    /// Every pixel whose lightness (`key_lab`'s L, 0..1) is between `far` and `near`, with a
    /// smooth fade of `fade` either side: the depth mask's band, on brightness instead of depth.
    Luminosity,
    /// Every pixel near one of `colours` (`key_lab`), how near set by `range` (0..100).
    Colour,
    /// The sky, as the scene geometry finds it (MoGe-2's sky mask, refined against the photo: the
    /// depth map's `Refined::sky`), softened by `feather`. A recipe, as a depth mask: each photo's
    /// own sky. Nothing without the scene geometry (Depth Anything's fallback has no sky).
    Sky,
    /// People parts (face skin, hair, clothes...: `people_parts`, `parts::CLASSES`), found on the
    /// photo (`commands::parts_mask`) and kept as found: `frozen`; Feather softens it.
    Parts,
    /// An object found where it was painted (round it, or over it: `strokes`), as found: `frozen`
    /// (a PNG, `commands::object_mask`), softened by `feather`. Pasted as that shape.
    Object,
}

/// A part of a combined mask: another shape added to the mask (where either is) or
/// subtracted from it (taken out where the part is), as Lightroom's Add / Subtract.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    pub subtract: bool,
    /// Its shape (kind and placement; its sliders aren't used).
    pub shape: Gradient,
}

/// One stroke of a brush mask: its path (fractions of the photo), radius (a
/// fraction of the photo's width), 0..100 feather (how soft its edge is) and
/// whether it paints the mask or erases it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stroke {
    pub points: Vec<[f32; 2]>,
    pub size: f32,
    pub feather: f32,
    pub erase: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Gradient {
    pub kind: Kind,
    /// Its effect switched off (the layer's eye in the masks panel), the mask kept.
    pub hidden: bool,
    /// Linear: full effect at `full`, none at `zero` (fractions of the photo).
    pub full: [f32; 2],
    pub zero: [f32; 2],
    /// Radial: centre, and radii as fractions of the photo's width / height.
    pub centre: [f32; 2],
    pub rx: f32,
    pub ry: f32,
    /// Radial: degrees, clockwise.
    pub angle: f32,
    /// Radial: 0..100, how wide the fade at the oval's edge is. Subject: how
    /// soft the mask's edge is (0: the model's own edge).
    pub feather: f32,
    /// Radial: the effect outside the oval instead of inside. Subject: on the
    /// background instead of the subject.
    pub invert: bool,
    /// Brush: the strokes painted, in order.
    pub strokes: Vec<Stroke>,
    /// Other shapes added to or subtracted from this one (a combined mask).
    pub parts: Vec<Part>,
    /// Depth: the band's near and far ends, 0..1 (1 = nearest, 0 = farthest): full effect between
    /// them, easing to nothing over `fade` either side. Old files without them get 1 and 0.5.
    pub near: f32,
    pub far: f32,
    pub fade: f32,
    /// Subject: the subject mask as found on the photo it was copied from (a PNG, base64),
    /// used as it is instead of finding the subject again: a combined mask with a subject in
    /// it is pasted as a fixed shape. None: the photo's own subject.
    pub frozen: Option<String>,
    /// Parts: which people parts it's on (`parts::CLASSES` names; "person" is the whole person).
    pub people_parts: Vec<String>,
    /// Parts and Subject: which people it's on (`people::find`'s order, left to right, from 0);
    /// empty: everyone. With some, the shape is found for them alone into `frozen`.
    pub people: Vec<usize>,
    /// Colour: the colours picked (OKLab of the photo's own colour there, `key_lab`).
    pub colours: Vec<[f32; 3]>,
    /// Colour: 0..100, how far from a picked colour a pixel can be and still be in the mask.
    pub range: f32,
    /// Stops.
    pub exposure: f32,
    /// -100..100 each.
    pub temperature: f32,
    pub tint: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    /// -100..100 each, as the global sliders' numbers. Whites and Blacks on
    /// the rendered lightness; Texture, Clarity and Dehaze are the global
    /// tools faded in by the gradient's weight (`definition_amounts`).
    pub whites: f32,
    pub blacks: f32,
    pub texture: f32,
    pub clarity: f32,
    pub dehaze: f32,
    pub saturation: f32,
}

impl Default for Gradient {
    /// As the derived one, except a depth mask's band: everything from the photo's nearest part
    /// to half way back, easing over a tenth of the range either side.
    fn default() -> Self {
        Gradient {
            kind: Kind::default(),
            hidden: false,
            full: [0.0; 2],
            zero: [0.0; 2],
            centre: [0.0; 2],
            rx: 0.0,
            ry: 0.0,
            angle: 0.0,
            feather: 0.0,
            invert: false,
            strokes: Vec::new(),
            parts: Vec::new(),
            frozen: None,
            people_parts: Vec::new(),
            people: Vec::new(),
            colours: Vec::new(),
            range: COLOUR_RANGE,
            near: 1.0,
            far: 0.5,
            fade: 0.1,
            exposure: 0.0,
            temperature: 0.0,
            tint: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            saturation: 0.0,
        }
    }
}

/// The gradients' combined amounts at one pixel.
#[derive(Clone, Copy, Default)]
pub struct Local {
    ev: f32,
    temp: f32,
    tint: f32,
    contrast: f32,
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    saturation: f32,
    /// Shadows (-100..100 scale) in astro mode, for `pipeline::mask_astro_shadows`; `shadows` is then 0.
    pub astro_shadows: f32,
    /// Texture, Clarity, Dehaze (-100..100 scale).
    pub definition: [f32; 3],
}

/// Radial fade (gradient kit, 17 Oct): from 1 - k0 f^k1 to 1 + k2 f^k3 of the radius (f: Feather / 100).
pub(crate) const RADIAL_FADE: [f32; 4] = [1.2, 0.8, 0.32, 0.35];
/// The local sliders' strengths, set to Lightroom's (gradient kit, 17 Oct,
/// tools/ml/gradient_sliders_fit.py); shared with the GPU engine (`gpu::params`).
/// Temperature (red, blue) and Tint (red and blue, green) in stops a unit.
pub(crate) const LOCAL_WB: [f32; 4] = [0.47, 0.61, 0.082, 0.246];
/// Contrast: its centre, strength + and -, and how fast it eases off away from the centre.
pub(crate) const LOCAL_CONTRAST: [f32; 4] = [0.46, 0.31, 0.23, 1.6];
/// Highlights and Shadows: where the band starts, its width, strength + and -.
pub(crate) const LOCAL_HIGHLIGHTS: [f32; 4] = [0.45, 0.5, 0.5, 0.12];
pub(crate) const LOCAL_SHADOWS: [f32; 4] = [0.05, 0.5, 0.1, 0.42];
/// Whites: strength +, where it eases off near white and over what, strength -.
pub(crate) const LOCAL_WHITES: [f32; 4] = [0.27, 1.05, 0.3, 0.24];
/// Blacks: strength + and -.
pub(crate) const LOCAL_BLACKS: [f32; 2] = [0.31, 0.34];
/// Saturation: strength + and -.
pub(crate) const LOCAL_SATURATION: [f32; 2] = [0.58, 0.95];

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Gradient {
    /// 0..1: how much of the effect at (x, y), fractions of a photo `aspect` (w / h) wide.
    pub fn weight(&self, x: f32, y: f32, aspect: f32) -> f32 {
        // Square units: x scaled by the aspect.
        match self.kind {
            Kind::Linear => {
                let (fx, fy) = (self.full[0] * aspect, self.full[1]);
                let (dx, dy) = (self.zero[0] * aspect - fx, self.zero[1] - fy);
                let len2 = (dx * dx + dy * dy).max(1e-8);
                let t = ((x * aspect - fx) * dx + (y - fy) * dy) / len2;
                // 100% at the full line to 0% at the zero line, evenly, as a Photoshop /
                // Affinity gradient. (Chris, 18 Oct: not Lightroom's S-curve.)
                1.0 - t.clamp(0.0, 1.0)
            }
            Kind::Radial => {
                let (px, py) = ((x - self.centre[0]) * aspect, y - self.centre[1]);
                let (s, c) = (-self.angle.to_radians()).sin_cos();
                let (ru, rv) = (px * c - py * s, px * s + py * c);
                let (rx, ry) = ((self.rx * aspect).max(1e-4), self.ry.max(1e-4));
                let d = ((ru / rx).powi(2) + (rv / ry).powi(2)).sqrt();
                // The fade starts inside the oval and runs past its edge, as
                // Lightroom's does: our formula fitted to the gradient kit
                // (17 Oct, 12 photos, feather 25/50/75/100, within ~2%):
                // from 1 - 1.2 f^0.8 to 1 + 0.32 f^0.35 of the radius.
                let f = (self.feather / 100.0).clamp(0.0, 1.0);
                let w = if f <= 1e-3 {
                    if d <= 1.0 { 1.0 } else { 0.0 }
                } else {
                    let [k0, k1, k2, k3] = RADIAL_FADE;
                    let (a, b) = (1.0 - k0 * f.powf(k1), 1.0 + k2 * f.powf(k3));
                    1.0 - smooth((d - a) / (b - a))
                };
                if self.invert { 1.0 - w } else { w }
            }
            // Need the photo's mask, or the painted one: see `Prepared`.
            Kind::Subject | Kind::Brush | Kind::Depth | Kind::Luminosity | Kind::Colour | Kind::Object | Kind::Parts | Kind::Sky => 0.0,
        }
    }
}

/// A new colour mask's Range.
pub const COLOUR_RANGE: f32 = 10.0;

/// What the luminosity and colour masks read at a pixel: its OKLab colour, from the photo's
/// scene light at the photo's exposure (`gain`: the exposure and baseline as a factor), before
/// white balance changes and every other slider and mask. So the masks keep their place while
/// the photo is edited, and a click on the photo (`commands::range_at`) reads the same numbers.
pub fn key_lab(p: [f32; 3], gain: f32, ok: &crate::pipeline::Oklab) -> [f32; 3] {
    ok.to_lab(p.map(|v| (v * gain).max(0.0)))
}

/// A luminosity mask at a pixel of OKLab colour `lab`: its band (`band_weight`) on lightness.
pub fn luminosity_weight(lab: [f32; 3], near: f32, far: f32, fade: f32) -> f32 {
    band_weight(lab[0].clamp(0.0, 1.0), near, far, fade)
}

/// How far colour `a` is from colour `b` (OKLab) for a colour mask: mostly hue and colour
/// strength (a and b over lightness, so a colour in shade and in sun count as the same colour),
/// a little lightness.
pub fn colour_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let s = |c: [f32; 3]| { let l = c[0].max(0.1); [c[1] / l, c[2] / l] };
    let (sa, sb) = (s(a), s(b));
    ((sa[0] - sb[0]).powi(2) + (sa[1] - sb[1]).powi(2)).sqrt() + COLOUR_LIGHT * (a[0] - b[0]).abs()
}

/// How much lightness counts in `colour_distance`, against hue and strength.
pub(crate) const COLOUR_LIGHT: f32 = 0.3;
/// Range 0..100 as a distance (`colour_distance`): full inside `RADIUS[0] + RADIUS[1] x range/100`,
/// easing to nothing over half as far again (plus RADIUS[2]). First numbers, not measured.
pub(crate) const COLOUR_RADIUS: [f32; 3] = [0.02, 0.3, 0.02];

/// A colour mask at a pixel of OKLab colour `lab`: the nearest picked colour's.
pub fn colour_weight(lab: [f32; 3], colours: &[[f32; 3]], range: f32) -> f32 {
    let r = COLOUR_RADIUS[0] + COLOUR_RADIUS[1] * (range / 100.0).clamp(0.0, 1.0);
    let soft = r * 0.5 + COLOUR_RADIUS[2];
    colours.iter().map(|&c| 1.0 - smooth((colour_distance(lab, c) - r) / soft)).fold(0.0, f32::max)
}

/// The subject mask softened for a Feather of 0..100: a blur up to SUBJECT_SOFTEST
/// of the mask's width (two box passes, near a Gaussian).
const SUBJECT_SOFTEST: f32 = 0.025;

/// A brush mask painted: 0..1 per pixel of a grid over the photo, its long side
/// BRUSH_GRID pixels: 3 photo pixels a cell on a 24 MP photo (1024 stepped a hard edge in 6 px
/// stairs, 29 Nov), each dab's edge anti-aliased over one cell.
const BRUSH_GRID: usize = 2048;

/// A mask over the whole photo, 0..1 per pixel of a `w` x `h` grid (the photo's shape):
/// a brush mask painted, or a subject mask refined (`refine_subject`).
#[derive(Clone, Debug)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub data: Vec<f32>,
}

impl Grid {
    /// The strokes painted on a grid over a photo `aspect` (w / h) wide: each a run of
    /// soft round dabs, full inside (1 - feather) of the radius and fading to its edge;
    /// a stroke paints where it's stronger, an erasing one takes away.
    pub fn painted(strokes: &[Stroke], aspect: f32) -> Grid {
        let (w, h) = if aspect >= 1.0 {
            (BRUSH_GRID, ((BRUSH_GRID as f32 / aspect).round() as usize).max(1))
        } else {
            (((BRUSH_GRID as f32 * aspect).round() as usize).max(1), BRUSH_GRID)
        };
        let mut data = vec![0.0f32; w * h];
        for st in strokes {
            let r = (st.size * w as f32).max(0.5);
            let hard = 1.0 - (st.feather / 100.0).clamp(0.0, 1.0);
            // The rim: one cell either side of the radius ramps from full to none (a hard brush
            // had each cell all in or all out, a staircase round its edge).
            let rr = r + 0.5;
            let mut dab = |cx: f32, cy: f32| {
                if cx + rr < 0.0 || cy + rr < 0.0 || cx - rr > w as f32 || cy - rr > h as f32 {
                    return;
                }
                let (x0, x1) = ((cx - rr).floor().max(0.0) as usize, ((cx + rr).ceil() as usize).min(w - 1));
                let (y0, y1) = ((cy - rr).floor().max(0.0) as usize, ((cy + rr).ceil() as usize).min(h - 1));
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let dist = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                        let rim = (r + 0.5 - dist).clamp(0.0, 1.0);
                        if rim <= 0.0 {
                            continue;
                        }
                        let d = (dist / r).min(1.0);
                        let soft = if d <= hard { 1.0 } else { 1.0 - smooth((d - hard) / (1.0 - hard).max(1e-4)) };
                        let k = soft.min(rim);
                        let v = &mut data[y * w + x];
                        *v = if st.erase { *v * (1.0 - k) } else { v.max(k) };
                    }
                }
            };
            // Dabs a quarter of the radius apart along the path.
            let pts: Vec<(f32, f32)> = st.points.iter().map(|p| (p[0] * w as f32, p[1] * h as f32)).collect();
            if let Some(&(x, y)) = pts.first() {
                dab(x, y);
            }
            for pair in pts.windows(2) {
                let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
                let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
                let n = (len / (r * 0.25).max(0.5)).ceil().max(1.0) as usize;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    dab(ax + (bx - ax) * t, ay + (by - ay) * t);
                }
            }
        }
        Grid { w, h, data }
    }

    /// The mask at (x, y), fractions of the photo, bilinear.
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let fx = (x * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let fy = (y * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let p = |x: usize, y: usize| self.data[y * self.w + x];
        let top = p(x0, y0) * (1.0 - tx) + p(x1, y0) * tx;
        let bottom = p(x0, y1) * (1.0 - tx) + p(x1, y1) * tx;
        top * (1.0 - ty) + bottom * ty
    }
}

/// A box blur of `data` (`w` x `h`) over 2r + 1 pixels, rows then columns, clamped at the
/// edges: running sums, so the cost doesn't grow with r.
pub(crate) fn box_blur(data: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return data.to_vec();
    }
    let mut tmp = vec![0.0f32; w * h];
    let mut out = vec![0.0f32; w * h];
    let line = |src: &[f32], dst: &mut [f32], n: usize, at: &dyn Fn(usize) -> usize| {
        // Prefix sums along the line, then each window's mean.
        let mut pre = vec![0.0f64; n + 1];
        for i in 0..n {
            pre[i + 1] = pre[i] + src[at(i)] as f64;
        }
        for i in 0..n {
            let (lo, hi) = (i.saturating_sub(r), (i + r).min(n - 1));
            dst[at(i)] = ((pre[hi + 1] - pre[lo]) / (hi - lo + 1) as f64) as f32;
        }
    };
    for y in 0..h {
        line(data, &mut tmp, w, &|x| y * w + x);
    }
    for x in 0..w {
        line(&tmp, &mut out, h, &|y| y * w + x);
    }
    out
}

impl Grid {
    /// Softened for a Feather of 0..100: a blur up to SUBJECT_SOFTEST of the width (two
    /// box passes, near a Gaussian).
    pub fn feathered(&self, feather: f32) -> Grid {
        let r = ((feather / 100.0).clamp(0.0, 1.0) * SUBJECT_SOFTEST * self.w as f32 / 2.0).round() as usize;
        let once = box_blur(&self.data, self.w, self.h, r);
        Grid { w: self.w, h: self.h, data: box_blur(&once, self.w, self.h, r) }
    }

    /// A depth map's band for a depth mask: full (1) between `far` and `near` (0..1, 1 = nearest),
    /// easing to nothing over `fade` above Near and below Far. Flat inside, not multiplied by the
    /// depth itself: the band is the same effect everywhere in it.
    pub fn depth_band(&self, near: f32, far: f32, fade: f32) -> Grid {
        let data = self.data.iter().map(|&v| band_weight(v, near, far, fade)).collect();
        Grid { w: self.w, h: self.h, data }
    }
}

/// A depth mask's band at one control-depth value: full (1) between `far` and `near` (0..1,
/// 1 = nearest), easing to nothing over `fade` either side. Flat inside: the band is the same
/// effect everywhere in it, never multiplied by the depth itself. The edge maps (`edges.rs`) use
/// it for each of their two surfaces.
pub fn band_weight(value: f32, near: f32, far: f32, fade: f32) -> f32 {
    let (a, b) = (near.clamp(0.0, 1.0), far.clamp(0.0, 1.0));
    let (near, far) = (a.max(b), a.min(b));
    let fade = fade.clamp(0.0, 1.0);
    if fade <= 1e-4 {
        if value >= far && value <= near { 1.0 } else { 0.0 }
    } else if value > near {
        1.0 - smooth((value - near) / fade)
    } else if value < far {
        1.0 - smooth((far - value) / fade)
    } else {
        1.0
    }
}

impl Grid {
    /// The grid as a greyscale PNG, base64, its long side at most `long` (frozen subject masks).
    pub fn to_png_base64(&self, long: usize) -> Option<String> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let s = (long as f32 / self.w.max(self.h) as f32).min(1.0);
        let (w, h) = (((self.w as f32 * s).round() as u32).max(1), ((self.h as f32 * s).round() as u32).max(1));
        let img = image::GrayImage::from_fn(w, h, |x, y| {
            let v = self.at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            image::Luma([(v.clamp(0.0, 1.0) * 255.0).round() as u8])
        });
        let mut bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
        Some(STANDARD.encode(bytes))
    }

    /// A grid from `to_png_base64`.
    pub fn from_png_base64(data: &str) -> Option<Grid> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let bytes = STANDARD.decode(data.split_once("base64,").map_or(data, |(_, d)| d)).ok()?;
        let img = image::load_from_memory(&bytes).ok()?.to_luma8();
        Some(Grid { w: img.width() as usize, h: img.height() as usize, data: img.pixels().map(|p| p[0] as f32 / 255.0).collect() })
    }
}

/// The long side of a refined subject mask.
const REFINED_LONG: usize = 2048;

/// The subject mask (the model's, 1024 x 1024 over the frame) refined against the
/// photo itself: scaled up to REFINED_LONG on the photo's long side, its edge snapped
/// to the photo's own edges (hair, shoulders, clothes) with a guided filter on the
/// photo's lightness (He et al., "Guided Image Filtering"), so it holds up zoomed in.
pub fn refine_subject(mask: &crate::mask::Mask, image: &crate::pipeline::SceneImage) -> Grid {
    refine_rough(|x, y| mask.at(x, y), image)
}

/// A rough mask over the whole frame (`rough_at`: 0..1 at fractions of it) refined against the
/// photo as `refine_subject` refines the subject mask (the people parts masks too, `parts`).
pub fn refine_rough(rough_at: impl Fn(f32, f32) -> f32, image: &crate::pipeline::SceneImage) -> Grid {
    let small = image.downscaled(REFINED_LONG);
    let (w, h) = (small.width, small.height);
    // The guide: perceptual lightness (cube root of luminance), 0..1-ish.
    let peak = small.px.iter().map(|p| 0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2]).fold(1e-4f32, f32::max);
    let guide: Vec<f32> = small.px.iter().map(|p| ((0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2]).max(0.0) / peak).cbrt()).collect();
    let rough: Vec<f32> = (0..w * h).map(|i| rough_at(((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32)).collect();
    // Radius: about one rough-mask pixel's worth either side, a little more; eps: how
    // strong an edge in the photo has to be to be followed.
    let r = (w.max(h) / 256).max(2);
    let eps = 1e-3f32;
    let n = w * h;
    let ip: Vec<f32> = (0..n).map(|i| guide[i] * rough[i]).collect();
    let ii: Vec<f32> = (0..n).map(|i| guide[i] * guide[i]).collect();
    let (m_i, m_p, m_ip, m_ii) = (box_blur(&guide, w, h, r), box_blur(&rough, w, h, r), box_blur(&ip, w, h, r), box_blur(&ii, w, h, r));
    let mut a = vec![0.0f32; n];
    let mut b = vec![0.0f32; n];
    for i in 0..n {
        let var = m_ii[i] - m_i[i] * m_i[i];
        let cov = m_ip[i] - m_i[i] * m_p[i];
        a[i] = cov / (var + eps);
        b[i] = m_p[i] - a[i] * m_i[i];
    }
    let (m_a, m_b) = (box_blur(&a, w, h, r), box_blur(&b, w, h, r));
    let data = (0..n).map(|i| (m_a[i] * guide[i] + m_b[i]).clamp(0.0, 1.0)).collect();
    Grid { w, h, data }
}


/// One shape of a mask, ready to sample: a gradient's formula, or a mask grid (a subject
/// mask softened by its Feather, or brush strokes painted).
pub(crate) enum Comp {
    Formula(Gradient),
    Map(Grid),
    /// A luminosity or colour mask: read from each pixel's own colour (`key_lab`).
    Range(Gradient),
    Nothing,
}

impl Comp {
    fn new(shape: &Gradient, aspect: f32, subject: Option<&Grid>, depth: Option<&crate::scene::Refined>) -> Comp {
        match shape.kind {
            Kind::Subject => {
                let frozen = shape.frozen.as_deref().and_then(Grid::from_png_base64);
                match frozen.as_ref().or(subject) {
                    Some(m) => Comp::Map(m.feathered(shape.feather)),
                    None => Comp::Nothing,
                }
            }
            Kind::Depth => match depth {
                // The scene's two surfaces where its depth jumps (a hair line, a silhouette):
                // alpha·band(near) + (1 − alpha)·band(far), so a band on the subject alone leaves
                // the background's rim alone. Without them, the map's own band.
                Some(d) => Comp::Map(match d.edges.as_deref() {
                    Some(e) => e.band(shape.near, shape.far, shape.fade),
                    None => d.control.depth_band(shape.near, shape.far, shape.fade),
                }
                .feathered(shape.feather)),
                None => Comp::Nothing,
            },
            Kind::Brush => Comp::Map(Grid::painted(&shape.strokes, aspect)),
            Kind::Sky => match depth.and_then(|d| d.sky.as_deref()) {
                Some(s) => Comp::Map(s.feathered(shape.feather)),
                None => Comp::Nothing,
            },
            Kind::Object | Kind::Parts => match shape.frozen.as_deref().and_then(Grid::from_png_base64) {
                Some(m) => Comp::Map(m.feathered(shape.feather)),
                None => Comp::Nothing,
            },
            Kind::Luminosity | Kind::Colour => Comp::Range(Gradient { invert: false, strokes: Vec::new(), parts: Vec::new(), ..shape.clone() }),
            // Its own Invert is applied by the mask (see `MaskShape::at`).
            _ => Comp::Formula(Gradient { invert: false, ..shape.clone() }),
        }
    }

    /// `lab`: the pixel's own colour (`key_lab`), for the luminosity and colour masks (without it
    /// they're nothing).
    fn at(&self, x: f32, y: f32, aspect: f32, lab: Option<[f32; 3]>) -> f32 {
        match self {
            Comp::Formula(g) => g.weight(x, y, aspect),
            Comp::Map(m) => m.at(x, y).clamp(0.0, 1.0),
            Comp::Range(g) => match (lab, g.kind) {
                (Some(c), Kind::Luminosity) => luminosity_weight(c, g.near, g.far, g.fade),
                (Some(c), Kind::Colour) => colour_weight(c, &g.colours, g.range),
                _ => 0.0,
            },
            Comp::Nothing => 0.0,
        }
    }

    fn keyed(&self) -> bool {
        matches!(self, Comp::Range(_))
    }
}

/// A whole mask ready to sample: its own shape, then its parts added (the stronger of the
/// two) or subtracted (what's there times one minus the part), each part with its own
/// Invert; the mask's Invert last, on the whole.
pub struct MaskShape {
    pub(crate) base: Comp,
    pub(crate) parts: Vec<(bool, bool, Comp)>,
    pub(crate) invert: bool,
    pub(crate) aspect: f32,
}

impl MaskShape {
    /// `subject`: the photo's subject mask, for a subject shape not frozen (without it, none).
    /// `depth`: the photo's refined depth map (with the edge surfaces, when the scene knows them),
    /// for depth shapes (without it they do nothing).
    pub fn new(g: &Gradient, aspect: f32, subject: Option<&Grid>, depth: Option<&crate::scene::Refined>) -> MaskShape {
        MaskShape {
            base: Comp::new(g, aspect, subject, depth),
            parts: g.parts.iter().map(|p| (p.subtract, p.shape.invert, Comp::new(&p.shape, aspect, subject, depth))).collect(),
            invert: g.invert,
            aspect,
        }
    }

    /// 0..1: how much of the mask at (x, y), fractions of the photo (luminosity and colour
    /// shapes in it count as nothing: see `at_lab`).
    pub fn at(&self, x: f32, y: f32) -> f32 {
        self.at_lab(x, y, None)
    }

    /// Whether it has a luminosity or colour shape, which reads the pixel's colour (`key_lab`).
    pub fn keyed(&self) -> bool {
        self.base.keyed() || self.parts.iter().any(|p| p.2.keyed())
    }

    /// As `at`, the pixel there being OKLab colour `lab` (`key_lab`).
    pub fn at_lab(&self, x: f32, y: f32, lab: Option<[f32; 3]>) -> f32 {
        let mut w = self.base.at(x, y, self.aspect, lab);
        for (subtract, invert, c) in &self.parts {
            let p = c.at(x, y, self.aspect, lab);
            let p = if *invert { 1.0 - p } else { p };
            w = if *subtract { w * (1.0 - p) } else { w.max(p) };
        }
        if self.invert { 1.0 - w } else { w }
    }
}

/// Whether a mask needs the photo's own subject (a subject shape in it, not frozen).
pub fn needs_subject(g: &Gradient) -> bool {
    let live = |s: &Gradient| s.kind == Kind::Subject && s.frozen.is_none();
    live(g) || g.parts.iter().any(|p| live(&p.shape))
}

/// Whether a mask needs the photo's depth map (a depth shape in it).
pub fn needs_depth(g: &Gradient) -> bool {
    // A sky mask is the depth map's sky.
    let live = |s: &Gradient| s.kind == Kind::Depth || s.kind == Kind::Sky;
    live(g) || g.parts.iter().any(|p| live(&p.shape))
}

/// Whether any of a photo's masks needs its depth map.
pub fn any_needs_depth(list: &[Gradient]) -> bool {
    list.iter().any(needs_depth)
}

/// The photo's gradients, ready to render.
pub struct Prepared<'a> {
    pub(crate) list: &'a [Gradient],
    pub(crate) masks: Vec<MaskShape>,
    /// The photo's exposure and baseline as a factor, for `key_lab`.
    pub(crate) gain: f32,
    /// Whether any mask reads the pixel's colour (a luminosity or colour shape).
    pub(crate) keyed: bool,
    /// Astro (`RenderSettings::astro_shadows`): Shadows goes on the scene light (`Local::astro_shadows`), not the
    /// rendered colour.
    pub(crate) astro: bool,
    ok: crate::pipeline::Oklab,
}

impl<'a> Prepared<'a> {
    /// `subject`: the photo's subject mask, for subject masks (without it they do nothing).
    /// `depth`: its refined depth map (with the edge surfaces, when the scene knows them), for
    /// depth masks.
    /// `gain`: the photo's exposure and baseline as a factor (`key_lab`).
    pub fn new(list: &'a [Gradient], width: usize, height: usize, subject: Option<&Grid>, depth: Option<&crate::scene::Refined>, gain: f32) -> Option<Self> {
        let used = |g: &Gradient| {
            [g.exposure, g.temperature, g.tint, g.contrast, g.highlights, g.shadows, g.whites, g.blacks, g.texture, g.clarity, g.dehaze, g.saturation]
                .iter()
                .any(|&v| v != 0.0)
        };
        let aspect = width as f32 / height.max(1) as f32;
        list.iter().any(used).then(|| {
            let masks: Vec<MaskShape> = list.iter().map(|g| MaskShape::new(g, aspect, subject, depth)).collect();
            let keyed = masks.iter().any(MaskShape::keyed);
            Prepared { list, masks, gain, keyed, astro: false, ok: crate::pipeline::Oklab::new() }
        })
    }

    /// Amounts at pixel `i` of a `w` x `h` image.
    pub fn at(&self, i: usize, w: usize, h: usize) -> Local {
        self.at_frac(((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32)
    }

    /// Amounts at (x, y), fractions of the whole photo (luminosity and colour masks: nothing;
    /// see `at_px`).
    pub fn at_frac(&self, x: f32, y: f32) -> Local {
        self.at_lab(x, y, None)
    }

    /// Amounts at (x, y), fractions of the whole photo, where the photo's scene light (as the
    /// render gets it, before exposure and white balance) is `p`.
    pub fn at_px(&self, x: f32, y: f32, p: [f32; 3]) -> Local {
        self.at_lab(x, y, self.keyed.then(|| key_lab(p, self.gain, &self.ok)))
    }

    fn at_lab(&self, x: f32, y: f32, lab: Option<[f32; 3]>) -> Local {
        let mut l = Local::default();
        for (gi, g) in self.list.iter().enumerate() {
            if g.hidden {
                continue;
            }
            let k = self.masks[gi].at_lab(x, y, lab);
            if k <= 0.0 {
                continue;
            }
            l.ev += k * g.exposure;
            l.temp += k * g.temperature / 100.0;
            l.tint += k * g.tint / 100.0;
            l.contrast += k * g.contrast / 100.0;
            l.highlights += k * g.highlights / 100.0;
            if self.astro {
                l.astro_shadows += k * g.shadows;
            } else {
                l.shadows += k * g.shadows / 100.0;
            }
            l.whites += k * g.whites / 100.0;
            l.blacks += k * g.blacks / 100.0;
            l.saturation += k * g.saturation / 100.0;
            l.definition[0] += k * g.texture;
            l.definition[1] += k * g.clarity;
            l.definition[2] += k * g.dehaze;
        }
        l
    }

    /// Whether any gradient uses Texture, Clarity or Dehaze.
    pub fn has_definition(&self) -> bool {
        self.list.iter().any(|g| g.texture != 0.0 || g.clarity != 0.0 || g.dehaze != 0.0)
    }
}

/// Lightroom's oval (Top/Left/Bottom/Right box and Angle, fractions of a
/// photo `aspect` wide) as RapidOne's: centre, radii and angle.
///
/// Lightroom turns the oval in 0..1 photo coordinates, not pixels, and its
/// Angle is the direction it shows on the photo: on the gradient kit (17 Oct,
/// a 30 degree oval on 3:2 photos) the oval that fits is the box's turned by
/// atan(aspect x tan(Angle)) in 0..1 coordinates - long axis at 31 degrees,
/// radii 0.38 / 0.18 of the height (free fit: 0.376 / 0.157, rms at the
/// unturned circle's noise floor). A turned oval in 0..1 coordinates is an
/// oval in pixels too, so this is exact for that rule, feather included.
pub fn lightroom_oval(centre: [f32; 2], rx: f32, ry: f32, angle: f32, aspect: f32) -> ([f32; 2], f32, f32, f32) {
    if angle.rem_euclid(180.0).abs() < 1e-4 || (aspect - 1.0).abs() < 1e-6 {
        return (centre, rx, ry, angle);
    }
    let a = angle.to_radians();
    // The turn in 0..1 coordinates (RapidOne's sign: ours = -Lightroom's).
    let t = -(aspect * a.sin()).atan2(a.cos());
    let (s, c) = t.sin_cos();
    // d^2 = p^T Q p; in 0..1 coordinates Q = R^T diag(1/rx^2, 1/ry^2) R,
    // R = [[c, s], [-s, c]] (ru = c px + s py, rv = -s px + c py).
    let (ia, ib) = (1.0 / (rx * rx), 1.0 / (ry * ry));
    let q = [c * c * ia + s * s * ib, c * s * (ia - ib), s * s * ia + c * c * ib];
    // Into square units (x times the aspect): Q_s = D^-1 Q D^-1, D = diag(aspect, 1).
    let qs = [q[0] / (aspect * aspect), q[1] / aspect, q[2]];
    // Its axes: the eigenvectors of [[qs0, qs1], [qs1, qs2]].
    let tr = qs[0] + qs[2];
    let det = qs[0] * qs[2] - qs[1] * qs[1];
    let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
    let (l1, l2) = (tr / 2.0 + disc, tr / 2.0 - disc);
    // The axis closest to the photo's x axis is RapidOne's rx.
    let v1 = if qs[1].abs() > 1e-12 { (l1 - qs[2], qs[1]) } else if qs[0] >= qs[2] { (1.0, 0.0) } else { (0.0, 1.0) };
    let (vx, vy) = { let n = (v1.0 * v1.0 + v1.1 * v1.1).sqrt().max(1e-12); (v1.0 / n, v1.1 / n) };
    let (lx, ly, ux, uy) = if vx.abs() >= vy.abs() { (l1, l2, vx, vy) } else { (l2, l1, -vy, vx) };
    // RapidOne's angle: ru = px cos(a) + py sin(a) runs along (cos a, sin a).
    let ours = uy.atan2(ux).to_degrees();
    (centre, 1.0 / lx.max(1e-12).sqrt() / aspect, 1.0 / ly.max(1e-12).sqrt(), ours)
}

impl Local {
    /// Exposure and white balance, on scene light (linear Rec.2020).
    pub fn scene(&self, p: [f32; 3]) -> [f32; 3] {
        if self.ev == 0.0 && self.temp == 0.0 && self.tint == 0.0 {
            return p;
        }
        // Temperature: warmer = more red, less blue; Tint: + = magenta (less
        // green). Strengths set to Lightroom's local sliders (gradient kit,
        // 17 Oct, tools/ml/gradient_sliders_fit.py): Temperature x1.35 and
        // Tint x0.82 of the first guesses.
        let [tr, tb, ti, tg] = LOCAL_WB;
        let gain = [self.ev + tr * self.temp + ti * self.tint, self.ev - tg * self.tint, self.ev - tb * self.temp + ti * self.tint];
        std::array::from_fn(|k| p[k] * gain[k].exp2())
    }

    /// Contrast, Highlights, Shadows and Saturation, on the rendered colour (linear).
    pub fn display(&self, c: [f32; 3]) -> [f32; 3] {
        if self.contrast == 0.0 && self.highlights == 0.0 && self.shadows == 0.0 && self.whites == 0.0 && self.blacks == 0.0 && self.saturation == 0.0 {
            return c;
        }
        let y = (0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2]).max(0.0);
        let mut c = c;
        if y > 1e-6 && (self.contrast != 0.0 || self.highlights != 0.0 || self.shadows != 0.0 || self.whites != 0.0 || self.blacks != 0.0) {
            // On perceptual lightness (about L*/100).
            let l0 = y.powf(1.0 / 2.4).min(1.2);
            let mut l = l0;
            // Strengths set to Lightroom's local sliders (gradient kit, 17 Oct,
            // tools/ml/gradient_sliders_fit.py); Lightroom's aren't symmetric:
            // its + Highlights and - Shadows push harder than the other way.
            if self.contrast != 0.0 {
                // An S round mid-grey, gentler at the ends so nothing jumps to clipping.
                let [centre, plus, minus, ease] = LOCAL_CONTRAST;
                let d = l - centre;
                let k = if self.contrast > 0.0 { plus } else { minus };
                l += self.contrast * k * d * (1.0 - (d.abs() * ease).min(1.0));
            }
            if self.highlights != 0.0 {
                let [from, width, plus, minus] = LOCAL_HIGHLIGHTS;
                let w = smooth((l - from) / width);
                let k = if self.highlights > 0.0 { plus } else { minus };
                l += self.highlights * k * w * if self.highlights > 0.0 { (1.0 - l).max(0.0) } else { l };
            }
            if self.shadows != 0.0 {
                let [from, width, plus, minus] = LOCAL_SHADOWS;
                let w = 1.0 - smooth((l - from) / width);
                let k = if self.shadows > 0.0 { plus } else { minus };
                l += self.shadows * k * w * if self.shadows > 0.0 { (1.0 - l).max(0.0) } else { l };
            }
            // Whites and Blacks: the shapes the gradient kit measured (17 Oct,
            // first numbers, not refitted): at +-50, Whites moves lightness
            // about in proportion to it (+0.10 at 0.75), easing off near
            // white going up; Blacks in proportion to its darkness (+0.13 at
            // 0.15, nothing at white).
            if self.whites != 0.0 {
                let [plus, top, ease, minus] = LOCAL_WHITES;
                l += if self.whites > 0.0 { self.whites * plus * l * smooth((top - l) / ease) } else { self.whites * minus * l };
            }
            if self.blacks != 0.0 {
                l += self.blacks * if self.blacks > 0.0 { LOCAL_BLACKS[0] } else { LOCAL_BLACKS[1] } * (1.0 - l).max(0.0);
            }
            let k = l.max(0.0).powf(2.4) / y;
            c = c.map(|v| v * k);
        }
        if self.saturation != 0.0 {
            let y = 0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2];
            // Lightroom's + Saturation is gentler than its - (kit, 17 Oct).
            let s = (1.0 + self.saturation * if self.saturation > 0.0 { LOCAL_SATURATION[0] } else { LOCAL_SATURATION[1] }).max(0.0);
            c = c.map(|v| y + (v - y) * s);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminosity_mask_takes_its_band_of_tones() {
        let ok = crate::pipeline::Oklab::new();
        let g = Gradient { kind: Kind::Luminosity, near: 0.9, far: 0.6, fade: 0.05, exposure: 1.0, ..Default::default() };
        let m = MaskShape::new(&g, 1.5, None, None);
        // Mid grey is too dark here (OKLab L about 0.57); a light grey (L about 0.79) is in the band; black is out.
        let at = |p: [f32; 3]| m.at_lab(0.5, 0.5, Some(key_lab(p, 1.0, &ok)));
        assert_eq!(at([0.5; 3]), 1.0);
        assert_eq!(at([0.0; 3]), 0.0);
        assert!(at([0.18; 3]) < 0.5);
        // Without the pixel's colour (an overlay that doesn't read it): nothing.
        assert_eq!(m.at(0.5, 0.5), 0.0);
        // Exposure moves a pixel in or out of the band.
        assert!(m.at_lab(0.5, 0.5, Some(key_lab([0.18; 3], 4.0, &ok))) > 0.5);
    }

    #[test]
    fn colour_mask_takes_colours_near_the_picked_ones() {
        let ok = crate::pipeline::Oklab::new();
        let orange = key_lab([0.4, 0.15, 0.03], 1.0, &ok);
        let g = Gradient { kind: Kind::Colour, colours: vec![orange], range: 30.0, ..Default::default() };
        let m = MaskShape::new(&g, 1.5, None, None);
        let at = |p: [f32; 3]| m.at_lab(0.5, 0.5, Some(key_lab(p, 1.0, &ok)));
        assert_eq!(at([0.4, 0.15, 0.03]), 1.0);
        // The same colour in shade still counts; blue and grey don't.
        assert!(at([0.1, 0.0375, 0.0075]) > 0.9);
        assert_eq!(at([0.03, 0.08, 0.4]), 0.0);
        assert_eq!(at([0.2, 0.2, 0.2]), 0.0);
        // No colour picked: nothing.
        let none = MaskShape::new(&Gradient { kind: Kind::Colour, ..Default::default() }, 1.5, None, None);
        assert_eq!(none.at_lab(0.5, 0.5, Some(orange)), 0.0);
    }

    #[test]
    fn luminosity_part_subtracts_from_a_shape() {
        let ok = crate::pipeline::Oklab::new();
        let g = Gradient {
            kind: Kind::Radial,
            centre: [0.5, 0.5],
            rx: 0.3,
            ry: 0.3,
            parts: vec![Part { subtract: true, shape: Gradient { kind: Kind::Luminosity, near: 1.0, far: 0.8, fade: 0.0, ..Default::default() } }],
            ..Default::default()
        };
        let m = MaskShape::new(&g, 1.0, None, None);
        assert_eq!(m.at_lab(0.5, 0.5, Some(key_lab([0.05; 3], 1.0, &ok))), 1.0);
        assert_eq!(m.at_lab(0.5, 0.5, Some(key_lab([1.0; 3], 1.0, &ok))), 0.0);
    }

    #[test]
    fn sky_mask_is_the_depth_maps_sky() {
        let control = Grid { w: 4, h: 4, data: vec![0.5; 16] };
        // Sky in the top half.
        let sky = Grid { w: 4, h: 4, data: (0..16).map(|i| if i < 8 { 1.0 } else { 0.0 }).collect() };
        let refined = crate::scene::Refined { control: std::sync::Arc::new(control), sky: Some(std::sync::Arc::new(sky)), edges: None, anchors: None, focal_px: None, ground: None, normals: None };
        let g = Gradient { kind: Kind::Sky, ..Default::default() };
        assert!(needs_depth(&g));
        let m = MaskShape::new(&g, 1.0, None, Some(&refined));
        assert_eq!(m.at(0.5, 0.1), 1.0);
        assert_eq!(m.at(0.5, 0.9), 0.0);
        // Without the scene's sky: nothing.
        assert_eq!(MaskShape::new(&g, 1.0, None, None).at(0.5, 0.1), 0.0);
    }

    #[test]
    fn old_masks_load_with_the_new_fields_at_their_defaults() {
        let g: Gradient = serde_json::from_str(r#"{"kind":"radial","centre":[0.5,0.5],"rx":0.2,"ry":0.2}"#).unwrap();
        assert!(g.colours.is_empty());
        assert_eq!(g.range, COLOUR_RANGE);
        let l: Gradient = serde_json::from_str(r#"{"kind":"luminosity","near":0.9,"far":0.2}"#).unwrap();
        assert_eq!(l.kind, Kind::Luminosity);
        let c: Gradient = serde_json::from_str(r#"{"kind":"colour","colours":[[0.6,0.1,0.05]],"range":50}"#).unwrap();
        assert_eq!(c.colours, vec![[0.6, 0.1, 0.05]]);
    }

    #[test]
    fn linear_fades_from_full_to_zero() {
        let g = Gradient { kind: Kind::Linear, full: [0.5, 0.0], zero: [0.5, 0.5], exposure: 1.0, ..Default::default() };
        assert_eq!(g.weight(0.5, 0.0, 1.5), 1.0);
        // Half way: half, and a quarter of the way: three quarters (even).
        assert!((g.weight(0.2, 0.25, 1.5) - 0.5).abs() < 1e-4);
        assert!((g.weight(0.2, 0.125, 1.5) - 0.75).abs() < 1e-4);
        assert_eq!(g.weight(0.9, 0.9, 1.5), 0.0);
    }

    #[test]
    fn radial_full_inside_none_outside_and_inverts() {
        let mut g = Gradient { kind: Kind::Radial, centre: [0.5, 0.5], rx: 0.2, ry: 0.3, feather: 50.0, ..Default::default() };
        assert_eq!(g.weight(0.5, 0.5, 1.5), 1.0);
        assert_eq!(g.weight(0.95, 0.5, 1.5), 0.0);
        g.invert = true;
        assert_eq!(g.weight(0.95, 0.5, 1.5), 1.0);
    }

    #[test]
    fn lightroom_ovals_turn_in_photo_coordinates() {
        // The oval Lightroom's rule gives (turned by atan(aspect tan A) in 0..1
        // coordinates) and the converted one agree at every point.
        let (aspect, angle) = (1.5f32, 30.0f32);
        let (rx, ry, centre) = (0.15f32, 0.3f32, [0.5f32, 0.5f32]);
        let (c2, rx2, ry2, a2) = lightroom_oval(centre, rx, ry, angle, aspect);
        let g = Gradient { kind: Kind::Radial, centre: c2, rx: rx2, ry: ry2, angle: a2, feather: 50.0, exposure: 1.0, ..Default::default() };
        let t = -(aspect * angle.to_radians().sin()).atan2(angle.to_radians().cos());
        for (x, y) in [(0.5, 0.2), (0.6, 0.6), (0.3, 0.45), (0.55, 0.75), (0.7, 0.4)] {
            let (px, py) = (x - 0.5f32, y - 0.5f32);
            let (ru, rv) = (px * t.cos() + py * t.sin(), -px * t.sin() + py * t.cos());
            let d = ((ru / rx).powi(2) + (rv / ry).powi(2)).sqrt();
            let (a, b) = (1.0 - 1.2 * 0.5f32.powf(0.8), 1.0 + 0.32 * 0.5f32.powf(0.35));
            let want = 1.0 - smooth((d - a) / (b - a));
            assert!((g.weight(x, y, aspect) - want).abs() < 1e-3, "{x},{y}: {} vs {want}", g.weight(x, y, aspect));
        }
    }
}

#[cfg(test)]
mod brush_tests {
    use super::*;

    #[test]
    fn a_stroke_paints_its_path_softly_and_an_erasing_one_takes_it_away() {
        let paint = Stroke { points: vec![[0.2, 0.5], [0.8, 0.5]], size: 0.05, feather: 50.0, erase: false };
        let p = Grid::painted(&[paint.clone()], 1.5);
        assert!(p.at(0.5, 0.5) > 0.99, "full on the path");
        assert!(p.at(0.5, 0.1) < 0.01, "nothing far from it");
        let edge = p.at(0.5, 0.5 + 0.04 * 1.5);
        assert!(edge > 0.0 && edge < 1.0, "soft near the edge: {edge}");
        let erase = Stroke { points: vec![[0.5, 0.3], [0.5, 0.7]], size: 0.05, feather: 0.0, erase: true };
        let p = Grid::painted(&[paint, erase], 1.5);
        assert!(p.at(0.5, 0.5) < 0.01, "erased where crossed");
        assert!(p.at(0.3, 0.5) > 0.99, "kept elsewhere");
    }

    /// Feather 0 (29 Nov: a hard brush's edge came out in stairs): the edge is one smooth ramp a
    /// cell wide, so round a dab every cell steps by at most about one ramp's worth.
    #[test]
    fn a_hard_brush_edge_is_smooth_not_stepped() {
        let dab = Stroke { points: vec![[0.5, 0.5]], size: 0.1, feather: 0.0, erase: false };
        let t = std::time::Instant::now();
        let p = Grid::painted(&[dab], 1.5);
        eprintln!("one dab on {} x {}: {:?}", p.w, p.h, t.elapsed());
        assert_eq!(p.w, BRUSH_GRID);
        let partial = p.data.iter().filter(|&&v| v > 0.02 && v < 0.98).count();
        assert!(partial > 100, "edge cells in between: {partial}");
        // Along a circle just on the radius, values vary smoothly (no 0/1 jumps between neighbours).
        let r = 0.1 * p.w as f32;
        let mut worst: f32 = 0.0;
        let mut last = None;
        for i in 0..=2000 {
            let a = i as f32 / 2000.0 * std::f32::consts::TAU;
            let (x, y) = (p.w as f32 * 0.5 + r * a.cos(), p.h as f32 * 0.5 + r * a.sin());
            let v = p.at(x / p.w as f32, y / p.h as f32);
            if let Some(l) = last {
                worst = worst.max((v - l as f32).abs());
            }
            last = Some(v);
        }
        assert!(worst < 0.2, "steps round the rim: {worst}");
    }
}

#[cfg(test)]
mod combine_tests {
    use super::*;

    #[test]
    fn parts_add_and_subtract_and_invert_applies_to_the_whole() {
        let left = Gradient { kind: Kind::Linear, full: [0.0, 0.5], zero: [0.4, 0.5], ..Default::default() };
        let circle = Gradient { kind: Kind::Radial, centre: [0.8, 0.5], rx: 0.1, ry: 0.15, feather: 0.0, ..Default::default() };
        let hole = Gradient { kind: Kind::Radial, centre: [0.05, 0.5], rx: 0.04, ry: 0.06, feather: 0.0, ..Default::default() };
        let g = Gradient { parts: vec![Part { subtract: false, shape: circle }, Part { subtract: true, shape: hole }], ..left };
        let m = MaskShape::new(&g, 1.5, None, None);
        assert!(m.at(0.8, 0.5) > 0.99, "the added circle");
        assert!(m.at(0.05, 0.5) < 0.01, "the subtracted hole");
        assert!(m.at(0.15, 0.2) > 0.5, "the linear part");
        assert!(m.at(0.6, 0.9) < 0.01, "neither");
        let inv = MaskShape::new(&Gradient { invert: true, ..g }, 1.5, None, None);
        assert!(inv.at(0.6, 0.9) > 0.99 && inv.at(0.8, 0.5) < 0.01, "inverted as a whole");
    }

    #[test]
    fn a_frozen_subject_comes_back_from_its_png() {
        let grid = Grid { w: 4, h: 2, data: vec![0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0] };
        let back = Grid::from_png_base64(&grid.to_png_base64(1024).unwrap()).unwrap();
        assert_eq!((back.w, back.h), (4, 2));
        assert!((back.at(0.375, 0.5) - 1.0).abs() < 0.01 && back.at(0.0, 0.5) < 0.01);
    }

    /// Depth values 0..1 (1 = nearest) across a grid, 0.05 apart.
    fn depth_grid() -> Grid {
        let data: Vec<f32> = (0..20 * 5).map(|i| (i % 20) as f32 / 19.0).collect();
        Grid { w: 20, h: 5, data }
    }

    #[test]
    fn a_depth_band_is_flat_inside_and_fades_either_side() {
        let d = depth_grid();
        let band = d.depth_band(0.8, 0.4, 0.2);
        assert!((band.at(0.5, 0.5) - 1.0).abs() < 1e-4, "full inside the band");
        // Left of the grid is farthest (depth 0), right nearest (depth 1).
        assert!(band.at(0.01, 0.5) < 1e-4, "nothing beyond Far");
        assert!(band.at(0.99, 0.5) < 1e-4, "nothing beyond Near");
        // Half way through the fade above Near (depth 0.9): half.
        let half = band.at(0.88, 0.5);
        assert!((half - 0.5).abs() < 0.05, "{half}");
        // A fade of 0 is a hard edge, and swapped ends still make the same band.
        let hard = d.depth_band(0.8, 0.4, 0.0);
        assert!((hard.at(0.5, 0.5) - 1.0).abs() < 1e-4 && hard.at(0.0, 0.5) < 1e-4);
        let swapped = d.depth_band(0.4, 0.8, 0.0);
        assert_eq!(hard.data, swapped.data);
    }

    /// A photo's depth field for the mask tests: the control map, with no edge surfaces.
    fn field(control: &Grid) -> crate::scene::Refined {
        crate::scene::Refined { control: std::sync::Arc::new(control.clone()), sky: None, edges: None, anchors: None, focal_px: None, ground: None, normals: None }
    }

    #[test]
    fn a_depth_mask_is_flat_in_the_band_and_works_as_a_part() {
        let control = depth_grid();
        let depth = field(&control);
        let g = Gradient { kind: Kind::Depth, near: 1.0, far: 0.6, fade: 0.05, exposure: 1.0, ..Default::default() };
        let m = MaskShape::new(&g, 1.5, None, Some(&depth));
        assert!(m.at(0.9, 0.5) > 0.99 && m.at(0.7, 0.5) > 0.99, "the near band");
        assert!(m.at(0.05, 0.5) < 0.01, "the back");
        // Invert puts it on the back; without a depth map it does nothing.
        let inv = MaskShape::new(&Gradient { invert: true, ..g.clone() }, 1.5, None, Some(&depth));
        assert!(inv.at(0.05, 0.5) > 0.99 && inv.at(0.7, 0.5) < 0.01);
        assert_eq!(MaskShape::new(&g, 1.5, None, None).at(0.7, 0.5), 0.0);
        // As a shape subtracted from a linear mask, and needed by `needs_depth`.
        let with_part = Gradient { kind: Kind::Linear, full: [0.0, 0.5], zero: [0.9, 0.5], parts: vec![Part { subtract: true, shape: g.clone() }], ..Default::default() };
        let m = MaskShape::new(&with_part, 1.5, None, Some(&depth));
        assert!(m.at(0.75, 0.5) < 0.01, "the depth band taken away");
        assert!(m.at(0.3, 0.5) > 0.5, "the rest kept");
        assert!(needs_depth(&with_part) && !needs_depth(&Gradient::default()));
    }

    #[test]
    fn an_old_file_without_the_depth_fields_still_loads() {
        let old = r#"{"kind":"linear","full":[0.2,0.1],"zero":[0.8,0.9],"feather":50,"invert":false,"exposure":0.5}"#;
        let g: Gradient = serde_json::from_str(old).unwrap();
        assert_eq!((g.near, g.far, g.fade), (1.0, 0.5, 0.1));
        assert_eq!(g.exposure, 0.5);
        // And a depth mask saves and loads with its band.
        let d = Gradient { kind: Kind::Depth, near: 0.7, far: 0.2, fade: 0.3, ..Default::default() };
        let json = serde_json::to_string(&d).unwrap();
        assert!(json.contains("\"kind\":\"depth\""), "{json}");
        let back: Gradient = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
    }
}
