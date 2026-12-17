//! Zoomed-in detail for Edit: the part of the photo on screen, rendered from
//! the full-resolution photo with the current settings, matching the whole
//! photo's render (and so the export).
//!
//! Rendering the whole photo at full size for each slider move is far too
//! slow (24 MP: 1.4-4 s, 100 MP: 6-26 s), so only the area in view is
//! rendered, at the view's resolution. What depends on the whole photo - the
//! tone map, its brightness statistics, Clarity's and Dehaze's measures,
//! where the vignette, gradients and removals sit - comes from the whole
//! photo's preview render with the same settings (`pipeline::Measured`,
//! `pipeline::Frame`), so the part comes out as it would in the whole.
//!
//! Geometry: the view's rectangle is on the photo as shown (quarter turns,
//! keystone, straighten and crop applied); each of its pixels is traced back
//! to the full-resolution photo, the area those land in (plus a margin for
//! the tools that look at neighbours) is rendered, and the view is sampled
//! from it, as `crop::apply` samples the whole picture.

use crate::develop::Scene;
use crate::pipeline::{Frame, Measured, Region, RenderSettings, SceneImage};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The photo at full resolution, for the photo being zoomed into (one).
#[derive(Default)]
pub struct FullScene {
    entry: Mutex<Option<(String, Arc<Scene>)>>,
}

impl FullScene {
    pub fn get_or_develop(&self, path: &str) -> Result<Arc<Scene>, String> {
        if let Some((p, s)) = self.entry.lock().unwrap().as_ref() {
            if p == path {
                return Ok(s.clone());
            }
        }
        // Drop the last one first: at 100 MP it is over a gigabyte.
        *self.entry.lock().unwrap() = None;
        let scene = Arc::new(crate::develop::develop_scene_export(Path::new(path), 1 << 20)?);
        *self.entry.lock().unwrap() = Some((path.to_string(), scene.clone()));
        Ok(scene)
    }
}

/// What the latest whole-photo renders measured, by photo and settings.
#[derive(Default)]
pub struct MeasuredCache {
    entries: Mutex<Vec<(String, Arc<Measured>)>>,
}

const MEASURED_KEPT: usize = 8;

/// The key a render's settings are kept under (the region fields are never set here).
pub fn settings_key(path: &str, settings: &RenderSettings) -> String {
    format!("{path}\u{1}{settings:?}")
}

impl MeasuredCache {
    /// Kept, and handed back (so a caller needn't look it up again: memguard.rs may empty the
    /// cache in between, and the lookup then gave empty measures).
    pub fn put(&self, key: String, m: Measured) -> Arc<Measured> {
        let m = Arc::new(m);
        let mut e = self.entries.lock().unwrap();
        e.retain(|(k, _)| *k != key);
        e.push((key, m.clone()));
        if e.len() > MEASURED_KEPT {
            e.remove(0);
        }
        m
    }

    /// All dropped (memory low, memguard.rs).
    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
    }

    pub fn get(&self, key: &str) -> Option<Arc<Measured>> {
        self.entries.lock().unwrap().iter().find(|(k, _)| k == key).map(|(_, m)| m.clone())
    }

    /// The newest measures for a photo, whatever its settings were (while a
    /// slider moves: close enough, and no whole-photo render to wait for).
    pub fn latest_for(&self, path: &str) -> Option<Arc<Measured>> {
        let prefix = format!("{path}\u{1}");
        self.entries.lock().unwrap().iter().rev().find(|(k, _)| k.starts_with(&prefix)).map(|(_, m)| m.clone())
    }
}

/// The shown photo's size (after quarter turns and crop) for a photo w x h,
/// as `crop::apply` makes it.
pub(crate) fn shown_size(crop: &crate::crop::Crop, w: usize, h: usize) -> (f32, f32) {
    let (wq, hq) = if crop.quarter % 2 == 1 { (h as f32, w as f32) } else { (w as f32, h as f32) };
    if crop.is_cut_free() {
        return (wq, hq);
    }
    let (x0, x1) = (crop.x0.clamp(0.0, 1.0), crop.x1.clamp(0.0, 1.0));
    let (y0, y1) = (crop.y0.clamp(0.0, 1.0), crop.y1.clamp(0.0, 1.0));
    (((x1 - x0) * wq).round().max(1.0), ((y1 - y0) * hq).round().max(1.0))
}

/// Where a point of the shown photo (pixels) comes from in the photo (w x h,
/// upright as developed): the crop's straighten and cut undone, then the
/// keystone, then the quarter turns, in `crop::apply`'s order.
pub(crate) fn source_of(settings: &RenderSettings, w: usize, h: usize) -> impl Fn(f32, f32) -> Option<(f32, f32)> {
    let crop = settings.crop;
    let q = crop.quarter % 4;
    let (wq, hq) = if q % 2 == 1 { (h as f32, w as f32) } else { (w as f32, h as f32) };
    let keystone = settings.keystone.source_point(wq, hq);
    let cut_free = crop.is_cut_free();
    let (x0, y0) = (crop.x0.clamp(0.0, 1.0), crop.y0.clamp(0.0, 1.0));
    let (s, c) = (-crop.angle).to_radians().sin_cos();
    let (wf, hf) = (w as f32, h as f32);
    move |ox, oy| {
        // On the turned (and keystoned) canvas.
        let (kx, ky) = if cut_free {
            (ox, oy)
        } else {
            let x = x0 * wq + ox - wq / 2.0;
            let y = y0 * hq + oy - hq / 2.0;
            (x * c - y * s + wq / 2.0, x * s + y * c + hq / 2.0)
        };
        let (tx, ty) = keystone(kx, ky)?;
        // Undo the quarter turns (image rotate90 / 180 / 270, clockwise).
        Some(match q {
            1 => (ty, hf - tx),
            2 => (wf - tx, hf - ty),
            3 => (wf - ty, tx),
            _ => (tx, ty),
        })
    }
}

/// The finished part of the photo for a rectangle of it as shown (`rect`:
/// left, top, right, bottom as fractions of the shown photo), `out_w` x
/// `out_h` pixels (at most the photo's own pixels).
pub fn render_part(
    full: &Scene,
    preview: &Scene,
    measured: Arc<Measured>,
    settings: &RenderSettings,
    rect: [f32; 4],
    out_w: u32,
    out_h: u32,
) -> Result<(image::RgbImage, Option<u64>), String> {
    let (w, h) = (full.image.width, full.image.height);
    let (sw, sh) = shown_size(&settings.crop, w, h);
    let (dx0, dy0) = (rect[0].clamp(0.0, 1.0) * sw, rect[1].clamp(0.0, 1.0) * sh);
    let (dx1, dy1) = (rect[2].clamp(0.0, 1.0) * sw, rect[3].clamp(0.0, 1.0) * sh);
    if dx1 - dx0 < 1.0 || dy1 - dy0 < 1.0 {
        return Err("empty area".into());
    }
    // Never more pixels than the photo has there.
    let out_w = (out_w as f32).min(dx1 - dx0).round().max(1.0) as u32;
    let out_h = (out_h as f32).min(dy1 - dy0).round().max(1.0) as u32;
    let sc = out_w as f32 / (dx1 - dx0);
    // Down the picture its own scale: out_h is rounded on its own, and the viewer stretches the
    // picture to the exact area each way. With `sc` for both, a small drag frame (20-80%) came out a
    // fraction of a pixel taller or shorter than its area, a visible shift against the sharp one (1 Nov).
    let sc_y = out_h as f32 / (dy1 - dy0);
    // Render at a whole-number fraction of full size when zoomed out (cheaper).
    let k = ((1.0 / sc).floor() as usize).max(1);
    let map = source_of(settings, w, h);

    // The area of the photo the view comes from: its border traced back.
    let (mut sx0, mut sy0, mut sx1, mut sy1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for i in 0..=32 {
        let t = i as f32 / 32.0;
        for (x, y) in [(dx0 + t * (dx1 - dx0), dy0), (dx0 + t * (dx1 - dx0), dy1), (dx0, dy0 + t * (dy1 - dy0)), (dx1, dy0 + t * (dy1 - dy0))] {
            if let Some((px, py)) = map(x, y) {
                sx0 = sx0.min(px);
                sy0 = sy0.min(py);
                sx1 = sx1.max(px);
                sy1 = sy1.max(py);
            }
        }
    }
    if sx0 > sx1 || sy0 > sy1 {
        return Err("outside the photo".into());
    }
    // A margin for the tools that look at neighbours (Texture, sharpening, noise), and for Bokeh
    // the largest blur the whole photo can have at this scale (4% of its long side), so a tile's
    // blurred edge matches the whole-photo preview.
    let mut margin = 64.0 * k as f32;
    if settings.creative.bokeh.enabled {
        margin += crate::bokeh::MAX_RADIUS_SHARE * w.max(h) as f32;
    }
    let (ax0, ay0) = (((sx0 - margin).floor().max(0.0) as usize) / k * k, ((sy0 - margin).floor().max(0.0) as usize) / k * k);
    let (ax1, ay1) = (((sx1 + margin).ceil() as usize).min(w), ((sy1 + margin).ceil() as usize).min(h));
    if ax1 <= ax0 + k || ay1 <= ay0 + k {
        return Err("outside the photo".into());
    }
    let rest = sc * k as f32;
    let (part, mut s, ps, ps_y) = prepare_area(full, preview, measured, settings, (ax0, ay0, ax1, ay1), k, rest);
    // Relight, Mist or Bokeh on: the whole photo's full-size change, cropped (any zoom or pan), when
    // it's been made for these settings; else run on this part, and the key goes back to have it made.
    let mut wanted = None;
    if s.creative.relight.enabled || s.creative.mist.enabled || s.creative.bokeh.enabled {
        let key = crate::commands::full_creative_key(full, &s, &settings.removals);
        s.creative_full = crate::commands::full_creative_for(key);
        if s.creative_full.is_none() {
            wanted = Some(key);
        }
    }
    let img = crate::commands::render_image(&part, &s).to_rgb8();

    // The view, sampled from the rendered area as crop::apply samples.
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let out = image::RgbImage::from_fn(out_w, out_h, |ox, oy| {
        let x = dx0 + (ox as f32 + 0.5) / sc;
        let y = dy0 + (oy as f32 + 0.5) / sc_y;
        match map(x, y) {
            Some((px, py)) => {
                let (rx, ry) = ((px - ax0 as f32) * ps, (py - ay0 as f32) * ps_y);
                if rx < 0.0 || ry < 0.0 || rx > iw || ry > ih {
                    image::Rgb([255, 255, 255])
                } else {
                    sample(&img, rx, ry)
                }
            }
            None => image::Rgb([255, 255, 255]),
        }
    });
    Ok((out, wanted))
}

/// Makes the whole photo's full-size Creative change for `settings` in the background
/// (`commands::make_full_creative`), and calls `done` when it's ready for zoomed-in views.
pub fn make_full_creative_later(full: Arc<Scene>, preview: Arc<Scene>, measured: Arc<Measured>, settings: RenderSettings, key: u64, done: impl FnOnce() + Send + 'static) {
    if !crate::commands::claim_full_creative(key) {
        return;
    }
    // On the background pool (low priority, as the photos made ahead): the views on screen first.
    crate::commands::background_pool().spawn(move || {
        let (w, h) = (full.image.width, full.image.height);
        let (part, s, _, _) = prepare_area(&full, &preview, measured, &settings, (0, 0, w, h), 1, 1.0);
        // As the parts' key (the same preparation, just the whole photo).
        if crate::commands::full_creative_key(&full, &s, &settings.removals) != key {
            crate::commands::release_full_creative(key);
            return;
        }
        if crate::commands::make_full_creative(&part, &s, key) {
            done();
        }
    });
}

/// The part of the photo `area` (full-size pixels, x0 y0 x1 y1) at 1/k size, then `rest` of the way
/// further down, with the lens corrections, defringe and the patches done, as a scene of its own,
/// and its settings placed in the whole photo; with its scale each way (part pixels per photo pixel).
pub fn prepare_area(
    full: &Scene,
    preview: &Scene,
    measured: Arc<Measured>,
    settings: &RenderSettings,
    (ax0, ay0, ax1, ay1): (usize, usize, usize, usize),
    k: usize,
    rest: f32,
) -> (Scene, RenderSettings, f32, f32) {
    let (w, h) = (full.image.width, full.image.height);
    // The area, at 1/k size (block averages).
    let (rw, rh) = ((ax1 - ax0) / k, (ay1 - ay0) / k);
    let mut px = vec![[0.0f32; 3]; rw * rh];
    // Lens corrections on: the part is taken from the full-size photo through the correction
    // (each pixel from where the lens put it, per channel, with its vignetting gain), so it
    // matches the corrected whole photo.
    if let Some(lens) = crate::commands::lens_correction(full, settings) {
        use rayon::prelude::*;
        let img = &full.image;
        let at = |ch: usize, x: f32, y: f32| -> f32 {
            let (x, y) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
            let (x0, y0) = (x.floor() as usize, y.floor() as usize);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let (fx, fy) = (x - x0 as f32, y - y0 as f32);
            let p = |xx: usize, yy: usize| img.px[yy * w + xx][ch];
            let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * fx;
            let bottom = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * fx;
            top + (bottom - top) * fy
        };
        let half = (k as f32 - 1.0) / 2.0;
        px.par_chunks_mut(rw).enumerate().for_each(|(ry, row)| {
            for (rx, o) in row.iter_mut().enumerate() {
                let (x, y) = ((ax0 + rx * k) as f32 + half, (ay0 + ry * k) as f32 + half);
                let (src, gain) = lens.source_at(x, y, w, h);
                *o = std::array::from_fn(|ch| at(ch, src[ch].0, src[ch].1) * gain);
            }
        });
    } else {
        use rayon::prelude::*;
        let inv = 1.0 / (k * k) as f32;
        px.par_chunks_mut(rw).enumerate().for_each(|(ry, row)| {
            for (rx, o) in row.iter_mut().enumerate() {
                let mut acc = [0.0f32; 3];
                for yy in 0..k {
                    let line = (ay0 + ry * k + yy) * w;
                    for xx in 0..k {
                        let p = full.image.px[line + ax0 + rx * k + xx];
                        acc[0] += p[0];
                        acc[1] += p[1];
                        acc[2] += p[2];
                    }
                }
                *o = acc.map(|v| v * inv);
            }
        });
    }
    let mut part_image = SceneImage { width: rw, height: rh, px, source_long: full.image.source_long };
    // Defringe, on the lens-corrected part as on the whole photo (at this part's scale: 1/k of full size).
    let full_scale = w.max(h) as f32 / full.image.source_long.max(1) as f32;
    if let Some(d) = crate::defringe::apply_part(&part_image, &crate::defringe::Defringe::from_settings(settings), full_scale / k as f32) {
        part_image = d;
    }
    // Patches (Heal / Clone), whose sources can be anywhere in the photo: read from the full-size
    // photo (through the lens correction, as the part is), at the part's 1/k scale.
    {
        let lens = crate::commands::lens_correction(full, settings);
        let img = &full.image;
        let sample = |fx: f32, fy: f32| -> [f32; 3] {
            let (x, y) = (fx * w as f32 - 0.5, fy * h as f32 - 0.5);
            match &lens {
                Some(l) => {
                    let (src, gain) = l.source_at(x, y, w, h);
                    std::array::from_fn(|ch| crate::commands::bilinear(&img.px, w, h, src[ch].0, src[ch].1)[ch] * gain)
                }
                None => crate::commands::bilinear(&img.px, w, h, x, y),
            }
        };
        let frame = crate::pipeline::Frame { x0: ax0 as f32 / k as f32, y0: ay0 as f32 / k as f32, full_w: w as f32 / k as f32, full_h: h as f32 / k as f32 };
        // A patch copying from where an earlier removal or patch changed the photo reads the photo
        // with those in (as the whole-photo render does), not the photo as shot: zoomed in, a patch
        // copied from an erased spot showed the object again (Chris, 12 Nov).
        let staged: Vec<(usize, std::sync::Arc<SceneImage>)> = covered_sources(&settings.removals)
            .into_iter()
            .filter_map(|i| Some((i, with_spots_before(full, settings, lens.as_deref(), i)?)))
            .collect();
        let sample = |i: usize, fx: f32, fy: f32| -> [f32; 3] {
            match staged.iter().find(|(at, _)| *at == i) {
                Some((_, img)) => crate::commands::bilinear(&img.px, img.width, img.height, fx * img.width as f32 - 0.5, fy * img.height as f32 - 0.5),
                None => sample(fx, fy),
            }
        };
        // With the removals, in the order they were all made (`removal::apply_in_order`).
        if let Some(p) = crate::removal::apply_in_order(&part_image, &settings.removals, Some(&frame), Some(&sample)) {
            part_image = p;
        }
    }
    // In-between sizes (e.g. 80%, 64% while a slider moves): the rest of the
    // way down from 1/k by area averaging. `ps`: part pixels per photo pixel.
    // `rest`: the rest of the way down from 1/k (1: none).
    if rest < 0.95 {
        part_image = part_image.downscaled(((rw.max(rh) as f32) * rest).round().max(1.0) as usize);
    }
    let ps = part_image.width as f32 / rw as f32 / k as f32;
    // Each way on its own (the downscale rounds width and height separately).
    let ps_y = part_image.height as f32 / rh as f32 / k as f32;
    let part = Scene {
        image: part_image,
        camera: full.camera.clone(),
        make: full.make.clone(),
        wb: full.wb,
        exposure_offset: full.exposure_offset,
        display_referred: full.display_referred,
        lens: full.lens.clone(),
        decode_ms: 0,
        develop_ms: 0,
        subject_mask: Default::default(),
        subject_refined: Default::default(),
        depth_map: Default::default(),
        scene3d: Default::default(),
        scene_refined: Default::default(),
        denoised: Default::default(),
        colour_cleaned: Default::default(),
    };
    // The part's settings: placed in the whole photo, with its measures; no
    // geometry (done below); the subject vignette's weights from the whole photo.
    let mut s = settings.clone();
    s.region = Some(Arc::new(Region {
        frame: Frame { x0: ax0 as f32 * ps, y0: ay0 as f32 * ps_y, full_w: w as f32 * ps, full_h: h as f32 * ps_y },
        measured,
        geometry: (settings.crop, settings.keystone),
    }));
    s.measure_into = None;
    // Patches and removals are done above, in order (render_image would do the removals again).
    s.removals = Vec::new();
    s.crop = crate::crop::Crop::default();
    s.keystone = crate::keystone::Keystone::default();
    if s.tools.adaptive_vignette != 0.0 && s.tools.vignette_map.is_none() {
        let mask = preview.subject_mask.get_or_init(|| crate::mask::subject(&preview.image).map(Arc::new));
        // On the shown (finished) picture, from the whole photo's geometry (`settings`, not the part's).
        let frame = crate::subject::frame_for(settings, preview.image.width, preview.image.height);
        s.tools.vignette_map = mask.as_ref().and_then(|m| crate::subject::from_mask_framed(m, preview.image.width, preview.image.height, frame)).map(Arc::new);
    }
    if s.subject_mask.is_none() && (s.gradients.iter().any(crate::gradient::needs_subject) || (s.creative.bokeh.enabled && (s.creative.bokeh.focus_auto || s.creative.bokeh.protect_subject > 0.0)) || (s.creative.mist.enabled && s.creative.mist.protect_subject > 0.0)) {
        s.subject_mask = preview.subject_refined();
    }
    if s.depth_map.is_none() && (s.gradients.iter().any(crate::gradient::needs_depth) || s.creative.bokeh.enabled || s.creative.mist.enabled || s.creative.relight.enabled) {
        // Zoomed-in detail is on screen too: only a depth already found (see `depth_field_known`).
        s.depth_map = preview.depth_field_known();
    }
    // Mist's airlight from the whole photo, so this part matches the preview and the export.
    if s.creative.mist.enabled && s.mist_ambient.is_none() {
        s.mist_ambient = s.depth_map.as_deref().map(|d| crate::mist::ambient(&preview.image, d));
    }
    (part, s, ps, ps_y)
}

/// Bilinear sample at (x, y) in pixels (pixel centres at +0.5).
fn sample(img: &image::RgbImage, x: f32, y: f32) -> image::Rgb<u8> {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let px = |xx: i64, yy: i64| img.get_pixel(xx.clamp(0, w - 1) as u32, yy.clamp(0, h - 1) as u32).0.map(|v| v as f32);
    let (a, b, c, d) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
    image::Rgb(std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * tx;
        let bot = c[i] + (d[i] - c[i]) * tx;
        (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8
    }))
}

/// The starts of the patch runs in `spots` whose sources overlap a spot made before them (a removal's
/// area or an earlier patch's outline): those must read the photo with the earlier spots in.
fn covered_sources(spots: &[crate::removal::Spot]) -> Vec<usize> {
    let bounds = |pts: &mut dyn Iterator<Item = [f32; 2]>| -> Option<[f32; 4]> {
        pts.fold(None, |b: Option<[f32; 4]>, [x, y]| Some(match b {
            None => [x, y, x, y],
            Some([x0, y0, x1, y1]) => [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
        }))
    };
    let changed = |s: &crate::removal::Spot| -> Option<[f32; 4]> {
        match (s.removal(), s.patch()) {
            (Some(r), _) => Some(r.crop),
            (_, Some(p)) => bounds(&mut p.polygon.iter().copied()),
            _ => None,
        }
    };
    let overlap = |a: [f32; 4], b: [f32; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    let mut out = Vec::new();
    let mut i = 0;
    while i < spots.len() {
        let is_patch = spots[i].patch().is_some();
        let mut j = i;
        while j < spots.len() && spots[j].patch().is_some() == is_patch {
            j += 1;
        }
        if is_patch && i > 0 {
            let earlier: Vec<[f32; 4]> = spots[..i].iter().filter_map(changed).collect();
            let hit = spots[i..j].iter().filter_map(|s| s.patch()).any(|p| {
                bounds(&mut p.polygon.iter().map(|[x, y]| [x + p.offset[0], y + p.offset[1]]))
                    .is_some_and(|src| earlier.iter().any(|&e| overlap(src, e)))
            });
            if hit {
                out.push(i);
            }
        }
        i = j;
    }
    out
}

/// The whole photo, lens-corrected as the part is, with `settings.removals[..upto]` in. Kept for
/// the next pan or zoom on the same photo and spots (it's a full-size render of the removals).
fn with_spots_before(
    full: &Scene,
    settings: &crate::pipeline::RenderSettings,
    lens: Option<&crate::lens::LensCorrection>,
    upto: usize,
) -> Option<std::sync::Arc<SceneImage>> {
    type Kept = Option<(String, std::sync::Arc<SceneImage>)>;
    static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(None);
    let key = format!(
        "{:p}/{}/{}/{}/{}",
        full.image.px.as_ptr(),
        full.image.px.len(),
        lens.is_some(),
        settings.lens_id,
        serde_json::to_string(&settings.removals[..upto]).ok()?
    );
    if let Some((k, img)) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if *k == key {
            return Some(img.clone());
        }
    }
    let corrected = lens.map(|l| l.apply(&full.image));
    let base = corrected.as_ref().unwrap_or(&full.image);
    let img = std::sync::Arc::new(crate::removal::apply_in_order(base, &settings.removals[..upto], None, None).unwrap_or_else(|| base.clone()));
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, img.clone()));
    Some(img)
}

#[cfg(test)]
mod staged_tests {
    use super::covered_sources;

    #[test]
    fn a_patch_copying_from_an_erased_spot_reads_the_photo_with_it() {
        // A removal over the middle, then a patch whose source (outline moved by the offset) lands on it.
        let spots: Vec<crate::removal::Spot> = serde_json::from_str(
            r#"[{"file":"x.png","crop":[0.4,0.4,0.6,0.6],"area":[0.45,0.45,0.55,0.55],"ev":0},
                {"kind":"patch","polygon":[[0.1,0.1],[0.2,0.1],[0.2,0.2]],"offset":[0.35,0.35],"mode":"clone"}]"#,
        )
        .unwrap();
        assert_eq!(covered_sources(&spots), vec![1]);
        // The same patch copying from elsewhere: the photo as it is.
        let far: Vec<crate::removal::Spot> = serde_json::from_str(
            r#"[{"file":"x.png","crop":[0.4,0.4,0.6,0.6],"area":[0.45,0.45,0.55,0.55],"ev":0},
                {"kind":"patch","polygon":[[0.1,0.1],[0.2,0.1],[0.2,0.2]],"offset":[0.0,0.6],"mode":"clone"}]"#,
        )
        .unwrap();
        assert!(covered_sources(&far).is_empty());
        // A patch first in the list never needs it.
        assert!(covered_sources(&spots[1..]).is_empty());
    }
}

#[cfg(test)]
mod full_creative_tests {
    use super::*;

    /// The full-size change is one slot for the whole app: these tests take turns with it.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn scene(w: usize, h: usize) -> Scene {
        // A fine checkerboard on the right (far, blurred), plain on the left (near, in focus).
        let px: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                if x < w / 2 { [0.18, 0.12, 0.08] } else if (x / 3 + y / 3) % 2 == 0 { [0.6; 3] } else { [0.05; 3] }
            })
            .collect();
        Scene {
            image: SceneImage { width: w, height: h, px, source_long: w.max(h) },
            camera: String::new(),
            make: String::new(),
            wb: None,
            exposure_offset: 0.0,
            display_referred: false,
            lens: None,
            decode_ms: 0,
            develop_ms: 0,
            subject_mask: Default::default(),
            subject_refined: Default::default(),
            depth_map: Default::default(),
            scene3d: Default::default(),
            scene_refined: Default::default(),
            denoised: Default::default(),
            colour_cleaned: Default::default(),
        }
    }

    /// Tiny bright specks (glints on glass) far behind focus, with Defringe on (Chris, 29 Nov): a
    /// zoomed part cropped from the full-size Bokeh showed each speck as a pressed-in ring that the
    /// export (and a part's own Bokeh) didn't have. `relief`: the blurred half's fine detail.
    #[test]
    fn specks_in_the_blur_leave_no_rings_on_a_part_from_the_full_size_bokeh() {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let (w, h) = (1800usize, 1200usize);
        let specks = |mut s: Scene| {
            for (i, p) in s.image.px.iter_mut().enumerate() {
                let (x, y) = (i % w, i / w);
                *p = if x < w / 2 { [0.18, 0.12, 0.08] } else { [0.08, 0.07, 0.06] };
                if x >= w / 2 + 20 && x % 23 == 0 && y % 19 == 0 {
                    *p = [6.0, 3.0, 8.0];
                }
            }
            s
        };
        let lensed = |mut s: Scene| {
            s.make = "Nikon".into();
            s.camera = "Nikon Z 6".into();
            s.lens = Some(crate::lensprofile::LensShot { make: "Nikon".into(), lens: "NIKKOR Z 24-70mm f/4 S".into(), focal: 24.0, fnumber: 4.0, ..Default::default() });
            s
        };
        let full = lensed(specks(scene(w, h)));
        let preview = lensed(specks(scene(w, h)));
        let grid = crate::gradient::Grid { w, h, data: (0..w * h).map(|i| if i % w < w / 2 { 0.9 } else { 0.1 }).collect() };
        let depth = crate::scene::Refined {
            control: Arc::new(grid.clone()),
            sky: None,
            edges: Some(Arc::new(crate::edges::EdgeMaps::flat(&grid))),
            anchors: Some((1.0, 100.0)),
            focal_px: Some(300.0),
            ground: None,
            normals: None,
        };
        let _ = preview.scene_refined.set(Some(Arc::new(depth)));
        let mut settings = RenderSettings::default();
        settings.defringe_purple = 60.0;
        settings.creative.bokeh = crate::creative::Bokeh {
            enabled: true,
            mode: crate::creative::BokehMode::Manual,
            amount: 60.0,
            focus_auto: false,
            focus_u: 0.25,
            focus_v: 0.5,
            protect_subject: 0.0,
            ..Default::default()
        };
        let relief = |im: &image::RgbImage| -> f64 {
            let (iw, ih) = (im.width() as i32, im.height() as i32);
            let mut worst = 0.0f64;
            for y in 1..ih - 1 {
                for x in (iw * 6 / 10)..iw - 1 {
                    let v = |xx: i32, yy: i32| im.get_pixel(xx as u32, yy as u32)[1] as f64;
                    let lap = (4.0 * v(x, y) - v(x - 1, y) - v(x + 1, y) - v(x, y - 1) - v(x, y + 1)).abs();
                    worst = worst.max(lap);
                }
            }
            worst
        };
        let base = settings.clone();
        for (name, settings) in [
            ("defringe", base.clone()),
            ("lens", RenderSettings { lens_correct: 100.0, ..base.clone() }),
            ("noise", { let mut s = base.clone(); s.tools.noise = 50.0; s }),
        ] {
        eprintln!("== {name}: lens {}", crate::commands::lens_correction(&full, &settings).is_some());
        let m = Arc::new(Measured::default());
        for (rect, ow, oh) in [([0.6f32, 0.4, 0.7, 0.5], 180u32, 120u32), ([0.6, 0.4, 0.7, 0.5], 77, 51), ([0.62, 0.41, 0.66, 0.45], 144, 96), ([0.0, 0.0, 1.0, 1.0], 900, 600)] {
            let (a, wanted) = render_part(&full, &preview, m.clone(), &settings, rect, ow, oh).unwrap();
            if let Some(key) = wanted {
                if crate::commands::claim_full_creative(key) {
                    let (part, s, _, _) = prepare_area(&full, &preview, m.clone(), &settings, (0, 0, w, h), 1, 1.0);
                    assert!(crate::commands::make_full_creative(&part, &s, key));
                }
            }
            let (b, again) = render_part(&full, &preview, m.clone(), &settings, rect, ow, oh).unwrap();
            assert!(again.is_none(), "the full-size change is used");
            let diff: f64 = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.as_raw().len() as f64;
            let worst = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap();
            // The export's look: the area at full size (where the part is the full-size picture
            // itself), shrunk to the part's size.
            let (fw, fh) = (((rect[2] - rect[0]) * w as f32).round() as u32, ((rect[3] - rect[1]) * h as f32).round() as u32);
            let (t, _) = render_part(&full, &preview, m.clone(), &settings, rect, fw, fh).unwrap();
            let t = image::imageops::resize(&t, b.width(), b.height(), image::imageops::FilterType::Triangle);
            let cmp = |x: &image::RgbImage| {
                let d: Vec<i32> = x.as_raw().iter().zip(t.as_raw()).map(|(p, q)| (*p as i32 - *q as i32).abs()).collect();
                (d.iter().sum::<i32>() as f64 / d.len() as f64, *d.iter().max().unwrap())
            };
            eprintln!("{rect:?} {}x{}: own vs export {:?}, full-size crop vs export {:?}; own vs crop mean {diff:.2} worst {worst}; relief {:.0}/{:.0}", b.width(), b.height(), cmp(&a), cmp(&b), relief(&a), relief(&b));
            // Before the fix: worst 99 to 244 (rings) where the part was a half size or less.
            assert!(cmp(&b).1 <= 20, "{name} {rect:?}: the part from the full-size Bokeh isn't the export's look: {:?}", cmp(&b));
        }
        }
    }

    /// Zoomed in with Bokeh on (Chris, 29 Nov): once the whole photo's full-size change is made, a
    /// part is cropped from it instead of running Bokeh on itself, and looks the same.
    #[test]
    fn a_zoomed_part_from_the_full_size_bokeh_matches_one_run_on_the_part() {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let (w, h) = (480usize, 320usize);
        let full = scene(w, h);
        let preview = scene(w, h);
        let grid = crate::gradient::Grid { w, h, data: (0..w * h).map(|i| if i % w < w / 2 { 0.9 } else { 0.1 }).collect() };
        let depth = crate::scene::Refined {
            control: Arc::new(grid.clone()),
            sky: None,
            edges: Some(Arc::new(crate::edges::EdgeMaps::flat(&grid))),
            anchors: Some((1.0, 100.0)),
            focal_px: Some(300.0),
            ground: None,
            normals: None,
        };
        let _ = preview.scene_refined.set(Some(Arc::new(depth)));
        let mut settings = RenderSettings::default();
        settings.creative.bokeh = crate::creative::Bokeh {
            enabled: true,
            mode: crate::creative::BokehMode::Manual,
            amount: 60.0,
            focus_auto: false,
            focus_u: 0.25,
            focus_v: 0.5,
            protect_subject: 0.0,
            ..Default::default()
        };
        let m = Arc::new(Measured::default());
        for (rect, ow, oh) in [([0.3f32, 0.2, 0.8, 0.7], 240u32, 160u32), ([0.4, 0.3, 0.6, 0.5], 96, 64)] {
            let (a, wanted) = render_part(&full, &preview, m.clone(), &settings, rect, ow, oh).unwrap();
            if let Some(key) = wanted {
                assert!(crate::commands::claim_full_creative(key));
                let (part, s, _, _) = prepare_area(&full, &preview, m.clone(), &settings, (0, 0, w, h), 1, 1.0);
                assert_eq!(crate::commands::full_creative_key(&full, &s, &settings.removals), key, "the whole photo's key is the part's");
                let t = std::time::Instant::now();
                assert!(crate::commands::make_full_creative(&part, &s, key));
                eprintln!("full-size change {w} x {h}: {:?}", t.elapsed());
            }
            let (b, again) = render_part(&full, &preview, m.clone(), &settings, rect, ow, oh).unwrap();
            assert!(again.is_none(), "the full-size change is used");
            let diff: f64 = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.as_raw().len() as f64;
            let worst = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap();
            eprintln!("{rect:?}: mean diff {diff:.2} (of 255), worst {worst}");
            assert!(diff < 3.0, "the cropped change looks like the part's own: {diff}");
        }
    }
}
