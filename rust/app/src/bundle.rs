//! Frontend JS module bundle (`/api/bundle/index-modules.js`).

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use bytes::Bytes;
use regex::Regex;
use sha1::{Digest, Sha1};

use crate::state::{AppState, IndexModuleBundle};

const INDEX_BUNDLE_STAT_THROTTLE: Duration = Duration::from_millis(2000);

fn resolve_safe_index_module_path(rel_path: &str, public_dir: &Path) -> Result<PathBuf, String> {
    if rel_path.is_empty() || rel_path.contains('\0') {
        return Err(format!("Invalid index module path: {rel_path}"));
    }
    let normalized = rel_path.replace('\\', "/");
    let bytes = rel_path.as_bytes();
    let has_drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if Path::new(rel_path).is_absolute() || has_drive_prefix || normalized.starts_with('/') {
        return Err(format!(
            "Absolute index module path is not allowed: {rel_path}"
        ));
    }
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!("Unsafe traversal in index module path: {rel_path}"));
        }
    }
    if !normalized.to_lowercase().ends_with(".js") {
        return Err(format!(
            "Non-JS index module path is not allowed: {rel_path}"
        ));
    }
    let public_root =
        std::fs::canonicalize(public_dir).unwrap_or_else(|_| public_dir.to_path_buf());
    let mut joined = public_root.clone();
    for seg in normalized.split('/') {
        joined.push(seg);
    }
    for comp in joined.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!("Index module path escapes PUBLIC_DIR: {rel_path}"));
        }
    }
    if !joined.starts_with(&public_root) {
        return Err(format!("Index module path escapes PUBLIC_DIR: {rel_path}"));
    }
    Ok(joined)
}

fn parse_index_loader_module_paths(
    loader_source: &str,
    public_dir: &Path,
) -> Result<Vec<PathBuf>, String> {
    static ARRAY_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static TOKEN_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let array_re = ARRAY_RE.get_or_init(|| {
        Regex::new(r"const modulePaths = \[([\s\S]*?)\];").expect("valid array regex")
    });
    let token_re = TOKEN_RE
        .get_or_init(|| Regex::new(r"'([^']+)'|\x22([^\x22]+)\x22").expect("valid token regex"));

    let caps = array_re
        .captures(loader_source)
        .ok_or_else(|| "modulePaths array not found in public/js/index-loader.js".to_string())?;
    let body = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let mut entries = Vec::new();
    for tok in token_re.captures_iter(body) {
        let rel = tok
            .get(1)
            .or_else(|| tok.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");
        entries.push(resolve_safe_index_module_path(rel, public_dir)?);
    }
    if entries.is_empty() {
        return Err("modulePaths array in public/js/index-loader.js is empty".to_string());
    }
    Ok(entries)
}

pub async fn get_index_module_bundle(state: &AppState) -> Result<IndexModuleBundle, String> {
    let paths = {
        let cached_paths = state
            .bundle_cache
            .lock()
            .ok()
            .and_then(|g| g.module_paths.clone());
        if let Some(paths) = cached_paths {
            paths
        } else {
            let loader_file = state.config.public_dir.join("js").join("index-loader.js");
            let source = tokio::fs::read_to_string(&loader_file)
                .await
                .map_err(|e| format!("Failed to read index-loader.js: {e}"))?;
            let parsed = parse_index_loader_module_paths(&source, &state.config.public_dir)?;
            if let Ok(mut guard) = state.bundle_cache.lock() {
                guard.module_paths = Some(parsed.clone());
            }
            parsed
        }
    };

    if let Ok(guard) = state.bundle_cache.lock()
        && let Some(cached) = &guard.cached
        && cached.checked_at.elapsed() < INDEX_BUNDLE_STAT_THROTTLE
    {
        return Ok(cached.clone());
    }

    let mut mtime_max_ms: u128 = 0;
    for path in &paths {
        let meta = tokio::fs::metadata(path)
            .await
            .map_err(|e| format!("Failed to stat {}: {e}", path.display()))?;
        if let Ok(mtime) = meta.modified()
            && let Ok(dur) = mtime.duration_since(UNIX_EPOCH)
        {
            let ms = dur.as_millis();
            if ms > mtime_max_ms {
                mtime_max_ms = ms;
            }
        }
    }

    let now = Instant::now();
    if let Ok(mut guard) = state.bundle_cache.lock()
        && let Some(cached) = &mut guard.cached
        && cached.mtime_max_ms == mtime_max_ms
    {
        cached.checked_at = now;
        return Ok(cached.clone());
    }

    let mut combined = Vec::new();
    for (idx, path) in paths.iter().enumerate() {
        if idx > 0 {
            combined.extend_from_slice(b";\n");
        }
        let chunk = tokio::fs::read(path)
            .await
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        combined.extend_from_slice(&chunk);
    }

    let mut hasher = Sha1::new();
    hasher.update(&combined);
    let etag = format!("\"{}\"", hex::encode(hasher.finalize()));
    let bundle = IndexModuleBundle {
        bytes: Bytes::from(combined),
        etag,
        mtime_max_ms,
        checked_at: Instant::now(),
    };
    if let Ok(mut guard) = state.bundle_cache.lock() {
        guard.cached = Some(bundle.clone());
    }
    Ok(bundle)
}
