//! The app's log (Chris, 16 Dec: "an app log application wide"). Everything RapidOne already prints
//! (its own messages and the Cull and Retouch modules', on stdout and stderr), the page's errors (Edit,
//! Cull, Retouch, Stack and Stretch all run in the one page, `src/appLog.ts`), a panic's message and
//! place, and a hard crash's signal or exception code all go to one file in the app's log folder:
//!
//! - Linux / Windows: `<local app data>/com.chriscork.rapidone/logs/rapidone.log`
//! - macOS: `~/Library/Logs/com.chriscork.rapidone/rapidone.log`
//!
//! (Tauri's own `app_log_dir`, worked out here without Tauri so it is open before the window is made:
//! a window that can't be made is logged too.) At 5 MB it becomes `rapidone.old.log` and a new one
//! starts, so the two never take more than 10 MB. A release build stops at once on a panic
//! (`panic = "abort"`) and has no console on Windows, so before this a crash left nothing behind.
//!
//! Nothing leaves the computer by itself. The bug report form offers the log's last lines with home
//! folders, the user name and folder names hidden (`hide_private`), shown first and untickable.
//!
//! What it can't catch: a crash of the web view's own process (WebView2 on Windows; WebKitGTK's is
//! noted on Linux, `watch_web_process`), and the last lines printed just before a hard crash, still
//! on their way through the pipe.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The app's identifier (tauri.conf.json), which names its folders.
pub(crate) const IDENTIFIER: &str = "com.chriscork.rapidone";
const FILE: &str = "rapidone.log";
const OLD_FILE: &str = "rapidone.old.log";
/// Present while the app runs, removed on a normal quit: still there at the next start means the last
/// session ended some other way (a crash, a forced quit, the power going).
const RUNNING_FILE: &str = "running";
/// Past this the log starts again (the last one kept as `rapidone.old.log`).
const MAX_BYTES: u64 = 5 << 20;
/// A line longer than this is cut (one runaway message can't fill the log).
const MAX_LINE: usize = 4000;
/// Each session starts with a line beginning with this.
const SESSION_MARK: &str = "==== RapidOne ";

struct Log {
    dir: PathBuf,
    file: File,
    written: u64,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);
static LAST_UNCLEAN: AtomicBool = AtomicBool::new(false);

fn log_lock() -> std::sync::MutexGuard<'static, Option<Log>> {
    LOG.lock().unwrap_or_else(|p| p.into_inner())
}

/// The log folder, as Tauri's `app_log_dir` gives it.
fn log_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(dirs::home_dir()?.join("Library").join("Logs").join(IDENTIFIER))
    } else {
        Some(dirs::data_local_dir()?.join(IDENTIFIER).join("logs"))
    }
}

/// The log file's path (for the bug report's "Show the log file").
pub fn path() -> Option<PathBuf> {
    log_lock().as_ref().map(|l| l.dir.join(FILE))
}

/// Whether the session before this one ended without RapidOne closing normally.
pub fn last_unclean() -> bool {
    LAST_UNCLEAN.load(Ordering::Relaxed)
}

/// "2026-12-16 13:22:15Z" (UTC, so it reads the same on every computer).
fn stamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

/// Days since 1970-01-01 as a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn open(dir: &Path) -> Option<(File, u64)> {
    let file = OpenOptions::new().create(true).append(true).open(dir.join(FILE)).ok()?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    Some((file, len))
}

/// One line into the log: `[source] text`, stamped. Never panics, never blocks on anything but the
/// file itself; a log that can't be written is skipped.
pub fn line(source: &str, text: &str) {
    let mut text = text.trim_end();
    if text.len() > MAX_LINE {
        let mut cut = MAX_LINE;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text = &text[..cut];
    }
    let entry = format!("{} [{source}] {text}\n", stamp());
    let mut guard = log_lock();
    let Some(log) = guard.as_mut() else { return };
    if log.written + entry.len() as u64 > MAX_BYTES {
        let _ = log.file.flush();
        let _ = std::fs::rename(log.dir.join(FILE), log.dir.join(OLD_FILE));
        if let Some((file, len)) = open(&log.dir) {
            log.file = file;
            log.written = len;
        }
    }
    if log.file.write_all(entry.as_bytes()).is_ok() {
        log.written += entry.len() as u64;
    }
}

/// Starts the log: called first thing as the app starts (`lib.rs::run`), before Tauri. Opens the
/// file, notes whether the last session ended normally, and catches panics, hard crashes and
/// everything printed from now on. Quick: a file opened, two pipes and two threads.
pub fn start() {
    let Some(dir) = log_dir() else { return };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    // Too big already (a long last session): start a new one now.
    if std::fs::metadata(dir.join(FILE)).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(dir.join(FILE), dir.join(OLD_FILE));
    }
    let running = dir.join(RUNNING_FILE);
    let unclean = running.exists();
    LAST_UNCLEAN.store(unclean, Ordering::Relaxed);
    let _ = std::fs::write(&running, b"");
    let Some((file, written)) = open(&dir) else { return };
    crash::install(&dir.join(FILE));
    *log_lock() = Some(Log { dir, file, written });
    let build = if cfg!(debug_assertions) { "development copy" } else { "installed" };
    let legacy = if cfg!(feature = "legacy") { " Legacy" } else { "" };
    line(
        "app",
        &format!("{SESSION_MARK}{}{legacy} ({build}) on {} {}, started", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH),
    );
    if unclean {
        line("app", "The last session didn't close normally (a crash, a forced quit or the power going off).");
    }
    install_panic_hook();
    capture::start();
}

/// A normal quit (`RunEvent::Exit`): said in the log, and the next start won't call it a crash.
pub fn clean_exit() {
    // Closed while the graphics card was still starting: not a crash of it.
    crate::gpu::check::unmark();
    line("app", "Closed normally.");
    let guard = log_lock();
    if let Some(log) = guard.as_ref() {
        let _ = std::fs::remove_file(log.dir.join(RUNNING_FILE));
    }
}

/// Set once stderr goes into the log (`capture`): the panic hook then says it itself, in the log and
/// on the terminal, rather than through stderr, whose last lines may not reach either before an abort.
static CAPTURED: AtomicBool = AtomicBool::new(false);

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let place = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        // A release build stops the app straight after this (panic = "abort"); a development copy
        // has symbols, so its backtrace is worth keeping too.
        let mut text = format!("PANIC on thread '{name}' at {place}: {what}");
        if cfg!(debug_assertions) {
            text.push_str(&format!("\n{}", std::backtrace::Backtrace::force_capture()));
        }
        if !CAPTURED.load(Ordering::Relaxed) {
            previous(info);
        } else {
            crash::write_terminal(format!("{text}\n").as_bytes());
        }
        // try_lock: a panic while this thread held the log's lock mustn't wait for itself.
        match LOG.try_lock() {
            Ok(mut guard) => {
                if let Some(log) = guard.as_mut() {
                    let _ = log.file.write_all(format!("{} [panic] {text}\n", stamp()).as_bytes());
                    let _ = log.file.flush();
                }
            }
            Err(_) => crash::write_raw(format!("{} [panic] {text}\n", stamp()).as_bytes()),
        }
    }));
}

/// Everything printed (stdout and stderr: RapidOne's own messages, the modules', and any child
/// process that shares them) also goes to the log. The print still goes where it went before (the
/// terminal of a development copy; nowhere in a Windows release), so nothing else changes.
mod capture {
    use super::*;

    pub fn start() {
        for (source, err) in [("out", false), ("err", true)] {
            let Ok((reader, writer)) = std::io::pipe() else { continue };
            let Some(original) = redirect(writer, err) else { continue };
            if err {
                CAPTURED.store(true, Ordering::Relaxed);
                if let Some(o) = original.as_ref() {
                    crash::set_terminal(o);
                }
            }
            let _ = std::thread::Builder::new().name(format!("applog-{source}")).spawn(move || pump(reader, original, source));
        }
    }

    /// Lines from the pipe to the log and to where the stream went before. Runs for the app's life:
    /// if it stopped, a full pipe would hold up every print. A child process sharing stderr (Retouch's
    /// engine) can write progress bars that never end a line: past `PENDING_MAX` it's logged as it is.
    fn pump(mut reader: std::io::PipeReader, mut original: Option<File>, source: &'static str) {
        const PENDING_MAX: usize = 16 << 10;
        let mut chunk = [0u8; 8192];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            let n = match reader.read(&mut chunk) {
                Ok(0) => return,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            if let Some(o) = original.as_mut() {
                if o.write_all(&chunk[..n]).is_err() {
                    original = None;
                }
            }
            pending.extend_from_slice(&chunk[..n]);
            while let Some(end) = pending.iter().position(|&b| b == b'\n') {
                let text = String::from_utf8_lossy(&pending[..end]).into_owned();
                pending.drain(..=end);
                log_text(source, &text);
            }
            if pending.len() > PENDING_MAX {
                let text = String::from_utf8_lossy(&pending).into_owned();
                pending.clear();
                log_text(source, &text);
            }
        }
    }

    /// A printed line, with a progress bar's carriage returns kept to its last state.
    fn log_text(source: &str, text: &str) {
        let text = text.trim_end_matches('\r');
        let text = text.rsplit('\r').next().unwrap_or(text);
        if !text.trim().is_empty() {
            line(source, text);
        }
    }

    /// Points stdout (`err` false) or stderr at the pipe; returns where it pointed before (None: it
    /// pointed nowhere), or None overall if it couldn't be changed.
    #[cfg(unix)]
    fn redirect(writer: std::io::PipeWriter, err: bool) -> Option<Option<File>> {
        use std::os::fd::{FromRawFd, IntoRawFd};
        let fd = if err { 2 } else { 1 };
        // SAFETY: dup / dup2 on the process's own standard descriptors and the pipe's write end,
        // which this function owns; no memory is involved.
        unsafe {
            let saved = libc::dup(fd);
            let w = writer.into_raw_fd();
            if libc::dup2(w, fd) < 0 {
                libc::close(w);
                if saved >= 0 {
                    libc::close(saved);
                }
                return None;
            }
            libc::close(w);
            Some((saved >= 0).then(|| File::from_raw_fd(saved)))
        }
    }

    #[cfg(windows)]
    fn redirect(writer: std::io::PipeWriter, err: bool) -> Option<Option<File>> {
        use std::os::windows::io::{FromRawHandle, IntoRawHandle};
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
        let which = if err { STD_ERROR_HANDLE } else { STD_OUTPUT_HANDLE };
        // SAFETY: reads and sets the process's standard handle; the pipe's write end is handed over
        // for the app's life (Rust's prints look the handle up on every write).
        unsafe {
            let before = GetStdHandle(which);
            let w = writer.into_raw_handle();
            if SetStdHandle(which, w as _) == 0 {
                drop(File::from_raw_handle(w));
                return None;
            }
            let original = (!before.is_null() && before != INVALID_HANDLE_VALUE).then(|| File::from_raw_handle(before as _));
            Some(original)
        }
    }

    #[cfg(not(any(unix, windows)))]
    fn redirect(_writer: std::io::PipeWriter, _err: bool) -> Option<Option<File>> {
        None
    }
}

/// A hard crash (a fault in a graphics driver, say: no panic, the system stops the app): one line
/// with the signal (Linux, macOS) or exception code (Windows), written straight to the file from the
/// crash handler, which may use nothing but a plain write. The system's own handling then goes on.
mod crash {
    use super::*;

    #[cfg(unix)]
    static FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
    #[cfg(windows)]
    static HANDLE: std::sync::atomic::AtomicPtr<std::ffi::c_void> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

    // Where stderr went before it was captured (a development copy's terminal), for the crash lines.
    #[cfg(unix)]
    static TERM_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
    #[cfg(windows)]
    static TERM_HANDLE: std::sync::atomic::AtomicPtr<std::ffi::c_void> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

    /// `terminal`: the original stderr, kept open by `capture` for the app's life.
    pub fn set_terminal(terminal: &File) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            TERM_FD.store(terminal.as_raw_fd(), Ordering::Relaxed);
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            TERM_HANDLE.store(terminal.as_raw_handle() as _, Ordering::Relaxed);
        }
        #[cfg(not(any(unix, windows)))]
        let _ = terminal;
    }

    /// Bytes straight to the original stderr, if there was one.
    pub fn write_terminal(bytes: &[u8]) {
        #[cfg(unix)]
        write_fd(TERM_FD.load(Ordering::Relaxed), bytes);
        #[cfg(windows)]
        write_handle(TERM_HANDLE.load(Ordering::Relaxed), bytes);
        #[cfg(not(any(unix, windows)))]
        let _ = bytes;
    }

    #[cfg(unix)]
    fn write_fd(fd: i32, bytes: &[u8]) {
        if fd >= 0 {
            // SAFETY: a plain write of a byte slice to a descriptor kept open for the app's life.
            unsafe {
                libc::write(fd, bytes.as_ptr().cast(), bytes.len());
            }
        }
    }

    #[cfg(windows)]
    fn write_handle(h: *mut std::ffi::c_void, bytes: &[u8]) {
        if !h.is_null() {
            let mut done = 0u32;
            // SAFETY: WriteFile of a byte slice to a handle kept open for the app's life.
            unsafe {
                windows_sys::Win32::Storage::FileSystem::WriteFile(h as _, bytes.as_ptr(), bytes.len() as u32, &mut done, std::ptr::null_mut());
            }
        }
    }

    /// Bytes straight to the log (the crash handlers' and the panic hook's way when the lock is held).
    pub fn write_raw(bytes: &[u8]) {
        #[cfg(unix)]
        write_fd(FD.load(Ordering::Relaxed), bytes);
        #[cfg(windows)]
        write_handle(HANDLE.load(Ordering::Relaxed), bytes);
        #[cfg(not(any(unix, windows)))]
        let _ = bytes;
    }

    /// A crash line to the log and the terminal.
    fn say(bytes: &[u8]) {
        write_raw(bytes);
        write_terminal(bytes);
    }

    /// `n` in decimal (or hex) into `out` without allocating; returns the bytes used.
    fn number(mut n: u64, hex: bool, out: &mut [u8; 24]) -> usize {
        let base = if hex { 16 } else { 10 };
        let mut tmp = [0u8; 24];
        let mut i = 0;
        loop {
            let d = (n % base) as u8;
            tmp[i] = if d < 10 { b'0' + d } else { b'A' + d - 10 };
            i += 1;
            n /= base;
            if n == 0 || i == tmp.len() {
                break;
            }
        }
        for k in 0..i {
            out[k] = tmp[i - 1 - k];
        }
        i
    }

    #[cfg(unix)]
    const SIGNALS: [(libc::c_int, &[u8]); 5] =
        [(libc::SIGSEGV, b"SIGSEGV"), (libc::SIGBUS, b"SIGBUS"), (libc::SIGILL, b"SIGILL"), (libc::SIGFPE, b"SIGFPE"), (libc::SIGABRT, b"SIGABRT")];
    #[cfg(unix)]
    static mut PREVIOUS: [std::mem::MaybeUninit<libc::sigaction>; 5] = [const { std::mem::MaybeUninit::uninit() }; 5];

    #[cfg(unix)]
    extern "C" fn on_signal(sig: libc::c_int) {
        let name: &[u8] = SIGNALS.iter().find(|(s, _)| *s == sig).map(|(_, n)| *n).unwrap_or(b"a signal");
        say(b"[crash] RapidOne stopped: ");
        say(name);
        if sig == libc::SIGABRT {
            say(b" (aborted; a panic just above says why, if there was one)\n");
        } else {
            say(b" (signal ");
            let mut buf = [0u8; 24];
            let n = number(sig as u64, false, &mut buf);
            say(&buf[..n]);
            say(b"), a hard crash: a fault outside RapidOne's own error handling, or a thread out of stack\n");
        }
        // Hand back to what handled it before (Rust's stack-overflow check, or the system's default);
        // the fault happens again as this returns and that handler takes it.
        if let Some(i) = SIGNALS.iter().position(|(s, _)| *s == sig) {
            // SAFETY: PREVIOUS[i] was filled by sigaction in `install` before this handler was set.
            unsafe {
                let previous = std::ptr::addr_of!(PREVIOUS[i]).cast::<libc::sigaction>();
                libc::sigaction(sig, previous, std::ptr::null_mut());
            }
        }
    }

    pub fn install(file: &Path) {
        let Ok(handle) = OpenOptions::new().create(true).append(true).open(file) else { return };
        #[cfg(unix)]
        {
            use std::os::fd::IntoRawFd;
            FD.store(handle.into_raw_fd(), Ordering::Relaxed);
            for (i, (sig, _)) in SIGNALS.iter().enumerate() {
                // SAFETY: a handler that only writes to a descriptor, set with sigaction; the old
                // action is saved first so the handler can hand back to it.
                unsafe {
                    let mut action: libc::sigaction = std::mem::zeroed();
                    action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as usize;
                    action.sa_flags = libc::SA_ONSTACK;
                    libc::sigemptyset(&mut action.sa_mask);
                    let previous = std::ptr::addr_of_mut!(PREVIOUS[i]).cast::<libc::sigaction>();
                    libc::sigaction(*sig, &action, previous);
                }
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::IntoRawHandle;
            HANDLE.store(handle.into_raw_handle() as _, Ordering::Relaxed);
            // SAFETY: sets the process's last-chance exception filter, which only writes a line.
            unsafe {
                windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(on_exception));
            }
        }
        #[cfg(not(any(unix, windows)))]
        drop(handle);
    }

    #[cfg(windows)]
    unsafe extern "system" fn on_exception(info: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
        say(b"[crash] RapidOne stopped: Windows exception 0x");
        // SAFETY: Windows passes valid exception pointers to the filter.
        let code = unsafe { info.as_ref().and_then(|p| p.ExceptionRecord.as_ref()).map(|r| r.ExceptionCode as u32 as u64).unwrap_or(0) };
        let mut buf = [0u8; 24];
        let n = number(code, true, &mut buf);
        say(&buf[..n]);
        say(b", a hard crash outside RapidOne's own error handling\r\n");
        // EXCEPTION_CONTINUE_SEARCH: Windows goes on as before (its error report, then the app closes).
        0
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn numbers_without_allocating() {
            let mut b = [0u8; 24];
            let n = super::number(11, false, &mut b);
            assert_eq!(&b[..n], b"11");
            let n = super::number(0xC000_0005, true, &mut b);
            assert_eq!(&b[..n], b"C0000005");
            let n = super::number(0, false, &mut b);
            assert_eq!(&b[..n], b"0");
        }
    }
}

/// Linux: WebKitGTK draws the page in a process of its own; when that process dies the window goes
/// black or blank (public issue #3) and nothing in RapidOne itself fails. Said in the log.
pub fn watch_web_process(app: &tauri::App) {
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        use webkit2gtk::WebViewExt;
        let Some(window) = app.get_webview_window("main") else { return };
        web_process::start_watch();
        let _ = window.with_webview(|webview| {
            webview.inner().connect_web_process_terminated(|_, reason| {
                if reason == webkit2gtk::WebProcessTerminationReason::TerminatedByApi {
                    // quit.rs stops it on purpose as the window closes.
                    line("webview", "The page's web process was stopped for closing.");
                } else {
                    line("webview", &format!("The page's web process ended: {reason:?}. The window may go blank until RapidOne is restarted."));
                    // Which process it was and how it ended, so the system log (journal, coredumpctl)
                    // can be matched to it: some of these crashes leave no core dump.
                    line("webview", &web_process::ended_report());
                }
            });
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// Linux: the page's web processes (WebKitGTK's children of RapidOne), watched from /proc so a crash
/// can be matched to the system log. Their process ids are logged as they start; their memory is
/// sampled every 30 s; when one ends its last memory reading is logged, and its exit status if the
/// kernel still holds it (a process not yet reaped: signal or exit code, from /proc/<pid>/stat).
#[cfg(target_os = "linux")]
mod web_process {
    use super::line;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// pid -> last memory reading in kB (VmRSS), for each web process seen.
    static SEEN: Mutex<BTreeMap<u32, u64>> = Mutex::new(BTreeMap::new());

    /// RapidOne's own children named WebKitWebProcess ("WebKitWebProces" in /proc, cut at 15).
    fn web_children() -> Vec<u32> {
        let mut out = Vec::new();
        let Ok(tasks) = std::fs::read_dir("/proc/self/task") else { return out };
        for task in tasks.flatten() {
            let Ok(children) = std::fs::read_to_string(task.path().join("children")) else { continue };
            for pid in children.split_whitespace().filter_map(|p| p.parse::<u32>().ok()) {
                let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
                if comm.trim_end().starts_with("WebKitWebProces") {
                    out.push(pid);
                }
            }
        }
        out
    }

    fn rss_kb(pid: u32) -> Option<u64> {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        status.lines().find(|l| l.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok()
    }

    fn sample() {
        let pids = web_children();
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        for pid in pids {
            let rss = rss_kb(pid).unwrap_or(0);
            if seen.insert(pid, rss).is_none() {
                line("webview", &format!("The page's web process is pid {pid} ({} MB).", rss / 1024));
            }
        }
    }

    pub fn start_watch() {
        let _ = std::thread::Builder::new().name("web-process-watch".into()).spawn(|| {
            // The page's process starts just after the window: a first look soon, then every 30 s.
            std::thread::sleep(std::time::Duration::from_secs(3));
            loop {
                sample();
                std::thread::sleep(std::time::Duration::from_secs(30));
            }
        });
    }

    /// How a process that is gone (or going) ended, from /proc/<pid>/stat while it is a zombie.
    fn how_it_ended(pid: u32) -> String {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return "already reaped, exit status not seen".into();
        };
        // Fields after the ")" that ends the name: state is the first, exit_code the 50th.
        let Some(rest) = stat.rsplit_once(')').map(|(_, r)| r) else { return "stat unreadable".into() };
        let fields: Vec<&str> = rest.split_whitespace().collect();
        let state = fields.first().copied().unwrap_or("?");
        if state != "Z" && state != "X" {
            return format!("still running (state {state})");
        }
        match fields.get(49).and_then(|c| c.parse::<i32>().ok()) {
            Some(code) if code & 0x7f != 0 => format!("killed by signal {}{}", code & 0x7f, if code & 0x80 != 0 { ", core dumped" } else { "" }),
            Some(code) => format!("exited with code {}", (code >> 8) & 0xff),
            None => format!("state {state}, exit code not given"),
        }
    }

    pub fn ended_report() -> String {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let mut parts = Vec::new();
        let mut gone = Vec::new();
        for (pid, rss) in seen.iter() {
            let how = how_it_ended(*pid);
            if how.starts_with("still running") {
                continue;
            }
            parts.push(format!("pid {pid}: {how}; last seen at {} MB", rss / 1024));
            gone.push(*pid);
        }
        // Reported once: a later web process's end doesn't repeat this one.
        for pid in gone {
            seen.remove(&pid);
        }
        if parts.is_empty() {
            "No ended web process found among those seen.".into()
        } else {
            format!("Web process that ended: {}.", parts.join("; "))
        }
    }

    #[cfg(test)]
    mod tests {
        /// A child that's ended but not yet waited for (a zombie) gives up how it ended.
        #[test]
        fn reads_how_an_unreaped_child_ended() {
            let killed = std::process::Command::new("sh").args(["-c", "kill -9 $$"]).spawn().unwrap();
            let exited = std::process::Command::new("sh").args(["-c", "exit 3"]).spawn().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert_eq!(super::how_it_ended(killed.id()), "killed by signal 9");
            assert_eq!(super::how_it_ended(exited.id()), "exited with code 3");
            let mut running = std::process::Command::new("sleep").arg("5").spawn().unwrap();
            assert!(super::how_it_ended(running.id()).starts_with("still running"));
            let _ = running.kill();
            let _ = running.wait();
        }
    }
}

// ---- For the bug report ---------------------------------------------------------------------------

/// What the bug report form offers from the log.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogExcerpt {
    /// The last session ended without RapidOne closing normally.
    last_unclean: bool,
    /// The end of the session that matters (the one that crashed, else this one), private parts
    /// hidden, at most `max_chars`.
    lines: Vec<String>,
    /// The whole log's last part, private parts hidden, for "Copy the log".
    recent: String,
}

fn read_all(dir: &Path) -> String {
    let mut text = std::fs::read_to_string(dir.join(OLD_FILE)).unwrap_or_default();
    text.push_str(&std::fs::read_to_string(dir.join(FILE)).unwrap_or_default());
    text
}

/// The log's last lines for a bug report, with home folders, the user name and folder names hidden.
pub fn excerpt(max_chars: usize, recent_chars: usize) -> LogExcerpt {
    let dir = log_lock().as_ref().map(|l| l.dir.clone());
    let Some(dir) = dir else { return LogExcerpt { last_unclean: last_unclean(), lines: vec![], recent: String::new() } };
    let text = read_all(&dir);
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default();
    let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    // The sessions' starts; after a crash, the one before this is the one to send.
    let starts: Vec<usize> = all.iter().enumerate().filter(|(_, l)| l.contains(SESSION_MARK)).map(|(i, _)| i).collect();
    let (from, to) = match (last_unclean(), starts.len()) {
        (true, n) if n >= 2 => (starts[n - 2], starts[n - 1]),
        (_, n) if n >= 1 => (starts[n - 1], all.len()),
        _ => (0, all.len()),
    };
    let mut lines = Vec::new();
    let mut used = 0;
    for l in all[from..to].iter().rev() {
        let clean = hide_private(l, &home, &user);
        if used + clean.len() + 1 > max_chars {
            break;
        }
        used += clean.len() + 1;
        lines.push(clean);
    }
    lines.reverse();
    let mut recent = String::new();
    for l in all.iter().rev() {
        let clean = hide_private(l, &home, &user);
        if recent.len() + clean.len() + 1 > recent_chars {
            break;
        }
        recent.insert_str(0, &format!("{clean}\n"));
    }
    LogExcerpt { last_unclean: last_unclean(), lines, recent }
}

/// Whether `seg` (a path's last part) is a file name with an extension ("P1347640.RW2", "mod.rs:418:5").
fn has_extension(seg: &str) -> bool {
    let Some(dot) = seg.rfind('.') else { return false };
    let ext: String = seg[dot + 1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    dot > 0 && (1..=5).contains(&ext.len())
}

/// `text` with the home folder shown as `~`, the user name as `<user>`, and every path's folders as
/// `…` (a file's own name kept, so "…/P1347640.RW2"); paths inside Rust's own (`.cargo`, `rustc`)
/// are kept, they name the library a panic came from.
pub fn hide_private(text: &str, home: &str, user: &str) -> String {
    let mut s = text.to_string();
    if home.len() > 1 {
        s = s.replace(home, "~");
        let flipped = if home.contains('\\') { home.replace('\\', "/") } else { home.replace('/', "\\") };
        s = s.replace(&flipped, "~");
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let boundary = |k: usize| k == 0 || matches!(chars[k - 1], ' ' | '"' | '\'' | '(' | '[' | '=' | '\t' | ',');
    while i < chars.len() {
        let c = chars[i];
        let next = |k: usize| chars.get(i + k).copied();
        let start = boundary(i)
            && ((c == '/' && next(1).is_some_and(|n| n != '/' && n != ' '))
                || (c == '~' && matches!(next(1), Some('/') | Some('\\')))
                || (c.is_ascii_alphabetic() && next(1) == Some(':') && matches!(next(2), Some('/') | Some('\\')))
                || (c == '\\' && next(1) == Some('\\')));
        if !start {
            out.push(c);
            i += 1;
            continue;
        }
        // The path runs to a quote, a line's end, or ": " / ", " / " (" (what follows a path in a message).
        let mut j = i;
        while j < chars.len() {
            let d = chars[j];
            if matches!(d, '"' | '\'' | '\n' | '\t' | '<' | '>' | '|' | ')' | ']') {
                break;
            }
            if matches!(d, ':' | ',') && chars.get(j + 1) == Some(&' ') {
                break;
            }
            if d == ' ' && chars.get(j + 1) == Some(&'(') {
                break;
            }
            j += 1;
        }
        let path: String = chars[i..j].iter().collect();
        if path.contains(".cargo") || path.contains("/rustc/") || path.contains("\\rustc\\") {
            out.push_str(&path);
        } else {
            let trimmed = path.trim_end_matches(['/', '\\']);
            let last = trimmed.rsplit(['/', '\\']).next().unwrap_or("");
            let lead = if path.starts_with('~') { "~/" } else { "" };
            if has_extension(last) && last != trimmed {
                out.push_str(&format!("{lead}…/{last}"));
            } else {
                out.push_str(&format!("{lead}…"));
            }
        }
        i = j;
    }
    // The user name left anywhere else (after the paths, whose folders are already hidden).
    if user.len() >= 3 {
        out = out.replace(user, "<user>");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_438), (2025, 12, 16));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn hides_home_user_and_folders() {
        let h = |t: &str| hide_private(t, "/home/chris", "chris");
        assert_eq!(h("opened /home/chris/Pictures/Smith Wedding/P1.RW2: no space"), "opened ~/…/P1.RW2: no space");
        assert_eq!(h("scan /run/media/chris/8TB/Shoots/Smith"), "scan …");
        assert_eq!(h("failed \"/mnt/nas/Jones family/IMG_1.CR3\""), "failed \"…/IMG_1.CR3\"");
        assert_eq!(h("PANIC at src/gpu/mod.rs:418:5: boom"), "PANIC at src/gpu/mod.rs:418:5: boom");
        assert_eq!(
            h("at /home/chris/.cargo/registry/src/index/wgpu-30.0.1/src/util/device.rs:72:9: buffer"),
            "at ~/.cargo/registry/src/index/wgpu-30.0.1/src/util/device.rs:72:9: buffer"
        );
        assert_eq!(h("see https://github.com/crispin81/RapidOne/issues"), "see https://github.com/crispin81/RapidOne/issues");
        assert_eq!(h("took 3/4 of it"), "took 3/4 of it");
    }

    #[test]
    fn hides_windows_paths() {
        let h = |t: &str| hide_private(t, "C:\\Users\\Chris Cork", "Chris Cork");
        assert_eq!(h("read C:\\Users\\Chris Cork\\Pictures\\Client A\\DSC_1.NEF: denied"), "read ~/…/DSC_1.NEF: denied");
        // A path stops at " (" (what usually follows one in a message), so a bracket after it stays.
        assert_eq!(h("D:\\Shoots\\Client B (2026)"), "… (2026)");
        assert_eq!(h("share \\\\NAS\\photos\\x.jpg, retry"), "share …/x.jpg, retry");
    }
}

// ---- Commands -------------------------------------------------------------------------------------

/// The page's lines (`src/appLog.ts`: its errors, and those of the Cull and Retouch screens).
#[tauri::command]
pub async fn app_log(lines: Vec<String>) {
    for l in lines.iter().take(200) {
        line("page", l);
    }
}

/// Whether the last session ended without RapidOne closing normally (the title bar then offers a report).
#[tauri::command]
pub fn app_log_unclean() -> bool {
    last_unclean()
}

/// For the bug report form: the log's last lines (private parts hidden), and whether the last session
/// crashed.
#[tauri::command]
pub async fn app_log_excerpt(max_chars: usize, recent_chars: usize) -> LogExcerpt {
    tauri::async_runtime::spawn_blocking(move || excerpt(max_chars.min(20_000), recent_chars.min(200_000)))
        .await
        .unwrap_or(LogExcerpt { last_unclean: last_unclean(), lines: vec![], recent: String::new() })
}

/// Shows the log file in the system's file manager.
#[tauri::command]
pub async fn show_log_file() -> Result<(), String> {
    let file = path().ok_or("RapidOne's log isn't open")?;
    tauri_plugin_opener::reveal_item_in_dir(file).map_err(|e| e.to_string())
}
