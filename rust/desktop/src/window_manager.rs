use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalRect, Position, Size, State,
    WebviewWindow,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tauri_plugin_shell::ShellExt;

use crate::ManagedServers;
use crate::process_lifecycle;
use crate::state::{DesktopState, now_millis};

const WINDOWED_ASPECT: f64 = 16.0 / 9.0;
const WINDOWED_SCALE: f64 = 3.0 / 4.0;
const WINDOWED_MARGIN: f64 = 32.0;
const MIN_WINDOWED_WIDTH: f64 = 960.0;
const MIN_WINDOWED_HEIGHT: f64 = 540.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseBehavior {
    Exit,
    Tray,
}

impl CloseBehavior {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).map(str::to_lowercase).as_deref() {
            Some("tray") => Self::Tray,
            _ => Self::Exit,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Tray => "tray",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStatePayload {
    pub is_maximized: bool,
    pub is_native_full_screen: bool,
    pub is_html_full_screen: bool,
    pub is_window_full_screen: bool,
    pub is_full_screen: bool,
    pub is_minimized: bool,
    pub is_visible: bool,
    pub is_focused: bool,
    pub is_desktop_embedded: bool,
    pub is_desktop_interactive: bool,
    pub is_desktop_icon_coexisting: bool,
    pub display_id: Option<String>,
    pub primary_display_id: Option<String>,
    pub is_primary_display: bool,
    pub has_display_on_left: bool,
    pub has_display_on_right: bool,
    pub display_bounds: Option<DisplayBounds>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DropMatchInput {
    pub name: String,
    pub size: u64,
}

pub fn build_bridge_script(
    app_port: u16,
    desktop_port: u16,
    desktop_token: &str,
    window_kind: &str,
    fx_autosave: Option<&Value>,
) -> String {
    let raw = include_str!("tauri_bridge.js");
    let token_json = serde_json::to_string(desktop_token).unwrap_or_else(|_| "\"\"".to_string());
    let kind_json = serde_json::to_string(window_kind).unwrap_or_else(|_| "\"main\"".to_string());
    let fx_json = fx_autosave
        .and_then(|v| serde_json::to_string(v).ok())
        .unwrap_or_else(|| "null".to_string());
    raw.replace("__MINERADIO_APP_PORT__", &app_port.to_string())
        .replace("__MINERADIO_DESKTOP_PORT__", &desktop_port.to_string())
        .replace("__MINERADIO_DESKTOP_TOKEN__", &token_json)
        .replace("__MINERADIO_WINDOW_KIND__", &kind_json)
        .replace("__MINERADIO_FX_AUTOSAVE__", &fx_json)
}

pub fn compute_windowed_bounds(win: &WebviewWindow) -> (i32, i32, u32, u32) {
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    let Some(m) = monitor else {
        return (100, 100, 1280, 720);
    };
    let scale = m.scale_factor().max(1.0);
    let area = m.work_area();
    let area_x = (area.position.x as f64) / scale;
    let area_y = (area.position.y as f64) / scale;
    let area_w = (area.size.width as f64) / scale;
    let area_h = (area.size.height as f64) / scale;

    let full_size = m.size();
    let basis_w = (full_size.width as f64) / scale;
    let basis_h = (full_size.height as f64) / scale;

    let portrait = area_h > area_w * 1.12;
    let margin = WINDOWED_MARGIN.min((area_w.min(area_h) * 0.04).round().max(12.0));
    let max_w = (area_w - margin).max(360.0);
    let max_h = (area_h - margin).max(360.0);

    let min_w = (if portrait { 540.0 } else { MIN_WINDOWED_WIDTH })
        .min(max_w)
        .max(360.0);
    let min_h = (if portrait { 720.0 } else { MIN_WINDOWED_HEIGHT })
        .min(max_h)
        .max(360.0);

    let (mut w, mut h) = if portrait {
        let aspect = (area_w / area_h.max(1.0)).clamp(0.52, 0.82);
        let mut cw = (area_w * 0.92).round().min(max_w);
        let mut ch = (cw / aspect).round();
        let desired_h = (area_h * 0.88).round().min(max_h);
        if ch > desired_h {
            ch = desired_h;
            cw = (ch * aspect).round();
        }
        (cw, ch)
    } else {
        let mut cw = (basis_w * WINDOWED_SCALE).round();
        let mut ch = (cw / WINDOWED_ASPECT).round();
        let scaled_h = (basis_h * WINDOWED_SCALE).round();
        if ch > scaled_h {
            ch = scaled_h;
            cw = (ch * WINDOWED_ASPECT).round();
        }
        (cw, ch)
    };

    if w < min_w && max_w >= min_w {
        w = min_w;
        if !portrait {
            h = (w / WINDOWED_ASPECT).round();
        }
    }
    if h < min_h && max_h >= min_h {
        h = min_h;
        if !portrait {
            w = (h * WINDOWED_ASPECT).round();
        }
    }
    if w > max_w {
        w = max_w;
        if !portrait {
            h = (w / WINDOWED_ASPECT).round();
        }
    }
    if h > max_h {
        h = max_h;
        if !portrait {
            w = (h * WINDOWED_ASPECT).round();
        }
    }

    let final_w = w.clamp(1.0, max_w).round() as u32;
    let final_h = h.clamp(1.0, max_h).round() as u32;
    let x = (area_x + (area_w - final_w as f64) / 2.0).round() as i32;
    let y = (area_y + (area_h - final_h as f64) / 2.0).round() as i32;
    (x, y, final_w, final_h)
}

pub fn apply_windowed_bounds(win: &WebviewWindow) {
    let _ = win.set_resizable(true);
    if win.is_maximized().unwrap_or(false) {
        let _ = win.unmaximize();
    }
    let (x, y, w, h) = compute_windowed_bounds(win);
    let _ = win.set_size(Size::Logical(LogicalSize::new(w as f64, h as f64)));
    let _ = win.set_position(Position::Logical(LogicalPosition::new(x as f64, y as f64)));
}

fn rects_overlap_y(a: &PhysicalRect<i32, u32>, b: &PhysicalRect<i32, u32>) -> bool {
    let a_top = a.position.y;
    let a_bottom = a.position.y + a.size.height as i32;
    let b_top = b.position.y;
    let b_bottom = b.position.y + b.size.height as i32;
    a_bottom.min(b_bottom) - a_top.max(b_top) > 40
}

pub fn collect_window_state(win: &WebviewWindow, state: &DesktopState) -> WindowStatePayload {
    let is_maximized = win.is_maximized().unwrap_or(false);
    let is_native_full_screen = win.is_fullscreen().unwrap_or(false);
    let is_html_full_screen = state.html_fullscreen_active.load(Ordering::Relaxed);
    let is_window_full_screen = state.window_fullscreen_active.load(Ordering::Relaxed);
    let is_full_screen = is_native_full_screen || is_html_full_screen || is_window_full_screen;
    let is_minimized = win.is_minimized().unwrap_or(false);
    let is_visible = win.is_visible().unwrap_or(false);
    let is_focused = win.is_focused().unwrap_or(false);

    let full_desktop = state.full_desktop.status("window-state");
    let is_desktop_embedded = full_desktop.get("enabled").and_then(Value::as_bool) == Some(true);
    let is_desktop_interactive =
        full_desktop.get("interactive").and_then(Value::as_bool) == Some(true);
    let is_desktop_icon_coexisting = full_desktop.get("coexisting").and_then(Value::as_bool)
        == Some(true)
        && full_desktop.get("iconShapeActive").and_then(Value::as_bool) == Some(true);

    let current = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    let primary = win.primary_monitor().ok().flatten();
    let monitors = win.available_monitors().unwrap_or_default();

    let display_id = current.as_ref().map(|m| {
        format!(
            "{}:{}x{}@{},{}",
            m.name().unwrap_or(&String::from("display")),
            m.size().width,
            m.size().height,
            m.position().x,
            m.position().y
        )
    });
    let primary_display_id = primary.as_ref().map(|m| {
        format!(
            "{}:{}x{}@{},{}",
            m.name().unwrap_or(&String::from("display")),
            m.size().width,
            m.size().height,
            m.position().x,
            m.position().y
        )
    });
    let is_primary_display = match (&display_id, &primary_display_id) {
        (Some(d), Some(p)) => d == p,
        _ => true,
    };

    let (has_display_on_left, has_display_on_right, display_bounds) = if let Some(ref cur) = current
    {
        let scale = cur.scale_factor().max(1.0);
        let cur_rect = PhysicalRect {
            position: *cur.position(),
            size: *cur.size(),
        };
        let tolerance = (24.0 * scale).round() as i32;
        let mut left = false;
        let mut right = false;
        for cand in &monitors {
            let cand_rect = PhysicalRect {
                position: *cand.position(),
                size: *cand.size(),
            };
            if cand_rect.position == cur_rect.position && cand_rect.size == cur_rect.size {
                continue;
            }
            if !rects_overlap_y(&cur_rect, &cand_rect) {
                continue;
            }
            let cand_right = cand_rect.position.x + cand_rect.size.width as i32;
            let cur_right = cur_rect.position.x + cur_rect.size.width as i32;
            if (cand_right - cur_rect.position.x).abs() <= tolerance {
                left = true;
            }
            if (cur_right - cand_rect.position.x).abs() <= tolerance {
                right = true;
            }
        }
        let bounds = DisplayBounds {
            x: (cur_rect.position.x as f64 / scale).round() as i32,
            y: (cur_rect.position.y as f64 / scale).round() as i32,
            width: (cur_rect.size.width as f64 / scale).round().max(1.0) as u32,
            height: (cur_rect.size.height as f64 / scale).round().max(1.0) as u32,
        };
        (left, right, Some(bounds))
    } else {
        (false, false, None)
    };

    WindowStatePayload {
        is_maximized,
        is_native_full_screen,
        is_html_full_screen,
        is_window_full_screen,
        is_full_screen,
        is_minimized,
        is_visible,
        is_focused,
        is_desktop_embedded,
        is_desktop_interactive,
        is_desktop_icon_coexisting,
        display_id,
        primary_display_id,
        is_primary_display,
        has_display_on_left,
        has_display_on_right,
        display_bounds,
    }
}

pub fn emit_window_state(win: &WebviewWindow, state: &DesktopState) {
    let payload = collect_window_state(win, state);
    let _ = win.emit("desktop-window-state", &payload);
}

pub fn toggle_window_fullscreen(win: &WebviewWindow, state: &DesktopState) {
    let currently_fs = win.is_fullscreen().unwrap_or(false)
        || state.window_fullscreen_active.load(Ordering::Relaxed);
    if currently_fs {
        state
            .window_fullscreen_active
            .store(false, Ordering::Relaxed);
        let _ = win.set_resizable(true);
        let _ = win.set_fullscreen(false);
        apply_windowed_bounds(win);
        emit_window_state(win, state);
        return;
    }

    state
        .window_fullscreen_active
        .store(true, Ordering::Relaxed);
    let _ = win.set_resizable(false);
    let _ = win.set_fullscreen(true);
    emit_window_state(win, state);
}

pub fn exit_fullscreen_to_window(win: &WebviewWindow, state: &DesktopState) {
    state
        .window_fullscreen_active
        .store(false, Ordering::Relaxed);
    let _ = win.set_resizable(true);
    if win.is_fullscreen().unwrap_or(false) {
        let _ = win.set_fullscreen(false);
    }
    apply_windowed_bounds(win);
    emit_window_state(win, state);
}

pub fn setup_tray_icon(app: &AppHandle) -> Result<(), String> {
    if app.tray_by_id("mineradio-tray").is_some() {
        return Ok(());
    }
    let show_item = MenuItem::with_id(
        app,
        "tray-show",
        "Hiển thị Mineradio Global",
        true,
        None::<&str>,
    )
    .map_err(|e| format!("Tray item failed: {e}"))?;

    #[cfg(windows)]
    let exit_desktop_item = MenuItem::with_id(
        app,
        "tray-exit-full-desktop",
        "Thoát chế độ Desktop đầy đủ",
        true,
        None::<&str>,
    )
    .map_err(|e| format!("Tray item failed: {e}"))?;

    let sep = PredefinedMenuItem::separator(app).map_err(|e| format!("Tray sep failed: {e}"))?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "Thoát", true, None::<&str>)
        .map_err(|e| format!("Tray item failed: {e}"))?;

    #[cfg(windows)]
    let menu = Menu::with_items(app, &[&show_item, &exit_desktop_item, &sep, &quit_item])
        .map_err(|e| format!("Tray menu failed: {e}"))?;
    #[cfg(not(windows))]
    let menu = Menu::with_items(app, &[&show_item, &sep, &quit_item])
        .map_err(|e| format!("Tray menu failed: {e}"))?;

    let icon_bytes = include_bytes!("../icons/128x128.png");
    let icon = tauri::image::Image::from_bytes(icon_bytes)
        .map_err(|e| format!("Tray icon decode failed: {e}"))?;

    TrayIconBuilder::with_id("mineradio-tray")
        .icon(icon)
        .tooltip("Mineradio Global")
        .menu(&menu)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if id == "tray-show" {
                restore_main_window_from_tray(app);
            } else if id == "tray-exit-full-desktop" {
                let app_clone = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = app_clone.state::<std::sync::Arc<DesktopState>>();
                    let _ = state.full_desktop.disable(&app_clone, "tray-exit").await;
                });
            } else if id == "tray-quit" {
                request_app_quit(app);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                restore_main_window_from_tray(tray.app_handle());
            }
        })
        .build(app)
        .map_err(|e| format!("Tray build failed: {e}"))?;

    Ok(())
}

pub fn restore_main_window_from_tray(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let state = app.state::<std::sync::Arc<DesktopState>>();
    if state
        .full_desktop
        .status("tray-restore")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            let st = app_clone.state::<std::sync::Arc<DesktopState>>();
            let _ = st
                .full_desktop
                .set_interactive(&app_clone, true, "tray-restore")
                .await;
            if let Some(w) = app_clone.get_webview_window("main") {
                emit_window_state(&w, &st);
            }
        });
        return;
    }
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
    emit_window_state(&win, &state);
}

pub fn request_app_quit(app: &AppHandle) {
    let state = app.state::<std::sync::Arc<DesktopState>>();
    trigger_main_window_close(app, &state, Some(CloseBehavior::Exit));
}

pub fn trigger_main_window_close(
    app: &AppHandle,
    state: &std::sync::Arc<DesktopState>,
    behavior_override: Option<CloseBehavior>,
) {
    if state.quitting.load(Ordering::SeqCst) {
        return;
    }
    if state.closing_in_flight.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(next_behavior) = behavior_override
        && let Ok(mut guard) = state.close_behavior.lock()
    {
        *guard = next_behavior;
    }
    let behavior = behavior_override.unwrap_or_else(|| {
        state
            .close_behavior
            .lock()
            .map(|g| *g)
            .unwrap_or(CloseBehavior::Exit)
    });
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let st_inner = app_clone.state::<std::sync::Arc<DesktopState>>();
        flush_fx_autosave_before_close(&app_clone, &st_inner, "main-close").await;
        if behavior == CloseBehavior::Tray {
            let _ = setup_tray_icon(&app_clone);
            if let Some(w) = app_clone.get_webview_window("main") {
                let _ = w.hide();
                emit_window_state(&w, &st_inner);
            }
            st_inner.closing_in_flight.store(false, Ordering::SeqCst);
        } else {
            perform_full_app_shutdown(&app_clone, &st_inner).await;
            app_clone.exit(0);
            tokio::time::sleep(std::time::Duration::from_millis(750)).await;
            let _ = process_lifecycle::terminate_all_descendant_processes();
            std::process::exit(0);
        }
    });
}

/// Tears down all background helpers, webview windows, servers, global hotkeys, tray icon,
/// and child processes (`msedgewebview2.exe`, `ffmpeg.exe`, Wallpaper Engine child) cleanly.
pub async fn perform_full_app_shutdown(app: &AppHandle, state: &Arc<DesktopState>) {
    state.quitting.store(true, Ordering::SeqCst);
    let _ = state.wallpaper_runtime.stop("", app).await;
    let _ = state.full_desktop.disable(app, "app-shutdown").await;
    state.desktop_lyrics.close(app);
    let _ = app.global_shortcut().unregister_all();
    let _ = app.remove_tray_by_id("mineradio-tray");

    let (app_srv, helper_srv) = match app.state::<ManagedServers>().lock() {
        Ok(mut guard) => guard.take_all(),
        Err(poisoned) => poisoned.into_inner().take_all(),
    };
    drop(helper_srv);
    if let Some(srv) = app_srv {
        let _ = tokio::time::timeout(std::time::Duration::from_millis(600), srv.shutdown()).await;
    }

    for (_, win) in app.webview_windows() {
        let _ = win.destroy();
    }

    let _ = mineradio_app::state::trim_global_runtime_caches();
    let _ = process_lifecycle::terminate_all_descendant_processes();
}

pub async fn flush_fx_autosave_before_close(app: &AppHandle, state: &DesktopState, reason: &str) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let safe_reason: String = reason
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-'))
        .take(48)
        .collect();
    let r = if safe_reason.is_empty() {
        "main-close".to_string()
    } else {
        safe_reason
    };
    let script = format!(
        "(function(){{try{{if(typeof flushLyricLayoutSave==='function'){{flushLyricLayoutSave('{r}');}}}}catch(_){{}}}})();"
    );
    let notified = state.fx_flush_notify.notified();
    let _ = win.eval(&script);
    let _ = tokio::time::timeout(std::time::Duration::from_millis(450), notified).await;
}

#[tauri::command]
pub async fn desktop_window_minimize(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    if state
        .full_desktop
        .status("window-minimize")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Ok(state
            .full_desktop
            .set_interactive(&app, false, "window-minimize")
            .await);
    }
    if let Ok(mut guard) = state.minimize_intent_until.lock() {
        *guard = now_millis() + 3000;
    }
    let _ = window.minimize();
    Ok(serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn desktop_window_restore(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    if let Ok(mut guard) = state.minimize_intent_until.lock() {
        *guard = 0;
    }
    if state
        .full_desktop
        .status("window-restore")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        let _ = state
            .full_desktop
            .set_interactive(&app, true, "window-restore")
            .await;
        return Ok(
            serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null)
        );
    }
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    if !window.is_visible().unwrap_or(true) {
        let _ = window.show();
    }
    let _ = window.set_focus();
    emit_window_state(&window, &state);
    Ok(serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn desktop_window_toggle_maximize(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    if state
        .full_desktop
        .status("window-toggle-maximize")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Ok(
            serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null)
        );
    }
    toggle_window_fullscreen(&window, &state);
    Ok(serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn desktop_window_toggle_fullscreen(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    if state
        .full_desktop
        .status("window-toggle-fullscreen")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Ok(
            serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null)
        );
    }
    toggle_window_fullscreen(&window, &state);
    Ok(serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn desktop_window_exit_fullscreen_windowed(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    if state
        .full_desktop
        .status("window-exit-fullscreen")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Ok(
            serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null)
        );
    }
    exit_fullscreen_to_window(&window, &state);
    Ok(serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null))
}

#[tauri::command]
pub fn desktop_window_get_state(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    serde_json::to_value(collect_window_state(&window, &state)).unwrap_or(Value::Null)
}

#[tauri::command]
pub async fn desktop_window_close(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    behavior: Option<String>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let parsed_override = behavior
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| CloseBehavior::parse(Some(s)));
    trigger_main_window_close(&app, &state, parsed_override);
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn desktop_window_get_close_behavior(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let behavior = state
        .close_behavior
        .lock()
        .map(|g| g.as_str())
        .unwrap_or("exit");
    json!({ "behavior": behavior })
}

#[tauri::command]
pub fn desktop_window_set_close_behavior(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    behavior: Option<String>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let parsed = CloseBehavior::parse(behavior.as_deref());
    if let Ok(mut guard) = state.close_behavior.lock() {
        *guard = parsed;
    }
    if parsed == CloseBehavior::Tray {
        let _ = setup_tray_icon(&app);
    }
    json!({ "ok": true, "behavior": parsed.as_str() })
}

#[tauri::command]
pub fn desktop_copy_clipboard_text(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    text: String,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    match app.clipboard().write_text(text) {
        Ok(()) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
pub fn desktop_read_clipboard_text(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let text = app.clipboard().read_text().unwrap_or_default();
    json!({ "ok": true, "text": text })
}

#[tauri::command]
pub fn mineradio_open_update_page(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    url: String,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_SENDER" });
    }
    let target = url.trim();
    if target.is_empty() || target.len() > 2048 {
        return json!({ "ok": false, "error": "INVALID_UPDATE_URL" });
    }
    let Ok(parsed) = url::Url::parse(target) else {
        return json!({ "ok": false, "error": "INVALID_UPDATE_URL" });
    };
    if parsed.scheme() != "https" {
        return json!({ "ok": false, "error": "INVALID_UPDATE_URL" });
    }
    #[allow(deprecated)]
    match app.shell().open(parsed.as_str(), None) {
        Ok(()) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
pub async fn mineradio_restart_app(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    flush_fx_autosave_before_close(&app, &state, "app-restart").await;
    perform_full_app_shutdown(&app, &state).await;
    app.restart();
}

#[tauri::command]
pub fn mineradio_gesture_camera_request_permission(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "GESTURE_CAMERA_UNTRUSTED_SENDER" });
    }
    let expires_at = now_millis() + 45_000;
    if let Ok(mut guard) = state.gesture_camera_expires_at.lock() {
        *guard = expires_at;
    }
    json!({ "ok": true, "expiresAt": expires_at })
}

#[tauri::command]
pub fn mineradio_resolve_recent_drop_paths(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
    items: Vec<DropMatchInput>,
) -> HashMap<String, String> {
    if !state.is_trusted_main_window(&window) {
        return HashMap::new();
    }
    let pairs: Vec<(String, u64)> = items.into_iter().map(|i| (i.name, i.size)).collect();
    state
        .resolve_recent_drop_paths(&pairs)
        .into_iter()
        .map(|(idx, path)| (idx.to_string(), path))
        .collect()
}
