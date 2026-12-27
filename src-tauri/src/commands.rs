use crate::library;
use crate::preview;
use crate::types::{FullPreview, PhotoInfo, ScanPhoto, ScanProgress};
use crate::xmp::{self, RatingFlags};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Emitter;

/// Long edge of filmstrip thumbnails. The filmstrip is a narrow column, so
/// this is smaller than RapidCulling's grid thumbnails.
const FILMSTRIP_THUMB_MAX_DIM: u32 = 480;
/// Long edge of the viewer image until real RAW development lands.
const FULL_PREVIEW_MAX_DIM: u32 = 2400;

/// The folder read that's wanted now: an older one still going stops at its next photo.
static CURRENT_SCAN: AtomicU64 = AtomicU64::new(0);

/// Stops the folder read going on (the x on its loading bar). The photos read so far stay.
#[tauri::command]
pub fn cancel_scan() {
    CURRENT_SCAN.store(0, Ordering::Relaxed);
}

/// Scans the working folder, emitting `photo-ready` per photo as thumbnails
/// finish (in no particular order - the frontend sorts) and returning the
/// paths that failed to decode. `scan` is the frontend's number for this read,
/// on its events so it can drop any from a read it has moved on from.
#[tauri::command]
pub async fn scan_folder(app: tauri::AppHandle, folder: String, scan: u64) -> Result<Vec<String>, String> {
    CURRENT_SCAN.store(scan, Ordering::Relaxed);
    let found = library::find_photos(Path::new(&folder))?;
    let total = found.len();
    let _ = app.emit("scan-progress", ScanProgress { scan, done: 0, total });
    // In the phone app's list of folders (RapidCull for Android).
    tauri_plugin_rapidculling::phone_app::note_recent(Path::new(&folder));

    // Two cores left free, so the rest of the computer (and the app's own window) stays quick while a folder is read.
    let by_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(2).max(1);
    // And no more than half the free memory holds, at 512 MB a reader. Measured 15 Dec: 30 readers
    // on 1149 JPEGs (335 of them 102 MP) took the app to 15.3 GB as the folder opened (about 0.5 GB
    // a reader); 24 MP RAWs about 65 MB a reader.
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let thread_count = by_cores.min(scan_readers_for_memory(sys.available_memory()));
    // One shared line: each reader takes the next photo, so any one of them can finish the folder
    // (with fixed shares, a reader left alone stopped at the end of its own share).
    let next = AtomicUsize::new(0);
    let progress = Arc::new(AtomicUsize::new(0));
    let failed_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    std::thread::scope(|scope| {
        for reader in 0..thread_count.min(found.len()) {
            let app = app.clone();
            let progress = progress.clone();
            let failed_paths = failed_paths.clone();
            let (next, found) = (&next, &found);
            scope.spawn(move || {
                tauri_plugin_rapidculling::priority::background();
                loop {
                    // Memory low (memguard.rs): every reader but the first waits, so the read
                    // carries on slowly instead of filling memory.
                    while reader > 0 && crate::memguard::is_low() && CURRENT_SCAN.load(Ordering::Relaxed) == scan {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                    if CURRENT_SCAN.load(Ordering::Relaxed) != scan {
                        break;
                    }
                    let Some(photo) = found.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    match process_photo(&photo.raw_path, photo.jpeg_path.as_deref()) {
                        Ok(info) => {
                            let _ = app.emit("photo-ready", ScanPhoto { scan, info });
                        }
                        Err(_) => failed_paths
                            .lock()
                            .unwrap()
                            .push(photo.raw_path.to_string_lossy().to_string()),
                    }
                    let done = progress.fetch_add(1, Ordering::Relaxed) + 1;
                    let _ = app.emit("scan-progress", ScanProgress { scan, done, total });
                }
            });
        }
    });

    // Cull's entries kept during this read are on disk before Cull reads the folder.
    tauri_plugin_rapidculling::cache::flush();
    Ok(Arc::try_unwrap(failed_paths).unwrap().into_inner().unwrap())
}

/// Folder readers that half of `free_bytes` holds at 512 MB each, at least one.
pub fn scan_readers_for_memory(free_bytes: u64) -> usize {
    ((free_bytes / 2) / (512 << 20)).max(1) as usize
}

fn process_photo(raw_path: &Path, jpeg_path: Option<&Path>) -> Result<PhotoInfo, String> {
    use tauri_plugin_rapidculling::{cache, preview as cull_preview};
    // Shared with Cull (its cache, cache.rs in the module): each photo's camera JPEG is pulled out of
    // the RAW and decoded once for both. Kept already: the film strip's thumbnail from its 1,200 px
    // preview. Not yet: decoded here, and Cull's entry kept too, so its scan then finds it ready.
    // Read once for both (cache::load_or_make): kept already, or Cull reading it this moment, or
    // decoded here now: the full picture shrunk once to Cull's 1,200 px and let go (no full-size
    // copies), Cull's fingerprint taken from the full one as its own scan does.
    let kept = cache::load_or_make(raw_path, || {
        let extracted = preview::extract_source_image(raw_path, jpeg_path)?;
        let dhash = cull_preview::compute_dhash(&extracted.image);
        let small = {
            let (w, h) = image::GenericImageView::dimensions(&extracted.image);
            if w > 1200 || h > 1200 { extracted.image.resize(1200, 1200, image::imageops::FilterType::Triangle) } else { extracted.image }
        };
        let (jpeg, width, height) = cull_preview::make_thumb_jpeg_sized(&small, extracted.orientation, 1200, 75)?;
        Ok(cache::Entry { timestamp_ms: extracted.timestamp_ms, orientation: extracted.orientation, width, height, dhash, jpeg, eyes: None })
    })?;
    // The film strip's thumbnail: the photo as last rendered with its edits, if it has any (kept in
    // the folder's cache), else from the kept camera preview (already the right way up).
    let edited = crate::diskcache::preview_jpeg(raw_path).and_then(|j| image::load_from_memory(&j).ok());
    let img = match edited {
        Some(img) => img,
        None => image::load_from_memory(&kept.jpeg).map_err(|e| e.to_string())?,
    };
    let (thumb_base64, _, _) = preview::make_thumb_base64(&img, 1, FILMSTRIP_THUMB_MAX_DIM)?;
    let timestamp_ms = kept.timestamp_ms;
    // Stars and pick from the photo's .rpd, else (not rated in RapidOne yet) its .xmp.
    let flags = crate::sidecar::flags(raw_path)
        .map(|(rating, pick)| RatingFlags { rating, pick })
        .unwrap_or_else(|| xmp::read(&xmp::sidecar_path_for(raw_path)));

    Ok(PhotoInfo {
        path: raw_path.to_string_lossy().to_string(),
        file_name: raw_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        timestamp_ms,
        thumb_base64,
        rating: flags.rating,
        pick: flags.pick,
        label: label_of(raw_path).to_string(),
        rendered: crate::diskcache::preview_current(raw_path),
        edited: photo_edited(raw_path),
        look: crate::sidecar::look(raw_path).or_else(|| {
            (crate::sidecar::lightroom_applies(raw_path) && crate::preset::for_photo(raw_path).is_some())
                .then(|| serde_json::json!({ "from": "xmp", "name": "XMP edit" }))
        }),
        denoised: crate::sidecar::denoised(raw_path),
    })
}

/// The ready-made picture for a photo's quick preview: a TIFF or JPEG is its
/// own picture; a RAW uses its same-name JPEG if it has one (else its embedded preview).
pub fn picture_file(photo: &Path) -> Option<PathBuf> {
    if crate::imagefile::is_image_file(photo) {
        return Some(photo.to_path_buf());
    }
    ["jpg", "jpeg", "JPG", "JPEG"].iter().map(|ext| photo.with_extension(ext)).find(|p| p.is_file())
}

/// Clears the hand-off TIFFs of these folders' shoots (`handoff::clear`), on closing. Returns the bytes freed.
#[tauri::command]
pub async fn clear_handoffs(folders: Vec<String>) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || crate::handoff::clear(&folders.iter().map(PathBuf::from).collect::<Vec<_>>()))
        .await
        .map_err(|e| e.to_string())
}

/// Sending a photo to the trash moves it to `sidecars/trash/` in its own folder
/// (beside `cache` and `handoff`), with its Lightroom `.xmp` and its `.rpd`. Our
/// own folder, not the system's: Windows has no Recycle Bin on memory cards,
/// many USB sticks or network drives and deletes for good there; a move within
/// the folder never deletes anything, is instant, and is the same on every
/// system. To restore: the photo and .xmp back to the folder, the .rpd back to
/// `sidecars`. A name already in the trash gets " (2)", " (3)"...
pub fn trash_folder(photo_dir: &Path) -> PathBuf {
    photo_dir.join(crate::sidecar::FOLDER).join("trash")
}

/// Whether a photo has an edit, as the thumbnail's "edited" icon shows it: one of RapidOne's in its
/// .rpd, or (none started in RapidOne yet) a Lightroom edit in its .xmp, which RapidOne reads and
/// renders; reset to no edit (the .rpd keeps an empty edit), none.
fn photo_edited(photo: &Path) -> bool {
    if crate::sidecar::has_edit(photo) {
        return true;
    }
    crate::sidecar::lightroom_applies(photo) && crate::preset::for_photo(photo).is_some()
}

/// A photo sent to the trash: where it was, and where it is now (its name there can have " (2)").
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Trashed {
    pub path: String,
    pub trashed: String,
}

/// Sends photos to the trash (`trash_folder`). Returns the photos moved, with where each went.
#[tauri::command]
pub async fn trash_photos(paths: Vec<String>) -> Result<Vec<Trashed>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut moved = Vec::new();
        for path in &paths {
            let photo = PathBuf::from(path);
            if !photo.is_file() {
                continue;
            }
            let trashed = trash_one(&photo).map_err(|e| format!("{}: {e}", photo.display()))?;
            moved.push(Trashed { path: path.clone(), trashed: trashed.to_string_lossy().to_string() });
        }
        Ok(moved)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Puts photos back from the trash (Undo after a delete): each photo where it was, its .xmp beside
/// it and its .rpd back in `sidecars`, as `trash_one` moved them. A photo whose place has been taken
/// meanwhile is left in the trash. Returns the photos put back.
#[tauri::command]
pub async fn restore_photos(items: Vec<Trashed>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut back = Vec::new();
        for item in &items {
            let (photo, trashed) = (PathBuf::from(&item.path), PathBuf::from(&item.trashed));
            if photo.exists() || !trashed.is_file() {
                continue;
            }
            let trash = trashed.parent().ok_or("no folder")?;
            let name = trashed.file_stem().ok_or("no name")?.to_string_lossy().to_string();
            let ext = trashed.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            std::fs::rename(&trashed, &photo).map_err(|e| format!("{}: {e}", photo.display()))?;
            // The photo is back; its companions follow.
            let xmp = trash.join(format!("{name}.xmp"));
            if xmp.is_file() {
                let _ = std::fs::rename(&xmp, photo.with_extension("xmp"));
            }
            let rpd = trash.join(format!("{name}{ext}.rpd"));
            if let (true, Some(to)) = (rpd.is_file(), crate::sidecar::path_for(&photo)) {
                let _ = std::fs::rename(&rpd, to);
            }
            back.push(item.path.clone());
        }
        Ok(back)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Moves one photo (and its .xmp and .rpd) into the trash; where the photo went.
fn trash_one(photo: &Path) -> Result<PathBuf, String> {
    let trash = trash_folder(photo.parent().ok_or("no folder")?);
    let stem = photo.file_stem().ok_or("no name")?.to_string_lossy().to_string();
    let ext = photo.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let xmp = photo.with_extension("xmp");
    let rpd = crate::sidecar::path_for(photo).filter(|p| p.is_file());
    // A name free for the photo, its .xmp and its .rpd alike.
    let name_for = |n: u32| if n == 1 { stem.clone() } else { format!("{stem} ({n})") };
    let free = |n: u32| {
        let s = name_for(n);
        ["", ".rpd"].iter().all(|tail| !trash.join(format!("{s}{ext}{tail}")).exists()) && !trash.join(format!("{s}.xmp")).exists()
    };
    let name = name_for((1..).find(|&n| free(n)).unwrap_or(1));
    std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    std::fs::rename(photo, trash.join(format!("{name}{ext}"))).map_err(|e| e.to_string())?;
    // The photo is in the trash now; its companions follow.
    if xmp.is_file() {
        let _ = std::fs::rename(&xmp, trash.join(format!("{name}.xmp")));
    }
    if let Some(rpd) = rpd {
        let _ = std::fs::rename(&rpd, trash.join(format!("{name}{ext}.rpd")));
    }
    Ok(trash.join(format!("{name}{ext}")))
}

/// One more photo for the library (the TIFF Retouch has just handed back):
/// its thumbnail, stars and capture time, as the folder scan makes them. A
/// TIFF or JPEG is its own source image.
#[tauri::command]
pub async fn add_photo(path: String) -> Result<PhotoInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        process_photo(&p, Some(&p))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The camera pictures being decoded now and the one asked for last, so fast stepping can't start
/// a full decode for every photo passed (a 102 MP JPEG decodes whole: measured 15 Dec, with the
/// develops limited, 59 fast presses on GFX100S JPEGs still reached 11 GB). As `DEVELOPS_AT_ONCE`.
static CAMERA_DECODING: Mutex<usize> = Mutex::new(0);
static CAMERA_DECODED: std::sync::Condvar = std::sync::Condvar::new();

/// The photo open in the viewer (the page says, `set_open_photo`), and a count raised each time it
/// changes, so work waiting for its turn can tell the viewer has moved on since it was asked.
/// Set by the page only: a late request for a photo already left used to set it back and made the
/// landed photo's own develop give up (15 Dec test, the camera picture stayed up for good).
static OPEN_PHOTO: Mutex<String> = Mutex::new(String::new());
static OPEN_COUNT: AtomicU64 = AtomicU64::new(0);

#[tauri::command]
pub fn set_open_photo(path: String) {
    let mut open = OPEN_PHOTO.lock().unwrap_or_else(|e| e.into_inner());
    if *open != path {
        *open = path;
        OPEN_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

/// Starting the viewer's work for `path` while another photo is open: asked for before the viewer
/// moved on, and only reaching its turn now. Measured 15 Dec (653567f, 820 fast presses through
/// 1149 JPEGs): such requests started up to two minutes after the presses ended, found a free slot
/// and developed in full (1,024 of 1,396), and the landed photo's own waited behind them (31 s, once
/// over 2 minutes). Up to 50 ms is allowed for the page's `set_open_photo` to arrive first.
fn left_already(path: &str) -> bool {
    for _ in 0..10 {
        {
            let open = OPEN_PHOTO.lock().unwrap_or_else(|e| e.into_inner());
            if open.is_empty() || *open == path {
                return false;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    true
}

/// Asked at `count` (OPEN_COUNT then) for `path`: the viewer has opened another photo since.
fn moved_on_from(path: &str, count: u64) -> bool {
    OPEN_COUNT.load(Ordering::SeqCst) != count && *OPEN_PHOTO.lock().unwrap_or_else(|e| e.into_inner()) != path
}

/// A place to decode `path`'s camera picture in, at most `DEVELOPS_AT_ONCE` at once; None if the
/// viewer opened another photo while it waited.
fn camera_slot(path: &str) -> Option<impl Drop> {
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            *CAMERA_DECODING.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
            CAMERA_DECODED.notify_all();
        }
    }
    if left_already(path) {
        return None;
    }
    let count = OPEN_COUNT.load(Ordering::SeqCst);
    let mut n = CAMERA_DECODING.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if *n < DEVELOPS_AT_ONCE {
            *n += 1;
            return Some(Slot);
        }
        if moved_on_from(path, count) {
            return None;
        }
        n = CAMERA_DECODED.wait_timeout(n, std::time::Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

#[tauri::command]
pub async fn get_full_preview(path: String) -> Result<FullPreview, String> {
    let Some(_slot) = camera_slot(&path) else { return Err(MOVED_ON.into()) };
    let raw_path = PathBuf::from(&path);
    let jpeg_candidate = picture_file(&raw_path);

    // Embedded preview / sibling JPEG for now. Real RAW development (demosaic
    // + the adjustment pipeline) replaces this in a later step.
    let extracted = preview::extract_source_image(&raw_path, jpeg_candidate.as_deref())?;
    let (image_base64, width, height) =
        preview::make_thumb_base64(&extracted.image, extracted.orientation, FULL_PREVIEW_MAX_DIM)?;

    Ok(FullPreview {
        path,
        image_base64,
        width,
        height,
    })
}

// Ratings and picks use RapidCulling's exact sidecar format, so a folder
// culled in either app shows the same stars/picks/rejects in the other.

/// Changes a photo's stars/pick: in its .rpd (RapidOne's rule; standalone
/// RapidCulling keeps them in the .xmp), starting from what it has now.
fn update_flags(path: &str, update: impl FnOnce(&mut RatingFlags)) -> Result<(), String> {
    let photo = PathBuf::from(path);
    let mut flags = crate::sidecar::flags(&photo)
        .map(|(rating, pick)| RatingFlags { rating, pick })
        .unwrap_or_else(|| xmp::read(&xmp::sidecar_path_for(&photo)));
    update(&mut flags);
    crate::sidecar::set_flags(&photo, flags.rating, flags.pick)
}

#[tauri::command]
pub async fn set_rating(path: String, rating: i8) -> Result<(), String> {
    update_flags(&path, |f| f.rating = rating)
}

#[tauri::command]
pub async fn set_pick(path: String, pick: bool) -> Result<(), String> {
    update_flags(&path, |f| f.pick = pick)
}

/// Changing both at once must be one read-modify-write, or two concurrent
/// calls can race and leave a photo both picked and rejected.
#[tauri::command]
pub async fn set_rating_and_pick(path: String, rating: i8, pick: bool) -> Result<(), String> {
    update_flags(&path, |f| {
        f.rating = rating;
        f.pick = pick;
    })
}

/// A photo's colour label: its `.rpd`'s, else (not labelled in RapidOne yet) its `.xmp`'s `xmp:Label`.
pub fn label_of(photo: &Path) -> &'static str {
    crate::sidecar::label(photo).unwrap_or_else(|| xmp::read_label(&xmp::sidecar_path_for(photo)))
}

/// Sets a photo's colour label in its `.rpd` ("" takes it off).
#[tauri::command]
pub async fn set_label(path: String, label: String) -> Result<(), String> {
    crate::sidecar::set_label(&PathBuf::from(path), &label)
}

/// Measures how much to rotate and keystone-correct a photo (see
/// `transform.rs`). Runs on the embedded preview / sibling JPEG, upright.
#[tauri::command]
pub async fn auto_transform(path: String) -> Result<AutoTransformed, String> {
    // At background priority (several photos measured at once while "Level all" goes through a
    // folder): the photo on screen renders first.
    tauri::async_runtime::spawn_blocking(move || background_pool().install(|| auto_transform_of(&path)))
        .await
        .map_err(|e| e.to_string())?
}

fn auto_transform_of(path: &str) -> Result<AutoTransformed, String> {
    let raw_path = PathBuf::from(path);
    let jpeg_candidate = picture_file(&raw_path);
    let extracted = preview::extract_source_image(&raw_path, jpeg_candidate.as_deref())?;
    let upright = preview::apply_orientation(extracted.image, extracted.orientation);
    // Focal length is assumed to equal the long edge (~36mm full-frame
    // equivalent). The preview's perspective correction uses the same
    // assumption, so the lines still come out straight; only the reported
    // tilt in degrees is nominal. Reading the real focal length from EXIF is
    // a later refinement.
    let auto = crate::transform::analyse(&upright, 1.0);
    // The Scale that hides the white the warp uncovers, for Level and for Level + keystone: the
    // sliders as the app sets them from the measurement (transform.ts's roundRotate, tiltToVertical).
    let (w, h) = (upright.width() as f32, upright.height() as f32);
    let turn = |deg: f32| (deg.clamp(-45.0, 45.0) * 10.0).round() / 10.0;
    let vertical = auto.vertical_tilt_deg.map_or(0.0, |t| (t / 0.4).clamp(-100.0, 100.0).round());
    // Level turns by its own angle (horizontals too); keystone by the verticals' with the tilt.
    let level = crate::keystone::Keystone { rotate: turn(auto.rotate_level_deg), ..Default::default() };
    let keystone = crate::keystone::Keystone { rotate: turn(auto.rotate_deg), vertical, ..Default::default() };
    Ok(AutoTransformed {
        cover_scale_level: level.cover_scale(w, h),
        cover_scale_keystone: keystone.cover_scale(w, h),
        auto,
    })
}

/// The auto measurement, and the Scale that crops out the white after each way of applying it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoTransformed {
    #[serde(flatten)]
    pub auto: crate::transform::AutoTransform,
    pub cover_scale_level: f32,
    pub cover_scale_keystone: f32,
}

/// What the viewer shows from the RAW engine: our own development (not the
/// camera's embedded JPEG), plus timings so speed is visible while building it.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DevelopedPreview {
    pub path: String,
    pub image_base64: String,
    pub width: u32,
    pub height: u32,
    pub camera: String,
    pub decode_ms: u128,
    pub develop_ms: u128,
    /// The exposure this image was rendered at, so the viewer can bridge the
    /// gap with a quick approximation while the next render is on its way.
    pub exposure: f32,
    /// The photo's as-shot white balance in Lightroom's numbers (Kelvin, tint),
    /// for the Temperature/Tint sliders' starting point. None without matrices.
    pub as_shot_temperature: Option<f32>,
    pub as_shot_tint: Option<f32>,
    /// Full-resolution pixels per pixel of this preview (the sensor's long
    /// edge over the developed scene's), so the viewer knows what 100% is.
    #[serde(default)]
    pub full_scale: f32,
}

/// Recently developed photos, kept as scene-referred images so slider moves
/// re-render from real RAW data without decoding again.
#[derive(Default)]
pub struct SceneCache {
    entries: Mutex<Vec<(String, Arc<crate::develop::Scene>)>>,
    /// Smaller copies (by photo and long side), for renders while a slider
    /// moves on a screen showing the photo smaller than the preview.
    small: Mutex<Vec<((String, usize), Arc<crate::develop::Scene>)>>,
    /// Photos being developed now (at most `DEVELOPS_AT_ONCE`), and the bell rung when one finishes.
    developing: Mutex<Vec<String>>,
    finished: std::sync::Condvar,
}

/// Photos developed at once, at most. Measured 15 Dec (a Linux PC, a 60-photo JPEG folder with
/// 11 Fujifilm GFX100S 102 MP photos): about 20 arrow presses a second started a develop for every
/// photo passed, all at once, and the app went from 3 GB to 38 GB in 2 s (10 GB on 24 MP RAWs).
/// More wait their turn; one the viewer has moved on from gives up.
const DEVELOPS_AT_ONCE: usize = 2;

/// The answer when the viewer has moved on to another photo before this one's turn came.
pub const MOVED_ON: &str = "moved on to another photo";

/// A develop's place among `DEVELOPS_AT_ONCE` (its photo), given back when dropped.
struct DevelopSlot<'a>(&'a SceneCache, String);

impl Drop for DevelopSlot<'_> {
    fn drop(&mut self) {
        let mut developing = self.0.developing.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = developing.iter().position(|p| *p == self.1) {
            developing.remove(i);
        }
        drop(developing);
        self.0.finished.notify_all();
    }
}

/// The current photo and its neighbours either side (prefetched), with room
/// to step back and forth; each costs about 50 MB at screen size.
const SCENE_CACHE_SIZE: usize = 6;

impl SceneCache {
    /// Memory low (memguard.rs): only the three most recently used photos kept (the open one and,
    /// usually, its prefetched neighbours: which one is open isn't known here), no small copies.
    pub fn shrink(&self) {
        let mut entries = self.entries.lock().unwrap();
        let keep = entries.len().saturating_sub(3);
        entries.drain(..keep);
        drop(entries);
        self.small.lock().unwrap().clear();
    }

    /// The photo's scene if it's in the cache already (never develops it).
    fn peek(&self, path: &str) -> Option<Arc<crate::develop::Scene>> {
        self.entries.lock().unwrap().iter().find(|(p, _)| p == path).map(|(_, s)| s.clone())
    }

    /// The photo at most `long` on its long side (made once from the cached
    /// one); the cached one itself when that is already no bigger.
    fn get_small(&self, path: &str, long: usize) -> Result<Arc<crate::develop::Scene>, String> {
        let scene = self.get_or_develop(path)?;
        let full = scene.image.width.max(scene.image.height);
        if long >= full {
            return Ok(scene);
        }
        let key = (path.to_string(), long);
        if let Some((_, s)) = self.small.lock().unwrap().iter().find(|(k, _)| *k == key) {
            // Made before the whole photo's depth was found: made again, to carry it.
            let stale = (s.depth_map.get().is_none() && scene.depth_map.get().is_some()) || (s.scene3d.get().is_none() && scene.scene3d.get().is_some());
            if !stale {
                return Ok(s.clone());
            }
        }
        let small = Arc::new(crate::develop::Scene {
            image: scene.image.downscaled(long),
            camera: scene.camera.clone(),
            make: scene.make.clone(),
            wb: scene.wb,
            exposure_offset: scene.exposure_offset,
            display_referred: scene.display_referred,
            lens: scene.lens.clone(),
            decode_ms: 0,
            develop_ms: 0,
            // The whole photo's subject mask, if found already (it's the same frame).
            subject_mask: scene.subject_mask.get().cloned().map(std::sync::OnceLock::from).unwrap_or_default(),
            subject_refined: scene.subject_refined.get().cloned().map(std::sync::OnceLock::from).unwrap_or_default(),
            depth_map: scene.depth_map.get().cloned().map(std::sync::OnceLock::from).unwrap_or_default(),
            scene3d: scene.scene3d.get().cloned().map(std::sync::OnceLock::from).unwrap_or_default(),
            scene_refined: scene.scene_refined.get().cloned().map(std::sync::OnceLock::from).unwrap_or_default(),
            denoised: Default::default(),
            colour_cleaned: Default::default(),
        });
        let mut small_entries = self.small.lock().unwrap();
        small_entries.retain(|(k, _)| *k != key);
        small_entries.push((key, small.clone()));
        if small_entries.len() > 3 {
            small_entries.remove(0);
        }
        Ok(small)
    }

    /// A cached scene, moved to the back (so the least recently used goes first).
    fn hit(&self, path: &str) -> Option<Arc<crate::develop::Scene>> {
        let mut entries = self.entries.lock().unwrap();
        let i = entries.iter().position(|(p, _)| p == path)?;
        let hit = entries.remove(i);
        let scene = hit.1.clone();
        entries.push(hit);
        Some(scene)
    }

    /// A place to develop `path` in, waiting while `DEVELOPS_AT_ONCE` are under way or this photo
    /// is being developed already (a neighbour made ahead that the viewer then opened: it's waited
    /// for, not developed twice); None if `give_up` says so first (asked again whenever one
    /// finishes, and every 100 ms).
    fn slot(&self, path: &str, give_up: &dyn Fn() -> bool) -> Option<DevelopSlot<'_>> {
        let mut developing = self.developing.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if developing.len() < DEVELOPS_AT_ONCE && !developing.iter().any(|p| p == path) {
                developing.push(path.to_string());
                return Some(DevelopSlot(self, path.to_string()));
            }
            if give_up() {
                return None;
            }
            developing = self.finished.wait_timeout(developing, std::time::Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// The viewer's photo (`develop_preview`, `render_preview`): given up while waiting for its
    /// turn if the viewer has opened another photo since it was asked (`set_open_photo`).
    pub fn get_for_view(&self, path: &str) -> Result<Arc<crate::develop::Scene>, String> {
        // Cached: no work, whatever is open (Before, a slider frame).
        if let Some(scene) = self.hit(path) {
            return Ok(scene);
        }
        if left_already(path) {
            return Err(MOVED_ON.into());
        }
        let count = OPEN_COUNT.load(Ordering::SeqCst);
        self.develop_unless(path, &|| moved_on_from(path, count))
    }

    /// Made ahead (the neighbours, their noise, their background render): given up while
    /// waiting if the viewer has opened any other photo since it was asked.
    pub fn get_ahead(&self, path: &str) -> Result<Arc<crate::develop::Scene>, String> {
        let count = OPEN_COUNT.load(Ordering::SeqCst);
        self.develop_unless(path, &|| OPEN_COUNT.load(Ordering::SeqCst) != count)
    }

    fn get_or_develop(&self, path: &str) -> Result<Arc<crate::develop::Scene>, String> {
        self.develop_unless(path, &|| false)
    }

    fn develop_unless(&self, path: &str, give_up: &dyn Fn() -> bool) -> Result<Arc<crate::develop::Scene>, String> {
        if let Some(scene) = self.hit(path) {
            return Ok(scene);
        }
        let Some(_slot) = self.slot(path, give_up) else { return Err(MOVED_ON.into()) };
        // Developed by another request while this one waited (the same photo's included).
        if let Some(scene) = self.hit(path) {
            return Ok(scene);
        }
        let scene = Arc::new(crate::develop::develop_scene(Path::new(path), FULL_PREVIEW_MAX_DIM as usize)?);
        // Its subject mask, if found before (kept in the folder's cache), so subject masks render at once.
        if let Some(m) = crate::diskcache::load_mask(Path::new(path)) {
            let _ = scene.subject_mask.set(Some(Arc::new(m)));
        }
        // As its depth map: the PNG is the model's own output (its size is the photo's frame), so
        // a depth mask renders at once too.
        if let Some(d) = crate::diskcache::load_depth(Path::new(path)) {
            let _ = scene.depth_map.set(Some(Arc::new(d)));
        }
        // And its scene geometry (metric distances, normals, sky, field of view), for the depth
        // bar's metres and the Depth Scope.
        if let Some(s) = crate::diskcache::load_scene(Path::new(path)) {
            let _ = scene.scene3d.set(Some(Arc::new(s)));
        }
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|(p, _)| p != path);
        entries.push((path.to_string(), scene.clone()));
        if entries.len() > SCENE_CACHE_SIZE {
            entries.remove(0);
        }
        Ok(scene)
    }
}

fn render_scene(
    path: String,
    scene: &crate::develop::Scene,
    settings: &crate::pipeline::RenderSettings,
) -> Result<DevelopedPreview, String> {
    let img = render_image(scene, settings);
    preview_of(path, scene, settings, &img, PREVIEW_JPEG_QUALITY)
}

/// The viewer's picture at rest: JPEG quality 85 (75 before 1 Nov, as the image crate's writer had
/// it), colour at full size (jpeg.rs).
const PREVIEW_JPEG_QUALITY: u8 = 85;
/// A slider drag's frames: smaller than the photo on screen and stretched up to it, so quality 75's
/// blocks were stretched too and the photo looked heavily compressed while it moved (27 Oct). They're
/// small, so the better quality costs a few ms.
const DRAG_JPEG_QUALITY: u8 = 90;

/// The viewer's picture of a rendered photo.
fn preview_of(
    path: String,
    scene: &crate::develop::Scene,
    settings: &crate::pipeline::RenderSettings,
    img: &image::DynamicImage,
    quality: u8,
) -> Result<DevelopedPreview, String> {
    let (image_base64, width, height) = preview::make_thumb_base64_at(img, 1, FULL_PREVIEW_MAX_DIM, quality)?;
    Ok(DevelopedPreview {
        path,
        image_base64,
        width,
        height,
        camera: scene.camera.clone(),
        decode_ms: scene.decode_ms,
        develop_ms: scene.develop_ms,
        exposure: settings.exposure,
        // A TIFF or JPEG has no camera white balance: neutral is 5500 K, tint 0,
        // so Temperature and Tint work on it as a warm / cool slider.
        as_shot_temperature: scene.wb.map(|w| w.shot_kelvin).or(scene.display_referred.then_some(crate::pipeline::NEUTRAL_KELVIN)),
        as_shot_tint: scene.wb.map(|w| w.shot_tint).or(scene.display_referred.then_some(0.0)),
        // Sensor pixels per scene pixel, times scene pixels per sent pixel (the
        // render is sent scaled down only if it's over the preview size).
        full_scale: scene.image.source_long as f32 / scene.image.width.max(scene.image.height).max(1) as f32
            * (img.width().max(img.height()) as f32 / width.max(height).max(1) as f32),
    })
}

/// A developed photo rendered with these settings, exactly as the viewer
/// shows it (profile, per-camera corrections and all).
pub fn render_image(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings) -> image::DynamicImage {
    render_image_depth(scene, settings, false)
}

/// As `render_image`, 16 bits per channel (the hand-off to RapidRetouch).
pub fn render_image16(
    scene: &crate::develop::Scene,
    settings: &crate::pipeline::RenderSettings,
) -> image::ImageBuffer<image::Rgb<u16>, Vec<u16>> {
    match render_image_depth(scene, settings, true) {
        image::DynamicImage::ImageRgb16(img) => img,
        other => other.to_rgb16(),
    }
}

thread_local! {
    /// On-screen renders (`render_preview`, `render_detail`): depth only if it's known already,
    /// and whether one went without it (so its picture isn't kept as the photo's finished preview).
    static DEPTH_KNOWN_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DEPTH_MISSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` as an on-screen render: it never runs a depth model; returns whether it lacked depth.
fn on_screen<T>(f: impl FnOnce() -> T) -> (T, bool) {
    DEPTH_KNOWN_ONLY.with(|c| c.set(true));
    DEPTH_MISSING.with(|c| c.set(false));
    let out = f();
    DEPTH_KNOWN_ONLY.with(|c| c.set(false));
    (out, DEPTH_MISSING.with(|c| c.replace(false)))
}

/// The photo's depth maps from the folder's cache, into a scene that was developed before they
/// were found (by `find_depth` in the background): then an on-screen render can use them.
fn load_known_depth(scene: &crate::develop::Scene, path: &str) {
    let photo = Path::new(path);
    if scene.depth_map.get().is_none() && crate::diskcache::has_depth(photo) {
        if let Some(d) = crate::diskcache::load_depth(photo) {
            let _ = scene.depth_map.set(Some(Arc::new(d)));
        }
    }
    if scene.scene3d.get().is_none() && crate::diskcache::has_scene(photo) {
        if let Some(s) = crate::diskcache::load_scene(photo) {
            let _ = scene.scene3d.set(Some(Arc::new(s)));
        }
    }
}

/// Cast removal on 8- or 16-bit RGB (`amount` -100..100): green above the average of red and blue is pulled down
/// to it (up), or green below it raised to it, which takes magenta out (down); blended by the amount.
fn remove_cast<T: Copy + Into<f32> + FromF32>(px: &mut [T], amount: f32, max: f32) {
    let a = (amount.abs() / 100.0).clamp(0.0, 1.0);
    let green = amount > 0.0;
    for p in px.chunks_exact_mut(3) {
        let (r, g, b): (f32, f32, f32) = (p[0].into(), p[1].into(), p[2].into());
        let m = (r + b) * 0.5;
        let target = if green { g.min(m) } else { g.max(m) };
        p[1] = T::from_f32((g + (target - g) * a).round().clamp(0.0, max));
    }
}

trait FromF32 {
    fn from_f32(v: f32) -> Self;
}
impl FromF32 for u8 {
    fn from_f32(v: f32) -> Self {
        v as u8
    }
}
impl FromF32 for u16 {
    fn from_f32(v: f32) -> Self {
        v as u16
    }
}

fn render_image_depth(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings, sixteen: bool) -> image::DynamicImage {
    use image::DynamicImage::{ImageRgb16, ImageRgb8};
    // Subject-aware vignette: the subject mask (found once per photo, kept with
    // its scene) turned into the vignette's weights.
    let with_map;
    let settings = if settings.tools.adaptive_vignette != 0.0 && settings.tools.vignette_map.is_none() {
        let mask = scene.subject_mask.get_or_init(|| crate::mask::subject(&scene.image).map(Arc::new));
        let mut s = settings.clone();
        // On the finished picture (post-crop), as the Legacy vignette (`subject::frame_for`).
        let frame = crate::subject::frame_for(settings, scene.image.width, scene.image.height);
        s.tools.vignette_map = mask.as_ref().and_then(|m| crate::subject::from_mask_framed(m, scene.image.width, scene.image.height, frame)).map(Arc::new);
        with_map = s;
        &with_map
    } else {
        settings
    };
    // Subject masks: the photo's own subject mask (found once per photo, kept with its scene).
    let with_subject;
    let settings = if settings.subject_mask.is_none()
        && (settings.gradients.iter().any(crate::gradient::needs_subject)
            || (settings.creative.bokeh.enabled && (settings.creative.bokeh.focus_auto || settings.creative.bokeh.protect_subject > 0.0))
            || (settings.creative.mist.enabled && settings.creative.mist.protect_subject > 0.0))
    {
        let mut s = settings.clone();
        s.subject_mask = scene.subject_refined();
        with_subject = s;
        &with_subject
    } else {
        settings
    };
    // Depth masks: the photo's depth map (found once per photo, kept with its scene). A render
    // without a depth mask, Bokeh or Mist never runs the model.
    let with_depth;
    let settings = if settings.depth_map.is_none()
        && (settings.gradients.iter().any(crate::gradient::needs_depth) || settings.creative.bokeh.enabled || settings.creative.mist.enabled || settings.creative.relight.enabled)
    {
        let mut s = settings.clone();
        // On screen: only a depth already found (a slider never waits on a model run; the Creative
        // effects show once `find_depth` has it). Exports and hand-offs find it here if need be.
        s.depth_map = if DEPTH_KNOWN_ONLY.with(|c| c.get()) { scene.depth_field_known() } else { scene.depth_field() };
        if s.depth_map.is_none() && DEPTH_KNOWN_ONLY.with(|c| c.get()) {
            DEPTH_MISSING.with(|c| c.set(true));
        }
        with_depth = s;
        &with_depth
    } else {
        settings
    };
    // Mist's airlight level, measured on the whole photo (a zoomed part and the export then match
    // the preview).
    let with_ambient;
    let settings = if settings.creative.mist.enabled && settings.mist_ambient.is_none() {
        let mut s = settings.clone();
        s.mist_ambient = Some(s.depth_map.as_deref().map_or(0.18, |d| crate::mist::ambient(&scene.image, d)));
        with_ambient = s;
        &with_ambient
    } else {
        settings
    };
    let t = &settings.tools;
    // Sharpening and grain on the GPU with the render when it renders it (`gpu::want_detail`): the
    // picture's long edge over the sensor's, as below.
    // Negative Sharpen (softening) is on the CPU only: with it, all of detail goes there.
    let wanted = (t.sharpen >= 0.0 && (t.sharpen > 0.0 || t.grain > 0.0)).then(|| {
        let long = match &settings.region {
            Some(r) => r.frame.full_w.max(r.frame.full_h),
            None => scene.image.width.max(scene.image.height) as f32,
        };
        crate::gpu::Detail { sharpen: t.sharpen, grain: t.grain, scale: (long / scene.image.source_long.max(1) as f32).min(1.0) }
    });
    crate::gpu::want_detail(wanted);
    let mut img = {
        let _p = crate::prof::span("render (tone + colour)");
        render_image_tone(scene, settings, sixteen)
    };
    let detail_on_gpu = crate::gpu::detail_done();
    // Detail last, on the finished picture: noise reduction, sharpening, grain.
    // The picture's size against the sensor's, for sharpening's radius (a
    // part of the photo: the whole photo's size at the part's scale).
    let long = match &settings.region {
        Some(r) => r.frame.full_w.max(r.frame.full_h),
        None => img.width().max(img.height()) as f32,
    };
    let scale = (long / scene.image.source_long.max(1) as f32).min(1.0);
    if (t.sharpen != 0.0 || t.grain > 0.0) && !detail_on_gpu {
        let _p = crate::prof::span("sharpen / grain");
        img = match img {
            ImageRgb16(mut rgb) => {
                // Noise is AI noise reduction now, on the scene (render_image_tone).
                crate::detail::apply(&mut rgb, t.sharpen, 0.0, t.grain, scale);
                ImageRgb16(rgb)
            }
            other => {
                let mut rgb = other.to_rgb8();
                crate::detail::apply(&mut rgb, t.sharpen, 0.0, t.grain, scale);
                ImageRgb8(rgb)
            }
        };
    }
    // Astro's Cast (8 Dec): a green or magenta cast taken out of the finished picture. 0 (every photography
    // render) leaves it untouched.
    if settings.cast != 0.0 {
        img = match img {
            ImageRgb16(mut rgb) => {
                remove_cast(rgb.as_mut(), settings.cast, 65535.0);
                ImageRgb16(rgb)
            }
            other => {
                let mut rgb = other.to_rgb8();
                remove_cast(rgb.as_mut(), settings.cast, 255.0);
                ImageRgb8(rgb)
            }
        };
    }
    // Crop, straighten and quarter turns last, so the preview is cut as the export is.
    if !settings.crop.is_none() || !settings.keystone.is_none() {
        let _p = crate::prof::span("crop / straighten");
        img = match img {
            ImageRgb16(rgb) => ImageRgb16(crate::crop::apply(rgb, &settings.crop, &settings.keystone)),
            other => ImageRgb8(crate::crop::apply(other.to_rgb8(), &settings.crop, &settings.keystone)),
        };
    }
    img
}

/// The photo's lens correction (Lensfun), when its Lens button is on and its lens is known.
pub fn lens_correction(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings) -> Option<std::sync::Arc<crate::lens::LensCorrection>> {
    if settings.lens_correct <= 0.0 || scene.display_referred {
        return None;
    }
    let shot = scene.lens.as_ref()?;
    let model = scene.camera.strip_prefix(&scene.make).unwrap_or(&scene.camera).trim();
    crate::lensfun::for_photo(&crate::lensfun::PhotoLens { shot, camera_model: model }, settings.lens_id as u32)
}

/// What the Lens button shows for a photo: the lens its EXIF names, and the database's
/// match for it (id, name), if any.
#[derive(serde::Serialize)]
pub struct LensInfo {
    pub exif: Option<String>,
    pub detected: Option<(u32, String)>,
    /// The lens chosen by hand for this EXIF name, if one was (id, name).
    pub chosen: Option<(u32, String)>,
}

#[tauri::command]
pub async fn lens_info(cache: tauri::State<'_, SceneCache>, path: String, lens_id: Option<f64>) -> Result<(LensInfo, Option<String>), String> {
    // As the viewer's develop: asked on every photo change (LensMenu, for the lens button), so it
    // gives up for a photo already left. Measured 15 Dec: after 820 fast presses, 488 lens_info
    // develops for photos passed ran first and the landed photo showed after 52 s.
    let scene = cache.get_for_view(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let model = scene.camera.strip_prefix(&scene.make).unwrap_or(&scene.camera).trim().to_string();
        let info = LensInfo {
            exif: scene.lens.as_ref().map(|l| l.lens.clone()),
            detected: scene.lens.as_ref().and_then(|l| crate::lensfun::detected(l, &model)),
            chosen: scene.lens.as_ref().and_then(|l| crate::lensfun::choice(&l.lens)).and_then(|id| Some((id, crate::lensfun::name_of(id)?))),
        };
        // The chosen lens's name, when one was chosen.
        let chosen = lens_id.filter(|id| *id > 0.0).and_then(|id| crate::lensfun::name_of(id as u32));
        Ok((info, chosen))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The pickers (White balance, Defringe): the colour where the photo was clicked
/// (`x`, `y`: fractions of the photo as shown) read for each (`pick.rs`).
#[tauri::command]
pub async fn pick_colour(cache: tauri::State<'_, SceneCache>, path: String, settings: crate::pipeline::RenderSettings, x: f32, y: f32) -> Result<crate::pick::Picked, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || crate::pick::pick(&scene, &settings, x, y)).await.map_err(|e| e.to_string())?
}

/// Chooses a lens for every photo whose EXIF names this lens (0: back to the database's match).
#[tauri::command]
pub fn lens_choose(exif: String, lens_id: u32) -> Result<(), String> {
    crate::lensfun::choose(&exif, lens_id)
}

/// The user's own lens profiles (Lensfun .xml): (lenses added, problems).
#[tauri::command]
pub fn lens_add_profiles(paths: Vec<String>) -> (Vec<String>, Vec<String>) {
    crate::lensfun::add_own(&paths.iter().map(PathBuf::from).collect::<Vec<_>>())
}

/// Each photo's EXIF lens name ("" if none), read from its metadata only (fast).
#[tauri::command]
pub async fn lens_names(paths: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use rayon::prelude::*;
        paths
            .par_iter()
            .map(|p| {
                (|| {
                    let src = rawler::rawsource::RawSource::new(std::path::Path::new(p)).ok()?;
                    let dec = rawler::get_decoder(&src).ok()?;
                    dec.raw_metadata(&src, &rawler::decoders::RawDecodeParams::default()).ok()?.exif.lens_model
                })()
                .unwrap_or_default()
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// The lens database in use: (Lensfun commit, date, lenses).
#[tauri::command]
pub fn lens_db_version() -> (String, String, usize) {
    crate::lensfun::version()
}

/// A newer lens database from Lensfun's GitHub (fetched by the app's weekly check), saved
/// over the last one if every file reads. Returns the lenses it now has.
#[tauri::command]
pub async fn lens_db_save(files: Vec<(String, String)>, sha: String, date: String) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || crate::lensfun::save_update(files, &sha, &date)).await.map_err(|e| e.to_string())?
}

/// Whether release `latest` ("v1.2.0") is newer than `current` ("1.1.0"), number by number; false for
/// anything else (a pre-release's "1.2.0-rc1" counts as not a release).
#[tauri::command]
pub fn version_is_newer(latest: String, current: String) -> bool {
    let parts = |v: &str| v.trim().trim_start_matches(['v', 'V']).split('.').map(|n| n.parse::<u64>().ok()).collect::<Option<Vec<u64>>>();
    match (parts(&latest), parts(&current)) {
        (Some(mut l), Some(mut c)) => {
            let n = l.len().max(c.len());
            l.resize(n, 0);
            c.resize(n, 0);
            l > c
        }
        _ => false,
    }
}

/// Lenses in the database matching every word typed: (id, name), at most 40.
#[tauri::command]
pub fn lens_search(query: String) -> Vec<(u32, String)> {
    crate::lensfun::search(&query, 40)
}

/// The last Creative result (key, picture): one photo at a time, so a few tens of MB at most.
static CREATIVE_CACHE: std::sync::Mutex<Option<(u64, Arc<crate::pipeline::SceneImage>)>> = std::sync::Mutex::new(None);
/// The same for the last zoomed-in part (its own slot: the whole-photo preview and the part are
/// rendered in turn as a slider moves, and one slot had each throw the other's out). Zoomed in
/// with Bokeh on, every slider step ran Bokeh on the part again (29 Nov, "laggy").
static CREATIVE_PART_CACHE: std::sync::Mutex<Option<(u64, Arc<crate::pipeline::SceneImage>)>> = std::sync::Mutex::new(None);

/// The whole photo's Creative change at full size (what Relight, Mist and Bokeh add to each pixel
/// of the scene light), kept so a zoomed-in view at any zoom or pan crops it instead of running
/// them on its part again (Chris, 29 Nov: Bokeh re-run at every zoom step was too slow). Made in
/// the background once the settings settle (`render_detail`); one photo at a time.
pub struct FullCreative {
    pub key: u64,
    pub w: usize,
    pub h: usize,
    /// The whole photo's scene light after the Creative tools, at full size.
    pub light: Vec<[f32; 3]>,
}

impl std::fmt::Debug for FullCreative {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FullCreative({} x {})", self.w, self.h)
    }
}

static FULL_CREATIVE: std::sync::Mutex<Option<Arc<FullCreative>>> = std::sync::Mutex::new(None);

/// Memory low (memguard.rs): the Creative results and astro layers' full-size copies dropped (made
/// again when next needed).
pub fn drop_side_caches() {
    *CREATIVE_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *CREATIVE_PART_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *FULL_CREATIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    LAYER_FULL.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
/// The key being made now (0: none), so one is made at a time and not twice.
static FULL_CREATIVE_BUSY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What the full-size Creative change depends on: the photo, everything before the Creative tools
/// (noise, lens, defringe, patches and removals, lens vignetting), their own settings and inputs.
/// `s` is a part's or the whole photo's prepared settings (`zoom::prepare_area`, where the patches
/// are done, so `removals` are the user's own list).
pub fn full_creative_key(full: &crate::develop::Scene, s: &crate::pipeline::RenderSettings, removals: &[crate::removal::Spot]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (full.image.px.as_ptr() as usize, full.image.width, full.image.height).hash(&mut h);
    serde_json::to_string(&s.creative).unwrap_or_default().hash(&mut h);
    format!("{removals:?}").hash(&mut h);
    format!("{:?}", crate::defringe::Defringe::from_settings(s)).hash(&mut h);
    [s.exposure, s.tools.noise, s.tools.colour_noise, s.lens_correct, s.lens_id as f32, s.lens_vignette].map(f32::to_bits).hash(&mut h);
    s.mist_ambient.map(f32::to_bits).hash(&mut h);
    s.depth_map.as_ref().map(|d| Arc::as_ptr(d) as usize).hash(&mut h);
    s.subject_mask.as_ref().map(|m| Arc::as_ptr(m) as usize).hash(&mut h);
    h.finish()
}

/// The full-size Creative change for `key`, if it's been made.
pub fn full_creative_for(key: u64) -> Option<Arc<FullCreative>> {
    FULL_CREATIVE.lock().unwrap().as_ref().filter(|f| f.key == key).cloned()
}

/// Makes the full-size Creative change for the whole photo `part` (`zoom::prepare_area` at full
/// size) with its settings `s`, and keeps it under `key` (claimed first, `claim_full_creative`;
/// released here). False: no Creative tool changed anything.
/// Whether to make the full-size change for `key` now: not made yet, and nothing being made (one at
/// a time; a newer key waits for the next view, which asks again). Then `make_full_creative` must follow.
pub fn claim_full_creative(key: u64) -> bool {
    full_creative_for(key).is_none() && FULL_CREATIVE_BUSY.compare_exchange(0, key, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).is_ok()
}

/// Gives up a claim without making anything.
pub fn release_full_creative(key: u64) {
    let _ = FULL_CREATIVE_BUSY.compare_exchange(key, 0, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst);
}

pub fn make_full_creative(part: &crate::develop::Scene, s: &crate::pipeline::RenderSettings, key: u64) -> bool {
    let made = with_pre_creative(part, s, |image| {
        let out = creative_chain(part, s, image)?;
        Some(FullCreative { key, w: out.width, h: out.height, light: out.px })
    });
    let ok = made.is_some();
    if let Some(f) = made {
        *FULL_CREATIVE.lock().unwrap() = Some(Arc::new(f));
    }
    release_full_creative(key);
    ok
}

/// A part's scene light after the Creative tools, taken from the whole photo's full-size result:
/// per part pixel, the full-size pixels it covers averaged (a part smaller than full size), or the
/// full-size picture sampled between its pixels (larger). The full-size result itself, not a change
/// added to the part's own light: the part's light is made at its own scale (a lens-corrected part
/// is sampled, not averaged; noise and defringe run at its size), and a change made at full size
/// added to it left every sharp glint under the blur as a pressed-in ring (Chris, 29 Nov).
fn with_full_creative(image: &crate::pipeline::SceneImage, frame: &crate::pipeline::Frame, fc: &FullCreative) -> crate::pipeline::SceneImage {
    use rayon::prelude::*;
    let w = image.width;
    let sx = fc.w as f32 / frame.full_w.max(1.0);
    let sy = fc.h as f32 / frame.full_h.max(1.0);
    let px = (0..image.px.len())
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            // The part pixel's footprint on the full-size picture.
            let (fx0, fy0) = ((frame.x0 + x) * sx, (frame.y0 + y) * sy);
            let (fx1, fy1) = ((frame.x0 + x + 1.0) * sx, (frame.y0 + y + 1.0) * sy);
            if fx1 - fx0 <= 1.0 && fy1 - fy0 <= 1.0 {
                // Each full-size pixel spans one or more part pixels: bilinear, between pixel centres.
                let (cx, cy) = (((fx0 + fx1) * 0.5 - 0.5).clamp(0.0, (fc.w - 1) as f32), ((fy0 + fy1) * 0.5 - 0.5).clamp(0.0, (fc.h - 1) as f32));
                let (x0, y0) = (cx.floor() as usize, cy.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(fc.w - 1), (y0 + 1).min(fc.h - 1));
                let (tx, ty) = (cx - x0 as f32, cy - y0 as f32);
                let p = |xx: usize, yy: usize| fc.light[yy * fc.w + xx];
                return std::array::from_fn(|c| {
                    let top = p(x0, y0)[c] + (p(x1, y0)[c] - p(x0, y0)[c]) * tx;
                    let bottom = p(x0, y1)[c] + (p(x1, y1)[c] - p(x0, y1)[c]) * tx;
                    top + (bottom - top) * ty
                });
            }
            let x0 = (fx0.floor().max(0.0) as usize).min(fc.w - 1);
            let y0 = (fy0.floor().max(0.0) as usize).min(fc.h - 1);
            let x1 = (fx1.ceil().max(0.0) as usize).clamp(x0 + 1, fc.w);
            let y1 = (fy1.ceil().max(0.0) as usize).clamp(y0 + 1, fc.h);
            let mut acc = [0.0f32; 3];
            for yy in y0..y1 {
                for d in &fc.light[yy * fc.w + x0..yy * fc.w + x1] {
                    acc[0] += d[0];
                    acc[1] += d[1];
                    acc[2] += d[2];
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as f32;
            acc.map(|v| v / n)
        })
        .collect();
    crate::pipeline::SceneImage { width: image.width, height: image.height, px, source_long: image.source_long }
}

/// What the Creative result depends on: the picture coming in (every pixel, so any change before
/// them counts: noise, lens, patches), their own settings, the depth and subject they use, and
/// the exposure Bokeh's highlights read.
fn creative_key(settings: &crate::pipeline::RenderSettings, image: &crate::pipeline::SceneImage, white: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (image.width, image.height, image.source_long).hash(&mut h);
    // FNV over the pixels' bits: fast enough per render (a few ms on a preview).
    let mut f: u64 = 0xcbf2_9ce4_8422_2325;
    for p in &image.px {
        for v in p {
            f ^= v.to_bits() as u64;
            f = f.wrapping_mul(0x100_0000_01b3);
        }
    }
    f.hash(&mut h);
    serde_json::to_string(&settings.creative).unwrap_or_default().hash(&mut h);
    // A part's place in the photo (the depth and subject are read through it).
    settings.region.as_ref().map(|r| [r.frame.x0, r.frame.y0, r.frame.full_w, r.frame.full_h].map(f32::to_bits)).hash(&mut h);
    settings.depth_map.as_ref().map(|d| Arc::as_ptr(d) as usize).hash(&mut h);
    settings.subject_mask.as_ref().map(|m| Arc::as_ptr(m) as usize).hash(&mut h);
    settings.exposure.to_bits().hash(&mut h);
    settings.mist_ambient.map(f32::to_bits).hash(&mut h);
    white.to_bits().hash(&mut h);
    h.finish()
}

/// Relight, Mist and Bokeh on the scene light (None: none of them is on, or none had its depth),
/// from the cache when nothing they depend on has changed. A part of the photo (zoomed in) has
/// its own one-picture slot, keyed by its frame too, so a slider moving while zoomed in doesn't
/// run them again (a pan or zoom still does).
fn creative_cached(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings, image: &crate::pipeline::SceneImage) -> Option<Arc<crate::pipeline::SceneImage>> {
    let c = &settings.creative;
    if !(c.relight.enabled || c.mist.enabled || c.bokeh.enabled) {
        return None;
    }
    // Light colours read against daylight (5500 K is white in the photo as it's shown), not the
    // camera's as-shot setting: a beach shot on a tungsten preset (3000 K) made a golden sun blue.
    let white = crate::pipeline::NEUTRAL_KELVIN;
    // Zoomed in, with the whole photo's change made already: cropped from it, at any zoom or pan.
    if let (Some(fc), Some(region)) = (&settings.creative_full, &settings.region) {
        return Some(Arc::new(with_full_creative(image, &region.frame, fc)));
    }
    let slot = if settings.region.is_none() { &CREATIVE_CACHE } else { &CREATIVE_PART_CACHE };
    let k = creative_key(settings, image, white);
    if let Some((ck, img)) = slot.lock().unwrap().as_ref() {
        if *ck == k {
            return Some(img.clone());
        }
    }
    let out = creative_chain(scene, settings, image)?;
    let out = Arc::new(out);
    *slot.lock().unwrap() = Some((k, out.clone()));
    Some(out)
}

/// Releases the kept Creative result (the RAW tab, or another photo): its memory back.
pub fn forget_creative() {
    *CREATIVE_CACHE.lock().unwrap() = None;
    *FULL_CREATIVE.lock().unwrap() = None;
    *CREATIVE_PART_CACHE.lock().unwrap() = None;
}

/// The Creative chain itself: Relight, then Mist, then Bokeh; None if none changed anything.
fn creative_chain(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings, image: &crate::pipeline::SceneImage) -> Option<crate::pipeline::SceneImage> {
    let original = image as *const crate::pipeline::SceneImage;
    // Relight (Creative): virtual lights on the scene's own geometry, first of the Creative tools,
    // so Mist's fog and Bokeh's blur work on the relit scene (as a real fog or lens would). Off:
    // nothing at all, bit-identical.
    let relight_image;
    let image = if settings.creative.relight.enabled {
        match settings.depth_map.as_deref().and_then(|depth| {
            // Light colours read against daylight, as in `creative_cached`.
            let white = crate::pipeline::NEUTRAL_KELVIN;
            crate::relight::apply_balanced(image, depth, &settings.creative.relight, settings.region.as_ref().map(|r| &r.frame), white)
        }) {
            Some(out) => {
                relight_image = out;
                &relight_image
            }
            None => image,
        }
    } else {
        image
    };
    // Mist (Creative): depth fog, height fog and glow on the scene light, before Bokeh so the fog
    // is part of what Bokeh blurs. Off: nothing at all, bit-identical.
    let mist_image;
    let image = if settings.creative.mist.enabled {
        match settings.depth_map.as_deref().and_then(|depth| {
            crate::mist::apply(
                image,
                depth,
                &settings.creative.mist,
                if settings.creative.mist.protect_subject > 0.0 { settings.subject_mask.as_deref() } else { None },
                settings.region.as_ref().map(|r| &r.frame),
                settings.mist_ambient,
            )
        }) {
            Some(out) => {
                mist_image = out;
                &mist_image
            }
            None => image,
        }
    } else {
        image
    };
    // Bokeh (Creative): a whole-image pass on the scene light, before the tone curve, with the
    // photo's own metric depth and its two surfaces at edges. Off: nothing at all, bit-identical.
    let bokeh_image;
    let image = if settings.creative.bokeh.enabled {
        match settings.depth_map.as_deref().and_then(|depth| {
            crate::bokeh::apply(
                image,
                depth,
                &settings.creative.bokeh,
                scene.lens.as_ref(),
                if settings.creative.bokeh.focus_auto || settings.creative.bokeh.protect_subject > 0.0 { settings.subject_mask.as_deref() } else { None },
                settings.region.as_ref().map(|r| &r.frame),
                settings.exposure,
            )
        }) {
            Some(out) => {
                bokeh_image = out;
                &bokeh_image
            }
            None => image,
        }
    } else {
        image
    };
    if std::ptr::eq(image, original) {
        None
    } else {
        Some(image.clone())
    }
}

fn render_image_tone(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings, sixteen: bool) -> image::DynamicImage {
    with_pre_creative(scene, settings, |image| render_from_scene_light(scene, settings, sixteen, image))
}

/// The scene light as the Creative tools get it (noise, lens corrections, defringe, patches and
/// removals, lens profile vignetting done), handed to `f`. Shared by every render and by the
/// full-size Creative result kept for zoomed-in views (`full_creative`).
pub fn with_pre_creative<R>(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings, f: impl FnOnce(&crate::pipeline::SceneImage) -> R) -> R {
    // AI noise reduction first (Noise, 0..100: how much of the cleaned
    // scene is used), so every other tool works on the cleaned picture.
    let noise = settings.tools.noise / 100.0;
    // Colour noise reduction (Colour) under it: the AI cleans the unfiltered scene, its share rising
    // with Noise, so the filter's is (100 - Noise)% and colour is never cleaned twice.
    let full_long = settings.region.as_ref().map_or(scene.image.width.max(scene.image.height) as f32, |r| r.frame.full_w.max(r.frame.full_h));
    let colour_scale = full_long / scene.image.source_long.max(1) as f32;
    let filtered = if noise < 1.0 { crate::colournoise::for_scene(scene, settings.tools.colour_noise, colour_scale) } else { None };
    let start = filtered.as_deref().unwrap_or(&scene.image);
    let cleaned = (noise > 0.0)
        .then(|| scene.denoised.get_or_init(|| crate::denoise::kept(&scene.image)).clone())
        .flatten()
        .map(|d| {
            if noise >= 1.0 {
                (*d).clone()
            } else {
                use rayon::prelude::*;
                let px = start.px.par_iter().zip(d.px.par_iter()).map(|(o, c)| std::array::from_fn(|k| o[k] + (c[k] - o[k]) * noise)).collect();
                crate::pipeline::SceneImage { px, ..(*d).clone() }
            }
        });
    let source = cleaned.as_ref().unwrap_or(start);
    // Lens corrections (Lensfun): distortion, fringing and vignetting, first, so every
    // tool and the removals work on the corrected photo. A part of the photo (zoomed in)
    // comes already corrected (`zoom::render_part`).
    let lensfun = if settings.region.is_none() { lens_correction(scene, settings) } else { None };
    let fixed = lensfun.as_ref().map(|c| c.apply(source));
    let source = fixed.as_ref().unwrap_or(source);
    // Defringe (purple / green fringes along edges), on the lens-corrected light. A part of the
    // photo (zoomed in) comes already defringed (`zoom::render_part`).
    let defringed = if settings.region.is_none() {
        let scale = source.width.max(source.height) as f32 / source.source_long.max(1) as f32;
        crate::defringe::apply(source, &crate::defringe::Defringe::from_settings(settings), scale)
    } else {
        None
    };
    let source = defringed.as_deref().unwrap_or(source);
    // Patches (Heal / Clone) and removed objects, in the order they were made, blended into the scene
    // light before every other tool. A part of the photo (zoomed in) comes with them already done
    // (`zoom::render_part`, its patches' sources being anywhere in the photo; it clears the list).
    let spotted = crate::removal::apply_in_order(source, &settings.removals, settings.region.as_ref().map(|r| &r.frame), None);
    let source = spotted.as_ref().unwrap_or(source);
    // Lens profile vignetting, divided out of the scene light first (not on top of Lensfun's).
    let corrected = if settings.lens_correct > 0.0 && scene.lens.is_some() {
        None
    } else {
        scene.lens.as_ref().and_then(|l| crate::lensprofile::correct_vignetting(source, l, settings.lens_vignette / 100.0))
    };
    f(corrected.as_ref().unwrap_or(source))
}

/// Everything from the Creative tools on, for the scene light `image` (`with_pre_creative`).
fn render_from_scene_light(scene: &crate::develop::Scene, settings: &crate::pipeline::RenderSettings, sixteen: bool, image: &crate::pipeline::SceneImage) -> image::DynamicImage {
    // The Creative tools (Relight, Mist, Bokeh) on the scene light. Their result is kept for the
    // last picture they were run on: while RAW's sliders move (tone, colour, detail come after
    // them) they don't run again — paused until something they depend on changes.
    let creative_out = creative_cached(scene, settings, image);
    let image = creative_out.as_deref().unwrap_or(image);
    // A TIFF or JPEG is already toned: the "As is" profile, whatever its edit holds, unless one was picked for
    // it in astro Edit (`profile_on_finished`), which then goes on top of the picture. A RAW never has that.
    let as_is;
    let settings = if scene.display_referred && !settings.on_finished() {
        as_is = crate::pipeline::RenderSettings { profile: crate::pipeline::Profile::AsIs, user_profile: None, ..settings.clone() };
        &as_is
    } else if !scene.display_referred && settings.on_finished() {
        as_is = crate::pipeline::RenderSettings { profile_on_finished: 0.0, ..settings.clone() };
        &as_is
    } else {
        settings
    };
    // A profile the user added (`userprofiles`, by name), where they have it
    // for this camera; else RapidOne's built-in Shinobi profile. Adobe's
    // profiles are used only if the user added them: RapidOne doesn't look
    // for them by itself. A Lightroom edit's Adobe Color / Adobe Standard
    // asks for the user's profile of that name.
    let wanted = settings.user_profile.clone().or_else(|| match settings.profile {
        crate::pipeline::Profile::AdobeColor => Some("Adobe Color".to_string()),
        crate::pipeline::Profile::AdobeStandard => Some("Adobe Standard".to_string()),
        _ => None,
    });
    if settings.on_finished() {
        // On a finished picture: a look of the user's by itself, else the Shinobi profile; no baseline exposure.
        let settings = crate::pipeline::RenderSettings { shadow_tint_scale: crate::adobe::shadow_tint_scale(&scene.camera), ..settings.clone() };
        let look = wanted.and_then(|name| crate::userprofiles::look(&name)).map(|l| crate::dngcolour::ProfileRender::on_finished(&l));
        return match (look, sixteen) {
            (look, true) => image::DynamicImage::ImageRgb16(crate::pipeline::render16(image, &settings, scene.exposure_offset, None, look.as_ref())),
            (Some(look), false) => image::DynamicImage::ImageRgb8(crate::pipeline::render_adobe(image, &settings, scene.exposure_offset, None, &look)),
            (None, false) => crate::pipeline::render_dynamic(image, &settings, scene.exposure_offset, None),
        };
    }
    let adobe = wanted
        .and_then(|name| crate::userprofiles::for_render(&name, &scene.camera))
        .map(|(profile, look)| (profile, look, crate::userprofiles::default_curve()))
        .zip(scene.wb.as_ref());
    match adobe {
        Some(((profile, look, default_curve), wb)) => {
            let render = crate::dngcolour::ProfileRender::new(
                &profile,
                look.as_ref(),
                wb,
                settings.temperature.unwrap_or(wb.shot_kelvin),
                settings.tint.unwrap_or(wb.shot_tint),
                crate::dngcolour::LookOptions { profile_look_table: true, look_curve: true },
                &default_curve,
            );
            let baseline = crate::adobe::baseline_exposure(&scene.make, &scene.camera) + scene.exposure_offset;
            let settings = crate::pipeline::RenderSettings { shadow_tint_scale: crate::adobe::shadow_tint_scale(&scene.camera), ..settings.clone() };
            if sixteen {
                image::DynamicImage::ImageRgb16(crate::pipeline::render16(image, &settings, baseline, Some(wb), Some(&render)))
            } else {
                image::DynamicImage::ImageRgb8(crate::pipeline::render_adobe(image, &settings, baseline, Some(wb), &render))
            }
        }
        None => {
            let baseline = settings.profile.baseline_for(&scene.make, &scene.camera) + scene.exposure_offset;
            let mut settings = settings.clone();
            settings.shadow_tint_scale = crate::adobe::shadow_tint_scale(&scene.camera);
            // The camera model's colour correction, for both Shinobi profiles
            // (it corrects the camera, not the look).
            settings.camera_fix = crate::pipeline::camera_fix(&scene.camera);
            if sixteen {
                image::DynamicImage::ImageRgb16(crate::pipeline::render16(image, &settings, baseline, scene.wb.as_ref(), None))
            } else {
                crate::pipeline::render_dynamic(image, &settings, baseline, scene.wb.as_ref())
            }
        }
    }
}

/// Whether the user has added Adobe Color (for the Lightroom-edit fallback
/// notes). RapidOne doesn't look for Adobe's own install.
#[tauri::command]
pub fn adobe_color_available() -> bool {
    crate::userprofiles::list().iter().any(|p| p.name == "Adobe Color")
}

/// Develops a RAW with RapidOne's engine (cached) and renders it neutral.
#[tauri::command]
pub async fn develop_preview(cache: tauri::State<'_, SceneCache>, path: String) -> Result<DevelopedPreview, String> {
    let scene = cache.get_for_view(&path)?;
    render_scene(path, &scene, &crate::pipeline::RenderSettings::default())
}

/// Develops a photo into the cache ahead of time (the neighbours of the one
/// on screen), so stepping to it skips the RAW decode.
#[tauri::command]
pub async fn prefetch_scene(cache: tauri::State<'_, SceneCache>, path: String) -> Result<(), String> {
    cache.get_ahead(&path).map(|_| ())
}

/// Cleans a cached photo's noise ahead of time (a neighbour with Noise on),
/// so stepping to it shows at once; kept with its scene as when rendered.
#[tauri::command]
pub async fn prepare_noise(cache: tauri::State<'_, SceneCache>, path: String) -> Result<(), String> {
    let scene = cache.get_ahead(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _ = scene.denoised.get_or_init(|| crate::denoise::scene(&scene.image).map(Arc::new));
    })
    .await
    .map_err(|e| e.to_string())
}

/// Every saved RapidOne preset (JSON each), from the app's presets folder.
#[tauri::command]
pub fn list_presets(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    crate::presets::list(&app)
}

/// Saves a RapidOne preset under its name (the same name replaces it).
#[tauri::command]
pub fn save_preset(app: tauri::AppHandle, name: String, contents: String) -> Result<(), String> {
    crate::presets::save(&app, &name, &contents)
}

/// Copies every preset into a folder, as a backup (restore with Import).
#[tauri::command]
pub fn export_presets(app: tauri::AppHandle, folder: String) -> Result<usize, String> {
    crate::presets::export(&app, Path::new(&folder))
}

/// Reads a file as text (a RapidOne preset backup being imported).
#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))
}

#[tauri::command]
pub fn delete_preset(app: tauri::AppHandle, name: String) -> Result<(), String> {
    crate::presets::delete(&app, &name)
}

/// The photo's RapidOne sidecar (`.rpd`, JSON), or None if it has none yet.
#[tauri::command]
pub fn read_sidecar(path: String) -> Option<String> {
    crate::sidecar::read(Path::new(&path))
}

/// Writes the photo's RapidOne sidecar (`.rpd`, JSON).
#[tauri::command]
pub fn write_sidecar(path: String, contents: String) -> Result<(), String> {
    crate::sidecar::write_edit(Path::new(&path), &contents)
}

/// A shoot organised by Cull (Organise: `rated` and `unrated` inside it):
/// its `rated` folder, which Edit opens instead. None otherwise, or when
/// `folder` is already `rated`/`unrated` itself.
#[tauri::command]
pub fn rated_subfolder(folder: String) -> Option<String> {
    let f = Path::new(&folder);
    let name = f.file_name()?.to_string_lossy().to_lowercase();
    if name == "rated" || name == "unrated" {
        return None;
    }
    let rated = f.join("rated");
    rated.is_dir().then(|| rated.to_string_lossy().to_string())
}

/// The shoot's views once Organise has sorted it (All = its own folder,
/// Rated, Unrated), for Edit's switch. None for a folder never organised.
#[tauri::command]
pub fn folder_views(folder: String) -> Option<FolderViews> {
    let root = library::shoot_root(Path::new(&folder));
    let (rated, unrated) = (root.join("rated").is_dir(), root.join("unrated").is_dir());
    (rated || unrated).then(|| FolderViews { root: root.to_string_lossy().into_owned(), rated, unrated })
}

/// Photos in an organised shoot's `rated` folder that are no longer rated (no
/// stars, not picked: Cull's rule) moved to its `unrated` folder, with their
/// `.xmp`, paired JPEG and `.rpd` (Cull's own move). Photos not in a `rated`
/// folder are left alone. Returns the photos moved (their old paths).
#[tauri::command]
pub async fn move_to_unrated(paths: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut moved = Vec::new();
        for path in &paths {
            let photo = Path::new(path);
            let Some(dir) = photo.parent() else { continue };
            if !dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("rated")) {
                continue;
            }
            let dest = library::shoot_root(dir).join("unrated");
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            tauri_plugin_rapidculling::library::move_photo(photo, &dest).map_err(|e| format!("{}: {e}", photo.display()))?;
            moved.push(path.clone());
        }
        Ok(moved)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
pub struct FolderViews {
    pub root: String,
    pub rated: bool,
    pub unrated: bool,
}

/// The stars, pick and colour label of these photos as their sidecars now say (after
/// rating in another tab), as [path, rating, pick, label].
#[tauri::command]
pub fn read_flags(paths: Vec<String>) -> Vec<(String, i8, bool, String)> {
    paths
        .into_iter()
        .map(|p| {
            let path = PathBuf::from(&p);
            let (rating, pick) = crate::sidecar::flags(&path).unwrap_or_else(|| {
                let f = xmp::read(&xmp::sidecar_path_for(&path));
                (f.rating, f.pick)
            });
            let label = label_of(&path).to_string();
            (p, rating, pick, label)
        })
        .collect()
}

/// Finds a photo's subject mask in the background (for the subject-aware
/// vignette), so the slider never waits on it. Kept with the photo's scene.
#[tauri::command]
pub async fn prepare_subject(cache: tauri::State<'_, SceneCache>, path: String) -> Result<bool, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || subject_mask_of(&scene, &path).is_some())
        .await
        .map_err(|e| e.to_string())
}

/// A photo brought up to date with these settings (after a paste onto many photos):
/// its fit-to-screen picture, as the viewer shows it (so opening it later shows the
/// edit at once), and its thumbnail for the filmstrip and library, from one render.
/// On a develop of its own, so the photos being edited stay in the scene cache. Its
/// subject mask, if a subject mask needs it, from the folder's cache (`find_subject`
/// puts it there first).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshedPhoto {
    pub preview: DevelopedPreview,
    pub thumb: String,
}

/// Work done ahead for photos not on screen (their full pictures after a paste or a style): on
/// threads of its own at background priority, so a slider moved meanwhile gets the cores first.
pub fn background_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .thread_name(|i| format!("background-{i}"))
            .start_handler(|_| tauri_plugin_rapidculling::priority::background())
            .build()
            .expect("background thread pool")
    })
}

#[tauri::command]
pub async fn refresh_photo(path: String, settings: crate::pipeline::RenderSettings) -> Result<RefreshedPhoto, String> {
    tauri::async_runtime::spawn_blocking(move || background_pool().install(|| {
        let photo = Path::new(&path);
        let scene = crate::develop::develop_scene(photo, FULL_PREVIEW_MAX_DIM as usize)?;
        if let Some(m) = crate::diskcache::load_mask(photo) {
            let _ = scene.subject_mask.set(Some(Arc::new(m)));
        }
        if let Some(d) = crate::diskcache::load_depth(photo) {
            let _ = scene.depth_map.set(Some(Arc::new(d)));
        }
        if let Some(s) = crate::diskcache::load_scene(photo) {
            let _ = scene.scene3d.set(Some(Arc::new(s)));
        }
        let img = render_image(&scene, &settings);
        let thumb = preview::make_thumb_base64(&img, 1, THUMB_EDGE)?.0;
        Ok(RefreshedPhoto { preview: preview_of(path.clone(), &scene, &settings, &img, PREVIEW_JPEG_QUALITY)?, thumb })
    }))
    .await
    .map_err(|e| e.to_string())?
}

/// Keeps a picture in the folder's cache under the app's settings key for it, so the
/// viewer shows it at once when the photo is opened.
#[tauri::command]
pub fn cache_preview(path: String, key: String, preview: DevelopedPreview) -> Result<(), String> {
    crate::diskcache::save_preview(Path::new(&path), &key, &preview)
}

/// The long side of a thumbnail rendered with a photo's edit.
const THUMB_EDGE: u32 = 480;

/// Finds a photo's subject mask ahead of time for its subject masks (after a paste
/// onto many photos), kept in the folder's cache: on a small develop of its own,
/// so the photos being edited stay in the scene cache. Quick if it's found already.
#[tauri::command]
pub async fn find_subject(path: String) -> Result<bool, String> {
    // At background priority (it's work done ahead: a paste's photos, Subject mask: all photos).
    tauri::async_runtime::spawn_blocking(move || background_pool().install(|| {
        let photo = Path::new(&path);
        if crate::diskcache::load_mask(photo).is_some() {
            return Ok(true);
        }
        let scene = crate::develop::develop_scene(photo, 1600)?;
        Ok(match crate::mask::subject(&scene.image) {
            Some(m) => {
                let _ = crate::diskcache::save_mask(photo, &m);
                true
            }
            None => false,
        })
    }))
    .await
    .map_err(|e| e.to_string())?
}

/// The photo's subject mask, kept with its scene: from the folder's cache if
/// it's been found before; else found now and kept there.
fn subject_mask_of(scene: &crate::develop::Scene, path: &str) -> Option<Arc<crate::mask::Mask>> {
    scene
        .subject_mask
        .get_or_init(|| {
            let photo = Path::new(path);
            crate::diskcache::load_mask(photo)
                .or_else(|| {
                    let m = crate::mask::subject(&scene.image)?;
                    let _ = crate::diskcache::save_mask(photo, &m);
                    Some(m)
                })
                .map(Arc::new)
        })
        .clone()
}

/// The photo's control depth refined against its scene, with the sky mask (and the scene itself,
/// for metres): from the folder's cache if the scene hasn't got one yet (so a click just after
/// the depth was found uses that rather than running the model again), else found now and refined.
fn scene_refined_of(scene: &crate::develop::Scene, path: &str) -> Option<Arc<crate::scene::Refined>> {
    let photo = Path::new(path);
    if scene.scene_refined.get().is_none() {
        if scene.scene3d.get().is_none() {
            if let Some(s) = crate::diskcache::load_scene(photo) {
                let _ = scene.scene3d.set(Some(Arc::new(s)));
            }
        }
        if scene.depth_map.get().is_none() {
            if let Some(map) = crate::diskcache::load_depth(photo) {
                let _ = scene.depth_map.set(Some(Arc::new(map)));
            }
        }
    }
    let refined = scene.scene_refined();
    // Made here rather than by `find_depth`: kept in the folder's cache too, so it isn't made again.
    if let Some(s) = scene.scene3d.get().and_then(|s| s.as_ref()) {
        if !crate::diskcache::has_depth(photo) {
            let _ = crate::diskcache::save_depth(photo, &s.control_map());
        }
        if !crate::diskcache::has_scene(photo) {
            let _ = crate::diskcache::save_scene(photo, s);
        }
    }
    refined
}

/// The photo's control depth refined against its scene (`scene_refined_of`'s map), with the two
/// surfaces at its edges.
fn depth_of(scene: &crate::develop::Scene, path: &str) -> Option<Arc<crate::scene::Refined>> {
    scene_refined_of(scene, path)
}

/// The photo's scene geometry: from the folder's cache if the scene hasn't got it yet, else found
/// now (MoGe-2, else None and the depth map is Depth Anything's).
fn scene_of(scene: &crate::develop::Scene, path: &str) -> Option<Arc<crate::scene::Scene3D>> {
    let photo = Path::new(path);
    if scene.scene3d.get().is_none() {
        if let Some(s) = crate::diskcache::load_scene(photo) {
            let _ = scene.scene3d.set(Some(Arc::new(s)));
        }
    }
    let s = scene.scene3d();
    if let Some(s) = &s {
        if !crate::diskcache::has_scene(photo) {
            let _ = crate::diskcache::save_scene(photo, s);
            let _ = crate::diskcache::save_depth(photo, &s.control_map());
        }
    }
    s
}

/// A mask (any kind, combined or not) to show over the photo while it's being set: red where
/// it acts (as Lightroom's overlay), as a PNG data URL over the whole frame, 1024 pixels on
/// its long side. The photo's subject mask is found for it if it needs one.
#[tauri::command]
pub async fn mask_overlay(cache: tauri::State<'_, SceneCache>, path: String, mask: crate::gradient::Gradient, long: Option<u32>, settings: Option<crate::pipeline::RenderSettings>) -> Result<Option<String>, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let subject = if crate::gradient::needs_subject(&mask) {
            subject_mask_of(&scene, &path);
            scene.subject_refined()
        } else {
            None
        };
        let (iw, ih) = (scene.image.width.max(1) as f32, scene.image.height.max(1) as f32);
        let aspect = iw / ih;
        let depth = if crate::gradient::needs_depth(&mask) { depth_of(&scene, &path) } else { None };
        let shape = crate::gradient::MaskShape::new(&mask, aspect, subject.as_deref(), depth.as_deref());
        // A luminosity or colour shape: each overlay pixel's colour, read as the render reads it.
        let keyed = shape.keyed().then(|| (key_gain(&scene, settings.as_ref()), crate::pipeline::Oklab::new()));
        let img = &scene.image;
        // As big as the photo is on screen (zoomed in, a 1024 px overlay stretched over it showed
        // its pixels as steps round a hard edge, 29 Nov), 1024..4096 px and never past the photo.
        let side = long.unwrap_or(1024).clamp(1024, 4096).min(scene.image.width.max(scene.image.height).max(1024) as u32) as f32;
        let (w, h) = if aspect >= 1.0 { (side as u32, (side / aspect).round().max(1.0) as u32) } else { ((side * aspect).round().max(1.0) as u32, side as u32) };
        use rayon::prelude::*;
        let raw: Vec<u8> = (0..(w * h) as usize)
            .into_par_iter()
            .flat_map_iter(|i| {
                let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
                let (fx, fy) = ((x + 0.5) / w as f32, (y + 0.5) / h as f32);
                let lab = keyed.as_ref().map(|(gain, ok)| {
                    let px = ((fx * img.width as f32) as usize).min(img.width.max(1) - 1);
                    let py = ((fy * img.height as f32) as usize).min(img.height.max(1) - 1);
                    crate::gradient::key_lab(img.px[py * img.width + px], *gain, ok)
                });
                let m = shape.at_lab(fx, fy, lab).clamp(0.0, 1.0);
                [255u8, 40, 40, (m * 150.0).round() as u8]
            })
            .collect();
        let mut bytes = Vec::new();
        {
            use image::ImageEncoder;
            // Fast compression: a 4096 px overlay at the default level took far longer to pack.
            image::codecs::png::PngEncoder::new_with_quality(&mut bytes, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Sub)
                .write_image(&raw, w, h, image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
        }
        Ok(Some(format!("data:image/png;base64,{}", STANDARD.encode(&bytes))))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Where a mask's pin goes on the photo (Chris, 8 Dec: "the mask point within the masked area,
/// it gets a bit lost in the corner"): the point deepest inside where the mask (its parts and
/// Invert included) is over half, as fractions of the photo; None when it's nowhere over half.
#[tauri::command]
pub async fn mask_pin(cache: tauri::State<'_, SceneCache>, path: String, mask: crate::gradient::Gradient, settings: Option<crate::pipeline::RenderSettings>) -> Result<Option<[f32; 2]>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let subject = if crate::gradient::needs_subject(&mask) {
            subject_mask_of(&scene, &path);
            scene.subject_refined()
        } else {
            None
        };
        let (iw, ih) = (scene.image.width.max(1) as f32, scene.image.height.max(1) as f32);
        let aspect = iw / ih;
        let depth = if crate::gradient::needs_depth(&mask) { depth_of(&scene, &path) } else { None };
        let shape = crate::gradient::MaskShape::new(&mask, aspect, subject.as_deref(), depth.as_deref());
        let keyed = shape.keyed().then(|| (key_gain(&scene, settings.as_ref()), crate::pipeline::Oklab::new()));
        let img = &scene.image;
        let side = PIN_GRID as f32;
        let (w, h) = if aspect >= 1.0 { (PIN_GRID, ((side / aspect).round() as usize).max(1)) } else { (((side * aspect).round() as usize).max(1), PIN_GRID) };
        let on: Vec<bool> = (0..w * h)
            .map(|i| {
                let (fx, fy) = (((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32);
                let lab = keyed.as_ref().map(|(gain, ok)| {
                    let px = ((fx * img.width as f32) as usize).min(img.width.max(1) - 1);
                    let py = ((fy * img.height as f32) as usize).min(img.height.max(1) - 1);
                    crate::gradient::key_lab(img.px[py * img.width + px], *gain, ok)
                });
                shape.at_lab(fx, fy, lab) > 0.5
            })
            .collect();
        Ok(deepest(&on, w, h).map(|(x, y)| [(x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32]))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The grid a mask's pin is found on (its long side, cells).
const PIN_GRID: usize = 128;

/// The cell of `on` (a `w` x `h` grid) farthest from any cell that's off or the grid's edge (a
/// two-pass chamfer distance, 3-4 weights); None when none is on. Ties: the one nearest the middle.
fn deepest(on: &[bool], w: usize, h: usize) -> Option<(usize, usize)> {
    const BIG: u32 = u32::MAX / 2;
    let mut d: Vec<u32> = on.iter().map(|&o| if o { BIG } else { 0 }).collect();
    let at = |d: &Vec<u32>, x: isize, y: isize| -> u32 { if x < 0 || y < 0 || x >= w as isize || y >= h as isize { 0 } else { d[y as usize * w + x as usize] } };
    for y in 0..h as isize {
        for x in 0..w as isize {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let v = [at(&d, x - 1, y) + 3, at(&d, x, y - 1) + 3, at(&d, x - 1, y - 1) + 4, at(&d, x + 1, y - 1) + 4];
            d[i] = d[i].min(*v.iter().min().unwrap());
        }
    }
    for y in (0..h as isize).rev() {
        for x in (0..w as isize).rev() {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let v = [at(&d, x + 1, y) + 3, at(&d, x, y + 1) + 3, at(&d, x + 1, y + 1) + 4, at(&d, x - 1, y + 1) + 4];
            d[i] = d[i].min(*v.iter().min().unwrap());
        }
    }
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    (0..w * h)
        .filter(|&i| d[i] > 0)
        .max_by(|&a, &b| {
            let far = |i: usize| { let (x, y) = ((i % w) as f32 - cx, (i / w) as f32 - cy); x * x + y * y };
            d[a].cmp(&d[b]).then(far(b).total_cmp(&far(a)))
        })
        .map(|i| (i % w, i / w))
}

#[cfg(test)]
mod pin_tests {
    use super::deepest;

    #[test]
    fn the_pin_is_deep_inside_the_mask() {
        // An L shape: the pin goes in its thick arm, not the corner of its box.
        let (w, h) = (20, 20);
        let on: Vec<bool> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); (x < 12 && y >= 14) || (x < 4 && y < 14) }).collect();
        let (x, y) = deepest(&on, w, h).unwrap();
        assert!(on[y * w + x]);
        assert!(y >= 15 && y <= 18 && x >= 2 && x <= 10, "{x} {y}");
        assert!(deepest(&vec![false; 16], 4, 4).is_none());
        // All on: the middle.
        assert_eq!(deepest(&vec![true; 25], 5, 5), Some((2, 2)));
    }
}

/// The photo's subject mask (refined) as a PNG, base64: frozen into a combined mask with a
/// subject in it when it's copied, so the photos it's pasted onto get this shape as it is.
#[tauri::command]
pub async fn subject_snapshot(cache: tauri::State<'_, SceneCache>, path: String) -> Result<Option<String>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        subject_mask_of(&scene, &path);
        Ok(scene.subject_refined().and_then(|g| g.to_png_base64(1024)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Finds a photo's depth map ahead of time for its depth masks (a paste onto many photos, or a
/// new depth layer), kept in the folder's cache: on a small develop of its own, so the photos
/// being edited stay in the scene cache. Quick if it's found already (at the Depth quality the
/// setting asks for: a photo whose scene was made at the other quality is made again).
///
/// The tiled detail pass (phase 1c §3) runs after this returns, on a background thread, and sends
/// `depth-detail` with the photo's path when it lands, so the coarse map is what's shown first and
/// the mask is updated when the windows have finished.
#[tauri::command]
pub async fn find_depth(app: tauri::AppHandle, cache: tauri::State<'_, SceneCache>, path: String) -> Result<bool, String> {
    let handle = app.clone();
    // The photo open on screen is in the scene cache already: its depth is found on that scene,
    // so the 3D views and renders (which read the same scene) get this one run of the model
    // instead of starting a second of their own beside it.
    let open = cache.peek(&path);
    // At background priority (it's work done ahead: a paste's photos).
    tauri::async_runtime::spawn_blocking(move || background_pool().install(|| {
        let photo = Path::new(&path);
        let want = quality_name(crate::scene::quality());
        let cached_quality = crate::diskcache::scene_quality(photo);
        // A control depth cached already, at this quality, unless it's Depth Anything's fallback and
        // the scene's own models are there now: then it's made again with them.
        let up_to_date = crate::diskcache::has_depth(photo)
            && !(crate::diskcache::depth_is_relative(photo) && crate::scene::available())
            && cached_quality.as_deref() == Some(want);
        if up_to_date {
            detail_later(&handle, &path);
            return Ok(true);
        }
        let t = std::time::Instant::now();
        if let Some(open) = &open {
            if let Some(s) = scene_of(open, &path) {
                let _ = crate::diskcache::save_scene_quality(photo, quality_name(quality_of_model(s.model)));
                detail_after(&handle, &path, t.elapsed());
                return Ok(true);
            }
        }
        let scene = crate::develop::develop_scene(photo, 1600)?;
        // MoGe-2 when it's installed: its control depth, and the whole scene geometry beside it
        // (with the High quality model's detail fitted to it, when that's the setting).
        if let Some(s) = scene.scene3d() {
            let _ = crate::diskcache::save_scene(photo, &s);
            let _ = crate::diskcache::save_depth(photo, &s.control_map());
            let _ = crate::diskcache::save_scene_quality(photo, quality_name(quality_of_model(s.model)));
            detail_after(&handle, &path, t.elapsed());
            return Ok(true);
        }
        // Else Depth Anything V2 Small's relative map (phase 1's fallback), as the control depth.
        let made = match crate::depth::depth(&scene.image) {
            Some(d) => {
                let _ = crate::diskcache::save_depth_relative(photo, &d);
                true
            }
            None => false,
        };
        if made {
            detail_after(&handle, &path, t.elapsed());
        }
        Ok(made)
    }))
    .await
    .map_err(|e| e.to_string())?
}

/// The Depth quality setting's name as the cache marker and the page use it.
fn quality_name(q: crate::scene::Quality) -> &'static str {
    match q {
        crate::scene::Quality::High => "high",
        crate::scene::Quality::Standard => "standard",
    }
}

/// The quality a scene was made at, from its model's name (the High quality pass names itself).
fn quality_of_model(model: &str) -> crate::scene::Quality {
    if model.contains("DA3") {
        crate::scene::Quality::High
    } else {
        crate::scene::Quality::Standard
    }
}

/// Runs the tiled detail pass for a photo in the background after its scene is made: a third of
/// the global pass's cost each, so the budget is three times it (the brief's cap).
fn detail_after(app: &tauri::AppHandle, path: &str, global: std::time::Duration) {
    let handle = app.clone();
    let path = path.to_string();
    let budget = global.saturating_mul(3).max(std::time::Duration::from_millis(600));
    tauri::async_runtime::spawn_blocking(move || background_pool().install(|| detail_pass(&handle, &path, budget)));
}

/// The tiled pass for a photo whose scene is cached already (its global pass wasn't timed: a
/// default budget).
fn detail_later(app: &tauri::AppHandle, path: &str) {
    let handle = app.clone();
    let path = path.to_string();
    tauri::async_runtime::spawn_blocking(move || background_pool().install(|| detail_pass(&handle, &path, std::time::Duration::from_secs(2))));
}

/// The tiled detail pass itself: the scene's own copy is loaded (so it isn't kept in the app's
/// cache), the windows run at the model's own input size, and the result is saved with the scene
/// and announced (`depth-detail`).
fn detail_pass(app: &tauri::AppHandle, path: &str, budget: std::time::Duration) {
    let photo = Path::new(path);
    let Some(mut scene) = crate::diskcache::load_scene(photo) else { return };
    if scene.detail.is_some() {
        return;
    }
    let quality = quality_of_model(scene.model);
    let Ok(developed) = crate::develop::develop_scene(photo, 1600) else { return };
    let Some(detail) = crate::scene::detail(&developed.image, &scene, quality, budget) else { return };
    scene.detail = Some(std::sync::Arc::new(detail));
    if crate::diskcache::save_scene(photo, &scene).is_ok() {
        let _ = app.emit("depth-detail", serde_json::json!({ "path": path }));
    }
}

/// The Depth quality setting: Standard (MoGe-2 alone) or High (with Depth Anything 3 Mono-Large's
/// detail fitted to its metric distance), and whether that model is here.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepthQualityInfo {
    /// `quality`: "standard" or "high" (the setting the engine is using now).
    pub quality: &'static str,
    /// Whether the High quality model is installed (a download finishes it).
    pub hq_installed: bool,
    /// Its download's size, for the offer ("656 MB").
    pub hq_size: String,
    pub hq_name: &'static str,
    /// Whether the High quality model can run here at all (ONNX Runtime is there).
    pub hq_available: bool,
}

#[tauri::command]
pub async fn depth_quality() -> Result<DepthQualityInfo, String> {
    Ok(DepthQualityInfo {
        quality: quality_name(crate::scene::quality()),
        hq_installed: crate::hq::installed().is_some(),
        hq_size: crate::hq::size_text(),
        hq_name: crate::hq::NAME,
        // Building the session here would cost seconds; the model's file and ONNX Runtime are enough.
        hq_available: crate::hq::installed().is_some() && crate::mask::ort_env().is_some(),
    })
}

/// Sets the Depth quality setting (the page also keeps it in its own settings). Photos made at the
/// other quality are made again the next time their depth is asked for.
#[tauri::command]
pub async fn set_depth_quality(quality: String) -> Result<(), String> {
    crate::scene::set_quality(if quality == "high" { crate::scene::Quality::High } else { crate::scene::Quality::Standard });
    Ok(())
}

/// Downloads the High quality depth model into the app's own models folder, resuming a part
/// download and checking its SHA-256. Progress is sent as `depth-download` ({done, total}, bytes).
#[tauri::command]
pub async fn download_hq_depth(app: tauri::AppHandle) -> Result<bool, String> {
    let dir = crate::mask::app_models_dir().ok_or("the app's models folder isn't known yet")?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut sent = 0u64;
        let mut progress = |done: u64, total: u64| {
            // About 30 updates a second at most (a fast link sends a lot of 1 MB chunks).
            if done == total || done - sent >= 8 << 20 {
                sent = done;
                let _ = app.emit("depth-download", serde_json::json!({ "done": done, "total": total }));
            }
        };
        let path = crate::hq::download(&dir, &mut progress)?;
        let _ = app.emit("depth-download", serde_json::json!({ "done": 1, "total": 1, "finished": true }));
        Ok(path.is_file())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The photo's depth at (x, y), fractions of the upright, uncropped photo, from its refined
/// control map, averaged over a small neighbourhood: the band's calibration (the depth bar's
/// Pick). `metres` is the distance that control value stands for (MoGe-2's metric depth; null,
/// Infinity in JSON, when there's no scene geometry or the point is sky). `sky` is 0..1.
#[tauri::command]
pub async fn depth_at(cache: tauri::State<'_, SceneCache>, path: String, x: f32, y: f32) -> Result<DepthAt, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let refined = scene_refined_of(&scene, &path).ok_or("no depth map for this photo")?;
        let control = crate::depth::at_average(&refined.control, x, y);
        let sky = refined.sky.as_ref().map_or(0.0, |s| crate::depth::at_average(s, x, y));
        let metres = scene.scene3d().map_or(f32::NAN, |s| s.metres(control, sky));
        Ok(DepthAt { control, metres, sky })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The factor a render puts the photo's scene light through for exposure (the Exposure slider
/// and the profile's baseline, as `render_settings_image` works them out): what the luminosity and
/// colour masks read the photo's colour at (`gradient::key_lab`). Without settings, the photo's
/// own exposure.
fn key_gain(scene: &crate::develop::Scene, settings: Option<&crate::pipeline::RenderSettings>) -> f32 {
    let default = crate::pipeline::RenderSettings::default();
    let settings = settings.unwrap_or(&default);
    let baseline = if scene.display_referred {
        crate::pipeline::Profile::AsIs.baseline_for(&scene.make, &scene.camera)
    } else {
        let wanted = settings.user_profile.clone().or_else(|| match settings.profile {
            crate::pipeline::Profile::AdobeColor => Some("Adobe Color".to_string()),
            crate::pipeline::Profile::AdobeStandard => Some("Adobe Standard".to_string()),
            _ => None,
        });
        let adobe = scene.wb.is_some() && wanted.and_then(|name| crate::userprofiles::for_render(&name, &scene.camera)).is_some();
        if adobe { crate::adobe::baseline_exposure(&scene.make, &scene.camera) } else { settings.profile.baseline_for(&scene.make, &scene.camera) }
    } + scene.exposure_offset;
    2f32.powf(settings.exposure + baseline)
}

/// The photo's colour at (x, y), fractions of the upright, uncropped photo, as the luminosity and
/// colour masks read it (`gradient::key_lab`, OKLab), averaged over a small neighbourhood: what a
/// click on the photo picks for them. `settings`: the photo's, for its exposure.
#[tauri::command]
pub async fn range_at(cache: tauri::State<'_, SceneCache>, path: String, x: f32, y: f32, settings: Option<crate::pipeline::RenderSettings>) -> Result<[f32; 3], String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let img = &scene.image;
        let (w, h) = (img.width.max(1), img.height.max(1));
        // About a 1000th of the long side either way (at least a pixel): noise averaged out, an
        // edge not much blurred.
        let r = (w.max(h) / 1000).max(1) as i64;
        let (cx, cy) = ((x.clamp(0.0, 1.0) * w as f32) as i64, (y.clamp(0.0, 1.0) * h as f32) as i64);
        let mut sum = [0.0f32; 3];
        let mut n = 0.0f32;
        for yy in (cy - r).max(0)..=(cy + r).min(h as i64 - 1) {
            for xx in (cx - r).max(0)..=(cx + r).min(w as i64 - 1) {
                let p = img.px[yy as usize * w + xx as usize];
                for k in 0..3 {
                    sum[k] += p[k];
                }
                n += 1.0;
            }
        }
        let mean = sum.map(|v| v / n.max(1.0));
        Ok(crate::gradient::key_lab(mean, key_gain(&scene, settings.as_ref()), &crate::pipeline::Oklab::new()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// An Object mask's object: what was painted round, or over (`strokes`, as a brush mask's), found
/// by Remove's outline model (MobileSAM) in the painted area's box, as a PNG (base64) over the
/// whole upright uncropped photo, 2048 px on its long side; None if nothing was found there.
#[tauri::command]
pub async fn object_mask(path: String, strokes: Vec<crate::gradient::Stroke>) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if !crate::lite::can_outline() {
            return Err("The object finder isn't installed (the outline model Remove uses).".to_string());
        }
        let (pic, w, h) = crate::removal::object_picture(Path::new(&path))?;
        let Some((bbox, points)) = object_prompt(&strokes, w, h) else { return Ok(None) };
        let Some(found) = crate::lite::object_outline(&pic, bbox, &points)? else { return Ok(None) };
        let grid = crate::gradient::Grid { w: found.width() as usize, h: found.height() as usize, data: found.pixels().map(|p| p[0] as f32 / 255.0).collect() };
        Ok(grid.to_png_base64(2048))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A Parts mask's people parts (`parts`: `parts::CLASSES` names, or "person") on the photo, as a
/// PNG (base64) over the whole upright uncropped photo, 2048 px on its long side; None if the
/// parts model isn't installed. The photo's subject mask is found first (kept, as for a subject
/// mask), for where its people are.
#[tauri::command]
pub async fn parts_mask(cache: tauri::State<'_, SceneCache>, path: String, parts: Vec<String>, people: Option<Vec<usize>>) -> Result<Option<String>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !crate::parts::available() {
            return Err("The people parts model isn't installed.".to_string());
        }
        let subject = subject_mask_of(&scene, &path);
        // Person by person (8 Dec): each head looked at close up, kept to its own person; the
        // people picked (none: everyone). No heads found (backs turned, no subject): as before.
        if let Some(person) = scene.subject_refined() {
            if let Some(found) = crate::people::cached(&path, &scene.image, &person).filter(|p| !p.heads.is_empty()) {
                let which = people.unwrap_or_default();
                return Ok(crate::people::parts_of(&scene.image, &found, &person, &parts, &which).and_then(|g| g.to_png_base64(2048)));
            }
        }
        Ok(crate::parts::parts_mask(&scene.image, subject.as_deref(), &parts).and_then(|g| g.to_png_base64(2048)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The people on a photo, one by one (`people::find`), left to right: each one's head box,
/// fractions of the upright uncropped photo, for numbering them on screen (Person 1, 2, ...).
/// Empty without a subject or the parts model.
#[tauri::command]
pub async fn people_on(cache: tauri::State<'_, SceneCache>, path: String) -> Result<Vec<[f32; 4]>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        subject_mask_of(&scene, &path);
        let Some(person) = scene.subject_refined() else { return Ok(Vec::new()) };
        Ok(crate::people::cached(&path, &scene.image, &person).map(|p| p.heads.clone()).unwrap_or_default())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The subject mask of just the people `people` (indices, `people_on`'s order) as a PNG (base64):
/// a People mask with some people picked holds it as its shape (`frozen`). None without a subject.
#[tauri::command]
pub async fn people_subject(cache: tauri::State<'_, SceneCache>, path: String, people: Vec<usize>) -> Result<Option<String>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        subject_mask_of(&scene, &path);
        let Some(person) = scene.subject_refined() else { return Ok(None) };
        let Some(found) = crate::people::cached(&path, &scene.image, &person) else { return Ok(None) };
        Ok(crate::people::subject_of(&found, &person, &people).to_png_base64(2048))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What an Object mask's strokes ask the finder (a picture `w` x `h` pixels): the painted area's
/// box (a little bigger), and, when the object was painted over (the strokes fill much of their
/// box) rather than round, a few points along the strokes as points on the object.
fn object_prompt(strokes: &[crate::gradient::Stroke], w: f32, h: f32) -> Option<([f32; 4], Vec<[f32; 2]>)> {
    let painted = crate::gradient::Grid::painted(strokes, w / h.max(1.0));
    let (gw, gh) = (painted.w, painted.h);
    let (mut x0, mut y0, mut x1, mut y1, mut on) = (gw, gh, 0usize, 0usize, 0usize);
    for (i, &v) in painted.data.iter().enumerate() {
        if v >= 0.5 {
            let (x, y) = (i % gw, i / gw);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            on += 1;
        }
    }
    if on == 0 {
        return None;
    }
    let filled = on as f32 / ((x1 - x0 + 1) * (y1 - y0 + 1)) as f32;
    let (sx, sy) = (w / gw as f32, h / gh as f32);
    let (pad_x, pad_y) = ((x1 - x0 + 1) as f32 * 0.03 * sx, (y1 - y0 + 1) as f32 * 0.03 * sy);
    let bbox = [(x0 as f32 * sx - pad_x).max(0.0), (y0 as f32 * sy - pad_y).max(0.0), ((x1 + 1) as f32 * sx + pad_x).min(w), ((y1 + 1) as f32 * sy + pad_y).min(h)];
    // Painted over: half its box or more painted (a ring round something leaves the middle bare).
    let points = if filled >= OBJECT_FILLED {
        let all: Vec<[f32; 2]> = strokes.iter().filter(|s| !s.erase).flat_map(|s| s.points.iter().copied()).collect();
        let step = (all.len() / OBJECT_POINTS).max(1);
        all.iter().step_by(step).take(OBJECT_POINTS).map(|p| [p[0] * w, p[1] * h]).collect()
    } else {
        Vec::new()
    };
    Some((bbox, points))
}

/// How much of its box an Object mask's strokes fill to count as painted over (not round).
const OBJECT_FILLED: f32 = 0.45;
/// Points on the object at most, from strokes painted over it.
const OBJECT_POINTS: usize = 5;

/// A depth mask's Pick: the control value, the metres it stands for (null without a scene), and
/// whether it's sky.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepthAt {
    /// 0..1, 1 = nearest, 0 = farthest (the depth bar's units).
    pub control: f32,
    /// Metres along the optical axis; null (JSON) for sky or without MoGe-2's scene.
    pub metres: f32,
    /// 0..1: 1 where MoGe-2 says there is no surface (sky).
    pub sky: f32,
}

/// What the photo's scene knows about the camera and its distance range, for the depth bar's
/// metre labels and the Depth Scope: the field of view (EXIF's 35 mm-equivalent focal length
/// preferred when it has one, MoGe-2's own kept as a check), MoGe's focal length in pixels, the
/// two anchors the control depth runs between, which model ran, and on what. Also the developed
/// picture's own size and the lens's focal length and f-number, for the Depth Scope's readout.
#[tauri::command]
pub async fn scene_info(cache: tauri::State<'_, SceneCache>, path: String) -> Result<Option<SceneInfo>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(s) = scene_of(&scene, &path) else {
            return Ok(None);
        };
        let (width, height) = (scene.image.width.max(1), scene.image.height.max(1));
        let aspect = width as f32 / height as f32;
        let exif_35mm = focal_35mm(Path::new(&path));
        let (focal_length_mm, f_number) = exif_lens(Path::new(&path));
        let fov_exif_deg = exif_35mm.map(|f| fov_from_35mm(f, aspect));
        Ok(Some(SceneInfo {
            // EXIF's focal length is exact; MoGe's is a fit, so it's the check, not the value.
            fov_x_deg: fov_exif_deg.unwrap_or(s.fov_x_deg),
            fov_moge_deg: s.fov_x_deg,
            fov_exif_deg,
            focal_35mm: exif_35mm,
            focal_px: s.focal_px * width as f32 / s.w.max(1) as f32,
            focal_px_exif: fov_exif_deg.map(|deg| width as f32 * 0.5 / (deg.to_radians() * 0.5).tan()),
            d_near: s.d_near,
            d_far: s.d_far,
            width,
            height,
            focal_length_mm,
            f_number,
            model: s.model,
            ep: crate::scene::execution_provider(),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The photo's camera and distance facts (`scene_info`).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneInfo {
    /// The horizontal field of view, degrees: EXIF's when the photo has a 35 mm-equivalent focal
    /// length, else MoGe-2's.
    pub fov_x_deg: f32,
    /// MoGe-2's own horizontal field of view (a fit; compare it with EXIF's).
    pub fov_moge_deg: f32,
    /// EXIF's, from the 35 mm-equivalent focal length, degrees.
    pub fov_exif_deg: Option<f32>,
    pub focal_35mm: Option<f32>,
    /// The recovered focal length in pixels of the developed picture (MoGe's fit, the one the
    /// point cloud and the metric depth were made with).
    pub focal_px: f32,
    /// EXIF's focal length in those pixels, when the photo has a 35 mm-equivalent one: the one to
    /// trust for lens maths (Bokeh's CoC) when MoGe's fit disagrees.
    pub focal_px_exif: Option<f32>,
    /// The robust anchors the control depth runs between, metres.
    pub d_near: f32,
    pub d_far: f32,
    /// The developed picture's size, which `focal_px` and the Depth Scope's field of view refer to.
    pub width: usize,
    pub height: usize,
    /// EXIF's own focal length (mm) and f-number, when the photo has them (the Depth Scope's
    /// readout; null in JSON when not).
    pub focal_length_mm: Option<f32>,
    pub f_number: Option<f32>,
    pub model: &'static str,
    pub ep: &'static str,
}

/// The lens facts the Bokeh panel shows: the shot's focal length, f-number, 35 mm-equivalent focal,
/// sensor width, lens name and focus distance when EXIF has them, and the scene's own distance
/// anchors (for the panel's metres). None when the photo names no lens at all.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BokehLens {
    pub lens: Option<String>,
    pub focal_mm: Option<f32>,
    pub f_number: Option<f32>,
    pub focal_35mm: Option<f32>,
    pub sensor_width_mm: Option<f32>,
    pub focus_distance_m: Option<f32>,
    /// "exif" when the camera recorded a focus distance, "click" otherwise.
    pub focus_source: &'static str,
    pub d_near: Option<f32>,
    pub d_far: Option<f32>,
}

#[tauri::command]
pub async fn bokeh_lens(cache: tauri::State<'_, SceneCache>, path: String) -> Result<Option<BokehLens>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let shot = scene.lens.as_ref();
        let anchors = scene.scene3d().map(|s| (s.d_near, s.d_far));
        let Some(shot) = shot else {
            return Ok(anchors.map(|(n, f)| BokehLens {
                lens: None,
                focal_mm: None,
                f_number: None,
                focal_35mm: None,
                sensor_width_mm: None,
                focus_distance_m: None,
                focus_source: "click",
                d_near: Some(n),
                d_far: Some(f),
            }));
        };
        Ok(Some(BokehLens {
            lens: (!shot.lens.is_empty()).then(|| shot.lens.clone()),
            focal_mm: (shot.focal > 0.0).then_some(shot.focal),
            f_number: (shot.fnumber > 0.0).then_some(shot.fnumber),
            focal_35mm: shot.focal_35,
            sensor_width_mm: shot.sensor_width_mm,
            focus_distance_m: shot.focus_distance_m,
            focus_source: if shot.focus_distance_m.is_some() { "exif" } else { "click" },
            d_near: anchors.map(|a| a.0),
            d_far: anchors.map(|a| a.1),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A click-to-focus point on the photo as shown (fractions of its box, cropped or not): traced
/// back to the upright, uncropped frame as the colour pickers are, with its control depth, metres
/// and sky. The Bokeh panel stores the fractions and renders the blur from them.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BokehFocus {
    pub u: f32,
    pub v: f32,
    pub control: f32,
    pub metres: f32,
    pub sky: f32,
}

#[tauri::command]
pub async fn bokeh_focus(
    cache: tauri::State<'_, SceneCache>,
    path: String,
    settings: Option<crate::pipeline::RenderSettings>,
    x: f32,
    y: f32,
    auto: Option<bool>,
) -> Result<BokehFocus, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return Err("That's outside the photo".to_string());
        }
        let (w, h) = (scene.image.width.max(1), scene.image.height.max(1));
        let settings = settings.unwrap_or_default();
        let (sw, sh) = crate::zoom::shown_size(&settings.crop, w, h);
        let (px, py) = crate::zoom::source_of(&settings, w, h)(x * sw, y * sh).ok_or("That's outside the photo")?;
        let (u, v) = ((px / w as f32).clamp(0.0, 1.0), (py / h as f32).clamp(0.0, 1.0));
        let refined = scene_refined_of(&scene, &path).ok_or("no depth map for this photo")?;
        let control = if auto.unwrap_or(false) {
            // The subject's own median distance (the panel's "Auto (subject)" line), when its
            // matte is here or can be found.
            let subject = scene.subject_refined();
            crate::bokeh::focus_control(&refined, subject.as_deref(), &crate::creative::Bokeh { focus_auto: true, ..Default::default() })
        } else {
            crate::depth::at_average(&refined.control, u, v)
        };
        let sky = refined.sky.as_ref().map_or(0.0, |s| crate::depth::at_average(s, u, v));
        let metres = scene.scene3d().map_or(f32::NAN, |s| s.metres(control, sky));
        Ok(BokehFocus { u, v, control, metres, sky })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The f-number's own sharp zone (control depth, before Focus range) for a focus at control depth
/// `focus`: what the Depth picture, the scope's planes and the drag tint show. None in Manual, or
/// without metric depth.
#[derive(serde::Serialize)]
pub struct BokehZone {
    pub near: f32,
    pub far: f32,
}

#[tauri::command]
pub async fn bokeh_zone(cache: tauri::State<'_, SceneCache>, path: String, bokeh: crate::creative::Bokeh, focus: f32) -> Result<Option<BokehZone>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some((d_near, d_far)) = scene_refined_of(&scene, &path).and_then(|r| r.anchors) else {
            return Ok(None);
        };
        let facts = crate::bokeh::LensFacts::from_shot(scene.lens.as_ref());
        // As the render (`bokeh::apply`): the scene's metres scaled so the focus sits at EXIF's distance.
        let focus_z = crate::scene::metres_of(focus.clamp(0.0, 1.0), d_near, d_far);
        let scale = facts.exif_focus_m.map_or(1.0, |d| d / focus_z.max(1e-3));
        let control = |m: f32| crate::scene::control_of(m / scale, d_near, d_far);
        Ok(crate::bokeh::sharp_zone(&bokeh, &facts, focus_z * scale).map(|(lo, hi)| BokehZone { near: control(lo), far: control(hi) }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Where a point of the photo's own frame (fractions of the upright, uncropped picture, as the
/// lights store it) lands on the photo as shown: the crop, straighten, keystone and quarter turns
/// undone by inverting `zoom::source_of` numerically (a handful of Newton steps). One call moves a
/// whole photo's worth of handles, so dragging them stays smooth.
#[tauri::command]
pub async fn frame_to_shown(cache: tauri::State<'_, SceneCache>, path: String, settings: crate::pipeline::RenderSettings, points: Vec<(f32, f32)>) -> Result<Vec<(f32, f32)>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (w, h) = (scene.image.width.max(1), scene.image.height.max(1));
        let (sw, sh) = crate::zoom::shown_size(&settings.crop, w, h);
        let to_source = crate::zoom::source_of(&settings, w, h);
        let (wf, hf) = (w as f32, h as f32);
        let mut out = Vec::with_capacity(points.len());
        for (u, v) in points {
            // The target in the photo's pixels, and a first guess: the shown photo's own fractions.
            let (tx, ty) = (u * wf, v * hf);
            let mut p = (u * sw, v * sh);
            let mut ok = false;
            for _ in 0..10 {
                let Some((sx, sy)) = to_source(p.0, p.1) else { break };
                let (ex, ey) = (sx - tx, sy - ty);
                if ex.abs() < 0.2 && ey.abs() < 0.2 {
                    ok = true;
                    break;
                }
                // The Jacobian by finite differences, then one Newton step.
                let (Some((ax, ay)), Some((bx, by))) = (to_source(p.0 + 1.0, p.1), to_source(p.0, p.1 + 1.0)) else { break };
                let (a, b, c, d) = (ax - sx, ay - sy, bx - sx, by - sy);
                let det = a * d - c * b;
                if det.abs() < 1e-9 {
                    break;
                }
                p = (p.0 - (d * ex - c * ey) / det, p.1 - (-b * ex + a * ey) / det);
            }
            // Outside the shown photo (a crop that cuts the light out): still reported, so the page
            // can hide it rather than put it at an edge.
            out.push(if ok || p.0.is_finite() && p.1.is_finite() { (p.0 / sw, p.1 / sh) } else { (f32::NAN, f32::NAN) });
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Match the light: a sun fitted to the photo's own shading (`relight::match_light`), so a second
/// light can agree with the first, or replace it. None without normals or metric depth.
#[tauri::command]
pub async fn relight_match(cache: tauri::State<'_, SceneCache>, path: String) -> Result<Option<crate::creative::Light>, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(refined) = scene_refined_of(&scene, &path) else {
            return Ok(None);
        };
        Ok(crate::relight::match_light(&scene.image, &refined))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The sharp band over the photo: the Depth Scope's own yellow (`src/scope/renderer.ts`).
const FOCUS_YELLOW: image::Rgba<u8> = image::Rgba([255, 230, 0, 235]);

/// The Depth picture under a Bokeh drag, in the Depth Scope's colours: the focus band yellow, the
/// rest dimmed, as a translucent PNG data URL over the whole frame.
#[tauri::command]
pub async fn bokeh_tint(cache: tauri::State<'_, SceneCache>, path: String, near: f32, far: f32) -> Result<Option<String>, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(field) = depth_of(&scene, &path) else {
            return Ok(None);
        };
        let grid = field.control.clone();
        let (iw, ih) = (scene.image.width.max(1) as f32, scene.image.height.max(1) as f32);
        let aspect = iw / ih;
        let (w, h) = if aspect >= 1.0 { (1024u32, (1024.0 / aspect).round().max(1.0) as u32) } else { ((1024.0 * aspect).round().max(1.0) as u32, 1024u32) };
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let (fx, fy) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let d = grid.at(fx, fy).clamp(0.0, 1.0);
            if d >= far && d <= near {
                FOCUS_YELLOW
            } else {
                image::Rgba([0, 0, 0, 235])
            }
        });
        let mut bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(Some(format!("data:image/png;base64,{}", STANDARD.encode(&bytes))))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The point on the photo nearest a control depth: the Depth Scope's focus plane dragged in 3D,
/// which moves the picked focus point to a real pixel at that distance.
#[tauri::command]
pub async fn bokeh_focus_nearest(cache: tauri::State<'_, SceneCache>, path: String, control: f32) -> Result<BokehFocus, String> {
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let refined = scene_refined_of(&scene, &path).ok_or("no depth map for this photo")?;
        let grid = &refined.control;
        let target = control.clamp(0.0, 1.0);
        let mut best = (f32::MAX, 0.5f32, 0.5f32, target);
        // A coarse sweep is enough: the plane is a guide, and the depth changes smoothly.
        let step = ((grid.w * grid.h) / 60_000).max(1);
        for i in (0..grid.data.len()).step_by(step) {
            let (u, v) = (((i % grid.w) as f32 + 0.5) / grid.w as f32, ((i / grid.w) as f32 + 0.5) / grid.h as f32);
            let sky = refined.sky.as_ref().map_or(0.0, |s| s.at(u, v));
            if sky > 0.5 {
                continue;
            }
            let d = (grid.data[i] - target).abs();
            if d < best.0 {
                best = (d, u, v, grid.data[i]);
            }
        }
        let (_, u, v, c) = best;
        let sky = refined.sky.as_ref().map_or(0.0, |s| s.at(u, v));
        let metres = scene.scene3d().map_or(f32::NAN, |s| s.metres(c, sky));
        Ok(BokehFocus { u, v, control: c, metres, sky })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The photo's 35 mm-equivalent focal length (EXIF FocalLengthIn35mmFilm), if it has one.
fn focal_35mm(photo: &Path) -> Option<f32> {
    let f = std::fs::File::open(photo).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(f)).ok()?;
    exif.get_field(exif::Tag::FocalLengthIn35mmFilm, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .filter(|v| *v > 0)
        .map(|v| v as f32)
}

/// The photo's own focal length (mm) and f-number: from the RAW's metadata (as Auto Style reads
/// it), else the file's EXIF (a JPEG or TIFF). Either can be missing.
fn exif_lens(photo: &Path) -> (Option<f32>, Option<f32>) {
    let rat = |r: rawler::formats::tiff::Rational| (r.d > 0).then(|| r.n as f32 / r.d as f32);
    let from_raw = rawler::rawsource::RawSource::new(photo).ok().and_then(|src| {
        let dec = rawler::get_decoder(&src).ok()?;
        let e = dec.raw_metadata(&src, &rawler::decoders::RawDecodeParams::default()).ok()?.exif;
        Some((e.focal_length.and_then(rat), e.fnumber.and_then(rat)))
    });
    if let Some((focal, fnumber)) = from_raw {
        if focal.is_some() || fnumber.is_some() {
            return (focal, fnumber);
        }
    }
    let f = std::fs::File::open(photo).ok();
    let exif = f.and_then(|f| exif::Reader::new().read_from_container(&mut std::io::BufReader::new(f)).ok());
    let Some(exif) = exif else {
        return (None, None);
    };
    let rational = |tag| match exif.get_field(tag, exif::In::PRIMARY).map(|f| f.value.clone()) {
        Some(exif::Value::Rational(r)) => r.first().map(|r| r.to_f32()).filter(|v| *v > 0.0),
        _ => None,
    };
    (rational(exif::Tag::FocalLength), rational(exif::Tag::FNumber))
}

/// The horizontal field of view of a full-frame-equivalent focal length on a frame of this aspect
/// ratio (35 mm equivalent is a diagonal measure: 43.27 mm across the diagonal of 36 x 24).
fn fov_from_35mm(focal_35mm: f32, aspect: f32) -> f32 {
    let half_diag = 21.633 / focal_35mm.max(1e-3);
    let across = aspect / (aspect * aspect + 1.0).sqrt();
    2.0 * (half_diag * across).atan().to_degrees()
}

/// The photo's scene as a point cloud for the Depth Scope: camera-space metres (x right, y down,
/// z forward) and the picture's own colour, decimated to at most `max_points` (300k by default)
/// evenly over the frame, sky left out. A compact binary, base64: "R1PT", a version (u16, 2), the
/// point count (u32), then 13 bytes a point (x, y, z as half precision, r, g, b as bytes, and u, v
/// as u16: the point's place in the upright, uncropped frame x 65535).
#[tauri::command]
pub async fn scene_points(cache: tauri::State<'_, SceneCache>, path: String, max_points: Option<usize>) -> Result<Option<String>, String> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(s) = scene_of(&scene, &path) else {
            return Ok(None);
        };
        let cloud = crate::scene::cloud(&s, &scene.image, max_points.unwrap_or(300_000));
        Ok(Some(STANDARD.encode(&cloud.bytes)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The photo's depth as a picture, warm where it's near and cool where it's far, as a PNG data
/// URL over the whole frame, 1024 pixels on its long side (as `mask_overlay`): what to set a
/// band by. With a depth mask, the part it acts on is shown yellow over it.
#[tauri::command]
pub async fn depth_overlay(cache: tauri::State<'_, SceneCache>, path: String, mask: Option<crate::gradient::Gradient>) -> Result<Option<String>, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let scene = cache.get_or_develop(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(field) = depth_of(&scene, &path) else {
            return Ok(None);
        };
        let grid = field.control.clone();
        let (iw, ih) = (scene.image.width.max(1) as f32, scene.image.height.max(1) as f32);
        let aspect = iw / ih;
        let band = mask
            .as_ref()
            .filter(|m| m.kind == crate::gradient::Kind::Depth)
            .map(|m| crate::gradient::MaskShape::new(m, aspect, None, Some(field.as_ref())));
        let (w, h) = if aspect >= 1.0 { (1024u32, (1024.0 / aspect).round().max(1.0) as u32) } else { ((1024.0 * aspect).round().max(1.0) as u32, 1024u32) };
        // Near: warm (a lit near colour); far: cool (blue), darkened so it reads as distance.
        let (near, far) = ([255.0f32, 176.0, 96.0], [40.0f32, 74.0, 158.0]);
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let (fx, fy) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let d = grid.at(fx, fy).clamp(0.0, 1.0);
            let rgb: [f32; 3] = std::array::from_fn(|c| far[c] + (near[c] - far[c]) * d);
            let in_band = band.as_ref().is_some_and(|b| b.at(fx, fy) >= 0.5);
            if in_band {
                FOCUS_YELLOW
            } else {
                image::Rgba([(rgb[0] * 0.72).round() as u8, (rgb[1] * 0.72).round() as u8, (rgb[2] * 0.72).round() as u8, 170])
            }
        });
        let mut bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(Some(format!("data:image/png;base64,{}", STANDARD.encode(&bytes))))
    })
    .await
    .map_err(|e| e.to_string())?
}


/// Re-renders a developed photo with the given settings - what the sliders
/// call. Uses the cached scene, so it's fast after the first develop.
#[tauri::command]
pub async fn render_preview(
    cache: tauri::State<'_, SceneCache>,
    measured: tauri::State<'_, crate::zoom::MeasuredCache>,
    path: String,
    settings: crate::pipeline::RenderSettings,
    cache_key: Option<String>,
    interactive: Option<bool>,
    shown_long: Option<u32>,
    background: Option<bool>,
) -> Result<DevelopedPreview, String> {
    // Developed first if it isn't cached, a few at a time (`DEVELOPS_AT_ONCE`): given up if the
    // viewer moves on before its turn (a neighbour's background render: if the open photo changes).
    if background.unwrap_or(false) {
        cache.get_ahead(&path)?;
    } else {
        cache.get_for_view(&path)?;
    }
    // While a slider moves: a real render at the size the photo is shown
    // (never smaller, so it looks the same when the full preview follows),
    // not kept or measured.
    if interactive.unwrap_or(false) {
        let long = shown_long.map(|l| (l as usize).div_ceil(200) * 200).unwrap_or(usize::MAX);
        load_known_depth(cache.get_or_develop(&path)?.as_ref(), &path);
        let small = cache.get_small(&path, long)?;
        // The last full render's Definition measures, while they hold what these settings need.
        let reuse = measured.latest_for(&path).filter(|m| m.covers(&settings));
        let settings = crate::pipeline::RenderSettings { reuse_measured: reuse, ..settings };
        #[cfg(debug_assertions)]
        let started = std::time::Instant::now();
        let (img, _) = on_screen(|| render_image(&small, &settings));
        let out = preview_of(path, &small, &settings, &img, DRAG_JPEG_QUALITY);
        // Dev builds: each drag frame's size and time (what the drag settles on, DragScale).
        #[cfg(debug_assertions)]
        eprintln!("[drag] {}x{} {} ms", small.image.width, small.image.height, started.elapsed().as_millis());
        return out;
    }
    let full = || {
        let scene = cache.get_or_develop(&path)?;
        load_known_depth(&scene, &path);
        // What the whole photo measures, kept for zoomed-in detail with these settings.
        let key = crate::zoom::settings_key(&path, &settings);
        let slot = Arc::new(std::sync::Mutex::new(None));
        let measuring = crate::pipeline::RenderSettings { measure_into: Some(slot.clone()), ..settings.clone() };
        let (preview, lacked_depth) = on_screen(|| render_scene(path.clone(), &scene, &measuring));
        let preview = preview?;
        if let Some(m) = slot.lock().unwrap().take() {
            let _ = measured.put(key, m);
        }
        // Kept in the folder's cache, so reopening the shoot shows it at once (not a render that
        // went without its depth: the finished one follows when the depth is found).
        if let (Some(key), false) = (&cache_key, lacked_depth) {
            let _ = crate::diskcache::save_preview(Path::new(&preview.path), key, &preview);
        }
        Ok(preview)
    };
    // A photo not on screen (the ones either side, made ahead): at background priority.
    if background.unwrap_or(false) {
        background_pool().install(full)
    } else {
        full()
    }
}

/// One layer of astro's layered TIFF as Edit renders it (TIF layers, Chris 6 Dec): its own edit,
/// whether its eye is on, and how it goes onto the layers below.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerRender {
    pub name: String,
    pub settings: crate::pipeline::RenderSettings,
    pub visible: bool,
    pub blend: String,
}

/// A layered TIFF's layers (bottom first) each rendered with its own edit, and put together by their
/// blends (the Stars screened over the Nebula); hidden ones left out, black if none shows. `scene`
/// gives each layer's developed picture by its layer path. Returns the picture and the bottom
/// layer's scene (for the preview's details). With the Both entry on top (layertiff.rs, Chris
/// 11 Dec), the layers put together are Both's scene and the picture is that rendered with Both's edit.
pub fn render_layered(
    path: &str,
    layers: &[LayerRender],
    sixteen: bool,
    scene: impl Fn(&str) -> Result<Arc<crate::develop::Scene>, String>,
) -> Result<(image::DynamicImage, Arc<crate::develop::Scene>), String> {
    render_layered_kept(path, layers, sixteen, true, scene)
}

/// As `render_layered`; `keep` false (an export) keeps no Both picture made at full size.
pub fn render_layered_kept(
    path: &str,
    layers: &[LayerRender],
    sixteen: bool,
    keep: bool,
    scene: impl Fn(&str) -> Result<Arc<crate::develop::Scene>, String>,
) -> Result<(image::DynamicImage, Arc<crate::develop::Scene>), String> {
    let (below, top) = crate::layertiff::split_adjust(layers);
    if let Some(top) = top {
        let both = both_scene(path, below, top, keep, &scene)?;
        let img = render_image_depth(&both, &top.settings, sixteen);
        return Ok((img, both));
    }
    let first = below.first().ok_or("no layers")?;
    let (acc, base) = put_together(path, below, false, &scene)?;
    let acc = match acc {
        Some(a) => a,
        // No eye on: black, the size the bottom layer renders at.
        None => {
            let img = render_image_depth(&base, &first.settings, false);
            image::Rgb32FImage::new(img.width(), img.height())
        }
    };
    let img = image::DynamicImage::ImageRgb32F(acc);
    Ok((if sixteen { image::DynamicImage::ImageRgb16(img.to_rgb16()) } else { image::DynamicImage::ImageRgb8(img.to_rgb8()) }, base))
}

/// The layers shown, each rendered with its own edit (in 16 bits when `sixteen`), put together by
/// their blends; None when no eye is on. Also the bottom layer's scene.
fn put_together(
    path: &str,
    layers: &[LayerRender],
    sixteen: bool,
    scene: &impl Fn(&str) -> Result<Arc<crate::develop::Scene>, String>,
) -> Result<(Option<image::Rgb32FImage>, Arc<crate::develop::Scene>), String> {
    let first = layers.first().ok_or("no layers")?;
    let base = scene(&crate::layertiff::layer_path(path, &first.name))?;
    let mut acc: Option<image::Rgb32FImage> = None;
    for l in layers.iter().filter(|l| l.visible) {
        let sc = scene(&crate::layertiff::layer_path(path, &l.name))?;
        let img = render_image_depth(&sc, &l.settings, sixteen).to_rgb32f();
        match acc.as_mut() {
            Some(a) if a.dimensions() == img.dimensions() => crate::layertiff::composite(a, &img, &l.blend),
            Some(_) => return Err("the layers rendered at different sizes".into()),
            None => {
                // The bottom layer shown goes onto black by its own blend (screen onto black is itself).
                let mut a = image::Rgb32FImage::new(img.width(), img.height());
                crate::layertiff::composite(&mut a, &img, &l.blend);
                acc = Some(a);
            }
        }
    }
    Ok((acc, base))
}

/// Both's scene (layertiff.rs): the layers below rendered with their own edits but not cropped
/// (the crop is the photo's, done once by Both), put together in 16 bits; kept by Both's layer path and the layers' size
/// (`keep`), so moving a Both slider renders only Both.
fn both_scene(
    path: &str,
    below: &[LayerRender],
    top: &LayerRender,
    keep: bool,
    scene: &impl Fn(&str) -> Result<Arc<crate::develop::Scene>, String>,
) -> Result<Arc<crate::develop::Scene>, String> {
    let first = below.first().ok_or("no layers")?;
    let base = scene(&crate::layertiff::layer_path(path, &first.name))?;
    let key = crate::layertiff::layer_path(path, &top.name);
    let size = (base.image.width, base.image.height);
    if let Some(s) = crate::layertiff::both_kept(&key, size) {
        return Ok(s);
    }
    let flat: Vec<LayerRender> = below.iter().map(|l| LayerRender { settings: crate::layertiff::without_geometry(&l.settings), ..l.clone() }).collect();
    let (acc, _) = put_together(path, &flat, true, scene)?;
    let acc = acc.unwrap_or_else(|| image::Rgb32FImage::new(size.0 as u32, size.1 as u32));
    let s = Arc::new(crate::imagefile::rendered_picture_scene(&acc, base.image.source_long));
    if keep {
        crate::layertiff::keep_both(&key, size, s.clone());
    }
    Ok(s)
}

/// Edit's picture of a layered TIFF (astro mode, TIF layers): as `render_preview`, with each layer's
/// own edit. Not kept in the folder's cache.
#[tauri::command]
pub async fn render_layers(
    cache: tauri::State<'_, SceneCache>,
    path: String,
    layers: Vec<LayerRender>,
    interactive: Option<bool>,
    shown_long: Option<u32>,
) -> Result<DevelopedPreview, String> {
    let interactive = interactive.unwrap_or(false);
    let long = if interactive { shown_long.map(|l| (l as usize).div_ceil(200) * 200).unwrap_or(usize::MAX) } else { usize::MAX };
    let (res, _) = on_screen(|| render_layered(&path, &layers, false, |p| cache.get_small(p, long)));
    let (img, base) = res?;
    let settings = layers.first().map(|l| l.settings.clone()).ok_or("no layers")?;
    preview_of(path, &base, &settings, &img, if interactive { DRAG_JPEG_QUALITY } else { PREVIEW_JPEG_QUALITY })
}

/// Zoomed-in detail: the part of the photo on screen (`rect`: left, top,
/// right, bottom as fractions of the photo as shown), rendered from the
/// full-resolution photo with these settings, `width` x `height` pixels at
/// most. The first time for a photo, its full-resolution develop comes first
/// (about 1 s at 24 MP, 5 s at 100 MP).
#[tauri::command]
pub async fn render_detail(
    app: tauri::AppHandle,
    cache: tauri::State<'_, SceneCache>,
    full: tauri::State<'_, crate::zoom::FullScene>,
    measured: tauri::State<'_, crate::zoom::MeasuredCache>,
    path: String,
    settings: crate::pipeline::RenderSettings,
    rect: [f32; 4],
    width: u32,
    height: u32,
    interactive: Option<bool>,
) -> Result<String, String> {
    let preview = cache.get_or_develop(&path)?;
    load_known_depth(&preview, &path);
    // The whole photo's measures with these settings: from its preview render,
    // or measured now. While a slider moves (`interactive`), the photo's newest
    // measures stand in, so nothing waits on a whole-photo render.
    let key = crate::zoom::settings_key(&path, &settings);
    // ...as long as they hold what these settings need (Clarity, Dehaze or a
    // tone slider just moved off zero: measured once, then reused).
    let quick = if interactive.unwrap_or(false) { measured.latest_for(&path).filter(|m| m.covers(&settings)) } else { None };
    let m = match measured.get(&key).or(quick) {
        Some(m) => m,
        None => {
            let slot = Arc::new(std::sync::Mutex::new(None));
            let measuring = crate::pipeline::RenderSettings { measure_into: Some(slot.clone()), ..settings.clone() };
            let _ = on_screen(|| render_image(&preview, &measuring));
            let m = slot.lock().unwrap().take().unwrap_or_default();
            measured.put(key, m)
        }
    };
    let full_scene = full.get_or_develop(&path)?;
    let (img, wanted) = crate::zoom::render_part(&full_scene, &preview, m.clone(), &settings, rect, width, height)?;
    // Relight, Mist or Bokeh on and their full-size change not made for these settings: made in the
    // background once the settings have settled (not mid-drag); `creative-full` asks for the view again.
    if let (Some(key), false) = (wanted, interactive.unwrap_or(false)) {
        let p = path.clone();
        crate::zoom::make_full_creative_later(full_scene.clone(), preview.clone(), m, settings.clone(), key, move || {
            use tauri::Emitter;
            let _ = app.emit("creative-full", serde_json::json!({ "path": p }));
        });
    }
    // While a slider moves, a lighter JPEG (it is replaced as soon as it stops); on all cores.
    let quality = if interactive.unwrap_or(false) { 80 } else { 92 };
    let jpeg = crate::jpeg::encode(img.as_raw(), img.width(), img.height(), quality)?;
    use base64::Engine;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)))
}

/// Full-resolution layers of astro's layered TIFF for zoomed-in detail (each layer's own; Edit's
/// `FullScene` holds one picture, so the layers keep their own two here and never push the open photo
/// out). Only the latest file's layers are kept.
static LAYER_FULL: Mutex<Vec<(String, Arc<crate::develop::Scene>)>> = Mutex::new(Vec::new());

fn layer_full_scene(layer_path: &str) -> Result<Arc<crate::develop::Scene>, String> {
    if let Some((_, s)) = LAYER_FULL.lock().unwrap().iter().find(|(p, _)| p == layer_path) {
        return Ok(s.clone());
    }
    let file = crate::layertiff::split_layer_path(layer_path).map(|(f, _)| f.to_string()).unwrap_or_default();
    // Another file's layers go first (each is the whole picture at full size).
    LAYER_FULL.lock().unwrap().retain(|(p, _)| crate::layertiff::split_layer_path(p).is_some_and(|(f, _)| f == file));
    let scene = Arc::new(crate::develop::develop_scene_export(Path::new(layer_path), 1 << 20)?);
    let mut kept = LAYER_FULL.lock().unwrap();
    kept.push((layer_path.to_string(), scene.clone()));
    if kept.len() > 4 {
        kept.remove(0);
    }
    Ok(scene)
}

/// The part of a layered TIFF on screen at full resolution (as `zoom::render_part` makes it for a photo):
/// each layer shown cut from its full-size picture with Edit's usual margin, rendered with its own
/// edit, and put together by its blend (the Stars screened over the Nebula), hidden ones left out.
/// `preview` and `full` give each layer's preview-size and full-size picture; `measured` its whole-picture
/// measures for those settings.
pub fn render_layered_part(
    path: &str,
    layers: &[LayerRender],
    rect: [f32; 4],
    width: u32,
    height: u32,
    preview: impl Fn(&str) -> Result<Arc<crate::develop::Scene>, String>,
    full: impl Fn(&str) -> Result<Arc<crate::develop::Scene>, String>,
    measured: impl Fn(&str, &Arc<crate::develop::Scene>, &crate::pipeline::RenderSettings) -> Arc<crate::pipeline::Measured>,
) -> Result<image::RgbImage, String> {
    let (layers, top) = crate::layertiff::split_adjust(layers);
    // The Both entry on top: its part of its own full-size picture (the layers below each rendered
    // whole at full size, put together once and kept), as `zoom::render_part` makes it for a photo.
    if let Some(top) = top {
        let small = both_scene(path, layers, top, true, &preview)?;
        let key = crate::layertiff::layer_path(path, &top.name);
        let big = crate::layertiff::both_full(&key, || {
            let flat: Vec<LayerRender> = layers.iter().map(|l| LayerRender { settings: crate::layertiff::without_geometry(&l.settings), ..l.clone() }).collect();
            let (acc, base) = put_together(path, &flat, true, &full)?;
            let acc = acc.unwrap_or_else(|| image::Rgb32FImage::new(base.image.width as u32, base.image.height as u32));
            Ok(crate::imagefile::rendered_picture_scene(&acc, base.image.source_long))
        })?;
        let m = measured(&key, &small, &top.settings);
        let (img, _) = crate::zoom::render_part(&big, &small, m, &top.settings, rect, width, height)?;
        return Ok(img);
    }
    let mut acc: Option<image::Rgb32FImage> = None;
    for l in layers.iter().filter(|l| l.visible) {
        let lp = crate::layertiff::layer_path(path, &l.name);
        let small = preview(&lp)?;
        let m = measured(&lp, &small, &l.settings);
        let big = full(&lp)?;
        let (img, _) = crate::zoom::render_part(&big, &small, m, &l.settings, rect, width, height)?;
        let img = image::DynamicImage::ImageRgb8(img).to_rgb32f();
        match acc.as_mut() {
            Some(a) if a.dimensions() == img.dimensions() => crate::layertiff::composite(a, &img, &l.blend),
            Some(_) => return Err("the layers' parts came out at different sizes".into()),
            None => {
                let mut a = image::Rgb32FImage::new(img.width(), img.height());
                crate::layertiff::composite(&mut a, &img, &l.blend);
                acc = Some(a);
            }
        }
    }
    Ok(match acc {
        Some(a) => image::DynamicImage::ImageRgb32F(a).to_rgb8(),
        None => image::RgbImage::new(width.max(1), height.max(1)),
    })
}

/// Zoomed-in detail of astro's layered TIFF (TIF layers): as `render_detail`, each layer with its own
/// edit, put together. Photography's `render_detail` is untouched.
#[tauri::command]
pub async fn render_layers_detail(
    cache: tauri::State<'_, SceneCache>,
    measured: tauri::State<'_, crate::zoom::MeasuredCache>,
    path: String,
    layers: Vec<LayerRender>,
    rect: [f32; 4],
    width: u32,
    height: u32,
    interactive: Option<bool>,
) -> Result<String, String> {
    let interactive = interactive.unwrap_or(false);
    let measure = |lp: &str, small: &Arc<crate::develop::Scene>, settings: &crate::pipeline::RenderSettings| {
        // As render_detail: the measures from the layer's whole-picture render with these settings,
        // the newest ones while a slider moves, or measured now.
        let key = crate::zoom::settings_key(lp, settings);
        let quick = if interactive { measured.latest_for(lp).filter(|m| m.covers(settings)) } else { None };
        match measured.get(&key).or(quick) {
            Some(m) => m,
            None => {
                let slot = Arc::new(std::sync::Mutex::new(None));
                let measuring = crate::pipeline::RenderSettings { measure_into: Some(slot.clone()), ..settings.clone() };
                let _ = on_screen(|| render_image(small, &measuring));
                let m = slot.lock().unwrap().take().unwrap_or_default();
                measured.put(key, m)
            }
        }
    };
    let img = render_layered_part(&path, &layers, rect, width, height, |lp| cache.get_or_develop(lp), layer_full_scene, measure)?;
    let quality = if interactive { 80 } else { 92 };
    let jpeg = crate::jpeg::encode(img.as_raw(), img.width(), img.height(), quality)?;
    use base64::Engine;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)))
}

/// The photo as graded in Edit, full size and 16-bit, for RapidRetouch
/// (`handoff`): the TIFF's path. Rendered again only when `key` (the
/// grade) has changed since the last time.
#[tauri::command]
pub async fn render_handoff(path: String, settings: crate::pipeline::RenderSettings, key: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || crate::handoff::render(Path::new(&path), &settings, &key))
        .await
        .map_err(|e| e.to_string())?
        .map(|p| p.to_string_lossy().replace('\\', "/"))
}

/// The installed Auto Style styles: name, file, and what they learned from.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleInfo {
    name: String,
    path: String,
    /// Edited photos and shoots (folders) it learned from; 0 for a style made
    /// before these were kept (it can't be added to).
    photos: usize,
    shoots: usize,
}

/// The app's own styles folder (Train Style saves there).
/// The profiles the user has added, by name.
#[tauri::command]
pub fn user_profiles() -> Vec<crate::userprofiles::UserProfile> {
    crate::userprofiles::list()
}

/// Adds the chosen .dcp / .xmp files (copied into RapidOne's profiles
/// folder): the names added and a message for each file that isn't a profile.
#[tauri::command]
pub fn add_user_profiles(paths: Vec<String>) -> (Vec<String>, Vec<String>) {
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    crate::userprofiles::add(&files)
}

/// Takes an added profile (every camera's file of that name) out again.
#[tauri::command]
pub fn remove_user_profile(name: String) -> Result<usize, String> {
    crate::userprofiles::remove(&name)
}

fn styles_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("styles");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

fn style_info(path: &Path, style: &crate::autostyle::Style) -> StyleInfo {
    StyleInfo { name: style.name.clone(), path: path.to_string_lossy().replace('\\', "/"), photos: style.samples.len(), shoots: style.shoots() }
}

/// A style, loaded once and kept while its file is unchanged (Apply Style to
/// all photos asks for it once per photo).
fn cached_style(path: &Path) -> Result<Arc<crate::autostyle::Style>, String> {
    type Entry = (PathBuf, Option<std::time::SystemTime>, Arc<crate::autostyle::Style>);
    static CACHE: Mutex<Option<Entry>> = Mutex::new(None);
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, m, s)) = cache.as_ref() {
        if p == path && *m == modified {
            return Ok(s.clone());
        }
    }
    let style = Arc::new(crate::autostyle::load(path)?);
    *cache = Some((path.to_path_buf(), modified, style.clone()));
    Ok(style)
}

#[tauri::command]
pub fn auto_style_list(app: tauri::AppHandle) -> Vec<StyleInfo> {
    let extra: Vec<PathBuf> = styles_dir(&app).into_iter().collect();
    crate::autostyle::styles(&extra)
        .into_iter()
        .filter_map(|p| cached_style(&p).ok().map(|s| style_info(&p, &s)))
        .collect()
}

/// Copies a learned style's file into `folder` (a backup, or to move it to another computer);
/// returns the copy's path. The file keeps its training photos' measurements and file paths.
#[tauri::command]
pub fn auto_style_export(style: String, folder: String) -> Result<String, String> {
    let src = Path::new(&style);
    let name = src.file_name().ok_or_else(|| format!("{style}: not a style file"))?;
    let dest = Path::new(&folder).join(name);
    // Copying a file onto itself would empty it.
    if std::fs::canonicalize(&folder).ok() == src.parent().and_then(|d| std::fs::canonicalize(d).ok()) {
        return Err("That's the folder the style is already in.".to_string());
    }
    std::fs::copy(src, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(dest.to_string_lossy().replace('\\', "/"))
}

/// Imports learned style files (`.json`, as Export makes them) into the app's styles folder.
/// One whose name is already taken comes in as "Name (imported)", so no style is replaced.
/// Returns the styles brought in, and the files that weren't styles.
#[tauri::command]
pub fn auto_style_import(app: tauri::AppHandle, files: Vec<String>) -> Result<(Vec<StyleInfo>, Vec<String>), String> {
    let dir = styles_dir(&app)?;
    let mut added = Vec::new();
    let mut failed = Vec::new();
    for file in files {
        let mut style = match crate::autostyle::load(Path::new(&file)) {
            Ok(s) => s,
            Err(_) => {
                failed.push(file.replace('\\', "/").rsplit('/').next().unwrap_or(file.as_str()).to_string());
                continue;
            }
        };
        let extra = vec![dir.clone()];
        let taken = |n: &str| {
            let f = crate::autostyle::file_name(n);
            crate::autostyle::styles(&extra).iter().any(|p| p.file_name().is_some_and(|x| x.to_string_lossy() == f))
        };
        let base = if style.name.trim().is_empty() { "Imported style".to_string() } else { style.name.trim().to_string() };
        let mut name = base.clone();
        let mut n = 1;
        while taken(&name) {
            name = if n == 1 { format!("{base} (imported)") } else { format!("{base} (imported {n})") };
            n += 1;
        }
        style.name = name;
        let path = dir.join(crate::autostyle::file_name(&style.name));
        crate::autostyle::save(&style, &path)?;
        added.push(style_info(&path, &style));
    }
    Ok((added, failed))
}

/// A style's look (every setting its edits share): from an .xmp, in RapidOne's preset terms, or a
/// RapidOne edit (`.rpd` form) the app turns into the same; both None for a style without one.
#[derive(serde::Serialize)]
pub struct StyleLook {
    lightroom: Option<crate::preset::LightroomSettings>,
    rapidone: Option<serde_json::Value>,
}

#[tauri::command]
pub fn auto_style_look(style: String) -> Result<StyleLook, String> {
    let s = cached_style(Path::new(&style))?;
    // The profile falls back to its Shinobi equivalent when the Adobe
    // profiles aren't installed, as for any preset (`applyLightroom`).
    Ok(StyleLook { lightroom: (!s.look_xmp.is_empty()).then(|| crate::preset::parse(&s.look_xmp)), rapidone: s.look_rpd.clone() })
}

/// Auto Style for one photo: its white balance and exposure as the style
/// would set them.
/// A photo's ISO and aperture (f-number), for the Curves panel's corner. From the RAW's metadata
/// (as Auto Style reads it), else the file's EXIF (a JPEG or TIFF); either can be missing.
#[derive(serde::Serialize)]
pub struct ShotDetails {
    pub iso: Option<u32>,
    pub aperture: Option<f32>,
}

#[tauri::command]
pub async fn shot_details(path: String) -> ShotDetails {
    tauri::async_runtime::spawn_blocking(move || shot_details_of(Path::new(&path)))
        .await
        .unwrap_or(ShotDetails { iso: None, aperture: None })
}

/// `shot_details` for a photo, read now.
fn shot_details_of(photo: &Path) -> ShotDetails {
    let rat = |r: rawler::formats::tiff::Rational| (r.d > 0).then(|| r.n as f32 / r.d as f32);
    let from_raw = rawler::rawsource::RawSource::new(photo).ok().and_then(|src| {
        let dec = rawler::get_decoder(&src).ok()?;
        let e = dec.raw_metadata(&src, &rawler::decoders::RawDecodeParams::default()).ok()?.exif;
        Some(ShotDetails {
            iso: e.iso_speed_ratings.map(u32::from).or(e.iso_speed).or(e.recommended_exposure_index),
            aperture: e.fnumber.and_then(rat),
        })
    });
    from_raw.filter(|d| d.iso.is_some() || d.aperture.is_some()).unwrap_or_else(|| {
        let exif = std::fs::File::open(photo).ok().and_then(|f| exif::Reader::new().read_from_container(&mut std::io::BufReader::new(f)).ok());
        let field = |tag| exif.as_ref().and_then(|e| e.get_field(tag, exif::In::PRIMARY)).map(|f| f.value.clone());
        ShotDetails {
            iso: field(exif::Tag::PhotographicSensitivity).and_then(|v| v.get_uint(0)),
            aperture: match field(exif::Tag::FNumber) {
                Some(exif::Value::Rational(r)) => r.first().map(|r| r.to_f32()),
                _ => None,
            },
        }
    })
}

/// The computer's core count, for sizing work done several photos at once (the webview's own
/// figure can be capped, as WebKit does against fingerprinting).
#[tauri::command]
pub fn core_count() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}

#[tauri::command]
pub async fn auto_style_photo(style: String, path: String) -> Result<crate::autostyle::Prediction, String> {
    // At background priority: the photo on screen renders first while a style goes through a folder.
    tauri::async_runtime::spawn_blocking(move || background_pool().install(|| cached_style(Path::new(&style))?.predict(Path::new(&path))))
        .await
        .map_err(|e| e.to_string())?
}

/// Train Style's progress: `stage` "reading" (photos measured) or
/// "training" (passes), `done` of `total`.
#[derive(serde::Serialize, Clone)]
struct StyleProgress<'a> {
    stage: &'a str,
    done: usize,
    total: usize,
}

/// Train Style: a new style called `name` from folders of edited RAWs, or,
/// with `style` (Increase training), those folders added to that style and
/// it retrained on everything. Emits `style-progress`.
#[tauri::command]
pub async fn auto_style_train(app: tauri::AppHandle, name: String, folders: Vec<String>, style: Option<String>) -> Result<StyleInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (path, base) = match &style {
            Some(p) => {
                let base = crate::autostyle::load(Path::new(p))?;
                if base.samples.is_empty() {
                    return Err("This style was made before styles kept their training photos, so it can't be added to. Train a new style from all its folders instead.".to_string());
                }
                (PathBuf::from(p), Some(base))
            }
            None => {
                if name.trim().is_empty() {
                    return Err("Give the style a name first.".to_string());
                }
                let file = crate::autostyle::file_name(&name);
                let extra: Vec<PathBuf> = styles_dir(&app).into_iter().collect();
                if crate::autostyle::styles(&extra).iter().any(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == file)) {
                    return Err(format!("There's already a style called \"{}\". Pick another name, or use Increase training on it.", name.trim()));
                }
                (styles_dir(&app)?.join(file), None)
            }
        };
        let name = base.as_ref().map_or(name.clone(), |b| b.name.clone());
        // Progress at most every 1% so the frontend isn't flooded.
        let last = Mutex::new((String::new(), usize::MAX));
        let progress = |stage: &str, done: usize, total: usize| {
            let step = (done * 100) / total.max(1);
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if l.0 != stage || l.1 != step {
                *l = (stage.to_string(), step);
                let _ = app.emit("style-progress", StyleProgress { stage, done, total });
            }
        };
        // On the background threads, at the priority the previews made ahead are built at (Linux's
        // idle class): training's reading (a RAW decode each, on every core) at normal priority left
        // those previews no processor until it finished, so the grid looked stuck (Chris, 12 Nov).
        // They now share, and a slider moved meanwhile still gets the cores first.
        let trained = background_pool().install(|| crate::autostyle::train(&name, &folders, base, &progress))?;
        crate::autostyle::save(&trained, &path)?;
        Ok(style_info(&path, &trained))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A photo's last engine picture from the folder's cache, with the settings
/// key it was rendered with; None if it has none.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedPreview {
    key: String,
    preview: DevelopedPreview,
}

/// Photos whose edits were reset (many at once): each one's thumbnail back to the camera's picture
/// (from the shared scan cache, no render), and its out-of-date edited picture dropped from the
/// folder's cache so a reopen doesn't bring the old look back. [path, thumbnail] for each it could do.
#[tauri::command]
pub async fn camera_thumbs(paths: Vec<String>) -> Vec<(String, String)> {
    tauri::async_runtime::spawn_blocking(move || {
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(2).max(1);
        let out = Mutex::new(Vec::with_capacity(paths.len()));
        std::thread::scope(|s| {
            for chunk in paths.chunks(paths.len().div_ceil(threads).max(1)) {
                let out = &out;
                s.spawn(move || {
                    tauri_plugin_rapidculling::priority::background();
                    for p in chunk {
                        let photo = Path::new(p);
                        crate::diskcache::forget_preview(photo);
                        let Some(kept) = tauri_plugin_rapidculling::cache::load(photo) else { continue };
                        let Ok(img) = image::load_from_memory(&kept.jpeg) else { continue };
                        if let Ok((thumb, _, _)) = preview::make_thumb_base64(&img, 1, FILMSTRIP_THUMB_MAX_DIM) {
                            out.lock().unwrap().push((p.clone(), thumb));
                        }
                    }
                });
            }
        });
        out.into_inner().unwrap()
    })
    .await
    .unwrap_or_default()
}

/// The settings key of the photo's kept picture and the as-shot white balance it read (no picture):
/// whether it's still current, for many photos at once.
#[tauri::command]
pub fn cached_preview_key(path: String) -> Option<(String, Option<f32>, Option<f32>)> {
    crate::diskcache::preview_key(Path::new(&path))
}

#[tauri::command]
pub fn cached_preview(path: String) -> Option<CachedPreview> {
    crate::diskcache::load_preview(Path::new(&path)).map(|(key, preview)| CachedPreview { key, preview: DevelopedPreview { path, ..preview } })
}


/// A Lightroom preset (`.xmp`), in RapidOne's terms (`preset::LightroomSettings`).
#[tauri::command]
pub fn read_lightroom_preset(path: String) -> Result<crate::preset::LightroomSettings, String> {
    let xmp = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let settings = crate::preset::parse(&xmp);
    if settings.is_empty() {
        return Err("No develop settings in this file.".into());
    }
    Ok(settings)
}

/// A photo's own Lightroom edit, from its XMP sidecar; None if it has none, or RapidOne's edit is
/// the one to use (`sidecar::lightroom_applies`).
#[tauri::command]
pub fn read_lightroom_edit(path: String) -> Option<crate::preset::LightroomSettings> {
    let photo = std::path::Path::new(&path);
    if !crate::sidecar::lightroom_applies(photo) {
        return None;
    }
    let mut settings = crate::preset::for_photo(photo)?;
    // Noise from the XMP is off at low ISO (`noise_for_iso`); the ISO is read only when it matters.
    if settings.sliders.get("noise").is_some_and(|&n| n > 0.0) {
        settings.noise_for_iso(shot_details_of(photo).iso);
    }
    Some(settings)
}

/// The parametric (region) curve as the engine applies it, sampled for the
/// Curves panel to draw: amounts [Shadows, Darks, Lights, Highlights] and
/// splits (0..100).
#[tauri::command]
pub fn parametric_curve_points(amounts: [f32; 4], splits: [f32; 3]) -> Vec<f32> {
    crate::tools::parametric_points(amounts, splits, 97)
}

/// Whether object removal is set up on this computer.
#[tauri::command]
pub fn removal_available() -> bool {
    let (large, medium, lite) = crate::removal::installed();
    large || medium || lite
}

/// The removers installed and which is in use, for the Remove bar's switch.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovalModes {
    pub large: bool,
    pub medium: bool,
    pub lite: bool,
    pub mode: crate::removal::Mode,
    /// GPU (Smarter) is on the graphics card: the Remove bar offers "GPU OFF".
    pub gpu_loaded: bool,
}

/// The Render setting (Auto / GPU / CPU), the GPU found and why a render last stayed on the CPU.
#[tauri::command]
pub fn render_status() -> crate::gpu::Status {
    crate::gpu::status()
}

/// Sets the Render setting; it applies from the next render. `starting`: the page's saved setting, sent
/// as it loads, not a choice made just now. Choosing GPU also tries a graphics API again that was left
/// alone for crashing (gpu/check.rs).
#[tauri::command]
pub fn set_render_mode(mode: crate::gpu::RenderMode, starting: Option<bool>) -> crate::gpu::Status {
    let starting = starting == Some(true);
    crate::gpu::check::keep_mode(mode);
    if starting && crate::gpu::check::launched_as(mode) {
        return crate::gpu::status();
    }
    if !starting && mode == crate::gpu::RenderMode::Gpu && crate::gpu::check::retry() {
        // Started afresh with whatever works now.
        crate::gpu::release(true);
        crate::deblur::gpu_reset();
        crate::gpu::note_retry();
    }
    crate::gpu::set_mode(mode);
    if mode != crate::gpu::RenderMode::Cpu {
        crate::gpu::warm_up();
    }
    crate::gpu::status()
}

#[tauri::command]
pub fn removal_modes() -> RemovalModes {
    let (large, medium, lite) = crate::removal::installed();
    RemovalModes { large, medium, lite, mode: crate::removal::mode(), gpu_loaded: crate::gpumax::loaded() }
}

/// Switching to Retouch: GPU (Smarter) Remove is unloaded, so its memory goes to Retouch (Chris,
/// 27 Nov). The Remove mode stays as chosen, so the next removal in Edit loads it again. Waits off
/// the main thread, as a fill under way holds the model until it's done.
#[tauri::command]
pub async fn free_remove_gpu() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(crate::gpumax::unload).await.map_err(|e| e.to_string())
}

/// Try anyway, after GPU (Smarter) said the graphics card hadn't room: the next removal skips the check.
#[tauri::command]
pub fn gpu_remove_try_anyway() {
    crate::gpumax::try_anyway_once();
}

/// The Remove bar's Large / Medium / Lite switch.
/// Off the main thread: leaving GPU unloads GPU (Smarter), which waits for a fill under way to finish
/// (it holds the model); on the main thread that froze the window until then (22 Dec).
#[tauri::command]
pub async fn set_removal_mode(mode: crate::removal::Mode) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::removal::set_mode(mode)).await.map_err(|e| e.to_string())
}

/// Removes what's in `area` (fractions of the upright, uncropped photo:
/// left, top, right, bottom) from the photo; `what` optionally names it, and
/// `outline` (from `find_objects`) gives its exact shape. Returns the
/// removal to add to the photo's edit.
#[tauri::command]
pub async fn remove_object(path: String, area: [f32; 4], what: String, outline: Option<String>, seed: Option<u32>) -> Result<crate::removal::Removal, String> {
    let seed = seed.unwrap_or(0);
    tauri::async_runtime::spawn_blocking(move || crate::removal::create(Path::new(&path), area, &what, outline.as_deref().map(Path::new), seed))
        .await
        .map_err(|e| e.to_string())?
}

/// Brush: removes the painted shape (`painted`: a white-on-black PNG data
/// URL or base64, covering the whole uncropped photo).
#[tauri::command]
pub async fn remove_painted(path: String, painted: String, what: String, seed: Option<u32>) -> Result<crate::removal::Removal, String> {
    let seed = seed.unwrap_or(0);
    use base64::Engine;
    let b64 = painted.split_once(',').map_or(painted.as_str(), |(_, b)| b).to_string();
    let png = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || crate::removal::remove_painted(Path::new(&path), &png, &what, seed))
        .await
        .map_err(|e| e.to_string())?
}

/// Loads the noise model (and picks the fastest graphics card) in the
/// background, so the first photo with Noise on doesn't wait for it. Called
/// when Edit opens; returns at once.
#[tauri::command]
pub fn warm_denoise() {
    std::thread::spawn(|| {
        let _ = crate::denoise::available();
    });
}

/// Loads Lite's models in the background (Edit opened), so the first Remove
/// doesn't wait for them. Only Lite: Klein loads with the Remove tool and
/// leaves the GPU when it closes.
#[tauri::command]
pub fn warm_lite() {
    std::thread::spawn(|| {
        if crate::removal::lite() {
            crate::lite::warm();
        }
    });
}

/// Whether objects can be found by words (SAM 3 is set up).
#[tauri::command]
pub fn can_find_objects() -> bool {
    crate::removal::can_find()
}

/// The Remove tool opened or closed: its models load with it and leave the
/// GPU a little after it closes (`klein::hold`).
#[tauri::command]
pub fn removal_hold(open: bool) {
    crate::klein::hold(open);
    if crate::removal::rorem_enabled() {
        crate::rorem::hold(open, crate::removal::mode() == crate::removal::Mode::Medium);
    }
}

/// The Creative panels opened (true) or closed (false): the depth models leave the graphics card 20 s
/// after they close (`depthhold`).
#[tauri::command]
pub fn creative_hold(open: bool) {
    crate::depthhold::hold(open);
}

/// GPU (Smarter)'s model download progress, in bytes; `checking` while a finished file's
/// checksum is worked out.
#[derive(serde::Serialize, Clone)]
pub struct RemoverDownload {
    pub done: u64,
    pub total: u64,
    pub checking: bool,
}

/// Downloads GPU (Smarter)'s model (Klein, ~4.35 GB; `remover_download.rs`) into the app's own
/// models folder, sending "gpu-remover-download" progress events. Err("cancelled") if stopped.
#[tauri::command]
pub async fn download_gpu_remover(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::remover_download::download(crate::remover_download::current(), |done, total, phase| {
            let checking = phase == crate::remover_download::Phase::Checking;
            let _ = app.emit("gpu-remover-download", RemoverDownload { done, total, checking });
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stops GPU (Smarter)'s model download (it carries on from there next time).
#[tauri::command]
pub fn cancel_gpu_remover_download() {
    crate::remover_download::cancel();
}

/// Remove opened on this photo: SAM 3 analyses it in the background.
#[tauri::command]
pub async fn prepare_find(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::removal::prepare(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

/// SAM 3: every object in the photo matching `words`, or (with `area`, no
/// words) the object in that box, with outlines to show.
#[tauri::command]
pub async fn find_objects(path: String, words: String, area: Option<[f32; 4]>) -> Result<Vec<crate::removal::Outline>, String> {
    tauri::async_runtime::spawn_blocking(move || crate::removal::find(Path::new(&path), &words, area))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod trash_tests {
    use super::*;

    #[test]
    fn a_trashed_photo_moves_with_its_xmp_and_rpd_and_a_second_one_of_the_same_name_is_numbered() {
        let dir = std::env::temp_dir().join(format!("rapidone-trash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sidecars")).unwrap();
        let photo = dir.join("IMG_1.NEF");
        for _ in 0..2 {
            std::fs::write(&photo, b"raw").unwrap();
            std::fs::write(dir.join("IMG_1.xmp"), b"xmp").unwrap();
            std::fs::write(dir.join("sidecars").join("IMG_1.NEF.rpd"), b"rpd").unwrap();
            trash_one(&photo).unwrap();
            assert!(!photo.exists() && !dir.join("IMG_1.xmp").exists() && !dir.join("sidecars").join("IMG_1.NEF.rpd").exists());
        }
        let t = trash_folder(&dir);
        for f in ["IMG_1.NEF", "IMG_1.xmp", "IMG_1.NEF.rpd", "IMG_1 (2).NEF", "IMG_1 (2).xmp", "IMG_1 (2).NEF.rpd"] {
            assert!(t.join(f).is_file(), "{f} in the trash");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn undo_puts_a_photo_back_with_its_xmp_and_rpd() {
        let dir = std::env::temp_dir().join(format!("rapidone-restore-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sidecars")).unwrap();
        let photo = dir.join("IMG_2.RW2");
        // One of the same name in the trash already, so this one goes in as "IMG_2 (2)".
        std::fs::create_dir_all(trash_folder(&dir)).unwrap();
        std::fs::write(trash_folder(&dir).join("IMG_2.RW2"), b"older").unwrap();
        std::fs::write(&photo, b"raw").unwrap();
        std::fs::write(dir.join("IMG_2.xmp"), b"xmp").unwrap();
        std::fs::write(dir.join("sidecars").join("IMG_2.RW2.rpd"), b"rpd").unwrap();
        let trashed = trash_one(&photo).unwrap();
        assert!(trashed.ends_with("IMG_2 (2).RW2") && !photo.exists());
        let item = Trashed { path: photo.to_string_lossy().to_string(), trashed: trashed.to_string_lossy().to_string() };
        let back = tauri::async_runtime::block_on(restore_photos(vec![item])).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(std::fs::read(&photo).unwrap(), b"raw");
        assert_eq!(std::fs::read(dir.join("IMG_2.xmp")).unwrap(), b"xmp");
        assert_eq!(std::fs::read(dir.join("sidecars").join("IMG_2.RW2.rpd")).unwrap(), b"rpd");
        // The other one of that name stays in the trash.
        assert_eq!(std::fs::read(trash_folder(&dir).join("IMG_2.RW2")).unwrap(), b"older");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod scan_memory {
    /// Edit's folder read on RAPIDONE_SCAN_FOLDER with RAPIDONE_SCAN_THREADS threads (no cache: the
    /// folder's cull-cache is removed first), then a pause so its memory can be watched from outside:
    /// cargo test --release --lib scan_memory -- --ignored --nocapture
    #[test]
    #[ignore]
    fn read_folder() {
        let Ok(folder) = std::env::var("RAPIDONE_SCAN_FOLDER") else { return };
        let threads: usize = std::env::var("RAPIDONE_SCAN_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
        let _ = std::fs::remove_dir_all(std::path::Path::new(&folder).join("sidecars"));
        let found = crate::library::find_photos(std::path::Path::new(&folder)).unwrap();
        let t = std::time::Instant::now();
        std::thread::scope(|s| {
            for chunk in found.chunks(found.len().div_ceil(threads).max(1)) {
                s.spawn(move || {
                    for p in chunk {
                        let _ = super::process_photo(&p.raw_path, p.jpeg_path.as_deref());
                    }
                });
            }
        });
        tauri_plugin_rapidculling::cache::flush();
        println!("SCAN {} photos, {threads} threads: {:.2} s", found.len(), t.elapsed().as_secs_f32());
        std::thread::sleep(std::time::Duration::from_secs(6));
        println!("DONE");
    }
}

/// Scene light at (x, y) in pixels (bilinear, clamped to the picture).
pub(crate) fn bilinear(px: &[[f32; 3]], w: usize, h: usize, x: f32, y: f32) -> [f32; 3] {
    let (x, y) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    std::array::from_fn(|c| {
        let top = px[y0 * w + x0][c] + (px[y0 * w + x1][c] - px[y0 * w + x0][c]) * fx;
        let bottom = px[y1 * w + x0][c] + (px[y1 * w + x1][c] - px[y1 * w + x0][c]) * fx;
        top + (bottom - top) * fy
    })
}

#[cfg(test)]
mod update_tests {
    use super::version_is_newer as newer;

    fn is(latest: &str, current: &str) -> bool {
        newer(latest.into(), current.into())
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is("v1.2.0", "1.1.0"));
        assert!(is("v1.10.0", "1.9.9"));
        assert!(is("2.0", "1.9.9"));
        assert!(!is("v1.1.0", "1.1.0"));
        assert!(!is("v1.1", "1.1.0"));
        assert!(!is("v1.0.9", "1.1.0"));
        assert!(!is("v1.2.0-rc1", "1.1.0"));
        assert!(!is("nonsense", "1.1.0"));
    }
}

#[cfg(test)]
mod object_prompt_tests {
    use super::object_prompt;
    use crate::gradient::Stroke;

    fn stroke(points: Vec<[f32; 2]>, size: f32) -> Stroke {
        Stroke { points, size, feather: 0.0, erase: false }
    }

    /// A ring painted round something: its box, and no points on the object (the middle is bare).
    #[test]
    fn a_ring_round_an_object_is_a_box_alone() {
        let ring: Vec<[f32; 2]> = (0..=64).map(|k| { let a = k as f32 / 64.0 * std::f32::consts::TAU; [0.5 + 0.2 * a.cos(), 0.5 + 0.3 * a.sin()] }).collect();
        let (bbox, points) = object_prompt(&[stroke(ring, 0.01)], 2000.0, 1333.0).unwrap();
        assert!(points.is_empty());
        // About 0.29..0.71 across and 0.19..0.81 down, a little bigger.
        assert!(bbox[0] < 0.3 * 2000.0 && bbox[0] > 0.25 * 2000.0, "{bbox:?}");
        assert!(bbox[2] > 0.7 * 2000.0 && bbox[2] < 0.75 * 2000.0, "{bbox:?}");
        assert!(bbox[1] < 0.2 * 1333.0 && bbox[3] > 0.8 * 1333.0, "{bbox:?}");
    }

    /// A thick stroke over something: its box, and points along it.
    #[test]
    fn paint_over_an_object_gives_points_on_it() {
        let over = vec![[0.4, 0.5], [0.45, 0.52], [0.5, 0.5], [0.55, 0.48], [0.6, 0.5]];
        let (bbox, points) = object_prompt(&[stroke(over, 0.04)], 2000.0, 1333.0).unwrap();
        assert!(!points.is_empty() && points.len() <= 5);
        for p in &points {
            assert!(p[0] >= bbox[0] && p[0] <= bbox[2] && p[1] >= bbox[1] && p[1] <= bbox[3]);
        }
        // Nothing painted: nothing to find.
        assert!(object_prompt(&[], 2000.0, 1333.0).is_none());
    }
}

/// Upscale's model: whether it's here, and how much a download would be (`upscale.rs`).
#[derive(serde::Serialize)]
pub struct UpscalerStatus {
    pub installed: bool,
    pub download_bytes: u64,
}

#[tauri::command]
pub fn upscaler_status() -> UpscalerStatus {
    UpscalerStatus { installed: crate::upscale::available(), download_bytes: crate::upscale::MODEL.total_bytes() }
}

/// Downloads Upscale's model (RealPLKSR, ~30 MB) into the app's own models folder, sending
/// "upscaler-download" progress events (as GPU (Smarter)'s). Err("cancelled") if stopped.
#[tauri::command]
pub async fn download_upscaler(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::remover_download::download(&crate::upscale::MODEL, |done, total, phase| {
            let checking = phase == crate::remover_download::Phase::Checking;
            let _ = app.emit("upscaler-download", RemoverDownload { done, total, checking });
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize, Clone)]
struct UpscaleProgress {
    path: String,
    progress: f32,
    what: String,
}

/// Upscales one photo (its original, before edits) by `factor` ("1.5" or "2") into a new file
/// beside it (`upscale::output_path`; `taken`: paths the library already has), copies its `.rpd`
/// (edit, stars, pick, label) to the new file's, and returns what was made. Sends
/// "upscale-progress" events. Err("cancelled") if stopped (the half-made file is deleted).
#[tauri::command]
pub async fn upscale_photo(app: tauri::AppHandle, path: String, factor: crate::upscale::Factor, taken: Vec<String>) -> Result<crate::upscale::Made, String> {
    tauri::async_runtime::spawn_blocking(move || {
        // One layer of astro's layered TIFF (its layer path): the whole file is upscaled, every layer.
        let photo = PathBuf::from(crate::layertiff::split_layer_path(&path).map_or(path.as_str(), |(file, _)| file));
        let taken: std::collections::HashSet<String> = taken.iter().map(|p| p.replace('\\', "/").to_lowercase()).collect();
        let out = crate::upscale::output_path(&photo, factor, &|p: &Path| taken.contains(&p.to_string_lossy().replace('\\', "/").to_lowercase()));
        let made = crate::upscale::upscale(&photo, factor, &out, &|progress, what| {
            let _ = app.emit("upscale-progress", UpscaleProgress { path: path.clone(), progress, what: what.to_string() });
        })?;
        if let Err(e) = crate::upscale::carry_edit(&photo, &out) {
            eprintln!("[upscale] the edit wasn't copied to {}: {e}", out.display());
        }
        Ok(made)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stops the Upscale in progress.
#[tauri::command]
pub fn cancel_upscale() {
    crate::upscale::cancel();
}

/// Upscale's queue is done: the model leaves the graphics card.
#[tauri::command]
pub fn release_upscaler() {
    crate::upscale::release();
}

/// Stops Upscale's model download (it carries on from there next time).
#[tauri::command]
pub fn cancel_upscaler_download() {
    crate::remover_download::cancel();
}
