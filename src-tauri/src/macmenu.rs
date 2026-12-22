//! The Mac menu bar (macOS only: Windows and Linux have no menu bar, so `add` changes nothing there).
//!
//! Tauri gives a Mac app a standard menu when it sets none (tauri 2.12 `Menu::default`). That one's
//! Edit menu only works on text, so Edit → Copy never copied a photo's adjustments (public issue #8).
//! Edit here holds Undo, Redo, Copy, Paste and Select All (Chris, 16 Dec 2026: "copy loads the copy
//! adjustments button and then paste does the paste adjustments, keep select all working and remove
//! everything else"; 19 Dec: "keep undo and redo and remove the two words with adjustments"). In
//! Edit, Undo/Redo step the photo's edits, Copy opens the Copy settings menu (the Copy button's),
//! Paste pastes the adjustments, Select All selects the photos. Typing in a box, or anywhere else,
//! they are the system's own text actions (`text_action`, `execCommand`). Our items send "app-menu"
//! with their id; App.tsx does the work. ⇧⌘C / ⇧⌘V have no menu items: the page's own keys do them.
//! The menu bar is only the app menu (About, Services, Hide, Quit: macOS always shows one) and
//! Edit; File, View, Window and Help are gone (Chris, 19 Dec 2026: "remove any other apple menus"),
//! so ⌘W, ⌘M and ⌃⌘F do nothing; the window's own buttons still close, minimise and go full screen.

/// The system's own Copy or Paste on the focused text (what the standard Edit items do: the action
/// sent up the responder chain to the webview). The page asks for it when the menu's item lands on text.
#[tauri::command]
pub fn mac_text_action<R: tauri::Runtime>(app: tauri::AppHandle<R>, action: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if !matches!(action.as_str(), "copy" | "paste") {
            return Err(format!("unknown text action {action}"));
        }
        app.run_on_main_thread(move || mac::text_action(&action)).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, action);
        Ok(())
    }
}

/// Adds the Mac menu to the app (nothing on other systems).
pub fn add<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    #[cfg(target_os = "macos")]
    {
        builder.menu(mac::build).on_menu_event(mac::on_event)
    }
    #[cfg(not(target_os = "macos"))]
    {
        builder
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use tauri::menu::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
    use tauri::{AppHandle, Emitter, Runtime};

    /// Our Edit items; the page hears these ids (App.tsx, "app-menu").
    const OURS: [&str; 5] = ["undo", "redo", "copy", "paste", "select-all"];

    /// `copy:` or `paste:` sent to the first responder (the webview, on the focused text), as the
    /// standard Copy / Paste items send it. On the main thread.
    pub fn text_action(action: &str) {
        use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
        use objc2::{msg_send, sel};
        let Some(cls) = AnyClass::get(c"NSApplication") else { return };
        let selector: Sel = if action == "copy" { sel!(copy:) } else { sel!(paste:) };
        let none: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: NSApplication's own class methods with their documented argument types, on the main thread.
        unsafe {
            let ns_app: *mut AnyObject = msg_send![cls, sharedApplication];
            if ns_app.is_null() {
                return;
            }
            let _: Bool = msg_send![ns_app, sendAction: selector, to: none, from: none];
        }
    }

    pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
        let pkg = app.package_info();
        let config = app.config();
        let about = AboutMetadata {
            name: Some(pkg.name.clone()),
            version: Some(pkg.version.to_string()),
            copyright: config.bundle.copyright.clone(),
            authors: config.bundle.publisher.clone().map(|p| vec![p]),
            ..Default::default()
        };
        let item = |id: &str, text: &str, keys: &str| MenuItem::with_id(app, id, text, true, Some(keys));

        Menu::with_items(
            app,
            &[
                &Submenu::with_items(
                    app,
                    pkg.name.clone(),
                    true,
                    &[
                        &PredefinedMenuItem::about(app, None, Some(about))?,
                        &PredefinedMenuItem::separator(app)?,
                        &PredefinedMenuItem::services(app, None)?,
                        &PredefinedMenuItem::separator(app)?,
                        &PredefinedMenuItem::hide(app, None)?,
                        &PredefinedMenuItem::hide_others(app, None)?,
                        &PredefinedMenuItem::separator(app)?,
                        &PredefinedMenuItem::quit(app, None)?,
                    ],
                )?,
                &Submenu::with_items(
                    app,
                    "Edit",
                    true,
                    &[
                        &item("undo", "Undo", "CmdOrCtrl+Z")?,
                        &item("redo", "Redo", "CmdOrCtrl+Shift+Z")?,
                        &PredefinedMenuItem::separator(app)?,
                        &item("copy", "Copy", "CmdOrCtrl+C")?,
                        &item("paste", "Paste", "CmdOrCtrl+V")?,
                        &item("select-all", "Select All", "CmdOrCtrl+A")?,
                    ],
                )?,
            ],
        )
    }

    pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
        let id = event.id().as_ref();
        if OURS.contains(&id) {
            let _ = app.emit("app-menu", id);
        }
    }
}
