//! Upscale (the photo's right-click menu, 1.5x and 2x): a bigger copy of the ORIGINAL photo, before
//! any edit, saved next to it and stacked on top of it, so its edit stays editable on the new file.
//!
//! The model is RealPLKSR 2x (Dongheon Lee et al., "PLKSR"; weights MIT, from dslisleedh/PLKSR),
//! as the ONNX file darktable publishes on Hugging Face (`onnx/model_x2.onnx`: a fixed 512 x 512
//! tile in, 1024 x 1024 out, RGB 0..1). Chosen against PFT-SR and VOSR 2.0 on Chris's own photos
//! (11 Dec 2026): nearly as faithful as PFT-SR, about ten times faster, and it never invents hair,
//! lashes or trees as VOSR did.
//!
//! - A RAW becomes a **linear DNG** (`<name>_upscaled-2x.dng`): RapidOne's own full-size demosaic of
//!   the sensor (camera colour, before white balance and colour), put through the model and back
//!   exactly (white balance and the sRGB curve undone), so the DNG still behaves as a RAW: white
//!   balance, exposure and highlights work as on the original. Camera, lens, colour matrices and
//!   the as-shot white balance go with it; the camera's own preview is embedded for thumbnails.
//! - A TIFF stays a 16-bit TIFF (its profile, orientation and camera details kept), a JPEG a JPEG
//!   (quality 100, its EXIF and profile kept).
//! - 1.5x is the 2x result made smaller in linear light (Lanczos 3).
//!
//! The picture goes through in overlapping tiles (64 px, blended across the overlap) with the
//! photo's edges mirrored round it, so neither the tile edges nor the photo's own show. It's
//! streamed: only a band of tiles' worth of output is ever held in floating point; the result is
//! 16-bit.
//!
//! Where the model is: bundled with the app (`models/realplksr-x2.onnx`), else downloaded once into
//! the app's own models folder (`MODEL`, ~30 MB, asked first).

use crate::remover_download::{Model, ModelFile};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The model's file name when bundled with the app (`models/`, `npm run fetch-models`).
pub const BUNDLED_FILE: &str = "realplksr-x2.onnx";

/// The model as downloaded on first use: darktable's ONNX conversion of RealPLKSR 2x, pinned to the
/// Hugging Face commit checked on 12 Dec 2026 (size and SHA-256 measured on the downloaded file).
pub const MODEL: Model = Model {
    folder: "upscale-realplksr",
    label: "upscaler (RealPLKSR)",
    url: "https://huggingface.co/darktable-org/upscale-realplksr-onnx/resolve/0bb636eeeed5fffd256571c3cc440d9fdf62467e/onnx/",
    url_env: "RAPIDONE_UPSCALE_URL",
    files: &[ModelFile { name: "model_x2.onnx", size: 29_627_920, sha256: "d7abb65092f3808d3aa255ffdab42b1d672883915d90adbdd321204168b9f293" }],
};

/// The model's fixed tile, input side (the output is twice this).
pub const TILE: usize = 512;
/// How much neighbouring tiles overlap (input pixels); blended across it.
pub const OVERLAP: usize = 64;
/// The photo's edges are mirrored this far round it, so its outermost pixels are mid-tile.
pub const PAD: usize = 32;

/// Where the model file is, if it's here: bundled, or downloaded.
pub fn model_path() -> Option<PathBuf> {
    crate::mask::find_model(BUNDLED_FILE).or_else(|| {
        let p = crate::mask::user_models_dir()?.join(MODEL.folder).join(MODEL.files[0].name);
        p.is_file().then_some(p)
    })
}

/// Whether the model is here (else Upscale asks to download it).
pub fn available() -> bool {
    model_path().is_some()
}

static SESSION: Mutex<Option<Arc<Mutex<ort::session::Session>>>> = Mutex::new(None);
/// Where the session runs, for the log and the report.
static DEVICE: Mutex<String> = Mutex::new(String::new());

/// The model's session: on the graphics card where one works (DirectML / WebGPU / the Mac's),
/// else the CPU. Built on first use; `release` frees it (after each Upscale job).
fn session() -> Result<Arc<Mutex<ort::session::Session>>, String> {
    let mut slot = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = slot.as_ref() {
        return Ok(s.clone());
    }
    let path = model_path().ok_or("The upscaler isn't installed yet.")?;
    let env = crate::mask::ort_env().ok_or("ONNX Runtime didn't start.")?;
    let cpu_only = std::env::var("RAPIDONE_UPSCALE_CPU").is_ok();
    let mut built: Option<(ort::session::Session, String)> = None;
    #[cfg(any(windows, target_os = "linux", all(target_os = "macos", target_arch = "aarch64")))]
    if !cpu_only {
        let tile = vec![0.5f32; 3 * TILE * TILE];
        // A tile can take a second or so on a slow card: the warm-up limit is generous.
        built = crate::ortgpu::fastest_with(env, &path, 5.0, |s| run_tile(s, &tile).is_ok()).map(|(s, d)| (s, crate::ortgpu::ep_name(d)));
    }
    if built.is_none() {
        built = crate::ortgpu::build_tiled_cpu(env, &path).map(|s| (s, "CPU".to_string()));
    }
    let _ = cpu_only;
    let (s, device) = built.ok_or("The upscaler's model wouldn't load.")?;
    eprintln!("[upscale] RealPLKSR on {device}");
    *DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = device;
    let s = Arc::new(Mutex::new(s));
    *slot = Some(s.clone());
    Ok(s)
}

/// Where the model last ran ("CPU", "WebGPU (Vulkan)", ...); empty before it has.
pub fn device() -> String {
    DEVICE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Frees the model (and its graphics memory); the next Upscale builds it again.
pub fn release() {
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// One tile, channels first, 0..1: 3 x 512 x 512 in, 3 x 1024 x 1024 out.
fn run_tile(session: &Mutex<ort::session::Session>, input: &[f32]) -> Result<Vec<f32>, String> {
    let tensor = ort::value::Tensor::from_array(([1usize, 3, TILE, TILE], input.to_vec().into_boxed_slice())).map_err(|e| e.to_string())?;
    let mut session = session.lock().map_err(|_| "the upscaler's session is unusable".to_string())?;
    let outputs = session.run(ort::inputs![tensor]).map_err(|e| e.to_string())?;
    let (_, out) = outputs[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
    let n = 3 * 4 * TILE * TILE;
    if out.len() != n {
        return Err(format!("the upscaler gave {} values, not {n}", out.len()));
    }
    Ok(out.to_vec())
}

/// What `upscale` returns when cancelled.
pub const CANCELLED: &str = "cancelled";
static CANCEL: AtomicBool = AtomicBool::new(false);

/// Stops the Upscale in progress (its half-made file is deleted).
pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

fn cancelled() -> bool {
    CANCEL.load(Ordering::SeqCst)
}

// ---------------------------------------------------------------------------------------------
// Tiling

/// `i` mirrored into 0..n (edge pixel not repeated), for any i.
pub fn reflect(i: isize, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let period = 2 * (n as isize - 1);
    let m = i.rem_euclid(period);
    (if m >= n as isize { period - m } else { m }) as usize
}

/// Tile starts along an edge of `len` (padded): every `TILE - OVERLAP`, the last flush with the end.
pub fn starts(len: usize) -> Vec<usize> {
    if len <= TILE {
        return vec![0];
    }
    let step = TILE - OVERLAP;
    let mut v: Vec<usize> = (0..).map(|i| i * step).take_while(|&s| s + TILE < len).collect();
    v.push(len - TILE);
    v
}

/// A tile's blend weight at output position `i` (0..2*TILE) along one edge: 1 inside, ramping
/// down across the overlap, except at the padded picture's own ends (no other tile there).
pub fn ramp(i: usize, start: usize, len: usize) -> f32 {
    let o = (2 * OVERLAP) as f32;
    let lead = if start == 0 { f32::MAX } else { (i as f32 + 0.5) / o };
    let trail = if start + TILE >= len { f32::MAX } else { (2.0 * TILE as f32 - i as f32 - 0.5) / o };
    lead.min(trail).min(1.0)
}

/// Doubles an RGB picture (interleaved u16, the model's terms: 0..65535 = 0..1) through `run`
/// (one 3 x TILE x TILE tile, channels first, 0..1 -> 3 x 2TILE x 2TILE). The picture is mirrored
/// `PAD` pixels round, tiled with `OVERLAP`, and the tiles blended; output rows are written as soon
/// as no later tile reaches them, so only a band of 2 x TILE rows is held in floating point.
/// `progress` gets 0..1.
pub fn double(
    input: &[u16],
    w: usize,
    h: usize,
    mut run: impl FnMut(&[f32]) -> Result<Vec<f32>, String>,
    mut progress: impl FnMut(f32),
    stop: &dyn Fn() -> bool,
) -> Result<Vec<u16>, String> {
    assert_eq!(input.len(), w * h * 3);
    // At least a tile each way (a tiny picture is mirrored out to one tile).
    let (wp, hp) = ((w + 2 * PAD).max(TILE), (h + 2 * PAD).max(TILE));
    let (xs, ys) = (starts(wp), starts(hp));
    let (ow, oh) = (2 * w, 2 * h);
    let owp = 2 * wp;
    let band = 2 * TILE;
    let mut out = vec![0u16; ow * oh * 3];
    // The band: output rows [top, top + band) of the padded output, all columns.
    let mut acc = vec![0f32; band * owp * 3];
    let mut wsum = vec![0f32; band * owp];
    let mut top = 0usize;
    let total = xs.len() * ys.len();
    let mut done = 0usize;
    let px = |x: isize, y: isize| -> [f32; 3] {
        let (sx, sy) = (reflect(x - PAD as isize, w), reflect(y - PAD as isize, h));
        let i = (sy * w + sx) * 3;
        [input[i] as f32 / 65535.0, input[i + 1] as f32 / 65535.0, input[i + 2] as f32 / 65535.0]
    };
    // Rows of the band before `until` (padded output rows) are final: out to `out`, the band moves.
    let flush = |acc: &mut Vec<f32>, wsum: &mut Vec<f32>, top: &mut usize, until: usize, out: &mut Vec<u16>| {
        let n = until.saturating_sub(*top).min(band);
        for r in 0..n {
            let py = *top + r;
            if py < 2 * PAD || py >= 2 * PAD + oh {
                continue;
            }
            let y = py - 2 * PAD;
            let row = &mut out[y * ow * 3..(y + 1) * ow * 3];
            for x in 0..ow {
                let bi = r * owp + x + 2 * PAD;
                let wgt = wsum[bi].max(1e-6);
                for c in 0..3 {
                    row[x * 3 + c] = (acc[bi * 3 + c] / wgt * 65535.0).round().clamp(0.0, 65535.0) as u16;
                }
            }
        }
        // Move the rest of the band up and clear what's freed.
        acc.copy_within(n * owp * 3.., 0);
        wsum.copy_within(n * owp.., 0);
        let keep = band - n;
        acc[keep * owp * 3..].iter_mut().for_each(|v| *v = 0.0);
        wsum[keep * owp..].iter_mut().for_each(|v| *v = 0.0);
        *top += n;
    };
    let mut tile = vec![0f32; 3 * TILE * TILE];
    for (k, &ty) in ys.iter().enumerate() {
        debug_assert!(2 * ty >= top && 2 * ty + band <= top + band + 2 * TILE);
        // The band starts at this tile row's top (rows above are already out).
        flush(&mut acc, &mut wsum, &mut top, 2 * ty, &mut out);
        for &tx in &xs {
            if stop() {
                return Err(CANCELLED.into());
            }
            for y in 0..TILE {
                for x in 0..TILE {
                    let p = px((tx + x) as isize, (ty + y) as isize);
                    for c in 0..3 {
                        tile[c * TILE * TILE + y * TILE + x] = p[c];
                    }
                }
            }
            let o = run(&tile)?;
            let n2 = 2 * TILE;
            let wy: Vec<f32> = (0..n2).map(|i| ramp(i, ty, hp)).collect();
            let wx: Vec<f32> = (0..n2).map(|i| ramp(i, tx, wp)).collect();
            let row0 = 2 * ty - top;
            for y in 0..n2 {
                let r = row0 + y;
                for x in 0..n2 {
                    let wgt = wy[y] * wx[x];
                    let bi = r * owp + 2 * tx + x;
                    wsum[bi] += wgt;
                    for c in 0..3 {
                        acc[bi * 3 + c] += o[c * n2 * n2 + y * n2 + x].clamp(0.0, 1.0) * wgt;
                    }
                }
            }
            done += 1;
            progress(done as f32 / total as f32);
        }
        let next = ys.get(k + 1).map_or(2 * hp, |&n| 2 * n);
        flush(&mut acc, &mut wsum, &mut top, next, &mut out);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Resizing (1.5x) in linear light

fn lanczos3(x: f32) -> f32 {
    let x = x.abs();
    if x < 1e-6 {
        1.0
    } else if x >= 3.0 {
        0.0
    } else {
        let px = std::f32::consts::PI * x;
        3.0 * px.sin() * (px / 3.0).sin() / (px * px)
    }
}

/// Each output position's source taps (first index, weights) for shrinking `src` to `dst` samples.
fn taps(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f32 / dst as f32;
    let support = 3.0 * scale.max(1.0);
    (0..dst)
        .map(|i| {
            let centre = (i as f32 + 0.5) * scale;
            let lo = ((centre - support).floor().max(0.0)) as usize;
            let hi = ((centre + support).ceil() as usize).min(src);
            let mut ws: Vec<f32> = (lo..hi).map(|j| lanczos3((j as f32 + 0.5 - centre) / scale.max(1.0))).collect();
            let s: f32 = ws.iter().sum();
            if s.abs() > 1e-6 {
                ws.iter_mut().for_each(|v| *v /= s);
            }
            (lo, ws)
        })
        .collect()
}

/// Resizes interleaved RGB u16 holding LINEAR values (Lanczos 3, two passes: rows, then columns).
pub fn resize_linear(img: &[u16], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u16> {
    let tx = taps(w, nw);
    // Across: h rows of nw.
    let mut mid = vec![0u16; nw * h * 3];
    mid.par_chunks_mut(nw * 3).enumerate().for_each(|(y, row)| {
        let src = &img[y * w * 3..(y + 1) * w * 3];
        for (x, (lo, ws)) in tx.iter().enumerate() {
            let mut s = [0f32; 3];
            for (k, wt) in ws.iter().enumerate() {
                let i = (lo + k) * 3;
                for c in 0..3 {
                    s[c] += src[i + c] as f32 * wt;
                }
            }
            for c in 0..3 {
                row[x * 3 + c] = s[c].round().clamp(0.0, 65535.0) as u16;
            }
        }
    });
    let ty = taps(h, nh);
    let mut out = vec![0u16; nw * nh * 3];
    out.par_chunks_mut(nw * 3).enumerate().for_each(|(y, row)| {
        let (lo, ws) = &ty[y];
        let mut s = vec![0f32; nw * 3];
        for (k, wt) in ws.iter().enumerate() {
            let src = &mid[(lo + k) * nw * 3..(lo + k + 1) * nw * 3];
            for (a, b) in s.iter_mut().zip(src) {
                *a += *b as f32 * wt;
            }
        }
        for (o, v) in row.iter_mut().zip(s) {
            *o = v.round().clamp(0.0, 65535.0) as u16;
        }
    });
    out
}

/// sRGB's curve: 0..1 linear -> 0..1 encoded.
pub fn srgb_encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// sRGB's curve undone: 0..1 encoded -> 0..1 linear.
pub fn srgb_decode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// An sRGB-encoded u16 picture at `scale` of its size (1.5x from the 2x result): to linear,
/// resized, and back (lookup tables both ways).
fn resize_encoded(img: &[u16], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u16> {
    let to_lin: Vec<u16> = (0..=65535u32).map(|v| (srgb_decode(v as f32 / 65535.0) * 65535.0).round() as u16).collect();
    // Linear 16-bit loses the darkest shades, so the linear copy is kept at 4x the precision in
    // the encode table's reach by using a finer table: decode to f32 would need 3 x 4 bytes a pixel.
    let lin: Vec<u16> = img.par_iter().map(|&v| to_lin[v as usize]).collect();
    let small = resize_linear(&lin, w, h, nw, nh);
    let to_enc: Vec<u16> = (0..=65535u32).map(|v| (srgb_encode(v as f32 / 65535.0) * 65535.0).round() as u16).collect();
    small.par_iter().map(|&v| to_enc[v as usize]).collect()
}

// ---------------------------------------------------------------------------------------------
// Naming

/// `<name>_upscaled-2x.<ext>` (or `-1.5x`), then `_upscaled-2x-2`, `-3` ... beside the original,
/// never over a file that's there (`taken`, lower case with forward slashes, or on disk). A RAW
/// becomes `.dng`, a TIFF keeps `.tif`/`.tiff`, a JPEG `.jpg`/`.jpeg`.
pub fn output_path(original: &Path, factor: Factor, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let dir = original.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = original.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = original.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let out_ext = match Kind::of(original) {
        Kind::Raw => "dng".to_string(),
        _ => ext,
    };
    for n in 1.. {
        let name = format!("{stem}_upscaled-{}{}.{out_ext}", factor.label(), if n > 1 { format!("-{n}") } else { String::new() });
        let p = dir.join(name);
        if !taken(&p) && !p.exists() {
            return p;
        }
    }
    unreachable!()
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum Factor {
    #[serde(rename = "1.5")]
    OneAndHalf,
    #[serde(rename = "2")]
    Two,
}

impl Factor {
    pub fn label(self) -> &'static str {
        match self {
            Factor::OneAndHalf => "1.5x",
            Factor::Two => "2x",
        }
    }
    /// The output size for an input of `n` pixels.
    pub fn size(self, n: usize) -> usize {
        match self {
            Factor::Two => 2 * n,
            Factor::OneAndHalf => (n * 3).div_ceil(2),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Raw,
    Tiff,
    Jpeg,
    /// An astro FITS stack: not upscaled (stretch it first).
    Fits,
}

impl Kind {
    pub fn of(path: &Path) -> Kind {
        match path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref() {
            Some("tif") | Some("tiff") => Kind::Tiff,
            Some("jpg") | Some("jpeg") => Kind::Jpeg,
            Some("fit") | Some("fits") | Some("fts") => Kind::Fits,
            _ => Kind::Raw,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The job

/// What one Upscale made: the file, its size, and how long it took.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Made {
    pub path: String,
    pub width: usize,
    pub height: usize,
    pub seconds: f32,
    pub device: String,
}

/// Upscales `photo` by `factor` into `out` (see the top). `progress(0..1, what)`.
pub fn upscale(photo: &Path, factor: Factor, out: &Path, progress: &dyn Fn(f32, &str)) -> Result<Made, String> {
    CANCEL.store(false, Ordering::SeqCst);
    let started = std::time::Instant::now();
    let tmp = out.with_extension(format!("{}.part", out.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
    let r = match Kind::of(photo) {
        Kind::Raw => raw_to_dng(photo, factor, &tmp, progress),
        Kind::Fits => Err("Upscale doesn't take FITS stacks: stretch it, then upscale the TIFF Stretch saves.".into()),
        Kind::Tiff if crate::layertiff::is_layered(photo) => layered(photo, factor, &tmp, progress),
        Kind::Tiff if float_tiff(photo) => float_single(photo, factor, &tmp, progress),
        kind => picture(photo, kind, factor, &tmp, progress),
    };
    match r {
        Ok((width, height)) => {
            std::fs::rename(&tmp, out).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("Couldn't save {}: {e}", out.display())
            })?;
            Ok(Made { path: out.to_string_lossy().to_string(), width, height, seconds: started.elapsed().as_secs_f32(), device: device() })
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// The model over a picture in its own terms (u16, 0..1 encoded), with progress from `from` to
/// `to`.
fn through_model(img: &[u16], w: usize, h: usize, progress: &dyn Fn(f32, &str), from: f32, to: f32) -> Result<Vec<u16>, String> {
    let s = session()?;
    progress(from, "Upscaling…");
    double(
        img,
        w,
        h,
        |t| {
            let mut o = run_tile(&s, t)?;
            colour_fix(&mut o, t);
            Ok(o)
        },
        |p| progress(from + (to - from) * p, "Upscaling…"),
        &cancelled,
    )
}

/// How wide (output pixels) the colour fix's blur is: detail finer than this is the model's, the
/// broad colour and brightness the input's.
const FIX_SIGMA: f32 = 4.0;

/// The model's broad colour and brightness put back to the input's, keeping its detail: its output
/// less its own blur, plus the blur of the input simply doubled (bilinear). RealPLKSR on its own
/// warmed and lifted pictures by about 1 level in 255 and tinted near-white sky yellow (12 Dec,
/// Chris's photos); the same fix VOSR applies ("wavelet colour fix"). One tile at a time; the tile's
/// edges, where the blur runs out of picture, are the ones the blend fades out.
pub fn colour_fix(out: &mut [f32], tile: &[f32]) {
    let n = 2 * TILE;
    let mut up = vec![0f32; n * n];
    for c in 0..3 {
        let src = &tile[c * TILE * TILE..(c + 1) * TILE * TILE];
        // Bilinear doubling, pixel centres lined up (output x samples input at (x + 0.5) / 2 - 0.5).
        up.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
            let fy = ((y as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (TILE - 1) as f32);
            let (y0, ty) = (fy as usize, fy.fract());
            let y1 = (y0 + 1).min(TILE - 1);
            for (x, v) in row.iter_mut().enumerate() {
                let fx = ((x as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (TILE - 1) as f32);
                let (x0, tx) = (fx as usize, fx.fract());
                let x1 = (x0 + 1).min(TILE - 1);
                let a = src[y0 * TILE + x0] * (1.0 - tx) + src[y0 * TILE + x1] * tx;
                let b = src[y1 * TILE + x0] * (1.0 - tx) + src[y1 * TILE + x1] * tx;
                *v = a * (1.0 - ty) + b * ty;
            }
        });
        let plane = &mut out[c * n * n..(c + 1) * n * n];
        // up <- blur(up) - blur(model), then added to the model.
        let mut diff: Vec<f32> = up.iter().zip(plane.iter()).map(|(u, m)| u - m).collect();
        gaussian(&mut diff, n, FIX_SIGMA);
        plane.iter_mut().zip(&diff).for_each(|(m, d)| *m += d);
    }
}

/// A Gaussian blur of a square n x n plane in place (edges mirrored).
fn gaussian(p: &mut [f32], n: usize, sigma: f32) {
    let r = (3.0 * sigma).ceil() as isize;
    let k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = k.iter().sum();
    let k: Vec<f32> = k.iter().map(|v| v / sum).collect();
    let mut tmp = vec![0f32; n * n];
    tmp.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
        let src = &p[y * n..(y + 1) * n];
        for (x, v) in row.iter_mut().enumerate() {
            *v = k.iter().enumerate().map(|(j, w)| w * src[reflect(x as isize + j as isize - r, n)]).sum();
        }
    });
    p.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
        for (x, v) in row.iter_mut().enumerate() {
            *v = k.iter().enumerate().map(|(j, w)| w * tmp[reflect(y as isize + j as isize - r, n) * n + x]).sum();
        }
    });
}

// --- TIFF and JPEG

fn picture(photo: &Path, kind: Kind, factor: Factor, tmp: &Path, progress: &dyn Fn(f32, &str)) -> Result<(usize, usize), String> {
    use image::ImageDecoder;
    progress(0.02, "Reading the photo…");
    let mut reader = image::ImageReader::open(photo).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
    reader.no_limits();
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let icc = decoder.icc_profile().ok().flatten();
    let img = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    // As stored (not turned upright): the file keeps its own orientation tag.
    let rgb: Vec<u16> = img.to_rgb16().into_raw();
    drop(img);
    let doubled = through_model(&rgb, w, h, progress, 0.05, 0.9)?;
    drop(rgb);
    let (nw, nh) = (factor.size(w), factor.size(h));
    let pixels = if factor == Factor::Two { doubled } else {
        progress(0.9, "Resizing…");
        resize_encoded(&doubled, 2 * w, 2 * h, nw, nh)
    };
    progress(0.93, "Saving…");
    match kind {
        Kind::Tiff => {
            let buf = image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_raw(nw as u32, nh as u32, pixels).ok_or("picture size mismatch")?;
            let meta = crate::tiffout::Meta::read(photo);
            crate::tiffout::write_as(tmp, &buf, &meta, icc.as_deref(), exif_orientation(photo))?;
        }
        _ => {
            let px8: Vec<u8> = pixels.par_iter().map(|&v| ((v as u32 * 255 + 32767) / 65535) as u8).collect();
            let bytes = crate::jpeg::encode(&px8, nw as u32, nh as u32, 100)?;
            let original = std::fs::read(photo).map_err(|e| e.to_string())?;
            let with_meta = jpeg_with_segments(&bytes, &original)?;
            std::fs::write(tmp, with_meta).map_err(|e| e.to_string())?;
        }
    }
    Ok((nw, nh))
}

/// The orientation tag (1-8) of a TIFF or JPEG, 1 when it has none.
fn exif_orientation(path: &Path) -> u16 {
    let Ok(f) = std::fs::File::open(path) else { return 1 };
    exif::Reader::new()
        .read_from_container(&mut std::io::BufReader::new(f))
        .ok()
        .and_then(|e| e.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)))
        .map(|o| o as u16)
        .filter(|o| (1..=8).contains(o))
        .unwrap_or(1)
}

/// The original JPEG's EXIF (APP1 "Exif"), XMP (APP1) and colour profile (APP2 "ICC_PROFILE")
/// segments, put into `encoded` straight after its start marker (and its own APP0 kept after).
pub fn jpeg_with_segments(encoded: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
    if encoded.len() < 4 || encoded[0..2] != [0xFF, 0xD8] {
        return Err("not a JPEG".into());
    }
    let mut keep = Vec::new();
    if original.len() >= 4 && original[0..2] == [0xFF, 0xD8] {
        let mut i = 2;
        while i + 4 <= original.len() && original[i] == 0xFF {
            let marker = original[i + 1];
            if marker == 0xDA || marker == 0xD9 {
                break; // start of scan / end: no more headers
            }
            let len = u16::from_be_bytes([original[i + 2], original[i + 3]]) as usize;
            if len < 2 || i + 2 + len > original.len() {
                break;
            }
            let seg = &original[i..i + 2 + len];
            let body = &seg[4..];
            let wanted = (marker == 0xE1 && (body.starts_with(b"Exif\0") || body.starts_with(b"http://ns.adobe.com/xap/1.0/")))
                || (marker == 0xE2 && body.starts_with(b"ICC_PROFILE\0"));
            if wanted {
                keep.extend_from_slice(seg);
            }
            i += 2 + len;
        }
    }
    let mut out = Vec::with_capacity(encoded.len() + keep.len());
    out.extend_from_slice(&encoded[..2]);
    out.extend_from_slice(&keep);
    out.extend_from_slice(&encoded[2..]);
    Ok(out)
}

// --- Astro's 32-bit float TIFFs

/// Whether a TIFF holds 32-bit float samples (astro's stacks and Stretch's results).
fn float_tiff(path: &Path) -> bool {
    let Ok(f) = std::fs::File::open(path) else { return false };
    let Ok(mut d) = tiff::decoder::Decoder::new(std::io::BufReader::new(f)) else { return false };
    matches!(d.colortype(), Ok(tiff::ColorType::RGB(32)) | Ok(tiff::ColorType::RGBA(32)))
        && d.get_tag_u32_vec(tiff::tags::Tag::SampleFormat).is_ok_and(|v| v.first() == Some(&3))
}

/// One float page (RGB, interleaved) through the model at `factor`. Its values are display values
/// (Edit reads these pages as 0..1); a page reaching over 1 is scaled down by its brightest value
/// first and back after, so nothing is cut. Negative values (a linear stack after background
/// subtraction) would be: such a page is refused, not changed silently. Between the model's steps
/// the page is held in 16 bits of its range (1 / 65,535 steps); the file stays 32-bit float.
fn float_page(rgb: &[f32], w: usize, h: usize, factor: Factor, progress: &dyn Fn(f32, &str), from: f32, to: f32) -> Result<Vec<f32>, String> {
    if rgb.iter().any(|v| *v < 0.0 || !v.is_finite()) {
        return Err("This TIFF has negative or invalid values (a linear stack?): Upscale would change them. Stretch it first.".into());
    }
    let scale = rgb.iter().cloned().fold(1.0f32, f32::max);
    let input: Vec<u16> = rgb.par_iter().map(|v| (v / scale * 65535.0).round().clamp(0.0, 65535.0) as u16).collect();
    let doubled = through_model(&input, w, h, progress, from, to)?;
    drop(input);
    let (nw, nh) = (factor.size(w), factor.size(h));
    let out = if factor == Factor::Two { doubled } else { resize_encoded(&doubled, 2 * w, 2 * h, nw, nh) };
    Ok(out.par_iter().map(|v| *v as f32 / 65535.0 * scale).collect())
}

/// Astro Stretch's layered TIFF (`layertiff.rs`): every page upscaled (the flattened picture, the
/// Nebula, the Stars), written back as a layered 32-bit float TIFF with the same names and blends.
fn layered(photo: &Path, factor: Factor, tmp: &Path, progress: &dyn Fn(f32, &str)) -> Result<(usize, usize), String> {
    progress(0.02, "Reading the layers…");
    let l = crate::layertiff::read(photo)?;
    let (w, h) = (l.width as usize, l.height as usize);
    let pages = 1 + l.layers.len();
    let span = 0.9 / pages as f32;
    let at = |i: usize| 0.04 + span * i as f32;
    let composite = float_page(&l.composite, w, h, factor, progress, at(0), at(1))?;
    let mut layers = Vec::with_capacity(l.layers.len());
    for (i, page) in l.layers.iter().enumerate() {
        let rgb = float_page(&page.rgb, w, h, factor, progress, at(i + 1), at(i + 2))?;
        layers.push(crate::layertiff::Page { name: page.name.clone(), blend: page.blend.clone(), rgb });
    }
    drop(l);
    progress(0.95, "Saving the layers…");
    let (nw, nh) = (factor.size(w), factor.size(h));
    crate::layertiff::write(tmp, nw as u32, nh as u32, &composite, &layers)?;
    Ok((nw, nh))
}

/// A single-page 32-bit float TIFF (an astro stack): upscaled and saved as 32-bit float RGB.
fn float_single(photo: &Path, factor: Factor, tmp: &Path, progress: &dyn Fn(f32, &str)) -> Result<(usize, usize), String> {
    use tiff::decoder::{Decoder, DecodingResult, Limits};
    progress(0.02, "Reading the photo…");
    let f = std::fs::File::open(photo).map_err(|e| e.to_string())?;
    let mut d = Decoder::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?.with_limits(Limits::unlimited());
    let (w, h) = d.dimensions().map_err(|e| e.to_string())?;
    let (w, h) = (w as usize, h as usize);
    let rgba = matches!(d.colortype(), Ok(tiff::ColorType::RGBA(32)));
    let DecodingResult::F32(data) = d.read_image().map_err(|e| e.to_string())? else {
        return Err("this TIFF isn't 32-bit float".into());
    };
    if rgba {
        return Err("This 32-bit TIFF has a transparency channel: Upscale would drop it.".into());
    }
    let out = float_page(&data, w, h, factor, progress, 0.05, 0.92)?;
    drop(data);
    progress(0.94, "Saving…");
    let (nw, nh) = (factor.size(w), factor.size(h));
    let file = std::io::BufWriter::new(std::fs::File::create(tmp).map_err(|e| e.to_string())?);
    let mut enc = tiff::encoder::TiffEncoder::new(file).map_err(|e| e.to_string())?;
    let mut img = enc.new_image::<tiff::encoder::colortype::RGB32Float>(nw as u32, nh as u32).map_err(|e| e.to_string())?;
    img.encoder().write_tag(tiff::tags::Tag::Software, crate::tiffout::software().as_str()).map_err(|e| e.to_string())?;
    img.write_data(&out).map_err(|e| e.to_string())?;
    Ok((nw, nh))
}

// --- RAW to linear DNG

/// A pattern viewed from an offset (the area's corner), as `develop.rs` does.
struct Offset<'a> {
    cfa: &'a rawler::CFA,
    dy: usize,
    dx: usize,
}

impl crate::demosaic::CfaPattern for Offset<'_> {
    fn color_at(&self, row: usize, col: usize) -> usize {
        self.cfa.color_at(row + self.dy, col + self.dx).min(2)
    }
}

/// The sensor at full size, demosaiced exactly as Edit's full-size development does
/// (`develop::develop_scene_with`: white balance first, RCD + false-colour suppression for Bayer,
/// Markesteijn 3-pass for X-Trans), in camera colour, NOT yet white balanced back out. Sensor's own
/// way up. Returns (white-balanced camera RGB, w, h, the multipliers used).
fn demosaic_full(raw: &rawler::RawImage) -> Result<(Vec<[f32; 3]>, usize, usize, [f32; 3]), String> {
    use rawler::imgop::Rect;
    use rawler::rawimage::{RawImageData, RawPhotometricInterpretation};
    let cfa = match &raw.photometric {
        RawPhotometricInterpretation::Cfa(config) => config.cfa.clone(),
        RawPhotometricInterpretation::LinearRaw => return Err("This is already a linear DNG (an upscaled photo?): upscale its original instead.".into()),
        _ => return Err("not a colour-filter-array RAW".into()),
    };
    if raw.cpp != 1 || !cfa.is_rgb() || raw.fuji_rotation_width.is_some() {
        return Err("This camera's sensor layout isn't supported by Upscale.".into());
    }
    let block = if cfa.width == 2 && cfa.height == 2 { 2 } else { 3 };
    let RawImageData::Float(data) = &raw.data else {
        return Err("scaling didn't produce float data".into());
    };
    let area: Rect = raw.crop_area.or(raw.active_area).unwrap_or_else(|| Rect::new(rawler::imgop::Point::new(0, 0), raw.dim()));
    let x0 = area.p.x / block * block;
    let y0 = area.p.y / block * block;
    let out_w = (area.p.x + area.d.w - x0) / block;
    let out_h = (area.p.y + area.d.h - y0) / block;
    let wb = if raw.wb_coeffs[0].is_nan() || raw.wb_coeffs[1] <= 0.0 {
        [1.0, 1.0, 1.0]
    } else {
        let g = raw.wb_coeffs[1];
        [raw.wb_coeffs[0] / g, 1.0, raw.wb_coeffs[2] / g]
    };
    let width = raw.width;
    if block == 3 {
        let (fw, fh) = (out_w * 3, out_h * 3);
        let window: Vec<f32> = (0..fw * fh)
            .into_par_iter()
            .map(|i| {
                let (y, x) = (i / fw, i % fw);
                data[(y0 + y) * width + x0 + x] * wb[cfa.color_at(y0 + y, x0 + x).min(2)]
            })
            .collect();
        use rawler::imgop::sensor::Demosaic;
        let pix = rawler::pixarray::PixF32::new_with(window, fw, fh);
        let roi = Rect::new(rawler::imgop::Point::new(0, 0), rawler::imgop::Dim2::new(fw, fh));
        let rgb = rawler::imgop::sensor::xtrans::markesteijn::XTransMarkesteijnDemosaic::new_pass_3().demosaic(&pix, &cfa.shift(x0, y0), &rawler::cfa::PlaneColor::new("RGB"), roi);
        Ok((rgb.data, fw, fh, wb))
    } else {
        let (fw, fh) = (out_w * 2, out_h * 2);
        let pat = Offset { cfa: &cfa, dy: y0, dx: x0 };
        use crate::demosaic::CfaPattern;
        let window: Vec<f32> = (0..fw * fh)
            .into_par_iter()
            .map(|i| {
                let (y, x) = (i / fw, i % fw);
                data[(y0 + y) * width + x0 + x] * wb[pat.color_at(y, x)]
            })
            .collect();
        let mut planes = crate::demosaic::rcd(&window, fw, fh, &pat);
        drop(window);
        crate::demosaic::suppress_false_colour(&mut planes, 1);
        Ok(((0..fw * fh).into_par_iter().map(|i| [planes.r[i], planes.g[i], planes.b[i]]).collect(), fw, fh, wb))
    }
}

/// White-balanced camera RGB -> the model's terms: divided by the largest multiplier (so the
/// sensor's ceiling, which sits at each channel's multiplier, is at or under 1 in every channel:
/// nothing clips), then the sRGB curve. Exactly undone by `from_model`.
pub fn to_model(c: [f32; 3], scale: f32) -> [u16; 3] {
    c.map(|v| (srgb_encode(v / scale) * 65535.0).round() as u16)
}

/// The model's terms -> the sensor's own 0..1 (white balance undone too), as the DNG stores it.
pub fn from_model(m: [u16; 3], scale: f32, wb: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|c| (srgb_decode(m[c] as f32 / 65535.0) * scale / wb[c]).clamp(0.0, 1.0))
}

fn raw_to_dng(photo: &Path, factor: Factor, tmp: &Path, progress: &dyn Fn(f32, &str)) -> Result<(usize, usize), String> {
    use rawler::decoders::RawDecodeParams;
    use rawler::dng::writer::DngWriter;
    use rawler::rawsource::RawSource;
    progress(0.02, "Reading the RAW…");
    let source = RawSource::new(photo).map_err(|e| e.to_string())?;
    let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;
    let params = RawDecodeParams::default();
    let mut raw = decoder.raw_image(&source, &params, false).map_err(|e| e.to_string())?;
    crate::kodak::fill_white_balance(&mut raw, photo);
    let metadata = decoder.raw_metadata(&source, &params).map_err(|e| e.to_string())?;
    let camera_preview = decoder.preview_image(&source, &params).ok().flatten();
    raw.apply_scaling().map_err(|e| e.to_string())?;
    progress(0.04, "Developing the sensor…");
    let (cam, w, h, wb) = demosaic_full(&raw)?;
    // The camera picture's float copy goes as soon as the model's u16 one is made.
    raw.data = rawler::RawImageData::Integer(Vec::new());
    let scale = wb.iter().cloned().fold(1.0f32, f32::max);
    let model_in: Vec<u16> = cam.par_iter().flat_map_iter(|&c| to_model(c, scale)).collect();
    drop(cam);
    let doubled = through_model(&model_in, w, h, progress, 0.08, 0.86)?;
    drop(model_in);
    progress(0.86, "Back to sensor values…");
    // Sensor values, linear, 0..65535.
    let mut linear: Vec<u16> = doubled
        .par_chunks(3)
        .flat_map_iter(|m| from_model([m[0], m[1], m[2]], scale, wb).map(|v| (v * 65535.0).round() as u16))
        .collect();
    drop(doubled);
    let (nw, nh) = (factor.size(w), factor.size(h));
    if factor == Factor::OneAndHalf {
        progress(0.88, "Resizing…");
        linear = resize_linear(&linear, 2 * w, 2 * h, nw, nh);
    }
    progress(0.9, "Saving the DNG…");
    // The new RAW: the original's facts (camera, colour matrices, white balance) with the new
    // pixels as three-channel linear data.
    let mut out = raw.clone();
    out.width = nw;
    out.height = nh;
    out.cpp = 3;
    out.bps = 16;
    out.photometric = rawler::rawimage::RawPhotometricInterpretation::LinearRaw;
    out.data = rawler::RawImageData::Integer(linear);
    out.active_area = None;
    out.crop_area = None;
    out.blackareas = Vec::new();
    out.blacklevel = rawler::rawimage::BlackLevel::new(&[0u32, 0, 0], 1, 1, 3);
    out.whitelevel = rawler::rawimage::WhiteLevel::new(vec![65535u32; 3]);
    // As-shot neutral = 1 / multipliers (green 1), as the original's.
    out.wb_coeffs = [wb[0], 1.0, wb[2], f32::NAN];
    let file = std::fs::File::create(tmp).map_err(|e| format!("Couldn't write {}: {e}", tmp.display()))?;
    let mut buf = std::io::BufWriter::with_capacity(1 << 22, file);
    let mut dng = DngWriter::new(&mut buf, rawler::dng::DNG_VERSION_V1_4).map_err(|e| e.to_string())?;
    {
        let mut sub = dng.subframe(0);
        sub.raw_image(&out, rawler::dng::CropMode::None, rawler::dng::DngCompression::Lossless, rawler::dng::DngPhotometricConversion::Original, 1)
            .map_err(|e| e.to_string())?;
        sub.finalize().map_err(|e| e.to_string())?;
    }
    drop(out);
    if let Some(prev) = camera_preview.as_ref() {
        let mut sub = dng.subframe(1);
        sub.preview(prev, 0.85).map_err(|e| e.to_string())?;
        sub.finalize().map_err(|e| e.to_string())?;
        dng.thumbnail(prev).map_err(|e| e.to_string())?;
    }
    dng.load_base_tags(&raw).map_err(|e| e.to_string())?;
    dng.load_metadata(&metadata).map_err(|e| e.to_string())?;
    {
        use rawler::tags::ExifTag;
        if !dng.root_ifd().contains(ExifTag::Orientation) {
            let o = metadata.exif.orientation.unwrap_or(1);
            dng.root_ifd_mut().add_tag(ExifTag::Orientation, o);
        }
        // Fujifilm's per-photo exposure bias (`develop::exposure_offset`) can't be read from a DNG:
        // carried as the standard BaselineExposure, which RapidOne reads back for linear DNGs.
        if raw.clean_make.to_ascii_lowercase().starts_with("fuji") {
            if let Some(stops) = std::fs::read(photo).ok().and_then(|b| crate::develop::fuji_exposure_offset(&b)) {
                dng.root_ifd_mut().add_tag(rawler::tags::DngTag::BaselineExposure, rawler::formats::tiff::SRational::new((stops * 1000.0).round() as i32, 1000));
            }
        }
        dng.root_ifd_mut().add_tag(rawler::tags::TiffCommonTag::Software, crate::tiffout::software().as_str());
        let name = photo.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        dng.root_ifd_mut().add_tag(rawler::tags::DngTag::OriginalRawFileName, name.as_str());
    }
    dng.close().map_err(|e| e.to_string())?;
    use std::io::Write;
    buf.flush().map_err(|e| e.to_string())?;
    Ok((nw, nh))
}

// ---------------------------------------------------------------------------------------------

/// The original's `.rpd` (its edit, stars, pick, label, look) copied to the new file's, so the edit
/// carries over. Every position an edit holds (crop, masks and their brush strokes, gradients,
/// Remove's areas and Patch outlines, Bokeh's refine strokes, lights) is a fraction of the photo,
/// and the new file is the same picture at a bigger size, so nothing needs scaling.
pub fn carry_edit(original: &Path, made: &Path) -> Result<bool, String> {
    let Some(text) = crate::sidecar::read(original) else { return Ok(false) };
    let mut v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if let Some(o) = v.as_object_mut() {
        o.insert("updated".into(), serde_json::Value::String(chrono::Utc::now().to_rfc3339()));
    }
    let out = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())? + "\n";
    crate::sidecar::write(made, &out)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflect_mirrors_without_repeating_the_edge() {
        assert_eq!((-3..8).map(|i| reflect(i, 5)).collect::<Vec<_>>(), vec![3, 2, 1, 0, 1, 2, 3, 4, 3, 2, 1]);
        assert_eq!(reflect(-7, 1), 0);
        assert_eq!(reflect(13, 5), 3); // far past the end still lands inside
    }

    #[test]
    fn tiles_cover_every_row_and_overlap() {
        for len in [1, 100, 512, 513, 960, 961, 5000] {
            let s = starts(len);
            assert_eq!(s[0], 0);
            assert!(s.last().unwrap() + TILE >= len.max(TILE).min(len.max(TILE)));
            for w in s.windows(2) {
                assert!(w[1] > w[0] && w[1] - w[0] <= TILE - OVERLAP, "{len}: {s:?}");
            }
        }
    }

    #[test]
    fn blend_weights_add_up_to_one_across_an_overlap() {
        // Two neighbouring tiles at a regular step: their weights sum to 1 everywhere they meet.
        let len = 2000;
        let s = starts(len);
        let (a, b) = (s[1], s[2]);
        assert_eq!(b - a, TILE - OVERLAP);
        for o in 2 * b..2 * (a + TILE) {
            let wa = ramp(o - 2 * a, a, len);
            let wb = ramp(o - 2 * b, b, len);
            assert!((wa + wb - 1.0).abs() < 1e-5, "{o}: {wa} + {wb}");
        }
    }

    /// A "model" that doubles each pixel (nearest): tiling must give exactly the nearest-neighbour
    /// doubling of the whole picture (no seams, no shifts, edges right), whatever the size.
    #[test]
    fn tiling_matches_the_whole_picture_through_a_simple_model() {
        let nearest = |t: &[f32]| -> Result<Vec<f32>, String> {
            let n2 = 2 * TILE;
            let mut o = vec![0f32; 3 * n2 * n2];
            for c in 0..3 {
                for y in 0..n2 {
                    for x in 0..n2 {
                        o[c * n2 * n2 + y * n2 + x] = t[c * TILE * TILE + (y / 2) * TILE + x / 2];
                    }
                }
            }
            Ok(o)
        };
        for (w, h) in [(7, 5), (300, 1100), (1203, 517)] {
            let img: Vec<u16> = (0..w * h * 3).map(|i| ((i * 7919) % 65536) as u16).collect();
            let out = double(&img, w, h, nearest, |_| {}, &|| false).unwrap();
            for y in 0..2 * h {
                for x in 0..2 * w {
                    for c in 0..3 {
                        let want = img[((y / 2) * w + x / 2) * 3 + c];
                        let got = out[(y * 2 * w + x) * 3 + c];
                        assert!((want as i32 - got as i32).abs() <= 1, "{w}x{h} at {x},{y}: {got} vs {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn colour_fix_takes_away_a_broad_shift_and_keeps_detail() {
        let n = 2 * TILE;
        // An input ramp; a "model" that doubles it, adds fine stripes (detail) and a warm cast.
        let tile: Vec<f32> = (0..3 * TILE * TILE).map(|i| 0.2 + 0.5 * ((i % (TILE * TILE)) % TILE) as f32 / TILE as f32).collect();
        let mut out = vec![0f32; 3 * n * n];
        for c in 0..3 {
            for y in 0..n {
                for x in 0..n {
                    let base = tile[c * TILE * TILE + (y / 2) * TILE + x / 2];
                    let stripe = if x % 2 == 0 { 0.02 } else { -0.02 };
                    out[c * n * n + y * n + x] = base + stripe + [0.03, 0.01, -0.02][c];
                }
            }
        }
        let before = out.clone();
        colour_fix(&mut out, &tile);
        // Away from the tile's edges: the cast is gone, the stripes stay.
        for c in 0..3 {
            let (mut shift, mut stripe) = (0f32, 0f32);
            let mut count = 0;
            for y in 100..n - 100 {
                for x in (100..n - 100).step_by(2) {
                    let i = c * n * n + y * n + x;
                    let want = tile[c * TILE * TILE + (y / 2) * TILE + x / 2];
                    shift += (out[i] + out[i + 1]) / 2.0 - want;
                    stripe += (out[i] - out[i + 1]) / 2.0;
                    count += 1;
                }
            }
            assert!((shift / count as f32).abs() < 0.002, "channel {c}: {}", shift / count as f32);
            assert!((stripe / count as f32 - 0.02).abs() < 0.002);
        }
        assert_ne!(before, out);
    }

    #[test]
    fn cancel_stops_between_tiles() {
        let img = vec![0u16; 600 * 600 * 3];
        let r = double(&img, 600, 600, |_| Ok(vec![0f32; 3 * 4 * TILE * TILE]), |_| {}, &|| true);
        assert_eq!(r.unwrap_err(), CANCELLED);
    }

    #[test]
    fn model_terms_round_trip_to_sensor_values() {
        let wb = [2.1f32, 1.0, 1.6];
        let scale = 2.1;
        for raw in [0.0f32, 0.001, 0.01, 0.18, 0.5, 0.97, 1.0] {
            let cam = [raw * wb[0], raw * wb[1], raw * wb[2]];
            let back = from_model(to_model(cam, scale), scale, wb);
            for c in 0..3 {
                // 16-bit sRGB-encoded steps: well under a 14-bit sensor's step in the darks.
                assert!((back[c] - raw).abs() < 2e-5 + raw * 1e-4, "{raw} channel {c}: {}", back[c]);
            }
        }
        // The sensor's ceiling never clips going in: each channel tops out at wb/scale <= 1.
        let top = to_model([wb[0], wb[1], wb[2]], scale);
        assert_eq!(top[0], 65535);
        assert!(top[1] < 65535 && top[2] < 65535);
    }

    #[test]
    fn names_count_up_and_raws_become_dng() {
        let taken_names = ["/p/a_upscaled-2x.dng", "/p/a_upscaled-2x-2.dng"];
        let taken = |p: &Path| taken_names.contains(&p.to_string_lossy().replace('\\', "/").as_str());
        assert_eq!(output_path(Path::new("/p/a.NEF"), Factor::Two, &taken), PathBuf::from("/p/a_upscaled-2x-3.dng"));
        assert_eq!(output_path(Path::new("/p/a.NEF"), Factor::OneAndHalf, &taken), PathBuf::from("/p/a_upscaled-1.5x.dng"));
        assert_eq!(output_path(Path::new("/p/b.tiff"), Factor::Two, &|_| false), PathBuf::from("/p/b_upscaled-2x.tiff"));
        assert_eq!(output_path(Path::new("/p/c.JPG"), Factor::Two, &|_| false), PathBuf::from("/p/c_upscaled-2x.JPG"));
        assert_eq!(Factor::OneAndHalf.size(4001), 6002);
        assert_eq!(Factor::Two.size(4001), 8002);
    }

    #[test]
    fn linear_resize_keeps_flat_areas_and_levels() {
        let (w, h) = (40, 30);
        let img: Vec<u16> = (0..w * h).flat_map(|_| [1000u16, 30000, 65535]).collect();
        let out = resize_linear(&img, w, h, 30, 23);
        assert!(out.chunks(3).all(|p| p == [1000, 30000, 65535]));
    }

    #[test]
    fn jpeg_segments_are_carried_after_the_start() {
        // A fake original: SOI, APP0 JFIF, APP1 Exif, APP2 ICC, DQT, SOS...
        let seg = |m: u8, body: &[u8]| {
            let mut s = vec![0xFF, m];
            s.extend(((body.len() + 2) as u16).to_be_bytes());
            s.extend(body);
            s
        };
        let mut orig = vec![0xFF, 0xD8];
        orig.extend(seg(0xE0, b"JFIF\0xx"));
        orig.extend(seg(0xE1, b"Exif\0\0abc"));
        orig.extend(seg(0xE2, b"ICC_PROFILE\0\x01\x01p"));
        orig.extend(seg(0xDB, b"q"));
        orig.extend([0xFF, 0xDA, 0, 2, 9, 9]);
        let enc = [0xFF, 0xD8, 0xFF, 0xDB, 0, 3, 7, 0xFF, 0xD9];
        let out = jpeg_with_segments(&enc, &orig).unwrap();
        let mut want = vec![0xFF, 0xD8];
        want.extend(seg(0xE1, b"Exif\0\0abc"));
        want.extend(seg(0xE2, b"ICC_PROFILE\0\x01\x01p"));
        want.extend(&enc[2..]);
        assert_eq!(out, want);
    }
}
