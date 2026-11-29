pub mod desktop_lyrics;
pub mod hotkeys_oauth;
pub mod local_music;
pub mod playlists_cache;
pub mod server_host;
pub mod state;
pub mod wallpaper;
pub mod window_manager;

#[cfg(windows)]
pub mod win32_wallpaper;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::json;
use tauri::{DragDropEvent, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::server_host::{
    BoundDesktopHelper, HelperServerState, handle_local_scheme_request,
    handle_wallpaper_scheme_request, register_desktop_state_for_protocols, start_app_backend,
    start_desktop_helper_server,
};
use crate::state::{
    AppPaths, DesktopState, ensure_cache_directories, random_hex_token, read_cache_settings,
    read_current_fx_autosave_file,
};
use crate::window_manager::{
    CloseBehavior, apply_windowed_bounds, build_bridge_script, emit_window_state,
    flush_fx_autosave_before_close, setup_tray_icon,
};

struct ServerLifetimeGuard {
    _app_server: mineradio_app::BoundServer,
    _helper_server: BoundDesktopHelper,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_shell::init())
        .register_asynchronous_uri_scheme_protocol(
            local_music::LOCAL_MUSIC_SCHEME,
            |_ctx, request, responder| {
                handle_local_scheme_request(request, responder);
            },
        )
        .register_asynchronous_uri_scheme_protocol(
            wallpaper::WALLPAPER_ENGINE_SCHEME,
            |_ctx, request, responder| {
                handle_wallpaper_scheme_request(request, responder);
            },
        )
        .invoke_handler(tauri::generate_handler![
            window_manager::desktop_window_minimize,
            window_manager::desktop_window_restore,
            window_manager::desktop_window_toggle_maximize,
            window_manager::desktop_window_toggle_fullscreen,
            window_manager::desktop_window_exit_fullscreen_windowed,
            window_manager::desktop_window_get_state,
            window_manager::desktop_window_close,
            window_manager::desktop_window_get_close_behavior,
            window_manager::desktop_window_set_close_behavior,
            window_manager::desktop_copy_clipboard_text,
            window_manager::desktop_read_clipboard_text,
            window_manager::mineradio_open_update_page,
            window_manager::mineradio_restart_app,
            window_manager::mineradio_gesture_camera_request_permission,
            window_manager::mineradio_resolve_recent_drop_paths,
            hotkeys_oauth::mineradio_hotkeys_configure_global,
            hotkeys_oauth::mineradio_get_gpu_diagnostics,
            hotkeys_oauth::mineradio_memory_get_snapshot,
            hotkeys_oauth::mineradio_memory_configure_auto,
            hotkeys_oauth::mineradio_memory_trim_app,
            hotkeys_oauth::mineradio_memory_purge_system,
            hotkeys_oauth::spotify_music_verify_setup,
            hotkeys_oauth::spotify_music_open_login,
            hotkeys_oauth::spotify_music_clear_login,
            playlists_cache::mineradio_cache_get_settings,
            playlists_cache::mineradio_cache_choose_directory,
            playlists_cache::mineradio_cache_set_settings,
            playlists_cache::mineradio_cache_read_lyric,
            playlists_cache::mineradio_cache_write_lyric,
            playlists_cache::mineradio_built_in_playlists_list,
            playlists_cache::mineradio_built_in_playlist_page,
            playlists_cache::mineradio_built_in_playlist_create,
            playlists_cache::mineradio_built_in_playlist_rename,
            playlists_cache::mineradio_built_in_playlist_delete,
            playlists_cache::mineradio_built_in_playlist_add_track,
            playlists_cache::mineradio_built_in_playlist_remove_track,
            playlists_cache::mineradio_built_in_playlist_reorder_track,
            playlists_cache::mineradio_export_json_file,
            playlists_cache::mineradio_import_json_file,
            playlists_cache::mineradio_export_login_cookie,
            playlists_cache::mineradio_current_fx_autosave_save,
            local_music::mineradio_local_library_list,
            local_music::mineradio_local_library_lyric,
            local_music::mineradio_local_library_authorize,
            local_music::mineradio_local_library_import,
            desktop_lyrics::mineradio_desktop_lyrics_set_enabled,
            desktop_lyrics::mineradio_desktop_lyrics_update,
            desktop_lyrics::mineradio_desktop_lyrics_set_dragging,
            desktop_lyrics::mineradio_desktop_lyrics_set_pointer_capture,
            desktop_lyrics::mineradio_desktop_lyrics_set_hot_bounds,
            desktop_lyrics::mineradio_desktop_lyrics_set_lock_state,
            desktop_lyrics::mineradio_desktop_lyrics_move_by,
            wallpaper::mineradio_wallpaper_engine_list,
            wallpaper::mineradio_wallpaper_engine_project_details,
            wallpaper::mineradio_wallpaper_engine_open_project_details,
            wallpaper::mineradio_wallpaper_engine_choose_directory,
            wallpaper::mineradio_wallpaper_engine_choose_project_file,
            wallpaper::mineradio_wallpaper_engine_remove_directory,
            wallpaper::mineradio_wallpaper_engine_runtime_status,
            wallpaper::mineradio_wallpaper_engine_start_scene,
            wallpaper::mineradio_wallpaper_engine_capture_result,
            wallpaper::mineradio_wallpaper_engine_prepare_glass_capture,
            wallpaper::mineradio_wallpaper_engine_activate_dwm_surface,
            wallpaper::mineradio_wallpaper_engine_glass_surface,
            wallpaper::mineradio_wallpaper_engine_visual_settings,
            wallpaper::mineradio_wallpaper_engine_pointer_activity,
            wallpaper::mineradio_wallpaper_engine_stop_scene,
            wallpaper::mineradio_wallpaper_set_enabled,
            wallpaper::mineradio_wallpaper_update,
            wallpaper::mineradio_wallpaper_get_status,
            wallpaper::mineradio_full_desktop_icon_shields,
            wallpaper::mineradio_full_desktop_set_software_lock,
            wallpaper::mineradio_full_desktop_set_icons_visible,
            wallpaper::mineradio_full_desktop_request_keyboard_focus,
            wallpaper::mineradio_full_desktop_pointer_route,
        ])
        .setup(|app| {
            let app_handle = app.handle().clone();
            let paths =
                AppPaths::resolve(&app_handle).map_err(|e| std::io::Error::other(e.clone()))?;
            let raw_cache = read_cache_settings(&paths.user_data_dir);
            let cache = ensure_cache_directories(&raw_cache, &paths.user_data_dir);
            let desktop_token = random_hex_token(32);

            let (app_server, helper_server, desktop_state) =
                tauri::async_runtime::block_on(async {
                    let app_srv = start_app_backend(&paths, &cache)
                        .await
                        .map_err(std::io::Error::other)?;
                    let app_port = app_srv.port();

                    let pre_state = Arc::new(
                        DesktopState::new(
                            paths.clone(),
                            app_port,
                            0,
                            desktop_token.clone(),
                            cache.clone(),
                        )
                        .map_err(std::io::Error::other)?,
                    );

                    let helper_srv = start_desktop_helper_server(HelperServerState {
                        desktop_token: desktop_token.clone(),
                        app_origin: format!("http://127.0.0.1:{app_port}"),
                        user_data_dir: paths.user_data_dir.clone(),
                        local_library: Arc::clone(&pre_state.local_library),
                        wallpaper_library: Arc::clone(&pre_state.wallpaper_library),
                        fx_flush_notify: Arc::clone(&pre_state.fx_flush_notify),
                    })
                    .await
                    .map_err(std::io::Error::other)?;

                    let final_state = Arc::new(
                        DesktopState::new(
                            paths.clone(),
                            app_port,
                            helper_srv.port,
                            desktop_token.clone(),
                            cache.clone(),
                        )
                        .map_err(std::io::Error::other)?,
                    );
                    Ok::<_, std::io::Error>((app_srv, helper_srv, final_state))
                })?;

            register_desktop_state_for_protocols(Arc::clone(&desktop_state));
            app.manage(Arc::clone(&desktop_state));
            app.manage(ServerLifetimeGuard {
                _app_server: app_server,
                _helper_server: helper_server,
            });

            if let Err(err) = setup_tray_icon(&app_handle) {
                eprintln!("[Tray] setup warning: {err}");
            }

            let initial_fx = read_current_fx_autosave_file(&desktop_state.paths.user_data_dir);
            let bridge_script = build_bridge_script(
                desktop_state.app_port,
                desktop_state.desktop_port,
                &desktop_state.desktop_token,
                "main",
                initial_fx.as_ref(),
            );
            let main_url_str = format!("http://127.0.0.1:{}/", desktop_state.app_port);
            let main_url = url::Url::parse(&main_url_str)
                .map_err(|e| std::io::Error::other(format!("Invalid main URL: {e}")))?;

            #[allow(unused_mut)]
            let mut main_builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(main_url))
                    .title("Mineradio Global")
                    .inner_size(1280.0, 720.0)
                    .min_inner_size(960.0, 540.0)
                    .resizable(true)
                    .decorations(false)
                    .transparent(true)
                    .visible(false)
                    .initialization_script(&bridge_script);
            #[cfg(windows)]
            {
                main_builder = main_builder.additional_browser_args(
                    "--disk-cache-size=104857600 --media-cache-size=67108864",
                );
            }
            let main_win = main_builder.build()?;

            apply_windowed_bounds(&main_win);

            let qa_hidden =
                std::env::var("MINERADIO_STARTUP_QA_HIDDEN").ok().as_deref() == Some("1");
            if !qa_hidden {
                let _ = main_win.show();
                let _ = main_win.set_focus();
            }

            let app_for_events = app_handle.clone();
            main_win.on_window_event(move |event| {
                let st = app_for_events.state::<Arc<DesktopState>>();
                match event {
                    WindowEvent::Resized(_) | WindowEvent::Moved(_) | WindowEvent::Focused(_) => {
                        if let Some(w) = app_for_events.get_webview_window("main") {
                            emit_window_state(&w, &st);
                        }
                    }
                    WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                        st.record_native_drop(paths.clone());
                        let payload_files: Vec<_> = paths
                            .iter()
                            .map(|p| {
                                let name = p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("")
                                    .to_string();
                                let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                                json!({
                                    "name": name,
                                    "size": size,
                                    "path": p.to_string_lossy(),
                                })
                            })
                            .collect();
                        if let Some(w) = app_for_events.get_webview_window("main") {
                            let _ =
                                w.emit("mineradio-native-drop", json!({ "files": payload_files }));
                        }
                    }
                    WindowEvent::CloseRequested { api, .. } => {
                        if st.quitting.load(Ordering::SeqCst) {
                            return;
                        }
                        let behavior = st
                            .close_behavior
                            .lock()
                            .map(|g| *g)
                            .unwrap_or(CloseBehavior::Exit);
                        api.prevent_close();
                        let app_clone = app_for_events.clone();
                        tauri::async_runtime::spawn(async move {
                            let st_inner = app_clone.state::<Arc<DesktopState>>();
                            flush_fx_autosave_before_close(&app_clone, &st_inner, "main-close")
                                .await;
                            if behavior == CloseBehavior::Tray {
                                if let Some(w) = app_clone.get_webview_window("main") {
                                    let _ = w.hide();
                                    emit_window_state(&w, &st_inner);
                                }
                            } else {
                                st_inner.quitting.store(true, Ordering::SeqCst);
                                let _ = st_inner.wallpaper_runtime.stop("", &app_clone).await;
                                let _ = st_inner
                                    .full_desktop
                                    .disable(&app_clone, "main-close")
                                    .await;
                                st_inner.desktop_lyrics.close(&app_clone);
                                app_clone.exit(0);
                            }
                        });
                    }
                    _ => {}
                }
            });

            Ok(())
        });

    if let Err(err) = builder.run(tauri::generate_context!()) {
        eprintln!("Mineradio desktop failed to run: {err}");
        std::process::exit(1);
    }
}
