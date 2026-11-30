use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::sync::Notify;

use crate::desktop_lyrics::DesktopLyricsManager;
use crate::hotkeys_oauth::{HotkeyManager, MemoryAutoState};
use crate::local_music::LocalMusicLibrary;
use crate::playlists_cache::BuiltInPlaylistLibrary;
use crate::wallpaper::{FullDesktopRuntime, WallpaperEngineLibrary, WallpaperEngineRuntime};
use crate::window_manager::CloseBehavior;

pub const APP_NAME: &str = "Mineradio Global";
pub const WEBVIEW_PROFILE_DIR: &str = "webview-profile";
pub const CACHE_SETTINGS_FILE: &str = "cache-settings.json";
pub const CURRENT_FX_AUTOSAVE_FILE: &str = "current-fx-autosave.json";
pub const CURRENT_FX_AUTOSAVE_MAX_BYTES: usize = 12 * 1024 * 1024;
pub const LYRIC_CACHE_VERSION: u32 = 1;
pub const LYRIC_CACHE_ENTRY_MAX_BYTES: usize = 1024 * 1024;
pub const LYRIC_CACHE_MAX_BYTES: u64 = 96 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub user_data_dir: PathBuf,
    pub local_cache_dir: PathBuf,
    pub public_dir: PathBuf,
    pub root_dir: PathBuf,
    pub desktop_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve(app: &AppHandle) -> Result<Self, String> {
        let qa_hidden = std::env::var("MINERADIO_STARTUP_QA_HIDDEN").ok().as_deref() == Some("1");
        let qa_user_data = std::env::var("MINERADIO_STARTUP_QA_USER_DATA")
            .ok()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());

        let user_data_dir = if qa_hidden && let Some(dir) = qa_user_data.clone() {
            dir
        } else {
            resolve_stable_user_data_dir(app)?
        };
        std::fs::create_dir_all(&user_data_dir)
            .map_err(|e| format!("Failed to create userData dir: {e}"))?;

        let local_cache_dir = if qa_hidden && let Some(dir) = qa_user_data {
            dir.join("cache")
        } else {
            resolve_stable_local_cache_dir(app, &user_data_dir)
        };
        let _ = std::fs::create_dir_all(&local_cache_dir);

        let public_dir = resolve_public_dir(app)?;
        let root_dir = resolve_root_dir(&public_dir, &user_data_dir);
        let desktop_dir = app
            .path()
            .desktop_dir()
            .unwrap_or_else(|_| user_data_dir.clone());

        Ok(Self {
            user_data_dir,
            local_cache_dir,
            public_dir,
            root_dir,
            desktop_dir,
        })
    }
}

fn resolve_stable_local_cache_dir(app: &AppHandle, user_data_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local_dir) = app.path().local_data_dir() {
            return local_dir.join(APP_NAME).join("cache");
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(cache_dir) = app.path().app_cache_dir() {
            return cache_dir;
        }
    }
    mineradio_app::state::default_standalone_cache_dir(user_data_dir)
}

fn resolve_stable_user_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        if let Ok(data_dir) = app.path().data_dir() {
            return Ok(data_dir.join(APP_NAME));
        }
    }
    app.path()
        .app_data_dir()
        .map_err(|e| format!("Failed to resolve app_data_dir: {e}"))
}

/// Resolves `public/` from explicit env, Tauri `resource_dir`, dev workspace `../../public`, or exe-adjacent `public`.
pub fn resolve_public_dir(app: &AppHandle) -> Result<PathBuf, String> {
    if let Ok(env_dir) = std::env::var("MINERADIO_PUBLIC_DIR") {
        let p = PathBuf::from(env_dir.trim());
        if p.is_dir() && p.join("index.html").is_file() {
            return Ok(p);
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(res_dir) = app.path().resource_dir() {
        candidates.push(res_dir.join("public"));
        candidates.push(res_dir.join("_up_").join("_up_").join("public"));
    }
    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        candidates.push(exe_dir.join("public"));
        candidates.push(exe_dir.join("resources").join("public"));
    }
    let manifest_public = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("public");
    candidates.push(manifest_public);
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("public"));
    }

    for candidate in candidates {
        if candidate.is_dir() && candidate.join("index.html").is_file() {
            return Ok(std::fs::canonicalize(&candidate).unwrap_or(candidate));
        }
    }

    Err("Unable to locate Mineradio public/ assets directory".to_string())
}

fn resolve_root_dir(public_dir: &Path, fallback: &Path) -> PathBuf {
    if let Ok(explicit) = std::env::var("MINERADIO_ROOT_DIR")
        && !explicit.trim().is_empty()
    {
        let p = PathBuf::from(explicit.trim());
        if p.is_dir() {
            return p;
        }
    }
    if let Some(parent) = public_dir.parent()
        && parent.is_dir()
    {
        return parent.to_path_buf();
    }
    let manifest_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    if manifest_root.is_dir() {
        return std::fs::canonicalize(&manifest_root).unwrap_or(manifest_root);
    }
    fallback.to_path_buf()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheSettings {
    pub version: u32,
    pub root_path: String,
    pub lyrics_path: String,
    pub chromium_path: String,
    pub beatmaps_path: String,
    pub native_path: String,
}

pub fn default_cache_root_path(user_data_dir: &Path) -> PathBuf {
    mineradio_app::state::default_standalone_cache_dir(user_data_dir)
}

pub fn stable_webview_profile_dir(user_data_dir: &Path) -> PathBuf {
    user_data_dir.join(WEBVIEW_PROFILE_DIR)
}

pub fn normalize_cache_root_path(value: Option<&str>, user_data_dir: &Path) -> PathBuf {
    let fallback = default_cache_root_path(user_data_dir);
    let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback;
    };
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(p)
    } else {
        fallback
    }
}

pub fn normalize_cache_settings(raw_root: Option<&str>, user_data_dir: &Path) -> CacheSettings {
    let root = normalize_cache_root_path(raw_root, user_data_dir);
    let root_str = root.to_string_lossy().into_owned();
    CacheSettings {
        version: 1,
        root_path: root_str,
        lyrics_path: root.join("lyrics").to_string_lossy().into_owned(),
        chromium_path: root.join("chromium").to_string_lossy().into_owned(),
        beatmaps_path: root.join("beatmaps").to_string_lossy().into_owned(),
        native_path: root
            .join("native-helper-temp")
            .to_string_lossy()
            .into_owned(),
    }
}

pub fn read_cache_settings(user_data_dir: &Path) -> CacheSettings {
    let file = user_data_dir.join(CACHE_SETTINGS_FILE);
    if let Ok(raw) = std::fs::read_to_string(&file)
        && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
        && let Some(root) = parsed.get("rootPath").and_then(Value::as_str)
    {
        return normalize_cache_settings(Some(root), user_data_dir);
    }
    normalize_cache_settings(None, user_data_dir)
}

pub fn write_cache_settings(
    user_data_dir: &Path,
    root_path: &str,
) -> Result<CacheSettings, String> {
    let normalized = normalize_cache_settings(Some(root_path), user_data_dir);
    let file = user_data_dir.join(CACHE_SETTINGS_FILE);
    atomic_write_json(&file, &normalized)?;
    Ok(normalized)
}

fn probe_dir_writable(dir: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".mineradio-probe-{}", std::process::id()));
    std::fs::write(&probe, b"ok")?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

pub fn ensure_cache_directories(settings: &CacheSettings, user_data_dir: &Path) -> CacheSettings {
    let try_create = |s: &CacheSettings| -> Result<(), std::io::Error> {
        probe_dir_writable(Path::new(&s.root_path))?;
        std::fs::create_dir_all(&s.lyrics_path)?;
        std::fs::create_dir_all(Path::new(&s.chromium_path).join(APP_NAME))?;
        std::fs::create_dir_all(&s.beatmaps_path)?;
        std::fs::create_dir_all(&s.native_path)?;
        Ok(())
    };
    if try_create(settings).is_ok() {
        return settings.clone();
    }
    let fallback_root = user_data_dir.join("cache-fallback");
    let fallback = normalize_cache_settings(Some(&fallback_root.to_string_lossy()), user_data_dir);
    if try_create(&fallback).is_ok() {
        return fallback;
    }
    let temp_root = std::env::temp_dir().join("Mineradio Global").join("cache");
    let temp_fallback = normalize_cache_settings(Some(&temp_root.to_string_lossy()), user_data_dir);
    let _ = try_create(&temp_fallback);
    temp_fallback
}

pub fn read_current_fx_autosave_file(user_data_dir: &Path) -> Option<Value> {
    let file = user_data_dir.join(CURRENT_FX_AUTOSAVE_FILE);
    let meta = std::fs::metadata(&file).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() as usize > CURRENT_FX_AUTOSAVE_MAX_BYTES {
        return None;
    }
    let raw = std::fs::read_to_string(&file).ok()?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    if parsed.is_object() {
        Some(parsed)
    } else {
        None
    }
}

pub fn write_current_fx_autosave_file(user_data_dir: &Path, payload: &Value) -> Value {
    if !payload.is_object() {
        return json!({ "ok": false, "error": "INVALID_AUTOSAVE_PAYLOAD" });
    }
    let text = match serde_json::to_string(payload) {
        Ok(t) => t,
        Err(e) => return json!({ "ok": false, "error": format!("AUTOSAVE_SERIALIZE_FAILED: {e}") }),
    };
    if text.len() > CURRENT_FX_AUTOSAVE_MAX_BYTES {
        return json!({ "ok": false, "error": "AUTOSAVE_PAYLOAD_TOO_LARGE" });
    }
    let file = user_data_dir.join(CURRENT_FX_AUTOSAVE_FILE);
    if let Err(e) = atomic_write_bytes(&file, text.as_bytes()) {
        return json!({ "ok": false, "error": e });
    }
    json!({ "ok": true })
}

pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text =
        serde_json::to_string_pretty(value).map_err(|e| format!("JSON serialize failed: {e}"))?;
    atomic_write_bytes(path, text.as_bytes())
}

pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    let pid = std::process::id();
    let nonce = now_millis();
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("temp");
    let tmp = path.with_file_name(format!(".{file_name}.{pid}.{nonce}.tmp"));
    std::fs::write(&tmp, bytes)
        .map_err(|e| format!("Failed to write temp file {}: {e}", tmp.display()))?;
    if let Err(rename_err) = std::fs::rename(&tmp, path) {
        // Windows rename can fail if target exists across volumes or transient lock; copy+unlink fallback.
        if std::fs::copy(&tmp, path).is_ok() {
            let _ = std::fs::remove_file(&tmp);
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Failed to commit {}: {rename_err}", path.display()));
    }
    Ok(())
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn random_hex_token(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

#[derive(Debug, Clone)]
pub struct NativeDropEntry {
    pub name: String,
    pub size: u64,
    pub path: String,
    pub dropped_at_ms: u64,
}

pub struct DesktopState {
    pub paths: AppPaths,
    pub app_port: u16,
    pub desktop_port: AtomicU16,
    pub desktop_token: String,
    pub close_behavior: Mutex<CloseBehavior>,
    pub cache_settings: Mutex<CacheSettings>,
    pub active_beatmaps_path: String,
    pub active_native_path: String,
    pub active_chromium_path: PathBuf,
    pub local_library: Arc<LocalMusicLibrary>,
    pub playlist_library: Arc<BuiltInPlaylistLibrary>,
    pub wallpaper_library: Arc<WallpaperEngineLibrary>,
    pub wallpaper_runtime: Arc<WallpaperEngineRuntime>,
    pub full_desktop: Arc<FullDesktopRuntime>,
    pub desktop_lyrics: Arc<DesktopLyricsManager>,
    pub memory_auto: Mutex<MemoryAutoState>,
    pub app_memory_trim_in_flight: AtomicBool,
    pub last_app_memory_trim_at: Mutex<u64>,
    pub last_app_memory_trim_reason: Mutex<String>,
    pub hotkeys: Mutex<HotkeyManager>,
    pub recent_native_drops: Mutex<Vec<NativeDropEntry>>,
    pub gesture_camera_expires_at: Mutex<u64>,
    pub fx_flush_notify: Arc<Notify>,
    pub closing_in_flight: AtomicBool,
    pub quitting: AtomicBool,
    pub window_fullscreen_active: AtomicBool,
    pub html_fullscreen_active: AtomicBool,
    pub fullscreen_display_id: Mutex<Option<String>>,
    pub minimize_intent_until: Mutex<u64>,
    pub http_client: reqwest::Client,
}

impl DesktopState {
    pub fn new(
        paths: AppPaths,
        app_port: u16,
        desktop_port: u16,
        desktop_token: String,
        initial_cache: CacheSettings,
    ) -> Result<Self, String> {
        let local_library = Arc::new(LocalMusicLibrary::new(&paths.user_data_dir));
        let playlist_library = Arc::new(BuiltInPlaylistLibrary::new(&paths.user_data_dir));
        let wallpaper_library = Arc::new(WallpaperEngineLibrary::new(&paths.user_data_dir));
        let wallpaper_runtime = Arc::new(WallpaperEngineRuntime::new(&initial_cache.native_path));
        let full_desktop = Arc::new(FullDesktopRuntime::new());
        let desktop_lyrics = Arc::new(DesktopLyricsManager::new());

        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("Failed to build reqwest rustls client: {e}"))?;

        let active_chromium_path = stable_webview_profile_dir(&paths.user_data_dir);
        let _ = std::fs::create_dir_all(&active_chromium_path);

        Ok(Self {
            active_beatmaps_path: initial_cache.beatmaps_path.clone(),
            active_native_path: initial_cache.native_path.clone(),
            active_chromium_path,
            paths,
            app_port,
            desktop_port: AtomicU16::new(desktop_port),
            desktop_token,
            close_behavior: Mutex::new(CloseBehavior::Exit),
            cache_settings: Mutex::new(initial_cache),
            local_library,
            playlist_library,
            wallpaper_library,
            wallpaper_runtime,
            full_desktop,
            desktop_lyrics,
            memory_auto: Mutex::new(MemoryAutoState::default()),
            app_memory_trim_in_flight: AtomicBool::new(false),
            last_app_memory_trim_at: Mutex::new(0),
            last_app_memory_trim_reason: Mutex::new(String::new()),
            hotkeys: Mutex::new(HotkeyManager::new()),
            recent_native_drops: Mutex::new(Vec::new()),
            gesture_camera_expires_at: Mutex::new(0),
            fx_flush_notify: Arc::new(Notify::new()),
            closing_in_flight: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            window_fullscreen_active: AtomicBool::new(false),
            html_fullscreen_active: AtomicBool::new(false),
            fullscreen_display_id: Mutex::new(None),
            minimize_intent_until: Mutex::new(0),
            http_client,
        })
    }

    pub fn desktop_port(&self) -> u16 {
        self.desktop_port.load(Ordering::Relaxed)
    }

    pub fn set_desktop_port(&self, port: u16) {
        self.desktop_port.store(port, Ordering::Relaxed);
    }

    pub fn webview_data_dir(&self) -> PathBuf {
        self.active_chromium_path.clone()
    }

    pub fn app_origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.app_port)
    }

    pub fn is_local_app_url(&self, url: &url::Url) -> bool {
        if url.scheme() != "http" {
            return false;
        }
        let host = url.host_str().unwrap_or("");
        (host == "127.0.0.1" || host == "localhost") && url.port() == Some(self.app_port)
    }

    pub fn is_trusted_main_window(&self, window: &WebviewWindow) -> bool {
        if window.label() != "main" {
            return false;
        }
        window
            .url()
            .map(|u| self.is_local_app_url(&u))
            .unwrap_or(false)
    }

    pub fn is_trusted_overlay_or_main(&self, window: &WebviewWindow) -> bool {
        let label = window.label();
        if label != "main" && label != "desktop-lyrics" {
            return false;
        }
        window
            .url()
            .map(|u| self.is_local_app_url(&u))
            .unwrap_or(false)
    }

    pub fn record_native_drop(&self, paths: Vec<PathBuf>) {
        let now = now_millis();
        let mut guard = match self.recent_native_drops.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.retain(|e| now.saturating_sub(e.dropped_at_ms) < 10_000);
        for p in paths {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            guard.push(NativeDropEntry {
                name,
                size,
                path: p.to_string_lossy().into_owned(),
                dropped_at_ms: now,
            });
        }
        if guard.len() > 2000 {
            let drain = guard.len() - 2000;
            guard.drain(0..drain);
        }
    }

    pub fn resolve_recent_drop_paths(&self, items: &[(String, u64)]) -> HashMap<usize, String> {
        let now = now_millis();
        let guard = match self.recent_native_drops.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut out = HashMap::new();
        for (idx, (name, size)) in items.iter().enumerate() {
            if let Some(found) = guard.iter().rev().find(|e| {
                now.saturating_sub(e.dropped_at_ms) < 10_000
                    && e.name == *name
                    && (*size == 0 || e.size == *size)
            }) {
                out.insert(idx, found.path.clone());
            }
        }
        out
    }
}
