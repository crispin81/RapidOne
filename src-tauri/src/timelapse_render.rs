//! Timelapse's Render (Chris, 16 Dec): every frame rendered with its edit as Export renders it, the
//! 16:9 (or 9:16 portrait) video frame cut out where it was dragged to, scaled to 1080p or 4K (portrait
//! the same sizes on end) and handed to the bundled
//! ffmpeg (the fly-through's encoder: H.264, 30 fps, BT.709, CRF 18 as its Standard).
//!
//! The frontend renders the frames as Export does, several at once (`export_workers`), and sends each
//! here; they finish in any order, so they wait until the frames before them have gone to ffmpeg.
//! The video is written under a hidden temporary name in the frames' folder and named only once
//! ffmpeg finished well, never over an earlier video (`-2`, `-3`…).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::Deserialize;

use crate::flythrough::{ffmpeg_bin, Encoder};

/// Export's full size (export.rs): the frame is rendered whole, then cut and scaled.
const FULL_RESOLUTION: usize = 1 << 20;
/// The fly-through's qualities (Chris, 16 Dec: the same Standard | High switch): CRF 18 and 16.
fn crf(quality: Option<&str>) -> Result<u32, String> {
    match quality.unwrap_or("standard") {
        "standard" => Ok(18),
        "high" => Ok(16),
        q => Err(format!("\"{q}\" isn't one of Render's qualities.")),
    }
}

/// Where the video frame sits on the picture: how far across the room it has to move (0 left / top,
/// 1 right / bottom). The frame is always the biggest 16:9 that fits the (cropped) picture.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct VideoFrame {
    pub x: f64,
    pub y: f64,
}

/// The biggest 16:9 box in a `w` x `h` picture, moved by `frame`: left, top, width, height in pixels.
#[cfg(test)]
pub fn frame_box(w: u32, h: u32, frame: VideoFrame) -> (u32, u32, u32, u32) {
    frame_box_shape(w, h, 16, 9, frame)
}

/// The biggest `aw`:`ah` box in a `w` x `h` picture, moved by `frame`: left, top, width, height in pixels.
pub fn frame_box_shape(w: u32, h: u32, aw: u32, ah: u32, frame: VideoFrame) -> (u32, u32, u32, u32) {
    let (aw, ah) = (aw.max(1) as f64, ah.max(1) as f64);
    let (fw, fh) = if (w as f64) * ah >= (h as f64) * aw {
        // Wider than the video (or exactly its shape): full height.
        (((h as f64) * aw / ah).round().min(w as f64) as u32, h)
    } else {
        (w, ((w as f64) * ah / aw).round().min(h as f64) as u32)
    };
    let (fw, fh) = (fw.max(1), fh.max(1));
    let left = ((w - fw) as f64 * frame.x.clamp(0.0, 1.0)).round() as u32;
    let top = ((h - fh) as f64 * frame.y.clamp(0.0, 1.0)).round() as u32;
    (left, top, fw, fh)
}

/// The video's size: 1080p or 4K UHD; portrait the same on end (Chris, 16 Dec: every setting the same
/// in portrait, unlike the fly-through's 1080p-only portrait).
fn size(uhd: bool, portrait: bool) -> (u32, u32) {
    let (w, h) = if uhd { (3840, 2160) } else { (1920, 1080) };
    if portrait {
        (h, w)
    } else {
        (w, h)
    }
}

struct Job {
    enc: Option<Encoder>,
    w: u32,
    h: u32,
    total: usize,
    /// The next frame ffmpeg takes.
    next: usize,
    /// Frames finished early, waiting for the ones before them.
    waiting: BTreeMap<usize, Vec<u8>>,
    tmp: PathBuf,
    out: PathBuf,
}

impl Drop for Job {
    fn drop(&mut self) {
        // A job that never finished: ffmpeg stopped, its half file gone.
        if let Some(enc) = self.enc.take() {
            enc.kill();
        }
        let _ = std::fs::remove_file(&self.tmp);
    }
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

/// `<folder>/<folder name>_timelapse_<1080p|4k>[_portrait].mp4`, never over an earlier one.
fn out_path(folder: &Path, uhd: bool, portrait: bool) -> PathBuf {
    let stem = folder.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "timelapse".into());
    let tag = format!("{}{}", if uhd { "4k" } else { "1080p" }, if portrait { "_portrait" } else { "" });
    let mut p = folder.join(format!("{stem}_timelapse_{tag}.mp4"));
    let mut n = 2;
    while p.exists() {
        p = folder.join(format!("{stem}_timelapse_{tag}-{n}.mp4"));
        n += 1;
    }
    p
}

/// The frame rates Render offers (Chris, 16 Dec); 30 is the default.
pub const FRAME_RATES: [u32; 5] = [24, 25, 30, 50, 60];

/// Starts a video of `total` frames in the frames' folder, at `fps` (one of `FRAME_RATES`), in `colour`
/// (only "rec709" so far: sRGB's primaries and white, tagged BT.709 as the fly-through's videos are).
/// `portrait`: a 9:16 video (1080×1920, or 2160×3840 with `uhd`). `save_to`: where the save dialog said
/// (Chris, 16 Dec, as the fly-through's; it already asked before replacing a file there), else the
/// frames' folder under the usual name. Returns the name it will have.
#[tauri::command]
pub fn timelapse_render_start(
    folder: String,
    total: usize,
    uhd: bool,
    fps: Option<u32>,
    colour: Option<String>,
    portrait: Option<bool>,
    save_to: Option<String>,
    quality: Option<String>,
) -> Result<String, String> {
    let crf = crf(quality.as_deref())?;
    let portrait = portrait.unwrap_or(false);
    if total < 2 {
        return Err("A video needs at least two frames.".into());
    }
    let fps = fps.unwrap_or(30);
    if !FRAME_RATES.contains(&fps) {
        return Err(format!("{fps} frames a second isn't one of Render's choices."));
    }
    if colour.as_deref().is_some_and(|c| c != "rec709") {
        return Err("Rec.709 is the only colour mode so far.".into());
    }
    let bin = ffmpeg_bin().ok_or("ffmpeg wasn't found, so the video can't be made.")?;
    let out = match save_to.filter(|s| !s.trim().is_empty()) {
        Some(p) => {
            let p = PathBuf::from(p);
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
                p
            } else {
                let mut name = p.file_name().map(|n| n.to_os_string()).unwrap_or_default();
                name.push(".mp4");
                p.with_file_name(name)
            }
        }
        None => out_path(&PathBuf::from(folder), uhd, portrait),
    };
    let dir = out.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = out.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".{stem}.rapidone-tmp.mp4"));
    let (w, h) = size(uhd, portrait);
    // An earlier job (a render the window was closed on) goes first.
    *JOB.lock().unwrap() = None;
    CANCEL.store(false, Ordering::Relaxed);
    let enc = Encoder::start_at(&bin, w as usize, h as usize, crf, fps, &tmp)?;
    *JOB.lock().unwrap() = Some(Job { enc: Some(enc), w, h, total, next: 0, waiting: BTreeMap::new(), tmp, out: out.clone() });
    Ok(out.to_string_lossy().to_string())
}

/// One frame of the picture, as Export renders it (the viewer's caches of its subject mask, depth map and
/// scene geometry used as Export does), cut to the video frame and scaled to the video's size. RGB8.
/// The frame has the video's shape (`w` x `h`: 16:9, or 9:16 for portrait).
fn render(path: &Path, settings: &crate::pipeline::RenderSettings, frame: VideoFrame, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let scene = crate::develop::develop_scene_export(path, FULL_RESOLUTION)?;
    if let Some(mask) = crate::diskcache::load_mask(path) {
        let _ = scene.subject_mask.set(Some(std::sync::Arc::new(mask)));
    }
    if let Some(map) = crate::diskcache::load_depth(path) {
        let _ = scene.depth_map.set(Some(std::sync::Arc::new(map)));
    }
    if let Some(s) = crate::diskcache::load_scene(path) {
        let _ = scene.scene3d.set(Some(std::sync::Arc::new(s)));
    }
    let img = crate::commands::render_image(&scene, settings).to_rgb8();
    drop(scene);
    let (l, t, fw, fh) = frame_box_shape(img.width(), img.height(), w, h, frame);
    let cut = image::imageops::crop_imm(&img, l, t, fw, fh).to_image();
    drop(img);
    let out = if (fw, fh) == (w, h) { cut } else { image::imageops::resize(&cut, w, h, image::imageops::FilterType::Lanczos3) };
    Ok(out.into_raw())
}

/// Renders frame `index` and gives ffmpeg every frame now ready in order. Returns how many it has.
#[tauri::command]
pub async fn timelapse_render_frame(index: usize, path: String, settings: crate::pipeline::RenderSettings, frame: VideoFrame) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (w, h) = {
            let job = JOB.lock().unwrap();
            let job = job.as_ref().ok_or("cancelled")?;
            (job.w, job.h)
        };
        if CANCEL.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        // A damaged RAW (Chris's Beachy Head _1159024.RW2, cut short at about half its picture data) makes
        // the RAW decoder panic; said as which frame and why, not Rust's "task panicked … range end index".
        let file = Path::new(&path);
        let rgb = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(file, &settings, frame, w, h))).unwrap_or_else(|_| {
            let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.clone());
            Err(format!("Frame {} ({name}) can't be read: the file looks damaged or cut short. Copy it again from the card, or take it out of the folder.", index + 1))
        });
        crate::memtrim::trim();
        push_frame(index, rgb?)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Frame `index` ready: it waits for the ones before it, then every frame now in order goes to ffmpeg.
/// Returns how many frames ffmpeg has.
fn push_frame(index: usize, rgb: Vec<u8>) -> Result<usize, String> {
    let mut guard = JOB.lock().unwrap();
    let job = guard.as_mut().ok_or("cancelled")?;
    if CANCEL.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    job.waiting.insert(index, rgb);
    while let Some(rgb) = job.waiting.remove(&job.next) {
        let enc = job.enc.take().ok_or("ffmpeg isn't running")?;
        match enc.frame(&rgb) {
            Ok(enc) => job.enc = Some(enc),
            Err(e) => {
                *guard = None;
                return Err(e);
            }
        }
        job.next += 1;
    }
    Ok(job.next)
}

/// Every frame in: ffmpeg finishes and the video gets its name. Returns the file written.
#[tauri::command]
pub async fn timelapse_render_finish() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut job = JOB.lock().unwrap().take().ok_or("cancelled")?;
        if job.next != job.total {
            return Err(format!("Only {} of {} frames were rendered.", job.next, job.total));
        }
        let enc = job.enc.take().ok_or("ffmpeg isn't running")?;
        enc.finish()?;
        std::fs::rename(&job.tmp, &job.out).map_err(|e| e.to_string())?;
        Ok(job.out.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Frames whose file is far smaller than the sequence's usual size: a copy cut short (Chris's Beachy Head
/// _1159024.RW2 was 17 MB among 36 MB frames, and the RAW decoder panics on it, which in a release build
/// — panic = "abort" — closes the app). Under 60% of the median size of the frames of its own kind
/// (extension). Returns those files' names, in order.
pub fn short_frames(frames: &[(String, u64)]) -> Vec<String> {
    let ext = |p: &str| Path::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut out = Vec::new();
    for (path, size) in frames {
        let e = ext(path);
        let mut same: Vec<u64> = frames.iter().filter(|(p, _)| ext(p) == e).map(|(_, s)| *s).collect();
        if same.len() < 3 {
            continue;
        }
        same.sort_unstable();
        let median = same[same.len() / 2];
        if (*size as f64) < median as f64 * 0.6 {
            out.push(Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.clone()));
        }
    }
    out
}

/// `short_frames` for these files (a file that can't be read counts as size 0).
#[tauri::command]
pub fn timelapse_short_frames(paths: Vec<String>) -> Vec<String> {
    let frames: Vec<(String, u64)> = paths.into_iter().map(|p| {
        let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        (p, size)
    }).collect();
    short_frames(&frames)
}

/// Stops a render: ffmpeg stopped and its half file removed (frames still rendering are dropped).
#[tauri::command]
pub fn timelapse_render_cancel() {
    CANCEL.store(true, Ordering::Relaxed);
    *JOB.lock().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_is_biggest_16_9_and_moves() {
        // 3:2 picture: full width, moves up and down only.
        assert_eq!(frame_box(6000, 4000, VideoFrame { x: 0.5, y: 0.0 }), (0, 0, 6000, 3375));
        assert_eq!(frame_box(6000, 4000, VideoFrame { x: 0.5, y: 1.0 }), (0, 625, 6000, 3375));
        assert_eq!(frame_box(6000, 4000, VideoFrame { x: 0.5, y: 0.5 }), (0, 313, 6000, 3375));
        // Wider than 16:9: full height, moves sideways.
        assert_eq!(frame_box(4000, 1000, VideoFrame { x: 1.0, y: 0.5 }), (2222, 0, 1778, 1000));
        // Exactly 16:9: nothing to move.
        assert_eq!(frame_box(3840, 2160, VideoFrame { x: 0.3, y: 0.7 }), (0, 0, 3840, 2160));
        // Portrait.
        assert_eq!(frame_box(4000, 6000, VideoFrame { x: 0.0, y: 0.5 }), (0, 1875, 4000, 2250));
    }

    #[test]
    fn portrait_frame_is_biggest_9_16_and_moves() {
        // 3:2 landscape picture: full height, moves sideways only.
        assert_eq!(frame_box_shape(6000, 4000, 1080, 1920, VideoFrame { x: 0.0, y: 0.5 }), (0, 0, 2250, 4000));
        assert_eq!(frame_box_shape(6000, 4000, 1080, 1920, VideoFrame { x: 1.0, y: 0.5 }), (3750, 0, 2250, 4000));
        // Taller than 9:16: full width, moves up and down.
        assert_eq!(frame_box_shape(1000, 4000, 1080, 1920, VideoFrame { x: 0.5, y: 1.0 }), (0, 2222, 1000, 1778));
        assert_eq!(size(false, true), (1080, 1920));
        assert_eq!(size(true, true), (2160, 3840));
    }

    /// Frames arriving out of order go to ffmpeg in order, and the video is named only at the end.
    /// Needs ffmpeg (skipped without one, saying so).
    #[test]
    fn frames_in_order_make_a_video() {
        if ffmpeg_bin().is_none() {
            eprintln!("no ffmpeg here: skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("rapidone-tl-video-{}", std::process::id()));
        let folder = dir.join("Clouds");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(timelapse_render_start(folder.to_string_lossy().to_string(), 4, false, Some(23), None, None, None, None).is_err());
        assert!(timelapse_render_start(folder.to_string_lossy().to_string(), 4, false, None, Some("p3".into()), None, None, None).is_err());
        assert!(timelapse_render_start(folder.to_string_lossy().to_string(), 4, false, None, None, None, None, Some("best".into())).is_err());
        let out = timelapse_render_start(folder.to_string_lossy().to_string(), 4, false, Some(25), Some("rec709".into()), None, None, Some("high".into())).unwrap();
        assert!(out.ends_with("Clouds_timelapse_1080p.mp4"));
        let (w, h) = size(false, false);
        let frame = |v: u8| vec![v; (w * h * 3) as usize];
        assert_eq!(push_frame(1, frame(80)).unwrap(), 0);
        assert_eq!(push_frame(0, frame(40)).unwrap(), 2);
        assert_eq!(push_frame(3, frame(160)).unwrap(), 2);
        assert!(!Path::new(&out).exists());
        assert_eq!(push_frame(2, frame(120)).unwrap(), 4);
        let written = tauri::async_runtime::block_on(timelapse_render_finish()).unwrap();
        assert_eq!(written, out);
        assert!(std::fs::metadata(&out).unwrap().len() > 0);
        // No temporary file left behind.
        let left: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
        // Saved where the save dialog said, ".mp4" added when left off.
        let chosen = dir.join("Elsewhere").join("my video");
        std::fs::create_dir_all(chosen.parent().unwrap()).unwrap();
        let out = timelapse_render_start(folder.to_string_lossy().to_string(), 2, false, None, None, Some(true), Some(chosen.to_string_lossy().to_string()), None).unwrap();
        assert!(out.ends_with("my video.mp4"), "{out}");
        let (w, h) = size(false, true);
        let frame = |v: u8| vec![v; (w * h * 3) as usize];
        assert_eq!(push_frame(0, frame(40)).unwrap(), 1);
        assert_eq!(push_frame(1, frame(80)).unwrap(), 2);
        assert_eq!(tauri::async_runtime::block_on(timelapse_render_finish()).unwrap(), out);
        assert!(std::fs::metadata(&out).unwrap().len() > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_frames_are_found() {
        let mut frames: Vec<(String, u64)> = (0..10).map(|i| (format!("/a/_{i}.RW2"), 36_000_000 + i as u64)).collect();
        frames[4].1 = 17_039_360;
        frames.push(("/a/notes.txt".into(), 10));
        assert_eq!(short_frames(&frames), vec!["_4.RW2".to_string()]);
        frames[4].1 = 35_000_000;
        assert!(short_frames(&frames).is_empty());
    }

    #[test]
    fn names_never_overwrite() {
        let dir = std::env::temp_dir().join(format!("rapidone-tl-render-{}", std::process::id()));
        let folder = dir.join("Moonrise");
        std::fs::create_dir_all(&folder).unwrap();
        let a = out_path(&folder, false, false);
        assert_eq!(a.file_name().unwrap(), "Moonrise_timelapse_1080p.mp4");
        std::fs::write(&a, b"x").unwrap();
        assert_eq!(out_path(&folder, false, false).file_name().unwrap(), "Moonrise_timelapse_1080p-2.mp4");
        assert_eq!(out_path(&folder, true, false).file_name().unwrap(), "Moonrise_timelapse_4k.mp4");
        assert_eq!(out_path(&folder, false, true).file_name().unwrap(), "Moonrise_timelapse_1080p_portrait.mp4");
        assert_eq!(out_path(&folder, true, true).file_name().unwrap(), "Moonrise_timelapse_4k_portrait.mp4");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
