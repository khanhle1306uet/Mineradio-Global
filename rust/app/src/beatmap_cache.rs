//! Disk beatmap cache (`/api/beatmap/cache`, `/api/beatmap/cache/status`).

use std::path::{Component, Path, PathBuf};

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::http_util::{now_millis, utf16_slice_prefix};

#[derive(Debug, Clone)]
pub struct BeatCacheRootInfo {
    pub dir: String,
    pub drive: String,
    pub allowed: bool,
    pub available: bool,
}

#[derive(Debug)]
pub struct BeatCacheError {
    pub code: &'static str,
    pub info: BeatCacheRootInfo,
}

fn resolve_lexical(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
        }
    }
    out
}

pub fn beat_cache_root_info(cache_dir: &Path) -> BeatCacheRootInfo {
    let resolved = resolve_lexical(cache_dir);
    let dir = resolved.to_string_lossy().into_owned();
    let (root, drive) = if cfg!(windows) {
        let prefix = resolved
            .components()
            .find_map(|c| match c {
                Component::Prefix(p) => Some(p.as_os_str().to_string_lossy().into_owned()),
                _ => None,
            })
            .unwrap_or_default();
        if prefix.is_empty() {
            (String::new(), String::new())
        } else {
            let drv = prefix.trim_end_matches(['\\', '/']).to_uppercase();
            let root = format!("{drv}\\");
            (root, drv)
        }
    } else {
        ("/".to_string(), String::new())
    };
    let allowed = !root.is_empty() && !drive.eq_ignore_ascii_case("C:");
    let available = allowed && Path::new(&root).exists();
    BeatCacheRootInfo {
        dir,
        drive,
        allowed,
        available,
    }
}

fn ensure_beatmap_cache_dir(cache_dir: &Path) -> Result<PathBuf, BeatCacheError> {
    let info = beat_cache_root_info(cache_dir);
    if !info.allowed {
        return Err(BeatCacheError {
            code: "BEAT_CACHE_ON_C_DRIVE_DISABLED",
            info,
        });
    }
    if !info.available {
        return Err(BeatCacheError {
            code: "BEAT_CACHE_DRIVE_UNAVAILABLE",
            info,
        });
    }
    let dir_path = PathBuf::from(&info.dir);
    if let Err(_e) = std::fs::create_dir_all(&dir_path) {
        return Err(BeatCacheError {
            code: "BEAT_CACHE_MKDIR_FAILED",
            info,
        });
    }
    Ok(dir_path)
}

fn safe_beatmap_cache_file(cache_dir: &Path, key: &str) -> Result<Option<PathBuf>, BeatCacheError> {
    static LABEL_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = LABEL_RE.get_or_init(|| Regex::new(r"[^A-Za-z0-9_.-]+").expect("valid regex"));

    let raw = key.trim();
    if raw.is_empty() || raw.encode_utf16().count() > 240 {
        return Ok(None);
    }
    let dir = ensure_beatmap_cache_dir(cache_dir)?;
    let mut hasher = Sha1::new();
    hasher.update(raw.as_bytes());
    let hash = hex::encode(hasher.finalize());
    let replaced = re.replace_all(raw, "_");
    let stripped = replaced.trim_matches('_');
    let truncated = utf16_slice_prefix(stripped, 48);
    let label = if truncated.is_empty() {
        "beatmap".to_string()
    } else {
        truncated
    };
    Ok(Some(dir.join(format!("{label}-{hash}.json"))))
}

pub fn read_beatmap_cache(cache_dir: &Path, key: &str) -> Result<Option<Value>, BeatCacheError> {
    let Some(file) = safe_beatmap_cache_file(cache_dir, key)? else {
        return Ok(None);
    };
    if !file.exists() {
        return Ok(None);
    }
    let info = beat_cache_root_info(cache_dir);
    let raw = std::fs::read_to_string(&file).map_err(|_| BeatCacheError {
        code: "BEAT_CACHE_READ_FAILED",
        info: info.clone(),
    })?;
    let parsed: Value = serde_json::from_str(&raw).map_err(|_| BeatCacheError {
        code: "BEAT_CACHE_READ_FAILED",
        info,
    })?;
    if parsed
        .get("map")
        .is_some_and(|m| !m.is_null() && m != &Value::Bool(false))
    {
        Ok(Some(parsed))
    } else {
        Ok(None)
    }
}

pub fn write_beatmap_cache(cache_dir: &Path, body: &Value) -> Result<Value, BeatCacheError> {
    let key = body
        .get("key")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let map = body.get("map").filter(|m| m.is_object());
    let Some(map_val) = map else {
        let mut out = IndexMap::new();
        out.insert("ok".to_string(), Value::Bool(false));
        out.insert(
            "error".to_string(),
            Value::String("INVALID_BEATMAP_CACHE_PAYLOAD".to_string()),
        );
        return Ok(serde_json::to_value(out).unwrap_or(Value::Null));
    };
    if key.is_empty() {
        let mut out = IndexMap::new();
        out.insert("ok".to_string(), Value::Bool(false));
        out.insert(
            "error".to_string(),
            Value::String("INVALID_BEATMAP_CACHE_PAYLOAD".to_string()),
        );
        return Ok(serde_json::to_value(out).unwrap_or(Value::Null));
    }

    let Some(file) = safe_beatmap_cache_file(cache_dir, &key)? else {
        let mut out = IndexMap::new();
        out.insert("ok".to_string(), Value::Bool(false));
        out.insert(
            "error".to_string(),
            Value::String("INVALID_BEATMAP_CACHE_KEY".to_string()),
        );
        return Ok(serde_json::to_value(out).unwrap_or(Value::Null));
    };

    let saved_at = now_millis();
    let mut meta = IndexMap::new();
    meta.insert(
        "provider".to_string(),
        Value::String(utf16_slice_prefix(
            body.get("provider").and_then(|v| v.as_str()).unwrap_or(""),
            32,
        )),
    );
    meta.insert(
        "title".to_string(),
        Value::String(utf16_slice_prefix(
            body.get("title").and_then(|v| v.as_str()).unwrap_or(""),
            160,
        )),
    );
    meta.insert(
        "artist".to_string(),
        Value::String(utf16_slice_prefix(
            body.get("artist").and_then(|v| v.as_str()).unwrap_or(""),
            160,
        )),
    );
    meta.insert(
        "mode".to_string(),
        Value::String(utf16_slice_prefix(
            body.get("mode").and_then(|v| v.as_str()).unwrap_or("mr"),
            32,
        )),
    );

    let mut payload = IndexMap::new();
    payload.insert("v".to_string(), Value::Number(1.into()));
    payload.insert("key".to_string(), Value::String(key.clone()));
    payload.insert("savedAt".to_string(), Value::Number(saved_at.into()));
    payload.insert(
        "meta".to_string(),
        serde_json::to_value(meta).unwrap_or(Value::Null),
    );
    payload.insert("map".to_string(), map_val.clone());

    let info = beat_cache_root_info(cache_dir);
    let tmp = file.with_file_name(format!(
        "{}.tmp",
        file.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("beatmap")
    ));
    let json_text = serde_json::to_string(&payload).map_err(|_| BeatCacheError {
        code: "BEAT_CACHE_WRITE_FAILED",
        info: info.clone(),
    })?;
    std::fs::write(&tmp, json_text).map_err(|_| BeatCacheError {
        code: "BEAT_CACHE_WRITE_FAILED",
        info: info.clone(),
    })?;
    std::fs::rename(&tmp, &file).map_err(|_| BeatCacheError {
        code: "BEAT_CACHE_WRITE_FAILED",
        info: info.clone(),
    })?;

    let dir_str = file
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| info.dir.clone());
    let mut out = IndexMap::new();
    out.insert("ok".to_string(), Value::Bool(true));
    out.insert("key".to_string(), Value::String(key));
    out.insert("savedAt".to_string(), Value::Number(saved_at.into()));
    out.insert("dir".to_string(), Value::String(dir_str));
    Ok(serde_json::to_value(out).unwrap_or(Value::Null))
}
