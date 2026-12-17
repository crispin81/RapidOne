//! Timelapse mode (Chris, 15 Dec 2026): the sequence's own file and the frames' brightness.
//!
//! `sidecars/timelapse.json` in the working folder holds the keyframes (by file name), the Ramp
//! group's sliders and the measured brightness (src/timelapse.ts reads and writes its text). It is a
//! file of its own because writing a photo's edit rewrites its whole `.rpd` (sidecar.rs `write_edit`).
//!
//! The ramp writes in-between frames' edits through the usual `.rpd` writer. Before it first does,
//! `backup` copies each frame's `.rpd` into `sidecars/timelapse-backup/` (once: an existing copy is
//! never replaced), so the edits from before the ramp can be put back by hand.
//!
//! `brightness` measures each frame's camera picture (the RAW's embedded JPEG, or the JPEG / TIFF
//! itself), never RapidOne's render, so the ramp's own changes never feed back into Deflicker.

use std::path::{Path, PathBuf};

const FILE: &str = "timelapse.json";
const BACKUP: &str = "timelapse-backup";

fn file_for(folder: &Path) -> PathBuf {
    folder.join(crate::sidecar::FOLDER).join(FILE)
}

/// The sequence's settings (`sidecars/timelapse.json`), or None when the folder has none yet.
#[tauri::command]
pub fn timelapse_read(folder: String) -> Option<String> {
    std::fs::read_to_string(file_for(Path::new(&folder))).ok()
}

/// Writes `sidecars/timelapse.json`, through a temporary file and a rename.
#[tauri::command]
pub fn timelapse_write(folder: String, contents: String) -> Result<(), String> {
    write_atomic(&file_for(Path::new(&folder)), &contents)
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, contents).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Copies each photo's `.rpd` into `sidecars/timelapse-backup/`, unless a copy is there already.
/// Photos with no `.rpd` get an empty `<name>.rpd.none` marker (they had no edit). Returns how many
/// were copied or marked this time.
#[tauri::command]
pub fn timelapse_backup(photos: Vec<String>) -> Result<usize, String> {
    let mut n = 0;
    for p in photos {
        let photo = Path::new(&p);
        let Some(rpd) = crate::sidecar::path_for(photo) else { continue };
        let (Some(dir), Some(name)) = (rpd.parent(), rpd.file_name()) else { continue };
        let backup_dir = dir.join(BACKUP);
        let copy = backup_dir.join(name);
        let none = backup_dir.join(format!("{}.none", name.to_string_lossy()));
        if copy.exists() || none.exists() {
            continue;
        }
        std::fs::create_dir_all(&backup_dir).map_err(|e| format!("{}: {e}", backup_dir.display()))?;
        if rpd.exists() {
            std::fs::copy(&rpd, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
        } else {
            std::fs::write(&none, b"").map_err(|e| format!("{}: {e}", none.display()))?;
        }
        n += 1;
    }
    Ok(n)
}

/// One frame's measured brightness: its path, its file size (so a replaced file is measured again),
/// and log2 of its camera picture's mean linear luminance (None: it couldn't be read).
#[derive(serde::Serialize)]
pub struct FrameBrightness {
    path: String,
    size: u64,
    ev: Option<f32>,
}

/// Measures the frames' brightness, several at once, at background priority.
#[tauri::command]
pub async fn timelapse_brightness(paths: Vec<String>) -> Vec<FrameBrightness> {
    tauri::async_runtime::spawn_blocking(move || {
        use rayon::prelude::*;
        paths
            .par_iter()
            .map(|p| {
                let path = Path::new(p);
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                FrameBrightness { path: p.clone(), size, ev: measure(path) }
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

fn is_rendered(path: &Path) -> bool {
    matches!(
        path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(),
        Some("jpg" | "jpeg" | "tif" | "tiff" | "png" | "webp")
    )
}

fn measure(path: &Path) -> Option<f32> {
    let jpeg = is_rendered(path).then_some(path);
    let img = crate::preview::extract_source_image(path, jpeg).ok()?.image;
    let small = img.thumbnail(256, 256).to_rgb8();
    mean_log_luminance(small.as_raw())
}

/// log2 of the mean linear (Rec. 709) luminance of sRGB pixels (RGB bytes).
pub fn mean_log_luminance(rgb: &[u8]) -> Option<f32> {
    if rgb.len() < 3 {
        return None;
    }
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for px in rgb.as_chunks::<3>().0 {
        sum += (0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2])) as f64;
        n += 1;
    }
    let mean = (sum / n as f64).max(1e-6);
    Some(mean.log2() as f32)
}

/// Timelapse's testing access (Chris, 16 Dec), done as astro's: only a scrambled fingerprint of the code is in the
/// source. Entered once, the fingerprint is saved in the app's own data folder (`timelapse-access`, beside `models`),
/// so every run on this computer remembers it. Delete that file to be asked again.
const TIMELAPSE_ACCESS_HASH: &str = "4bbdb5d2f430a5b93c307f0147b75075d0c083eca22b73d404d299319f5c84c0";

fn timelapse_access_file() -> Option<PathBuf> {
    crate::mask::app_models_dir().and_then(|m| m.parent().map(|p| p.join("timelapse-access")))
}

/// The fingerprint of a typed code (any case, spaces round it ignored).
fn timelapse_access_hash(code: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(format!("rapidone-timelapse|{}", code.trim().to_uppercase()));
    format!("{:x}", h.finalize())
}

/// Whether timelapse's testing code has been entered on this computer.
#[tauri::command]
pub fn timelapse_access() -> bool {
    timelapse_access_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .is_some_and(|t| t.trim() == TIMELAPSE_ACCESS_HASH)
}

/// The typed code checked; when it's right, remembered on this computer. Returns whether it was right.
#[tauri::command]
pub fn timelapse_access_try(code: String) -> Result<bool, String> {
    if timelapse_access_hash(&code) != TIMELAPSE_ACCESS_HASH {
        return Ok(false);
    }
    let f = timelapse_access_file().ok_or("no app data folder")?;
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&f, format!("{TIMELAPSE_ACCESS_HASH}\n")).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_doubles_by_one_stop() {
        let a = mean_log_luminance(&[100u8; 300]).unwrap();
        // sRGB 100 → linear ~0.127; linear doubled ~0.254 → sRGB ~138.
        let b = mean_log_luminance(&[138u8; 300]).unwrap();
        assert!(((b - a) - 1.0).abs() < 0.02, "{a} {b}");
        assert!(mean_log_luminance(&[]).is_none());
    }

    #[test]
    fn settings_file_and_backup() {
        let dir = std::env::temp_dir().join(format!("rapidone-timelapse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(crate::sidecar::FOLDER)).unwrap();
        let folder = dir.to_string_lossy().to_string();
        assert!(timelapse_read(folder.clone()).is_none());
        timelapse_write(folder.clone(), "{\"a\":1}".into()).unwrap();
        assert_eq!(timelapse_read(folder.clone()).unwrap(), "{\"a\":1}");

        let a = dir.join("a.RW2");
        let b = dir.join("b.RW2");
        std::fs::write(dir.join(crate::sidecar::FOLDER).join("a.RW2.rpd"), "first").unwrap();
        let paths = vec![a.to_string_lossy().to_string(), b.to_string_lossy().to_string()];
        assert_eq!(timelapse_backup(paths.clone()).unwrap(), 2);
        std::fs::write(dir.join(crate::sidecar::FOLDER).join("a.RW2.rpd"), "second").unwrap();
        // Never replaced once there.
        assert_eq!(timelapse_backup(paths).unwrap(), 0);
        let backup = dir.join(crate::sidecar::FOLDER).join(BACKUP);
        assert_eq!(std::fs::read_to_string(backup.join("a.RW2.rpd")).unwrap(), "first");
        assert!(backup.join("b.RW2.rpd.none").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
