//! Low-memory guard (15 Dec 2026). Edit's caches have fixed sizes and nothing watched free memory,
//! so when the computer's RAM filled the app was killed with no message (measured on Linux with a
//! 3 GB cap: the kernel's out-of-memory killer closed RapidOne 17 s into a 925-photo folder, nothing
//! in its own log). Once a second this checks the memory the system says is available; when it's
//! low, Edit's picture caches are emptied (the open photo kept), freed memory is handed back, the
//! folder scan waits (one reader carries on) and the page hears `memory-low` to clear its own and
//! say so. It doesn't stop other growth or other programs from filling memory.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static LOW: AtomicBool = AtomicBool::new(false);

/// Memory is low now (checked once a second).
pub fn is_low() -> bool {
    LOW.load(Ordering::Relaxed)
}

/// Low below this much available memory: 8% of the total, at least 1 GiB.
fn low_line(total: u64) -> u64 {
    (total / 100 * 8).max(1 << 30)
}

/// Whether memory is low, with a margin before it counts as recovered, so it doesn't flicker.
pub fn next_state(was_low: bool, available: u64, total: u64) -> bool {
    let line = low_line(total);
    if was_low { available < line + line / 2 } else { available < line }
}

/// macOS (Apple Silicon, the only Mac build): the system's own memory pressure (1 normal, 2 warning,
/// 4 critical). sysinfo's "available" there is free + inactive + purgeable minus the compressor's
/// pages, so heavy compression, which macOS does routinely, would count against it (read in sysinfo
/// 0.32.1's source, not measured on a Mac); the pressure level is macOS's own answer. Elsewhere None.
fn mac_pressure() -> Option<i32> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        let mut level: libc::c_int = 0;
        let mut size = std::mem::size_of::<libc::c_int>();
        // SAFETY: a NUL-terminated name, and an int-sized buffer with its size.
        let ok = unsafe {
            libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), &mut level as *mut _ as *mut libc::c_void, &mut size, std::ptr::null_mut(), 0)
        } == 0;
        return ok.then_some(level);
    }
    #[allow(unreachable_code)]
    None
}

/// Low at critical pressure; recovered once it's back to normal.
pub fn mac_state(was_low: bool, level: i32) -> bool {
    if was_low { level > 1 } else { level >= 4 }
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryLow {
    low: bool,
    available_mb: u64,
    total_mb: u64,
}

/// Edit's caches emptied (the most recent photo kept) and freed memory handed back.
fn free_caches(app: &tauri::AppHandle) {
    use tauri::Manager;
    app.state::<crate::commands::SceneCache>().shrink();
    app.state::<crate::zoom::MeasuredCache>().clear();
    crate::commands::drop_side_caches();
    crate::memtrim::trim();
}

/// The check, on a thread of its own for the app's life.
pub fn start(app: tauri::AppHandle) {
    std::thread::Builder::new()
        .name("memguard".into())
        .spawn(move || {
            use tauri::Emitter;
            let mut sys = sysinfo::System::new();
            let mut since_freed = 0u32;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                sys.refresh_memory();
                let (available, total) = (sys.available_memory(), sys.total_memory());
                if total == 0 {
                    continue;
                }
                let was = LOW.load(Ordering::Relaxed);
                let now = match mac_pressure() {
                    Some(level) => mac_state(was, level),
                    None => next_state(was, available, total),
                };
                LOW.store(now, Ordering::Relaxed);
                if now {
                    // At once, then every 30 s while it stays low (renders meanwhile fill the caches
                    // again). Not more often: what's dropped is made again when next needed (zoomed
                    // Creative at full size, the measures), and that work itself takes memory.
                    if !was || since_freed >= 30 {
                        free_caches(&app);
                        since_freed = 0;
                    }
                    since_freed += 1;
                }
                if now != was {
                    let _ = app.emit("memory-low", MemoryLow { low: now, available_mb: available >> 20, total_mb: total >> 20 });
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    const GB: u64 = 1 << 30;

    #[test]
    fn low_below_eight_percent_or_one_gigabyte() {
        // 16 GB: the line is 8% (about 1.3 GB).
        assert!(next_state(false, GB, 16 * GB));
        assert!(!next_state(false, 2 * GB, 16 * GB));
        // 4 GB: at least 1 GB.
        assert!(next_state(false, GB - 1, 4 * GB));
    }

    #[test]
    fn folder_readers_fit_half_the_free_memory() {
        // 16 GB machine with 10 GB free: 10 readers; 1 GB free: 1; never none.
        assert_eq!(crate::commands::scan_readers_for_memory(10 * GB), 10);
        assert_eq!(crate::commands::scan_readers_for_memory(GB), 1);
        assert_eq!(crate::commands::scan_readers_for_memory(0), 1);
    }

    #[test]
    fn mac_low_only_at_critical_and_back_at_normal() {
        assert!(!mac_state(false, 2));
        assert!(mac_state(false, 4));
        assert!(mac_state(true, 2));
        assert!(!mac_state(true, 1));
    }

    #[test]
    fn recovers_only_with_a_margin() {
        let total = 16 * GB;
        let line = low_line(total);
        assert!(next_state(true, line + line / 4, total));
        assert!(!next_state(true, line * 2, total));
    }
}
