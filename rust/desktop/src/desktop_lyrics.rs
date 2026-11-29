use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value, json};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Position, Size, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::state::DesktopState;
#[cfg(windows)]
use crate::state::now_millis;
use crate::window_manager::build_bridge_script;

#[derive(Debug, Clone, Copy)]
pub struct HotBounds {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct LyricsBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub struct DesktopLyricsManager {
    pub state: Mutex<Map<String, Value>>,
    pub user_bounds: Mutex<Option<LyricsBounds>>,
    pub hot_bounds: Mutex<Option<HotBounds>>,
    pub pointer_capture: AtomicBool,
    pub mouse_ignored: Mutex<Option<bool>>,
    pub programmatic_move: AtomicBool,
    pub poller_running: AtomicBool,
    pub last_middle_at: Mutex<u64>,
}

impl Default for DesktopLyricsManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopLyricsManager {
    pub fn new() -> Self {
        let mut initial = Map::new();
        initial.insert("enabled".to_string(), Value::Bool(false));
        initial.insert("clickThrough".to_string(), Value::Bool(true));
        initial.insert("y".to_string(), json!(0.76));
        initial.insert("opacity".to_string(), json!(0.92));
        Self {
            state: Mutex::new(initial),
            user_bounds: Mutex::new(None),
            hot_bounds: Mutex::new(None),
            pointer_capture: AtomicBool::new(false),
            mouse_ignored: Mutex::new(None),
            programmatic_move: AtomicBool::new(false),
            poller_running: AtomicBool::new(false),
            last_middle_at: Mutex::new(0),
        }
    }

    pub fn is_locked(&self) -> bool {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.get("clickThrough").and_then(Value::as_bool))
            .unwrap_or(true)
    }

    pub fn is_enabled(&self) -> bool {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.get("enabled").and_then(Value::as_bool))
            .unwrap_or(false)
    }

    pub fn state_value(&self) -> Value {
        let guard = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        Value::Object(guard.clone())
    }

    pub fn merge_state(&self, payload: &Value, enabled_override: Option<bool>) -> (bool, bool) {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let prev_y = guard.get("y").and_then(Value::as_f64);
        if let Some(obj) = payload.as_object() {
            for (k, v) in obj {
                guard.insert(k.clone(), v.clone());
            }
        }
        if let Some(enabled) = enabled_override {
            guard.insert("enabled".to_string(), Value::Bool(enabled));
        }
        let next_y = guard.get("y").and_then(Value::as_f64);
        let y_changed = match (prev_y, next_y) {
            (Some(a), Some(b)) => (a - b).abs() > 0.001,
            (None, Some(_)) => true,
            _ => false,
        };
        if y_changed && let Ok(mut ub) = self.user_bounds.lock() {
            *ub = None;
        }
        let locked = guard
            .get("clickThrough")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        (y_changed, locked)
    }

    pub fn apply_mouse_behavior(&self, app: &AppHandle) {
        let Some(win) = app.get_webview_window("desktop-lyrics") else {
            return;
        };
        let locked = self.is_locked();
        let capture = self.pointer_capture.load(Ordering::Relaxed);
        let should_ignore = locked || !capture;
        if let Ok(mut guard) = self.mouse_ignored.lock() {
            if *guard == Some(should_ignore) {
                return;
            }
            *guard = Some(should_ignore);
        }
        let _ = win.set_ignore_cursor_events(should_ignore);
    }

    pub fn send_state(&self, app: &AppHandle) {
        if let Some(win) = app.get_webview_window("desktop-lyrics") {
            let _ = win.emit("mineradio-desktop-lyrics-state", self.state_value());
        }
    }

    pub fn broadcast_lock_state(&self, app: &AppHandle) {
        let locked = self.is_locked();
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.emit(
                "mineradio-desktop-lyrics-lock-state",
                json!({ "locked": locked }),
            );
        }
        self.send_state(app);
    }

    pub fn broadcast_enabled_state(&self, app: &AppHandle, enabled: bool) {
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.emit(
                "mineradio-desktop-lyrics-enabled-state",
                json!({ "enabled": enabled }),
            );
        }
    }

    pub fn close(&self, app: &AppHandle) {
        self.merge_state(&Value::Null, Some(false));
        self.pointer_capture.store(false, Ordering::Relaxed);
        self.poller_running.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.mouse_ignored.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.hot_bounds.lock() {
            *guard = None;
        }
        if let Some(win) = app.get_webview_window("desktop-lyrics") {
            self.send_state(app);
            let _ = win.close();
        }
        self.broadcast_enabled_state(app, false);
    }
}

pub fn clamp_f64(value: Option<f64>, min: f64, max: f64, fallback: f64) -> f64 {
    match value {
        Some(n) if n.is_finite() => n.clamp(min, max),
        _ => fallback,
    }
}

pub fn desktop_lyrics_default_bounds(app: &AppHandle, y_val: Option<f64>) -> LyricsBounds {
    let monitor = app.primary_monitor().ok().flatten().or_else(|| {
        app.get_webview_window("main")
            .and_then(|w| w.current_monitor().ok().flatten())
    });
    let (bx, by, bw, bh) = if let Some(m) = monitor {
        let scale = m.scale_factor().max(1.0);
        (
            (m.position().x as f64 / scale).round(),
            (m.position().y as f64 / scale).round(),
            (m.size().width as f64 / scale).round(),
            (m.size().height as f64 / scale).round(),
        )
    } else {
        (0.0, 0.0, 1920.0, 1080.0)
    };
    let y_ratio = clamp_f64(y_val, 0.08, 0.92, 0.76);
    let width = (bw * 0.72).max(880.0).min((bw - 96.0).max(320.0)).round() as u32;
    let height = (bh * 0.38)
        .clamp(340.0, 560.0)
        .min((bh - 96.0).max(180.0))
        .round() as u32;
    let x = (bx + (bw - width as f64) / 2.0).round() as i32;
    let y = (by + bh * y_ratio - height as f64 / 2.0).round() as i32;
    LyricsBounds {
        x,
        y,
        width,
        height,
    }
}

pub fn constrain_desktop_lyrics_bounds(app: &AppHandle, bounds: LyricsBounds) -> LyricsBounds {
    let monitor = app.primary_monitor().ok().flatten();
    let (ax, ay, aw, ah) = if let Some(m) = monitor {
        let scale = m.scale_factor().max(1.0);
        (
            (m.position().x as f64 / scale).round(),
            (m.position().y as f64 / scale).round(),
            (m.size().width as f64 / scale).round(),
            (m.size().height as f64 / scale).round(),
        )
    } else {
        (0.0, 0.0, 1920.0, 1080.0)
    };
    let width = (bounds.width as f64).clamp(320.0, aw.max(320.0)).round() as u32;
    let height = (bounds.height as f64).clamp(180.0, ah.max(180.0)).round() as u32;
    let max_x = ax + (aw - width as f64).max(0.0);
    let max_y = ay + (ah - height as f64).max(0.0);
    let x = (bounds.x as f64).clamp(ax, max_x.max(ax)).round() as i32;
    let y = (bounds.y as f64).clamp(ay, max_y.max(ay)).round() as i32;
    LyricsBounds {
        x,
        y,
        width,
        height,
    }
}

fn position_lyrics_window(
    app: &AppHandle,
    win: &WebviewWindow,
    manager: &DesktopLyricsManager,
    force: bool,
) {
    let y_val = manager
        .state
        .lock()
        .ok()
        .and_then(|g| g.get("y").and_then(Value::as_f64));
    let manual = if !force {
        manager.user_bounds.lock().ok().and_then(|g| *g)
    } else {
        None
    };
    let target = constrain_desktop_lyrics_bounds(
        app,
        manual.unwrap_or_else(|| desktop_lyrics_default_bounds(app, y_val)),
    );
    manager.programmatic_move.store(true, Ordering::Relaxed);
    let _ = win.set_size(Size::Logical(LogicalSize::new(
        target.width as f64,
        target.height as f64,
    )));
    let _ = win.set_position(Position::Logical(LogicalPosition::new(
        target.x as f64,
        target.y as f64,
    )));
    manager.programmatic_move.store(false, Ordering::Relaxed);
}

pub fn create_or_update_desktop_lyrics_window(
    app: &AppHandle,
    state: &DesktopState,
    payload: &Value,
) -> Result<(), String> {
    let (y_changed, _) = state.desktop_lyrics.merge_state(payload, Some(true));
    if let Some(existing) = app.get_webview_window("desktop-lyrics") {
        if y_changed {
            position_lyrics_window(app, &existing, &state.desktop_lyrics, true);
        }
        state.desktop_lyrics.apply_mouse_behavior(app);
        state.desktop_lyrics.send_state(app);
        return Ok(());
    }

    let url_str = format!("http://127.0.0.1:{}/desktop-lyrics.html", state.app_port);
    let parsed_url = url::Url::parse(&url_str).map_err(|e| format!("Invalid lyrics URL: {e}"))?;
    let bridge = build_bridge_script(
        state.app_port,
        state.desktop_port(),
        &state.desktop_token,
        "desktop-lyrics",
        None,
    );

    let y_val = state
        .desktop_lyrics
        .state
        .lock()
        .ok()
        .and_then(|g| g.get("y").and_then(Value::as_f64));
    let bounds = desktop_lyrics_default_bounds(app, y_val);

    #[allow(unused_mut)]
    let mut win_builder =
        WebviewWindowBuilder::new(app, "desktop-lyrics", WebviewUrl::External(parsed_url))
            .title("Mineradio Desktop Lyrics")
            .data_directory(state.webview_data_dir())
            .inner_size(bounds.width as f64, bounds.height as f64)
            .position(bounds.x as f64, bounds.y as f64)
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .visible(false)
            .focused(false)
            .focusable(false)
            .initialization_script(&bridge);
    #[cfg(windows)]
    {
        win_builder = win_builder.additional_browser_args(crate::WEBVIEW_BROWSER_ARGS);
    }
    let win = win_builder
        .build()
        .map_err(|e| format!("Failed to create desktop-lyrics window: {e}"))?;

    let _ = win.set_visible_on_all_workspaces(true);
    let _ = win.show();
    state.desktop_lyrics.apply_mouse_behavior(app);
    state.desktop_lyrics.send_state(app);
    start_middle_click_poller(app, state);

    let app_clone = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Destroyed => {
            let st = app_clone.state::<std::sync::Arc<DesktopState>>();
            st.desktop_lyrics
                .poller_running
                .store(false, Ordering::SeqCst);
            if let Ok(mut g) = st.desktop_lyrics.mouse_ignored.lock() {
                *g = None;
            }
        }
        WindowEvent::Moved(_) => {
            let st = app_clone.state::<std::sync::Arc<DesktopState>>();
            if st.desktop_lyrics.programmatic_move.load(Ordering::Relaxed) {
                return;
            }
            if let Some(w) = app_clone.get_webview_window("desktop-lyrics")
                && let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size())
            {
                let scale = w
                    .current_monitor()
                    .ok()
                    .flatten()
                    .map(|m| m.scale_factor().max(1.0))
                    .unwrap_or(1.0);
                if let Ok(mut ub) = st.desktop_lyrics.user_bounds.lock() {
                    *ub = Some(LyricsBounds {
                        x: (pos.x as f64 / scale).round() as i32,
                        y: (pos.y as f64 / scale).round() as i32,
                        width: (size.width as f64 / scale).round().max(320.0) as u32,
                        height: (size.height as f64 / scale).round().max(180.0) as u32,
                    });
                }
            }
        }
        _ => {}
    });

    Ok(())
}

fn start_middle_click_poller(app: &AppHandle, state: &DesktopState) {
    if state
        .desktop_lyrics
        .poller_running
        .swap(true, Ordering::SeqCst)
    {
        return;
    }
    let app_handle = app.clone();
    std::thread::spawn(move || {
        #[cfg(windows)]
        let mut prev_down = false;
        loop {
            let st = app_handle.state::<std::sync::Arc<DesktopState>>();
            if !st.desktop_lyrics.poller_running.load(Ordering::SeqCst)
                || !st.desktop_lyrics.is_enabled()
                || app_handle.get_webview_window("desktop-lyrics").is_none()
            {
                st.desktop_lyrics
                    .poller_running
                    .store(false, Ordering::SeqCst);
                break;
            }

            #[cfg(windows)]
            {
                let (mmb_down, pt) = poll_win32_middle_mouse();
                if mmb_down && !prev_down {
                    handle_middle_click_toggle(&app_handle, &st, pt);
                }
                prev_down = mmb_down;
                if let Some((cx, cy)) = pt {
                    update_hover_capture_win32(&app_handle, &st, cx, cy);
                }
            }

            std::thread::sleep(std::time::Duration::from_millis(24));
        }
    });
}

#[cfg(windows)]
fn poll_win32_middle_mouse() -> (bool, Option<(i32, i32)>) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    // SAFETY: Win32 GetAsyncKeyState and GetCursorPos operate on stack POINT with no invariants.
    unsafe {
        let down = (GetAsyncKeyState(i32::from(VK_MBUTTON.0)) as u16 & 0x8000) != 0;
        let mut pt = POINT::default();
        let ok = GetCursorPos(&mut pt).is_ok();
        (down, if ok { Some((pt.x, pt.y)) } else { None })
    }
}

#[cfg(windows)]
fn cursor_in_lyrics_hot_bounds(app: &AppHandle, state: &DesktopState, cx: i32, cy: i32) -> bool {
    let Some(win) = app.get_webview_window("desktop-lyrics") else {
        return false;
    };
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
        return false;
    };
    let scale = win
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor().max(1.0))
        .unwrap_or(1.0);
    let hot = state.desktop_lyrics.hot_bounds.lock().ok().and_then(|g| *g);
    let (left, top, right, bottom) = if let Some(h) = hot {
        (
            pos.x as f64 + h.left * scale,
            pos.y as f64 + h.top * scale,
            pos.x as f64 + h.right * scale,
            pos.y as f64 + h.bottom * scale,
        )
    } else {
        (
            pos.x as f64,
            pos.y as f64,
            pos.x as f64 + size.width as f64,
            pos.y as f64 + size.height as f64,
        )
    };
    let fx = cx as f64;
    let fy = cy as f64;
    fx >= left && fx <= right && fy >= top && fy <= bottom
}

#[cfg(windows)]
fn handle_middle_click_toggle(app: &AppHandle, state: &DesktopState, pt: Option<(i32, i32)>) {
    let Some((cx, cy)) = pt else {
        return;
    };
    let now = now_millis();
    if let Ok(mut last) = state.desktop_lyrics.last_middle_at.lock() {
        if now.saturating_sub(*last) < 260 {
            return;
        }
        if !cursor_in_lyrics_hot_bounds(app, state, cx, cy) {
            return;
        }
        *last = now;
    } else {
        return;
    }

    let next_locked = !state.desktop_lyrics.is_locked();
    if let Ok(mut guard) = state.desktop_lyrics.state.lock() {
        guard.insert("clickThrough".to_string(), Value::Bool(next_locked));
    }
    state
        .desktop_lyrics
        .pointer_capture
        .store(!next_locked, Ordering::Relaxed);
    state.desktop_lyrics.apply_mouse_behavior(app);
    state.desktop_lyrics.broadcast_lock_state(app);
}

#[cfg(windows)]
fn update_hover_capture_win32(app: &AppHandle, state: &DesktopState, cx: i32, cy: i32) {
    if state.desktop_lyrics.is_locked() {
        return;
    }
    let inside = cursor_in_lyrics_hot_bounds(app, state, cx, cy);
    let prev = state
        .desktop_lyrics
        .pointer_capture
        .swap(inside, Ordering::Relaxed);
    if prev != inside {
        state.desktop_lyrics.apply_mouse_behavior(app);
    }
}

#[tauri::command]
pub fn mineradio_desktop_lyrics_set_enabled(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    enabled: bool,
    payload: Option<Value>,
) -> Value {
    let allowed = state.is_trusted_main_window(&window)
        || (!enabled && state.is_trusted_overlay_or_main(&window));
    if !allowed {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    if enabled {
        let p = payload.unwrap_or_else(|| json!({}));
        match create_or_update_desktop_lyrics_window(&app, &state, &p) {
            Ok(()) => {
                state.desktop_lyrics.broadcast_enabled_state(&app, true);
                json!({ "ok": true })
            }
            Err(e) => json!({ "ok": false, "error": e }),
        }
    } else {
        state.desktop_lyrics.close(&app);
        json!({ "ok": true })
    }
}

#[tauri::command]
pub fn mineradio_desktop_lyrics_update(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let p = payload.unwrap_or_else(|| json!({}));
    let enabled_in_payload = p.get("enabled").and_then(Value::as_bool);
    let will_enable = enabled_in_payload.unwrap_or_else(|| state.desktop_lyrics.is_enabled());
    if will_enable {
        match create_or_update_desktop_lyrics_window(&app, &state, &p) {
            Ok(()) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        }
    } else {
        state.desktop_lyrics.merge_state(&p, None);
        if app.get_webview_window("desktop-lyrics").is_some() {
            state.desktop_lyrics.send_state(&app);
        }
        json!({ "ok": true })
    }
}

#[tauri::command]
pub fn mineradio_desktop_lyrics_set_dragging(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
    #[allow(unused_variables)] dragging: bool,
) -> Value {
    if !state.is_trusted_overlay_or_main(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    json!({ "ok": true })
}

#[tauri::command]
pub fn mineradio_desktop_lyrics_set_pointer_capture(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    active: bool,
) -> Value {
    if !state.is_trusted_overlay_or_main(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    state
        .desktop_lyrics
        .pointer_capture
        .store(active, Ordering::Relaxed);
    state.desktop_lyrics.apply_mouse_behavior(&app);
    json!({ "ok": true })
}

#[tauri::command]
pub fn mineradio_desktop_lyrics_set_hot_bounds(
    window: WebviewWindow,
    state: State<'_, std::sync::Arc<DesktopState>>,
    bounds: Option<Value>,
) -> Value {
    if !state.is_trusted_overlay_or_main(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let b = bounds.unwrap_or_else(|| json!({}));
    let left = clamp_f64(b.get("left").and_then(Value::as_f64), -2000.0, 4000.0, 0.0);
    let top = clamp_f64(b.get("top").and_then(Value::as_f64), -2000.0, 4000.0, 0.0);
    let right = clamp_f64(
        b.get("right").and_then(Value::as_f64),
        left + 1.0,
        6000.0,
        left + 1.0,
    );
    let bottom = clamp_f64(
        b.get("bottom").and_then(Value::as_f64),
        top + 1.0,
        6000.0,
        top + 1.0,
    );
    if let Ok(mut guard) = state.desktop_lyrics.hot_bounds.lock() {
        *guard = Some(HotBounds {
            left,
            top,
            right,
            bottom,
        });
    }
    json!({ "ok": true })
}

#[tauri::command]
pub fn mineradio_desktop_lyrics_set_lock_state(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    locked: bool,
) -> Value {
    if !state.is_trusted_overlay_or_main(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    if let Ok(mut guard) = state.desktop_lyrics.state.lock() {
        guard.insert("clickThrough".to_string(), Value::Bool(locked));
    }
    if locked {
        state
            .desktop_lyrics
            .pointer_capture
            .store(false, Ordering::Relaxed);
    }
    state.desktop_lyrics.apply_mouse_behavior(&app);
    state.desktop_lyrics.broadcast_lock_state(&app);
    json!({ "ok": true, "locked": state.desktop_lyrics.is_locked() })
}

#[tauri::command]
pub fn mineradio_desktop_lyrics_move_by(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, std::sync::Arc<DesktopState>>,
    dx: f64,
    dy: f64,
) -> Value {
    if !state.is_trusted_overlay_or_main(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let Some(lyrics_win) = app.get_webview_window("desktop-lyrics") else {
        return json!({ "ok": false, "error": "NO_DESKTOP_LYRICS_WINDOW" });
    };
    if state.desktop_lyrics.is_locked() {
        return json!({ "ok": false, "error": "DESKTOP_LYRICS_LOCKED" });
    }
    let Ok(pos) = lyrics_win.outer_position() else {
        return json!({ "ok": false, "error": "DESKTOP_LYRICS_MOVE_FAILED" });
    };
    let scale = lyrics_win
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor().max(1.0))
        .unwrap_or(1.0);
    let step_x = clamp_f64(Some(dx), -160.0, 160.0, 0.0);
    let step_y = clamp_f64(Some(dy), -160.0, 160.0, 0.0);
    let next_x = (pos.x as f64 / scale + step_x).round();
    let next_y = (pos.y as f64 / scale + step_y).round();
    let _ = lyrics_win.set_position(Position::Logical(LogicalPosition::new(next_x, next_y)));
    if let Ok(size) = lyrics_win.outer_size()
        && let Ok(mut ub) = state.desktop_lyrics.user_bounds.lock()
    {
        *ub = Some(LyricsBounds {
            x: next_x as i32,
            y: next_y as i32,
            width: (size.width as f64 / scale).round().max(320.0) as u32,
            height: (size.height as f64 / scale).round().max(180.0) as u32,
        });
    }
    json!({ "ok": true })
}
