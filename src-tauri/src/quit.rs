//! Closing the window, once the page has saved everything (App.tsx's close handler).
//!
//! Linux with NVIDIA's driver: WebKitGTK's web process (WebKitWebProcess, which draws the page)
//! crashed with SIGSEGV on nearly every close of 1.2.1 (core dumps on nvidia-omarchy, 1 and 3 Nov).
//! When the window goes, the web process notices and calls exit() itself; its Skia GPU thread
//! (SkiaGPUWorker) then runs its per-thread cleanup and calls into NVIDIA's EGL library
//! (libnvidia-eglcore) while the main thread is already tearing EGL down: a use after free in the
//! driver. Nothing in RapidOne's own process reaches that race. So on Linux the web process is
//! stopped first, by WebKit's own `webkit_web_view_terminate_web_process` (an immediate kill, so
//! its exit-time cleanup, where the race is, never runs), with the window hidden, and then the
//! window is destroyed as before. By then the page has nothing left to do: Retouch's edits handed
//! back, the .rpd written, the hand-off TIFFs cleared. Elsewhere this is just `destroy()`.

#[tauri::command]
pub fn close_app(window: tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::WebViewExt;
        let _ = window.hide();
        let win = window.clone();
        let stopped = window.with_webview(move |webview| {
            // On GTK's main thread, where WebKit must be called.
            webview.inner().terminate_web_process();
            let _ = win.destroy();
        });
        if stopped.is_ok() {
            return;
        }
    }
    let _ = window.destroy();
}

/// The last thing at a quit (`RunEvent::Exit`), once everything is saved and the log is closed.
///
/// Linux: the process then ends with `exit()`, which runs every library's own clean-up on the main
/// thread while RapidOne's other threads carry on. A GPU render still running at that moment called
/// into NVIDIA's Vulkan driver (`vkCreateBuffer`) while the driver was taking itself down, and
/// jumped into memory it had let go of: SIGSEGV after "Closed normally." (core dumps on
/// a Linux PC, 1.3.3 on 21 Dec and 1.4.0 on 22 Dec, the same place in both). The window then
/// stayed on screen for minutes while Linux wrote the crash report. So the process ends for good
/// before those clean-ups: the handler below, the last one added, is the first `exit()` runs, and
/// `_exit` stops every thread at once. The system frees the memory and the GPU, as it does anyway.
/// Tauri's own clean-up comes before `exit()` and still runs.
pub fn end_without_library_cleanup() {
    #[cfg(target_os = "linux")]
    {
        extern "C" {
            // glibc's `atexit` that is given the exit code (the libc crate has only `atexit`).
            fn on_exit(f: extern "C" fn(libc::c_int, *mut libc::c_void), arg: *mut libc::c_void) -> libc::c_int;
        }
        extern "C" fn end(code: libc::c_int, _: *mut libc::c_void) {
            unsafe { libc::_exit(code) }
        }
        unsafe { on_exit(end, std::ptr::null_mut()) };
    }
}
