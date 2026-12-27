//! Astro mode's Stack: reading a folder of frames before stacking (astro plan, phase 2).
//!
//! First step, the Seestar (Chris, 30 Nov: "seestar we can start"): a `MyWorks/<target>_sub`
//! folder holds the frames it saved, as FITS (already dark-subtracted) plus JPG copies. This
//! reads each FITS file's primary header only (no pixels), so Stack can show what's there:
//! how many frames, which filter (IRCUT or LP, from the header or the file name), exposure,
//! gain, temperature, size and the night's dates. Our own small header reader: FITS headers are
//! plain 80-character ASCII cards in 2880-byte blocks, ending at `END`.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// What one frame's header says (any of it can be missing).
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FrameInfo {
    pub file: String,
    /// NAXIS: 2 for a raw frame; 3 (colour planes) for an already stacked picture.
    pub axes: Option<u32>,
    /// STACKCNT: set on a stack the telescope made itself (the Seestar's `..._og.fit`).
    pub stacked_from: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bitpix: Option<i32>,
    pub exposure: Option<f64>,
    pub gain: Option<f64>,
    pub temperature: Option<f64>,
    /// The filter: the header's FILTER, else a known tag in the file name (IRCUT, LP …).
    pub filter: Option<String>,
    /// The colour filter array pattern (RGGB …): a colour sensor's raw frame.
    pub bayer: Option<String>,
    pub date: Option<String>,
    pub object: Option<String>,
    pub instrument: Option<String>,
}

/// A folder's frames, summed up for the Stack screen.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSummary {
    pub frames: usize,
    /// Files that aren't FITS (the Seestar's JPG copies, thumbnails): left out.
    pub skipped: usize,
    /// FITS files whose header couldn't be read.
    pub unreadable: Vec<String>,
    /// FITS files that are already stacks (the telescope's own result): left out.
    pub stacks: Vec<String>,
    /// The folder actually read: the one chosen, or its `Lights` folder when the frames were moved there.
    pub scanned: String,
    /// Frames per filter ("LP" → 120, "IRCUT" → 94; "" when unknown).
    pub filters: BTreeMap<String, usize>,
    /// Frames per exposure in seconds, as text ("10" → 214).
    pub exposures: BTreeMap<String, usize>,
    pub total_seconds: f64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bayer: Option<String>,
    pub object: Option<String>,
    pub instrument: Option<String>,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    pub gain: Option<f64>,
    pub temperature_range: Option<(f64, f64)>,
}

const BLOCK: usize = 2880;
const CARD: usize = 80;

/// The header cards of a FITS file as key → raw value text (quotes and comments removed).
pub(crate) fn read_header(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut cards = BTreeMap::new();
    let mut block = vec![0u8; BLOCK];
    // A primary header is a few blocks at most; stop at 40 (115 kB) so a broken file can't run on.
    for n in 0..40 {
        f.read_exact(&mut block).map_err(|e| format!("header cut short: {e}"))?;
        if n == 0 && !block.starts_with(b"SIMPLE  =") {
            return Err("not a FITS file".into());
        }
        for card in block.chunks(CARD) {
            let text = String::from_utf8_lossy(card);
            let key = text.get(..8).unwrap_or("").trim().to_string();
            if key == "END" {
                return Ok(cards);
            }
            if text.get(8..10) != Some("= ") || key.is_empty() {
                continue; // COMMENT, HISTORY, blank
            }
            cards.insert(key, parse_value(text.get(10..).unwrap_or("")));
        }
    }
    Err("no END card".into())
}

/// A string card: `KEY     = 'value'  / comment`, 80 characters.
fn string_card(key: &str, value: &str, comment: &str) -> String {
    let v = format!("'{:<8}'", value.replace('\'', "''"));
    let c = format!("{key:<8}= {v:<20} / {comment}");
    format!("{:<80}", c.chars().take(80).collect::<String>())
}

/**
 * The camera / scope names (TELESCOP, INSTRUME) and the row order (ROWORDER) of a stack's light frames, added
 * to the stack's own header where it has none (Chris, 9 Dec: a seiza stack names neither, so its row order and
 * whether it's a Seestar's came from finding its frames beside it, and moving the stack lost both). Only header
 * lines change: written before END in the header's spare room, or with one more header block; the data as it was.
 */
pub(crate) fn stamp_stack_header(stack: &Path, frame: &Path) -> Result<(), String> {
    let fh = read_header(frame)?;
    let sh = read_header(stack)?;
    let mut add: Vec<String> = Vec::new();
    for k in ["TELESCOP", "INSTRUME"] {
        if let (false, Some(v)) = (sh.contains_key(k), fh.get(k)) {
            if !v.trim().is_empty() {
                add.push(string_card(k, v.trim(), "of the light frames"));
            }
        }
    }
    // The pixel scale's parts (Chris, 17 Dec: Combine lines up stacks from scopes with other pixel scales by them;
    // seiza's stack carries none): the light frames' own values, as written.
    for k in ["FOCALLEN", "XPIXSZ", "YPIXSZ", "XBINNING", "YBINNING"] {
        if let (false, Some(v)) = (sh.contains_key(k), fh.get(k)) {
            let v = v.trim();
            if !v.is_empty() && v.parse::<f64>().is_ok() {
                add.push(format!("{:<80}", format!("{k:<8}= {v:>20} / of the light frames").chars().take(80).collect::<String>()));
            }
        }
    }
    if !sh.contains_key("ROWORDER") {
        if let Some(td) = crate::stretch::header_top_down(&fh) {
            add.push(string_card("ROWORDER", if td { "TOP-DOWN" } else { "BOTTOM-UP" }, "rows as the light frames"));
        }
    }
    add_cards(stack, &add)
}

/**
 * The line a stack's filter passes, as picked in Stack, written in the stack's header as `RO_LINE` (Chris, 15 Dec:
 * a Manual "Dual-band" stack must open as HO in Stretch; then every Manual row: "broadband" for colour rows, the
 * filter for mono rows, so Stretch never has to guess one of RapidOne's own stacks). Stretch otherwise only knows a dual-band stack from its
 * FILTER, which many cameras leave empty (camera RAW frames have none) or fill with a name it doesn't know.
 * Nothing is added when the stack already has an `RO_LINE`; the data is untouched.
 */
pub(crate) fn stamp_stack_line(stack: &Path, line: &str) -> Result<(), String> {
    if read_header(stack)?.contains_key("RO_LINE") {
        return Ok(());
    }
    add_cards(stack, &[string_card("RO_LINE", line, "what Stack's row is (HO = Ha+OIII)")])
}

/// Header lines added to a FITS file before END (in the header's spare room, or with one more header block); the
/// data stays as it was.
pub(crate) fn add_cards(stack: &Path, add: &[String]) -> Result<(), String> {
    if add.is_empty() {
        return Ok(());
    }
    let b = std::fs::read(stack).map_err(|e| e.to_string())?;
    let mut end = None;
    for (n, card) in b.chunks(CARD).enumerate().take(40 * BLOCK / CARD) {
        if card.len() == CARD && card.starts_with(b"END") && card[3..].iter().all(|&c| c == b' ') {
            end = Some(n * CARD);
            break;
        }
    }
    let end = end.ok_or("no END card")?;
    let data_at = (end + CARD).div_ceil(BLOCK) * BLOCK;
    let mut head: Vec<u8> = b[..end].to_vec();
    for c in add {
        head.extend_from_slice(c.as_bytes());
    }
    head.extend_from_slice(format!("{:<80}", "END").as_bytes());
    while head.len() % BLOCK != 0 {
        head.push(b' ');
    }
    head.extend_from_slice(&b[data_at.min(b.len())..]);
    let tmp = stack.with_extension("fits.stamp");
    std::fs::write(&tmp, &head).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, stack).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// A card's value: a quoted string ('' is an escaped quote) or the text before any ` / comment`.
fn parse_value(raw: &str) -> String {
    let t = raw.trim_start();
    if let Some(rest) = t.strip_prefix('\'') {
        let mut out = String::new();
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push('\'');
                    chars.next();
                } else {
                    break;
                }
            } else {
                out.push(c);
            }
        }
        return out.trim_end().to_string();
    }
    t.split('/').next().unwrap_or("").trim().to_string()
}

/// A filter tag in a file name, as smart telescopes write them (Seestar: `…_10.0s_LP_…`).
fn filter_from_name(name: &str) -> Option<String> {
    let upper = name.to_ascii_uppercase();
    ["IRCUT", "LP", "DUALBAND", "HA", "OIII", "SII"]
        .iter()
        .find(|tag| upper.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == **tag))
        .map(|t| t.to_string())
}

pub fn frame_info(path: &Path) -> Result<FrameInfo, String> {
    let h = read_header(path)?;
    let num = |keys: &[&str]| keys.iter().find_map(|k| h.get(*k).and_then(|v| v.parse::<f64>().ok()));
    let text = |keys: &[&str]| keys.iter().find_map(|k| h.get(*k).filter(|v| !v.is_empty()).cloned());
    let file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Ok(FrameInfo {
        axes: num(&["NAXIS"]).map(|v| v as u32),
        stacked_from: num(&["STACKCNT"]).map(|v| v as u32),
        width: num(&["NAXIS1"]).map(|v| v as u32),
        height: num(&["NAXIS2"]).map(|v| v as u32),
        bitpix: num(&["BITPIX"]).map(|v| v as i32),
        exposure: num(&["EXPTIME", "EXPOSURE"]),
        gain: num(&["GAIN"]),
        temperature: num(&["CCD-TEMP", "SENSOR-T", "TEMPERAT"]),
        filter: text(&["FILTER"]).or_else(|| filter_from_name(&file)),
        bayer: text(&["BAYERPAT", "CFA-PAT"]),
        date: text(&["DATE-OBS"]),
        object: text(&["OBJECT"]),
        // The Seestar names itself in CREATOR ('ZWO Seestar S30 Pro'), not INSTRUME.
        instrument: text(&["INSTRUME", "CREATOR", "TELESCOP"]),
        file,
    })
}

/// A DwarfLab raw frame the scope saved already debayered: Draco firmware 1.2.0.5 (Uwe Pilz's 10 Dec 2026 set) writes
/// each frame as three 16-bit RGB planes (NAXIS 3, no BAYERPAT, no STACKCNT, INSTRUME 'Draco'). A frame, not a stack;
/// only DwarfLab files, so every other telescope's three-plane files are still taken as stacks.
fn is_dwarf_rgb_frame(info: &FrameInfo) -> bool {
    info.axes == Some(3)
        && info.stacked_from.is_none()
        && info.bayer.is_none()
        && info.instrument.as_deref().is_some_and(|i| {
            let i = i.to_ascii_lowercase();
            i.contains("draco") || i.contains("dwarf")
        })
}

fn is_fits(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("fit" | "fits" | "fts")
    )
}

/// Every FITS frame in a folder (not its subfolders), summed up.
pub fn summarise_folder(chosen: &Path) -> Result<FolderSummary, String> {
    // Frames moved into a `Lights` folder inside the chosen one (as for Siril, Chris's M 31_sub/Lights):
    // read that when the chosen folder itself holds no raw frames.
    let has_frames = |dir: &Path| {
        std::fs::read_dir(dir).map(|rd| rd.flatten().any(|e| is_fits(&e.path()) && e.file_name().to_string_lossy().starts_with("Light"))).unwrap_or(false)
    };
    let lights = std::fs::read_dir(chosen)
        .ok()
        .and_then(|rd| rd.flatten().map(|e| e.path()).find(|p| p.is_dir() && p.file_name().map_or(false, |n| n.eq_ignore_ascii_case("lights"))));
    let folder = match lights {
        Some(l) if !has_frames(chosen) => l,
        _ => chosen.to_path_buf(),
    };
    let folder = folder.as_path();
    let mut sum = FolderSummary { scanned: folder.to_string_lossy().to_string(), ..Default::default() };
    let mut temps: Vec<f64> = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries.into_iter().filter(|p| p.is_file()) {
        if !is_fits(&path) {
            sum.skipped += 1;
            continue;
        }
        let info = match frame_info(&path) {
            Ok(i) => i,
            Err(_) => {
                sum.unreadable.push(path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                continue;
            }
        };
        if (info.axes.map_or(false, |a| a != 2) && !is_dwarf_rgb_frame(&info)) || info.stacked_from.is_some() {
            sum.stacks.push(info.file.clone());
            continue;
        }
        sum.frames += 1;
        *sum.filters.entry(info.filter.clone().unwrap_or_default()).or_default() += 1;
        if let Some(e) = info.exposure {
            sum.total_seconds += e;
            *sum.exposures.entry(format!("{}", (e * 100.0).round() / 100.0)).or_default() += 1;
        }
        sum.width = sum.width.or(info.width);
        sum.height = sum.height.or(info.height);
        sum.bayer = sum.bayer.or(info.bayer);
        sum.object = sum.object.or(info.object);
        sum.instrument = sum.instrument.or(info.instrument);
        sum.gain = sum.gain.or(info.gain);
        if let Some(t) = info.temperature {
            temps.push(t);
        }
        if let Some(d) = info.date {
            if sum.first_date.as_ref().map_or(true, |f| &d < f) {
                sum.first_date = Some(d.clone());
            }
            if sum.last_date.as_ref().map_or(true, |l| &d > l) {
                sum.last_date = Some(d);
            }
        }
    }
    // No FITS frames: a camera's RAW files (DSLR / mirrorless), read by their metadata only (astroraw.rs).
    if sum.frames == 0 {
        raw_summary(folder, &mut sum);
    }
    if !temps.is_empty() {
        let lo = temps.iter().cloned().fold(f64::INFINITY, f64::min);
        let hi = temps.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        sum.temperature_range = Some((lo, hi));
    }
    Ok(sum)
}

/// A folder of camera RAW files summed up as `summarise_folder` does FITS frames (their metadata only, a few at a
/// time). The RAW files were counted as skipped (not FITS); they're the frames now.
fn raw_summary(folder: &Path, sum: &mut FolderSummary) {
    use rayon::prelude::*;
    let raws = crate::astroraw::raws_in(folder);
    if raws.is_empty() {
        return;
    }
    sum.skipped = sum.skipped.saturating_sub(raws.len());
    let metas: Vec<(String, Result<crate::astroraw::RawMeta, String>)> = raws
        .par_iter()
        .map(|p| (p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), crate::astroraw::raw_meta(p)))
        .collect();
    for (name, m) in metas {
        let m = match m {
            Ok(m) => m,
            Err(_) => {
                sum.unreadable.push(name);
                continue;
            }
        };
        sum.frames += 1;
        *sum.filters.entry(String::new()).or_default() += 1;
        if let Some(e) = m.exposure {
            sum.total_seconds += e;
            *sum.exposures.entry(format!("{}", (e * 100.0).round() / 100.0)).or_default() += 1;
        }
        sum.width = sum.width.or(Some(m.width as u32));
        sum.height = sum.height.or(Some(m.height as u32));
        if sum.bayer.is_none() {
            sum.bayer = match &m.sensor {
                Some(crate::astroraw::Sensor::Bayer(p)) => Some(p.clone()),
                Some(crate::astroraw::Sensor::XTrans) => Some("X-Trans".into()),
                None => None,
            };
        }
        if sum.instrument.is_none() && !m.camera.is_empty() {
            sum.instrument = Some(m.camera.clone());
        }
        if sum.gain.is_none() {
            sum.gain = m.iso.map(f64::from);
        }
        if let Some(d) = m.date {
            if sum.first_date.as_ref().map_or(true, |f| &d < f) {
                sum.first_date = Some(d.clone());
            }
            if sum.last_date.as_ref().map_or(true, |l| &d > l) {
                sum.last_date = Some(d);
            }
        }
    }
}

/// Stack's view of a folder of frames (a Seestar `_sub` folder first): headers only, off the UI thread.
#[tauri::command]
pub async fn astro_scan_folder(folder: String) -> Result<FolderSummary, String> {
    tauri::async_runtime::spawn_blocking(move || summarise_folder(Path::new(&folder)))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny FITS file (header only plus zeroed data): w x h, `planes` planes, optionally a STACKCNT.
    fn tiny_fits(path: &Path, w: u32, h: u32, planes: u32, stackcnt: Option<u32>) {
        let mut cards = vec![format!("{:<8}= {:>20}", "SIMPLE", "T"), format!("{:<8}= {:>20}", "BITPIX", "16")];
        cards.push(format!("{:<8}= {:>20}", "NAXIS", if planes > 1 { 3 } else { 2 }));
        cards.push(format!("{:<8}= {:>20}", "NAXIS1", w));
        cards.push(format!("{:<8}= {:>20}", "NAXIS2", h));
        if planes > 1 {
            cards.push(format!("{:<8}= {:>20}", "NAXIS3", planes));
        }
        if let Some(n) = stackcnt {
            cards.push(format!("{:<8}= {:>20}", "STACKCNT", n));
        }
        cards.push("END".into());
        let mut head: String = cards.iter().map(|c| format!("{c:<80}")).collect();
        while head.len() % 2880 != 0 {
            head.push(' ');
        }
        let mut bytes = head.into_bytes();
        bytes.resize(bytes.len() + (w * h * planes * 2) as usize, 0);
        while bytes.len() % 2880 != 0 {
            bytes.push(0);
        }
        std::fs::write(path, bytes).unwrap();
    }

    /// Chris, 8 Dec: one ready-made master in a box is used as it is; a size or colour mismatch says so.
    #[test]
    fn single_master_used_and_checked() {
        let dir = std::env::temp_dir().join(format!("rapidone-master-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("darks")).unwrap();
        std::fs::create_dir_all(dir.join("lights")).unwrap();
        tiny_fits(&dir.join("lights/l1.fit"), 64, 48, 1, None);
        let lights = frame_info(&dir.join("lights/l1.fit")).unwrap();
        // One master (as other apps save it, with STACKCNT): picked as a file, or as its folder.
        let m = dir.join("darks/master_dark.fit");
        tiny_fits(&m, 64, 48, 1, Some(30));
        let out = dir.join("out.fits");
        assert_eq!(build_master("dark", m.to_str().unwrap(), &out, None, &lights).unwrap(), m);
        assert_eq!(build_master("dark", dir.join("darks").to_str().unwrap(), &out, None, &lights).unwrap(), m);
        // The wrong size.
        let wrong = dir.join("wrong.fit");
        tiny_fits(&wrong, 32, 48, 1, Some(10));
        let e = build_master("dark", wrong.to_str().unwrap(), &out, None, &lights).unwrap_err();
        assert!(e.contains("32×48") && e.contains("64×48"), "{e}");
        // Debayered (3 planes) against raw lights.
        let colour = dir.join("colour.fit");
        tiny_fits(&colour, 64, 48, 3, Some(10));
        let e = build_master("flat", colour.to_str().unwrap(), &out, None, &lights).unwrap_err();
        assert!(e.contains("3 planes"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    use std::io::Write;

    fn card(s: &str) -> String {
        format!("{s:<80}")
    }

    fn write_fits(path: &Path, cards: &[&str]) {
        let mut h: String = cards.iter().map(|c| card(c)).collect();
        h.push_str(&card("END"));
        while h.len() % BLOCK != 0 {
            h.push(' ');
        }
        let mut f = File::create(path).unwrap();
        f.write_all(h.as_bytes()).unwrap();
        f.write_all(&vec![0u8; BLOCK]).unwrap();
    }

    #[test]
    fn reads_a_seestar_style_folder() {
        let dir = std::env::temp_dir().join(format!("rapidone-astro-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, filt) in ["LP", "LP", "IRCUT"].iter().enumerate() {
            write_fits(
                &dir.join(format!("Light_M 42_10.0s_{filt}_2026120{i}-210000.fit")),
                &[
                    "SIMPLE  =                    T",
                    "BITPIX  =                   16",
                    "NAXIS   =                    2",
                    "NAXIS1  =                 1080",
                    "NAXIS2  =                 1920",
                    "EXPTIME =                 10.0 / seconds",
                    "GAIN    =                   80",
                    &format!("CCD-TEMP=                 {}.5", 20 + i),
                    "BAYERPAT= 'GRBG    '",
                    &format!("DATE-OBS= '2026-12-0{}T21:00:00'", i + 1),
                    "OBJECT  = 'M 42'",
                    "INSTRUME= 'Seestar S30 Pro'",
                ],
            );
        }
        std::fs::write(dir.join("Light_M 42_10.0s_LP_x.jpg"), b"jpg").unwrap();
        std::fs::write(dir.join("broken.fit"), b"nope").unwrap();
        let s = summarise_folder(&dir).unwrap();
        assert_eq!(s.frames, 3);
        assert_eq!(s.skipped, 1);
        assert_eq!(s.unreadable, vec!["broken.fit".to_string()]);
        assert_eq!(s.filters.get("LP"), Some(&2));
        assert_eq!(s.filters.get("IRCUT"), Some(&1));
        assert_eq!(s.exposures.get("10"), Some(&3));
        assert_eq!((s.width, s.height), (Some(1080), Some(1920)));
        assert_eq!(s.bayer.as_deref(), Some("GRBG"));
        assert_eq!(s.object.as_deref(), Some("M 42"));
        assert_eq!(s.temperature_range, Some((20.5, 22.5)));
        assert_eq!(s.first_date.as_deref(), Some("2026-12-01T21:00:00"));
        assert_eq!(s.total_seconds, 30.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real folder, when one is given: `ASTRO_TEST_DIR=… cargo test --lib astro -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_a_real_folder() {
        let dir = std::env::var("ASTRO_TEST_DIR").expect("set ASTRO_TEST_DIR");
        let started = std::time::Instant::now();
        let s = summarise_folder(Path::new(&dir)).unwrap();
        println!("{s:#?}\nread in {:?}", started.elapsed());
        assert!(s.frames > 0);
    }

    /// A seiza stack to TIFF: `ASTRO_TEST_FITS=… ASTRO_TEST_TIF=… cargo test --lib astro -- --ignored`.
    #[test]
    #[ignore]
    fn fits_stack_to_tiff() {
        let src = std::env::var("ASTRO_TEST_FITS").expect("set ASTRO_TEST_FITS");
        let dst = std::env::var("ASTRO_TEST_TIF").expect("set ASTRO_TEST_TIF");
        let (v, w, h, planes) = read_fits_f32(Path::new(&src)).unwrap();
        assert_eq!(v.len(), (w * h * planes) as usize);
        write_float_tiff(Path::new(&dst), &v, w, h, planes).unwrap();
    }

    /// A crash as seiza closes keeps a finished stack; anything short of finished doesn't.
    #[test]
    fn finished_stack_is_told_from_an_unfinished_one() {
        let dir = std::env::temp_dir().join(format!("rapidone-stack-finished-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (fits, report) = (dir.join("stack.fits"), dir.join("stack.json"));
        let mut b = Vec::new();
        for c in ["SIMPLE  =                    T", "BITPIX  =                  -32", "NAXIS   =                    2", "NAXIS1  =                   40", "NAXIS2  =                   30", "END"] {
            b.extend_from_slice(format!("{c:<80}").as_bytes());
        }
        b.resize(2880, b' ');
        b.resize(2880 + 2 * 2880, 0);
        let say = |path: &Path, bytes: usize| std::fs::write(&report, serde_json::json!({ "output": { "path": path, "bytes": bytes } }).to_string()).unwrap();
        std::fs::write(&fits, &b).unwrap();
        assert!(!stack_finished(&report, &fits), "no report yet");
        say(&fits, b.len());
        assert!(stack_finished(&report, &fits));
        say(&dir.join("another-run/stack.fits"), b.len());
        assert!(!stack_finished(&report, &fits), "an earlier run's report");
        say(&fits, b.len());
        std::fs::write(&fits, &b[..5000]).unwrap();
        assert!(!stack_finished(&report, &fits), "shorter than reported");
        say(&fits, 5000);
        assert!(!stack_finished(&report, &fits), "shorter than its header says");
        std::fs::write(&report, "{\"output\":").unwrap();
        assert!(!stack_finished(&report, &fits), "half a report");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A whole stack with seiza: `ASTRO_TEST_STACK=<folder of FITS lights> cargo test --lib astro -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn stacks_a_real_folder() {
        let dir = std::env::var("ASTRO_TEST_STACK").expect("set ASTRO_TEST_STACK");
        let mut n = 0;
        let r = run_stack(
            Path::new(&dir),
            "sigma",
            3.0,
            3.0,
            100.0,
            &mut |p| {
                n += 1;
                if p.kind != "accepted" {
                    println!("{} {:?} {}", p.kind, p.file, p.text);
                }
            },
            None,
        )
        .unwrap();
        println!("tif {} report {} kept {} out {} {}x{} {:.0}s preview {}", r.tif, r.report, r.accepted, r.rejected, r.width, r.height, r.seconds, r.preview_base64.is_some());
        assert!(r.accepted > 0 && n > 0 && Path::new(&r.tif).is_file() && Path::new(&r.report).is_file());
    }

    #[test]
    fn reads_dwarf_dark_names() {
        assert_eq!(dwarf_dark_name("dark_exp_300.000000_gain_60_bin_1_13C_stack_10.fits"), Some((300.0, 60.0, 1, 13.0, 10)));
        assert_eq!(dwarf_dark_name("dark_exp_10.000000_gain_80_bin_2_-3C_stack_1.fits"), Some((10.0, 80.0, 2, -3.0, 1)));
        assert_eq!(dwarf_dark_name("bias_gain_2_bin_1.fits"), None);
        assert_eq!(dwarf_dark_name("flat_gain_2_bin_1_ir_1.fits"), None);
    }

    /// Draco firmware 1.2.0.5 frames are three RGB planes: frames for DwarfLab only; its own stack (STACKCNT) and
    /// other telescopes' three-plane files stay stacks.
    #[test]
    fn takes_dwarf_rgb_frames() {
        let i = |axes: u32, stacked: Option<u32>, inst: &str| FrameInfo { axes: Some(axes), stacked_from: stacked, instrument: Some(inst.into()), ..Default::default() };
        assert!(is_dwarf_rgb_frame(&i(3, None, "Draco")));
        assert!(!is_dwarf_rgb_frame(&i(3, Some(29), "Draco")));
        assert!(!is_dwarf_rgb_frame(&i(3, None, "ZWO Seestar S50")));
        assert!(!is_dwarf_rgb_frame(&i(2, None, "Draco")));
    }

    #[test]
    fn reads_dwarf_lines() {
        let p = |s: &str| std::path::PathBuf::from(s);
        assert_eq!(dwarf_line_of(&p("/a/DWARF_RAW_M42"), &p("/a/x.fits"), "Duo-Band"), DwarfLine::Ho);
        assert_eq!(dwarf_line_of(&p("/a/Draco_RAW_Veil"), &p("/a/x.fits"), "HO"), DwarfLine::Ho);
        assert_eq!(dwarf_line_of(&p("/a/Draco_RAW_Veil"), &p("/a/x.fits"), "SO"), DwarfLine::So);
        assert_eq!(dwarf_line_of(&p("/a/Draco_RAW_M42"), &p("/a/x.fits"), "Astro"), DwarfLine::Broadband);
        // No FILTER: the name's tag (Dwarflab's Draco file names).
        assert_eq!(dwarf_line_of(&p("/a/Draco_RAW_C20"), &p("/a/C20_300s60_SO_20261201-221500_12C.fits"), ""), DwarfLine::So);
        assert_eq!(dwarf_line_of(&p("/a/Draco_RAW_C20"), &p("/a/C20_300s60_HO_20261201-221500_12C.fits"), ""), DwarfLine::Ho);
        // "SO" only as a whole word: not inside "SOUL" or "Sombrero".
        assert_eq!(dwarf_line_of(&p("/a/Draco_RAW_SOUL"), &p("/a/Sombrero_1.fits"), "Astro"), DwarfLine::Broadband);
        assert_eq!(DwarfLine::from_word("SO"), Some(DwarfLine::So));
        assert_eq!(DwarfLine::from_word("x"), None);
    }

    /// The HO and SO stacks put together as a Draco SHO file: Stretch sees SHO, the HO image (and its rows) as before.
    #[test]
    fn writes_dwarf_sho_file() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("rapidone-dwarf-sho-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (5usize, 4usize);
        let write = |name: &str, k: f32| -> std::path::PathBuf {
            let path = dir.join(name);
            let mut head: String = [
                "SIMPLE  = T".to_string(),
                "BITPIX  = -32".into(),
                "NAXIS   = 3".into(),
                format!("NAXIS1  = {w}"),
                format!("NAXIS2  = {h}"),
                "NAXIS3  = 3".into(),
                "ROWORDER= 'BOTTOM-UP'".into(),
                "END".into(),
            ]
            .iter()
            .map(|c| format!("{c:<80}"))
            .collect();
            while !head.len().is_multiple_of(2880) {
                head.push(' ');
            }
            let mut b = head.into_bytes();
            for i in 0..w * h * 3 {
                b.extend((k + i as f32 / 1000.0).to_be_bytes());
            }
            while !b.len().is_multiple_of(2880) {
                b.push(0);
            }
            std::fs::File::create(&path).unwrap().write_all(&b).unwrap();
            path
        };
        let ho = write("t_HO.fits", 0.1);
        let so = write("t_SO.fits", 0.5);
        let out = dir.join("t_SHO.fits");
        write_dwarf_sho(&ho, &so, &out).unwrap();
        assert_eq!(read_header(&out).unwrap().get("FILTER").map(String::as_str), Some("HO"));
        assert_eq!(read_fits_f32(&out).unwrap(), read_fits_f32(&ho).unwrap());
        assert_eq!(crate::stretch::rows_top_down(&out), crate::stretch::rows_top_down(&ho));
        let pair = crate::stretch::astro_stack_pair(out.to_string_lossy().to_string()).unwrap();
        assert!(pair.sho && pair.dual_band);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// DwarfLab sessions stacked as Stack does: `DWARF_TEST_SESSIONS=<session folders, ';' between>
    /// [DWARF_TEST_LINES=<broadband|ho|so per session, ';' between>]
    /// [DWARF_TEST_CALI=<CALI_FRAME>] cargo test --lib astro -- --ignored stacks_dwarf_sessions --nocapture`.
    #[test]
    #[ignore]
    fn stacks_dwarf_sessions() {
        let sessions: Vec<String> = std::env::var("DWARF_TEST_SESSIONS").expect("set DWARF_TEST_SESSIONS").split(';').map(String::from).collect();
        let cali = std::env::var("DWARF_TEST_CALI").ok();
        let lines: std::collections::HashMap<String, String> = std::env::var("DWARF_TEST_LINES")
            .ok()
            .map(|v| v.split(';').zip(sessions.iter()).filter(|(w, _)| !w.is_empty()).map(|(w, s)| (s.clone(), w.to_string())).collect())
            .unwrap_or_default();
        let r = run_dwarf(
            &sessions,
            &lines,
            cali.as_deref(),
            "sigma",
            3.0,
            3.0,
            100.0,
            &mut |p| {
                if p.kind != "accepted" {
                    println!("{} {:?} {}", p.kind, p.file, p.text);
                }
            },
            None,
        )
        .unwrap();
        println!("tif {} kept {} out {} {}x{} {:.0}s", r.tif, r.accepted, r.rejected, r.width, r.height, r.seconds);
        assert!(r.accepted > 0 && Path::new(&r.tif).is_file());
    }

    /// One frame's animation thumbnail: `ASTRO_TEST_FRAME=<fits> ASTRO_TEST_OUT=<jpg> cargo test --lib astro -- --ignored`.
    #[test]
    #[ignore]
    fn frame_thumbnail() {
        use base64::Engine as _;
        let f = std::env::var("ASTRO_TEST_FRAME").expect("set ASTRO_TEST_FRAME");
        let t = std::time::Instant::now();
        let b = frame_thumb(Path::new(&f)).expect("thumb");
        println!("thumb in {:?}, {} bytes base64", t.elapsed(), b.len());
        if let Ok(out) = std::env::var("ASTRO_TEST_OUT") {
            std::fs::write(out, base64::engine::general_purpose::STANDARD.decode(b.split(',').next_back().unwrap()).unwrap()).unwrap();
        }
    }

    /// Thumbnails for many frames (animation tests): `ASTRO_TEST_DIR=<folder> ASTRO_TEST_OUT=<dir> … -- --ignored`.
    #[test]
    #[ignore]
    fn frame_thumbnails_dir() {
        use base64::Engine as _;
        let dir = std::env::var("ASTRO_TEST_DIR").expect("set ASTRO_TEST_DIR");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        let frames = frame_paths(Path::new(&dir)).unwrap();
        for (i, f) in frames.iter().step_by(10).take(40).enumerate() {
            let b = frame_thumb(f).unwrap();
            std::fs::write(format!("{out}/t{i:02}.jpg"), base64::engine::general_purpose::STANDARD.decode(b.split(',').next_back().unwrap()).unwrap()).unwrap();
        }
    }

    /// The live preview over many frames (lined up + averaged): `ASTRO_TEST_DIR=<folder> ASTRO_TEST_OUT=<file.jpg> … -- --ignored`.
    #[test]
    #[ignore]
    fn live_stack_preview() {
        use base64::Engine as _;
        let dir = std::env::var("ASTRO_TEST_DIR").expect("set ASTRO_TEST_DIR");
        let out = std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT");
        let frames = frame_paths(Path::new(&dir)).unwrap();
        let mut live = LiveStack::default();
        let (mut ok, mut miss, mut last) = (0, 0, None);
        let t = std::time::Instant::now();
        for f in frames.iter().step_by(6).take(90) {
            let (rgb, w, h) = frame_small(f).unwrap();
            match live.add(&rgb, w, h) {
                Some(a) => {
                    ok += 1;
                    last = Some(a.url);
                }
                None => miss += 1,
            }
        }
        println!("{ok} lined up, {miss} missed, {:?}", t.elapsed());
        // With ASTRO_TEST_JSON, also the progress events the stacking view gets (view tests).
        if let Ok(js) = std::env::var("ASTRO_TEST_JSON") {
            let mut live = LiveStack::default();
            let mut ev = Vec::new();
            for f in frames.iter().step_by(15).take(30) {
                let (rgb, w, h) = frame_small(f).unwrap();
                let a = live.add(&rgb, w, h);
                ev.push(StackProgress {
                    kind: if ev.is_empty() { "reference".into() } else { "accepted".into() },
                    file: f.file_stem().map(|n| n.to_string_lossy().to_string()),
                    text: String::new(),
                    accepted: ev.len(),
                    rejected: 0,
                    total: frames.len(),
                    thumb: stretch_data_url(&rgb, w, h, 25.0),
                    stack: a.as_ref().map(|a| a.url.clone()),
                    landed: a.as_ref().map(|a| a.corners.clone()),
                    matched: a.as_ref().map(|a| a.stars.clone()),
                });
            }
            std::fs::write(js, serde_json::to_string(&ev).unwrap()).unwrap();
        }
        let b = last.expect("a preview");
        std::fs::write(out, base64::engine::general_purpose::STANDARD.decode(b.split(',').next_back().unwrap()).unwrap()).unwrap();
    }

    /// The refining percentage on a real folder: `ASTRO_TEST_STACK=<folder> … -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn refine_progress() {
        let dir = std::env::var("ASTRO_TEST_STACK").expect("set ASTRO_TEST_STACK");
        let t = std::time::Instant::now();
        let r = run_stack(
            Path::new(&dir),
            "sigma",
            3.0,
            3.0,
            100.0,
            &mut |p| {
                if p.kind == "info" {
                    println!("{:>6.1}s {}", t.elapsed().as_secs_f32(), p.text);
                }
            },
            Some(Box::new(move |f| println!("{:>6.1}s refine {:.0}%", t.elapsed().as_secs_f32(), f * 100.0))),
        )
        .unwrap();
        println!("done {:.1}s {}", t.elapsed().as_secs_f32(), r.tif);
        let _ = std::fs::remove_file(&r.tif);
        let _ = std::fs::remove_file(&r.report);
    }

    /// A two-row manual stack (both rows from one folder, to check the shared grid and the names):
    /// `ASTRO_TEST_ROOT=<shoot folder with Lights/> … -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn manual_two_rows() {
        let root = std::env::var("ASTRO_TEST_ROOT").expect("set ASTRO_TEST_ROOT");
        let lights = format!("{root}/Lights");
        let rows = vec![
            ManualRow { name: "stack".into(), lights: lights.clone(), darks: None, flats: None, bias: None, line: None },
            ManualRow { name: "Ha".into(), lights, darks: None, flats: None, bias: None, line: None },
        ];
        let rs = run_manual(Path::new(&root), &rows, "average", 3.0, 3.0, 100.0, &mut |p| {
            if p.kind == "info" {
                println!("{}", p.text);
            }
        }, std::sync::Arc::new(|_| {}))
        .unwrap();
        for r in &rs {
            println!("{} {}x{} kept {}", r.tif, r.width, r.height, r.accepted);
        }
        assert_eq!((rs[0].width, rs[0].height), (rs[1].width, rs[1].height));
    }

    /// A Manual row's stack says what it is in its header (Chris, 15 Dec), so Stretch never guesses one of ours:
    /// `ASTRO_TEST_ROOT=<shoot with Lights/> ASTRO_TEST_LINE=broadband … -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn manual_row_line() {
        let root = std::env::var("ASTRO_TEST_ROOT").expect("set ASTRO_TEST_ROOT");
        let line = std::env::var("ASTRO_TEST_LINE").unwrap_or_else(|_| "broadband".into());
        let rows = vec![ManualRow { name: "stack".into(), lights: format!("{root}/Lights"), darks: None, flats: None, bias: None, line: Some(line.clone()) }];
        let rs = run_manual(Path::new(&root), &rows, "sigma", 3.0, 3.0, 100.0, &mut |_| {}, std::sync::Arc::new(|_| {})).unwrap();
        let h = read_header(Path::new(&rs[0].tif)).unwrap();
        println!("{} kept {} FILTER {:?} RO_LINE {:?}", rs[0].tif, rs[0].accepted, h.get("FILTER"), h.get("RO_LINE"));
        assert_eq!(h.get("RO_LINE").map(|v| v.trim().to_string()), Some(line));
        assert!(crate::stretch::type_guess(Path::new(&rs[0].tif)).unwrap().is_none(), "one of ours is never guessed");
    }

    /// Mono narrowband as Stack runs it (Chris, 8 Dec: Ha first, then OIII and SII on Ha's grid, each named by
    /// its filter): `ASTRO_NB_ROOT=<shoot folder with Ha/, O3/, S2/> … -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn manual_narrowband() {
        let root = std::env::var("ASTRO_NB_ROOT").expect("set ASTRO_NB_ROOT");
        let row = |name: &str, dir: &str| ManualRow { name: name.into(), lights: format!("{root}/{dir}"), darks: None, flats: None, bias: None, line: None };
        let rows = vec![row("Ha", "Ha"), row("OIII", "O3"), row("SII", "S2")];
        let t = std::time::Instant::now();
        let rs = run_manual(Path::new(&root), &rows, "sigma", 3.0, 3.0, 100.0, &mut |p| {
            if p.kind == "info" {
                println!("{:>6.1}s {}", t.elapsed().as_secs_f32(), p.text);
            }
        }, std::sync::Arc::new(|_| {}))
        .unwrap();
        for r in &rs {
            println!("{} {}x{} kept {} rejected {}", r.tif, r.width, r.height, r.accepted, r.rejected);
        }
        assert!(rs.iter().all(|r| (r.width, r.height) == (rs[0].width, rs[0].height)));
    }

    /// A camera RAW shoot as Stack's Colour row runs it: `ASTRO_RAW_ROOT=<shoot folder> cargo test --lib astro::tests::raw_shoot
    /// -- --ignored --nocapture`, the lights in `<root>/Lights` (or ASTRO_RAW_LIGHTS), and Darks/Flats/Bias folders used
    /// when there (any case). Writes `<root>/<root>_stacked/…_stack.fits` as the app would.
    #[test]
    #[ignore]
    fn raw_shoot() {
        let root = std::env::var("ASTRO_RAW_ROOT").expect("set ASTRO_RAW_ROOT");
        let sub = |names: &[&str]| -> Option<String> {
            std::fs::read_dir(&root).ok()?.flatten().map(|e| e.path()).find(|p| {
                p.is_dir() && p.file_name().is_some_and(|n| names.iter().any(|x| n.to_string_lossy().eq_ignore_ascii_case(x)))
            }).map(|p| p.to_string_lossy().to_string())
        };
        let lights = std::env::var("ASTRO_RAW_LIGHTS").ok().or_else(|| sub(&["lights", "light"])).unwrap_or_else(|| root.clone());
        let skip = std::env::var("ASTRO_RAW_NO_CALIB").is_ok();
        let pick = |n: &[&str]| if skip { None } else { sub(n) };
        let row = ManualRow { name: "stack".into(), lights, darks: pick(&["darks", "dark"]), flats: pick(&["flats", "flat"]), bias: pick(&["bias", "biases", "offsets"]), line: None };
        println!("{row:?}");
        let s = summarise_folder(Path::new(&row.lights)).unwrap();
        println!("summary: {} frames, {:?}, {:?} {:?}x{:?}, {:?}, {:?}", s.frames, s.exposures, s.bayer, s.width, s.height, s.instrument, s.first_date);
        let t = std::time::Instant::now();
        let rs = run_manual(Path::new(&root), &[row], "sigma", 3.0, 3.0, 100.0, &mut |p| {
            if p.kind != "accepted" {
                println!("{:>6.1}s [{}] {}", t.elapsed().as_secs_f32(), p.kind, p.text);
            }
        }, std::sync::Arc::new(|_| {}))
        .unwrap();
        for r in &rs {
            println!("{} {}x{} kept {} rejected {} in {:.0}s", r.tif, r.width, r.height, r.accepted, r.rejected, r.seconds);
        }
    }

    #[test]
    fn filter_tags_in_names() {
        assert_eq!(filter_from_name("Light_M 42_10.0s_LP_20261201.fit").as_deref(), Some("LP"));
        assert_eq!(filter_from_name("Light_NGC 7000_20.0s_IRCUT_x.fit").as_deref(), Some("IRCUT"));
        assert_eq!(filter_from_name("Light_HELP_10s.fit"), None);
    }
}

// ---------------------------------------------------------------------------------------------
// Stacking with seiza (Apache-2.0, github.com/theatrus/seiza), run as a helper program for now
// (Chris, 30 Nov: "go ahead"). Its `seiza stack` reads FITS lights, registers on stars, weights
// each frame by its noise and rejects outliers; we stream its per-frame lines to the Stack screen,
// then turn its 32-bit FITS into the hand-off: `<name>_stack.tif` (32-bit float, linear) in the
// shoot's folder, with seiza's report as the working json in `sidecars/` (deleted on the move to
// Edit). Moving to the crates as a library is the later step (no ort clash: seiza-stacking only
// needs wgpu 30, as RapidOne does).
// ---------------------------------------------------------------------------------------------

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;
use tauri::Emitter;

/// The running stack's process id, so Cancel can stop it.
static STACK_CHILD: Mutex<Option<u32>> = Mutex::new(None);

/// One line of progress for the Stack screen (`astro-stack` event).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StackProgress {
    /// "accepted", "rejected", "reference" or "info".
    pub kind: String,
    pub file: Option<String>,
    pub text: String,
    pub accepted: usize,
    pub rejected: usize,
    pub total: usize,
    /// A small stretched JPEG of the frame as a data: URL (for the tunnel animation), when there was time to make one.
    pub thumb: Option<String>,
    /// The live preview (frames so far, lined up and averaged) after this frame was added, as a data: URL.
    pub stack: Option<String>,
    /// Where this frame landed on the preview: its 4 corners as fractions, clockwise from top left.
    pub landed: Option<Vec<[f32; 2]>>,
    /// This frame's stars that matched the reference, as fractions of the frame.
    pub matched: Option<Vec<[f32; 2]>>,
}

/// The finished stack.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StackResult {
    pub tif: String,
    pub report: String,
    pub accepted: usize,
    pub rejected: usize,
    pub seconds: f64,
    /// A small display-stretched JPEG of the result (seiza's preview), as a data: URL, for the screen.
    pub preview_base64: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// seiza, ready for its arguments. On Linux it's told to use the graphics card through Vulkan only (it honours
/// `WGPU_BACKEND`; the user's own setting wins). Left to itself it also loads the driver's EGL library, which it
/// then doesn't use, and on 27 Dec NVIDIA's (620.85.02) aborted in its own clean-up as seiza exited, after a
/// finished stack. The stack is the same byte for byte either way (190 Seestar frames).
pub(crate) fn seiza_command() -> Command {
    let mut cmd = Command::new(seiza_bin());
    if cfg!(target_os = "linux") && std::env::var_os("WGPU_BACKEND").is_none() {
        cmd.env("WGPU_BACKEND", "vulkan");
    }
    cmd
}

/// Whether seiza crashed (rather than stopping with an error of its own, or being cancelled).
fn seiza_crashed(status: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        // SIGABRT and SIGSEGV: the same numbers on Linux and macOS (libc isn't a dependency on Intel Macs).
        matches!(status.signal(), Some(6 | 11))
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        false
    }
}

/// Whether this run's stack was finished: seiza writes its report last, in one go, naming the stack and its size
/// in bytes. `fits` is in this run's own folder, so a report left by an earlier run never matches. The stack must
/// be that size and hold every pixel its header promises.
fn stack_finished(report: &Path, fits: &Path) -> bool {
    let Some(r) = std::fs::read_to_string(report).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
        return false;
    };
    let Some(out) = r.get("output") else { return false };
    let named = out.get("path").and_then(|p| p.as_str()).is_some_and(|p| Path::new(p) == fits);
    let bytes = out.get("bytes").and_then(|b| b.as_u64());
    named && bytes.is_some() && bytes == std::fs::metadata(fits).ok().map(|m| m.len()) && read_fits_f32(fits).is_ok()
}

/// Where the seiza program is: `SEIZA_BIN`, next to RapidOne (a bundled helper), the source tree's
/// `binaries/` (development builds only, `scripts/build-seiza.sh`), or on the PATH.
pub(crate) fn seiza_bin() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("SEIZA_BIN") {
        return p.into();
    }
    let name = if cfg!(windows) { "seiza.exe" } else { "seiza" };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(name);
            if p.is_file() {
                return p;
            }
        }
    }
    // The source tree's copy only in development: a release on the machine that built it would otherwise
    // find it there and look fine while every other computer has none (checked for 1.3.3).
    #[cfg(debug_assertions)]
    {
        let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join(name);
        if dev.is_file() {
            return dev;
        }
    }
    name.into()
}

/// The raw frames a folder holds (as `summarise_folder` counts them), in name order.
/// A picked frame or folder: the folder the frames are in (Stack's boxes hold the files picked).
fn folder_of(p: &Path) -> &Path {
    if p.is_file() {
        p.parent().unwrap_or(p)
    } else {
        p
    }
}

/// A folder with no FITS frames gives its camera RAW files instead (`astroraw`), which the stack turns into FITS first.
fn frame_paths(chosen: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let fits = fits_frame_paths(chosen)?;
    if !fits.is_empty() {
        return Ok(fits);
    }
    let sum = summarise_folder(folder_of(chosen))?;
    Ok(crate::astroraw::raws_in(Path::new(&sum.scanned)))
}

fn fits_frame_paths(chosen: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let sum = summarise_folder(folder_of(chosen))?;
    let folder = Path::new(&sum.scanned);
    let mut out = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if !p.is_file() || !is_fits(&p) {
            continue;
        }
        if let Ok(info) = frame_info(&p) {
            if (info.axes.map_or(true, |a| a == 2) || is_dwarf_rgb_frame(&info)) && info.stacked_from.is_none() {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// `<dir>/<base>_stack.tif`, or `-2`, `-3` … rather than overwrite an earlier stack.
/// The next free stack name: `<base>_stack.fits`, then `-2`, `-3`… (a name taken as .tif counts too).
/// Stacks are 32-bit FITS (Chris, 3 Dec: every file is kept, and FITS is the astro standard).
fn unique_stack_path(dir: &Path, base: &str) -> std::path::PathBuf {
    unique_named(dir, &format!("{base}_stack"))
}

fn unique_named(dir: &Path, stem: &str) -> std::path::PathBuf {
    let taken = |s: &str| ["fits", "fit", "tif"].iter().any(|e| dir.join(format!("{s}.{e}")).exists());
    if !taken(stem) {
        return dir.join(format!("{stem}.fits"));
    }
    (2..).map(|n| format!("{stem}-{n}")).find(|s| !taken(s)).map(|s| dir.join(format!("{s}.fits"))).unwrap()
}

/// A FITS image's samples as f32, planes first (`[plane][row][col]`, rows as stored), and its size.
pub(crate) fn read_fits_f32(path: &Path) -> Result<(Vec<f32>, u32, u32, u32), String> {
    let h = read_header(path)?;
    let num = |k: &str| h.get(k).and_then(|v| v.parse::<f64>().ok());
    let bitpix = num("BITPIX").ok_or("no BITPIX")? as i32;
    let w = num("NAXIS1").ok_or("no NAXIS1")? as u32;
    let ht = num("NAXIS2").ok_or("no NAXIS2")? as u32;
    let planes = if num("NAXIS").unwrap_or(2.0) as u32 >= 3 { num("NAXIS3").unwrap_or(1.0) as u32 } else { 1 };
    let (bzero, bscale) = (num("BZERO").unwrap_or(0.0), num("BSCALE").unwrap_or(1.0));
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    // The data start after the header's last block: find the END card's block.
    let mut start = 0;
    'blocks: for b in (0..bytes.len()).step_by(BLOCK) {
        for c in (b..(b + BLOCK).min(bytes.len())).step_by(CARD) {
            if bytes.get(c..c + 3) == Some(b"END") && bytes.get(c + 3..c + 8).map_or(true, |r| r.iter().all(|&x| x == b' ')) {
                start = b + BLOCK;
                break 'blocks;
            }
        }
    }
    let n = (w * ht * planes) as usize;
    let size = (bitpix.unsigned_abs() / 8) as usize;
    let data = bytes.get(start..start + n * size).ok_or("FITS data cut short")?;
    let v: Vec<f32> = match bitpix {
        -32 => data.chunks_exact(4).map(|c| f32::from_be_bytes([c[0], c[1], c[2], c[3]])).collect(),
        -64 => data.chunks_exact(8).map(|c| f64::from_be_bytes(c.try_into().unwrap()) as f32).collect(),
        16 => data.chunks_exact(2).map(|c| i16::from_be_bytes([c[0], c[1]]) as f32).collect(),
        32 => data.chunks_exact(4).map(|c| i32::from_be_bytes([c[0], c[1], c[2], c[3]]) as f32).collect(),
        other => return Err(format!("BITPIX {other} not supported")),
    };
    let v = if bzero != 0.0 || bscale != 1.0 { v.into_iter().map(|x| (x as f64 * bscale + bzero) as f32).collect() } else { v };
    Ok((v, w, ht, planes))
}

/// The stack as a 32-bit float linear RGB TIFF, upright (FITS stores the bottom row first).
// Stacks were 32-bit TIFFs until 3 Dec (now FITS); kept for the tests and any later TIFF export.
#[allow(dead_code)]
pub(crate) fn write_float_tiff(path: &Path, v: &[f32], w: u32, h: u32, planes: u32) -> Result<(), String> {
    use tiff::encoder::{colortype::RGB32Float, TiffEncoder};
    let plane = (w * h) as usize;
    // Float TIFFs are read as 0 to 1 (white = 1): a stack of 16-bit frames comes back in camera
    // units (0 to 65535), so it's scaled down; one already on 0 to 1 is left as it is.
    let peak = v.iter().copied().filter(|x| x.is_finite()).fold(0f32, f32::max);
    let scale = if peak > 1.5 { 1.0 / 65535f32.max(peak) } else { 1.0 };
    let mut rgb = vec![0f32; plane * 3];
    for y in 0..h as usize {
        let src_row = h as usize - 1 - y;
        for x in 0..w as usize {
            for c in 0..3 {
                let p = if planes >= 3 { c } else { 0 };
                let s = v[p * plane + src_row * w as usize + x];
                rgb[(y * w as usize + x) * 3 + c] = if s.is_finite() { (s * scale).max(0.0) } else { 0.0 };
            }
        }
    }
    let file = std::io::BufWriter::new(File::create(path).map_err(|e| e.to_string())?);
    let mut enc = TiffEncoder::new(file).map_err(|e| e.to_string())?;
    enc.write_image::<RGB32Float>(w, h, &rgb).map_err(|e| e.to_string())?;
    Ok(())
}

/// A small, stretched colour JPEG of one raw frame for the stacking animation: 2×2 Bayer cells
/// (pattern from BAYERPAT) averaged into colour pixels, then boxed down to about 320 px on the long
/// edge, background set dark grey and the rest lifted with an asinh curve. Upright, as the TIFF.
fn frame_small(path: &Path) -> Option<(Vec<f32>, usize, usize)> {
    let h = read_header(path).ok()?;
    let top_down = crate::stretch::rows_top_down(path);
    let (v, w, ht, planes) = read_fits_f32(path).ok()?;
    let (w, ht) = (w as usize, ht as usize);
    let pat = h.get("BAYERPAT").map(|p| p.trim().to_ascii_uppercase()).filter(|p| p.len() == 4);
    // Cell size: 2 for a Bayer frame (one colour pixel per 2×2), then a box factor to ~320 px.
    let cell = if pat.is_some() && planes == 1 { 2 } else { 1 };
    let long = w.max(ht) / cell;
    let k = (long / 320).max(1);
    let step = cell * k;
    let (tw, th) = (w / step, ht / step);
    if tw == 0 || th == 0 {
        return None;
    }
    let plane = w * ht;
    let mut rgb = vec![0f32; tw * th * 3];
    for ty in 0..th {
        for tx in 0..tw {
            let mut acc = [0f32; 3];
            let mut n = [0f32; 3];
            for by in 0..k {
                for bx in 0..k {
                    let (x0, y0) = ((tx * k + bx) * cell, (ty * k + by) * cell);
                    match (&pat, planes) {
                        (Some(p), 1) => {
                            for (i, ch) in p.chars().enumerate() {
                                let (dx, dy) = (i % 2, i / 2);
                                let c = match ch { 'R' => 0, 'G' => 1, _ => 2 };
                                acc[c] += v[(y0 + dy) * w + x0 + dx];
                                n[c] += 1.0;
                            }
                        }
                        (_, pl) if pl >= 3 => {
                            for c in 0..3 {
                                acc[c] += v[c * plane + y0 * w + x0];
                                n[c] += 1.0;
                            }
                        }
                        _ => {
                            let g = v[y0 * w + x0];
                            for c in 0..3 {
                                acc[c] += g;
                                n[c] += 1.0;
                            }
                        }
                    }
                }
            }
            // FITS stores the bottom row first (a Seestar the top row first): placed so the picture is upright.
            let o = ((if top_down { ty } else { th - 1 - ty }) * tw + tx) * 3;
            for c in 0..3 {
                rgb[o + c] = acc[c] / n[c].max(1.0);
            }
        }
    }
    Some((rgb, tw, th))
}

fn channel_medians(rgb: &[f32]) -> [f32; 3] {
    let mut meds = [0f32; 3];
    for (c, m) in meds.iter_mut().enumerate() {
        let mut ch: Vec<f32> = rgb.iter().skip(c).step_by(3).copied().collect();
        if ch.is_empty() {
            continue;
        }
        let mid = ch.len() / 2;
        *m = *ch.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1;
    }
    meds
}

/// A small linear RGB picture stretched for the screen, as a JPEG data: URL (320 px long edge).
fn stretch_data_url(rgb: &[f32], tw: usize, th: usize, kk: f32) -> Option<String> {
    stretch_data_url_at(rgb, tw, th, kk, 320)
}

/// A linear RGB picture stretched for the screen: each channel's background taken off and its own
/// white point (so the preview comes out neutral, not green or orange: Chris, 30 Nov "neutralise the
/// preview"), then an asinh curve of strength `kk`; a JPEG data: URL, `max` px on the long edge.
/// A quick look only: the real colour fix is Stretch's.
fn stretch_data_url_at(rgb: &[f32], tw: usize, th: usize, kk: f32, max: u32) -> Option<String> {
    let meds = channel_medians(rgb);
    let mut white = [1e-6f32; 3];
    for (c, wv) in white.iter_mut().enumerate() {
        let mut ch: Vec<f32> = rgb.iter().skip(c).step_by(3).map(|v| v - meds[c]).collect();
        let at = ((ch.len() as f32 * 0.998) as usize).min(ch.len().saturating_sub(1));
        let v = *ch.select_nth_unstable_by(at, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1;
        *wv = v.max(1e-6);
    }
    let out: Vec<u8> = rgb
        .iter()
        .enumerate()
        .map(|(i, px)| {
            let x = ((px - meds[i % 3]) / white[i % 3]).max(0.0);
            let y = 0.08 + 0.92 * ((kk * x).asinh() / kk.asinh()).min(1.0);
            (y * 255.0) as u8
        })
        .collect();
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(tw as u32, th as u32, out)?);
    crate::preview::make_thumb_base64_at(&img, 1, max, if max > 400 { 85 } else { 75 }).ok().map(|(b, _, _)| b)
}

/// The finished stack boxed down to about `target` px on the long edge, upright (FITS rows flipped),
/// linear RGB (a mono stack is copied to all three).
/// `top_down`: the file's first row is the picture's top (a Seestar's FITS, `ROWORDER = 'TOP-DOWN'`);
/// otherwise the FITS standard's bottom row first.
pub(crate) fn stack_small(v: &[f32], w: usize, h: usize, planes: usize, target: usize, top_down: bool) -> (Vec<f32>, usize, usize) {
    let k = (w.max(h) / target).max(1);
    let (tw, th) = (w / k, h / k);
    let plane = w * h;
    let mut rgb = vec![0f32; tw * th * 3];
    for ty in 0..th {
        for tx in 0..tw {
            let o = ((if top_down { ty } else { th - 1 - ty }) * tw + tx) * 3;
            for c in 0..3 {
                let pl = if planes >= 3 { c } else { 0 };
                let mut acc = 0f32;
                for by in 0..k {
                    for bx in 0..k {
                        acc += v[pl * plane + (ty * k + by) * w + tx * k + bx];
                    }
                }
                rgb[o + c] = acc / (k * k) as f32;
            }
        }
    }
    (rgb, tw, th)
}

#[cfg(test)]
fn frame_thumb(path: &Path) -> Option<String> {
    let (rgb, tw, th) = frame_small(path)?;
    stretch_data_url(&rgb, tw, th, 25.0)
}

/// Stars in a small luminance picture: compact bright spots by local contrast (a 3×3 sum against the
/// ring 4–5 px out, so gradients and nebulosity don't count), above 5 σ of the background, local
/// maxima at least 3 px apart, brightest `n`.
fn small_stars(lum: &[f32], w: usize, h: usize, n: usize) -> Vec<(f32, f32)> {
    if w < 14 || h < 14 {
        return Vec::new();
    }
    let at = |x: usize, y: usize| lum[y * w + x];
    let mut score = vec![0f32; w * h];
    for y in 5..h - 5 {
        for x in 5..w - 5 {
            let mut b = 0f32;
            for dy in 0..3 {
                for dx in 0..3 {
                    b += at(x + dx - 1, y + dy - 1);
                }
            }
            let (mut r, mut rn) = (0f32, 0f32);
            for dy in 0..11 {
                for dx in 0..11 {
                    let (ox, oy) = (dx as i32 - 5, dy as i32 - 5);
                    if ox.abs().max(oy.abs()) >= 4 {
                        r += at((x as i32 + ox) as usize, (y as i32 + oy) as usize);
                        rn += 1.0;
                    }
                }
            }
            score[y * w + x] = b - r / rn * 9.0;
        }
    }
    // Background noise of the score (median absolute value), so the threshold follows the frame.
    let mut abs: Vec<f32> = score.iter().map(|v| v.abs()).filter(|v| *v > 0.0).collect();
    if abs.is_empty() {
        return Vec::new();
    }
    let mid = abs.len() / 2;
    let mad = *abs.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1;
    let thr = mad * 1.4826 * 5.0;
    let mut peaks: Vec<(f32, usize, usize)> = Vec::new();
    for y in 6..h - 6 {
        for x in 6..w - 6 {
            let s = score[y * w + x];
            if s <= thr {
                continue;
            }
            let mut top = true;
            'n: for dy in 0..3 {
                for dx in 0..3 {
                    if (dx, dy) != (1, 1) && score[(y + dy - 1) * w + x + dx - 1] > s {
                        top = false;
                        break 'n;
                    }
                }
            }
            if top {
                peaks.push((s, x, y));
            }
        }
    }
    peaks.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (_, x, y) in peaks {
        let (fx, fy) = (x as f32, y as f32);
        if out.iter().all(|(u, v)| (u - fx).abs() >= 3.0 || (v - fy).abs() >= 3.0) {
            out.push((fx, fy));
            if out.len() >= n {
                break;
            }
        }
    }
    out
}

/// The rotation + shift taking `cur`'s stars onto `refs` ([cos, sin, tx, ty]: X = c·x − s·y + tx,
/// Y = s·x + c·y + ty): votes every star pair's offset at each trial angle (±5° about the centre, as
/// a field turns), keeps the offset most pairs agree on, then refines it on the stars within 1.5 px.
/// None when fewer than 6 agree (cloud, too few stars).
fn match_small(refs: &[(f32, f32)], cur: &[(f32, f32)], w: usize, h: usize) -> Option<([f32; 4], Vec<usize>)> {
    if refs.len() < 6 || cur.len() < 6 {
        return None;
    }
    let (cxp, cyp) = (w as f32 / 2.0, h as f32 / 2.0);
    let lim = w.max(h) as f32 * 0.35;
    let mut best: Option<(usize, f32, f32, f32)> = None;
    let mut votes: std::collections::HashMap<(i32, i32), usize> = std::collections::HashMap::new();
    for step in -25..=25 {
        let ang = (step as f32 * 0.2).to_radians();
        let (s, c) = ang.sin_cos();
        let rot: Vec<(f32, f32)> = cur.iter().map(|(x, y)| (c * (x - cxp) - s * (y - cyp) + cxp, s * (x - cxp) + c * (y - cyp) + cyp)).collect();
        votes.clear();
        for (rx, ry) in refs {
            for (qx, qy) in &rot {
                let (dx, dy) = (rx - qx, ry - qy);
                if dx.abs() < lim && dy.abs() < lim {
                    *votes.entry((dx.round() as i32, dy.round() as i32)).or_default() += 1;
                }
            }
        }
        // A star's offset can fall either side of a bin edge: count each bin with its neighbours.
        for (&(bx, by), _) in votes.iter() {
            let mut n = 0;
            for oy in -1..=1 {
                for ox in -1..=1 {
                    n += votes.get(&(bx + ox, by + oy)).copied().unwrap_or(0);
                }
            }
            if best.map_or(true, |b| n > b.0) {
                best = Some((n, ang, bx as f32, by as f32));
            }
        }
    }
    let (_, ang, mut dx, mut dy) = best?;
    let (s, c) = ang.sin_cos();
    let rot: Vec<(f32, f32)> = cur.iter().map(|(x, y)| (c * (x - cxp) - s * (y - cyp) + cxp, s * (x - cxp) + c * (y - cyp) + cyp)).collect();
    let mut inliers: Vec<usize> = Vec::new();
    for _ in 0..2 {
        let (mut sx, mut sy) = (0f32, 0f32);
        inliers.clear();
        for (i, (qx, qy)) in rot.iter().enumerate() {
            if let Some((rx, ry)) = refs.iter().find(|(rx, ry)| (rx - qx - dx).abs() < 1.5 && (ry - qy - dy).abs() < 1.5) {
                sx += rx - qx;
                sy += ry - qy;
                inliers.push(i);
            }
        }
        if inliers.is_empty() {
            return None;
        }
        dx = sx / inliers.len() as f32;
        dy = sy / inliers.len() as f32;
    }
    if inliers.len() < 6 {
        return None;
    }
    // Rotation about the centre plus the offset, written about the origin.
    let tx = cxp - (c * cxp - s * cyp) + dx;
    let ty = cyp - (s * cxp + c * cyp) + dy;
    Some(([c, s, tx, ty], inliers))
}

/// The live preview behind the tunnel animation: frames lined up on the first by their own stars and
/// averaged in floating point (background taken off each, so nights with different sky levels mix),
/// re-stretched after each one, so the noise visibly drops as the stack deepens. A preview only:
/// seiza's result replaces it when done.
#[derive(Default)]
struct LiveStack {
    w: usize,
    h: usize,
    sum: Vec<f32>,
    weight: Vec<f32>,
    refs: Option<Vec<(f32, f32)>>,
    added: usize,
}

/// One frame added to the live preview: the new preview, where the frame landed on it (its corners,
/// as fractions of the preview, clockwise from top left) and the stars that matched (fractions of the frame).
struct LiveAdd {
    url: String,
    corners: Vec<[f32; 2]>,
    stars: Vec<[f32; 2]>,
}

impl LiveStack {
    /// Adds a frame; None when it couldn't be lined up.
    fn add(&mut self, rgb: &[f32], w: usize, h: usize) -> Option<LiveAdd> {
        if self.sum.is_empty() {
            self.w = w;
            self.h = h;
            self.sum = vec![0.0; w * h * 3];
            self.weight = vec![0.0; w * h];
        }
        if (w, h) != (self.w, self.h) {
            return None;
        }
        let meds = channel_medians(rgb);
        let flat: Vec<f32> = rgb.iter().enumerate().map(|(i, v)| v - meds[i % 3]).collect();
        let lum: Vec<f32> = flat.chunks_exact(3).map(|p| p[0] + p[1] + p[2]).collect();
        let stars = small_stars(&lum, w, h, 40);
        let (m, matched) = match &self.refs {
            None => {
                if stars.len() < 6 {
                    return None;
                }
                self.refs = Some(stars.clone());
                ([1.0, 0.0, 0.0, 0.0], (0..stars.len()).collect())
            }
            Some(r) => match_small(r, &stars, w, h)?,
        };
        let [c, s, tx, ty] = m;
        // Each preview pixel (X, Y) takes the frame at the inverse transform, bilinear.
        for yy in 0..h {
            for xx in 0..w {
                let (gx, gy) = (xx as f32 - tx, yy as f32 - ty);
                let (x, y) = (c * gx + s * gy, -s * gx + c * gy);
                if x < 0.0 || y < 0.0 || x >= (w - 1) as f32 || y >= (h - 1) as f32 {
                    continue;
                }
                let (x0, y0) = (x as usize, y as usize);
                let (fx, fy) = (x - x0 as f32, y - y0 as f32);
                let o = yy * w + xx;
                for ch in 0..3 {
                    let p = |px: usize, py: usize| flat[(py * w + px) * 3 + ch];
                    let v = (p(x0, y0) * (1.0 - fx) + p(x0 + 1, y0) * fx) * (1.0 - fy) + (p(x0, y0 + 1) * (1.0 - fx) + p(x0 + 1, y0 + 1) * fx) * fy;
                    self.sum[o * 3 + ch] += v;
                }
                self.weight[o] += 1.0;
            }
        }
        self.added += 1;
        let avg: Vec<f32> = self.sum.iter().enumerate().map(|(i, v)| v / self.weight[i / 3].max(1.0)).collect();
        // A stronger stretch as the stack deepens and the noise drops.
        let kk = 25.0 + (self.added as f32).sqrt() * 6.0;
        let url = stretch_data_url(&avg, w, h, kk.min(120.0))?;
        let (fw, fh) = (w as f32, h as f32);
        let corners = [(0.0, 0.0), (fw, 0.0), (fw, fh), (0.0, fh)].iter().map(|(x, y)| [(c * x - s * y + tx) / fw, (s * x + c * y + ty) / fh]).collect();
        let stars = matched.iter().map(|&i| [stars[i].0 / fw, stars[i].1 / fh]).collect();
        Some(LiveAdd { url, corners, stars })
    }
}

/// Stack a Seestar `_sub` folder (or any folder of FITS lights) with seiza.
/// `method`: "sigma" (weighted, outliers and trails rejected: the default), "average" (no
/// rejection) or "median" (seiza has no median: sigma clipping at 2.0 stands in).
#[tauri::command]
pub async fn astro_stack(
    app: tauri::AppHandle,
    folder: String,
    method: String,
    sigma_low: f64,
    sigma_high: f64,
    keep_best: f64,
) -> Result<StackResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app2 = app.clone();
        run_stack(
            Path::new(&folder),
            &method,
            sigma_low,
            sigma_high,
            keep_best,
            &mut |p| {
                let _ = app.emit("astro-stack", p);
            },
            Some(Box::new(move |f| {
                let _ = app2.emit("astro-stack-refine", f);
            })),
        )
    })
        .await
        .map_err(|e| e.to_string())?
}

/// One row of a manual stack (Stack's rows: Lights, Ha, …): its frames' folder and calibration folders.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualRow {
    /// The file's name ending: "stack" for the main lights (`<shoot>_stack.tif`), else the filter ("Ha").
    pub name: String,
    pub lights: String,
    pub darks: Option<String>,
    pub flats: Option<String>,
    pub bias: Option<String>,
    /// What the row is, from the capture picked (Chris, 15 Dec): "HO" / "SO" for the dual-band rows, "broadband"
    /// for colour rows, the filter ("Ha", "OIII", "SII", "L", "R", "G", "B") for mono rows. Written into the
    /// stack's header (`RO_LINE`).
    #[serde(default)]
    pub line: Option<String>,
}

/// A calibration master: built from a folder of raw FITS frames (`seiza master bias|dark|flat`), or, when the box
/// holds a master made already (one file: Chris, 8 Dec, "1 dark, 1 bias if they've been prestacked"), that file as it
/// is, checked against the lights first.
fn build_master(kind: &str, picked: &str, out: &Path, bias: Option<&Path>, lights: &FrameInfo) -> Result<std::path::PathBuf, String> {
    let frames = frame_paths(Path::new(picked))?;
    if frames.len() < 2 {
        let master = single_master(kind, Path::new(picked))?;
        check_master(kind, &master, lights)?;
        return Ok(master);
    }
    let mut cmd = seiza_command();
    // seiza's own scratch (a flat master's: ~0.5 GB for 17 frames of 10 MP) in the masters' folder, which
    // `scratch_home` put where there's room, not in the system temp folder regardless.
    if let Some(dir) = out.parent() {
        for k in ["TMPDIR", "TMP", "TEMP"] {
            cmd.env(k, dir);
        }
    }
    cmd.arg("master").arg(kind).arg("--output").arg(out);
    if let Some(b) = bias {
        cmd.arg("--bias").arg(b);
    }
    cmd.args(&frames);
    let o = cmd.output().map_err(|e| format!("couldn't start seiza ({e})"))?;
    if !o.status.success() {
        let msg = String::from_utf8_lossy(&o.stderr).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("stopped").to_string();
        return Err(format!("master {kind}: {msg}"));
    }
    Ok(out.to_path_buf())
}

/// The one master in a box: the FITS file picked, or the only FITS file in the picked folder.
fn single_master(kind: &str, picked: &Path) -> Result<std::path::PathBuf, String> {
    if picked.is_file() && is_fits(picked) {
        return Ok(picked.to_path_buf());
    }
    let folder = folder_of(picked);
    let fits: Vec<std::path::PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_fits(p))
        .collect();
    match fits.len() {
        1 => Ok(fits[0].clone()),
        0 => Err(format!("{kind}: no FITS file in {}", folder.display())),
        n => Err(format!("{kind}: {} holds {n} FITS files but not 2 raw frames to build a master from; pick a folder of raw {kind} frames, or the one master file", folder.display())),
    }
}

/// A ready-made master must match the lights: the same size, and raw (one plane) when the lights are raw colour.
fn check_master(kind: &str, master: &Path, lights: &FrameInfo) -> Result<(), String> {
    let m = frame_info(master)?;
    let name = master.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if let (Some(mw), Some(mh), Some(lw), Some(lh)) = (m.width, m.height, lights.width, lights.height) {
        if (mw, mh) != (lw, lh) {
            return Err(format!("{kind}: the master {name} is {mw}×{mh} but the lights are {lw}×{lh}; it has to come from the same camera at the same size"));
        }
    }
    if lights.axes.map_or(true, |a| a == 2) && m.axes.is_some_and(|a| a >= 3) {
        return Err(format!("{kind}: the master {name} is already in colour (3 planes) but the lights are raw (1 plane); use a master made from raw frames"));
    }
    Ok(())
}

/**
 * A manual stack (your own camera: Colour, Colour + Ha, …): each row's calibration masters built
 * (bias, then dark and flat with the bias), its lights stacked with them; every row after the first
 * aligned to the first row's reference frame (`--reference-image`), so all the stacks share one grid
 * and line up pixel for pixel in Stretch (Chris, 1 Dec: Colour + Ha arrives as a pair). Saved in
 * `root` as `<shoot>_stack.tif`, `<shoot>_Ha.tif`, …; the results in row order.
 */
/// A smart telescope's frames folder: a Seestar's `<target>_sub`.
pub(crate) fn is_sub_folder(dir: &Path) -> bool {
    dir.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase().ends_with("_sub")).unwrap_or(false)
}

#[allow(clippy::too_many_arguments)]
fn run_manual(
    root: &Path,
    rows: &[ManualRow],
    method: &str,
    sigma_low: f64,
    sigma_high: f64,
    keep_best: f64,
    progress: &mut dyn FnMut(StackProgress),
    refine: std::sync::Arc<dyn Fn(f32) + Send + Sync>,
) -> Result<Vec<StackResult>, String> {
    let shoot = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "stack".into());
    // The stacks in their own "<shoot>_stacked" folder (Chris, 3 Dec).
    let stacked = root.join(format!("{shoot}_stacked"));
    std::fs::create_dir_all(&stacked).map_err(|e| format!("couldn't make {}: {e}", stacked.display()))?;
    let root = stacked.as_path();
    let first = rows.first().map(|r| frame_paths(Path::new(&r.lights))).transpose()?.unwrap_or_default();
    let tmp = scratch_home(&root.join("sidecars"), &first).join(format!("rapidone-masters-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    // Gone afterwards, also when a row fails or the run is cancelled (the masters are ~40 MB each).
    let _masters_gone = RemoveOnDrop(tmp.clone());
    // Camera RAW frames made into FITS for this run: gone afterwards, whether it worked or not.
    let raw_cache = root.join("sidecars").join(format!("raw-frames-{}", std::process::id()));
    let _gone = RemoveOnDrop(raw_cache.clone());
    let mut results = Vec::new();
    let mut reference: Option<String> = None;
    for (i, row) in rows.iter().enumerate() {
        let frames = frame_paths(Path::new(&row.lights))?;
        if frames.is_empty() {
            return Err(format!("{}: no FITS or camera RAW frames in {}", row.name, row.lights));
        }
        let total = frames.len();
        let say = move |progress: &mut dyn FnMut(StackProgress), text: String| {
            progress(StackProgress { kind: "info".into(), file: None, text, accepted: 0, rejected: 0, total, thumb: None, stack: None, landed: None, matched: None })
        };
        let mut extra: Vec<std::ffi::OsString> = Vec::new();
        // Camera RAW lights (astroraw.rs): made into FITS in a scratch folder with their calibration, then as any other.
        let raw = crate::astroraw::is_camera_raw(&frames[0]);
        let frames = if raw {
            let (f, e) = prepare_raw_row(row, i, frames, &raw_cache, &tmp, progress)?;
            extra = e;
            f
        } else {
            frames
        };
        let light_info = frame_info(&frames[0])?;
        let bias = match row.bias.as_ref().filter(|_| !raw) {
            Some(b) => {
                say(progress, format!("{}: the master bias", row.name));
                Some(build_master("bias", b, &tmp.join(format!("{i}_bias.fits")), None, &light_info)?)
            }
            None => None,
        };
        if let Some(d) = row.darks.as_ref().filter(|_| !raw) {
            say(progress, format!("{}: the master dark", row.name));
            let m = build_master("dark", d, &tmp.join(format!("{i}_dark.fits")), bias.as_deref(), &light_info)?;
            extra.push("--dark".into());
            extra.push(m.into_os_string());
        }
        if let Some(f) = row.flats.as_ref().filter(|_| !raw) {
            say(progress, format!("{}: the master flat", row.name));
            let m = build_master("flat", f, &tmp.join(format!("{i}_flat.fits")), bias.as_deref(), &light_info)?;
            extra.push("--flat".into());
            extra.push(m.into_os_string());
        }
        if let Some(b) = &bias {
            extra.push("--bias".into());
            extra.push(b.clone().into_os_string());
        }
        if let Some(r) = &reference {
            extra.push("--reference-image".into());
            extra.push(r.into());
        }
        let tif = if row.name == "stack" { unique_stack_path(root, &shoot) } else {
            unique_named(root, &format!("{shoot}_{}", row.name))
        };
        say(progress, format!("{}: stacking {} frames", row.name, frames.len()));
        let r = stack_core(frames, root, tif, extra, method, sigma_low, sigma_high, keep_best, progress, {
            let r2 = refine.clone();
            Some(Box::new(move |f| r2(f)))
        })?;
        if let Some(line) = row.line.as_deref().filter(|l| !l.trim().is_empty()) {
            if let Err(e) = stamp_stack_line(Path::new(&r.tif), line.trim()) {
                eprintln!("Stack: couldn't note the filter ({line}) in {}: {e}", r.tif);
            }
        }
        if i == 0 {
            // The first row's reference frame becomes everyone's grid.
            reference = std::fs::read_to_string(&r.report)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v.get("reference").and_then(|x| x.get("path")).and_then(|x| x.as_str()).map(String::from));
        }
        results.push(r);
    }
    let _ = std::fs::remove_dir_all(&tmp);
    // Dual-band SHO (Chris, 15 Dec: "build it anyway"): the HO and SO stacks, on one grid already (every row lines
    // up to the first's reference), are also saved as one SHO file laid out as a Draco's (`write_dwarf_sho`),
    // which Stretch opens as SHO; it comes first, so Stack's "Stretch it" opens it. The two stacks stay, for
    // Import and merge.
    let line_of = |want: &str| rows.iter().zip(&results).find(|(r, _)| r.line.as_deref().is_some_and(|l| l.trim().eq_ignore_ascii_case(want))).map(|(_, res)| res.clone());
    if let (Some(ho), Some(so)) = (line_of("HO"), line_of("SO")) {
        // If they can't go together (sizes differ), the two stacks are still there: the run isn't failed for it.
        let sho = unique_named(root, &format!("{shoot}_SHO"));
        match write_dwarf_sho(Path::new(&ho.tif), Path::new(&so.tif), &sho) {
            Ok(()) => {
                if let Err(e) = crate::stretch::stamp_sho_sources(&sho, &ho.tif, &so.tif) {
                    eprintln!("Stack: couldn't note the SHO file's stacks: {e}");
                }
                results.insert(
                    0,
                    StackResult { tif: sho.to_string_lossy().to_string(), accepted: ho.accepted + so.accepted, rejected: ho.rejected + so.rejected, seconds: ho.seconds + so.seconds, ..ho },
                )
            }
            Err(e) => {
                let _ = std::fs::remove_file(&sho);
                eprintln!("Stack: couldn't put the HO and SO stacks together as SHO: {e}");
            }
        }
    }
    Ok(results)
}

/// Where a run's scratch goes: the system's temp folder, or `sidecars` (beside the stack) when the temp folder
/// hasn't the room (free space, under any user quota) for ~12 bytes per pixel per frame and 1 GB more.
fn scratch_home(sidecars: &Path, frames: &[std::path::PathBuf]) -> std::path::PathBuf {
    let px = frames.first().and_then(|f| {
        if crate::astroraw::is_camera_raw(f) {
            crate::astroraw::raw_meta(f).ok().map(|m| m.width as u64 * m.height as u64)
        } else {
            frame_info(f).ok().and_then(|i| Some(i.width? as u64 * i.height? as u64))
        }
    });
    let need = px.unwrap_or(0) * 12 * frames.len() as u64 + 1_000_000_000;
    let sys = std::env::temp_dir();
    match crate::astroraw::free_space(&sys) {
        Some(free) if free < need => sidecars.to_path_buf(),
        _ => sys,
    }
}

/// A scratch folder removed when this goes out of scope (also on an error or a cancel).
struct RemoveOnDrop(std::path::PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The camera RAW files a calibration box holds: its folder's RAW files (a picked file stands for its folder, as
/// for FITS). A box of FITS masters with RAW lights is refused: they'd be on another scale (the camera's black level
/// still in) than the lights made here.
fn raw_calibration(kind: &str, picked: Option<&String>) -> Result<Vec<std::path::PathBuf>, String> {
    let Some(p) = picked else { return Ok(Vec::new()) };
    let folder = folder_of(Path::new(p));
    let sum = summarise_folder(folder)?;
    let raws = crate::astroraw::raws_in(Path::new(&sum.scanned));
    if raws.is_empty() {
        return Err(format!(
            "{kind}: no camera RAW files in {}. With camera RAW lights, the {kind} have to be the camera's RAW files too (not FITS masters made elsewhere)",
            folder.display()
        ));
    }
    Ok(raws)
}

/**
 * A row of camera RAW lights made ready for seiza (astroraw.rs), in `cache` (deleted after the run):
 * Bayer: every light and calibration frame as the sensor's mosaic, the masters built by seiza as for any colour
 * camera; X-Trans: our own masters and calibration on the mosaic, then each light demosaiced to colour. Gives the
 * lights' FITS and seiza's calibration arguments.
 */
fn prepare_raw_row(
    row: &ManualRow,
    i: usize,
    raws: Vec<std::path::PathBuf>,
    cache: &Path,
    tmp: &Path,
    progress: &mut dyn FnMut(StackProgress),
) -> Result<(Vec<std::path::PathBuf>, Vec<std::ffi::OsString>), String> {
    use crate::astroraw::{self, Sensor};
    let total = raws.len();
    let meta = astroraw::raw_meta(&raws[0])?;
    let darks = raw_calibration("darks", row.darks.as_ref())?;
    let flats = raw_calibration("flats", row.flats.as_ref())?;
    let bias = raw_calibration("bias", row.bias.as_ref())?;
    let all = raws.len() + darks.len() + flats.len() + bias.len();
    std::fs::create_dir_all(cache).map_err(|e| format!("couldn't make {}: {e}", cache.display()))?;
    std::fs::create_dir_all(tmp).map_err(|e| format!("couldn't make {}: {e}", tmp.display()))?;
    astroraw::check_space(cache, raws.len(), &meta)?;
    let name = row.name.clone();
    // Progress from the converting threads: the newest line, sent on from here between steps.
    let line = std::sync::Arc::new(Mutex::new(None::<String>));
    let tell = |progress: &mut dyn FnMut(StackProgress), text: String| {
        progress(StackProgress { kind: "reading".into(), file: None, text, accepted: 0, rejected: 0, total, thumb: None, stack: None, landed: None, matched: None })
    };
    // Runs `job` on a thread of its own while its lines reach the screen.
    fn with_lines<T: Send>(
        line: &std::sync::Arc<Mutex<Option<String>>>,
        progress: &mut dyn FnMut(StackProgress),
        total: usize,
        job: impl FnOnce() -> T + Send,
    ) -> T {
        std::thread::scope(|sc| {
            let h = sc.spawn(job);
            while !h.is_finished() {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if let Some(t) = line.lock().ok().and_then(|mut g| g.take()) {
                    progress(StackProgress { kind: "reading".into(), file: None, text: t, accepted: 0, rejected: 0, total, thumb: None, stack: None, landed: None, matched: None });
                }
            }
            h.join().expect("RAW thread")
        })
    }
    let row_dir = cache.join(format!("{i}"));
    match meta.sensor.clone() {
        Some(Sensor::Bayer(_)) => {
            tell(progress, format!("{name}: reading {all} camera RAW frames ({}, Bayer)", meta.camera));
            let converted = |set: &[std::path::PathBuf], kind: &str, progress: &mut dyn FnMut(StackProgress)| -> Result<Option<std::path::PathBuf>, String> {
                if set.is_empty() {
                    return Ok(None);
                }
                let dir = row_dir.join(kind);
                let n = set.len();
                let l = line.clone();
                let kind2 = kind.to_string();
                let k = kind.to_string();
                with_lines(&line, progress, total, move || {
                    astroraw::convert_bayer(set, &dir, &k, &|d| {
                        if let Ok(mut g) = l.lock() {
                            *g = Some(format!("reading camera RAW {kind2} {d} / {n}"));
                        }
                    })
                    .map(|_| Some(dir))
                })
            };
            let lights_dir = converted(&raws, "light", progress)?.expect("lights");
            let bias_dir = converted(&bias, "bias", progress)?;
            let dark_dir = converted(&darks, "dark", progress)?;
            let flat_dir = converted(&flats, "flat", progress)?;
            let frames = fits_frame_paths(&lights_dir)?;
            let light_info = frame_info(&frames[0])?;
            let mut extra: Vec<std::ffi::OsString> = Vec::new();
            let say = |progress: &mut dyn FnMut(StackProgress), text: String| {
                progress(StackProgress { kind: "info".into(), file: None, text, accepted: 0, rejected: 0, total, thumb: None, stack: None, landed: None, matched: None })
            };
            let bias_m = match &bias_dir {
                Some(b) => {
                    say(progress, format!("{name}: the master bias"));
                    Some(build_master("bias", &b.to_string_lossy(), &tmp.join(format!("{i}_bias.fits")), None, &light_info)?)
                }
                None => None,
            };
            if let Some(d) = &dark_dir {
                say(progress, format!("{name}: the master dark"));
                let m = build_master("dark", &d.to_string_lossy(), &tmp.join(format!("{i}_dark.fits")), bias_m.as_deref(), &light_info)?;
                extra.push("--dark".into());
                extra.push(m.into_os_string());
            }
            if let Some(f) = &flat_dir {
                say(progress, format!("{name}: the master flat"));
                let m = build_master("flat", &f.to_string_lossy(), &tmp.join(format!("{i}_flat.fits")), bias_m.as_deref(), &light_info)?;
                extra.push("--flat".into());
                extra.push(m.into_os_string());
            }
            if let Some(b) = &bias_m {
                extra.push("--bias".into());
                extra.push(b.clone().into_os_string());
            }
            Ok((frames, extra))
        }
        Some(Sensor::XTrans) => {
            tell(progress, format!("{name}: reading {all} camera RAW frames ({}, X-Trans)", meta.camera));
            let first = astroraw::decode(&raws[0])?;
            let (w, h, cfa) = (first.w, first.h, first.cfa.clone());
            drop(first);
            let l = line.clone();
            let (d2, f2, b2) = (darks.clone(), flats.clone(), bias.clone());
            let cfa2 = cfa.clone();
            let mut m = with_lines(&line, progress, total, move || {
                astroraw::xtrans_masters(&d2, &f2, &b2, w, h, &cfa2, &|t| {
                    if let Ok(mut g) = l.lock() {
                        *g = Some(t);
                    }
                })
            })?;
            if darks.is_empty() {
                tell(progress, format!("{name}: finding hot pixels (no darks)"));
                let r2 = raws.clone();
                let off = m.offset.clone();
                let cfa3 = cfa.clone();
                m.hot = with_lines(&line, progress, total, move || astroraw::learn_hot(&r2, w, h, &cfa3, off.as_deref()))?;
                tell(progress, format!("{name}: {} hot pixels found", m.hot.len()));
            }
            let dir = row_dir.join("light");
            let n = raws.len();
            let l = line.clone();
            let r2 = raws.clone();
            let frames = with_lines(&line, progress, total, move || {
                astroraw::convert_xtrans(&r2, &dir, &m, w, h, &|d| {
                    if let Ok(mut g) = l.lock() {
                        *g = Some(format!("calibrating and demosaicing X-Trans {d} / {n}"));
                    }
                })
            })?;
            Ok((frames, Vec::new()))
        }
        None => Err(format!("{}: this camera's colour pattern isn't supported", raws[0].display())),
    }
}

/// Stack's manual stacking (see `run_manual`): progress as `astro-stack` events, refining as `astro-stack-refine`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn astro_stack_manual(
    app: tauri::AppHandle,
    root: String,
    rows: Vec<ManualRow>,
    method: String,
    sigma_low: f64,
    sigma_high: f64,
    keep_best: f64,
) -> Result<Vec<StackResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app2 = app.clone();
        run_manual(
            Path::new(&root),
            &rows,
            &method,
            sigma_low,
            sigma_high,
            keep_best,
            &mut |p| {
                let _ = app.emit("astro-stack", p);
            },
            std::sync::Arc::new(move |f| {
                let _ = app2.emit("astro-stack-refine", f);
            }),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// How far seiza has read through `frames` (the highest one it has open, counted from 1), from its open files
/// and mapped files in /proc (Linux; it reads eight at a time while scoring). None elsewhere or when none is open.
fn frames_open(pid: u32, index: &std::collections::HashMap<String, usize>) -> Option<usize> {
    #[cfg(target_os = "linux")]
    {
        let mut best: Option<usize> = None;
        let mut see = |p: &str| {
            if let Some(&i) = index.get(p) {
                best = Some(best.map_or(i, |b| b.max(i)));
            }
        };
        if let Ok(rd) = std::fs::read_dir(format!("/proc/{pid}/fd")) {
            for e in rd.flatten() {
                if let Ok(t) = std::fs::read_link(e.path()) {
                    see(&t.to_string_lossy());
                }
            }
        }
        if let Ok(maps) = std::fs::read_to_string(format!("/proc/{pid}/maps")) {
            for l in maps.lines() {
                // address perms offset dev inode, then the path (which may hold spaces) from its first "/".
                if let Some(i) = l.find(" /") {
                    see(l[i + 1..].trim_end());
                }
            }
        }
        best.map(|i| i + 1)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, index);
        None
    }
}

/// Stop the running stack, if any.
#[tauri::command]
pub fn astro_stack_cancel() -> bool {
    let pid = STACK_CHILD.lock().ok().and_then(|g| *g);
    match pid {
        Some(pid) => {
            #[cfg(unix)]
            {
                let _ = Command::new("kill").arg(pid.to_string()).status();
            }
            #[cfg(windows)]
            {
                let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).status();
            }
            true
        }
        None => false,
    }
}

/// A DwarfLab session folder as picked: `DWARF_RAW_…` / `Draco_RAW_…`, or the `lights` folder its frames were moved into.
fn dwarf_session(picked: &Path) -> &Path {
    let p = folder_of(picked);
    if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("lights")) {
        p.parent().unwrap_or(p)
    } else {
        p
    }
}

/// One DwarfLab frame's settings, from its header: filter, exposure (s), gain, binning, sensor temperature (°C).
#[derive(Debug, Clone, PartialEq)]
struct DwarfShot {
    filter: String,
    exposure: Option<f64>,
    gain: Option<f64>,
    binning: u32,
    temperature: Option<f64>,
}

fn dwarf_shot(frame: &Path) -> Result<DwarfShot, String> {
    let h = read_header(frame)?;
    let num = |k: &str| h.get(k).and_then(|v| v.trim().parse::<f64>().ok());
    Ok(DwarfShot {
        filter: h.get("FILTER").map(|f| f.trim().to_string()).unwrap_or_default(),
        exposure: num("EXPTIME").or_else(|| num("EXPOSURE")),
        gain: num("GAIN"),
        binning: num("XBINNING").map(|b| b as u32).unwrap_or(1),
        // A Dwarf writes DET-TEMP; others CCD-TEMP.
        temperature: num("DET-TEMP").or_else(|| num("CCD-TEMP")),
    })
}

/// A dark master in a Dwarf's `CALI_FRAME/dark/cam_*`: `dark_exp_300.000000_gain_60_bin_1_13C_stack_10.fits`
/// (exposure, gain, binning, temperature, frames it was made from).
fn dwarf_dark_name(name: &str) -> Option<(f64, f64, u32, f64, u32)> {
    let stem = name.strip_suffix(".fits").or_else(|| name.strip_suffix(".fit"))?;
    let rest = stem.strip_prefix("dark_exp_")?;
    let (exp, rest) = rest.split_once("_gain_")?;
    let (gain, rest) = rest.split_once("_bin_")?;
    let (bin, rest) = rest.split_once('_')?;
    let (temp, rest) = rest.split_once("C_stack_")?;
    Some((exp.parse().ok()?, gain.parse().ok()?, bin.parse().ok()?, temp.parse().ok()?, rest.parse().ok()?))
}

/// The furthest a dark's temperature may be from the lights' (their median) to be used.
const DWARF_DARK_MAX_DEGREES: f64 = 5.0;

/**
 * The Dwarf's own dark for these lights, from its CALI_FRAME folder: the same exposure, gain and binning, the
 * nearest temperature (within `DWARF_DARK_MAX_DEGREES`), then the most frames; the same size and raw (one plane).
 * Checked 12 Dec on a Draco's CALI_FRAME (Veil, 300 s gain 60): its darks are 16-bit raw frames in the lights'
 * own units (median 64 = the lights' pedestal, 67), with the lights' hot pixels, so they're used as they are.
 * Its flats and bias (taken at gain 2) aren't used. Ok(None) and the reason when there's no dark to use.
 */
fn dwarf_dark(cali: &Path, shot: &DwarfShot, temp: Option<f64>, lights: &FrameInfo) -> Result<Option<(std::path::PathBuf, String)>, String> {
    let (Some(exp), Some(gain)) = (shot.exposure, shot.gain) else {
        return Err("the frames don't say their exposure and gain".into());
    };
    // Picked as CALI_FRAME, or its dark folder.
    let root = folder_of(cali);
    let dark = if root.join("dark").is_dir() { root.join("dark") } else { root.to_path_buf() };
    let mut dirs = vec![dark.clone()];
    if let Ok(rd) = std::fs::read_dir(&dark) {
        let mut cams: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        cams.sort();
        dirs.extend(cams);
    }
    let mut best: Option<(f64, u32, std::path::PathBuf, f64)> = None;
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Some((de, dg, db, dt, n)) = dwarf_dark_name(&e.file_name().to_string_lossy()) else { continue };
            if (de - exp).abs() > 0.01 || (dg - gain).abs() > 0.01 || db != shot.binning {
                continue;
            }
            let off = temp.map(|t| (dt - t).abs()).unwrap_or(0.0);
            if temp.is_some() && off > DWARF_DARK_MAX_DEGREES {
                continue;
            }
            if check_master("dark", &p, lights).is_err() {
                continue;
            }
            let better = match &best {
                None => true,
                Some((bo, bn, _, _)) => off < *bo || (off == *bo && n > *bn),
            };
            if better {
                best = Some((off, n, p, dt));
            }
        }
    }
    Ok(best.map(|(_, n, p, dt)| {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        (p, format!("dark: {name} ({dt} °C, from {n} frame{})", if n == 1 { "" } else { "s" }))
    }))
}

/// What a DwarfLab session was shot through: the Astro (or VIS) filter, the HO (Ha + OIII, "Duo-Band" on a
/// DWARF 3) or the SO (SII + OIII, a Draco SHO edition's second filter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DwarfLine {
    Broadband,
    Ho,
    So,
}

impl DwarfLine {
    fn word(self) -> &'static str {
        match self {
            DwarfLine::Broadband => "Broadband",
            DwarfLine::Ho => "HO",
            DwarfLine::So => "SO",
        }
    }
    /// The switch's word ("broadband", "ho", "so"), as Stack sends it when the user set it.
    fn from_word(w: &str) -> Option<DwarfLine> {
        match w.trim().to_ascii_lowercase().as_str() {
            "broadband" => Some(DwarfLine::Broadband),
            "ho" => Some(DwarfLine::Ho),
            "so" => Some(DwarfLine::So),
            _ => None,
        }
    }
}

/// Whether `name` has `tag` as a word between underscores (or at an end): "M42_300s60_SO_20261201…".
fn has_name_tag(name: &str, tag: &str) -> bool {
    name.split(['_', '-', '.', ' ']).any(|w| w.eq_ignore_ascii_case(tag))
}

/**
 * A session's line, from its frames' FITS FILTER first, then the tag in its folder's or first frame's name
 * (Dwarflab's Draco file doc, help.dwarflab.com/docs/files-draco: frames `<target>_<exp>s<gain>_HO|SO_<time>…`).
 * Checked on real files (12 Dec): DWARF 3 FILTER 'Duo-Band' and Draco 'HO' (dual-band), Draco 'Astro' (broadband);
 * a Draco SHO file's own stack names its second image FILTER 'SO' (C 20 test file, 10 Dec). A raw SO frame's
 * FILTER has NOT been seen yet: 'SO' is taken from the Draco's stacked file and its file names.
 */
fn dwarf_line_of(session: &Path, first_frame: &Path, filter: &str) -> DwarfLine {
    let f = filter.trim().to_ascii_lowercase();
    if f == "so" {
        return DwarfLine::So;
    }
    if f == "ho" || f.contains("duo") || f.contains("dual") {
        return DwarfLine::Ho;
    }
    let names = [session.file_name(), first_frame.file_name()].into_iter().flatten().map(|n| n.to_string_lossy().to_string()).collect::<Vec<_>>();
    if names.iter().any(|n| has_name_tag(n, "SO")) {
        return DwarfLine::So;
    }
    if names.iter().any(|n| has_name_tag(n, "HO")) {
        return DwarfLine::Ho;
    }
    DwarfLine::Broadband
}

/// The `--dark` (and its exposure) for one line's sessions: the scope's own dark from CALI_FRAME (`dwarf_dark`).
fn dwarf_dark_args(
    cali: &Path,
    shots: &[&DwarfShot],
    frames: &[std::path::PathBuf],
    light_info: &FrameInfo,
    line: DwarfLine,
    progress: &mut dyn FnMut(StackProgress),
) -> Result<Vec<std::ffi::OsString>, String> {
    let total = frames.len();
    let mut say = |text: String| {
        progress(StackProgress { kind: "info".into(), file: None, text, accepted: 0, rejected: 0, total, thumb: None, stack: None, landed: None, matched: None })
    };
    let first = shots[0];
    if !shots.iter().all(|s| s.exposure == first.exposure && s.gain == first.gain && s.binning == first.binning) {
        say(format!("{}: no dark, the sessions' exposure, gain or binning differ", line.word()));
        return Ok(Vec::new());
    }
    // The lights' median temperature (every frame's header).
    let mut temps: Vec<f64> = frames.iter().filter_map(|f| dwarf_shot(f).ok().and_then(|s| s.temperature)).collect();
    temps.sort_by(|a, b| a.total_cmp(b));
    let temp = temps.get(temps.len() / 2).copied();
    let mut extra: Vec<std::ffi::OsString> = Vec::new();
    match dwarf_dark(cali, first, temp, light_info)? {
        Some((dark, note)) => {
            say(format!("{}: {note}", line.word()));
            extra.push("--dark".into());
            extra.push(dark.into_os_string());
            // The Dwarf's darks carry no EXPTIME (seiza stops: "unscaled master dark requires known … master
            // exposures", 12 Dec): the exposure its name gives, which is the lights' own.
            if let Some(e) = first.exposure {
                extra.push("--dark-exposure-seconds".into());
                extra.push(format!("{e}").into());
            }
        }
        None => say(format!(
            "{}: no matching dark in CALI_FRAME ({} s, gain {}{}), stacked without",
            line.word(),
            first.exposure.unwrap_or(0.0),
            first.gain.unwrap_or(0.0),
            temp.map(|t| format!(", {t} °C")).unwrap_or_default()
        )),
    }
    Ok(extra)
}

/**
 * The HO and SO stacks as ONE FITS laid out as a Draco's own SHO file (Stretch's `dwarf::has_so` / `sho_lines`
 * read it): the HO stack as the main image (FILTER 'HO'), the SO stack as an IMAGE extension (FILTER 'SO'), both
 * on the same grid (the SO stack is lined up to the HO stack's reference frame). The rows are kept as stored, and
 * ROWORDER says which way round they are, as Stretch reads the HO stack itself.
 */
pub(crate) fn write_dwarf_sho(ho: &Path, so: &Path, out: &Path) -> Result<(), String> {
    use std::io::Write;
    let (hv, hw, hh, hp) = read_fits_f32(ho)?;
    let (sv, sw, sh, sp) = read_fits_f32(so)?;
    if (hw, hh, hp) != (sw, sh, sp) || hp != 3 {
        return Err(format!("the HO and SO stacks don't match ({hw}×{hh}×{hp} and {sw}×{sh}×{sp}): can't put them together as SHO"));
    }
    let top_down = crate::stretch::rows_top_down(ho);
    let keep = read_header(ho).unwrap_or_default();
    let card = |k: &str, v: &str| -> Vec<u8> { format!("{:<80}", format!("{k:<8}= {v}")).into_bytes().into_iter().take(80).collect() };
    let pad = |mut b: Vec<u8>, with: u8| -> Vec<u8> {
        while !b.len().is_multiple_of(2880) {
            b.push(with);
        }
        b
    };
    let header = |first: bool, filter: &str| -> Vec<u8> {
        let mut h: Vec<u8> = Vec::new();
        if first {
            h.extend(card("SIMPLE", "T"));
        } else {
            h.extend(card("XTENSION", "'IMAGE   '"));
        }
        h.extend(card("BITPIX", "-32"));
        h.extend(card("NAXIS", "3"));
        h.extend(card("NAXIS1", &hw.to_string()));
        h.extend(card("NAXIS2", &hh.to_string()));
        h.extend(card("NAXIS3", "3"));
        if first {
            h.extend(card("EXTEND", "T"));
        } else {
            h.extend(card("PCOUNT", "0"));
            h.extend(card("GCOUNT", "1"));
        }
        h.extend(card("FILTER", &format!("'{filter}'")));
        h.extend(card("ROWORDER", if top_down { "'TOP-DOWN'" } else { "'BOTTOM-UP'" }));
        for k in ["OBJECT", "INSTRUME", "TELESCOP"] {
            if let Some(v) = keep.get(k) {
                h.extend(card(k, &format!("'{}'", v.trim().trim_matches('\'').trim())));
            }
        }
        h.extend(format!("{:<80}", "END").into_bytes());
        pad(h, b' ')
    };
    let data = |v: &[f32]| -> Vec<u8> {
        let mut b = Vec::with_capacity(v.len() * 4 + 2880);
        for x in v {
            b.extend((if x.is_finite() { *x } else { 0.0 }).to_be_bytes());
        }
        pad(b, 0)
    };
    let f = std::fs::File::create(out).map_err(|e| format!("couldn't write {}: {e}", out.display()))?;
    let mut f = std::io::BufWriter::new(f);
    for (first, filter, v) in [(true, "HO", &hv), (false, "SO", &sv)] {
        f.write_all(&header(first, filter)).map_err(|e| e.to_string())?;
        f.write_all(&data(v)).map_err(|e| e.to_string())?;
    }
    f.flush().map_err(|e| e.to_string())
}

/**
 * DwarfLab (Draco, DWARF 3) in Stack (Chris, 14 Dec: "broadband, SO and HO", "SO and HO get merged"): the picked
 * session folders' raw frames (as the scope saves them; its own stacked FITS left out), each session's line
 * (Broadband | HO | SO) from its files or as set on the Stack screen (`lines`, by session as picked). Sessions of
 * one line stack into one (other nights); HO and SO sessions together make SHO: HO stacked, SO stacked onto the HO
 * stack's grid, the two saved as one SHO file laid out as the Draco's own (`write_dwarf_sho`), which Stretch
 * opens as SHO. Broadband can't go with HO or SO. The scope's matching dark from CALI_FRAME per line, when picked.
 * One session: saved as a Seestar folder's is, `<session>/<session>_stacked`; several: in the folder they share.
 */
#[allow(clippy::too_many_arguments)]
fn run_dwarf(
    sessions: &[String],
    lines: &std::collections::HashMap<String, String>,
    cali: Option<&str>,
    method: &str,
    sigma_low: f64,
    sigma_high: f64,
    keep_best: f64,
    progress: &mut dyn FnMut(StackProgress),
    refine: Option<std::sync::Arc<dyn Fn(f32) + Send + Sync>>,
) -> Result<StackResult, String> {
    let mut dirs: Vec<(std::path::PathBuf, Option<DwarfLine>)> = Vec::new();
    for s in sessions {
        let d = dwarf_session(Path::new(s)).to_path_buf();
        if !dirs.iter().any(|(x, _)| x == &d) {
            dirs.push((d, lines.get(s).and_then(|w| DwarfLine::from_word(w))));
        }
    }
    if dirs.is_empty() {
        return Err("no DwarfLab session picked".into());
    }
    // Each session: its frames, settings and line.
    struct Session {
        frames: Vec<std::path::PathBuf>,
        shot: DwarfShot,
        line: DwarfLine,
    }
    let mut all: Vec<Session> = Vec::new();
    for (d, set) in &dirs {
        let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        // The frames the scope itself turned away (`failed_…`, Draco firmware 1.2.0.5) are left out, as its own stack does.
        let (failed, f): (Vec<_>, Vec<_>) =
            fits_frame_paths(d)?.into_iter().partition(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("failed_")));
        if !failed.is_empty() {
            progress(StackProgress {
                kind: "info".into(),
                file: None,
                text: format!("{name}: {} frame{} the scope marked failed_ left out", failed.len(), if failed.len() == 1 { "" } else { "s" }),
                accepted: 0,
                rejected: 0,
                total: f.len(),
                thumb: None,
                stack: None,
                landed: None,
                matched: None,
            });
        }
        let Some(first) = f.first() else {
            return Err(format!("{name}: no raw FITS frames in this session"));
        };
        let shot = dwarf_shot(first)?;
        let line = set.unwrap_or_else(|| dwarf_line_of(d, first, &shot.filter));
        all.push(Session { frames: f, shot, line });
    }
    let has = |l: DwarfLine| all.iter().any(|s| s.line == l);
    if has(DwarfLine::Broadband) && (has(DwarfLine::Ho) || has(DwarfLine::So)) {
        return Err("Broadband sessions can't go in the same stack as HO or SO ones: stack them one at a time".into());
    }
    if has(DwarfLine::Broadband) {
        let mut f: Vec<String> = all.iter().map(|s| s.shot.filter.to_ascii_lowercase()).collect();
        f.sort();
        f.dedup();
        if f.len() > 1 {
            return Err(format!("these sessions were shot through different filters ({}): stack one filter at a time", f.join(", ")));
        }
    }
    let out_dir = if dirs.len() == 1 {
        dirs[0].0.clone()
    } else {
        // The deepest folder every session sits in.
        let mut common = dirs[0].0.parent().unwrap_or(&dirs[0].0).to_path_buf();
        while !dirs.iter().all(|(d, _)| d.starts_with(&common)) {
            match common.parent() {
                Some(p) => common = p.to_path_buf(),
                None => break,
            }
        }
        common
    };
    let base = out_dir.file_name().map(|n| n.to_string_lossy().trim().to_string()).unwrap_or_else(|| "stack".into());
    let stacked = out_dir.join(format!("{base}_stacked"));
    std::fs::create_dir_all(&stacked).map_err(|e| format!("couldn't make {}: {e}", stacked.display()))?;
    // One line's sessions in one seiza run (lined up to `reference` when given).
    let stack_line = |line: DwarfLine, tif: std::path::PathBuf, reference: Option<&str>, progress: &mut dyn FnMut(StackProgress)| -> Result<StackResult, String> {
        let group: Vec<&Session> = all.iter().filter(|s| s.line == line).collect();
        let frames: Vec<std::path::PathBuf> = group.iter().flat_map(|s| s.frames.iter().cloned()).collect();
        let total = frames.len();
        let light_info = frame_info(&frames[0])?;
        let mut extra = match cali {
            Some(c) => dwarf_dark_args(Path::new(c), &group.iter().map(|s| &s.shot).collect::<Vec<_>>(), &frames, &light_info, line, progress)?,
            None => Vec::new(),
        };
        if let Some(r) = reference {
            extra.push("--reference-image".into());
            extra.push(r.into());
        }
        progress(StackProgress {
            kind: "info".into(),
            file: None,
            text: format!("{}: {} session{}, {total} frames", line.word(), group.len(), if group.len() == 1 { "" } else { "s" }),
            accepted: 0,
            rejected: 0,
            total,
            thumb: None,
            stack: None,
            landed: None,
            matched: None,
        });
        let r2 = refine.clone();
        let r = stack_core(frames, &stacked, tif, extra, method, sigma_low, sigma_high, keep_best, progress, r2.map(|r| Box::new(move |f| r(f)) as Box<dyn Fn(f32) + Send>))?;
        // A Broadband session says so in its stack's header (Chris, 17 Dec: Broadband only in Stretch for every
        // broadband job), as a Manual Colour row does; HO and SO stacks are left as they were.
        if line == DwarfLine::Broadband {
            if let Err(e) = stamp_stack_line(Path::new(&r.tif), "broadband") {
                eprintln!("Stack: couldn't note the filter (broadband) in {}: {e}", r.tif);
            }
        }
        Ok(r)
    };
    if !(has(DwarfLine::Ho) && has(DwarfLine::So)) {
        let line = all[0].line;
        // HO and Broadband keep the usual `<base>_stack` name; an SO stack alone says so.
        let tif = if line == DwarfLine::So { unique_named(&stacked, &format!("{base}_SO")) } else { unique_stack_path(&stacked, &base) };
        return stack_line(line, tif, None, progress);
    }
    // SHO: HO first, its reference frame the SO stack's grid, then both in one file.
    let ho = stack_line(DwarfLine::Ho, unique_named(&stacked, &format!("{base}_HO")), None, progress)?;
    let reference = std::fs::read_to_string(&ho.report)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("reference").and_then(|x| x.get("path")).and_then(|x| x.as_str()).map(String::from))
        .ok_or("the HO stack's report names no reference frame, so the SO stack can't be lined up to it")?;
    let so = stack_line(DwarfLine::So, unique_named(&stacked, &format!("{base}_SO")), Some(&reference), progress)?;
    let sho = unique_named(&stacked, &format!("{base}_SHO"));
    write_dwarf_sho(Path::new(&ho.tif), Path::new(&so.tif), &sho)?;
    Ok(StackResult {
        tif: sho.to_string_lossy().to_string(),
        report: ho.report,
        accepted: ho.accepted + so.accepted,
        rejected: ho.rejected + so.rejected,
        seconds: ho.seconds + so.seconds,
        preview_base64: ho.preview_base64,
        width: ho.width,
        height: ho.height,
    })
}

/// Stack's DwarfLab stacking (see `run_dwarf`): progress as `astro-stack` events, refining as `astro-stack-refine`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn astro_stack_dwarf(
    app: tauri::AppHandle,
    sessions: Vec<String>,
    lines: Option<std::collections::HashMap<String, String>>,
    cali: Option<String>,
    method: String,
    sigma_low: f64,
    sigma_high: f64,
    keep_best: f64,
) -> Result<StackResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app2 = app.clone();
        run_dwarf(
            &sessions,
            &lines.unwrap_or_default(),
            cali.as_deref(),
            &method,
            sigma_low,
            sigma_high,
            keep_best,
            &mut |p| {
                let _ = app.emit("astro-stack", p);
            },
            Some(std::sync::Arc::new(move |f: f32| {
                let _ = app2.emit("astro-stack-refine", f);
            }) as std::sync::Arc<dyn Fn(f32) + Send + Sync>),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

fn run_stack(
    chosen: &Path,
    method: &str,
    sigma_low: f64,
    sigma_high: f64,
    keep_best: f64,
    progress: &mut dyn FnMut(StackProgress),
    refine: Option<Box<dyn Fn(f32) + Send>>,
) -> Result<StackResult, String> {
    let frames = frame_paths(chosen)?;
    if frames.is_empty() {
        return Err("no FITS or camera RAW light frames in this folder".into());
    }
    // Saved in the chosen folder (a Seestar `_sub` folder), named after it without "_sub".
    let base = chosen.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "stack".into());
    let base = base.strip_suffix("_sub").unwrap_or(&base).trim().to_string();
    // Frames moved into a "Lights" folder: the stack goes in the shoot's folder above it, named after that.
    let in_lights = base.eq_ignore_ascii_case("lights") && chosen.parent().is_some();
    // A smart telescope's own frames folder (a Seestar's `<target>_sub`): the stacks go beside it, not inside
    // it (Chris, 9 Dec), so the frames folder holds the frames only.
    let out_dir = if in_lights || is_sub_folder(chosen) { chosen.parent().unwrap_or(chosen) } else { chosen };
    let base = if in_lights {
        out_dir.file_name().map(|n| n.to_string_lossy().to_string()).map(|n| n.strip_suffix("_sub").unwrap_or(&n).trim().to_string()).unwrap_or(base)
    } else {
        base
    };
    // Stacks in their own folder, named after the target (Chris, 3 Dec: "M 45_stacked"), beside the frames'
    // folder, so Stretch opens a folder of stacks only.
    let stacked = out_dir.join(format!("{base}_stacked"));
    std::fs::create_dir_all(&stacked).map_err(|e| format!("couldn't make {}: {e}", stacked.display()))?;
    let tif = unique_stack_path(&stacked, &base);
    if crate::astroraw::is_camera_raw(&frames[0]) {
        // Camera RAW lights with no calibration boxes (this way in has none): made into FITS first, as a manual row.
        let cache = stacked.join("sidecars").join(format!("raw-frames-{}", std::process::id()));
        let tmp = scratch_home(&stacked.join("sidecars"), &frames).join(format!("rapidone-masters-{}", std::process::id()));
        let _masters_gone = RemoveOnDrop(tmp.clone());
        let row = ManualRow { name: "stack".into(), lights: chosen.to_string_lossy().to_string(), darks: None, flats: None, bias: None, line: None };
        let _gone = RemoveOnDrop(cache.clone());
        let (f, extra) = prepare_raw_row(&row, 0, frames, &cache, &tmp, progress)?;
        return stack_core(f, &stacked, tif, extra, method, sigma_low, sigma_high, keep_best, progress, refine);
    }
    stack_core(frames, &stacked, tif, Vec::new(), method, sigma_low, sigma_high, keep_best, progress, refine)
}

/**
 * One seiza run: `frames` stacked into `tif` (32-bit float, linear) with its report in
 * `<out_dir>/sidecars/`; `extra` are more seiza arguments (calibration masters, a shared reference).
 */
#[allow(clippy::too_many_arguments)]
fn stack_core(
    frames: Vec<std::path::PathBuf>,
    out_dir: &Path,
    tif: std::path::PathBuf,
    extra: Vec<std::ffi::OsString>,
    method: &str,
    sigma_low: f64,
    sigma_high: f64,
    keep_best: f64,
    progress: &mut dyn FnMut(StackProgress),
    refine: Option<Box<dyn Fn(f32) + Send>>,
) -> Result<StackResult, String> {
    let started = Instant::now();
    let stem = tif.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let sidecars = out_dir.join("sidecars");
    std::fs::create_dir_all(&sidecars).map_err(|e| format!("couldn't make {}: {e}", sidecars.display()))?;
    let report = sidecars.join(format!("{stem}.json"));
    // seiza's working files go in the system's temp folder, unless it hasn't the room: they grow about 12 bytes per
    // pixel per frame (measured 12 Dec on a Canon 40D night: 0.13 GB a 10 MP frame), so a 24 MP camera's 100 frames
    // need ~29 GB, more than a RAM-disk /tmp holds (31 GB on Chris's Linux PC). Then they go beside the stack.
    let scratch_base = scratch_home(&sidecars, &frames);
    let tmp = scratch_base.join(format!("rapidone-stack-{}-{}", std::process::id(), started.elapsed().as_nanos()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let out_fits = tmp.join("stack.fits");
    let preview = tmp.join("preview.png");

    // One stack at a time: a run left over (the window reloaded mid-stack) would fight this one for the disk.
    astro_stack_cancel();
    let mut cmd = seiza_command();
    if scratch_base != std::env::temp_dir() {
        // Its own scratch too (masters, refining) where there's room.
        for k in ["TMPDIR", "TMP", "TEMP"] {
            cmd.env(k, &tmp);
        }
    }
    cmd.arg("stack");
    for f in &frames {
        cmd.arg(f);
    }
    cmd.arg("--output").arg(&out_fits).arg("--preview").arg(&preview).arg("--report").arg(&report);
    cmd.args(&extra);
    // Weight, don't reject (Chris, 30 Nov): hazy frames stay in at a low weight; only frames that
    // can't be registered or matched at all are turned away.
    cmd.args(["--weighting", "inverse-noise", "--max-normalization-gain", "60"]);
    match method {
        "average" => {
            cmd.args(["--rejection", "none"]);
        }
        "median" => {
            cmd.args(["--rejection", "delta-sigma", "--sigma-low", "2", "--sigma-high", "2", "--reintegrate"]);
        }
        _ => {
            cmd.args(["--rejection", "delta-sigma"]);
            cmd.arg("--sigma-low").arg(format!("{sigma_low}")).arg("--sigma-high").arg(format!("{sigma_high}")).arg("--reintegrate");
        }
    }
    if keep_best < 100.0 {
        // seiza's own selection: turns away cloud, trailed or soft outliers and weights the rest.
        cmd.arg("--select");
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start seiza ({}): {e}", seiza_bin().display()))?;
    if let Ok(mut g) = STACK_CHILD.lock() {
        *g = Some(child.id());
    }
    let total = frames.len();
    let stderr = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(e) = stderr {
            for line in BufReader::new(e).lines().map_while(Result::ok) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        text
    });
    // Refining progress (seiza reports none): its --reintegrate passes read every admitted frame's
    // registered image back from the scratch files in `tmp`, so the bytes it has read since the passes
    // began, against the scratch files' size, measure how far through it is. Linux (/proc) only;
    // elsewhere the readout keeps its sweep. How many times over the passes read it: see `k` below.
    let refine_state = std::sync::Arc::new(Mutex::new((None::<u64>, 1.2f32, false)));
    let monitor = refine.map(|emit| {
        let st = refine_state.clone();
        let dir = tmp.clone();
        let pid = child.id();
        std::thread::spawn(move || {
            let rchar = || -> Option<u64> {
                let io = std::fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
                io.lines().find_map(|l| l.strip_prefix("rchar:")).and_then(|v| v.trim().parse().ok())
            };
            // seiza keeps them in a subfolder (`.seiza-reintegrate-<pid>-…`): count every file below
            // `tmp` except the outputs.
            fn size_below(d: &Path) -> u64 {
                std::fs::read_dir(d)
                    .map(|rd| {
                        rd.flatten()
                            .filter(|e| e.file_name() != "stack.fits" && e.file_name() != "preview.png")
                            .map(|e| match e.file_type() {
                                Ok(t) if t.is_dir() => size_below(&e.path()),
                                _ => e.metadata().map(|m| m.len()).unwrap_or(0),
                            })
                            .sum()
                    })
                    .unwrap_or(0)
            }
            let scratch = || size_below(&dir);
            let mut shown = 0f32;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(400));
                let (start, k, done) = match st.lock() {
                    Ok(g) => *g,
                    Err(_) => return,
                };
                if done {
                    return;
                }
                let Some(start) = start else { continue };
                let (Some(now), sz) = (rchar(), scratch()) else { continue };
                if sz == 0 {
                    continue;
                }
                // How many times over the passes read the scratch: ~1.2 when it fits seiza's 4 GiB
                // working memory, ~1.9 when it doesn't (measured: M 45, 572 frames, 25.8 GB scratch,
                // 50 GB read; Chris, 30 Nov). The screen smooths the steps between reads.
                let k = if sz > 4_400_000_000 { 1.9 } else { k };
                let f = ((now.saturating_sub(start)) as f32 / (sz as f32 * k)).clamp(0.0, 0.99);
                if f > shown {
                    shown = f;
                    emit(f);
                }
            }
        })
    });
    let (mut accepted, mut rejected) = (0usize, 0usize);
    // Thumbnails for the animation: one per frame while there's time (never holding seiza's output back long).
    let mut last_thumb = Instant::now() - std::time::Duration::from_secs(1);
    let mut live = LiveStack::default();
    if let Some(out) = child.stdout.take() {
        // seiza's lines arrive on a thread of their own, so that while it's silent (scoring every frame to
        // pick the reference, before its first line) the frames it has open can be counted and shown
        // (Chris, 7-8 Dec: "no representation of reading frames").
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let reader = std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        // By real path (/proc shows the file itself, a linked frame included).
        let index: std::collections::HashMap<String, usize> = frames
            .iter()
            .enumerate()
            .map(|(i, f)| (std::fs::canonicalize(f).unwrap_or_else(|_| f.clone()).to_string_lossy().to_string(), i))
            .collect();
        let pid = child.id();
        let (mut reading, mut shown_read) = (true, 0usize);
        loop {
            let line = match rx.recv_timeout(std::time::Duration::from_millis(300)) {
                Ok(l) => l,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if reading {
                        if let Some(n) = frames_open(pid, &index).filter(|&n| n > shown_read) {
                            shown_read = n;
                            progress(StackProgress {
                                kind: "reading".into(),
                                file: None,
                                text: format!("reading frames {n} / {total} · scoring each to pick the reference"),
                                accepted: 0,
                                rejected: 0,
                                total,
                                thumb: None,
                                stack: None,
                                landed: None,
                                matched: None,
                            });
                        }
                    }
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            };
            reading = false;
            let (kind, rest) = line.split_once(char::is_whitespace).unwrap_or((line.as_str(), ""));
            let rest = rest.trim();
            let file = rest.split(".fit").next().map(|f| Path::new(f).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            let kind = match kind {
                "accepted" => {
                    accepted += 1;
                    "accepted"
                }
                "rejected" => {
                    rejected += 1;
                    "rejected"
                }
                "reference" | "chose" => "reference",
                _ => "info",
            };
            if kind == "info" && line.starts_with("reintegrate") {
                if let Ok(mut g) = refine_state.lock() {
                    if g.0.is_none() {
                        let pid = child.id();
                        g.0 = std::fs::read_to_string(format!("/proc/{pid}/io"))
                            .ok()
                            .and_then(|io| io.lines().find_map(|l| l.strip_prefix("rchar:")).and_then(|v| v.trim().parse().ok()))
                            .or(Some(0));
                    }
                }
            }
            // The final count ("wrote …: 100 accepted frame(s), 0 rejected frame(s)") includes the reference frame.
            if kind == "info" {
                let nums = |tag: &str| {
                    line.split(tag).next().and_then(|before| before.trim_end().rsplit(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse::<usize>().ok())
                };
                if let (Some(a), Some(r)) = (nums(" accepted frame"), nums(" rejected frame")) {
                    accepted = a;
                    rejected = r;
                }
            }
            let text = if kind == "info" { line.clone() } else { rest.rsplit(": ").next().unwrap_or(rest).to_string() };
            let (thumb, added) = if (kind == "accepted" || kind == "rejected" || kind == "reference") && last_thumb.elapsed().as_millis() >= 120 {
                let full = rest.split(".fit").next().map(|f| format!("{f}.fit"));
                let small = full.as_deref().map(Path::new).filter(|p| p.is_file()).and_then(frame_small);
                last_thumb = Instant::now();
                match small {
                    Some((rgb, w, h)) => {
                        let added = if kind == "rejected" { None } else { live.add(&rgb, w, h) };
                        (stretch_data_url(&rgb, w, h, 25.0), added)
                    }
                    None => (None, None),
                }
            } else {
                (None, None)
            };
            let (stack, landed, matched) = match added {
                Some(a) => (Some(a.url), Some(a.corners), Some(a.stars)),
                None => (None, None, None),
            };
            progress(StackProgress { kind: kind.into(), file: if kind == "info" { None } else { file }, text, accepted, rejected, total, thumb, stack, landed, matched });
        }
        let _ = reader.join();
    }
    let me = child.id();
    let status = child.wait().map_err(|e| e.to_string())?;
    if let Ok(mut g) = refine_state.lock() {
        g.2 = true;
    }
    if let Some(m) = monitor {
        let _ = m.join();
    }
    if let Ok(mut g) = STACK_CHILD.lock() {
        if *g == Some(me) {
            *g = None;
        }
    }
    let err_text = err_thread.join().unwrap_or_default();
    // A crash while seiza closes, after everything is written, doesn't cost the stack (27 Dec: a finished one was
    // thrown away). A crash any earlier leaves no report of this run, and is still a failed stack.
    let kept = seiza_crashed(&status) && stack_finished(&report, &out_fits);
    if kept {
        eprintln!("Stack: seiza crashed while closing ({status}); its stack was finished, so it's kept. It said: {}", err_text.trim());
    }
    if !status.success() && !kept {
        let _ = std::fs::remove_dir_all(&tmp);
        let last = err_text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("stopped");
        return Err(format!("seiza: {last}"));
    }
    // The frames seiza left out are only decided at the end (too little of the frame kept after
    // rejection, an odd normalization), so they're shown then: each one dropped from the tunnel in red,
    // with its reason (Chris, 3 Dec: "yet to see a bad frame drop out").
    if let Some(r) = std::fs::read_to_string(&report).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        let out_frames: Vec<(String, String)> = r
            .get("frames")
            .and_then(|f| f.as_array())
            .map(|fr| {
                fr.iter()
                    .filter(|f| f.get("disposition").and_then(|d| d.as_str()) == Some("rejected"))
                    .filter_map(|f| {
                        let src = f.get("source").and_then(|s| s.get("path").and_then(|p| p.as_str()).or_else(|| s.as_str()))?.to_string();
                        let why = f.get("reason").and_then(|x| x.as_str()).unwrap_or("left out").to_string();
                        Some((src, why))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let n = out_frames.len();
        for (src, why) in out_frames.into_iter().take(12) {
            let small = frame_small(Path::new(&src));
            let thumb = small.as_ref().and_then(|(rgb, w, h)| stretch_data_url(rgb, *w, *h, 25.0));
            let file = Path::new(&src).file_stem().map(|n| n.to_string_lossy().to_string());
            // In plain words: "integrated sample fraction 0.36 is below 0.5" → "too little of it kept".
            let text = if why.contains("sample fraction") {
                "too little of it kept (cloud, trails or an edge)".to_string()
            } else if why.contains("normalization gain") {
                "too dim or too bright beside the rest".to_string()
            } else {
                why
            };
            progress(StackProgress { kind: "rejected".into(), file, text, accepted, rejected: n, total, thumb, stack: None, landed: None, matched: None });
        }
    }
    let (v, w, h, planes) = read_fits_f32(&out_fits)?;
    // seiza's own 32-bit FITS, kept as it is (its header has the stack's details and astrometry).
    std::fs::copy(&out_fits, &tif).map_err(|e| format!("couldn't save {}: {e}", tif.display()))?;
    // The stack says itself what it was shot with and which way up its rows are (Chris, 9 Dec: so it doesn't
    // depend on where the frames are; seiza's header names neither). Header lines only, the data untouched.
    if let Some(first) = frames.first() {
        if let Err(e) = stamp_stack_header(&tif, first) {
            eprintln!("Stack: couldn't note the camera and row order in {}: {e}", tif.display());
        }
    }
    // Our own neutral quick look (seiza's preview keeps the sky's colour cast).
    let (small, sw, sh) = stack_small(&v, w as usize, h as usize, planes as usize, 1200, crate::stretch::rows_top_down(&tif));
    let preview_base64 = stretch_data_url_at(&small, sw, sh, 60.0, 1200)
        .or_else(|| image::open(&preview).ok().and_then(|img| crate::preview::make_thumb_base64_at(&img, 1, 1600, 85).ok()).map(|(b, _, _)| b));
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(StackResult {
        tif: tif.to_string_lossy().to_string(),
        report: report.to_string_lossy().to_string(),
        accepted,
        rejected,
        seconds: started.elapsed().as_secs_f64(),
        preview_base64,
        width: w,
        height: h,
    })
}
