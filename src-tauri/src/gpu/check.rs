//! The graphics card tried from a safe distance before RapidOne uses it (Windows and Linux; a Mac has
//! only Metal and starts as it always did).
//!
//! A fault inside a graphics driver stops the whole program, and no error handling here can catch it.
//! Up to 1.4 the first try ran inside RapidOne, just after every launch, so a driver that crashed
//! there closed RapidOne each time. Now:
//!
//! - **A helper tries it.** RapidOne starts itself again, hidden, with `HELPER_ARG`: that process
//!   starts the GPU with one graphics API, builds the real shaders, renders the tiny picture of
//!   `warm_render`, says how it went and ends (`helper_main`). If the driver crashes, only the helper
//!   goes. Windows: Vulkan, then DirectX 12. Linux: Vulkan. Then the CPU.
//! - **What worked is kept** (`graphics.json` in the app's data folder) until the graphics driver or
//!   RapidOne's version changes (`fingerprint`, read without touching the driver), so other launches
//!   start no helper.
//! - **A net under that.** While RapidOne itself starts the GPU for the first time in a session, the
//!   API's name is in a locked file (`Mark`). Still there at the next launch, with nobody holding the
//!   lock: RapidOne ended in the middle of it, and that API is skipped.
//! - **The CPU setting counts from the start**: the Render setting is kept here too, as the page's own
//!   copy arrives only once the page has loaded.
//!
//! Only crashes are held against an API. One that isn't there, or gives an error, is tried by RapidOne
//! itself each time, as before: it may work later. The person can have a skipped one tried again by
//! choosing GPU in the GPU menu (`retry`).
//!
//! What this doesn't cover: the AI models (ONNX Runtime uses the driver itself, `ortgpu.rs`), Linux's
//! free memory question (`vram.rs`) and the web view's own drawing.
//!
//! Testing: `RAPIDONE_GPU_CRASH=vulkan` (or `dx12`, or both with a comma) makes the helper crash there,
//! `vulkan-app` RapidOne itself, `vulkan-hang` makes the helper hang. `RAPIDONE_GPU_BACKEND` goes round
//! all of this, as before.

use super::RenderMode;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The helper's first argument; the graphics API's name follows.
const HELPER_ARG: &str = "--rapidone-gpu-check";
/// Starts the line the helper answers with (a driver may print lines of its own).
const ANSWER: &str = "rapidone-gpu-check:";
/// A helper that hasn't answered after this is stopped, and its API left alone for this session. Long,
/// as building the shaders can be slow on an old computer; nothing waits for it (`RENDERS_WAIT`).
const HELPER_MOST: Duration = Duration::from_secs(180);
/// Renders wait for the check until it has run this long, then go to the CPU until it's done: enough for
/// a card whose driver kept the shaders. Building them from nothing takes many seconds, even on a fast card.
const RENDERS_WAIT: Duration = Duration::from_secs(1);

const STATE_FILE: &str = "graphics.json";
const MARK_FILE: &str = "graphics-starting";

/// A graphics API.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Api {
    Vulkan,
    Dx12,
    Metal,
}

impl Api {
    pub fn backends(self) -> wgpu::Backends {
        match self {
            Api::Vulkan => wgpu::Backends::VULKAN,
            Api::Dx12 => wgpu::Backends::DX12,
            Api::Metal => wgpu::Backends::METAL,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Api::Vulkan => "vulkan",
            Api::Dx12 => "dx12",
            Api::Metal => "metal",
        }
    }

    fn from_id(id: &str) -> Option<Api> {
        [Api::Vulkan, Api::Dx12, Api::Metal].into_iter().find(|a| a.id() == id)
    }

    fn name(self) -> &'static str {
        match self {
            Api::Vulkan => "Vulkan",
            Api::Dx12 => "DirectX 12",
            Api::Metal => "Metal",
        }
    }
}

/// The APIs to try, in order. Windows: Vulkan first (Intel Arc, NVIDIA and AMD all have it), then
/// DirectX 12, whose shader compiler without a shipped dxcompiler.dll is the old, slow FXC.
fn platform_order() -> Vec<Api> {
    if cfg!(windows) {
        vec![Api::Vulkan, Api::Dx12]
    } else if cfg!(target_os = "macos") {
        vec![Api::Metal]
    } else {
        vec![Api::Vulkan]
    }
}

/// `RAPIDONE_GPU_BACKEND` (metal, vulkan or dx12) picks one, for testing.
fn forced() -> Option<Api> {
    Api::from_id(&std::env::var("RAPIDONE_GPU_BACKEND").ok()?.to_ascii_lowercase())
}

// ---- What is kept between launches ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    /// The helper rendered with it.
    Works,
    /// The helper crashed with it, twice.
    CrashedInCheck,
    /// RapidOne ended while starting it.
    CrashedInApp,
}

impl Verdict {
    fn crashed(self) -> bool {
        self != Verdict::Works
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Kept {
    /// The Render setting (None: never said here).
    mode: Option<RenderMode>,
    /// The driver and version the verdicts are for (`fingerprint`).
    graphics: String,
    verdicts: BTreeMap<Api, Verdict>,
}

impl Kept {
    /// The verdicts only count for the same driver and the same RapidOne.
    fn on(mut self, graphics: String) -> Kept {
        if self.graphics != graphics {
            self.verdicts.clear();
            self.graphics = graphics;
        }
        self
    }

    fn crashed(&self, api: Api) -> bool {
        self.verdicts.get(&api).is_some_and(|v| v.crashed())
    }

    fn works(&self) -> Option<Api> {
        platform_order().into_iter().find(|a| self.verdicts.get(a) == Some(&Verdict::Works))
    }

    /// Nothing for a helper to find out.
    fn settled(&self) -> bool {
        self.works().is_some() || platform_order().into_iter().all(|a| self.crashed(a))
    }

    fn read(dir: &Path) -> Kept {
        std::fs::read(dir.join(STATE_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Written beside and moved into place, so a crash can't leave half a file.
    fn write(&self, dir: &Path) {
        let new = dir.join(format!("{STATE_FILE}.new"));
        let done = std::fs::create_dir_all(dir)
            .and_then(|_| std::fs::write(&new, serde_json::to_vec_pretty(self).unwrap_or_default()))
            .and_then(|_| std::fs::rename(&new, dir.join(STATE_FILE)));
        if let Err(e) = done {
            eprintln!("[gpu] what the graphics check found couldn't be kept: {e}");
        }
    }
}

/// The app's data folder (Tauri's `app_local_data_dir`, worked out as `applog.rs` does).
fn data_dir() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join(crate::applog::IDENTIFIER))
}

// ---- The mark: "RapidOne is starting this API now" ------------------------------------------------

/// The file named above, open and locked while an API is being started. The system lets the lock go
/// however the process ends, so what a second RapidOne (or the next launch) finds in it unlocked was
/// left by one that died; a second RapidOne running beside this one can't take it for a crash.
struct Mark(File);

impl Mark {
    /// What the last session left: the API it ended in the middle of starting.
    fn left(dir: &Path) -> Option<Api> {
        let mut f = File::options().read(true).write(true).open(dir.join(MARK_FILE)).ok()?;
        f.try_lock().ok()?;
        let mut id = String::new();
        f.read_to_string(&mut id).ok()?;
        let _ = f.set_len(0);
        Api::from_id(id.trim())
    }

    /// None: the file can't be made, or another RapidOne is starting its GPU just now.
    fn set(dir: &Path, api: Api) -> Option<Mark> {
        std::fs::create_dir_all(dir).ok()?;
        let mut f = File::options().read(true).write(true).create(true).truncate(false).open(dir.join(MARK_FILE)).ok()?;
        f.try_lock().ok()?;
        f.set_len(0).ok()?;
        f.seek(SeekFrom::Start(0)).ok()?;
        f.write_all(api.id().as_bytes()).ok()?;
        // Onto the disk: a driver can take the whole computer down, not only RapidOne.
        let _ = f.sync_data();
        Some(Mark(f))
    }

    fn clear(self) {
        let _ = self.0.set_len(0);
        let _ = self.0.sync_data();
        let _ = self.0.unlock();
    }
}

// ---- The session's state --------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Not the app (tests, the measuring tools) or a Mac: no check, the platform's order.
    Off,
    /// The app, nothing known about this driver yet; the first to want the GPU starts the check.
    ToDo,
    Running(Instant),
    Done,
}

struct Session {
    stage: Stage,
    dir: PathBuf,
    kept: Kept,
    /// Helpers that never answered: left alone until the next launch.
    hung: Vec<Api>,
    /// Something was found to crash in this session (or in the end of the last): the page says so.
    news: bool,
    /// APIs RapidOne itself has rendered with in this session: no mark needed any more.
    proven: Vec<Api>,
    mark: Option<(Api, Mark)>,
}

static SESSION: Mutex<Session> = Mutex::new(Session {
    stage: Stage::Off,
    dir: PathBuf::new(),
    kept: Kept { mode: None, graphics: String::new(), verdicts: BTreeMap::new() },
    hung: Vec::new(),
    news: false,
    proven: Vec::new(),
    mark: None,
});
static CHANGED: Condvar = Condvar::new();
/// Set in the helper: the one API it tries.
static ONLY: Mutex<Option<Api>> = Mutex::new(None);
/// The Render setting the launch itself used (`launched_as`).
static LAUNCHED: Mutex<Option<RenderMode>> = Mutex::new(None);

fn session() -> MutexGuard<'static, Session> {
    SESSION.lock().unwrap_or_else(|p| p.into_inner())
}

/// The app is starting: read what's kept, and whether the last session ended while starting the GPU.
/// Returns the Render setting kept (None: not known here yet, the page says it as it loads).
/// Doesn't touch the graphics driver.
pub fn begin() -> Option<RenderMode> {
    let Some(dir) = data_dir() else { return Some(RenderMode::Auto) };
    let before = Kept::read(&dir);
    let mut kept = before.clone().on(fingerprint());
    let mut s = session();
    if let Some(api) = Mark::left(&dir) {
        eprintln!("[gpu] RapidOne ended last time while starting the graphics card with {}: skipped from now on", api.name());
        kept.verdicts.insert(api, Verdict::CrashedInApp);
        s.news = true;
    }
    if kept != before {
        kept.write(&dir);
    }
    s.stage = if forced().is_some() || kept.settled() { Stage::Done } else { Stage::ToDo };
    let mode = kept.mode;
    s.kept = kept;
    s.dir = dir;
    mode
}

/// The launch has set the Render setting itself (and started the GPU for it, unless CPU).
pub fn set_launched(mode: RenderMode) {
    *LAUNCHED.lock().unwrap_or_else(|p| p.into_inner()) = Some(mode);
}

/// Whether the launch already did what the page asks for as it loads.
pub fn launched_as(mode: RenderMode) -> bool {
    *LAUNCHED.lock().unwrap_or_else(|p| p.into_inner()) == Some(mode)
}

/// Keeps the Render setting for the next launch.
pub fn keep_mode(mode: RenderMode) {
    let mut s = session();
    if s.stage != Stage::Off && s.kept.mode != Some(mode) {
        s.kept.mode = Some(mode);
        s.kept.write(&s.dir);
    }
}

/// The person chose GPU in the menu: anything skipped is tried again. True if there was something.
pub fn retry() -> bool {
    let mut s = session();
    let any = s.kept.verdicts.values().any(|v| v.crashed()) || !s.hung.is_empty();
    if s.stage != Stage::Done || forced().is_some() || !any {
        return false;
    }
    s.kept.verdicts.clear();
    s.hung.clear();
    s.news = false;
    s.stage = Stage::ToDo;
    s.kept.write(&s.dir);
    true
}

/// The graphics APIs the GPU engines may use, in order; the check is run first if it's needed. Err:
/// it has been running for `RENDERS_WAIT`, or nothing is left to use.
pub fn order() -> Result<Vec<Api>, String> {
    if let Some(only) = *ONLY.lock().unwrap_or_else(|p| p.into_inner()) {
        return Ok(vec![only]);
    }
    if let Some(api) = forced() {
        return Ok(vec![api]);
    }
    let mut s = session();
    loop {
        match s.stage {
            Stage::Off => return Ok(platform_order()),
            Stage::Done => {
                let left: Vec<Api> = platform_order().into_iter().filter(|a| !s.kept.crashed(*a) && !s.hung.contains(a)).collect();
                return if left.is_empty() { Err("the graphics driver crashed or stopped answering earlier".into()) } else { Ok(left) };
            }
            Stage::ToDo => {
                s.stage = Stage::Running(Instant::now());
                let started = std::thread::Builder::new().name("gpu-check".into()).spawn(run_check);
                if started.is_err() {
                    s.stage = Stage::Done;
                }
            }
            Stage::Running(since) => {
                let Some(left) = RENDERS_WAIT.checked_sub(since.elapsed()) else {
                    return Err(STILL_CHECKING.into());
                };
                s = CHANGED.wait_timeout(s, left).unwrap_or_else(|p| p.into_inner()).0;
            }
        }
    }
}

/// Waits until the check, if one is needed, is over.
pub fn wait() {
    while order().is_err_and(|why| why == STILL_CHECKING) {
        let s = session();
        if matches!(s.stage, Stage::Running(_)) {
            drop(CHANGED.wait_timeout(s, Duration::from_secs(5)));
        }
    }
}

/// `order`'s error while the check is still running.
const STILL_CHECKING: &str = "the graphics card is still being tested";

/// One line on what is skipped and what is used instead, for the GPU menu and the pop-up; and whether
/// it was found out just now (the pop-up is for that).
pub fn skipped() -> (Option<String>, bool) {
    let s = session();
    if s.stage != Stage::Done || forced().is_some() {
        return (None, false);
    }
    (describe(&s.kept), s.news)
}

fn describe(kept: &Kept) -> Option<String> {
    let of = |v: Verdict| {
        let names: Vec<&str> = platform_order().into_iter().filter(|a| kept.verdicts.get(a) == Some(&v)).map(Api::name).collect();
        (!names.is_empty()).then(|| names.join(" and "))
    };
    let mut text = String::new();
    if let Some(names) = of(Verdict::CrashedInApp) {
        text.push_str(&format!("RapidOne closed unexpectedly while starting the graphics card with {names}. "));
    }
    if let Some(names) = of(Verdict::CrashedInCheck) {
        text.push_str(&format!("The graphics driver crashed when RapidOne tested it with {names}. "));
    }
    if text.is_empty() {
        return None;
    }
    text.push_str(&match kept.works() {
        Some(api) => format!("RapidOne now uses {} instead.", api.name()),
        None => "RapidOne now renders photos on the processor instead.".to_string(),
    });
    Some(text)
}

// ---- RapidOne's own first start of an API ---------------------------------------------------------

/// RapidOne itself is about to start this API: marked until `rendered` or `unmark`.
pub fn starting(api: Api) {
    let mut s = session();
    if s.stage != Stage::Done || forced().is_some() || s.proven.contains(&api) {
        return;
    }
    // The last API tried gave an error, not a crash: its mark makes way.
    if let Some((_, mark)) = s.mark.take() {
        mark.clear();
    }
    s.mark = Mark::set(&s.dir, api).map(|m| (api, m));
    drop(s);
    crash_for_testing(api, "-app");
}

/// A render came back from the GPU: this API is fine. (Every render says so; only the first has a mark.)
pub fn rendered() {
    if let Some((api, mark)) = take_mark() {
        mark.clear();
        session().proven.push(api);
    }
}

/// Not a crash: the GPU gave an error, Deblur's engine has started, or RapidOne is closing normally.
pub fn unmark() {
    if let Some((_, mark)) = take_mark() {
        mark.clear();
    }
}

fn take_mark() -> Option<(Api, Mark)> {
    session().mark.take()
}

// ---- The check ------------------------------------------------------------------------------------

/// How a helper's try ended.
#[derive(Clone, Debug, PartialEq)]
enum Answer {
    /// Rendered; the card's name.
    Works(String),
    /// No GPU for this API, or an error: nothing crashed.
    Nothing(String),
    Crashed(String),
    Hung,
    /// The helper couldn't be started: RapidOne tries by itself, as 1.4 did (the mark still guards it).
    NoHelper(String),
}

/// Tries the APIs in order until one works. `ask` runs a helper.
fn check(mut kept: Kept, mut ask: impl FnMut(Api) -> Answer) -> (Kept, Vec<Api>, bool) {
    let (mut hung, mut news) = (Vec::new(), false);
    for api in platform_order() {
        if kept.crashed(api) {
            continue;
        }
        let mut answer = ask(api);
        if let Answer::Crashed(_) = answer {
            // Once more, so one stray crash isn't held against it.
            answer = ask(api);
        }
        match answer {
            Answer::Works(_) => {
                kept.verdicts.insert(api, Verdict::Works);
                break;
            }
            Answer::Nothing(_) => {}
            Answer::Crashed(_) => {
                kept.verdicts.insert(api, Verdict::CrashedInCheck);
                news = true;
            }
            Answer::Hung => hung.push(api),
            Answer::NoHelper(_) => break,
        }
    }
    (kept, hung, news)
}

/// Whether a helper is trying the graphics card now.
pub fn running() -> bool {
    matches!(session().stage, Stage::Running(_))
}

fn run_check() {
    super::tell();
    let before = session().kept.clone();
    let (after, hung, news) = check(before.clone(), |api| {
        let t = Instant::now();
        let answer = ask_helper(api);
        eprintln!("[gpu] tested {} in {:.2} s: {answer:?}", api.name(), t.elapsed().as_secs_f32());
        answer
    });
    let mut s = session();
    // The Render setting may have changed meanwhile.
    s.kept.verdicts = after.verdicts;
    if s.kept.verdicts != before.verdicts {
        s.kept.write(&s.dir);
    }
    s.hung = hung;
    s.news |= news;
    s.stage = Stage::Done;
    drop(s);
    CHANGED.notify_all();
    super::tell();
}

fn ask_helper(api: Api) -> Answer {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return Answer::NoHelper(e.to_string()),
    };
    let mut cmd = Command::new(exe);
    cmd.args([HELPER_ARG, api.id()]);
    run_helper(cmd, HELPER_MOST)
}

fn run_helper(mut cmd: Command, most: Duration) -> Answer {
    // What the driver says on stderr goes into the log with everything else.
    cmd.stdin(Stdio::null()).stdout(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Answer::NoHelper(e.to_string()),
    };
    // Its answer, read on a thread so a hang can be timed out. The answer counts as soon as it's
    // said: a driver that trips while the helper is ending has still rendered.
    let (tell, told) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(out).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line).into_owned();
                if let Some(at) = line.find(ANSWER) {
                    let _ = tell.send(line[at + ANSWER.len()..].trim().to_string());
                }
            }
        });
    }
    match told.recv_timeout(most) {
        Ok(answer) => {
            // It ends by itself; no need to wait for that.
            std::thread::spawn(move || drop(child.wait()));
            match answer.split_once(' ') {
                Some(("works", name)) => Answer::Works(name.to_string()),
                _ => Answer::Nothing(answer.strip_prefix("nothing ").unwrap_or(&answer).to_string()),
            }
        }
        Err(RecvTimeoutError::Timeout) => {
            stop(child);
            Answer::Hung
        }
        // Its output closed without an answer: it's gone, or going (the system's crash report first).
        Err(RecvTimeoutError::Disconnected) => {
            let end = Instant::now() + most;
            while Instant::now() < end {
                if let Ok(Some(status)) = child.try_wait() {
                    return Answer::Crashed(status.to_string());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            stop(child);
            Answer::Hung
        }
    }
}

/// Not waited for here: a process stuck inside a driver may not go even now.
fn stop(mut child: std::process::Child) {
    let _ = child.kill();
    std::thread::spawn(move || drop(child.wait()));
}

/// Called first thing by `main`: in a helper, tries its API and never returns. Nothing else of the app
/// has started: no log, no window.
pub fn helper_main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(HELPER_ARG) {
        return;
    }
    let Some(api) = args.next().and_then(|a| Api::from_id(&a)) else { std::process::exit(2) };
    // Windows: no "has stopped working" box for a crash that's expected here.
    #[cfg(windows)]
    // SAFETY: sets this process's own error mode; no memory is involved.
    unsafe {
        use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    }
    // Should RapidOne go before it could stop a hung helper: it stops itself.
    std::thread::spawn(|| {
        std::thread::sleep(HELPER_MOST + Duration::from_secs(5));
        std::process::abort();
    });
    *ONLY.lock().unwrap_or_else(|p| p.into_inner()) = Some(api);
    crash_for_testing(api, "");
    super::set_mode(RenderMode::Auto);
    super::warm_render();
    let st = super::status();
    let said = match (st.on_gpu, st.adapter, st.note) {
        (true, name, _) => format!("works {}", name.unwrap_or_default()),
        (_, _, why) => format!("nothing {}", why.unwrap_or_default()),
    };
    println!("{ANSWER} {}", said.replace(['\r', '\n'], " "));
    let _ = std::io::stdout().flush();
    std::process::exit(0);
}

/// `RAPIDONE_GPU_CRASH` (see the top): a real fault, as a driver's would be.
fn crash_for_testing(api: Api, place: &str) {
    let Ok(want) = std::env::var("RAPIDONE_GPU_CRASH") else { return };
    let is = |what: String| want.split(',').any(|w| w.trim().eq_ignore_ascii_case(&what));
    if is(format!("{}{place}", api.id())) {
        eprintln!("[gpu] RAPIDONE_GPU_CRASH: crashing in {} on purpose", api.name());
        // SAFETY: not safe, on purpose: a write to an address no program has, only when asked for by the variable above.
        unsafe { std::ptr::without_provenance_mut::<u32>(16).write_volatile(1) };
    }
    if place.is_empty() && is(format!("{}-hang", api.id())) {
        eprintln!("[gpu] RAPIDONE_GPU_CRASH: hanging in {} on purpose", api.name());
        loop {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

// ---- Which driver this is -------------------------------------------------------------------------

/// The graphics cards and driver versions, with RapidOne's own version (its shaders change with it).
/// Read from the registry or from files, never from the driver itself.
fn fingerprint() -> String {
    format!("RapidOne {}; {}", env!("CARGO_PKG_VERSION"), drivers())
}

/// Windows: each display adapter's name and driver version, from its place in the registry.
#[cfg(windows)]
fn drivers() -> String {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let value = |key: &str, name: &str| {
        let mut buf = [0u16; 256];
        let mut bytes = std::mem::size_of_val(&buf) as u32;
        // SAFETY: both names end in a zero, `bytes` is the buffer's size, and both outlive the call.
        let done = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes)
        };
        (done == 0).then(|| String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]).trim_end_matches('\0').to_string())
    };
    // The "Display adapters" class: 0000, 0001, ... one for each card (gaps where one was removed).
    let cards: Vec<String> = (0..32)
        .filter_map(|i| {
            let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{i:04}");
            let version = value(&key, "DriverVersion")?;
            Some(format!("{} {version}", value(&key, "DriverDesc").unwrap_or_default()))
        })
        .collect();
    cards.join(", ")
}

/// Linux: the cards (PCI ids), the kernel (its half of the driver), NVIDIA's version, and the Vulkan
/// drivers installed, by their description files and libraries.
#[cfg(target_os = "linux")]
fn drivers() -> String {
    use std::os::unix::fs::MetadataExt;
    let text = |p: &str| std::fs::read_to_string(p).ok().map(|s| s.trim().to_string());
    let stamp = |p: &Path| std::fs::metadata(p).ok().map(|m| format!("{} {} {}", p.display(), m.len(), m.mtime()));
    let listed = |dir: &str, keep: &dyn Fn(&str) -> bool| {
        let mut names: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| keep(n)).collect();
        names.sort();
        names
    };
    let mut out = vec![text("/proc/sys/kernel/osrelease").unwrap_or_default()];
    out.extend(text("/sys/module/nvidia/version").map(|v| format!("nvidia {v}")));
    for card in listed("/sys/class/drm", &|n| n.starts_with("card") && !n.contains('-')) {
        let id = |what: &str| text(&format!("/sys/class/drm/{card}/device/{what}")).unwrap_or_default();
        out.push(format!("{}:{}", id("vendor"), id("device")));
    }
    for dir in ["/usr/share/vulkan/icd.d", "/usr/local/share/vulkan/icd.d", "/etc/vulkan/icd.d"] {
        for file in listed(dir, &|n| n.ends_with(".json")) {
            let path = Path::new(dir).join(file);
            out.extend(stamp(&path));
            // Its library: a full path, or a name the system looks up in the usual folders.
            let json: Option<serde_json::Value> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok());
            if let Some(lib) = json.as_ref().and_then(|j| j["ICD"]["library_path"].as_str()) {
                let places = ["", "/usr/lib/", "/usr/lib64/", "/usr/lib/x86_64-linux-gnu/", "/usr/lib/aarch64-linux-gnu/"];
                out.extend(places.iter().find_map(|d| stamp(Path::new(&format!("{d}{lib}"))).filter(|_| lib.starts_with('/') || !d.is_empty())));
            }
        }
    }
    // Which of them are used can be set from outside too.
    out.extend(["VK_DRIVER_FILES", "VK_ICD_FILENAMES"].iter().filter_map(|v| std::env::var(v).ok().map(|x| format!("{v}={x}"))));
    out.join(", ")
}

#[cfg(not(any(windows, target_os = "linux")))]
fn drivers() -> String {
    String::new()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// The mark's test and the one that starts processes, one at a time: a process being started holds
    /// copies of every open file, locks too, for the moment before its own program replaces it.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rapidone-gpu-check-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sh(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    /// Each way a helper can end, with real processes.
    #[test]
    fn a_helpers_end_is_told_apart() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let most = Duration::from_secs(20);
        assert_eq!(run_helper(sh("echo from the driver; echo 'rapidone-gpu-check: works A card (Vulkan)'"), most), Answer::Works("A card (Vulkan)".into()));
        assert_eq!(run_helper(sh("echo 'rapidone-gpu-check: nothing no usable GPU'"), most), Answer::Nothing("no usable GPU".into()));
        assert!(matches!(run_helper(sh("kill -SEGV $$"), most), Answer::Crashed(how) if how.contains("SIGSEGV")));
        // A crash after the answer (the driver taking itself down) doesn't count.
        assert_eq!(run_helper(sh("echo 'rapidone-gpu-check: works A'; kill -SEGV $$"), most), Answer::Works("A".into()));
        assert!(matches!(run_helper(Command::new("/nowhere/rapidone"), most), Answer::NoHelper(_)));
        let t = Instant::now();
        assert_eq!(run_helper(sh("exec sleep 30"), Duration::from_millis(300)), Answer::Hung);
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn only_a_second_crash_counts() {
        let crash = || Answer::Crashed("signal".into());
        let run = |answers: Vec<Answer>| {
            let mut a = answers.into_iter();
            check(Kept::default(), |_| a.next().expect("asked once too often"))
        };
        let (kept, _, news) = run(vec![crash(), Answer::Works("A".into())]);
        assert_eq!((kept.works(), news), (Some(Api::Vulkan), false));
        let (kept, _, news) = run(vec![crash(), crash()]);
        assert!(kept.crashed(Api::Vulkan) && kept.settled() && news);
        assert!(describe(&kept).unwrap().contains("tested it with Vulkan. RapidOne now renders photos on the processor"));
        // An error or a hang isn't kept: looked at again at the next launch.
        let (kept, hung, _) = run(vec![Answer::Nothing("none".into())]);
        assert!(!kept.settled() && hung.is_empty() && describe(&kept).is_none());
        let (kept, hung, _) = run(vec![Answer::Hung]);
        assert!(!kept.settled() && hung == [Api::Vulkan]);
    }

    #[test]
    fn verdicts_go_with_the_driver_and_the_setting_stays() {
        let d = dir("kept");
        let mut kept = Kept { mode: Some(RenderMode::Cpu), ..Default::default() }.on("driver 1".into());
        kept.verdicts.insert(Api::Vulkan, Verdict::CrashedInApp);
        kept.write(&d);
        assert_eq!(Kept::read(&d), kept);
        assert!(Kept::read(&d).on("driver 1".into()).crashed(Api::Vulkan));
        let newer = Kept::read(&d).on("driver 2".into());
        assert!(newer.verdicts.is_empty() && newer.mode == Some(RenderMode::Cpu));
        std::fs::write(d.join(STATE_FILE), b"{ half").unwrap();
        assert_eq!(Kept::read(&d), Kept::default());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_mark_is_a_crash_only_when_nobody_holds_it() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let d = dir("mark");
        assert_eq!(Mark::left(&d), None);
        let mark = Mark::set(&d, Api::Vulkan).unwrap();
        // Held: another RapidOne is starting its GPU, not a crash.
        assert_eq!(Mark::left(&d), None);
        assert!(Mark::set(&d, Api::Vulkan).is_none());
        // The process gone without clearing it.
        drop(mark);
        assert_eq!(Mark::left(&d), Some(Api::Vulkan));
        // Told once.
        assert_eq!(Mark::left(&d), None);
        Mark::set(&d, Api::Dx12).unwrap().clear();
        assert_eq!(Mark::left(&d), None);
        std::fs::remove_dir_all(d).unwrap();
    }
}
