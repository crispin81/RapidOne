//! The Mac menu bar (macOS only: Windows and Linux have no menu bar, so `add` changes nothing there).
//!
//! Tauri gives a Mac app a standard menu when it sets none (tauri 2.12 `Menu::default`). That one's
//! Edit menu only works on text, so Edit → Copy never copied a photo's adjustments (public issue #8).
//! This is the same menu with the Edit items RapidOne needs: Undo, Redo and Select All are ours (the
//! page does them on the photo, or on the text when typing in a box), and Copy Adjustments / Paste
//! Adjustments do what ⇧⌘C / ⇧⌘V and the Copy/Paste buttons do. Cut, Copy and Paste stay the
//! system's text actions. Our items send "app-menu" with their id; App.tsx does the work.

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
    use tauri::menu::{
        AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID,
        WINDOW_SUBMENU_ID,
    };
    use tauri::{AppHandle, Emitter, Runtime};

    /// Our Edit items; the page hears these ids (App.tsx, "app-menu").
    const OURS: [&str; 5] = ["undo", "redo", "select-all", "copy-adjustments", "paste-adjustments"];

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
                &Submenu::with_items(app, "File", true, &[&PredefinedMenuItem::close_window(app, None)?])?,
                &Submenu::with_items(
                    app,
                    "Edit",
                    true,
                    &[
                        &item("undo", "Undo", "CmdOrCtrl+Z")?,
                        &item("redo", "Redo", "CmdOrCtrl+Shift+Z")?,
                        &PredefinedMenuItem::separator(app)?,
                        &PredefinedMenuItem::cut(app, None)?,
                        &PredefinedMenuItem::copy(app, None)?,
                        &PredefinedMenuItem::paste(app, None)?,
                        &item("select-all", "Select All", "CmdOrCtrl+A")?,
                        &PredefinedMenuItem::separator(app)?,
                        &item("copy-adjustments", "Copy Adjustments", "CmdOrCtrl+Shift+C")?,
                        &item("paste-adjustments", "Paste Adjustments", "CmdOrCtrl+Shift+V")?,
                    ],
                )?,
                &Submenu::with_items(app, "View", true, &[&PredefinedMenuItem::fullscreen(app, None)?])?,
                &Submenu::with_id_and_items(
                    app,
                    WINDOW_SUBMENU_ID,
                    "Window",
                    true,
                    &[
                        &PredefinedMenuItem::minimize(app, None)?,
                        &PredefinedMenuItem::maximize(app, None)?,
                        &PredefinedMenuItem::separator(app)?,
                        &PredefinedMenuItem::close_window(app, None)?,
                    ],
                )?,
                &Submenu::with_id_and_items(app, HELP_SUBMENU_ID, "Help", true, &[])?,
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
