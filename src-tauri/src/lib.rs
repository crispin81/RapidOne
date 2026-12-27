pub mod adobe;
pub mod applog;
pub mod astro;
pub mod astroraw;
pub mod stretch;
pub mod stackguess;
pub mod deblur;
pub mod layertiff;
pub mod autostyle;
pub mod bokeh;
pub mod mist;
pub mod relight;
pub mod clarity_net;
pub mod clarity_net_neg;
pub mod clarity_unet;
pub mod commands;
pub mod creative;
pub mod crop;
pub mod dcp;
pub mod dngcolour;
pub mod fuji;
pub mod gpu;
pub mod gradient;
pub mod gradetable;
pub mod highlights;
pub mod demosaic;
pub mod detail;
pub mod develop;
pub mod colournoise;
pub mod defringe;
pub mod denoise;
pub mod depth;
pub mod depthhold;
pub mod edges;
pub mod fusion;
pub mod hq;
pub mod diskcache;
pub mod scene;
pub mod export;
pub mod flythrough;
pub mod handoff;
pub mod imagefile;
pub mod jpeg;
pub mod tonetable;
pub mod tools;
pub mod tiffout;
pub mod lens;
pub mod lensfun;
pub mod lensprofile;
pub mod mask;
pub mod keystone;
pub mod kodak;
pub mod klein;
pub mod lite;
pub mod library;
pub mod removal;
pub mod gpumax;
pub mod rorem;
pub mod remover_download;
pub mod upscale;
pub mod patch;
pub mod parts;
pub mod people;
pub mod pick;
pub mod pinch;
pub mod mixtable;
pub mod pipeline;
pub mod prof;
pub mod ortgpu;
pub mod paramtable;
pub mod preset;
pub mod presets;
pub mod preview;
pub mod quit;
mod remote;
pub mod sidecar;
pub mod subject;
pub mod timelapse;
pub mod timelapse_render;
pub mod transform;
pub mod memguard;
pub mod vram;
pub mod memtrim;
pub mod types;
pub mod userprofiles;
pub mod zoom;
pub mod macmenu;
pub mod whitebalance;
pub mod xmp;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // The app's log (applog.rs): first, so a window that can't be made is logged too.
    applog::start();
    // The Mac menu bar, with Edit items that work on photos (macmenu.rs; nothing elsewhere).
    macmenu::add(tauri::Builder::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // The Cull and Retouch screens (RapidCulling / RapidRetouch modules).
        .plugin(tauri_plugin_rapidculling::init_rapidone())
        .plugin(tauri_plugin_rapidretouch::Builder::new().data_subdir("rapidretouch").build())
        .manage(commands::SceneCache::default())
        .manage(remote::RemoteServer::default())
        .manage(zoom::FullScene::default())
        .manage(zoom::MeasuredCache::default())
        .setup(|app| {
            // The user's own profiles (userprofiles.rs): Documents/RapidOne/Profiles,
            // a folder they can see and back up, outside the app and its build.
            use tauri::Manager;
            // The log's folder should be Tauri's own log folder (applog.rs works it out before Tauri starts).
            if app.config().identifier != "com.chriscork.rapidone"
                || app.path().app_log_dir().ok().map(|d| d.join("rapidone.log")) != crate::applog::path()
            {
                crate::applog::line("app", "Note: the log isn't in Tauri's log folder (identifier changed?).");
            }
            // RapidOne Legacy on a processor that doesn't need it (a newer PC since): say how to switch.
            #[cfg(all(feature = "legacy", target_arch = "x86_64"))]
            if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("bmi2") {
                use tauri_plugin_dialog::DialogExt;
                app.dialog()
                    .message("This PC can run the standard version of RapidOne, which has faster AI tools.\n\nTo switch, download RapidOne and run its installer again. Your photos, edits and settings stay as they are.")
                    .title("RapidOne Legacy")
                    .show(|_| {});
            }
            // Linux: the page's own process ending (the window then goes blank) is said in the log.
            crate::applog::watch_web_process(app);
            // Freed memory back to the system every half minute (memtrim.rs, Linux).
            crate::memtrim::start();
            // Edit's caches emptied and the folder read paused when the computer's memory runs low (memguard.rs).
            crate::memguard::start(app.handle().clone());
            // Touchpad pinch zooms the photo, not the whole interface (pinch.rs, Linux).
            crate::pinch::start(app);
            // Renders on the GPU when there's a usable one (the Render setting, gpu.rs), its shader built
            // in the background now. Windows and Linux: after a helper has tried the graphics driver, and
            // not at all if the setting is CPU (gpu/check.rs); not known yet (the first launch of a
            // version that keeps it), the page says it as it loads. A Mac starts at once, as it always
            // has, and the page sets the user's choice.
            let mode = if cfg!(target_os = "macos") { Some(crate::gpu::RenderMode::Auto) } else { crate::gpu::check::begin() };
            crate::gpu::set_mode(mode.unwrap_or(crate::gpu::RenderMode::Auto));
            if let Some(mode) = mode {
                crate::gpu::check::set_launched(mode);
                if mode != crate::gpu::RenderMode::Cpu {
                    crate::gpu::warm_up();
                }
            }
            // The title bar's GPU button hears when renders move between the GPU and the CPU.
            let handle = app.handle().clone();
            crate::gpu::on_change(move |status| {
                use tauri::Emitter;
                let _ = handle.emit("render-status", status);
            });
            // The AI models the installer carries (mask.rs::model_dirs).
            if let Ok(dir) = app.path().resource_dir() {
                crate::mask::set_resource_dir(dir);
            }
            // The user's own models folder (on-demand downloads: the High quality depth model, RORem).
            if let Ok(dir) = app.path().app_local_data_dir() {
                crate::mask::set_app_models_dir(dir);
            }
            if let Ok(dir) = app.path().document_dir() {
                crate::userprofiles::set_dir(dir.join("RapidOne").join("Profiles"));
            }
            // Lens profiles (lensfun.rs): newer Lensfun files in the app's data folder, the
            // user's own in Documents/RapidOne/Lens profiles.
            crate::lensfun::set_dirs(
                app.path().app_local_data_dir().ok().map(|d| d.join("lensfun")),
                app.path().document_dir().ok().map(|d| d.join("RapidOne").join("Lens profiles")),
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan_folder,
            applog::app_log,
            applog::app_log_excerpt,
            macmenu::mac_text_action,
            applog::app_log_unclean,
            applog::show_log_file,
            astro::astro_scan_folder,
            astro::astro_stack,
            astro::astro_stack_cancel,
            astro::astro_stack_manual,
            astro::astro_stack_dwarf,
            stretch::astro_stretch_preview,
            stretch::astro_stretch_stage,
            stretch::astro_stretch_render,
            stretch::astro_stretch_detail,
            stretch::astro_keep_fits,
            stretch::astro_stack_pair,
            stretch::astro_type_guess,
            stretch::astro_narrowband_set,
            stretch::astro_align_stacks,
            stretch::astro_folder_stacks,
            stretch::astro_stack_kind,
            stretch::astro_combine_rgb,
            stretch::astro_combine_sho,
            stretch::astro_split_ho,
            stretch::starnet_status,
            stretch::starnet_prepare,
            stretch::starnet_accept,
            stretch::starnet_decline,
            stretch::graxpert_status,
            stretch::astro_stretch_presets,
            stretch::graxpert_prepare,
            stretch::graxpert_accept,
            stretch::graxpert_decline,
            stretch::astro_deblur_report,
            stretch::rcastro::rcastro_status,
            stretch::rcastro::rcastro_check,
            stretch::rcastro::rcastro_connect,
            stretch::rcastro::rcastro_pick,
            commands::cancel_scan,
            commands::get_full_preview,
            commands::add_photo,
            commands::trash_photos,
            commands::restore_photos,
            commands::move_to_unrated,
            commands::clear_handoffs,
            commands::mask_overlay,
            commands::mask_pin,
            commands::depth_at,
            commands::range_at,
            commands::object_mask,
            commands::parts_mask,
            commands::people_on,
            commands::people_subject,
            commands::depth_overlay,
            commands::find_depth,
            commands::depth_quality,
            commands::set_depth_quality,
            commands::download_hq_depth,
            commands::scene_info,
            commands::scene_points,
            commands::bokeh_lens,
            commands::bokeh_focus,
            commands::bokeh_focus_nearest,
            commands::bokeh_tint,
            commands::bokeh_zone,
            commands::relight_match,
            commands::frame_to_shown,
            commands::lens_info,
            commands::pick_colour,
            commands::lens_search,
            commands::version_is_newer,
            commands::lens_db_version,
            commands::lens_choose,
            commands::lens_add_profiles,
            commands::lens_names,
            commands::lens_db_save,
            commands::subject_snapshot,
            commands::find_subject,
            commands::refresh_photo,
            commands::cache_preview,
            commands::develop_preview,
            commands::render_preview,
            commands::render_layers,
            commands::render_layers_detail,
            layertiff::astro_tif_layers,
            commands::render_handoff,
            export::export_plan,
            export::export_photo,
            export::export_workers,
            flythrough::flythrough_prepare,
            flythrough::flythrough_preview,
            flythrough::flythrough_render,
            flythrough::flythrough_cancel,
            flythrough::flythrough_release,
            flythrough::flythrough_ffmpeg,
            commands::auto_style_list,
            commands::auto_style_export,
            commands::auto_style_import,
            commands::auto_style_photo,
            commands::core_count,
            commands::shot_details,
            commands::auto_style_look,
            commands::auto_style_train,
            commands::remove_object,
            commands::removal_available,
            commands::can_find_objects,
            commands::find_objects,
            commands::prepare_find,
            commands::removal_hold,
            commands::creative_hold,
            commands::removal_modes,
            commands::free_remove_gpu,
            commands::gpu_remove_try_anyway,
            commands::render_status,
            commands::set_render_mode,
            commands::set_removal_mode,
            commands::download_gpu_remover,
            commands::cancel_gpu_remover_download,
            commands::upscaler_status,
            commands::download_upscaler,
            commands::upscale_photo,
            commands::cancel_upscale,
            commands::release_upscaler,
            commands::cancel_upscaler_download,
            commands::remove_painted,
            commands::warm_denoise,
            commands::warm_lite,
            commands::read_flags,
            commands::rated_subfolder,
            commands::folder_views,
            commands::user_profiles,
            commands::render_detail,
            commands::add_user_profiles,
            commands::remove_user_profile,
            commands::prepare_noise,
            commands::prefetch_scene,
            commands::set_open_photo,
            commands::prepare_subject,
            commands::cached_preview,
            commands::cached_preview_key,
            commands::camera_thumbs,
            commands::list_presets,
            commands::save_preset,
            commands::delete_preset,
            commands::export_presets,
            commands::read_text_file,
            commands::read_sidecar,
            commands::write_sidecar,
            timelapse::timelapse_read,
            timelapse::timelapse_write,
            timelapse::timelapse_backup,
            timelapse::timelapse_brightness,
            timelapse::timelapse_access,
            timelapse::timelapse_access_try,
            timelapse_render::timelapse_render_start,
            timelapse_render::timelapse_render_frame,
            timelapse_render::timelapse_render_finish,
            timelapse_render::timelapse_render_cancel,
            timelapse_render::timelapse_short_frames,
            commands::adobe_color_available,
            commands::read_lightroom_preset,
            commands::read_lightroom_edit,
            commands::parametric_curve_points,
            commands::auto_transform,
            commands::set_rating,
            commands::set_pick,
            commands::set_rating_and_pick,
            commands::set_label,
            quit::close_app,
            remote::remote_start,
            remote::remote_stop,
            remote::remote_status,
            remote::remote_set_photo,
            remote::remote_reply,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|_, event| {
            // Quitting: the Remove models leave the GPU with RapidOne.
            if let tauri::RunEvent::Exit = event {
                klein::shutdown();
                applog::clean_exit();
                quit::end_without_library_cleanup();
            }
        });
}
