//! RC Astro's own tools (Russell Croman, rc-astro.com) in place of Stretch's, one group at a time (Chris, 25 Dec):
//! NoiseXTerminator for Noise, StarXTerminator for StarNet 2, BlurXTerminator for Deblur. They are paid programs the
//! user buys and installs themselves: RapidOne never downloads, bundles or updates them. It runs the stand-alone
//! `rc-astro` command line tool RC Astro makes for this, as its own program, on a FITS in the temp folder.
//!
//! GradientXTerminator isn't here: RC Astro has no stand-alone version (Photoshop and Affinity Photo only).
//!
//! What the tool answers (its `--json`): `rc-astro <bxt|nxt|sxt> --json` describes a tool and whether its licence is
//! good on this computer (`license.valid`); a run streams one JSON event per line (`progress`, `error`, ...) and ends
//! with exit code 77 when it isn't licensed. `rc-astro license <code>` takes the activation code from the user's RC
//! Astro account, `rc-astro license --activate <tool>` turns on a tool they own already. Codes go straight to
//! RC Astro's program: never kept, never logged; the account's email in its answers is never passed on.
use super::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{BufRead, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Blur,
    Noise,
    Star,
}

impl Tool {
    pub fn from_key(k: &str) -> Result<Tool, String> {
        match k {
            "bxt" => Ok(Tool::Blur),
            "nxt" => Ok(Tool::Noise),
            "sxt" => Ok(Tool::Star),
            _ => Err(format!("unknown RC Astro tool {k}")),
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Tool::Blur => "bxt",
            Tool::Noise => "nxt",
            Tool::Star => "sxt",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Tool::Blur => "BlurXTerminator",
            Tool::Noise => "NoiseXTerminator",
            Tool::Star => "StarXTerminator",
        }
    }
    fn stage(self) -> &'static str {
        match self {
            Tool::Blur => "BlurXTerminator is sharpening",
            Tool::Noise => "NoiseXTerminator is taking the noise out",
            Tool::Star => "StarXTerminator is separating the stars",
        }
    }
}

const EXE: &str = if cfg!(windows) { "rc-astro.exe" } else { "rc-astro" };
/// The oldest `--json` layout with a licence in it (rc-astro 0.9.7), and the oldest with activation codes (2.5.0).
const SCHEMA_LICENCE: u64 = 4;
const SCHEMA_CODES: u64 = 5;

// -- Finding it ---------------------------------------------------------------------------------

/// Where the user pointed at the program themselves, when it isn't in the usual place.
fn picked_file() -> Option<PathBuf> {
    crate::mask::user_models_dir().map(|d| d.join("rc-astro-path.txt"))
}

/// RC Astro's own install folder on each system, then the folders programs are found in (PATH).
fn usual_places() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for v in ["ProgramW6432", "ProgramFiles"] {
            if let Some(p) = std::env::var_os(v) {
                dirs.push(PathBuf::from(p).join("RC-Astro").join("CLI"));
            }
        }
    } else if cfg!(target_os = "macos") {
        dirs.push(["/", "Applications", "RC-Astro", "CLI"].iter().collect());
    } else {
        dirs.push(["/", "opt", "rc-astro"].iter().collect());
    }
    if let Some(p) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&p));
    }
    dirs
}

fn exe() -> Option<PathBuf> {
    let picked = picked_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| PathBuf::from(s.trim()));
    picked.into_iter().chain(usual_places().into_iter().map(|d| d.join(EXE))).find(|p| p.is_absolute() && p.is_file())
}

// -- Running it ---------------------------------------------------------------------------------

struct Answer {
    code: Option<i32>,
    out: String,
    /// The last error it named.
    error: Option<String>,
}

fn event(line: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line.get(line.find('{')?..)?).ok()?;
    v.get("event")?;
    Some(v)
}

/// Runs `rc-astro` with `args` and nothing on its input (so it can never sit waiting for an answer). Each JSON event
/// goes to `on`. Stopped after `limit`.
fn run_cli(exe: &Path, args: &[&std::ffi::OsStr], limit: Duration, on: &dyn Fn(&Value)) -> Result<Answer, String> {
    let mut c = Command::new(exe);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(d) = exe.parent() {
        c.current_dir(d);
    }
    // Inside the AppImage, our own libraries mustn't be loaded by another program.
    if std::env::var_os("APPDIR").is_some() {
        c.env_remove("LD_LIBRARY_PATH").env_remove("LD_PRELOAD");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = c.spawn().map_err(|e| format!("couldn't start RC Astro's program ({e})"))?;
    let (stdout, mut stderr) = (child.stdout.take().ok_or("no output")?, child.stderr.take().ok_or("no output")?);
    // Both read as they come (a full pipe would hold the program up); lines are handled here.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        let mut r = std::io::BufReader::new(stdout);
        let mut b = Vec::new();
        while matches!(r.read_until(b'\n', &mut b), Ok(n) if n > 0) {
            if tx.send(String::from_utf8_lossy(&b).to_string()).is_err() {
                break;
            }
            b.clear();
        }
    });
    let errs = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stderr.read_to_end(&mut b);
        String::from_utf8_lossy(&b).to_string()
    });
    let start = Instant::now();
    let mut out = String::new();
    let mut error = None;
    let take = |l: &str, error: &mut Option<String>| {
        if let Some(e) = event(l) {
            if e["event"] == "error" {
                if let Some(m) = e["message"].as_str().or(e["detail"].as_str()) {
                    *error = Some(m.trim().to_string());
                }
            }
            on(&e);
        }
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(l) => {
                take(&l, &mut error);
                out.push_str(&l);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err("RC Astro's program didn't answer in time.".into());
        }
    }
    let code = child.wait().map_err(|e| e.to_string())?.code();
    let _ = reader.join();
    let err_text = errs.join().unwrap_or_default();
    for l in err_text.lines() {
        take(l, &mut error);
        if error.is_none() {
            // (Any start's letter case, and only plain text: its colours are left out by not being a terminal.)
            if let Some(m) = l.trim().get(..6).filter(|s| s.eq_ignore_ascii_case("error:")).and(l.trim().get(6..)) {
                error = Some(m.trim().to_string());
            }
        }
    }
    Ok(Answer { code, out, error })
}

fn os<'a>(a: &[&'a str]) -> Vec<&'a std::ffi::OsStr> {
    a.iter().map(|s| std::ffi::OsStr::new(*s)).collect()
}

// -- Its licence --------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// "ready"; "missing" (the program isn't on this computer); "old" (it's too old to ask); "unlicensed" (this tool
    /// needs connecting); "owned" (bought, just not turned on here); "error".
    pub state: String,
    /// What RC Astro's program says about it, when it says something.
    pub message: Option<String>,
    /// Where the user gets an activation code.
    pub code_url: Option<String>,
}

impl Status {
    fn new(state: &str, message: Option<String>) -> Status {
        Status { state: state.into(), message, code_url: None }
    }
}

/// Only RC Astro's own pages are ever opened from what the program answers.
fn code_url(v: &Value) -> Option<String> {
    let u = v["activationUrl"].as_str()?.trim();
    let u = if u.contains("://") { u.to_string() } else { format!("https://{u}") };
    let host = u.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    (host == "rc-astro.com" || host.ends_with(".rc-astro.com")).then_some(u)
}

/// What its description of a tool says about the licence.
fn status_of(doc: &Value) -> Status {
    if doc["schemaVersion"].as_u64().unwrap_or(0) < SCHEMA_LICENCE {
        return Status::new("old", None);
    }
    let l = &doc["license"];
    let message = l["message"].as_str().map(|s| s.to_string());
    let mut s = Status::new(if l["valid"] == true { "ready" } else { "unlicensed" }, message);
    if s.state == "unlicensed" && doc["schemaVersion"].as_u64().unwrap_or(0) < SCHEMA_CODES {
        s.state = "old".into();
    }
    s.code_url = code_url(doc);
    s
}

/// Whether this tool can be used on this computer now (asks the installed program, not the internet).
pub fn status(tool: Tool) -> Status {
    forget_failures();
    let Some(exe) = exe() else { return Status::new("missing", None) };
    match run_cli(&exe, &os(&[tool.key(), "--json"]), Duration::from_secs(30), &|_| {}) {
        Err(e) => Status::new("error", Some(e)),
        Ok(a) => match serde_json::from_str::<Value>(a.out.trim()) {
            Ok(doc) => status_of(&doc),
            Err(_) => Status::new("error", Some(a.error.unwrap_or_else(|| "RC Astro's program gave an answer RapidOne couldn't read.".into()))),
        },
    }
}

/// This tool's line in a licence report.
fn entry(report: &Value, tool: Tool) -> Option<&Value> {
    report["licenseStatus"].as_array()?.iter().find(|e| {
        let is = |k: &str| e[k].as_str().is_some_and(|s| s.eq_ignore_ascii_case(tool.key()) || s.to_ascii_lowercase().contains(&tool.name().to_ascii_lowercase()));
        is("product") || is("key") || is("name")
    })
}

/// `rc-astro license ...`: `args` empty asks RC Astro's server again (a new purchase shows up), a code connects what
/// the account owns, `--activate <tool>` turns on one that's owned. Then this tool's own state.
fn licence(tool: Tool, args: &[&str]) -> Status {
    let Some(exe) = exe() else { return Status::new("missing", None) };
    let report: Mutex<Option<Value>> = Mutex::new(None);
    let mut all = vec!["license"];
    all.extend_from_slice(args);
    all.push("--json");
    // Long: turning a tool on can fetch its AI model.
    let res = run_cli(&exe, &os(&all), Duration::from_secs(600), &|e| {
        if e["event"] == "info" && e["topic"] == "licenseReport" {
            if let Ok(mut g) = report.lock() {
                *g = Some(e.clone());
            }
        }
    });
    let mut s = status(tool);
    if s.state != "unlicensed" {
        return s;
    }
    match res {
        Err(e) => s.message = Some(e),
        Ok(a) => {
            let r = report.into_inner().ok().flatten();
            if let Some(r) = &r {
                s.code_url = code_url(r).or(s.code_url);
                if let Some(e) = entry(r, tool) {
                    s.message = e["message"].as_str().map(|m| m.to_string()).or(s.message);
                    // Owned already: RC Astro gives the exact command, without a code to fill in.
                    if e["command"].as_str().is_some_and(|c| c.starts_with("rc-astro license --activate") && !c.contains("<code>")) {
                        s.state = "owned".into();
                    }
                }
                // Something only RC Astro's own prompt can settle (e.g. too many computers): what it says to do.
                if let Some(m) = r["attention"]["message"].as_str() {
                    let run = r["attention"]["command"].as_str().map(|c| format!(" In a terminal: {c}")).unwrap_or_default();
                    s.message = Some(format!("{m}{run}"));
                }
            }
            if let Some(e) = a.error {
                s.message = Some(e);
            }
        }
    }
    s
}

/// Asks RC Astro whether this tool is owned (needs the internet).
pub fn check(tool: Tool) -> Status {
    licence(tool, &[])
}

/// Connects this tool: with an activation code, or (owned already) without one.
pub fn connect(tool: Tool, code: Option<&str>) -> Result<Status, String> {
    match code.map(str::trim) {
        Some(c) => {
            // Only what a code can be, so nothing typed is ever read as one of the program's options.
            if c.is_empty() || c.starts_with('-') || c.len() > 64 || !c.chars().all(|x| x.is_ascii_alphanumeric() || x == '-') {
                return Err("That isn't an activation code. It's letters and numbers, from your RC Astro account page.".into());
            }
            Ok(licence(tool, &[c]))
        }
        None => Ok(licence(tool, &["--activate", tool.key()])),
    }
}

/// The program picked by hand. Kept only when it answers as RC Astro's does.
pub fn pick(path: &str) -> Result<(), String> {
    let p = PathBuf::from(path);
    if !p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(EXE)) {
        return Err(format!("Pick RC Astro's own program, named {EXE}."));
    }
    let a = run_cli(&p, &os(&["bxt", "--json"]), Duration::from_secs(30), &|_| {})?;
    if serde_json::from_str::<Value>(a.out.trim()).ok().and_then(|d| d["schemaVersion"].as_u64()).is_none() {
        return Err("That program didn't answer as RC Astro's does.".into());
    }
    let f = picked_file().ok_or("no folder to remember it in")?;
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(f, path).map_err(|e| e.to_string())
}

// -- Its pictures -------------------------------------------------------------------------------

/// One run at a time (the preview, the zoomed detail and the thumbnails ask together).
static RUN: Mutex<()> = Mutex::new(());
/// Runs that failed, by key: asked again, the same answer at once instead of another run. Emptied whenever a licence is
/// looked at, so connecting it (or pressing RC again) tries again.
static FAILED: std::sync::LazyLock<Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);
static WARNED: AtomicBool = AtomicBool::new(false);

fn forget_failures() {
    if let Ok(mut f) = FAILED.lock() {
        f.clear();
    }
}

/// How to get out of it, on every error: the picture never quietly falls back to another tool. The page knows these errors
/// by "Press RC in the group" (`isRcProblem`, RcAstro.tsx), and keeps them up until they're closed.
fn failed(tool: Tool, why: &str) -> String {
    format!("{}: {why} Press RC in the group to connect it or go back to RapidOne's own.", tool.name())
}

/// `rgb` (linear, 0..1, upright) through one tool with its `args`.
pub fn process(tool: Tool, rgb: &[f32], w: usize, h: usize, args: &[String]) -> Result<Vec<f32>, String> {
    let exe = exe().ok_or_else(|| failed(tool, "RC Astro's program isn't on this computer."))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("rapidone-rcastro-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let res = process_in(&exe, &tmp, tool, rgb, w, h, args);
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

fn process_in(exe: &Path, tmp: &Path, tool: Tool, rgb: &[f32], w: usize, h: usize, args: &[String]) -> Result<Vec<f32>, String> {
    let (input, output) = (tmp.join("in.fits"), tmp.join("out.fits"));
    // (Empty pixels, a stack's uncovered edges, as 0.)
    let clean: Vec<f32> = rgb.iter().map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }).collect();
    super::write_fits(&input, &clean, w, h, None)?;
    let mut all = os(&[tool.key(), "-o"]);
    all.push(output.as_os_str());
    all.extend(os(&["--overwrite", "--depth", "32F", "--json"]));
    all.extend(args.iter().map(|a| std::ffi::OsStr::new(a.as_str())));
    all.push(input.as_os_str());
    let _stage = Stage::new(&format!("{}…", tool.stage()));
    let t = Instant::now();
    let a = run_cli(exe, &all, Duration::from_secs(3600), &|e| {
        if e["event"] == "progress" {
            if let (Some(p), Ok(mut g)) = (e["done"].as_f64(), STAGE.lock()) {
                *g = format!("{}… {:.0}%", tool.stage(), p.clamp(0.0, 100.0));
            }
        }
    })
    .map_err(|e| failed(tool, &e))?;
    if a.code != Some(0) || !output.is_file() {
        let why = match (a.code, a.error) {
            (Some(77), _) => "it isn't connected on this computer.".to_string(),
            (_, Some(e)) => format!("{}.", e.trim_end_matches('.')),
            (c, None) => format!("it stopped ({}).", c.map(|c| c.to_string()).unwrap_or_else(|| "closed".into())),
        };
        return Err(failed(tool, &why));
    }
    if !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!("RC Astro: using {}", exe.display());
    }
    eprintln!("{}: {w}x{h} in {:.1} s", tool.name(), t.elapsed().as_secs_f32());
    read_back(&output, w, h).map_err(|e| failed(tool, &e))
}

/// Its result as upright RGB. It says itself which way up it wrote the rows (its versions differ): bottom row first
/// unless it names TOP-DOWN.
fn read_back(path: &Path, w: usize, h: usize) -> Result<Vec<f32>, String> {
    let top_down = crate::astro::read_header(path)?.get("ROWORDER").is_some_and(|v| v.to_ascii_uppercase().contains("TOP-DOWN"));
    let (v, ow, oh, planes) = read_fits_f32(path)?;
    let plane = w * h;
    if (ow as usize, oh as usize) != (w, h) || v.len() < plane * if planes >= 3 { 3 } else { 1 } {
        return Err("it gave back a different size.".into());
    }
    let mut res = vec![0f32; plane * 3];
    for c in 0..3 {
        let from = if planes >= 3 { c * plane } else { 0 };
        for y in 0..h {
            let row = from + if top_down { y } else { h - 1 - y } * w;
            for x in 0..w {
                res[(y * w + x) * 3 + c] = v[row + x];
            }
        }
    }
    Ok(res)
}

/// `input` (a file Stretch works from) through one tool: the result's path, a FITS in the cache, made once per picture
/// and settings. `stale`: a newer ask came while this one waited its turn, so it stops instead of running.
pub fn run(tool: Tool, input: &str, args: &[String], stale: &dyn Fn() -> bool) -> Result<String, String> {
    let meta = std::fs::metadata(input).map_err(|e| format!("{input}: {e}"))?;
    let cache = graxpert::cache_dir()?;
    // (A file of our own cache is named by what made it; its time changes as it's reused.)
    let ours = Path::new(input).starts_with(&cache);
    let mtime = if ours { 0 } else { meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0) };
    let mut hsh = Sha256::new();
    hsh.update(format!("rcastro 1|{}|{input}|{}|{mtime}|{}|{args:?}", tool.key(), meta.len(), rows_top_down(Path::new(input))));
    let key = format!("{:x}", hsh.finalize())[..24].to_string();
    let out = cache.join(format!("{key}.fits"));
    let _g = RUN.lock().map_err(|e| e.to_string())?;
    if out.is_file() {
        let _ = std::fs::File::options().append(true).open(&out).and_then(|f| f.set_modified(std::time::SystemTime::now()));
        return Ok(out.to_string_lossy().to_string());
    }
    if let Some(e) = FAILED.lock().ok().and_then(|f| f.get(&key).cloned()) {
        return Err(e);
    }
    if stale() {
        return Err(SUPERSEDED.into());
    }
    let (rgb, w, h) = load_linear(Path::new(input), 0)?;
    let res = match process(tool, &rgb, w, h, args) {
        Ok(v) => v,
        Err(e) => {
            if let Ok(mut f) = FAILED.lock() {
                f.insert(key, e.clone());
            }
            return Err(e);
        }
    };
    graxpert::write_cached(&out, &hoo::fits_bytes(&res, w, h))?;
    graxpert::prune(&cache, 8);
    Ok(out.to_string_lossy().to_string())
}

/// BlurXTerminator's three amounts as its options: stars 0..0.7, halos -0.5..0.5, everything else 0..1 (the size of
/// the blur in the nebula is left to it: automatic, its default). All at 0: none, nothing to run.
pub fn blur_args(stars: f32, halos: f32, nebula: f32) -> Option<Vec<String>> {
    let (s, a, n) = (stars.clamp(0.0, 0.7), halos.clamp(-0.5, 0.5), nebula.clamp(0.0, 1.0));
    if s < 0.005 && a.abs() < 0.005 && n < 0.005 {
        return None;
    }
    Some(vec!["--ss".into(), format!("{s:.2}"), "--ash".into(), format!("{a:.2}"), "--sn".into(), format!("{n:.2}")])
}

/// NoiseXTerminator's strength 0..1; 0: none.
pub fn noise_args(strength: f32) -> Option<Vec<String>> {
    let s = strength.clamp(0.0, 1.0);
    (s >= 0.005).then(|| vec!["--dn".into(), format!("{s:.2}")])
}

// -- Commands -----------------------------------------------------------------------------------

async fn off_screen<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn rcastro_status(tool: String) -> Result<Status, String> {
    let t = Tool::from_key(&tool)?;
    off_screen(move || status(t)).await
}

#[tauri::command]
pub async fn rcastro_check(tool: String) -> Result<Status, String> {
    let t = Tool::from_key(&tool)?;
    off_screen(move || check(t)).await
}

#[tauri::command]
pub async fn rcastro_connect(tool: String, code: Option<String>) -> Result<Status, String> {
    let t = Tool::from_key(&tool)?;
    off_screen(move || connect(t, code.as_deref())).await?
}

#[tauri::command]
pub async fn rcastro_pick(path: String) -> Result<(), String> {
    off_screen(move || pick(&path)).await?
}

#[cfg(all(test, unix))]
mod tests;
