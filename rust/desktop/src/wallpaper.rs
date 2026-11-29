use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use axum::response::Response;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State, WebviewWindow};
#[cfg(windows)]
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_shell::ShellExt;
use tokio::sync::Mutex as AsyncMutex;

use crate::local_music::{serve_file_range_http, serve_file_range_scheme};
use crate::state::{DesktopState, atomic_write_bytes, now_millis, random_hex_token};

pub const WALLPAPER_ENGINE_SCHEME: &str = "mineradio-wallpaper";
pub const WALLPAPER_ENGINE_APP_ID: &str = "431960";
pub const CONFIG_FILE: &str = "wallpaper-engine-library.json";
pub const MAX_PROJECT_JSON_BYTES: usize = 1024 * 1024;
pub const CACHE_TTL_MS: u64 = 30_000;
pub const MAX_MANUAL_SCAN_DIRS: usize = 4000;
pub const MAX_SCENE_PROPERTIES: usize = 256;
pub const MAX_PROPERTY_OPTIONS: usize = 64;

static RE_AUDIO_HINT: OnceLock<Regex> = OnceLock::new();
static RE_AUDIO_KEY: OnceLock<Regex> = OnceLock::new();
static RE_AUDIO_STANDALONE: OnceLock<Regex> = OnceLock::new();
static RE_AUDIO_VISUAL: OnceLock<Regex> = OnceLock::new();
static RE_AUDIO_DB: OnceLock<Regex> = OnceLock::new();
static RE_AUDIO_OFF: OnceLock<Regex> = OnceLock::new();
static RE_MUTE_HINT: OnceLock<Regex> = OnceLock::new();
static RE_SAFE_PROP_KEY: OnceLock<Regex> = OnceLock::new();
static RE_WORKSHOP_ID: OnceLock<Regex> = OnceLock::new();
static RE_WORKSHOP_URL: OnceLock<Regex> = OnceLock::new();
static RE_VDF_PATH: OnceLock<Regex> = OnceLock::new();
static RE_VDF_DRIVE_PATH: OnceLock<Regex> = OnceLock::new();
static RE_PKGV: OnceLock<Regex> = OnceLock::new();

fn re_audio_hint() -> &'static Regex {
    RE_AUDIO_HINT.get_or_init(|| {
        Regex::new(r"(?i)(?:\bvolume\b|\bmute(?:d)?\b|\bsilent\b|\baudio\s*(?:volume|level|gain|enable|enabled|toggle)\b|\bmusic\s*(?:volume|level|gain|size|enable|enabled|toggle)\b|\bsound\s*(?:volume|level|gain|enable|enabled|toggle)\b|âm lượng|tắt tiếng|im lặng|音量|静音|无声|音乐(?:大小|音量|开关)|声音(?:大小|音量|开关)|音效(?:大小|音量|开关))").unwrap_or_else(|_| Regex::new("volume").expect("valid"))
    })
}

fn re_audio_key() -> &'static Regex {
    RE_AUDIO_KEY.get_or_init(|| {
        Regex::new(r"(?i)^(?:volume|dbvolume|musicvolume|music_volume|audiovolume|audio_volume|soundvolume|sound_volume|bgmvolume|bgm_volume|muteaudio|audiomute|mutemusic|musicmute|music|audio|sound|bgm)$").unwrap_or_else(|_| Regex::new("volume").expect("valid"))
    })
}

fn re_audio_standalone() -> &'static Regex {
    RE_AUDIO_STANDALONE.get_or_init(|| {
        Regex::new(r"(?i)^(?:(?:background\s*(?:audio|music|sound)|背景(?:音频|音乐|声音))|(?:audio|music|sound|bgm|音频|音乐|声音)(?:[\s,，、/_-]*(?:audio|music|sound|bgm|音频|音乐|声音|\d+))*)$").unwrap_or_else(|_| Regex::new("audio").expect("valid"))
    })
}

fn re_audio_visual() -> &'static Regex {
    RE_AUDIO_VISUAL.get_or_init(|| {
        Regex::new(r"(?i)(?:visuali[sz](?:er|ation)|\bbars?\b|\bring\b|\bpulse\b|\bthreshold\b|\bsensitiv(?:e|ity)\b|\bintensity\b|\bcolou?r\b|\bopacity\b|\btransparen(?:cy|t)\b|\bbounce\b|\bflicker\b|\balbum\b|\binformation\b|\bresponse\b|\breactive\b|\bfrequency\b|\bspectrum\b|\bwave\b|\bnote\b|可视|频谱|跳动|闪烁|响应|颜色|透明|专辑|封面|信息)").unwrap_or_else(|_| Regex::new("visualizer").expect("valid"))
    })
}

fn re_audio_db() -> &'static Regex {
    RE_AUDIO_DB.get_or_init(|| {
        Regex::new(r"(?i)(?:\bdb\b|decibel|分贝)")
            .unwrap_or_else(|_| Regex::new("db").expect("valid"))
    })
}

fn re_audio_off() -> &'static Regex {
    RE_AUDIO_OFF.get_or_init(|| {
        Regex::new(r"(?i)(?:\bnone\b|\boff\b|\bmute(?:d)?\b|\bsilent\b|\bdisable(?:d)?\b|tắt|tắt tiếng|im lặng|không nhạc|关闭|静音|无声|不要音乐|无音乐)").unwrap_or_else(|_| Regex::new("mute").expect("valid"))
    })
}

fn re_mute_hint() -> &'static Regex {
    RE_MUTE_HINT.get_or_init(|| {
        Regex::new(r"(?i)(?:\bmute(?:d)?\b|\bsilent\b|tắt tiếng|im lặng|静音|无声)")
            .unwrap_or_else(|_| Regex::new("mute").expect("valid"))
    })
}

fn re_safe_prop_key() -> &'static Regex {
    RE_SAFE_PROP_KEY.get_or_init(|| {
        Regex::new(r"^[a-zA-Z0-9_.-]{1,128}$")
            .unwrap_or_else(|_| Regex::new("^[a-z0-9]+$").expect("valid"))
    })
}

fn re_workshop_id() -> &'static Regex {
    RE_WORKSHOP_ID.get_or_init(|| Regex::new(r"^\d{5,32}$").expect("valid"))
}

fn re_workshop_url() -> &'static Regex {
    RE_WORKSHOP_URL
        .get_or_init(|| Regex::new(r"(?i)(?:[?&]id=|/filedetails/?)(\d{5,32})").expect("valid"))
}

fn re_vdf_path() -> &'static Regex {
    RE_VDF_PATH.get_or_init(|| Regex::new(r#"(?i)"path"\s+"([^"]+)""#).expect("valid"))
}

fn re_vdf_drive_path() -> &'static Regex {
    RE_VDF_DRIVE_PATH
        .get_or_init(|| Regex::new(r#"(?i)"\d+"\s+"([a-z]:\\{1,2}[^"]+)""#).expect("valid"))
}

fn re_pkgv() -> &'static Regex {
    RE_PKGV.get_or_init(|| Regex::new(r"^PKGV\d{4}$").expect("valid"))
}

fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    let trimmed = s.trim_end_matches(['\\', '/']);
    #[cfg(windows)]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

pub fn opaque_id(p: &Path) -> String {
    let digest = Sha256::digest(path_key(p).as_bytes());
    hex::encode(digest).chars().take(24).collect()
}

fn sanitize_text(raw: Option<&str>, fallback: &str) -> String {
    let cleaned: String = raw
        .unwrap_or("")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

fn sanitize_property_label(raw: Option<&str>, fallback: &str) -> String {
    let input = raw.unwrap_or("");
    let mut stripped = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        if ch == '<' {
            in_tag = true;
            stripped.push(' ');
        } else if ch == '>' && in_tag {
            in_tag = false;
        } else if !in_tag {
            stripped.push(ch);
        }
    }
    let cleaned = stripped.replace("&nbsp;", " ").replace("&#160;", " ");
    sanitize_text(Some(&cleaned), fallback)
}

fn image_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn video_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "mp4" | "m4v" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        _ => None,
    }
}

fn safe_media_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    image_mime_for_ext(ext).or_else(|| video_mime_for_ext(ext))
}

fn is_scene_package_ext(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "pkg" | "pak")
}

pub fn validate_scene_package_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if !is_scene_package_ext(ext) {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read;
    let mut header = [0u8; 12];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    let sig_start = String::from_utf8_lossy(&header[0..8]);
    let sig_after = String::from_utf8_lossy(&header[4..12]);
    re_pkgv().is_match(&sig_start) || re_pkgv().is_match(&sig_after)
}

#[derive(Debug, Clone)]
pub struct ScenePropertyAnalysis {
    pub properties: Vec<Value>,
    pub mute_properties: Map<String, Value>,
    pub property_count: usize,
    pub audio_property_count: usize,
    pub muted_audio_property_count: usize,
}

pub fn analyze_scene_properties(project: &Value) -> ScenePropertyAnalysis {
    let mut mute_props = Map::new();
    mute_props.insert("volume".to_string(), json!(0));
    let mut descriptors = Vec::new();
    let Some(props_obj) = project
        .get("general")
        .and_then(|g| g.get("properties"))
        .and_then(Value::as_object)
    else {
        return ScenePropertyAnalysis {
            properties: descriptors,
            mute_properties: mute_props,
            property_count: 0,
            audio_property_count: 0,
            muted_audio_property_count: 0,
        };
    };

    let mut audio_count = 0usize;
    let mut muted_count = 0usize;
    let mute_keys = ["muteaudio", "audiomute", "mutemusic", "musicmute"];
    let db_keys = ["dbvolume"];
    let enable_keys = [
        "audioenable",
        "audioenabled",
        "musicenable",
        "musicenabled",
        "soundenable",
        "soundenabled",
        "bgmenable",
        "bgmenabled",
    ];

    for (raw_key, raw_prop) in props_obj {
        if descriptors.len() >= MAX_SCENE_PROPERTIES {
            break;
        }
        let key = raw_key.trim();
        let Some(prop) = raw_prop.as_object() else {
            continue;
        };
        if !re_safe_prop_key().is_match(key)
            || matches!(
                key.to_ascii_lowercase().as_str(),
                "__proto__" | "prototype" | "constructor"
            )
        {
            continue;
        }
        let ptype = prop
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let label = sanitize_property_label(prop.get("text").and_then(Value::as_str), key);
        let hint = format!("{key} {label}");
        let norm_key: String = key
            .chars()
            .filter(|c| !matches!(c, '_' | '.' | '-'))
            .collect::<String>()
            .to_ascii_lowercase();
        let exact_audio_key = re_audio_key().is_match(key);
        let explicit_audio = re_audio_hint().is_match(&hint)
            || mute_keys.contains(&norm_key.as_str())
            || db_keys.contains(&norm_key.as_str())
            || enable_keys.contains(&norm_key.as_str());
        let visual_only = re_audio_visual().is_match(&hint) && !explicit_audio;
        let is_audio = !visual_only
            && (exact_audio_key || explicit_audio || re_audio_standalone().is_match(&label));

        let mut options: Vec<(String, Value)> = Vec::new();
        if let Some(arr) = prop.get("options").and_then(Value::as_array) {
            for (idx, opt) in arr.iter().take(MAX_PROPERTY_OPTIONS).enumerate() {
                let opt_obj = opt.as_object();
                let opt_label = sanitize_property_label(
                    opt_obj.and_then(|o| o.get("label")).and_then(Value::as_str),
                    &format!("Tùy chọn {}", idx + 1),
                );
                let val = opt_obj
                    .and_then(|o| o.get("value"))
                    .cloned()
                    .unwrap_or(Value::Null);
                if !val.is_null() {
                    options.push((opt_label, val));
                }
            }
        }

        let clean_type: String = ptype
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            .take(32)
            .collect();
        let mut desc = Map::new();
        desc.insert("key".to_string(), Value::String(key.to_string()));
        desc.insert("label".to_string(), Value::String(label.clone()));
        desc.insert(
            "type".to_string(),
            Value::String(if clean_type.is_empty() {
                "unknown".to_string()
            } else {
                clean_type
            }),
        );
        desc.insert(
            "value".to_string(),
            prop.get("value").cloned().unwrap_or(Value::Null),
        );
        desc.insert("audio".to_string(), Value::Bool(is_audio));
        desc.insert("autoMuted".to_string(), Value::Bool(false));

        let min_v = prop
            .get("min")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite());
        let max_v = prop
            .get("max")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite());
        let step_v = prop
            .get("step")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n > 0.0);
        if let Some(m) = min_v {
            desc.insert("min".to_string(), json!(m));
        }
        if let Some(m) = max_v {
            desc.insert("max".to_string(), json!(m));
        }
        if let Some(s) = step_v {
            desc.insert("step".to_string(), json!(s));
        }
        if !options.is_empty() {
            let opts_json: Vec<Value> = options
                .iter()
                .map(|(l, v)| json!({ "label": l, "value": v }))
                .collect();
            desc.insert("options".to_string(), Value::Array(opts_json));
        }

        if is_audio {
            audio_count += 1;
            let mut mute_val: Option<Value> = None;
            if ptype == "bool" || prop.get("value").is_some_and(Value::is_boolean) {
                let is_mute_bool =
                    mute_keys.contains(&norm_key.as_str()) || re_mute_hint().is_match(&hint);
                mute_val = Some(Value::Bool(is_mute_bool));
            } else if ptype == "slider" || prop.get("value").is_some_and(Value::is_number) {
                if db_keys.contains(&norm_key.as_str())
                    || re_audio_db().is_match(&hint)
                    || (min_v.is_some_and(|m| m < 0.0) && max_v.is_some_and(|m| m <= 0.0))
                {
                    mute_val = Some(json!(min_v.unwrap_or(-60.0)));
                } else if min_v.is_none_or(|m| m <= 0.0) && max_v.is_none_or(|m| m >= 0.0) {
                    mute_val = Some(json!(0));
                } else if let Some(m) = min_v {
                    mute_val = Some(json!(m));
                }
            } else if ptype == "combo" && !options.is_empty() {
                let off_opt = options
                    .iter()
                    .find(|(l, _)| re_audio_off().is_match(l))
                    .or_else(|| {
                        if exact_audio_key {
                            options
                                .iter()
                                .find(|(_, v)| v.as_str() == Some("0") || v.as_i64() == Some(0))
                        } else {
                            None
                        }
                    });
                if let Some((_, v)) = off_opt {
                    mute_val = Some(v.clone());
                }
            }
            if let Some(mv) = mute_val {
                mute_props.insert(key.to_string(), mv.clone());
                desc.insert("autoMuted".to_string(), Value::Bool(true));
                desc.insert("muteValue".to_string(), mv);
                muted_count += 1;
            }
        }

        descriptors.push(Value::Object(desc));
    }

    let total_count = descriptors.len();
    ScenePropertyAnalysis {
        properties: descriptors,
        mute_properties: mute_props,
        property_count: total_count,
        audio_property_count: audio_count,
        muted_audio_property_count: muted_count,
    }
}

fn derive_workshop_id(project: &Value, project_root: &Path, source_kind: &str) -> String {
    for field in [
        "workshopid",
        "workshopId",
        "publishedfileid",
        "publishedFileId",
    ] {
        if let Some(val) = project.get(field) {
            let s = match val {
                Value::String(st) => st.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            if re_workshop_id().is_match(&s) {
                return s;
            }
        }
    }
    for field in ["workshopurl", "workshopUrl", "url"] {
        if let Some(s) = project.get(field).and_then(Value::as_str)
            && let Some(caps) = re_workshop_url().captures(s)
            && let Some(m) = caps.get(1)
        {
            return m.as_str().to_string();
        }
    }
    if source_kind == "workshop"
        && let Some(dir_name) = project_root.file_name().and_then(|n| n.to_str())
        && re_workshop_id().is_match(dir_name)
    {
        return dir_name.to_string();
    }
    String::new()
}

fn resolve_project_file(
    project_root: &Path,
    rel: &str,
    predicate: fn(&Path) -> bool,
) -> Option<PathBuf> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains(':') {
        return None;
    }
    let rel_path = Path::new(trimmed);
    if rel_path.is_absolute() {
        return None;
    }
    let candidate = project_root.join(rel_path);
    let Ok(real_root) = std::fs::canonicalize(project_root) else {
        return None;
    };
    let Ok(real_target) = std::fs::canonicalize(&candidate) else {
        return None;
    };
    if !real_target.starts_with(&real_root) || !real_target.is_file() {
        return None;
    }
    if predicate(&real_target) {
        Some(real_target)
    } else {
        None
    }
}

fn is_allowed_media_file(p: &Path) -> bool {
    safe_media_mime(p).is_some()
}

fn is_allowed_preview_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .and_then(image_mime_for_ext)
        .is_some()
}

fn is_allowed_scene_pkg(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_scene_package_ext)
}

fn read_steam_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![steam_root.to_path_buf()];
    let mut seen: HashSet<String> = HashSet::from([path_key(steam_root)]);
    for rel in [
        Path::new("steamapps").join("libraryfolders.vdf"),
        Path::new("config").join("libraryfolders.vdf"),
    ] {
        let file = steam_root.join(rel);
        let Ok(raw) = std::fs::read_to_string(&file) else {
            continue;
        };
        let text = raw.trim_start_matches('\u{feff}');
        for caps in re_vdf_path().captures_iter(text) {
            if let Some(m) = caps.get(1) {
                let normalized = PathBuf::from(m.as_str().replace("\\\\", "\\"));
                if normalized.is_dir() && seen.insert(path_key(&normalized)) {
                    roots.push(normalized);
                }
            }
        }
        for caps in re_vdf_drive_path().captures_iter(text) {
            if let Some(m) = caps.get(1) {
                let normalized = PathBuf::from(m.as_str().replace("\\\\", "\\"));
                if normalized.is_dir() && seen.insert(path_key(&normalized)) {
                    roots.push(normalized);
                }
            }
        }
    }
    roots
}

pub fn discover_steam_libraries() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        candidates.extend(crate::win32_wallpaper::query_steam_registry_roots());
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Ok(val) = std::env::var(env_key) {
                candidates.push(Path::new(&val).join("Steam"));
            }
        }
        for literal in [
            r"C:\Program Files (x86)\Steam",
            r"C:\Program Files\Steam",
            r"D:\Steam",
            r"D:\SteamLibrary",
            r"E:\Steam",
            r"E:\SteamLibrary",
            r"F:\Steam",
            r"F:\SteamLibrary",
        ] {
            candidates.push(PathBuf::from(literal));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let h = Path::new(&home);
            candidates.push(h.join(".local/share/Steam"));
            candidates.push(h.join(".steam/steam"));
            candidates.push(h.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(Path::new(&home).join("Library/Application Support/Steam"));
        }
    }

    let mut libraries = Vec::new();
    let mut seen = HashSet::new();
    for cand in candidates {
        if !cand.is_dir() {
            continue;
        }
        for lib in read_steam_library_folders(&cand) {
            if lib.is_dir() && seen.insert(path_key(&lib)) {
                libraries.push(lib);
            }
        }
    }
    libraries
}

fn known_wallpaper_containers(root: &Path) -> [PathBuf; 2] {
    [
        root.join("steamapps")
            .join("workshop")
            .join("content")
            .join(WALLPAPER_ENGINE_APP_ID),
        root.join("steamapps")
            .join("common")
            .join("wallpaper_engine")
            .join("projects")
            .join("myprojects"),
    ]
}

fn direct_project_directories(container: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(container) else {
        return out;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if p.is_dir() && p.join("project.json").is_file() {
            out.push(p);
        }
    }
    out
}

fn manual_project_directories(root: &Path) -> Vec<PathBuf> {
    if !root.is_dir() {
        return Vec::new();
    }
    if root.join("project.json").is_file() {
        return vec![root.to_path_buf()];
    }
    let mut known = Vec::new();
    for container in known_wallpaper_containers(root) {
        if container.is_dir() {
            known.extend(direct_project_directories(&container));
        }
    }
    if !known.is_empty() {
        return known;
    }

    let mut out = Vec::new();
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0usize)]);
    let mut visited = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if visited >= MAX_MANUAL_SCAN_DIRS {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for ent in entries.flatten() {
            visited += 1;
            let p = ent.path();
            if !p.is_dir() {
                continue;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.')
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    "node_modules" | "cache" | "temp" | "tmp"
                )
            {
                continue;
            }
            if p.join("project.json").is_file() {
                out.push(p);
            } else if depth < 2 {
                queue.push_back((p, depth + 1));
            }
            if visited >= MAX_MANUAL_SCAN_DIRS {
                break;
            }
        }
    }
    out
}

fn read_project_manifest(project_root: &Path) -> Option<(Value, u64, PathBuf)> {
    let file = project_root.join("project.json");
    let meta = std::fs::metadata(&file).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() as usize > MAX_PROJECT_JSON_BYTES {
        return None;
    }
    let real_root = std::fs::canonicalize(project_root).ok()?;
    let real_file = std::fs::canonicalize(&file).ok()?;
    if !real_file.starts_with(&real_root) {
        return None;
    }
    let raw = std::fs::read_to_string(&real_file).ok()?;
    let parsed: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if !parsed.is_object() {
        return None;
    }
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Some((parsed, mtime_ms, real_file))
}

#[derive(Debug, Clone)]
pub struct WallpaperProjectRecord {
    pub id: String,
    pub project_root: PathBuf,
    pub project_file: PathBuf,
    pub media: Option<PathBuf>,
    pub preview: Option<PathBuf>,
    pub scene_package: Option<PathBuf>,
    pub workshop_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WallpaperLibraryConfigDisk {
    version: u32,
    manual_roots: Vec<String>,
    manual_project_files: Vec<String>,
}

pub struct WallpaperEngineLibrary {
    pub config_path: PathBuf,
    pub auto_discover: bool,
    manual_roots: Mutex<Vec<PathBuf>>,
    manual_project_files: Mutex<Vec<PathBuf>>,
    index: Mutex<HashMap<String, WallpaperProjectRecord>>,
    media_token: String,
    snapshot: Mutex<Option<Value>>,
    scan_lock: AsyncMutex<()>,
}

impl WallpaperEngineLibrary {
    pub fn new(user_data_dir: &Path) -> Self {
        Self::with_options(user_data_dir, true)
    }

    pub fn with_options(user_data_dir: &Path, auto_discover: bool) -> Self {
        let config_path = user_data_dir.join(CONFIG_FILE);
        let (manual_roots, manual_project_files) = Self::read_config(&config_path);
        Self {
            config_path,
            auto_discover,
            manual_roots: Mutex::new(manual_roots),
            manual_project_files: Mutex::new(manual_project_files),
            index: Mutex::new(HashMap::new()),
            media_token: random_hex_token(24),
            snapshot: Mutex::new(None),
            scan_lock: AsyncMutex::new(()),
        }
    }

    fn read_config(config_path: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let Ok(raw) = std::fs::read_to_string(config_path) else {
            return (Vec::new(), Vec::new());
        };
        let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
            return (Vec::new(), Vec::new());
        };
        let mut roots = Vec::new();
        let mut seen_r = HashSet::new();
        if let Some(arr) = parsed.get("manualRoots").and_then(Value::as_array) {
            for item in arr.iter().take(32) {
                if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let p = PathBuf::from(s);
                    if seen_r.insert(path_key(&p)) {
                        roots.push(p);
                    }
                }
            }
        }
        let mut files = Vec::new();
        let mut seen_f = HashSet::new();
        if let Some(arr) = parsed.get("manualProjectFiles").and_then(Value::as_array) {
            for item in arr.iter().take(64) {
                if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let p = PathBuf::from(s);
                    if seen_f.insert(path_key(&p)) {
                        files.push(p);
                    }
                }
            }
        }
        (roots, files)
    }

    fn save_config(&self) -> Result<(), String> {
        let roots = self
            .manual_roots
            .lock()
            .map(|g| {
                g.iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let files = self
            .manual_project_files
            .lock()
            .map(|g| {
                g.iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let disk = WallpaperLibraryConfigDisk {
            version: 2,
            manual_roots: roots,
            manual_project_files: files,
        };
        let bytes = serde_json::to_vec_pretty(&disk)
            .map_err(|e| format!("Failed to serialize wallpaper config: {e}"))?;
        atomic_write_bytes(&self.config_path, &bytes)
    }

    pub fn manual_root_summary(&self) -> Vec<Value> {
        let guard = match self.manual_roots.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard
            .iter()
            .map(|root| {
                let name = root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Thư mục đã nhập");
                json!({
                    "id": opaque_id(root),
                    "name": name,
                })
            })
            .collect()
    }

    pub async fn add_manual_root(&self, root: &Path) -> Result<Value, String> {
        if !root.is_dir() {
            return Err("Vui lòng chọn thư mục dự án Wallpaper Engine hợp lệ".to_string());
        }
        let found = manual_project_directories(root);
        if found.is_empty() {
            return Err("Không tìm thấy tệp project.json trong thư mục đã chọn".to_string());
        }
        {
            let mut guard = match self.manual_roots.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let key = path_key(root);
            if !guard.iter().any(|r| path_key(r) == key) {
                guard.push(root.to_path_buf());
                if guard.len() > 32 {
                    let excess = guard.len() - 32;
                    guard.drain(0..excess);
                }
            }
        }
        self.save_config()?;
        Ok(self.list(true).await)
    }

    pub async fn add_manual_project_file(&self, file: &Path) -> Result<Value, String> {
        if !file.is_file() {
            return Err("Vui lòng chọn tệp dự án Wallpaper Engine hợp lệ".to_string());
        }
        if file
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("project.json"))
        {
            let parent = file
                .parent()
                .ok_or_else(|| "Vui lòng chọn tệp dự án Wallpaper Engine hợp lệ".to_string())?;
            return self.add_manual_root(parent).await;
        }
        if !is_allowed_scene_pkg(file) {
            return Err(
                "Vui lòng chọn tệp project.json hoặc gói cảnh Wallpaper Engine (.pkg/.pak)"
                    .to_string(),
            );
        }
        if !validate_scene_package_file(file) {
            return Err("Tệp đã chọn không phải gói cảnh Wallpaper Engine PKGV hợp lệ; tệp .pak của game thông thường hoặc Chromium không thể chạy".to_string());
        }
        let project_root = file.parent().ok_or_else(|| {
            "Thư mục chứa gói cảnh thiếu tệp Scene project.json hợp lệ".to_string()
        })?;
        let Some((manifest, _, _)) = read_project_manifest(project_root) else {
            return Err("Thư mục chứa gói cảnh thiếu tệp Scene project.json hợp lệ".to_string());
        };
        if !manifest
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("scene")
        {
            return Err("Thư mục chứa gói cảnh thiếu tệp Scene project.json hợp lệ".to_string());
        }
        {
            let mut roots = match self.manual_roots.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let rk = path_key(project_root);
            if !roots.iter().any(|r| path_key(r) == rk) {
                roots.push(project_root.to_path_buf());
                if roots.len() > 32 {
                    let excess = roots.len() - 32;
                    roots.drain(0..excess);
                }
            }
        }
        {
            let mut files = match self.manual_project_files.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let fk = path_key(file);
            if !files.iter().any(|f| path_key(f) == fk) {
                files.push(file.to_path_buf());
                if files.len() > 64 {
                    let excess = files.len() - 64;
                    files.drain(0..excess);
                }
            }
        }
        self.save_config()?;
        Ok(self.list(true).await)
    }

    pub async fn remove_manual_root(&self, root_id: &str) -> Result<Value, String> {
        let target_id = root_id.trim().to_string();
        let removed_roots: Vec<PathBuf> = {
            let mut roots = match self.manual_roots.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let removed: Vec<PathBuf> = roots
                .iter()
                .filter(|r| opaque_id(r) == target_id)
                .cloned()
                .collect();
            roots.retain(|r| opaque_id(r) != target_id);
            removed
        };
        if !removed_roots.is_empty() {
            let mut files = match self.manual_project_files.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            files.retain(|f| !removed_roots.iter().any(|r| f.starts_with(r)));
            drop(files);
            self.save_config()?;
        }
        Ok(self.list(true).await)
    }

    pub async fn list(&self, force: bool) -> Value {
        if !force
            && let Ok(guard) = self.snapshot.lock()
            && let Some(snap) = guard.as_ref()
            && let Some(ts) = snap.get("scannedAt").and_then(Value::as_u64)
            && now_millis().saturating_sub(ts) < CACHE_TTL_MS
        {
            return snap.clone();
        }
        let _guard = self.scan_lock.lock().await;
        if !force
            && let Ok(guard) = self.snapshot.lock()
            && let Some(snap) = guard.as_ref()
            && let Some(ts) = snap.get("scannedAt").and_then(Value::as_u64)
            && now_millis().saturating_sub(ts) < CACHE_TTL_MS
        {
            return snap.clone();
        }

        let auto_discover = self.auto_discover;
        let manual_roots = self
            .manual_roots
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let manual_files = self
            .manual_project_files
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let media_token = self.media_token.clone();
        let root_summaries = self.manual_root_summary();

        let (snapshot, next_index) = tokio::task::spawn_blocking(move || {
            perform_scan_blocking(
                auto_discover,
                &manual_roots,
                &manual_files,
                &media_token,
                root_summaries,
            )
        })
        .await
        .unwrap_or_else(|_| {
            (
                json!({ "ok": false, "projects": [], "count": 0, "error": "WALLPAPER_ENGINE_SCAN_FAILED" }),
                HashMap::new(),
            )
        });

        if let Ok(mut idx) = self.index.lock() {
            *idx = next_index;
        }
        if let Ok(mut snap) = self.snapshot.lock() {
            *snap = Some(snapshot.clone());
        }
        snapshot
    }

    pub async fn get_project_details(&self, id: &str) -> Result<Value, String> {
        let norm_id = id.trim().to_ascii_lowercase();
        if norm_id.len() != 24 || !norm_id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("WALLPAPER_PROJECT_ID_INVALID".to_string());
        }
        let has_snap = self.snapshot.lock().ok().is_some_and(|g| g.is_some());
        if !has_snap {
            let _ = self.list(false).await;
        }
        let record = self
            .index
            .lock()
            .ok()
            .and_then(|g| g.get(&norm_id).cloned())
            .ok_or_else(|| "WALLPAPER_PROJECT_NOT_FOUND".to_string())?;
        let (project, _, _) = read_project_manifest(&record.project_root)
            .ok_or_else(|| "WALLPAPER_PROJECT_MANIFEST_INVALID".to_string())?;
        let analysis = analyze_scene_properties(&project);
        let workshop_id = if record.workshop_id.is_empty() {
            derive_workshop_id(&project, &record.project_root, "")
        } else {
            record.workshop_id
        };
        let fallback_title = record
            .project_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Wallpaper Engine");
        let ptype: String = project
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            .take(32)
            .collect();

        Ok(json!({
            "ok": true,
            "id": norm_id,
            "title": sanitize_text(project.get("title").and_then(Value::as_str), fallback_title),
            "projectType": if ptype.is_empty() { "unknown".to_string() } else { ptype },
            "workshopId": workshop_id,
            "propertyCount": analysis.property_count,
            "audioPropertyCount": analysis.audio_property_count,
            "mutedAudioPropertyCount": analysis.muted_audio_property_count,
            "properties": analysis.properties,
        }))
    }

    pub fn get_record(&self, id: &str) -> Option<WallpaperProjectRecord> {
        let norm = id.trim().to_ascii_lowercase();
        if norm.len() != 24 || !norm.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        self.index.lock().ok()?.get(&norm).cloned()
    }

    fn resolve_media_target(&self, kind: &str, id: &str, token: &str) -> Option<(PathBuf, String)> {
        if token != self.media_token {
            return None;
        }
        let rec = self.get_record(id.trim_start_matches('/'))?;
        let path = match kind {
            "media" => rec.media?,
            "preview" => rec.preview?,
            _ => return None,
        };
        let real_root = std::fs::canonicalize(&rec.project_root).ok()?;
        let real_target = std::fs::canonicalize(&path).ok()?;
        if !real_target.starts_with(&real_root) || !real_target.is_file() {
            return None;
        }
        let mime = safe_media_mime(&real_target)?.to_string();
        Some((real_target, mime))
    }

    pub async fn serve_http_media(
        &self,
        kind: &str,
        id: &str,
        token: &str,
        is_head: bool,
        range_header: Option<&str>,
    ) -> Response {
        if self.snapshot.lock().ok().is_none_or(|g| g.is_none()) {
            let _ = self.list(false).await;
        }
        let Some((path, mime)) = self.resolve_media_target(kind, id, token) else {
            let mut resp = Response::new(axum::body::Body::from("Not found"));
            *resp.status_mut() = axum::http::StatusCode::NOT_FOUND;
            return resp;
        };
        serve_file_range_http(&path, &mime, is_head, range_header).await
    }

    pub async fn serve_custom_scheme(
        &self,
        uri_str: &str,
        method: &str,
        range_header: Option<&str>,
    ) -> tauri::http::Response<Vec<u8>> {
        let upper = method.to_ascii_uppercase();
        if upper == "OPTIONS" {
            return tauri::http::Response::builder()
                .status(204)
                .header("Access-Control-Allow-Origin", "*")
                .header("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS")
                .header("Access-Control-Allow-Headers", "Range")
                .header("Cross-Origin-Resource-Policy", "cross-origin")
                .body(Vec::new())
                .unwrap_or_default();
        }
        if upper != "GET" && upper != "HEAD" {
            return tauri::http::Response::builder()
                .status(405)
                .header("Allow", "GET, HEAD")
                .header("X-Content-Type-Options", "nosniff")
                .body(b"Method not allowed".to_vec())
                .unwrap_or_default();
        }
        if self.snapshot.lock().ok().is_none_or(|g| g.is_none()) {
            let _ = self.list(false).await;
        }
        let Ok(parsed) = url::Url::parse(uri_str) else {
            return tauri::http::Response::builder()
                .status(404)
                .body(b"Not found".to_vec())
                .unwrap_or_default();
        };
        let kind = parsed.host_str().unwrap_or("");
        let id = percent_encoding::percent_decode_str(parsed.path().trim_start_matches('/'))
            .decode_utf8_lossy()
            .into_owned();
        let token = parsed
            .query_pairs()
            .find(|(k, _)| k == "token")
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default();
        let Some((path, mime)) = self.resolve_media_target(kind, &id, &token) else {
            return tauri::http::Response::builder()
                .status(404)
                .header("X-Content-Type-Options", "nosniff")
                .body(b"Not found".to_vec())
                .unwrap_or_default();
        };
        serve_file_range_scheme(&path, &mime, upper == "HEAD", range_header).await
    }
}

struct ScanSource {
    root: PathBuf,
    kind: &'static str,
    label: &'static str,
    direct: bool,
}

fn perform_scan_blocking(
    auto_discover: bool,
    manual_roots: &[PathBuf],
    manual_files: &[PathBuf],
    media_token: &str,
    manual_root_summary: Vec<Value>,
) -> (Value, HashMap<String, WallpaperProjectRecord>) {
    let started_at = now_millis();
    let mut sources = Vec::new();
    let mut seen_sources = HashSet::new();

    if auto_discover {
        for lib in discover_steam_libraries() {
            for container in known_wallpaper_containers(&lib) {
                if !container.is_dir() {
                    continue;
                }
                let key = path_key(&container);
                if !seen_sources.insert(key) {
                    continue;
                }
                let is_workshop = container
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("workshop");
                sources.push(ScanSource {
                    root: container,
                    kind: if is_workshop { "workshop" } else { "local" },
                    label: if is_workshop {
                        "Steam Workshop"
                    } else {
                        "Dự án Wallpaper Engine cục bộ"
                    },
                    direct: true,
                });
            }
        }
    }

    for root in manual_roots {
        if !root.is_dir() {
            continue;
        }
        let key = path_key(root);
        if !seen_sources.insert(key) {
            continue;
        }
        sources.push(ScanSource {
            root: root.clone(),
            kind: "imported",
            label: "Nhập thủ công",
            direct: false,
        });
    }

    let mut manual_pkg_by_root: HashMap<String, PathBuf> = HashMap::new();
    for f in manual_files {
        if let Some(parent) = f.parent() {
            manual_pkg_by_root.insert(path_key(parent), f.clone());
        }
    }

    let mut project_roots: Vec<(PathBuf, &'static str, &'static str)> = Vec::new();
    let mut seen_proj = HashSet::new();
    for src in &sources {
        let dirs = if src.direct {
            direct_project_directories(&src.root)
        } else {
            manual_project_directories(&src.root)
        };
        for p in dirs {
            if seen_proj.insert(path_key(&p)) {
                project_roots.push((p, src.kind, src.label));
            }
        }
    }

    let mut items = Vec::new();
    let mut next_index = HashMap::new();
    for (proj_root, kind, label) in project_roots {
        let Some((project, updated_at, project_file)) = read_project_manifest(&proj_root) else {
            continue;
        };
        let ptype = project
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let direct_file = project.get("file").and_then(Value::as_str).unwrap_or("");
        let direct_ext = Path::new(direct_file)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        let inferred_media = if video_mime_for_ext(direct_ext).is_some() {
            "video"
        } else if image_mime_for_ext(direct_ext).is_some() {
            "image"
        } else {
            ""
        };
        let allow_direct = ptype == "video"
            || ptype == "image"
            || (ptype.is_empty() && !inferred_media.is_empty());
        let media = if allow_direct {
            resolve_project_file(&proj_root, direct_file, is_allowed_media_file)
        } else {
            None
        };

        let override_rel = manual_pkg_by_root
            .get(&path_key(&proj_root))
            .and_then(|f| f.strip_prefix(&proj_root).ok())
            .and_then(|r| r.to_str())
            .unwrap_or("");
        let scene_pkg = if ptype == "scene" {
            let candidates = [
                override_rel,
                if is_scene_package_ext(direct_ext) {
                    direct_file
                } else {
                    ""
                },
                "scene.pkg",
                "scene.pak",
            ];
            candidates
                .iter()
                .filter_map(|c| resolve_project_file(&proj_root, c, is_allowed_scene_pkg))
                .find(|p| validate_scene_package_file(p))
        } else {
            None
        };

        let preview_candidates = [
            project.get("preview").and_then(Value::as_str).unwrap_or(""),
            project.get("cover").and_then(Value::as_str).unwrap_or(""),
            project.get("poster").and_then(Value::as_str).unwrap_or(""),
            "preview.jpg",
            "preview.jpeg",
            "preview.png",
            "preview.webp",
            "preview.gif",
            "cover.jpg",
            "cover.png",
            "cover.webp",
            "cover.gif",
        ];
        let preview = preview_candidates
            .iter()
            .filter_map(|c| resolve_project_file(&proj_root, c, is_allowed_preview_file))
            .next();

        if media.is_none() && preview.is_none() && scene_pkg.is_none() {
            continue;
        }

        let id = opaque_id(&proj_root);
        if next_index.contains_key(&id) {
            continue;
        }
        let media_ext = media
            .as_ref()
            .and_then(|p| p.extension().and_then(|e| e.to_str()))
            .unwrap_or("");
        let preview_ext = preview
            .as_ref()
            .and_then(|p| p.extension().and_then(|e| e.to_str()))
            .unwrap_or("");
        let media_type = if video_mime_for_ext(media_ext).is_some() {
            "video"
        } else if image_mime_for_ext(media_ext).is_some() {
            "image"
        } else {
            ""
        };
        let safe_type = if !ptype.is_empty() {
            ptype.clone()
        } else if !media_type.is_empty() {
            media_type.to_string()
        } else {
            "unknown".to_string()
        };
        let playable = media.is_some();
        let engine_playable = scene_pkg.is_some();
        let preview_only = !playable && !engine_playable;
        let prop_analysis = if ptype == "scene" {
            Some(analyze_scene_properties(&project))
        } else {
            None
        };
        let workshop_id = derive_workshop_id(&project, &proj_root, kind);
        let fallback_title = proj_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Wallpaper Engine");
        let title = sanitize_text(project.get("title").and_then(Value::as_str), fallback_title);

        items.push(json!({
            "id": id,
            "title": title,
            "projectType": safe_type,
            "mediaType": media_type,
            "mediaAnimated": media_ext.eq_ignore_ascii_case("gif"),
            "playable": playable,
            "enginePlayable": engine_playable,
            "previewOnly": preview_only,
            "hasPreview": preview.is_some(),
            "previewAnimated": preview_ext.eq_ignore_ascii_case("gif"),
            "source": kind,
            "sourceLabel": label,
            "workshopId": workshop_id,
            "propertyCount": prop_analysis.as_ref().map(|a| a.property_count).unwrap_or(0),
            "audioPropertyCount": prop_analysis.as_ref().map(|a| a.audio_property_count).unwrap_or(0),
            "mutedAudioPropertyCount": prop_analysis.as_ref().map(|a| a.muted_audio_property_count).unwrap_or(0),
            "updatedAt": updated_at,
            "safetyMode": if playable { "direct-media" } else if engine_playable { "native-engine" } else { "preview-only" },
        }));

        let real_root = std::fs::canonicalize(&proj_root).unwrap_or(proj_root);
        next_index.insert(
            id.clone(),
            WallpaperProjectRecord {
                id,
                project_root: real_root,
                project_file,
                media,
                preview,
                scene_package: scene_pkg,
                workshop_id,
            },
        );
    }

    items.sort_by(|a, b| {
        let pa = a.get("playable").and_then(Value::as_bool).unwrap_or(false);
        let pb = b.get("playable").and_then(Value::as_bool).unwrap_or(false);
        let ea = a
            .get("enginePlayable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let eb = b
            .get("enginePlayable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let ta = a.get("title").and_then(Value::as_str).unwrap_or("");
        let tb = b.get("title").and_then(Value::as_str).unwrap_or("");
        pb.cmp(&pa)
            .then_with(|| eb.cmp(&ea))
            .then_with(|| ta.cmp(tb))
    });

    let count = items.len();
    let dynamic_count = items
        .iter()
        .filter(|i| {
            i.get("playable").and_then(Value::as_bool) == Some(true)
                && i.get("mediaType").and_then(Value::as_str) == Some("video")
        })
        .count();
    let engine_playable_count = items
        .iter()
        .filter(|i| i.get("enginePlayable").and_then(Value::as_bool) == Some(true))
        .count();
    let preview_only_count = items
        .iter()
        .filter(|i| i.get("previewOnly").and_then(Value::as_bool) == Some(true))
        .count();
    let scanned_at = now_millis();

    let snapshot = json!({
        "ok": true,
        "projects": items,
        "count": count,
        "dynamicCount": dynamic_count,
        "enginePlayableCount": engine_playable_count,
        "previewOnlyCount": preview_only_count,
        "sourceCount": sources.len(),
        "manualRoots": manual_root_summary,
        "scannedAt": scanned_at,
        "elapsedMs": scanned_at.saturating_sub(started_at),
        "mediaToken": media_token,
    });
    (snapshot, next_index)
}

pub struct WallpaperEngineRuntime {
    pub temp_dir: PathBuf,
    #[cfg(windows)]
    active_child: Mutex<Option<std::process::Child>>,
    #[cfg(windows)]
    dwm_thumb_id: Mutex<Option<isize>>,
    #[cfg(windows)]
    source_hwnd: Mutex<Option<isize>>,
    session: Mutex<WallpaperRuntimeSession>,
}

#[derive(Debug, Clone, Default)]
struct WallpaperRuntimeSession {
    pub active: bool,
    pub id: String,
    pub session_id: String,
    pub source_id: String,
    pub dwm_surface_active: bool,
    pub dwm_glass_surface_ready: bool,
    pub dwm_glass_surface_active: bool,
    pub source_window_parked: bool,
}

impl WallpaperEngineRuntime {
    pub fn new(native_temp: &str) -> Self {
        Self {
            temp_dir: PathBuf::from(native_temp),
            #[cfg(windows)]
            active_child: Mutex::new(None),
            #[cfg(windows)]
            dwm_thumb_id: Mutex::new(None),
            #[cfg(windows)]
            source_hwnd: Mutex::new(None),
            session: Mutex::new(WallpaperRuntimeSession::default()),
        }
    }

    pub fn probe(&self) -> Value {
        #[cfg(windows)]
        {
            let libs = discover_steam_libraries();
            let exe = crate::win32_wallpaper::probe_wallpaper_engine_executable(&libs);
            let available = exe.is_some();
            json!({
                "ok": true,
                "available": available,
                "executable": exe.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                "reason": if available { "" } else { "WALLPAPER_ENGINE_NOT_INSTALLED" },
            })
        }
        #[cfg(not(windows))]
        {
            json!({
                "ok": true,
                "available": false,
                "reason": "WALLPAPER_ENGINE_WINDOWS_ONLY",
            })
        }
    }

    pub fn get_status(&self) -> Value {
        let sess = self.session.lock().map(|g| g.clone()).unwrap_or_default();
        json!({
            "active": sess.active,
            "id": sess.id,
            "sessionId": sess.session_id,
            "sourceId": sess.source_id,
            "captureMode": "dwm-thumbnail",
            "dwmSurfaceActive": sess.dwm_surface_active,
            "dwmGlassSurfaceReady": sess.dwm_glass_surface_ready,
            "dwmGlassSurfaceActive": sess.dwm_glass_surface_active,
            "sourceWindowParked": sess.source_window_parked,
        })
    }

    #[cfg(windows)]
    pub async fn start_scene(
        &self,
        app: &AppHandle,
        library: &WallpaperEngineLibrary,
        id: &str,
        bounds: (i32, i32, u32, u32),
    ) -> Value {
        let (x, y, width, height) = bounds;
        let libs = discover_steam_libraries();
        let Some(exe) = crate::win32_wallpaper::probe_wallpaper_engine_executable(&libs) else {
            return json!({
                "ok": false,
                "error": "WALLPAPER_ENGINE_NOT_INSTALLED",
            });
        };
        let Some(record) = library.get_record(id) else {
            return json!({
                "ok": false,
                "error": "WALLPAPER_SCENE_NOT_FOUND",
            });
        };
        if record.scene_package.is_none() {
            return json!({
                "ok": false,
                "error": "WALLPAPER_SCENE_PACKAGE_INVALID",
            });
        }
        let _ = self.stop("", app).await;
        let child = match crate::win32_wallpaper::launch_wallpaper_engine_scene(
            &exe,
            &record.project_file,
            width,
            height,
            x,
            y,
        ) {
            Ok(c) => c,
            Err(e) => return json!({ "ok": false, "error": e }),
        };
        if let Ok(mut g) = self.active_child.lock() {
            *g = Some(child);
        }
        let session_id = random_hex_token(12);
        let prefix = format!("MineradioWE_{}", std::process::id());
        let mut found_hwnd = None;
        for _ in 0..30 {
            if let Some(h) = crate::win32_wallpaper::find_window_by_title_prefix(&prefix) {
                found_hwnd = Some(h);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        }
        let mut dwm_active = false;
        if let (Some(src), Some(main_win)) = (found_hwnd, app.get_webview_window("main"))
            && let Some(dest) = main_hwnd(&main_win)
            && let Ok(thumb) = crate::win32_wallpaper::register_dwm_thumbnail(dest, src)
        {
            let _ = crate::win32_wallpaper::update_dwm_thumbnail(
                thumb,
                (0, 0, width as i32, height as i32),
                255,
                true,
            );
            if let Ok(mut tg) = self.dwm_thumb_id.lock() {
                *tg = Some(thumb);
            }
            if let Ok(mut sg) = self.source_hwnd.lock() {
                *sg = Some(src);
            }
            dwm_active = true;
        }

        if let Ok(mut sg) = self.session.lock() {
            *sg = WallpaperRuntimeSession {
                active: true,
                id: id.to_string(),
                session_id: session_id.clone(),
                source_id: found_hwnd.map(|h| h.to_string()).unwrap_or_default(),
                dwm_surface_active: dwm_active,
                dwm_glass_surface_ready: dwm_active,
                dwm_glass_surface_active: dwm_active,
                source_window_parked: found_hwnd.is_some(),
            };
        }

        json!({
            "ok": true,
            "id": id,
            "sessionId": session_id,
            "sourceId": found_hwnd.map(|h| h.to_string()).unwrap_or_default(),
            "capturePrepared": true,
            "captureMode": "dwm-thumbnail",
            "dwmSurfaceActive": dwm_active,
        })
    }

    #[cfg(not(windows))]
    pub async fn start_scene(
        &self,
        _app: &AppHandle,
        _library: &WallpaperEngineLibrary,
        _id: &str,
        _bounds: (i32, i32, u32, u32),
    ) -> Value {
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "error": "WALLPAPER_ENGINE_WINDOWS_ONLY",
        })
    }

    pub async fn stop(&self, _session_id: &str, _app: &AppHandle) -> Value {
        #[cfg(windows)]
        {
            if let Ok(mut tg) = self.dwm_thumb_id.lock()
                && let Some(thumb) = tg.take()
            {
                crate::win32_wallpaper::unregister_dwm_thumbnail(thumb);
            }
            if let Ok(mut sg) = self.source_hwnd.lock() {
                *sg = None;
            }
            if let Ok(mut cg) = self.active_child.lock()
                && let Some(mut child) = cg.take()
            {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Ok(mut sg) = self.session.lock() {
            *sg = WallpaperRuntimeSession::default();
        }
        json!({ "ok": true, "active": false })
    }
}

pub struct FullDesktopRuntime {
    enabled: Mutex<bool>,
    interactive: Mutex<bool>,
    software_locked: Mutex<bool>,
    icons_visible: Mutex<bool>,
}

impl Default for FullDesktopRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl FullDesktopRuntime {
    pub fn new() -> Self {
        Self {
            enabled: Mutex::new(false),
            interactive: Mutex::new(false),
            software_locked: Mutex::new(false),
            icons_visible: Mutex::new(true),
        }
    }

    pub fn status(&self, _reason: &str) -> Value {
        let enabled = self.enabled.lock().map(|g| *g).unwrap_or(false);
        let interactive = self.interactive.lock().map(|g| *g).unwrap_or(false);
        let locked = self.software_locked.lock().map(|g| *g).unwrap_or(false);
        let icons_visible = self.icons_visible.lock().map(|g| *g).unwrap_or(true);
        #[cfg(windows)]
        {
            json!({
                "supported": true,
                "enabled": enabled,
                "active": enabled,
                "interactive": interactive,
                "phase": if !enabled { "disabled" } else if interactive { "interactive" } else { "ambient" },
                "coexisting": enabled,
                "iconShapeActive": enabled && !locked,
                "softwareInteractionLocked": locked,
                "desktopIconsVisible": icons_visible,
                "ignoreMouseEvents": enabled && locked,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (enabled, interactive, locked, icons_visible);
            json!({
                "supported": false,
                "reason": "WINDOWS_ONLY",
                "enabled": false,
                "active": false,
                "interactive": false,
                "coexisting": false,
                "iconShapeActive": false,
                "softwareInteractionLocked": false,
                "desktopIconsVisible": true,
            })
        }
    }

    pub async fn enable(&self, app: &AppHandle, _reason: &str) -> Value {
        #[cfg(windows)]
        {
            let Some(main_win) = app.get_webview_window("main") else {
                return json!({ "ok": false, "enabled": false, "error": "MAIN_WINDOW_UNAVAILABLE" });
            };
            let Some(hwnd) = main_hwnd(&main_win) else {
                return json!({ "ok": false, "enabled": false, "error": "MAIN_HWND_UNAVAILABLE" });
            };
            let (x, y, w, h) = monitor_physical_rect(&main_win);
            match crate::win32_wallpaper::attach_hwnd_to_worker_w(hwnd, x, y, w, h) {
                Ok(_) => {
                    if let Ok(mut g) = self.enabled.lock() {
                        *g = true;
                    }
                    if let Ok(mut g) = self.interactive.lock() {
                        *g = true;
                    }
                    let status = self.status("enabled");
                    let _ = main_win.emit("mineradio-wallpaper-runtime-state", &status);
                    json!({ "ok": true, "enabled": true, "interactive": true, "status": status })
                }
                Err(e) => {
                    let status = self.status("enable-failed");
                    json!({ "ok": false, "enabled": false, "error": e, "status": status })
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = app;
            json!({
                "ok": false,
                "supported": false,
                "reason": "WINDOWS_ONLY",
                "enabled": false,
                "active": false,
                "interactive": false,
                "error": "WINDOWS_ONLY",
            })
        }
    }

    pub async fn disable(&self, app: &AppHandle, _reason: &str) -> Value {
        #[cfg(windows)]
        {
            let was_enabled = self.enabled.lock().map(|g| *g).unwrap_or(false);
            if let Ok(mut g) = self.enabled.lock() {
                *g = false;
            }
            if let Ok(mut g) = self.interactive.lock() {
                *g = false;
            }
            if let Ok(mut g) = self.software_locked.lock() {
                *g = false;
            }
            if !was_enabled {
                return json!({
                    "ok": true,
                    "enabled": false,
                    "interactive": false,
                    "status": self.status("disabled"),
                });
            }
            let _ = crate::win32_wallpaper::set_desktop_icons_visible_win32(true);
            if let Some(main_win) = app.get_webview_window("main")
                && let Some(hwnd) = main_hwnd(&main_win)
            {
                let (wx, wy, ww, wh) = crate::window_manager::compute_windowed_bounds(&main_win);
                let _ = crate::win32_wallpaper::detach_hwnd_from_worker_w(
                    hwnd, wx, wy, ww as i32, wh as i32,
                );
                let _ = main_win.set_ignore_cursor_events(false);
                let status = self.status("disabled");
                let _ = main_win.emit("mineradio-wallpaper-runtime-state", &status);
                return json!({ "ok": true, "enabled": false, "interactive": false, "status": status });
            }
            json!({ "ok": true, "enabled": false, "interactive": false, "status": self.status("disabled") })
        }
        #[cfg(not(windows))]
        {
            let _ = app;
            json!({
                "ok": false,
                "supported": false,
                "reason": "WINDOWS_ONLY",
                "enabled": false,
                "active": false,
                "interactive": false,
                "error": "WINDOWS_ONLY",
            })
        }
    }

    pub async fn set_interactive(
        &self,
        app: &AppHandle,
        interactive: bool,
        _reason: &str,
    ) -> Value {
        #[cfg(windows)]
        {
            if let Ok(mut g) = self.interactive.lock() {
                *g = interactive;
            }
            if let Some(main_win) = app.get_webview_window("main") {
                let _ = main_win.set_ignore_cursor_events(!interactive);
                let status = self.status("interactive-changed");
                let _ = main_win.emit("mineradio-wallpaper-runtime-state", &status);
                return json!({ "ok": true, "enabled": true, "interactive": interactive, "status": status });
            }
            json!({ "ok": true, "enabled": true, "interactive": interactive, "status": self.status("interactive-changed") })
        }
        #[cfg(not(windows))]
        {
            let _ = (app, interactive);
            json!({
                "ok": false,
                "supported": false,
                "reason": "WINDOWS_ONLY",
                "enabled": false,
                "active": false,
                "interactive": false,
                "error": "WINDOWS_ONLY",
            })
        }
    }
}

#[cfg(windows)]
fn main_hwnd(win: &WebviewWindow) -> Option<isize> {
    win.hwnd().ok().map(|h| h.0 as isize)
}

#[cfg(windows)]
fn monitor_physical_rect(win: &WebviewWindow) -> (i32, i32, i32, i32) {
    if let Ok(Some(m)) = win.current_monitor() {
        let pos = m.position();
        let size = m.size();
        return (pos.x, pos.y, size.width as i32, size.height as i32);
    }
    (0, 0, 1920, 1080)
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_list(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(
            json!({ "ok": false, "projects": [], "count": 0, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }),
        );
    }
    let force = payload
        .as_ref()
        .and_then(|p| p.get("force"))
        .and_then(Value::as_bool)
        == Some(true);
    let mut snapshot = state.wallpaper_library.list(force).await;
    let runtime = state.wallpaper_runtime.probe();
    if let Some(obj) = snapshot.as_object_mut() {
        obj.insert("runtime".to_string(), runtime);
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_project_details(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    id: String,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }));
    }
    match state.wallpaper_library.get_project_details(&id).await {
        Ok(v) => Ok(v),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_open_project_details(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }));
    }
    let p = payload.unwrap_or_else(|| json!({}));
    let id = p.get("id").and_then(Value::as_str).unwrap_or("");
    let details = match state.wallpaper_library.get_project_details(id).await {
        Ok(d) => d,
        Err(e) => return Ok(json!({ "ok": false, "error": e })),
    };
    let workshop_id = details
        .get("workshopId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !re_workshop_id().is_match(&workshop_id) {
        return Ok(
            json!({ "ok": false, "error": "WALLPAPER_ENGINE_WORKSHOP_DETAILS_UNAVAILABLE" }),
        );
    }
    let target = p.get("target").and_then(Value::as_str).unwrap_or("we");
    let steam_uri = format!("steam://url/CommunityFilePage/{workshop_id}");
    #[allow(deprecated)]
    if app.shell().open(&steam_uri, None).is_ok() {
        return Ok(json!({
            "ok": true,
            "opened": "steam-workshop",
            "workshopId": workshop_id,
            "fallback": target == "we",
            "revealError": "",
        }));
    }
    let web_url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={workshop_id}");
    #[allow(deprecated)]
    match app.shell().open(&web_url, None) {
        Ok(()) => Ok(json!({
            "ok": true,
            "opened": "web-workshop",
            "workshopId": workshop_id,
            "fallback": target == "we",
            "revealError": "",
        })),
        Err(e) => Ok(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_choose_directory(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(
            json!({ "ok": false, "canceled": false, "projects": [], "count": 0, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }),
        );
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Nhận diện và nhập dự án Wallpaper Engine")
        .set_parent(&window)
        .pick_folder(move |picked| {
            let _ = tx.send(picked);
        });
    let Ok(Some(folder)) = rx.await else {
        return Ok(json!({ "ok": true, "canceled": true }));
    };
    let Ok(path) = folder.into_path() else {
        return Ok(json!({ "ok": true, "canceled": true }));
    };
    match state.wallpaper_library.add_manual_root(&path).await {
        Ok(mut snap) => {
            let runtime = state.wallpaper_runtime.probe();
            if let Some(obj) = snap.as_object_mut() {
                obj.insert("runtime".to_string(), runtime);
                obj.insert("canceled".to_string(), Value::Bool(false));
            }
            Ok(snap)
        }
        Err(e) => Ok(json!({
            "ok": false,
            "canceled": false,
            "projects": [],
            "count": 0,
            "error": e,
        })),
    }
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_choose_project_file(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(
            json!({ "ok": false, "canceled": false, "projects": [], "count": 0, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }),
        );
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Chọn project.json hoặc gói cảnh Wallpaper Engine (.pkg/.pak)")
        .add_filter("Dự án Wallpaper Engine", &["pkg", "pak", "json"])
        .set_parent(&window)
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Ok(Some(file)) = rx.await else {
        return Ok(json!({ "ok": true, "canceled": true }));
    };
    let Ok(path) = file.into_path() else {
        return Ok(json!({ "ok": true, "canceled": true }));
    };
    match state.wallpaper_library.add_manual_project_file(&path).await {
        Ok(mut snap) => {
            let runtime = state.wallpaper_runtime.probe();
            if let Some(obj) = snap.as_object_mut() {
                obj.insert("runtime".to_string(), runtime);
                obj.insert("canceled".to_string(), Value::Bool(false));
            }
            Ok(snap)
        }
        Err(e) => Ok(json!({
            "ok": false,
            "canceled": false,
            "projects": [],
            "count": 0,
            "error": e,
        })),
    }
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_remove_directory(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    root_id: String,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(
            json!({ "ok": false, "projects": [], "count": 0, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }),
        );
    }
    match state.wallpaper_library.remove_manual_root(&root_id).await {
        Ok(mut snap) => {
            let runtime = state.wallpaper_runtime.probe();
            if let Some(obj) = snap.as_object_mut() {
                obj.insert("runtime".to_string(), runtime);
            }
            Ok(snap)
        }
        Err(e) => Ok(json!({ "ok": false, "projects": [], "count": 0, "error": e })),
    }
}

#[tauri::command]
pub fn mineradio_wallpaper_engine_runtime_status(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "available": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" });
    }
    let mut probe = state.wallpaper_runtime.probe();
    let status = state.wallpaper_runtime.get_status();
    if let (Some(pobj), Some(sobj)) = (probe.as_object_mut(), status.as_object()) {
        for (k, v) in sobj {
            pobj.insert(k.clone(), v.clone());
        }
        pobj.insert("pending".to_string(), Value::Bool(false));
    }
    probe
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_start_scene(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }));
    }
    #[cfg(not(windows))]
    {
        let _ = (app, payload);
        Ok(json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "error": "WALLPAPER_ENGINE_WINDOWS_ONLY",
        }))
    }
    #[cfg(windows)]
    {
        let p = payload.unwrap_or_else(|| json!({}));
        let id = p.get("id").and_then(Value::as_str).unwrap_or("");
        let (x, y, w, h) = monitor_physical_rect(&window);
        Ok(state
            .wallpaper_runtime
            .start_scene(
                &app,
                &state.wallpaper_library,
                id,
                (x, y, w.clamp(640, 7680) as u32, h.clamp(360, 4320) as u32),
            )
            .await)
    }
}

#[tauri::command]
pub fn mineradio_wallpaper_engine_capture_result(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" });
    }
    #[cfg(not(windows))]
    {
        let _ = payload;
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "error": "WALLPAPER_ENGINE_WINDOWS_ONLY",
        })
    }
    #[cfg(windows)]
    {
        let p = payload.unwrap_or_else(|| json!({}));
        let ok = p.get("ok").and_then(Value::as_bool) == Some(true);
        let status = state.wallpaper_runtime.get_status();
        let active = status.get("active").and_then(Value::as_bool) == Some(true);
        json!({
            "ok": ok && active,
            "accepted": active,
            "captureReady": ok && active,
            "error": if active { "" } else { "WALLPAPER_ENGINE_DWM_SURFACE_FAILED" },
        })
    }
}

#[tauri::command]
pub fn mineradio_wallpaper_engine_prepare_glass_capture(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" });
    }
    #[cfg(not(windows))]
    {
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "error": "WALLPAPER_ENGINE_WINDOWS_ONLY",
        })
    }
    #[cfg(windows)]
    {
        let active = state
            .wallpaper_runtime
            .get_status()
            .get("active")
            .and_then(Value::as_bool)
            == Some(true);
        json!({
            "ok": active,
            "capturePrepared": active,
            "captureMode": "dwm-glass-svg-sampler",
            "error": if active { "" } else { "WALLPAPER_ENGINE_DWM_GLASS_SURFACE_UNAVAILABLE" },
        })
    }
}

#[tauri::command]
pub fn mineradio_wallpaper_engine_activate_dwm_surface(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" });
    }
    #[cfg(not(windows))]
    {
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "error": "WALLPAPER_ENGINE_WINDOWS_ONLY",
        })
    }
    #[cfg(windows)]
    {
        let active = state
            .wallpaper_runtime
            .get_status()
            .get("dwmSurfaceActive")
            .and_then(Value::as_bool)
            == Some(true);
        json!({
            "ok": active,
            "active": active,
            "captureMode": "dwm-thumbnail",
            "error": if active { "" } else { "WALLPAPER_ENGINE_DWM_SURFACE_FAILED" },
        })
    }
}

#[tauri::command]
pub fn mineradio_wallpaper_engine_glass_surface(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) {
    let _ = state.is_trusted_main_window(&window);
}

#[tauri::command]
pub fn mineradio_wallpaper_engine_visual_settings(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) {
    #[cfg(windows)]
    if state.is_trusted_main_window(&window) {
        let p = payload.unwrap_or_else(|| json!({}));
        let opacity = p.get("opacity").and_then(Value::as_f64).unwrap_or(1.0);
        if opacity.is_finite()
            && let Ok(tg) = state.wallpaper_runtime.dwm_thumb_id.lock()
            && let Some(thumb) = *tg
        {
            let (_, _, w, h) = monitor_physical_rect(&window);
            let op_u8 = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
            let _ = crate::win32_wallpaper::update_dwm_thumbnail(thumb, (0, 0, w, h), op_u8, true);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, state, payload);
}

#[tauri::command]
pub fn mineradio_wallpaper_engine_pointer_activity(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) {
    #[cfg(windows)]
    if state.is_trusted_main_window(&window) {
        let p = payload.unwrap_or_else(|| json!({}));
        if let (Some(xu), Some(yu)) = (
            p.get("xUnit").and_then(Value::as_u64),
            p.get("yUnit").and_then(Value::as_u64),
        ) && xu <= 65535
            && yu <= 65535
            && let Ok(sg) = state.wallpaper_runtime.source_hwnd.lock()
            && let Some(src) = *sg
        {
            crate::win32_wallpaper::forward_pointer_to_hwnd(src, xu as u32, yu as u32);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, state, payload);
}

#[tauri::command]
pub async fn mineradio_wallpaper_engine_stop_scene(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "WALLPAPER_ENGINE_UNTRUSTED_CALLER" }));
    }
    #[cfg(not(windows))]
    {
        let _ = (app, payload);
        Ok(json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "error": "WALLPAPER_ENGINE_WINDOWS_ONLY",
        }))
    }
    #[cfg(windows)]
    {
        let sid = payload
            .as_ref()
            .and_then(|p| p.get("sessionId"))
            .and_then(Value::as_str)
            .unwrap_or("");
        Ok(state.wallpaper_runtime.stop(sid, &app).await)
    }
}

#[tauri::command]
pub async fn mineradio_wallpaper_set_enabled(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    enabled: bool,
    #[allow(unused_variables)] payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "enabled": false, "error": "WALLPAPER_UNTRUSTED_SENDER" }));
    }
    if enabled {
        Ok(state.full_desktop.enable(&app, "renderer-enabled").await)
    } else {
        Ok(state.full_desktop.disable(&app, "renderer-disabled").await)
    }
}

#[tauri::command]
pub fn mineradio_wallpaper_update(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "enabled": false, "error": "WALLPAPER_UNTRUSTED_SENDER" });
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "enabled": false,
            "active": false,
            "interactive": false,
            "error": "WINDOWS_ONLY",
        })
    }
    #[cfg(windows)]
    {
        let mut status = state.full_desktop.status("renderer-update");
        if let Some(obj) = status.as_object_mut() {
            obj.insert(
                "recoveryTrayAvailable".to_string(),
                Value::Bool(app.tray_by_id("mineradio-tray").is_some()),
            );
            obj.insert("escapeShortcutRegistered".to_string(), Value::Bool(false));
        }
        let enabled = status.get("enabled").and_then(Value::as_bool) == Some(true);
        let interactive = status.get("interactive").and_then(Value::as_bool) == Some(true);
        json!({
            "ok": true,
            "enabled": enabled,
            "interactive": interactive,
            "status": status,
        })
    }
}

#[tauri::command]
pub fn mineradio_wallpaper_get_status(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "enabled": false, "error": "WALLPAPER_UNTRUSTED_SENDER" });
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "enabled": false,
            "active": false,
            "interactive": false,
            "error": "WINDOWS_ONLY",
        })
    }
    #[cfg(windows)]
    {
        let mut status = state.full_desktop.status("renderer-query");
        if let Some(obj) = status.as_object_mut() {
            obj.insert(
                "recoveryTrayAvailable".to_string(),
                Value::Bool(app.tray_by_id("mineradio-tray").is_some()),
            );
            obj.insert("escapeShortcutRegistered".to_string(), Value::Bool(false));
        }
        json!({
            "ok": true,
            "status": status,
        })
    }
}

#[tauri::command]
pub fn mineradio_full_desktop_icon_shields(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) {
    #[cfg(windows)]
    if state.is_trusted_main_window(&window) {
        let p = payload.unwrap_or_else(|| json!({}));
        let active = p.get("enabled").and_then(Value::as_bool) == Some(true)
            && p.get("interactive").and_then(Value::as_bool) == Some(true);
        let mut rects_vec = Vec::new();
        if active && let Some(arr) = p.get("rects").and_then(Value::as_array) {
            for r in arr {
                let x = r.get("x").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
                let y = r.get("y").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
                let w = r
                    .get("width")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    .round() as i32;
                let h = r
                    .get("height")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    .round() as i32;
                if w > 0 && h > 0 {
                    rects_vec.push((x, y, w, h));
                }
            }
        }
        if let Some(hwnd) = main_hwnd(&window) {
            let _ = crate::win32_wallpaper::apply_icon_shield_region(hwnd, &rects_vec);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, state, payload);
}

#[tauri::command]
pub fn mineradio_full_desktop_set_software_lock(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    locked: bool,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "DESKTOP_MODE_UNTRUSTED_SENDER" });
    }
    #[cfg(not(windows))]
    {
        let _ = locked;
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "enabled": false,
            "active": false,
            "interactive": false,
            "error": "WINDOWS_ONLY",
        })
    }
    #[cfg(windows)]
    {
        if let Ok(mut g) = state.full_desktop.software_locked.lock() {
            *g = locked;
        }
        let _ = window.set_ignore_cursor_events(locked);
        let status = state.full_desktop.status("software-lock");
        let enabled = status.get("enabled").and_then(Value::as_bool) == Some(true);
        let interactive = status.get("interactive").and_then(Value::as_bool) == Some(true);
        json!({
            "ok": true,
            "enabled": enabled,
            "interactive": interactive,
            "locked": locked,
            "softwareInteractionLocked": locked,
            "ignoreMouseEvents": enabled && locked,
            "status": status,
        })
    }
}

#[tauri::command]
pub fn mineradio_full_desktop_set_icons_visible(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    visible: bool,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "DESKTOP_MODE_UNTRUSTED_SENDER" });
    }
    #[cfg(not(windows))]
    {
        let _ = visible;
        json!({
            "ok": false,
            "supported": false,
            "reason": "WINDOWS_ONLY",
            "enabled": false,
            "active": false,
            "interactive": false,
            "error": "WINDOWS_ONLY",
        })
    }
    #[cfg(windows)]
    {
        let applied = crate::win32_wallpaper::set_desktop_icons_visible_win32(visible);
        if applied && let Ok(mut g) = state.full_desktop.icons_visible.lock() {
            *g = visible;
        }
        let status = state.full_desktop.status("icons-visible");
        let enabled = status.get("enabled").and_then(Value::as_bool) == Some(true);
        let interactive = status.get("interactive").and_then(Value::as_bool) == Some(true);
        json!({
            "ok": applied,
            "enabled": enabled,
            "interactive": interactive,
            "desktopIconsVisible": visible,
            "status": status,
        })
    }
}

#[tauri::command]
pub fn mineradio_full_desktop_request_keyboard_focus(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] reason: String,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_KEYBOARD_FOCUS_REQUEST" });
    }
    #[cfg(windows)]
    {
        if state
            .full_desktop
            .status("focus")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
            && let Some(hwnd) = main_hwnd(&window)
        {
            let focused = crate::win32_wallpaper::focus_hwnd_win32(hwnd);
            let _ = window.set_focus();
            return json!({ "ok": focused, "focused": focused, "mode": "full-desktop-focus" });
        }
    }
    let focused = window.set_focus().is_ok();
    json!({
        "ok": focused,
        "focused": focused,
        "mode": "ordinary-window-ime-refresh",
    })
}

#[tauri::command]
pub fn mineradio_full_desktop_pointer_route(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    #[allow(unused_variables)] payload: Option<Value>,
) {
    #[cfg(windows)]
    if state.is_trusted_main_window(&window) {
        let status = state.full_desktop.status("pointer-route");
        if status.get("enabled").and_then(Value::as_bool) == Some(true)
            && status
                .get("softwareInteractionLocked")
                .and_then(Value::as_bool)
                == Some(true)
        {
            let p = payload.unwrap_or_else(|| json!({}));
            let over_ui = p.get("overSoftwareUi").and_then(Value::as_bool) == Some(true)
                || p.get("overDesktopControls").and_then(Value::as_bool) == Some(true);
            let _ = window.set_ignore_cursor_events(!over_ui);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, state, payload);
}
