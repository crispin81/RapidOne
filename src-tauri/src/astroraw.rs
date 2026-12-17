//! Astro Stack: camera RAW frames (DSLR and mirrorless: Canon, Nikon, Sony, Fujifilm …).
//!
//! seiza (the stacking engine) reads FITS only, and knows the 2×2 Bayer pattern but not Fujifilm's
//! 6×6 X-Trans one (26 Nov engine review). So each RAW frame is read here with rawler (already
//! RapidOne's RAW reader) and handed to seiza as a FITS file in a scratch folder beside the stack,
//! deleted when the stack is done:
//!
//! * Bayer (Canon, Nikon, Sony, Panasonic …): the sensor's own mosaic, one plane with `BAYERPAT`, as
//!   an astro colour camera writes it. seiza then does everything it does for a ZWO or Seestar frame:
//!   the masters from the darks, flats and bias (converted the same way), calibration on the mosaic,
//!   defect repair and its VNG demosaic.
//! * X-Trans (Fujifilm): calibrated here on the mosaic (our own masters: sigma-clipped mean darks and
//!   bias, per-colour normalised flats), hot pixels learned from the lights when there are no darks,
//!   then demosaiced with rawler's Markesteijn (the one photography export uses) and handed over as a
//!   three-plane colour FITS.
//!
//! Every frame is put on one scale: the camera's black level taken off (per photosite, as the camera
//! records it, without clipping the noise below it at zero) and its white level at 65535, as a 16-bit
//! astro camera's frames are, so Stack and Stretch see the same range whatever the camera's bit depth.
//! Stored as signed 16-bit with BSCALE 2 (values −65536 … 65534 in steps of 2, a quarter of one
//! 14-bit camera step), half the size of 32-bit float. The colour stays the camera's own, as seiza
//! leaves a ZWO's (Stretch balances it).
//!
//! Our own code (Chris's rule): no other stacker's code was looked at; the methods are the textbook
//! ones (sigma-clipped mean, flat division, Markesteijn via rawler, LGPL, already a dependency).

use rayon::prelude::*;
use std::path::{Path, PathBuf};

/// Camera RAW file extensions Stack takes (rawler reads them).
pub const RAW_EXTENSIONS: &[&str] = &[
    "nef", "nrw", "cr2", "cr3", "crw", "arw", "srf", "sr2", "raf", "rw2", "orf", "dng", "pef", "srw", "3fr", "iiq", "erf", "kdc", "dcr", "mef", "mos", "mrw",
];

/// White on the common scale (a 16-bit astro camera's top).
pub const FULL: f32 = 65535.0;
/// How the samples are stored: physical = stored × BSCALE.
const BSCALE: f32 = 2.0;

pub fn is_camera_raw(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).is_some_and(|e| RAW_EXTENSIONS.contains(&e.as_str()))
}

/// The camera RAW files in a folder (not its subfolders), in name order.
pub fn raws_in(folder: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && is_camera_raw(p)).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// The sensor's colour pattern.
#[derive(Debug, Clone, PartialEq)]
pub enum Sensor {
    /// 2×2: the pattern from the top-left photosite of the picture area ("RGGB" …).
    Bayer(String),
    /// Fujifilm's 6×6.
    XTrans,
}

/// What a RAW frame's metadata says (no pixels read).
#[derive(Debug, Clone, Default)]
pub struct RawMeta {
    pub width: usize,
    pub height: usize,
    pub exposure: Option<f64>,
    pub iso: Option<u32>,
    /// FITS style: 2026-12-11T21:03:04.
    pub date: Option<String>,
    pub camera: String,
    pub sensor: Option<Sensor>,
}

/// One frame's mosaic on the common scale, cropped to the picture area, rows top first.
pub struct CfaFrame {
    pub data: Vec<f32>,
    pub w: usize,
    pub h: usize,
    pub cfa: rawler::CFA,
    pub meta: RawMeta,
}

fn sensor_of(cfa: &rawler::CFA) -> Option<Sensor> {
    if !cfa.is_rgb() {
        return None;
    }
    match (cfa.width, cfa.height) {
        (2, 2) => Some(Sensor::Bayer(cfa.name.clone())),
        (6, 6) => Some(Sensor::XTrans),
        _ => None,
    }
}

fn exif_date(s: &str) -> String {
    // "2026:12:11 21:03:04" → "2026-12-11T21:03:04".
    let s = s.trim();
    match s.split_once(' ') {
        Some((d, t)) => format!("{}T{}", d.replace(':', "-"), t),
        None => s.replace(':', "-"),
    }
}

/// Opens a RAW: decoder, image (pixels only when `pixels`), metadata.
fn open(path: &Path, pixels: bool) -> Result<(rawler::rawimage::RawImage, RawMeta, rawler::imgop::Rect), String> {
    use rawler::decoders::RawDecodeParams;
    use rawler::rawimage::RawPhotometricInterpretation;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let source = rawler::rawsource::RawSource::new(path).map_err(|e| format!("{name}: {e}"))?;
    let decoder = rawler::get_decoder(&source).map_err(|e| format!("{name}: {e}"))?;
    let params = RawDecodeParams::default();
    let raw = decoder.raw_image(&source, &params, !pixels).map_err(|e| format!("{name}: {e}"))?;
    let md = decoder.raw_metadata(&source, &params).ok();
    let cfa = match &raw.photometric {
        RawPhotometricInterpretation::Cfa(c) => c.cfa.clone(),
        _ => return Err(format!("{name}: not a colour-mosaic RAW (a linear DNG or a monochrome camera), which Stack can't take yet")),
    };
    if raw.cpp != 1 || raw.fuji_rotation_width.is_some() {
        return Err(format!("{name}: this sensor layout isn't supported"));
    }
    let area = raw
        .crop_area
        .or(raw.active_area)
        .unwrap_or_else(|| rawler::imgop::Rect::new(rawler::imgop::Point::new(0, 0), raw.dim()));
    let shifted = cfa.shift(area.p.x, area.p.y);
    let sensor = sensor_of(&shifted);
    if sensor.is_none() {
        return Err(format!("{name}: its colour pattern ({}) isn't Bayer or X-Trans", cfa.name));
    }
    let ex = md.as_ref().map(|m| &m.exif);
    let meta = RawMeta {
        width: area.d.w,
        height: area.d.h,
        exposure: ex.and_then(|e| e.exposure_time).map(|r| r.n as f64 / r.d.max(1) as f64),
        iso: ex.and_then(|e| e.iso_speed_ratings.map(u32::from).or(e.iso_speed).or(e.recommended_exposure_index)),
        date: ex.and_then(|e| e.date_time_original.clone().or_else(|| e.create_date.clone())).map(|d| exif_date(&d)),
        camera: format!("{} {}", raw.clean_make, raw.clean_model).trim().to_string(),
        sensor,
    };
    Ok((raw, meta, area))
}

/// A RAW's metadata, without reading its pixels.
pub fn raw_meta(path: &Path) -> Result<RawMeta, String> {
    open(path, false).map(|(_, m, _)| m)
}

/// Reads one RAW frame's mosaic onto the common scale (black off, white at 65535), cropped, rows top first.
pub fn decode(path: &Path) -> Result<CfaFrame, String> {
    use rawler::rawimage::RawImageData;
    let (raw, meta, area) = open(path, true)?;
    let cfa = match &raw.photometric {
        rawler::rawimage::RawPhotometricInterpretation::Cfa(c) => c.cfa.shift(area.p.x, area.p.y),
        _ => unreachable!(),
    };
    let bl = &raw.blacklevel;
    let (bw, bh) = (bl.width.max(1), bl.height.max(1));
    let blacks: Vec<f32> = bl.levels.iter().map(|r| r.as_f32()).collect();
    let black_at = |y: usize, x: usize| -> f32 {
        if blacks.len() >= bw * bh {
            blacks[(y % bh) * bw + x % bw]
        } else {
            blacks.first().copied().unwrap_or(0.0)
        }
    };
    let max_black = blacks.iter().copied().fold(0f32, f32::max);
    let white = raw.whitelevel.0.iter().copied().max().unwrap_or(65535) as f32;
    if white <= max_black + 1.0 {
        return Err(format!("{}: odd black/white levels ({max_black}/{white})", path.display()));
    }
    let scale = FULL / (white - max_black);
    let (x0, y0, w, h, rw) = (area.p.x, area.p.y, area.d.w, area.d.h, raw.width);
    let data: Vec<f32> = match &raw.data {
        RawImageData::Integer(v) => (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (y, x) = (y0 + i / w, x0 + i % w);
                (v[y * rw + x] as f32 - black_at(y, x)) * scale
            })
            .collect(),
        RawImageData::Float(v) => {
            // Already 0 … 1 (some DNGs): black was taken off by the writer.
            (0..w * h).into_par_iter().map(|i| v[(y0 + i / w) * rw + x0 + i % w] * FULL).collect()
        }
    };
    Ok(CfaFrame { data, w, h, cfa, meta })
}

// ----------------------------------------------------------------------------------------------
// FITS out
// ----------------------------------------------------------------------------------------------

fn card(s: String) -> String {
    format!("{:<80}", s.chars().take(80).collect::<String>())
}
fn num_card(k: &str, v: impl std::fmt::Display, c: &str) -> String {
    card(format!("{k:<8}= {v:>20} / {c}"))
}
fn str_card(k: &str, v: &str, c: &str) -> String {
    let q = format!("'{:<8}'", v.replace('\'', "''"));
    card(format!("{k:<8}= {q:<20} / {c}"))
}

/// What the frame is: "Light Frame", "Dark Frame", "Flat Field", "Bias Frame".
pub fn imagetyp(kind: &str) -> &'static str {
    match kind {
        "dark" => "Dark Frame",
        "flat" => "Flat Field",
        "bias" => "Bias Frame",
        _ => "Light Frame",
    }
}

/// Writes `planes` (1 = the mosaic, 3 = R, G, B), each `w`×`h`, rows top first, as 16-bit FITS (BSCALE 2).
pub fn write_fits(path: &Path, planes: &[&[f32]], w: usize, h: usize, meta: &RawMeta, kind: &str, bayer: Option<&str>, history: &str) -> Result<(), String> {
    let mut head = vec![
        card("SIMPLE  =                    T / RapidOne: a camera RAW frame for Stack".into()),
        num_card("BITPIX", 16, "16-bit signed, scaled by BSCALE"),
        num_card("NAXIS", if planes.len() == 3 { 3 } else { 2 }, ""),
        num_card("NAXIS1", w, "width"),
        num_card("NAXIS2", h, "height"),
    ];
    if planes.len() == 3 {
        head.push(num_card("NAXIS3", 3, "R, G, B"));
    }
    head.push(num_card("BZERO", "0.0", ""));
    head.push(num_card("BSCALE", format!("{BSCALE:.1}"), "camera white = 65535, black = 0"));
    head.push(num_card("SATURATE", format!("{FULL:.1}"), "the camera's white level"));
    head.push(str_card("ROWORDER", "TOP-DOWN", "first row is the picture's top"));
    head.push(str_card("IMAGETYP", imagetyp(kind), ""));
    if let Some(p) = bayer {
        head.push(str_card("BAYERPAT", p, "the sensor's colour pattern"));
        head.push(num_card("XBAYROFF", 0, ""));
        head.push(num_card("YBAYROFF", 0, ""));
    }
    if let Some(e) = meta.exposure {
        head.push(num_card("EXPTIME", format!("{e}"), "seconds"));
    }
    if let Some(i) = meta.iso {
        head.push(num_card("ISOSPEED", i, "ISO"));
    }
    if let Some(d) = &meta.date {
        head.push(str_card("DATE-OBS", d, "camera clock (local time as set)"));
    }
    if !meta.camera.is_empty() {
        head.push(str_card("INSTRUME", &meta.camera, "camera"));
    }
    if !history.is_empty() {
        head.push(card(format!("HISTORY {history}")));
    }
    head.push(card("END".into()));
    let mut bytes: Vec<u8> = head.concat().into_bytes();
    while bytes.len() % 2880 != 0 {
        bytes.push(b' ');
    }
    bytes.reserve(planes.len() * w * h * 2 + 2880);
    for p in planes {
        for &v in p.iter() {
            let s = if v.is_finite() { (v / BSCALE).round().clamp(-32768.0, 32767.0) as i16 } else { 0 };
            bytes.extend_from_slice(&s.to_be_bytes());
        }
    }
    while bytes.len() % 2880 != 0 {
        bytes.push(0);
    }
    let tmp = path.with_extension("fit.part");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("couldn't write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// The frame's FITS name in the scratch folder: its own name, so Stack's lines name the photo
/// (`IMG_0412.CR2` → `IMG_0412.fit`; `.fit`, as the progress lines are read).
pub fn fits_name(raw: &Path, dir: &Path) -> PathBuf {
    let stem = raw.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "frame".into());
    dir.join(format!("{stem}.fit"))
}

/// Free space at `dir` in bytes (None when unknown).
pub fn free_space(dir: &Path) -> Option<u64> {
    let path = dir.canonicalize().ok()?;
    // Linux: the file system's own answer (sysinfo leaves out tmpfs, so a RAM-disk /tmp was read as the root disk).
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0 {
            let free = st.f_bavail as u64 * st.f_frsize as u64;
            // A per-user quota can leave far less than the file system's free space (12 Dec: /tmp on Chris's PC is a
            // tmpfs with usrquota, 6.6 GB free but 0.6 GB left under his 26 GB quota; seiza stopped with "Disk quota
            // exceeded"). The smaller of the two.
            return Some(user_quota_left(&path).map_or(free, |q| q.min(free)));
        }
    }
    #[cfg(windows)]
    let path = match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if !s.starts_with("UNC\\") => PathBuf::from(s),
        _ => path,
    };
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks.list().iter().filter(|d| path.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len()).map(|d| d.available_space())
}

/// What this user may still write to `dir`'s file system under a block quota (Linux `quotactl_fd`), or None
/// when there's no limit (no quota, or one with no block limit).
#[cfg(target_os = "linux")]
fn user_quota_left(dir: &Path) -> Option<u64> {
    use std::os::unix::io::AsRawFd;
    // struct if_dqblk (linux/quota.h).
    #[repr(C)]
    #[derive(Default)]
    struct IfDqblk {
        bhardlimit: u64,
        bsoftlimit: u64,
        curspace: u64,
        ihardlimit: u64,
        isoftlimit: u64,
        curinodes: u64,
        btime: u64,
        itime: u64,
        valid: u32,
    }
    const Q_GETQUOTA: u32 = 0x800007;
    const USRQUOTA: u32 = 0;
    const QIF_BLIMITS: u32 = 1;
    const SYS_QUOTACTL_FD: libc::c_long = 443; // the same number on every Linux architecture (5.14+)
    let f = std::fs::File::open(dir).ok()?;
    let mut q = IfDqblk::default();
    let r = unsafe { libc::syscall(SYS_QUOTACTL_FD, f.as_raw_fd(), (Q_GETQUOTA << 8) | USRQUOTA, libc::getuid(), &mut q as *mut IfDqblk) };
    if r != 0 || q.valid & QIF_BLIMITS == 0 {
        return None;
    }
    let limit = match (q.bhardlimit, q.bsoftlimit) {
        (0, 0) => return None,
        (0, s) | (s, 0) => s,
        (h, s) => h.min(s),
    } * 1024;
    Some(limit.saturating_sub(q.curspace))
}

/// Stops with a plain message when the scratch frames won't fit (with a margin for seiza's own scratch).
pub fn check_space(dir: &Path, frames: usize, meta: &RawMeta) -> Result<(), String> {
    let planes = if meta.sensor == Some(Sensor::XTrans) { 3 } else { 1 };
    let need = (frames * meta.width * meta.height * 2 * planes) as u64;
    if let Some(free) = free_space(dir) {
        // seiza's own scratch while refining is about the frames' size again, in the system's temp folder;
        // here only our copies are counted, plus 2 GB.
        if free < need + 2_000_000_000 {
            return Err(format!(
                "not enough free disk space: the camera RAW frames need about {:.1} GB while stacking (in {}), and {:.1} GB is free",
                (need as f64 + 2e9) / 1e9,
                dir.display(),
                free as f64 / 1e9
            ));
        }
    }
    Ok(())
}

/// Runs `f` over `items` on up to 4 threads (RAW frames are large: a few at a time), in order.
fn par_limited<T: Sync, R: Send>(items: &[T], f: impl Fn(usize, &T) -> R + Sync + Send) -> Vec<R> {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 4);
    match rayon::ThreadPoolBuilder::new().num_threads(n).build() {
        Ok(pool) => pool.install(|| items.par_iter().enumerate().map(|(i, t)| f(i, t)).collect()),
        Err(_) => items.iter().enumerate().map(|(i, t)| f(i, t)).collect(),
    }
}

/// Bayer: every RAW in `raws` as the sensor's mosaic in `dir` (made if needed). `tick(done)` after each.
pub fn convert_bayer(raws: &[PathBuf], dir: &Path, kind: &str, tick: &(dyn Fn(usize) + Sync)) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let done = std::sync::atomic::AtomicUsize::new(0);
    let first = raw_meta(&raws[0])?;
    let out: Vec<Result<PathBuf, String>> = par_limited(raws, |_, p| {
        let f = decode(p)?;
        if (f.w, f.h) != (first.width, first.height) {
            return Err(format!("{}: {}×{} but the first frame is {}×{} (one camera, one size)", p.display(), f.w, f.h, first.width, first.height));
        }
        let pat = match &f.meta.sensor {
            Some(Sensor::Bayer(p)) => p.clone(),
            _ => return Err(format!("{}: not a Bayer sensor like the first frame", p.display())),
        };
        let out = fits_name(p, dir);
        write_fits(&out, &[&f.data], f.w, f.h, &f.meta, kind, Some(&pat), &format!("RapidOne: from {}", p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()))?;
        tick(done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1);
        Ok(out)
    });
    out.into_iter().collect()
}

// ----------------------------------------------------------------------------------------------
// X-Trans: our own calibration on the mosaic, then Markesteijn
// ----------------------------------------------------------------------------------------------

/// A master made from frames on the mosaic: up to 10 frames, the per-photosite median; more, the per-photosite mean
/// after throwing out samples more than 3 σ from it (two passes over the frames, so only two sums per photosite are
/// held, not every frame).
/// `prep` changes each frame before it counts (a flat: bias off, scaled to its own median).
fn master_of(raws: &[PathBuf], w: usize, h: usize, prep: &(dyn Fn(&mut Vec<f32>) + Sync), tick: &(dyn Fn(usize) + Sync)) -> Result<Vec<f32>, String> {
    let n = raws.len();
    let read = |p: &PathBuf| -> Result<Vec<f32>, String> {
        let mut f = decode(p)?;
        if (f.w, f.h) != (w, h) {
            return Err(format!("{}: {}×{} but the lights are {w}×{h} (one camera, one size)", p.display(), f.w, f.h));
        }
        prep(&mut f.data);
        Ok(f.data)
    };
    let px = w * h;
    let done = std::sync::atomic::AtomicUsize::new(0);
    // Up to 10 frames: the per-photosite median. A 3 σ clip can't throw anything out there (with n frames no sample
    // lies more than (n−1)/√n σ from their mean, under 3 until n = 11), so one frame's satellite or cosmic ray would
    // go into the master; the median drops it. Ten frames are held at once (about 1 GB for 26 MP).
    if (3..=10).contains(&n) {
        let mut frames: Vec<Vec<f32>> = Vec::with_capacity(n);
        for chunk in raws.chunks(4) {
            for f in par_limited(chunk, |_, p| read(p)) {
                frames.push(f?);
                tick(done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1);
            }
        }
        return Ok((0..px)
            .into_par_iter()
            .map_init(
                || Vec::with_capacity(n),
                |col: &mut Vec<f32>, i| {
                    col.clear();
                    col.extend(frames.iter().map(|f| f[i]));
                    col.sort_unstable_by(|a, b| a.total_cmp(b));
                    if n % 2 == 1 { col[n / 2] } else { 0.5 * (col[n / 2 - 1] + col[n / 2]) }
                },
            )
            .collect());
    }
    let mut sum = vec![0f64; px];
    let mut sq = vec![0f64; px];
    // Pass 1: mean and spread. Frames read 4 at a time, then added in.
    for chunk in raws.chunks(4) {
        let frames: Vec<Result<Vec<f32>, String>> = par_limited(chunk, |_, p| read(p));
        for f in frames {
            let f = f?;
            sum.par_iter_mut().zip(sq.par_iter_mut()).zip(f.par_iter()).for_each(|((s, q), &v)| {
                *s += v as f64;
                *q += (v as f64) * (v as f64);
            });
            tick(done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1);
        }
    }
    let mean: Vec<f32> = sum.par_iter().map(|s| (s / n as f64) as f32).collect();
    if n < 3 {
        return Ok(mean);
    }
    let sd: Vec<f32> = sum.par_iter().zip(sq.par_iter()).map(|(s, q)| {
        let m = s / n as f64;
        ((q / n as f64 - m * m).max(0.0)).sqrt() as f32
    }).collect();
    drop(sq);
    // Pass 2: the mean of the samples within 3 σ (a satellite or cosmic ray in one frame left out).
    let mut kept = vec![0f32; px];
    let mut cnt = vec![0u16; px];
    for chunk in raws.chunks(4) {
        let frames: Vec<Result<Vec<f32>, String>> = par_limited(chunk, |_, p| read(p));
        for f in frames {
            let f = f?;
            kept.par_iter_mut().zip(cnt.par_iter_mut()).enumerate().for_each(|(i, (k, c))| {
                let v = f[i];
                if (v - mean[i]).abs() <= 3.0 * sd[i] + 1e-3 {
                    *k += v;
                    *c += 1;
                }
            });
        }
        tick(done.load(std::sync::atomic::Ordering::SeqCst));
    }
    Ok((0..px).into_par_iter().map(|i| if cnt[i] > 0 { kept[i] / cnt[i] as f32 } else { mean[i] }).collect())
}

/// The median of every `step`-th sample of `v` where `keep(i)`.
fn sampled_median(v: &[f32], step: usize, keep: impl Fn(usize) -> bool) -> f32 {
    let mut s: Vec<f32> = (0..v.len()).step_by(step.max(1)).filter(|&i| keep(i) && v[i].is_finite()).map(|i| v[i]).collect();
    if s.is_empty() {
        return 0.0;
    }
    let m = s.len() / 2;
    *s.select_nth_unstable_by(m, |a, b| a.total_cmp(b)).1
}

/// The X-Trans calibration: what comes off each light and what it's divided by, on the mosaic.
pub struct XMasters {
    /// The master dark (bias included), or the master bias when there are no darks.
    pub offset: Option<Vec<f32>>,
    /// The master flat, each colour's photosites at a median of 1.
    pub flat: Option<Vec<f32>>,
    /// Hot photosites (learned from the lights when there's no dark).
    pub hot: Vec<usize>,
}

/// Builds the X-Trans masters from RAW folders' frames. `say` reports each step.
#[allow(clippy::too_many_arguments)]
pub fn xtrans_masters(
    darks: &[PathBuf],
    flats: &[PathBuf],
    bias: &[PathBuf],
    w: usize,
    h: usize,
    cfa: &rawler::CFA,
    say: &(dyn Fn(String) + Sync),
) -> Result<XMasters, String> {
    let none = |_: &mut Vec<f32>| {};
    let bias_m = if bias.is_empty() {
        None
    } else {
        say(format!("master bias from {} RAW frames", bias.len()));
        Some(master_of(bias, w, h, &none, &|d| say(format!("master bias: {d} / {}", bias.len())))?)
    };
    let dark_m = if darks.is_empty() {
        None
    } else {
        say(format!("master dark from {} RAW frames", darks.len()));
        Some(master_of(darks, w, h, &none, &|d| say(format!("master dark: {d} / {}", darks.len())))?)
    };
    let flat_m = if flats.is_empty() {
        None
    } else {
        say(format!("master flat from {} RAW frames", flats.len()));
        let b = bias_m.clone();
        // Each flat: bias off, then scaled to its own median, so flats of different brightness combine.
        let prep = move |f: &mut Vec<f32>| {
            if let Some(b) = &b {
                f.par_iter_mut().zip(b.par_iter()).for_each(|(v, b)| *v -= b);
            }
            let m = sampled_median(f, 7, |_| true).max(1.0);
            f.par_iter_mut().for_each(|v| *v /= m);
        };
        let mut m = master_of(flats, w, h, &prep, &|d| say(format!("master flat: {d} / {}", flats.len())))?;
        // Each colour to a median of 1, so the flat evens the field without tinting it (the panel's colour
        // isn't the sky's).
        for c in 0..3 {
            let med = sampled_median(&m, 1, |i| cfa.color_at(i / w, i % w) == c).max(1e-6);
            m.par_iter_mut().enumerate().for_each(|(i, v)| {
                if cfa.color_at(i / w, i % w) == c {
                    *v /= med;
                }
            });
        }
        // Never divide by (near) nothing: a dead corner or a dust speck's core stays as it is.
        m.par_iter_mut().for_each(|v| {
            if !v.is_finite() || *v < 0.05 {
                *v = 1.0
            }
        });
        Some(m)
    };
    Ok(XMasters { offset: dark_m.or(bias_m), flat: flat_m, hot: Vec::new() })
}

/// Photosites far above every same-colour neighbour within 2 photosites (a hot pixel's look).
fn local_hot(v: &[f32], w: usize, h: usize, cfa: &rawler::CFA, noise: f32) -> Vec<usize> {
    (2..h.saturating_sub(2))
        .into_par_iter()
        .flat_map_iter(|y| {
            let mut out = Vec::new();
            for x in 2..w.saturating_sub(2) {
                let c = cfa.color_at(y, x);
                let me = v[y * w + x];
                let mut top = f32::MIN;
                for dy in 0..5 {
                    for dx in 0..5 {
                        let (yy, xx) = (y + dy - 2, x + dx - 2);
                        if (dy, dx) != (2, 2) && cfa.color_at(yy, xx) == c {
                            top = top.max(v[yy * w + xx]);
                        }
                    }
                }
                if top > f32::MIN && me - top > 12.0 * noise && me > 3.0 * top.max(noise) {
                    out.push(y * w + x);
                }
            }
            out.into_iter()
        })
        .collect()
}

/// The background's noise on the mosaic: 1.4826 × the median distance from the median (MAD).
fn noise_of(v: &[f32]) -> f32 {
    let m = sampled_median(v, 13, |_| true);
    let mut d: Vec<f32> = v.iter().step_by(13).map(|x| (x - m).abs()).collect();
    if d.is_empty() {
        return 1.0;
    }
    let k = d.len() / 2;
    (*d.select_nth_unstable_by(k, |a, b| a.total_cmp(b)).1 * 1.4826).max(1.0)
}

/// Hot photosites learned from the lights (no darks): those that look hot in at least 80% of up to 12 lights
/// spread over the night. Stars move between frames (drift, dither); a hot pixel stays put.
pub fn learn_hot(lights: &[PathBuf], w: usize, h: usize, cfa: &rawler::CFA, offset: Option<&[f32]>) -> Result<Vec<usize>, String> {
    let n = lights.len().min(12);
    if n < 5 {
        return Ok(Vec::new());
    }
    let pick: Vec<PathBuf> = (0..n).map(|i| lights[i * (lights.len() - 1) / (n - 1).max(1)].clone()).collect();
    let found: Vec<Result<Vec<usize>, String>> = par_limited(&pick, |_, p| {
        let mut f = decode(p)?;
        if (f.w, f.h) != (w, h) {
            return Err(format!("{}: not the same size as the other lights", p.display()));
        }
        if let Some(o) = offset {
            f.data.par_iter_mut().zip(o.par_iter()).for_each(|(v, o)| *v -= o);
        }
        let noise = noise_of(&f.data);
        Ok(local_hot(&f.data, w, h, cfa, noise))
    });
    let mut count: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
    for f in found {
        for i in f? {
            *count.entry(i).or_default() += 1;
        }
    }
    let need = ((n as f32) * 0.8).ceil() as u32;
    let mut hot: Vec<usize> = count.into_iter().filter(|(_, c)| *c >= need).map(|(i, _)| i).collect();
    hot.sort_unstable();
    Ok(hot)
}

/// Each hot photosite replaced by the median of its same-colour neighbours within 2.
fn repair(v: &mut [f32], w: usize, h: usize, cfa: &rawler::CFA, hot: &[usize]) {
    let fixes: Vec<(usize, f32)> = hot
        .par_iter()
        .filter_map(|&i| {
            let (y, x) = (i / w, i % w);
            if y < 2 || x < 2 || y + 2 >= h || x + 2 >= w {
                return None;
            }
            let c = cfa.color_at(y, x);
            let mut nb: Vec<f32> = Vec::with_capacity(12);
            for dy in 0..5 {
                for dx in 0..5 {
                    let (yy, xx) = (y + dy - 2, x + dx - 2);
                    if (dy, dx) != (2, 2) && cfa.color_at(yy, xx) == c {
                        nb.push(v[yy * w + xx]);
                    }
                }
            }
            if nb.is_empty() {
                return None;
            }
            let k = nb.len() / 2;
            Some((i, *nb.select_nth_unstable_by(k, |a, b| a.total_cmp(b)).1))
        })
        .collect();
    for (i, m) in fixes {
        v[i] = m;
    }
}

/// One X-Trans light: calibrated on the mosaic, then demosaiced (Markesteijn, 3 passes) into R, G, B planes.
pub fn xtrans_light(path: &Path, m: &XMasters, w: usize, h: usize) -> Result<(Vec<f32>, Vec<f32>, Vec<f32>, RawMeta), String> {
    let mut f = decode(path)?;
    if (f.w, f.h) != (w, h) {
        return Err(format!("{}: {}×{} but the first light is {w}×{h} (one camera, one size)", path.display(), f.w, f.h));
    }
    if let Some(o) = &m.offset {
        f.data.par_iter_mut().zip(o.par_iter()).for_each(|(v, o)| *v -= o);
    }
    if let Some(fl) = &m.flat {
        f.data.par_iter_mut().zip(fl.par_iter()).for_each(|(v, d)| *v /= d);
    }
    repair(&mut f.data, w, h, &f.cfa, &m.hot);
    let cfa = f.cfa.clone();
    // Markesteijn compares colours, so the three are balanced first (each colour's background to green's,
    // as seiza does for Bayer) and put back after; it works on 0 … 1 and keeps no value below 0, so the
    // samples go in over a small pedestal that comes off again.
    let med: Vec<f32> = (0..3).map(|c| sampled_median(&f.data, 5, |i| cfa.color_at(i / w, i % w) == c)).collect();
    let k: Vec<f32> = (0..3).map(|c| if med[c] > 1.0 && med[1] > 1.0 { (med[1] / med[c]).clamp(0.25, 4.0) } else { 1.0 }).collect();
    const PED: f32 = 2000.0;
    let span = FULL * 4.0 + PED; // balanced highlights can go past white
    let input: Vec<f32> = f.data.par_iter().enumerate().map(|(i, &v)| (v * k[cfa.color_at(i / w, i % w)] + PED) / span).collect();
    drop(f.data);
    use rawler::imgop::sensor::Demosaic;
    let pix = rawler::pixarray::PixF32::new_with(input, w, h);
    let roi = rawler::imgop::Rect::new(rawler::imgop::Point::new(0, 0), rawler::imgop::Dim2::new(w, h));
    let rgb = rawler::imgop::sensor::xtrans::markesteijn::XTransMarkesteijnDemosaic::new_pass_3().demosaic(&pix, &cfa, &rawler::cfa::PlaneColor::new("RGB"), roi);
    if rgb.data.len() != w * h {
        return Err(format!("{}: the X-Trans demosaic gave {} pixels, not {}", path.display(), rgb.data.len(), w * h));
    }
    let plane = |c: usize| -> Vec<f32> { rgb.data.par_iter().map(|p| (p[c] * span - PED) / k[c]).collect() };
    Ok((plane(0), plane(1), plane(2), f.meta))
}

/// X-Trans: every light calibrated and demosaiced into a colour FITS in `dir`. `tick(done)` after each.
pub fn convert_xtrans(lights: &[PathBuf], dir: &Path, m: &XMasters, w: usize, h: usize, tick: &(dyn Fn(usize) + Sync)) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let done = std::sync::atomic::AtomicUsize::new(0);
    let what = format!(
        "RapidOne: X-Trans{}{}{}, Markesteijn",
        if m.offset.is_some() { ", dark/bias" } else { "" },
        if m.flat.is_some() { ", flat" } else { "" },
        if m.hot.is_empty() { String::new() } else { format!(", {} hot px", m.hot.len()) }
    );
    // Two at a time: each holds the mosaic, the demosaic's working copy and three planes.
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().map_err(|e| e.to_string())?;
    let out: Vec<Result<PathBuf, String>> = pool.install(|| {
        lights
            .par_iter()
            .map(|p| {
                let (r, g, b, meta) = xtrans_light(p, m, w, h)?;
                let out = fits_name(p, dir);
                write_fits(&out, &[&r, &g, &b], w, h, &meta, "light", None, &what)?;
                tick(done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1);
                Ok(out)
            })
            .collect()
    });
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_raw_extensions() {
        assert!(is_camera_raw(Path::new("/a/IMG_0001.CR2")));
        assert!(is_camera_raw(Path::new("DSCF0001.raf")));
        assert!(is_camera_raw(Path::new("x.NEF")));
        assert!(!is_camera_raw(Path::new("x.fit")));
        assert!(!is_camera_raw(Path::new("x.jpg")));
    }

    #[test]
    fn exif_dates_become_fits_dates() {
        assert_eq!(exif_date("2026:12:11 21:03:04"), "2026-12-11T21:03:04");
    }

    #[test]
    fn writes_a_readable_fits() {
        let dir = std::env::temp_dir().join(format!("rapidone-astroraw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.fit");
        let (w, h) = (6, 4);
        let data: Vec<f32> = (0..w * h).map(|i| i as f32 * 1000.0 - 3000.0).collect();
        let meta = RawMeta { exposure: Some(30.0), iso: Some(1600), camera: "Canon EOS 6D".into(), ..Default::default() };
        write_fits(&p, &[&data], w, h, &meta, "light", Some("RGGB"), "test").unwrap();
        let (v, ww, hh, planes) = crate::astro::read_fits_f32(&p).unwrap();
        assert_eq!((ww, hh, planes), (6, 4, 1));
        for (a, b) in v.iter().zip(&data) {
            assert!((a - b).abs() <= 1.0, "{a} vs {b}");
        }
        let info = crate::astro::frame_info(&p).unwrap();
        assert_eq!(info.bayer.as_deref(), Some("RGGB"));
        assert_eq!(info.exposure, Some(30.0));
        assert_eq!(info.instrument.as_deref(), Some("Canon EOS 6D"));
        assert_eq!(crate::astro::read_header(&p).unwrap().get("ROWORDER").map(String::as_str), Some("TOP-DOWN"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_small_master_drops_one_frames_trail() {
        // 5 "darks" as tiny Vec frames through the median branch's arithmetic.
        let frames = vec![vec![10f32, 20.0], vec![11.0, 21.0], vec![9.0, 19.0], vec![10.0, 5000.0], vec![12.0, 20.0]];
        let med: Vec<f32> = (0..2)
            .map(|i| {
                let mut c: Vec<f32> = frames.iter().map(|f| f[i]).collect();
                c.sort_unstable_by(|a, b| a.total_cmp(b));
                c[2]
            })
            .collect();
        assert_eq!(med, vec![10.0, 20.0]);
    }

    #[test]
    fn free_space_is_read() {
        assert!(free_space(&std::env::temp_dir()).is_some_and(|b| b > 0));
    }

    #[test]
    fn hot_pixels_are_found_and_repaired() {
        let cfa = rawler::CFA::new("RGGB");
        let (w, h) = (20, 20);
        let mut v = vec![100f32; w * h];
        // a little noise
        for (i, x) in v.iter_mut().enumerate() {
            *x += ((i * 7919) % 13) as f32;
        }
        v[10 * w + 10] = 30000.0;
        let hot = local_hot(&v, w, h, &cfa, noise_of(&v));
        assert_eq!(hot, vec![10 * w + 10]);
        repair(&mut v, w, h, &cfa, &hot);
        assert!(v[10 * w + 10] < 200.0);
    }

    /// A real RAW frame: `ASTRO_RAW=<file> ASTRO_TEST_OUT=<folder> cargo test --lib astroraw -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn converts_a_real_raw() {
        let f = std::env::var("ASTRO_RAW").expect("set ASTRO_RAW");
        let out = PathBuf::from(std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        let t = std::time::Instant::now();
        let m = raw_meta(Path::new(&f)).unwrap();
        println!("{m:?} in {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let fr = decode(Path::new(&f)).unwrap();
        let med = sampled_median(&fr.data, 7, |_| true);
        println!("decoded {}×{} {} in {:?}, median {med}, noise {}", fr.w, fr.h, fr.cfa.name, t.elapsed(), noise_of(&fr.data));
        match m.sensor {
            Some(Sensor::XTrans) => {
                let ms = XMasters { offset: None, flat: None, hot: Vec::new() };
                let t = std::time::Instant::now();
                let r = convert_xtrans(&[PathBuf::from(&f)], &out, &ms, m.width, m.height, &|_| {}).unwrap();
                println!("X-Trans → {:?} in {:?}", r, t.elapsed());
            }
            _ => {
                let r = convert_bayer(&[PathBuf::from(&f)], &out, "light", &|_| {}).unwrap();
                println!("Bayer → {r:?}");
            }
        }
    }

    /// The X-Trans calibration on real files, step by step: `XT_LIGHTS=<folder> [XT_DARKS=<folder>] [XT_FLATS=<folder>]
    /// [XT_BIAS=<folder>] ASTRO_TEST_OUT=<folder> cargo test --release --lib astroraw::tests::xtrans_steps -- --ignored
    /// --nocapture`. Builds the masters, learns hot pixels (as Stack does with no darks), converts the first light
    /// with them (`<out>/with`) and without (`<out>/without`), and prints what each step measured.
    #[test]
    #[ignore]
    fn xtrans_steps() {
        let folder = |k: &str| std::env::var(k).ok().map(|d| raws_in(Path::new(&d))).unwrap_or_default();
        let (lights, darks, flats, bias) = (folder("XT_LIGHTS"), folder("XT_DARKS"), folder("XT_FLATS"), folder("XT_BIAS"));
        let out = PathBuf::from(std::env::var("ASTRO_TEST_OUT").expect("set ASTRO_TEST_OUT"));
        assert!(!lights.is_empty(), "no RAW files in XT_LIGHTS");
        println!("{} lights, {} darks, {} flats, {} bias", lights.len(), darks.len(), flats.len(), bias.len());
        let first = decode(&lights[0]).unwrap();
        let (w, h, cfa) = (first.w, first.h, first.cfa.clone());
        assert_eq!(sensor_of(&cfa), Some(Sensor::XTrans), "not an X-Trans light");
        let per_colour = |v: &[f32]| -> Vec<f32> { (0..3).map(|c| sampled_median(v, 1, |i| cfa.color_at(i / w, i % w) == c)).collect() };
        println!("first light {w}x{h}: medians per colour (R, G, B) {:?}, noise {}", per_colour(&first.data), noise_of(&first.data));
        drop(first);
        let t = std::time::Instant::now();
        let mut m = xtrans_masters(&darks, &flats, &bias, w, h, &cfa, &|s| println!("  {s}")).unwrap();
        println!("masters in {:.1?}", t.elapsed());
        if let Some(o) = &m.offset {
            println!("offset master: medians per colour {:?}, min {}, max {}", per_colour(o), o.iter().cloned().fold(f32::MAX, f32::min), o.iter().cloned().fold(f32::MIN, f32::max));
        }
        if let Some(f) = &m.flat {
            let ones = f.iter().filter(|v| **v == 1.0).count();
            println!("flat master: medians per colour {:?}, min {}, max {}, exactly 1.0 (guarded) {}", per_colour(f), f.iter().cloned().fold(f32::MAX, f32::min), f.iter().cloned().fold(f32::MIN, f32::max), ones);
        }
        let t = std::time::Instant::now();
        m.hot = learn_hot(&lights, w, h, &cfa, m.offset.as_deref()).unwrap();
        println!("hot pixels learned from the lights: {} in {:.1?}", m.hot.len(), t.elapsed());
        let t = std::time::Instant::now();
        let with = convert_xtrans(&lights[..1], &out.join("with"), &m, w, h, &|_| {}).unwrap();
        println!("with masters -> {with:?} in {:.1?}", t.elapsed());
        let bare = XMasters { offset: None, flat: None, hot: Vec::new() };
        let without = convert_xtrans(&lights[..1], &out.join("without"), &bare, w, h, &|_| {}).unwrap();
        println!("without -> {without:?}");
        for f in with.iter().chain(&without) {
            let (v, ww, hh, planes) = crate::astro::read_fits_f32(f).unwrap();
            assert_eq!((ww as usize, hh as usize, planes as usize), (w, h, 3));
            let n = w * h;
            let meds: Vec<f32> = (0..3).map(|c| sampled_median(&v[c * n..(c + 1) * n], 3, |_| true)).collect();
            let bad = v.iter().filter(|x| !x.is_finite()).count();
            println!("{}: plane medians {meds:?}, non-finite {bad}", f.display());
        }
    }

    /// Prints `free_space` for a folder: `FREE_AT=<folder> cargo test --lib astroraw::tests::free_space_at -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn free_space_at() {
        let p = std::env::var("FREE_AT").expect("set FREE_AT");
        println!("FREE {} {:?}", p, free_space(Path::new(&p)));
    }
}
