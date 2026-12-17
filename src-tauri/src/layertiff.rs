//! Astro Stretch's layered result (Chris, 6 Dec): one 32-bit float, multi-page TIFF.
//!
//! Page 1 is the finished picture (flattened), so any app that reads only the first page (Photoshop
//! among them) still shows the result. Then one page per layer, bottom first: the Nebula (starless)
//! and the Stars on black, which go on top with Screen (or the Soft blend, when Stretch used it).
//!
//! Each page carries PageName (tag 285), PageNumber (297), NewSubfileType = page (254) and an
//! ImageDescription of our own: `{"rapidone":"layers","role":"composite"|"layer","name":…,"blend":…}`.
//! Written with the `tiff` crate (classic TIFF, uncompressed, RGB 32-bit float), so up to 4 GB in all.
//! Astro only: photography never writes or reads these.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::encoder::{colortype::RGB32Float, TiffEncoder};
use tiff::tags::Tag;

const PAGE_NAME: Tag = Tag::Unknown(285);
const PAGE_NUMBER: Tag = Tag::Unknown(297);
/// NewSubfileType's "one page of a multi-page image" bit.
const SUBFILE_PAGE: u32 = 2;

/// One page: its name, how it goes onto the pages below ("normal", "screen", "soft"), and its
/// pixels (RGB, interleaved, `w * h * 3`).
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub name: String,
    pub blend: String,
    pub rgb: Vec<f32>,
}

/// What a layered TIFF holds: the flattened picture and the layers, bottom first.
#[derive(Debug, Clone, PartialEq)]
pub struct Layered {
    pub width: u32,
    pub height: u32,
    pub composite: Vec<f32>,
    pub layers: Vec<Page>,
}

fn description(role: &str, name: &str, blend: &str) -> String {
    serde_json::json!({ "rapidone": "layers", "role": role, "name": name, "blend": blend }).to_string()
}

/// Writes the flattened picture then the layers (bottom first) to `path`, through a hidden
/// `.<name>.part` file swapped in at the end, so a failure leaves nothing half written.
pub fn write(path: &Path, width: u32, height: u32, composite: &[f32], layers: &[Page]) -> Result<(), String> {
    let n = (width as usize) * (height as usize) * 3;
    if composite.len() != n || layers.iter().any(|l| l.rgb.len() != n) {
        return Err("layered TIFF: a page isn't the picture's size".into());
    }
    let bytes = (n * 4) as u64 * (1 + layers.len() as u64);
    if bytes >= u32::MAX as u64 - (1 << 20) {
        return Err(format!("layered TIFF: {} MB is over a TIFF's 4 GB", bytes >> 20));
    }
    let dir = path.parent().ok_or("no folder")?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.part"));
    let res = (|| -> Result<(), tiff::TiffError> {
        let file = BufWriter::new(File::create(&tmp)?);
        let mut enc = TiffEncoder::new(file)?;
        let total = 1 + layers.len() as u16;
        let pages = std::iter::once(("composite", "Combined", "normal", composite))
            .chain(layers.iter().map(|l| ("layer", l.name.as_str(), l.blend.as_str(), &l.rgb[..])));
        for (i, (role, pname, blend, rgb)) in pages.enumerate() {
            let mut img = enc.new_image::<RGB32Float>(width, height)?;
            let e = img.encoder();
            e.write_tag(Tag::NewSubfileType, SUBFILE_PAGE)?;
            e.write_tag(PAGE_NAME, pname)?;
            e.write_tag(PAGE_NUMBER, &[i as u16, total][..])?;
            e.write_tag(Tag::ImageDescription, description(role, pname, blend).as_str())?;
            e.write_tag(Tag::Software, "RapidOne")?;
            img.write_data(rgb)?;
        }
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("couldn't write {}: {e}", path.display()));
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("couldn't write {}: {e}", path.display()))
}

/// Whether `path` is one of ours (page 1's description says so). False for any other TIFF.
pub fn is_layered(path: &Path) -> bool {
    let Ok(f) = File::open(path) else { return false };
    let Ok(mut d) = Decoder::new(std::io::BufReader::new(f)) else { return false };
    page_note(&mut d).is_some_and(|v| v["role"] == "composite") && d.more_images()
}

fn page_note<R: std::io::Read + std::io::Seek>(d: &mut Decoder<R>) -> Option<serde_json::Value> {
    let s = d.get_tag_ascii_string(Tag::ImageDescription).ok()?;
    let v: serde_json::Value = serde_json::from_str(s.trim_end_matches('\0')).ok()?;
    (v["rapidone"] == "layers").then_some(v)
}

/// Reads a layered TIFF back (every page, at full size, as 32-bit float).
pub fn read(path: &Path) -> Result<Layered, String> {
    let f = File::open(path).map_err(|e| format!("couldn't open {}: {e}", path.display()))?;
    let mut d = Decoder::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?.with_limits(Limits::unlimited());
    let mut composite = None;
    let mut layers = Vec::new();
    let (width, height) = d.dimensions().map_err(|e| e.to_string())?;
    loop {
        let note = page_note(&mut d).ok_or("not a RapidOne layered TIFF")?;
        if d.dimensions().map_err(|e| e.to_string())? != (width, height) {
            return Err("layered TIFF: pages of different sizes".into());
        }
        let rgb = match d.read_image().map_err(|e| e.to_string())? {
            DecodingResult::F32(v) => v,
            _ => return Err("layered TIFF: a page isn't 32-bit float".into()),
        };
        if rgb.len() != (width as usize) * (height as usize) * 3 {
            return Err("layered TIFF: a page isn't RGB".into());
        }
        let s = |k: &str| note[k].as_str().unwrap_or_default().to_string();
        if note["role"] == "composite" && composite.is_none() {
            composite = Some(rgb);
        } else {
            layers.push(Page { name: s("name"), blend: s("blend"), rgb });
        }
        if !d.more_images() {
            break;
        }
        d.next_image().map_err(|e| e.to_string())?;
    }
    Ok(Layered { width, height, composite: composite.ok_or("layered TIFF: no combined page")?, layers })
}

// ---------------------------------------------------------------------------------------------
// In Edit (astro mode's TIF layers, Chris 6 Dec): each layer opens as its own picture, under a
// path no real file can have (the file's, then a NUL, then "layer:" and the layer's name), so
// Edit's scene cache, renders and edits work per layer, and are put together by `composite`.
// ---------------------------------------------------------------------------------------------

const LAYER_MARK: &str = "\u{0}layer:";

/// The path Edit knows one layer of `file` by.
pub fn layer_path(file: &str, name: &str) -> String {
    format!("{file}{LAYER_MARK}{name}")
}

/// The file and layer name of a layer's path; None for any real path.
pub fn split_layer_path(path: &str) -> Option<(&str, &str)> {
    path.split_once(LAYER_MARK)
}

/// Whether `path` names one layer of a layered TIFF (never a real file).
pub fn is_layer_path(path: &Path) -> bool {
    path.to_str().is_some_and(|p| split_layer_path(p).is_some())
}

/// One page's pixels: the named layer's, or the finished picture's (None). Pages before it are
/// skipped without being decoded.
pub fn read_page(path: &Path, layer: Option<&str>) -> Result<(u32, u32, Vec<f32>), String> {
    let f = File::open(path).map_err(|e| format!("couldn't open {}: {e}", path.display()))?;
    let mut d = Decoder::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?.with_limits(Limits::unlimited());
    loop {
        let note = page_note(&mut d).ok_or("not a RapidOne layered TIFF")?;
        let hit = match layer {
            None => note["role"] == "composite",
            Some(name) => note["role"] == "layer" && note["name"] == name,
        };
        if hit {
            let (w, h) = d.dimensions().map_err(|e| e.to_string())?;
            return match d.read_image().map_err(|e| e.to_string())? {
                DecodingResult::F32(v) if v.len() == (w as usize) * (h as usize) * 3 => Ok((w, h, v)),
                _ => Err("layered TIFF: a page isn't 32-bit float RGB".into()),
            };
        }
        if !d.more_images() {
            return Err(format!("{} has no layer {}", path.display(), layer.unwrap_or("(combined)")));
        }
        d.next_image().map_err(|e| e.to_string())?;
    }
}

/// A layer as the TIF layers panel lists it.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct LayerInfo {
    pub name: String,
    pub blend: String,
}

/// The layers of a layered TIFF, bottom first, without reading their pixels; None for any other file.
pub fn layer_list(path: &Path) -> Option<Vec<LayerInfo>> {
    let f = File::open(path).ok()?;
    let mut d = Decoder::new(std::io::BufReader::new(f)).ok()?;
    let first = page_note(&mut d)?;
    if first["role"] != "composite" {
        return None;
    }
    let mut out = Vec::new();
    while d.more_images() {
        d.next_image().ok()?;
        let note = page_note(&mut d)?;
        let s = |k: &str| note[k].as_str().unwrap_or_default().to_string();
        out.push(LayerInfo { name: s("name"), blend: s("blend") });
    }
    (!out.is_empty()).then_some(out)
}

/// The TIF layers panel: the photo's layers (bottom first), or None when it isn't a layered TIFF.
#[tauri::command]
pub async fn astro_tif_layers(path: String) -> Option<Vec<LayerInfo>> {
    tauri::async_runtime::spawn_blocking(move || layer_list(Path::new(&path))).await.ok().flatten()
}

/// `top` put onto `acc` (both RGB, 0..1, display values) by its blend: "screen", "soft" (Stretch's
/// gentler star blend) or "normal" (replaces it).
pub fn composite(acc: &mut [f32], top: &[f32], blend: &str) {
    for (a, &t) in acc.iter_mut().zip(top) {
        let t = t.clamp(0.0, 1.0);
        let b = a.clamp(0.0, 1.0);
        *a = match blend {
            "screen" => 1.0 - (1.0 - b) * (1.0 - t),
            "soft" => (b + t * (1.0 - b) * (1.0 - b)).clamp(0.0, 1.0),
            _ => t,
        };
    }
}

// ---------------------------------------------------------------------------------------------
// The Both layer (Chris, 11 Dec): the top entry of the TIF layers list. It isn't a page of the file
// but an edit of the layers below as put together (an adjustment layer): Edit sends it last in the
// list with the blend `ADJUST`, named `BOTH_PREFIX` + a key of the layers below's edits. The layers
// below are then rendered without the crop (Both carries the photo's; each keeps its own Keystone sliders), put
// together in 16 bits, and that picture is Both's scene, kept here so its masks, Pick and Patch
// (which ask for its layer path) read the same picture its sliders edit.
// ---------------------------------------------------------------------------------------------

/// The Both entry's blend: it edits the layers below as put together.
pub const ADJUST: &str = "adjust";
/// The start of the Both entry's name (the rest keys the layers below's edits).
pub const BOTH_PREFIX: &str = "Both#";

/// The picture layers, and the Both entry when it's there with its eye on.
pub fn split_adjust(layers: &[crate::commands::LayerRender]) -> (&[crate::commands::LayerRender], Option<&crate::commands::LayerRender>) {
    match layers.last() {
        Some(l) if l.blend == ADJUST => (&layers[..layers.len() - 1], l.visible.then_some(l)),
        _ => (layers, None),
    }
}

/// A layer's edit without the crop (straighten and quarter turns included), which every layer
/// shares and is done last in the pipeline, so Both does it once, on the layers put together.
/// Each layer's own Keystone sliders stay its own, as before Both.
pub fn without_geometry(s: &crate::pipeline::RenderSettings) -> crate::pipeline::RenderSettings {
    crate::pipeline::RenderSettings { crop: Default::default(), ..s.clone() }
}

/// Both's pictures kept: its layer path, the size, the scene. The newest last.
static BOTH: std::sync::Mutex<Vec<(String, (usize, usize), std::sync::Arc<crate::develop::Scene>)>> = std::sync::Mutex::new(Vec::new());
/// A few: the preview-size picture and the smaller ones while a slider moves, for one or two edits.
const BOTH_KEPT: usize = 4;

/// Both's picture for this layer path made from layers of this size, if kept.
pub fn both_kept(layer_path: &str, size: (usize, usize)) -> Option<std::sync::Arc<crate::develop::Scene>> {
    BOTH.lock().unwrap().iter().find(|(p, s, _)| p == layer_path && *s == size).map(|(_, _, sc)| sc.clone())
}

/// Keeps Both's picture (the oldest goes past `BOTH_KEPT`; another file's go at once).
pub fn keep_both(layer_path: &str, size: (usize, usize), scene: std::sync::Arc<crate::develop::Scene>) {
    let file = split_layer_path(layer_path).map(|(f, _)| f.to_string()).unwrap_or_default();
    let mut kept = BOTH.lock().unwrap();
    kept.retain(|(p, s, _)| !(p == layer_path && *s == size) && split_layer_path(p).is_some_and(|(f, _)| f == file));
    kept.push((layer_path.to_string(), size, scene));
    while kept.len() > BOTH_KEPT {
        kept.remove(0);
    }
}

/// The largest of Both's pictures kept for this layer path (what its masks and Pick read).
pub fn both_largest(layer_path: &str) -> Option<std::sync::Arc<crate::develop::Scene>> {
    BOTH.lock().unwrap().iter().filter(|(p, _, _)| p == layer_path).max_by_key(|(_, (w, h), _)| w * h).map(|(_, _, s)| s.clone())
}

/// Whether a layer name is the Both entry's.
pub fn is_both(name: &str) -> bool {
    name.starts_with(BOTH_PREFIX)
}

/// Both's full-size picture, for zoomed-in detail: one, the latest.
static BOTH_FULL: std::sync::Mutex<Option<(String, std::sync::Arc<crate::develop::Scene>)>> = std::sync::Mutex::new(None);

/// Both's full-size picture for this layer path, made by `make` when it isn't the one kept.
pub fn both_full(layer_path: &str, make: impl FnOnce() -> Result<crate::develop::Scene, String>) -> Result<std::sync::Arc<crate::develop::Scene>, String> {
    if let Some((p, s)) = BOTH_FULL.lock().unwrap().as_ref() {
        if p == layer_path {
            return Ok(s.clone());
        }
    }
    // The last one goes first: at full size it is big.
    *BOTH_FULL.lock().unwrap() = None;
    let s = std::sync::Arc::new(make()?);
    *BOTH_FULL.lock().unwrap() = Some((layer_path.to_string(), s.clone()));
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(w: u32, h: u32, k: f32) -> Vec<f32> {
        (0..w * h * 3).map(|i| (i as f32 * k).sin().abs() * 1.7).collect()
    }

    #[test]
    fn writes_then_reads_back_every_page_exactly() {
        let dir = std::env::temp_dir().join(format!("rapidone-layertiff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("M 45_layers.tif");
        let (w, h) = (37, 23);
        let composite = ramp(w, h, 0.013);
        let layers = vec![
            Page { name: "Nebula".into(), blend: "normal".into(), rgb: ramp(w, h, 0.031) },
            Page { name: "Stars".into(), blend: "screen".into(), rgb: ramp(w, h, 0.057) },
        ];
        write(&path, w, h, &composite, &layers).unwrap();
        assert!(!dir.join(".M 45_layers.tif.part").exists());
        assert!(is_layered(&path));

        let back = read(&path).unwrap();
        assert_eq!((back.width, back.height), (w, h));
        // Bit for bit, values above white (1.0) kept.
        assert_eq!(back.composite, composite);
        assert_eq!(back.layers, layers);
        assert!(back.composite.iter().any(|&v| v > 1.0));

        // The tags other apps go by: names, page numbers, subfile type.
        let mut d = Decoder::new(File::open(&path).unwrap()).unwrap();
        let mut names = Vec::new();
        for i in 0..3u16 {
            names.push(d.get_tag_ascii_string(PAGE_NAME).unwrap());
            assert_eq!(d.get_tag_u16_vec(PAGE_NUMBER).unwrap(), vec![i, 3]);
            assert_eq!(d.get_tag_u32(Tag::NewSubfileType).unwrap(), SUBFILE_PAGE);
            if i < 2 {
                d.next_image().unwrap();
            }
        }
        assert!(!d.more_images());
        assert_eq!(names, ["Combined", "Nebula", "Stars"]);

        // The image crate (what Edit opens TIFFs with today) still reads page 1 as the finished picture.
        let first = image::open(&path).unwrap().to_rgb32f();
        assert_eq!(first.as_raw(), &composite);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_ordinary_tiff_is_not_layered() {
        let dir = std::env::temp_dir().join(format!("rapidone-layertiff-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plain.tif");
        let mut enc = TiffEncoder::new(File::create(&path).unwrap()).unwrap();
        enc.write_image::<RGB32Float>(4, 3, &[0.5f32; 36]).unwrap();
        assert!(!is_layered(&path));
        assert!(read(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_page_of_the_wrong_size_is_refused() {
        let path = std::env::temp_dir().join("rapidone-layertiff-never.tif");
        let bad = vec![Page { name: "Stars".into(), blend: "screen".into(), rgb: vec![0.0; 5] }];
        assert!(write(&path, 2, 2, &[0.0; 12], &bad).is_err());
        assert!(!path.exists());
    }
    #[test]
    fn layer_paths_and_pages() {
        let dir = std::env::temp_dir().join(format!("rapidone-layertiff-pages-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x_layers.tif");
        let (w, h) = (5, 4);
        let layers = vec![
            Page { name: "Nebula".into(), blend: "normal".into(), rgb: ramp(w, h, 0.2) },
            Page { name: "Stars".into(), blend: "screen".into(), rgb: ramp(w, h, 0.3) },
        ];
        write(&path, w, h, &ramp(w, h, 0.1), &layers).unwrap();
        let p = path.to_string_lossy().to_string();
        let lp = layer_path(&p, "Stars");
        assert_eq!(split_layer_path(&lp), Some((p.as_str(), "Stars")));
        assert!(is_layer_path(Path::new(&lp)) && !is_layer_path(&path));
        assert_eq!(read_page(&path, Some("Stars")).unwrap().2, layers[1].rgb);
        assert_eq!(read_page(&path, None).unwrap().2, ramp(w, h, 0.1));
        assert!(read_page(&path, Some("Moon")).is_err());
        let names: Vec<_> = layer_list(&path).unwrap().into_iter().map(|l| (l.name, l.blend)).collect();
        assert_eq!(names, [("Nebula".to_string(), "normal".to_string()), ("Stars".to_string(), "screen".to_string())]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn screen_matches_stretch() {
        let mut acc = vec![0.2, 0.5, 0.9];
        composite(&mut acc, &[0.5, 0.0, 1.0], "screen");
        let want = [1.0 - 0.8 * 0.5, 0.5, 1.0];
        assert!(acc.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6));
    }
    /// Edit's side: the file opens as its finished picture in float (no 8-bit steps), each layer by
    /// its layer path, and the layered render is the layers' own renders put together.
    #[test]
    fn edit_opens_and_renders_the_layers() {
        let dir = std::env::temp_dir().join(format!("rapidone-layertiff-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x_layers.tif");
        let (w, h) = (16, 12);
        let grey = |v: f32| vec![v; (w * h * 3) as usize];
        let layers = vec![
            Page { name: "Nebula".into(), blend: "normal".into(), rgb: grey(0.3001) },
            Page { name: "Stars".into(), blend: "screen".into(), rgb: grey(0.2) },
        ];
        write(&path, w, h, &grey(0.4401), &layers).unwrap();
        let p = path.to_string_lossy().to_string();

        let flat = crate::develop::develop_scene(&path, 4000).unwrap();
        let nebula = crate::develop::develop_scene(Path::new(&layer_path(&p, "Nebula")), 4000).unwrap();
        assert_eq!((flat.image.width, flat.image.height), (16, 12));
        // 0.4401 and 0.3001 fall between 8-bit steps: read as floats, they stay apart from them.
        let lin = |v: f32| ((v + 0.055) / 1.055f32).powf(2.4);
        let eight = |v: f32| lin((v * 255.0).round() / 255.0);
        let g = |s: &crate::develop::Scene| s.image.px[0][1];
        assert!((g(&flat) - lin(0.4401)).abs() < 1e-4 && (g(&flat) - eight(0.4401)).abs() > 1e-4);
        assert!((g(&nebula) - lin(0.3001)).abs() < 1e-4);

        let settings = crate::pipeline::RenderSettings::default();
        let render = |name: &str, visible: bool, blend: &str| crate::commands::LayerRender { name: name.into(), settings: settings.clone(), visible, blend: blend.into() };
        let dev = |lp: &str| crate::develop::develop_scene(Path::new(lp), 4000).map(std::sync::Arc::new);
        let (both, _) = crate::commands::render_layered(&p, &[render("Nebula", true, "normal"), render("Stars", true, "screen")], false, dev).unwrap();
        let one = |name: &str| crate::commands::render_image(&dev(&layer_path(&p, name)).unwrap(), &settings).to_rgb32f();
        let (n, st) = (one("Nebula"), one("Stars"));
        let mut want = n.as_raw().clone();
        composite(&mut want, st.as_raw(), "screen");
        let got = both.to_rgb32f();
        assert!(got.as_raw().iter().zip(&want).all(|(a, b)| (a - b).abs() <= 1.0 / 255.0 + 1e-6));
        // Stars' eye off: the Nebula alone.
        let (neb_only, _) = crate::commands::render_layered(&p, &[render("Nebula", true, "normal"), render("Stars", false, "screen")], false, dev).unwrap();
        assert!(neb_only.to_rgb32f().as_raw().iter().zip(n.as_raw()).all(|(a, b)| (a - b).abs() <= 1.0 / 255.0 + 1e-6));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Photography: an ordinary 32-bit float TIFF still opens exactly as before (the 8-bit way),
    /// as the image crate's decode gives it.
    #[test]
    fn an_ordinary_float_tiff_opens_as_before() {
        let dir = std::env::temp_dir().join(format!("rapidone-layertiff-ord-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plain.tif");
        let mut enc = TiffEncoder::new(File::create(&path).unwrap()).unwrap();
        enc.write_image::<RGB32Float>(4, 3, &[0.4401f32; 36]).unwrap();
        let s = crate::develop::develop_scene(&path, 4000).unwrap();
        let lin = |v: f32| ((v + 0.055) / 1.055f32).powf(2.4);
        let eight = lin((0.4401f32 * 255.0).round() / 255.0);
        assert!((s.image.px[0][1] - eight).abs() < 1e-5);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Zoomed in on a layered TIFF: each layer's part at full resolution, put together, is the same
    /// crop of the whole layered render (and the whole of it, the whole render).
    #[test]
    fn layered_detail_is_the_crop_of_the_layered_render() {
        let dir = std::env::temp_dir().join(format!("rapidone-layertiff-detail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x_layers.tif");
        let (w, h) = (96u32, 64u32);
        let pattern = |k: f32| -> Vec<f32> {
            (0..w * h)
                .flat_map(|i| {
                    let (x, y) = ((i % w) as f32, (i / w) as f32);
                    let v = 0.5 + 0.4 * ((x * k).sin() * (y * 0.7 * k).cos());
                    [v, v * 0.8, v * 0.6]
                })
                .collect()
        };
        let layers = vec![
            Page { name: "Nebula".into(), blend: "normal".into(), rgb: pattern(0.13) },
            Page { name: "Stars".into(), blend: "screen".into(), rgb: pattern(0.41).iter().map(|v| (v - 0.6).max(0.0)).collect() },
        ];
        write(&path, w, h, &pattern(0.2), &layers).unwrap();
        let p = path.to_string_lossy().to_string();
        let mut nebula = crate::pipeline::RenderSettings::default();
        nebula.exposure = 0.4;
        let stars = crate::pipeline::RenderSettings::default();
        let renders = vec![
            crate::commands::LayerRender { name: "Nebula".into(), settings: nebula, visible: true, blend: "normal".into() },
            crate::commands::LayerRender { name: "Stars".into(), settings: stars, visible: true, blend: "screen".into() },
        ];
        let dev = |lp: &str| crate::develop::develop_scene(Path::new(lp), 4000).map(std::sync::Arc::new);
        let measured = |_: &str, _: &std::sync::Arc<crate::develop::Scene>, _: &crate::pipeline::RenderSettings| std::sync::Arc::new(crate::pipeline::Measured::default());
        let (whole, _) = crate::commands::render_layered(&p, &renders, false, dev).unwrap();
        let whole = whole.to_rgb8();
        let close = |a: &image::RgbImage, b: &image::RgbImage| {
            assert_eq!(a.dimensions(), b.dimensions());
            let worst = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap();
            assert!(worst <= 2, "differs by {worst} levels");
        };
        let all = crate::commands::render_layered_part(&p, &renders, [0.0, 0.0, 1.0, 1.0], w, h, dev, dev, measured).unwrap();
        close(&all, &whole);
        // The middle at 1:1: the same pixels as the whole render there.
        let part = crate::commands::render_layered_part(&p, &renders, [0.25, 0.25, 0.75, 0.75], w / 2, h / 2, dev, dev, measured).unwrap();
        let crop = image::imageops::crop_imm(&whole, w / 4, h / 4, w / 2, h / 2).to_image();
        close(&part, &crop);
        // Stars' eye off: the Nebula's own part.
        let mut neb_only = renders.clone();
        neb_only[1].visible = false;
        let alone = crate::commands::render_layered_part(&p, &neb_only, [0.25, 0.25, 0.75, 0.75], w / 2, h / 2, dev, dev, measured).unwrap();
        let (neb, _) = crate::commands::render_layered(&p, &neb_only, false, dev).unwrap();
        close(&alone, &image::imageops::crop_imm(&neb.to_rgb8(), w / 4, h / 4, w / 2, h / 2).to_image());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The Both entry (Chris, 11 Dec): with no edit it gives the layers' own picture (crop done
    /// once, on top); its edit works on the layers as put together; its masks read that picture;
    /// zoomed in, its part is the crop of its whole render.
    #[test]
    fn both_edits_the_layers_put_together() {
        let dir = std::env::temp_dir().join(format!("rapidone-layertiff-both-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x_layers.tif");
        let (w, h) = (96u32, 64u32);
        let pattern = |k: f32| -> Vec<f32> {
            (0..w * h)
                .flat_map(|i| {
                    let (x, y) = ((i % w) as f32, (i / w) as f32);
                    let v = 0.4 + 0.3 * ((x * k).sin() * (y * 0.7 * k).cos());
                    [v, v * 0.8, v * 0.6]
                })
                .collect()
        };
        let layers = vec![
            Page { name: "Nebula".into(), blend: "normal".into(), rgb: pattern(0.13) },
            Page { name: "Stars".into(), blend: "screen".into(), rgb: pattern(0.41).iter().map(|v| (v - 0.5).max(0.0)).collect() },
        ];
        write(&path, w, h, &pattern(0.2), &layers).unwrap();
        let p = path.to_string_lossy().to_string();
        let crop = crate::crop::Crop { x0: 0.125, y0: 0.25, x1: 0.875, y1: 0.75, ..Default::default() };
        let mut nebula = crate::pipeline::RenderSettings { crop, ..Default::default() };
        nebula.exposure = 0.3;
        let stars = crate::pipeline::RenderSettings { crop, ..Default::default() };
        let plain = vec![
            crate::commands::LayerRender { name: "Nebula".into(), settings: nebula, visible: true, blend: "normal".into() },
            crate::commands::LayerRender { name: "Stars".into(), settings: stars, visible: true, blend: "screen".into() },
        ];
        let both_at = |name: &str, settings: crate::pipeline::RenderSettings| {
            let mut l = plain.clone();
            l.push(crate::commands::LayerRender { name: name.into(), settings, visible: true, blend: ADJUST.into() });
            l
        };
        let dev = |lp: &str| crate::develop::develop_scene(Path::new(lp), 4000).map(std::sync::Arc::new);
        let close = |a: &image::RgbImage, b: &image::RgbImage, most: i32| {
            assert_eq!(a.dimensions(), b.dimensions());
            let worst = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap();
            assert!(worst <= most, "differs by {worst} levels");
        };
        let name = format!("{BOTH_PREFIX}t1");
        // Before any render its masks have no picture to read.
        assert!(crate::develop::develop_scene(Path::new(&layer_path(&p, &name)), 4000).is_err());

        let (alone, _) = crate::commands::render_layered(&p, &plain, false, dev).unwrap();
        let neutral = crate::pipeline::RenderSettings { crop, ..Default::default() };
        let (with_both, _) = crate::commands::render_layered(&p, &both_at(&name, neutral.clone()), false, dev).unwrap();
        close(&with_both.to_rgb8(), &alone.to_rgb8(), 2);

        // Both's exposure brightens the whole picture; its eye off leaves the layers alone.
        let brighter = crate::pipeline::RenderSettings { exposure: 0.5, ..neutral.clone() };
        let (up, _) = crate::commands::render_layered(&p, &both_at(&name, brighter.clone()), false, dev).unwrap();
        let mean = |i: &image::DynamicImage| i.to_rgb8().as_raw().iter().map(|&v| v as f64).sum::<f64>();
        assert!(mean(&up) > mean(&alone) * 1.1);
        let mut off = both_at(&name, brighter.clone());
        off[2].visible = false;
        let (hidden, _) = crate::commands::render_layered(&p, &off, false, dev).unwrap();
        close(&hidden.to_rgb8(), &alone.to_rgb8(), 0);

        // Its masks and Pick read the layers as put together (uncropped, the layers' size).
        let seen = crate::develop::develop_scene(Path::new(&layer_path(&p, &name)), 4000).unwrap();
        assert_eq!((seen.image.width, seen.image.height), (w as usize, h as usize));

        // Zoomed in: the middle of Both's render at 1:1.
        let measured = |_: &str, _: &std::sync::Arc<crate::develop::Scene>, _: &crate::pipeline::RenderSettings| std::sync::Arc::new(crate::pipeline::Measured::default());
        let whole = up.to_rgb8();
        let (cw, ch) = whole.dimensions();
        let part = crate::commands::render_layered_part(&p, &both_at(&name, brighter), [0.25, 0.25, 0.75, 0.75], cw / 2, ch / 2, dev, dev, measured).unwrap();
        close(&part, &image::imageops::crop_imm(&whole, cw / 4, ch / 4, cw / 2, ch / 2).to_image(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
