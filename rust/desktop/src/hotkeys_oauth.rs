use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Router;
use axum::extract::{Query, State as AxumState};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use spotify_api_rs::port::{
    build_spotify_o_auth_authorize_url, clear_spotify_token, exchange_spotify_o_auth_code,
    get_spotify_o_auth_config,
};
use sysinfo::{Pid, System};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_shell::ShellExt;
use tokio::sync::{Mutex as AsyncMutex, oneshot};

use crate::state::{DesktopState, now_millis};

pub const MEMORY_MASK_WORKING_SET: u32 = 1;
pub const MEMORY_MASK_MODIFIED_LIST: u32 = 4;
pub const MEMORY_MASK_STANDBY_LIST: u32 = 8;
pub const MEMORY_MASK_STANDBY_LOW: u32 = 16;
pub const MEMORY_MASK_DEFAULT: u32 = MEMORY_MASK_WORKING_SET
    | MEMORY_MASK_MODIFIED_LIST
    | MEMORY_MASK_STANDBY_LIST
    | MEMORY_MASK_STANDBY_LOW;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryAutoState {
    pub app_trim_enabled: bool,
    pub background_trim_enabled: bool,
    pub enabled: bool,
    pub mask: u32,
    pub interval_min: u32,
    pub threshold_percent: u32,
    pub auto_elevate: bool,
    pub last_run_at: u64,
    pub last_reason: String,
    pub last_result: Option<Value>,
    pub last_error: String,
}

impl Default for MemoryAutoState {
    fn default() -> Self {
        Self {
            app_trim_enabled: true,
            background_trim_enabled: true,
            enabled: false,
            mask: MEMORY_MASK_DEFAULT,
            interval_min: 30,
            threshold_percent: 78,
            auto_elevate: false,
            last_run_at: 0,
            last_reason: String::new(),
            last_result: None,
            last_error: String::new(),
        }
    }
}

pub struct HotkeyManager {
    pub registered: HashMap<String, String>,
}

impl Default for HotkeyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self {
            registered: HashMap::new(),
        }
    }
}

pub fn normalize_accelerator(raw: &str) -> String {
    let parts: Vec<String> = raw
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|tok| match tok.to_ascii_lowercase().as_str() {
            "commandorcontrol" | "cmdorctrl" => "CmdOrCtrl".to_string(),
            "command" | "cmd" | "super" | "meta" => "Super".to_string(),
            "control" | "ctrl" => "Control".to_string(),
            "option" | "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "esc" | "escape" => "Escape".to_string(),
            "return" | "enter" => "Enter".to_string(),
            "plus" => "Equal".to_string(),
            "mediaplaypause" => "MediaPlayPause".to_string(),
            "medianexttrack" => "MediaTrackNext".to_string(),
            "mediaprevioustrack" => "MediaTrackPrevious".to_string(),
            "mediastop" => "MediaStop".to_string(),
            _ => tok.to_string(),
        })
        .collect();
    parts.join("+")
}

#[tauri::command]
pub fn mineradio_hotkeys_configure_global(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    bindings: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let list = bindings
        .as_ref()
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let _ = app.global_shortcut().unregister_all();
    if let Ok(mut guard) = state.hotkeys.lock() {
        guard.registered.clear();
    }

    let mut results = Vec::new();
    for item in list {
        let action = item
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let accelerator = item
            .get("accelerator")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if action.is_empty() || accelerator.is_empty() {
            continue;
        }
        let normalized = normalize_accelerator(&accelerator);
        let parsed = Shortcut::from_str(&normalized);
        let reg_res = match parsed {
            Ok(shortcut) => {
                let action_clone = action.clone();
                app.global_shortcut()
                    .on_shortcut(shortcut, move |app_handle, _shortcut, event| {
                        if event.state == ShortcutState::Pressed
                            && let Some(main_win) = app_handle.get_webview_window("main")
                        {
                            let _ = main_win
                                .emit("mineradio-global-hotkey", json!({ "action": action_clone }));
                        }
                    })
                    .map_err(|e| e.to_string())
            }
            Err(e) => Err(format!("INVALID_SHORTCUT: {e}")),
        };

        match reg_res {
            Ok(()) => {
                if let Ok(mut guard) = state.hotkeys.lock() {
                    guard.registered.insert(action.clone(), normalized);
                }
                results.push(json!({
                    "action": action,
                    "accelerator": accelerator,
                    "ok": true,
                }));
            }
            Err(_) => {
                results.push(json!({
                    "action": action,
                    "accelerator": accelerator,
                    "ok": false,
                    "conflict": {
                        "sourceName": "Hệ thống / Phần mềm khác",
                        "sourceIcon": "warning",
                        "reason": "Tổ hợp phím này đang được sử dụng hoặc thuộc quyền giữ của hệ thống",
                    }
                }));
            }
        }
    }

    json!({ "ok": true, "results": results })
}

#[tauri::command]
pub fn mineradio_get_gpu_diagnostics(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let angle = if cfg!(windows) { "d3d11" } else { "native" };
    json!({
        "status": {
            "2d_canvas": "enabled",
            "gpu_compositing": "enabled",
            "webgl": "enabled_on",
            "webgl2": "enabled_on",
        },
        "basicInfo": {
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "backend": "tauri-v2-pure-rust",
        },
        "switches": {
            "safeGpuRasterization": true,
            "ignoreGpuBlocklist": std::env::var("MINERADIO_IGNORE_GPU_BLOCKLIST").ok().as_deref() == Some("1"),
            "forceHighPerformanceGpu": std::env::var("MINERADIO_FORCE_HIGH_PERFORMANCE_GPU").ok().as_deref() == Some("1"),
            "keepBackgroundRendering": std::env::var("MINERADIO_KEEP_BACKGROUND_RENDERING").ok().as_deref() == Some("1"),
            "angle": angle,
        }
    })
}

fn collect_app_process_tree(sys: &mut System) -> (u64, u64, Vec<u32>) {
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let root_pid_u32 = std::process::id();
    let root_pid = Pid::from_u32(root_pid_u32);
    let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, proc_info) in sys.processes() {
        if let Some(parent) = proc_info.parent() {
            children_by_parent
                .entry(parent.as_u32())
                .or_default()
                .push(pid.as_u32());
        }
    }

    let mut all_pids = Vec::new();
    let mut visited = std::collections::HashSet::new();
    let mut stack = vec![root_pid_u32];
    while let Some(pid_u32) = stack.pop() {
        if !visited.insert(pid_u32) {
            continue;
        }
        all_pids.push(pid_u32);
        if let Some(kids) = children_by_parent.get(&pid_u32) {
            for &kid in kids {
                if !visited.contains(&kid) {
                    stack.push(kid);
                }
            }
        }
    }

    let host_bytes = sys.process(root_pid).map(|p| p.memory()).unwrap_or(0);
    let mut child_bytes = 0u64;
    for &pid_u32 in &all_pids {
        if pid_u32 == root_pid_u32 {
            continue;
        }
        if let Some(p) = sys.process(Pid::from_u32(pid_u32)) {
            child_bytes = child_bytes.saturating_add(p.memory());
        }
    }
    (host_bytes, child_bytes, all_pids)
}

pub fn collect_memory_snapshot() -> Value {
    let mut sys = System::new();
    sys.refresh_memory();
    let (host_bytes, child_bytes, all_pids) = collect_app_process_tree(&mut sys);

    let total_bytes = sys.total_memory();
    let avail = sys.available_memory();
    let free_bytes = if avail > 0 { avail } else { sys.free_memory() };
    let used_bytes = total_bytes.saturating_sub(free_bytes);
    let total_mb = (total_bytes as f64 / 1_048_576.0).round() as u64;
    let free_mb = (free_bytes as f64 / 1_048_576.0).round() as u64;
    let used_mb = (used_bytes as f64 / 1_048_576.0).round() as u64;
    let used_percent = if total_bytes > 0 {
        ((used_bytes as f64 * 100.0) / total_bytes as f64).round() as u64
    } else {
        0
    };
    let total_app_bytes = host_bytes.saturating_add(child_bytes);
    let rss_mb = (total_app_bytes as f64 / 1_048_576.0).round() as u64;
    let host_mb = (host_bytes as f64 / 1_048_576.0).round() as u64;
    let webview_mb = (child_bytes as f64 / 1_048_576.0).round() as u64;

    let platform_str = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    };

    json!({
        "platform": platform_str,
        "totalBytes": total_bytes,
        "freeBytes": free_bytes,
        "usedBytes": used_bytes,
        "totalMB": total_mb,
        "freeMB": free_mb,
        "usedMB": used_mb,
        "usedPercent": used_percent,
        "process": {
            "rssMB": rss_mb,
            "hostMB": host_mb,
            "webviewMB": webview_mb,
            "processCount": all_pids.len(),
            "heapMB": 0,
        },
        "source": "sysinfo",
    })
}

fn system_purge_available() -> bool {
    cfg!(windows)
        && std::env::var("MINERADIO_DISABLE_SYSTEM_MEMORY_PURGE")
            .ok()
            .as_deref()
            != Some("1")
}

fn system_purge_enabled() -> bool {
    system_purge_available()
        && std::env::var("MINERADIO_DISABLE_AUTOMATIC_SYSTEM_MEMORY_PURGE")
            .ok()
            .as_deref()
            != Some("1")
}

fn is_main_window_foreground_visible(app: &AppHandle) -> bool {
    let Some(win) = app.get_webview_window("main") else {
        return false;
    };
    win.is_visible().unwrap_or(false) && !win.is_minimized().unwrap_or(false)
}

fn normalize_mask(raw: Option<u32>) -> u32 {
    let valid = MEMORY_MASK_WORKING_SET
        | MEMORY_MASK_MODIFIED_LIST
        | MEMORY_MASK_STANDBY_LIST
        | MEMORY_MASK_STANDBY_LOW;
    match raw {
        Some(m) if (m & valid) != 0 => m & valid,
        _ => MEMORY_MASK_DEFAULT,
    }
}

#[cfg(windows)]
fn win32_trim_current_process() -> Value {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };

    let mut sys = System::new();
    let (_host_bytes, _child_bytes, all_pids) = collect_app_process_tree(&mut sys);
    let self_pid = std::process::id();
    let mut trimmed = 0usize;

    // SAFETY: GetCurrentProcess returns a pseudo-handle; EmptyWorkingSet accepts it cleanly.
    if unsafe { EmptyWorkingSet(GetCurrentProcess()).is_ok() } {
        trimmed += 1;
    }

    for &pid in &all_pids {
        if pid == self_pid {
            continue;
        }
        // SAFETY: Opens child WebView2 process owned by this instance solely to trim its working set and closes the handle immediately.
        unsafe {
            if let Ok(handle) = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                if EmptyWorkingSet(handle).is_ok() {
                    trimmed += 1;
                }
                let _ = CloseHandle(handle);
            }
        }
    }

    json!({
        "ok": trimmed > 0,
        "trimmed": trimmed,
        "total": all_pids.len(),
        "scope": "app-tree",
        "pids": all_pids,
    })
}

#[cfg(not(windows))]
fn win32_trim_current_process() -> Value {
    json!({
        "ok": true,
        "unsupported": true,
        "trimmed": 0,
        "scope": "app",
    })
}

#[cfg(windows)]
fn win32_is_elevated() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    // SAFETY: Standard Win32 token elevation query on current process pseudo-handle.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
fn win32_is_elevated() -> bool {
    false
}

#[cfg(windows)]
fn win32_purge_system_memory(mask: u32) -> Value {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
    use windows::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{PCWSTR, s, w};

    type NtSetSystemInformationFn = unsafe extern "system" fn(i32, *mut c_void, u32) -> i32;

    fn enable_privilege(name: PCWSTR) -> bool {
        // SAFETY: Standard Win32 token privilege adjustment for current process.
        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
            .is_err()
            {
                return false;
            }
            let mut luid = LUID::default();
            let ok = if LookupPrivilegeValueW(PCWSTR::null(), name, &mut luid).is_ok() {
                let mut tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    ..Default::default()
                };
                tp.Privileges[0].Luid = luid;
                tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
                AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None).is_ok()
            } else {
                false
            };
            let _ = CloseHandle(token);
            ok
        }
    }

    // SAFETY: Dynamically resolves NtSetSystemInformation from ntdll.dll and passes valid stack integers.
    unsafe {
        let _ = enable_privilege(w!("SeProfileSingleProcessPrivilege"));
        let _ = enable_privilege(w!("SeIncreaseQuotaPrivilege"));

        let Ok(ntdll) = GetModuleHandleW(w!("ntdll.dll")) else {
            return json!({ "ok": false, "error": "NTDLL_UNAVAILABLE" });
        };
        let Some(proc_addr) = GetProcAddress(ntdll, s!("NtSetSystemInformation")) else {
            return json!({ "ok": false, "error": "NT_SET_SYSTEM_INFORMATION_UNAVAILABLE" });
        };
        let nt_set: NtSetSystemInformationFn = std::mem::transmute(proc_addr);
        const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 0x50;

        let mut cmds: Vec<(i32, &str)> = Vec::new();
        if (mask & MEMORY_MASK_WORKING_SET) != 0 {
            cmds.push((2, "emptyWorkingSets"));
        }
        if (mask & MEMORY_MASK_MODIFIED_LIST) != 0 {
            cmds.push((3, "flushModifiedList"));
        }
        if (mask & MEMORY_MASK_STANDBY_LIST) != 0 {
            cmds.push((4, "purgeStandbyList"));
        }
        if (mask & MEMORY_MASK_STANDBY_LOW) != 0 {
            cmds.push((5, "purgeStandbyLow"));
        }

        let mut executed = Vec::new();
        let mut last_status = 0i32;
        for (mut cmd, label) in cmds {
            let status = nt_set(
                SYSTEM_MEMORY_LIST_INFORMATION,
                (&mut cmd as *mut i32).cast(),
                4,
            );
            last_status = status;
            executed.push(json!({ "command": label, "status": status }));
        }

        let any_ok = executed
            .iter()
            .any(|e| e.get("status").and_then(Value::as_i64) == Some(0));
        let elevated = win32_is_elevated();
        json!({
            "ok": any_ok,
            "elevated": elevated,
            "lastStatus": last_status,
            "commands": executed,
            "message": if any_ok {
                "Đã dọn dẹp bộ nhớ hệ thống."
            } else {
                "Cần quyền Quản trị viên (Administrator) để xả Standby List hệ thống."
            }
        })
    }
}

#[cfg(not(windows))]
fn win32_purge_system_memory(_mask: u32) -> Value {
    json!({
        "ok": false,
        "unsupported": true,
        "message": "System memory purge is Windows-only.",
    })
}

#[tauri::command]
pub fn mineradio_memory_get_snapshot(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let snapshot = collect_memory_snapshot();
    let app_metrics = snapshot
        .get("process")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let auto = state
        .memory_auto
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let last_trim_at = state
        .last_app_memory_trim_at
        .lock()
        .map(|g| *g)
        .unwrap_or(0);
    let last_trim_reason = state
        .last_app_memory_trim_reason
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    json!({
        "ok": true,
        "snapshot": snapshot,
        "elevated": win32_is_elevated(),
        "systemPurgeAvailable": system_purge_available(),
        "systemPurgeEnabled": system_purge_enabled(),
        "appMetrics": app_metrics,
        "auto": auto,
        "lastTrimAt": last_trim_at,
        "lastTrimReason": last_trim_reason,
    })
}

#[tauri::command]
pub fn mineradio_memory_configure_auto(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let p = payload.unwrap_or_else(|| json!({}));
    let updated = {
        let mut guard = match state.memory_auto.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(v) = p.get("appTrimEnabled").and_then(Value::as_bool) {
            guard.app_trim_enabled = v;
        }
        if let Some(v) = p.get("backgroundTrimEnabled").and_then(Value::as_bool) {
            guard.background_trim_enabled = v;
        }
        if let Some(v) = p.get("enabled").and_then(Value::as_bool) {
            guard.enabled = v;
        }
        if let Some(v) = p.get("mask").and_then(Value::as_u64) {
            guard.mask = normalize_mask(Some(v as u32));
        }
        if let Some(v) = p.get("intervalMin").and_then(Value::as_u64) {
            guard.interval_min = (v as u32).clamp(5, 180);
        }
        if let Some(v) = p.get("thresholdPercent").and_then(Value::as_u64) {
            guard.threshold_percent = (v as u32).clamp(0, 100);
        }
        if let Some(v) = p.get("autoElevate").and_then(Value::as_bool) {
            guard.auto_elevate = v;
        }
        if guard.enabled
            && p.get("runNow").and_then(Value::as_bool) == Some(true)
            && !is_main_window_foreground_visible(&app)
        {
            guard.last_run_at = now_millis();
            guard.last_reason = "configure".to_string();
            if guard.app_trim_enabled {
                let _ = mineradio_app::state::trim_global_runtime_caches();
                let _ = win32_trim_current_process();
            }
        }
        guard.clone()
    };

    json!({
        "ok": true,
        "state": updated,
        "systemPurgeAvailable": system_purge_available(),
        "systemPurgeEnabled": system_purge_enabled(),
    })
}

#[tauri::command]
pub fn mineradio_memory_trim_app(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    if state
        .app_memory_trim_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return json!({ "ok": false, "skipped": true, "reason": "in-flight" });
    }
    let reason = payload
        .as_ref()
        .and_then(|p| p.get("reason"))
        .and_then(Value::as_str)
        .unwrap_or("manual")
        .to_string();
    let allow_fg = matches!(
        reason.as_str(),
        "manual" | "manual-force" | "startup-idle" | "ultra-lite-2d"
    );
    if is_main_window_foreground_visible(&app) && !allow_fg {
        state
            .app_memory_trim_in_flight
            .store(false, Ordering::SeqCst);
        return json!({ "ok": false, "skipped": true, "reason": "foreground-visible" });
    }

    let before = collect_memory_snapshot();
    let server_freed_bytes = mineradio_app::state::trim_global_runtime_caches();
    let trim = win32_trim_current_process();
    let after = collect_memory_snapshot();
    let before_rss = before
        .get("process")
        .and_then(|p| p.get("rssMB"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let after_rss = after
        .get("process")
        .and_then(|p| p.get("rssMB"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let freed_mb = before_rss.saturating_sub(after_rss);
    if let Ok(mut g) = state.last_app_memory_trim_at.lock() {
        *g = now_millis();
    }
    if let Ok(mut g) = state.last_app_memory_trim_reason.lock() {
        *g = reason.clone();
    }
    state
        .app_memory_trim_in_flight
        .store(false, Ordering::SeqCst);

    json!({
        "ok": true,
        "reason": reason,
        "freedMB": freed_mb,
        "serverFreedBytes": server_freed_bytes,
        "before": before,
        "trim": trim,
        "after": after,
    })
}

#[tauri::command]
pub fn mineradio_memory_purge_system(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let mask = normalize_mask(
        payload
            .as_ref()
            .and_then(|p| p.get("mask"))
            .and_then(Value::as_u64)
            .map(|v| v as u32),
    );
    if is_main_window_foreground_visible(&app) {
        return json!({
            "ok": true,
            "result": {
                "ok": false,
                "skipped": true,
                "reason": "foreground-visible",
                "message": "System memory purge is skipped while Mineradio is visible."
            },
            "snapshot": collect_memory_snapshot(),
            "elevated": win32_is_elevated(),
            "systemPurgeAvailable": system_purge_available(),
            "systemPurgeEnabled": system_purge_enabled(),
        });
    }

    let result = win32_purge_system_memory(mask);
    json!({
        "ok": true,
        "result": result,
        "snapshot": collect_memory_snapshot(),
        "elevated": win32_is_elevated(),
        "systemPurgeAvailable": system_purge_available(),
        "systemPurgeEnabled": system_purge_enabled(),
    })
}

fn spotify_oauth_result_html(ok: bool, message: &str) -> String {
    let escaped = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let title = if ok {
        "Đã hoàn tất ủy quyền"
    } else {
        "Ủy quyền thất bại"
    };
    format!(
        "<!doctype html><html lang=\"vi\"><meta charset=\"utf-8\">\
         <title>Đăng nhập Spotify</title>\
         <style>\
         html,body{{margin:0;height:100%;background:#101414;color:#f3fff6;font-family:\"Plus Jakarta Sans\",\"Inter\",\"Segoe UI\",sans-serif;}}\
         body{{display:grid;place-items:center;}}\
         main{{max-width:520px;padding:30px;text-align:center;}}\
         .brand{{font-size:12px;letter-spacing:.24em;color:#1ed760;font-weight:900;margin-bottom:14px;}}\
         h1{{font-size:26px;margin:0 0 12px;font-weight:850;}}\
         p{{margin:0 auto;color:rgba(243,255,246,.72);line-height:1.7;font-size:14px;}}\
         </style>\
         <main><div class=\"brand\">SPOTIFY</div><h1>{title}</h1><p>{escaped}</p></main></html>"
    )
}

fn parse_redirect_bind_addr(redirect_uri: &str) -> Result<(String, u16, String), &'static str> {
    let parsed = url::Url::parse(redirect_uri).map_err(|_| "SPOTIFY_REDIRECT_URI_INVALID")?;
    let host = parsed.host_str().unwrap_or("");
    if parsed.scheme() != "http" || (host != "127.0.0.1" && host != "::1" && host != "[::1]") {
        return Err("SPOTIFY_REDIRECT_URI_MUST_BE_HTTP_LOCALHOST");
    }
    let port = parsed.port().unwrap_or(80);
    let norm_path = parsed.path().trim_end_matches('/');
    let expected_path = if norm_path.is_empty() {
        "/".to_string()
    } else {
        norm_path.to_string()
    };
    Ok((host.to_string(), port, expected_path))
}

#[tauri::command]
pub async fn spotify_music_verify_setup(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let cfg = get_spotify_o_auth_config().unwrap_or_else(|_| json!({}));
    let configured = cfg.get("configured").and_then(Value::as_bool) == Some(true);
    let client_id_valid = cfg.get("clientIdValid").and_then(Value::as_bool) == Some(true);
    let redirect_uri = cfg
        .get("redirectUri")
        .and_then(Value::as_str)
        .unwrap_or("http://127.0.0.1:43879/callback")
        .to_string();

    if !configured {
        return Ok(json!({
            "ok": false,
            "provider": "spotify",
            "error": "SPOTIFY_OAUTH_NOT_CONFIGURED",
            "missing": cfg.get("missing").cloned().unwrap_or_else(|| json!([])),
            "redirectUri": redirect_uri,
            "message": if !client_id_valid {
                "Định dạng Client ID không hợp lệ, vui lòng sao chép lại."
            } else {
                "Vui lòng lưu Spotify Client ID trước."
            },
        }));
    }

    let Ok((host, port, _)) = parse_redirect_bind_addr(&redirect_uri) else {
        return Ok(json!({
            "ok": false,
            "provider": "spotify",
            "error": "SPOTIFY_REDIRECT_URI_INVALID",
            "redirectUri": redirect_uri,
            "callbackReady": false,
        }));
    };

    match tokio::net::TcpListener::bind((host.as_str(), port)).await {
        Ok(listener) => {
            drop(listener);
            Ok(json!({
                "ok": true,
                "provider": "spotify",
                "redirectUri": redirect_uri,
                "callbackReady": true,
                "message": "Cổng callback cục bộ khả dụng. Vui lòng xác nhận trong Spotify Dashboard đã lưu địa chỉ giống hệt.",
            }))
        }
        Err(e) => {
            let code = if e.kind() == std::io::ErrorKind::AddrInUse {
                "SPOTIFY_CALLBACK_PORT_BUSY"
            } else {
                "SPOTIFY_CALLBACK_SERVER_FAILED"
            };
            Ok(json!({
                "ok": false,
                "provider": "spotify",
                "error": code,
                "redirectUri": redirect_uri,
                "callbackReady": false,
                "message": if code == "SPOTIFY_CALLBACK_PORT_BUSY" {
                    "Cổng cục bộ 43879 đang bị chương trình khác chiếm dụng, vui lòng đóng chương trình đó rồi thử lại.".to_string()
                } else {
                    format!("Kiểm tra callback cục bộ thất bại: {e}")
                },
            }))
        }
    }
}

#[derive(Clone)]
struct SpotifyCallbackCtx {
    expected_state: String,
    code_verifier: String,
    redirect_uri: String,
    result_tx: Arc<AsyncMutex<Option<oneshot::Sender<Value>>>>,
}

#[tauri::command]
pub async fn spotify_music_open_login(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let cfg = get_spotify_o_auth_config().unwrap_or_else(|_| json!({}));
    let configured = cfg.get("configured").and_then(Value::as_bool) == Some(true);
    let redirect_uri = cfg
        .get("redirectUri")
        .and_then(Value::as_str)
        .unwrap_or("http://127.0.0.1:43879/callback")
        .to_string();

    if !configured {
        return Ok(json!({
            "ok": false,
            "provider": "spotify",
            "error": "SPOTIFY_OAUTH_NOT_CONFIGURED",
            "missing": cfg.get("missing").cloned().unwrap_or_else(|| json!([])),
            "redirectUri": redirect_uri,
            "message": format!("Đăng nhập Spotify cần cấu hình SPOTIFY_CLIENT_ID trước và đăng ký địa chỉ callback cục bộ trong Spotify Developer Dashboard: {redirect_uri}"),
        }));
    }

    let mut verifier_bytes = [0u8; 48];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let code_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));
    let mut state_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut state_bytes);
    let oauth_state = hex::encode(state_bytes);

    let auth_url_val = match build_spotify_o_auth_authorize_url(json!({
        "state": oauth_state,
        "codeChallenge": code_challenge,
        "redirectUri": redirect_uri,
        "scope": cfg.get("scope").and_then(Value::as_str).unwrap_or(""),
    })) {
        Ok(v) => v,
        Err(e) => {
            return Ok(json!({
                "ok": false,
                "provider": "spotify",
                "error": e,
                "redirectUri": redirect_uri,
            }));
        }
    };
    let auth_url = auth_url_val.as_str().unwrap_or("").to_string();

    let (host, port, expected_path) = match parse_redirect_bind_addr(&redirect_uri) {
        Ok(v) => v,
        Err(code) => {
            return Ok(json!({
                "ok": false,
                "provider": "spotify",
                "error": code,
                "redirectUri": redirect_uri,
            }));
        }
    };

    let listener = match tokio::net::TcpListener::bind((host.as_str(), port)).await {
        Ok(l) => l,
        Err(e) => {
            let code = if e.kind() == std::io::ErrorKind::AddrInUse {
                "SPOTIFY_CALLBACK_PORT_BUSY"
            } else {
                "SPOTIFY_CALLBACK_SERVER_FAILED"
            };
            return Ok(json!({
                "ok": false,
                "provider": "spotify",
                "error": code,
                "redirectUri": redirect_uri,
                "message": if code == "SPOTIFY_CALLBACK_PORT_BUSY" {
                    "Cổng callback cục bộ Spotify đang bị chiếm dụng, vui lòng đóng chương trình đang dùng cổng 43879 rồi thử lại.".to_string()
                } else {
                    format!("Khởi động cổng callback cục bộ Spotify thất bại: {e}")
                },
            }));
        }
    };

    let (result_tx, result_rx) = oneshot::channel::<Value>();
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let ctx = SpotifyCallbackCtx {
        expected_state: oauth_state,
        code_verifier,
        redirect_uri: redirect_uri.clone(),
        result_tx: Arc::new(AsyncMutex::new(Some(result_tx))),
    };

    let route_path = if expected_path == "/" {
        "/".to_string()
    } else {
        expected_path
    };
    let callback_router = Router::new()
        .route(&route_path, get(handle_spotify_callback))
        .with_state(ctx);

    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, callback_router)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    #[allow(deprecated)]
    if let Err(e) = app.shell().open(&auth_url, None) {
        let _ = shutdown_tx.send(());
        let _ = server_task.await;
        return Ok(json!({
            "ok": false,
            "provider": "spotify",
            "error": e.to_string(),
            "redirectUri": redirect_uri,
            "message": "Không thể mở trình duyệt hệ thống, vui lòng kiểm tra cài đặt trình duyệt mặc định.",
        }));
    }

    let final_result =
        match tokio::time::timeout(std::time::Duration::from_secs(180), result_rx).await {
            Ok(Ok(res)) => res,
            _ => json!({
                "ok": false,
                "provider": "spotify",
                "error": "SPOTIFY_OAUTH_TIMEOUT",
                "redirectUri": redirect_uri,
                "message": "Không nhận được callback từ Spotify trong vòng 3 phút.",
            }),
        };

    let _ = shutdown_tx.send(());
    let _ = server_task.await;
    Ok(final_result)
}

async fn handle_spotify_callback(
    AxumState(ctx): AxumState<SpotifyCallbackCtx>,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, Html<String>) {
    let returned_state = query.get("state").map(String::as_str).unwrap_or("");
    let result = if returned_state != ctx.expected_state {
        json!({
            "ok": false,
            "provider": "spotify",
            "error": "SPOTIFY_OAUTH_STATE_MISMATCH",
            "message": "Xác thực trạng thái ủy quyền Spotify thất bại, vui lòng đăng nhập lại.",
        })
    } else if let Some(oauth_err) = query.get("error").filter(|s| !s.is_empty()) {
        json!({
            "ok": false,
            "provider": "spotify",
            "error": oauth_err,
            "message": query
                .get("error_description")
                .map(String::as_str)
                .unwrap_or("Ủy quyền Spotify đã bị hủy hoặc thất bại."),
        })
    } else if let Some(code) = query.get("code").filter(|s| !s.is_empty()) {
        match exchange_spotify_o_auth_code(json!({
            "code": code,
            "codeVerifier": ctx.code_verifier,
            "redirectUri": ctx.redirect_uri,
        }))
        .await
        {
            Ok(mut info) => {
                if let Some(obj) = info.as_object_mut() {
                    obj.insert("ok".to_string(), Value::Bool(true));
                    obj.insert("provider".to_string(), Value::String("spotify".to_string()));
                    obj.insert("opened".to_string(), Value::Bool(true));
                    obj.insert(
                        "redirectUri".to_string(),
                        Value::String(ctx.redirect_uri.clone()),
                    );
                    obj.insert(
                        "message".to_string(),
                        Value::String("Đăng nhập Spotify thành công, trạng thái gói, danh sách phát và Liked Songs đã sẵn sàng đồng bộ.".to_string()),
                    );
                    info
                } else {
                    json!({
                        "ok": true,
                        "provider": "spotify",
                        "opened": true,
                        "redirectUri": ctx.redirect_uri,
                        "message": "Đăng nhập Spotify thành công.",
                    })
                }
            }
            Err(e) => json!({
                "ok": false,
                "provider": "spotify",
                "error": e,
                "message": "Đổi token Spotify thất bại.",
            }),
        }
    } else {
        json!({
            "ok": false,
            "provider": "spotify",
            "error": "SPOTIFY_OAUTH_CODE_MISSING",
            "message": "Callback Spotify không trả về mã code.",
        })
    };

    let ok = result.get("ok").and_then(Value::as_bool) == Some(true);
    let msg = result
        .get("message")
        .or_else(|| result.get("error"))
        .and_then(Value::as_str)
        .unwrap_or(if ok {
            "Bạn có thể quay lại Mineradio."
        } else {
            "Vui lòng quay lại Mineradio và thử lại."
        })
        .to_string();

    if let Some(tx) = ctx.result_tx.lock().await.take() {
        let _ = tx.send(result);
    }

    (
        if ok {
            StatusCode::OK
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        },
        Html(spotify_oauth_result_html(ok, &msg)),
    )
}

#[tauri::command]
pub fn spotify_music_clear_login(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let _ = clear_spotify_token();
    json!({ "ok": true, "provider": "spotify" })
}
