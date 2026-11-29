//! HLS stream validation, safe local proxy rewriting, Range buffer responses, and ffmpeg transcoding.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use bytes::Bytes;
use futures::StreamExt;
use regex::Regex;
use sha1::{Digest, Sha1};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{broadcast, mpsc};
use url::Url;

use crate::http_util::now_millis;
use crate::ssrf::{
    SafeFetchError, audio_proxy_headers_for, fetch_safe_redirect_url, is_safe_public_host_and_url,
    is_safe_public_http_url,
};
use crate::state::{AppState, HLS_CACHE_MAX_BYTES, HLS_CACHE_MAX_ENTRIES, HlsProxySession};

pub const AUDIO_CONNECT_TIMEOUT: Duration = Duration::from_millis(18_000);
pub const AUDIO_CHUNK_TIMEOUT: Duration = Duration::from_millis(15_000);
pub const HLS_STARTUP_TIMEOUT: Duration = Duration::from_millis(18_000);
pub const HLS_IDLE_TIMEOUT: Duration = Duration::from_millis(25_000);
pub const MAX_HLS_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

static HLS_TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);
static ACTIVE_FFMPEG_PIDS: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();

fn active_ffmpeg_pids() -> &'static Mutex<HashSet<u32>> {
    ACTIVE_FFMPEG_PIDS.get_or_init(|| Mutex::new(HashSet::new()))
}

struct FfmpegPidGuard(Option<u32>);

impl FfmpegPidGuard {
    fn track(child: &tokio::process::Child) -> Self {
        let pid = child.id();
        if let Some(p) = pid
            && let Ok(mut guard) = active_ffmpeg_pids().lock()
        {
            guard.insert(p);
        }
        Self(pid)
    }
}

impl Drop for FfmpegPidGuard {
    fn drop(&mut self) {
        if let Some(p) = self.0.take()
            && let Ok(mut guard) = active_ffmpeg_pids().lock()
        {
            guard.remove(&p);
        }
    }
}

/// Forcefully terminates all tracked in-flight HLS `ffmpeg` child processes (used on app shutdown/restart).
pub fn kill_all_active_ffmpeg() -> usize {
    let pids: Vec<u32> = match active_ffmpeg_pids().lock() {
        Ok(mut guard) => guard.drain().collect(),
        Err(poisoned) => poisoned.into_inner().drain().collect(),
    };
    let mut killed = 0usize;
    for pid in pids {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut cmd = std::process::Command::new("taskkill");
            cmd.args(["/F", "/T", "/PID", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000);
            if cmd.status().map(|s| s.success()).unwrap_or(false) {
                killed += 1;
            }
        }
        #[cfg(not(windows))]
        {
            let ok = std::process::Command::new("kill")
                .args(["-9", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                killed += 1;
            }
        }
    }
    killed
}

#[derive(Debug)]
pub struct HlsError {
    pub code: &'static str,
    pub status_code: u16,
    pub message: String,
}

impl From<SafeFetchError> for HlsError {
    fn from(err: SafeFetchError) -> Self {
        Self {
            code: err.code,
            status_code: err.status_code,
            message: err.message,
        }
    }
}

pub fn resolve_ffmpeg_binary(config_ffmpeg: Option<&str>, root_dir: &Path) -> String {
    if let Some(custom) = config_ffmpeg.map(str::trim).filter(|s| !s.is_empty())
        && Path::new(custom).exists()
    {
        return custom.to_string();
    }
    if let Ok(env_custom) = std::env::var("MINERADIO_FFMPEG_PATH") {
        let trimmed = env_custom.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            return trimmed.to_string();
        }
    }
    if let Ok(env_custom) = std::env::var("FFMPEG_PATH") {
        let trimmed = env_custom.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            return trimmed.to_string();
        }
    }
    let exe_name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(dir) = current_exe.parent()
    {
        let beside_exec = dir.join(exe_name);
        if beside_exec.exists() {
            return beside_exec.to_string_lossy().into_owned();
        }
    }
    let local_bin: PathBuf = root_dir.join("bin").join(exe_name);
    if local_bin.exists() {
        return local_bin.to_string_lossy().into_owned();
    }
    let node_static = root_dir
        .join("node_modules")
        .join("ffmpeg-static")
        .join(exe_name);
    if node_static.exists() {
        return node_static.to_string_lossy().into_owned();
    }
    "ffmpeg".to_string()
}

pub fn is_hls_stream_request(audio_url: &str, protocol_param: &str) -> bool {
    if protocol_param.eq_ignore_ascii_case("hls") {
        return true;
    }
    let re = Regex::new(r"(?i)\.m3u8(?:$|[?#])").expect("valid m3u8 regex");
    if let Ok(u) = Url::parse(audio_url) {
        return re.is_match(u.path());
    }
    re.is_match(audio_url)
}

pub fn get_cached_hls_audio(state: &AppState, cache_key: &str) -> Option<Bytes> {
    if cache_key.is_empty() {
        return None;
    }
    let mut cache = state.hls_cache.lock().ok()?;
    let bytes = cache.entries.get(cache_key)?.clone();
    if let Some(pos) = cache.order.iter().position(|k| k == cache_key) {
        cache.order.remove(pos);
    }
    cache.order.push_back(cache_key.to_string());
    Some(bytes)
}

pub fn set_cached_hls_audio(state: &AppState, cache_key: &str, buffer: Bytes) {
    if cache_key.is_empty() || buffer.is_empty() || buffer.len() > HLS_CACHE_MAX_BYTES {
        return;
    }
    let Ok(mut cache) = state.hls_cache.lock() else {
        return;
    };
    if let Some(prev) = cache.entries.remove(cache_key) {
        cache.total_bytes = cache.total_bytes.saturating_sub(prev.len());
    }
    if let Some(pos) = cache.order.iter().position(|k| k == cache_key) {
        cache.order.remove(pos);
    }
    while cache.entries.len() >= HLS_CACHE_MAX_ENTRIES
        || (cache.total_bytes.saturating_add(buffer.len()) > HLS_CACHE_MAX_BYTES
            && !cache.entries.is_empty())
    {
        if let Some(oldest_key) = cache.order.pop_front() {
            if let Some(oldest) = cache.entries.remove(&oldest_key) {
                cache.total_bytes = cache.total_bytes.saturating_sub(oldest.len());
            }
        } else {
            break;
        }
    }
    cache.total_bytes = cache.total_bytes.saturating_add(buffer.len());
    cache.entries.insert(cache_key.to_string(), buffer);
    cache.order.push_back(cache_key.to_string());
}

fn build_audio_base_headers(content_type: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let ct = if content_type.is_empty() {
        "audio/mpeg"
    } else {
        content_type
    };
    if let Ok(val) = HeaderValue::from_str(ct) {
        headers.insert(header::CONTENT_TYPE, val);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers
}

/// Sends an in-memory audio buffer with `200`, `206 Partial Content`, or `416 Range Not Satisfiable`.
pub fn send_audio_buffer(
    buffer: Bytes,
    content_type: &str,
    range_header: Option<&str>,
) -> Response {
    let total = buffer.len();
    let mut headers = build_audio_base_headers(content_type);
    let trimmed_range = range_header.map(str::trim).unwrap_or("");
    if trimmed_range.is_empty() {
        if let Ok(len_val) = HeaderValue::from_str(&total.to_string()) {
            headers.insert(header::CONTENT_LENGTH, len_val);
        }
        let mut resp = Response::new(Body::from(buffer));
        *resp.status_mut() = StatusCode::OK;
        *resp.headers_mut() = headers;
        return resp;
    }

    let range_re = Regex::new(r"(?i)^bytes=(\d*)-(\d*)$").expect("valid range regex");
    let Some(caps) = range_re.captures(trimmed_range) else {
        if let Ok(len_val) = HeaderValue::from_str(&total.to_string()) {
            headers.insert(header::CONTENT_LENGTH, len_val);
        }
        let mut resp = Response::new(Body::from(buffer));
        *resp.status_mut() = StatusCode::OK;
        *resp.headers_mut() = headers;
        return resp;
    };
    let start_str = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let end_str = caps.get(2).map(|m| m.as_str()).unwrap_or("");
    if start_str.is_empty() && end_str.is_empty() {
        if let Ok(len_val) = HeaderValue::from_str(&total.to_string()) {
            headers.insert(header::CONTENT_LENGTH, len_val);
        }
        let mut resp = Response::new(Body::from(buffer));
        *resp.status_mut() = StatusCode::OK;
        *resp.headers_mut() = headers;
        return resp;
    }

    let range_not_satisfiable = |mut h: HeaderMap| {
        if let Ok(cr) = HeaderValue::from_str(&format!("bytes */{total}")) {
            h.insert(header::CONTENT_RANGE, cr);
        }
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
        *resp.headers_mut() = h;
        resp
    };

    let (start, end) = if start_str.is_empty() {
        let Ok(suffix) = end_str.parse::<usize>() else {
            return range_not_satisfiable(headers);
        };
        if suffix == 0 || total == 0 {
            return range_not_satisfiable(headers);
        }
        (total.saturating_sub(suffix), total - 1)
    } else {
        let Ok(s) = start_str.parse::<usize>() else {
            return range_not_satisfiable(headers);
        };
        if total == 0 || s >= total {
            return range_not_satisfiable(headers);
        }
        let e = if !end_str.is_empty() {
            let Ok(parsed_end) = end_str.parse::<usize>() else {
                return range_not_satisfiable(headers);
            };
            parsed_end.min(total - 1)
        } else {
            total - 1
        };
        if e < s {
            return range_not_satisfiable(headers);
        }
        (s, e)
    };

    let slice = buffer.slice(start..=end);
    if let Ok(len_val) = HeaderValue::from_str(&slice.len().to_string()) {
        headers.insert(header::CONTENT_LENGTH, len_val);
    }
    if let Ok(cr_val) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
        headers.insert(header::CONTENT_RANGE, cr_val);
    }
    let mut resp = Response::new(Body::from(slice));
    *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
    *resp.headers_mut() = headers;
    resp
}

pub fn is_hls_manifest_response(target_url: &str, content_type: &str, body_text: &str) -> bool {
    let ct = content_type.to_lowercase();
    if ct.contains("mpegurl") || ct.contains("x-mpegurl") {
        return true;
    }
    let re_m3u8 = Regex::new(r"(?i)\.m3u8(?:$|[?#])").expect("valid m3u8 regex");
    if let Ok(u) = Url::parse(target_url)
        && re_m3u8.is_match(u.path())
    {
        return true;
    }
    let re_extm3u = Regex::new(r"(?m)^\s*#EXTM3U\b").expect("valid EXTM3U regex");
    re_extm3u.is_match(body_text)
}

fn hls_tag_uri_re() -> Regex {
    Regex::new(
        r"(?i)^#EXT-X-(?:KEY|MAP|MEDIA|I-FRAME-STREAM-INF|SESSION-KEY|PART|PRELOAD-HINT|RENDITION-REPORT)\b",
    )
    .expect("valid HLS tag regex")
}

fn uri_attr_re() -> Regex {
    Regex::new(r#"(?i)URI="([^"]+)""#).expect("valid URI attr regex")
}

fn infer_safe_hls_ext(
    resolved_url: &str,
    is_manifest: bool,
    is_key: bool,
    manifest_has_fmp4: bool,
) -> &'static str {
    if is_manifest {
        return "m3u8";
    }
    if is_key {
        return "key";
    }
    if let Ok(u) = Url::parse(resolved_url)
        && let Some(last_seg) = u.path().rsplit('/').next()
        && let Some((_, raw_ext)) = last_seg.rsplit_once('.')
    {
        match raw_ext.to_ascii_lowercase().as_str() {
            "m3u8" => return "m3u8",
            "m4s" => return "m4s",
            "mp4" => return "mp4",
            "m4a" => return "m4a",
            "m4v" => return "m4v",
            "ts" => return "ts",
            "aac" => return "aac",
            "mp3" => return "mp3",
            "ogg" => return "ogg",
            "oga" => return "oga",
            "ogv" => return "ogv",
            "flac" => return "flac",
            "wav" => return "wav",
            "cmfa" => return "cmfa",
            "cmfv" => return "cmfv",
            "fmp4" => return "fmp4",
            "ac3" => return "ac3",
            "eac3" => return "eac3",
            "ec3" => return "ec3",
            "mpeg" => return "mpeg",
            "mpg" => return "mpg",
            "mov" => return "mov",
            "mkv" => return "mkv",
            "vtt" => return "vtt",
            "webvtt" => return "webvtt",
            // FFmpeg 8 default allowed_segment_extensions includes ogg, not opus/webm.
            "opus" | "webm" => return "ogg",
            _ => {}
        }
    }
    if manifest_has_fmp4 { "m4s" } else { "ts" }
}

fn register_hls_session_url(
    session: &Arc<Mutex<HlsProxySession>>,
    proxy_origin: &str,
    token: &str,
    resolved_url: &str,
    ext: &str,
) -> Result<String, HlsError> {
    let mut guard = session.lock().map_err(|_| HlsError {
        code: "LOCK_POISONED",
        status_code: 500,
        message: "HLS session lock poisoned".to_string(),
    })?;
    let id = guard.next_id;
    guard.next_id = guard.next_id.saturating_add(1);
    let safe_ext = if ext.is_empty() { "ts" } else { ext };
    let seg_key = format!("{id}.{safe_ext}");
    guard
        .url_map
        .insert(seg_key.clone(), resolved_url.to_string());
    let clean_origin = proxy_origin.trim_end_matches('/');
    let enc_token = url::form_urlencoded::byte_serialize(token.as_bytes()).collect::<String>();
    Ok(format!("{clean_origin}/hls/{enc_token}/{seg_key}"))
}

fn rewrite_hls_manifest_with_mapper<F>(
    manifest_text: &str,
    base_url: &str,
    mut map_uri: F,
) -> Result<String, HlsError>
where
    F: FnMut(&str, bool, bool) -> Result<String, HlsError>,
{
    let parsed_base = Url::parse(base_url).map_err(|_| HlsError {
        code: "SSRF_BLOCKED",
        status_code: 403,
        message: "BLOCKED_UNSAFE_HLS_MANIFEST_URI".to_string(),
    })?;
    let mut validate_and_map =
        |raw_uri: &str, is_manifest: bool, is_key: bool| -> Result<String, HlsError> {
            let resolved = parsed_base
                .join(raw_uri)
                .map(|u| u.to_string())
                .map_err(|_| HlsError {
                    code: "SSRF_BLOCKED",
                    status_code: 403,
                    message: "BLOCKED_UNSAFE_HLS_MANIFEST_URI".to_string(),
                })?;
            if !is_safe_public_http_url(&resolved) {
                return Err(HlsError {
                    code: "SSRF_BLOCKED",
                    status_code: 403,
                    message: "BLOCKED_UNSAFE_HLS_MANIFEST_URI".to_string(),
                });
            }
            map_uri(&resolved, is_manifest, is_key)
        };

    let tag_re = hls_tag_uri_re();
    let attr_re = uri_attr_re();
    let m3u8_re = Regex::new(r"(?i)\.m3u8(?:$|[?#])").expect("valid m3u8 regex");
    let mut out_lines = Vec::new();
    let mut next_line_is_manifest = false;
    for raw_line in manifest_text.split('\n').map(|s| s.trim_end_matches('\r')) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            out_lines.push(raw_line.to_string());
            continue;
        }
        if !trimmed.starts_with('#') {
            let is_manifest = next_line_is_manifest || m3u8_re.is_match(trimmed);
            next_line_is_manifest = false;
            out_lines.push(validate_and_map(trimmed, is_manifest, false)?);
            continue;
        }
        if trimmed
            .to_ascii_uppercase()
            .starts_with("#EXT-X-STREAM-INF")
        {
            next_line_is_manifest = true;
            out_lines.push(raw_line.to_string());
            continue;
        }
        next_line_is_manifest = false;
        if tag_re.is_match(trimmed) {
            let upper = trimmed.to_ascii_uppercase();
            let is_key_tag =
                upper.starts_with("#EXT-X-KEY") || upper.starts_with("#EXT-X-SESSION-KEY");
            let is_manifest_tag =
                upper.starts_with("#EXT-X-MEDIA") || upper.starts_with("#EXT-X-I-FRAME-STREAM-INF");
            let mut err_opt: Option<HlsError> = None;
            let rewritten = attr_re.replace_all(trimmed, |caps: &regex::Captures| {
                let uri_val = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                let is_m = is_manifest_tag || (!is_key_tag && m3u8_re.is_match(uri_val));
                match validate_and_map(uri_val, is_m, is_key_tag) {
                    Ok(u) => format!(r#"URI="{u}""#),
                    Err(e) => {
                        err_opt = Some(e);
                        String::new()
                    }
                }
            });
            if let Some(err) = err_opt {
                return Err(err);
            }
            out_lines.push(rewritten.into_owned());
            continue;
        }
        out_lines.push(raw_line.to_string());
    }
    Ok(out_lines.join("\n"))
}

pub fn rewrite_hls_manifest_for_proxy(
    manifest_text: &str,
    base_url: &str,
    proxy_origin: &str,
    token: &str,
) -> Result<String, HlsError> {
    let enc_token = url::form_urlencoded::byte_serialize(token.as_bytes()).collect::<String>();
    rewrite_hls_manifest_with_mapper(manifest_text, base_url, |resolved, _, _| {
        let enc_url = url::form_urlencoded::byte_serialize(resolved.as_bytes()).collect::<String>();
        Ok(format!("{proxy_origin}/hls?token={enc_token}&u={enc_url}"))
    })
}

pub fn rewrite_hls_manifest_for_session(
    manifest_text: &str,
    base_url: &str,
    proxy_origin: &str,
    token: &str,
    session: &Arc<Mutex<HlsProxySession>>,
) -> Result<String, HlsError> {
    let manifest_has_fmp4 = manifest_text.to_ascii_uppercase().contains("#EXT-X-MAP");
    rewrite_hls_manifest_with_mapper(manifest_text, base_url, |resolved, is_manifest, is_key| {
        let ext = infer_safe_hls_ext(resolved, is_manifest, is_key, manifest_has_fmp4);
        register_hls_session_url(session, proxy_origin, token, resolved, ext)
    })
}

async fn read_bounded_text_response(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<String, HlsError> {
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::new();
    while let Some(item) = tokio::time::timeout(AUDIO_CHUNK_TIMEOUT, stream.next())
        .await
        .map_err(|_| HlsError {
            code: "HLS_MANIFEST_TIMEOUT",
            status_code: 504,
            message: "HLS manifest read timeout".to_string(),
        })?
    {
        let chunk = item.map_err(|e| HlsError {
            code: "HLS_MANIFEST_FETCH_FAILED",
            status_code: 502,
            message: e.to_string(),
        })?;
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(HlsError {
                code: "HLS_MANIFEST_TOO_LARGE",
                status_code: 502,
                message: "HLS_MANIFEST_TOO_LARGE".to_string(),
            });
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

pub async fn validate_hls_manifest_safety(
    state: &AppState,
    audio_url: &str,
    preloaded_manifest_text: Option<&str>,
) -> Result<(String, String), HlsError> {
    let (final_url, manifest_text) = if let Some(text) = preloaded_manifest_text {
        (audio_url.to_string(), text.to_string())
    } else {
        let (resp, final_u) = fetch_safe_redirect_url(
            &state.http_no_redirect,
            audio_url,
            |u| audio_proxy_headers_for(u, ""),
            Duration::from_millis(10_000),
            5,
        )
        .await?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            return Err(HlsError {
                code: "HLS_MANIFEST_FETCH_FAILED",
                status_code: 502,
                message: format!("HLS_MANIFEST_HTTP_{status}"),
            });
        }
        let text = read_bounded_text_response(resp, MAX_HLS_MANIFEST_BYTES).await?;
        (final_u, text)
    };

    let tag_re = hls_tag_uri_re();
    let attr_re = uri_attr_re();
    let mut candidate_uris = Vec::new();
    for raw_line in manifest_text.split('\n').map(|s| s.trim_end_matches('\r')) {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('#') {
            candidate_uris.push(line.to_string());
            continue;
        }
        if tag_re.is_match(line) {
            for caps in attr_re.captures_iter(line) {
                if let Some(m) = caps.get(1)
                    && !m.as_str().is_empty()
                {
                    candidate_uris.push(m.as_str().trim().to_string());
                }
            }
        }
    }

    let base = Url::parse(&final_url).map_err(|_| HlsError {
        code: "SSRF_BLOCKED",
        status_code: 403,
        message: "BLOCKED_UNSAFE_HLS_MANIFEST_URI".to_string(),
    })?;
    let mut per_manifest_host_safety: HashMap<String, bool> = HashMap::new();
    for raw_uri in candidate_uris {
        let resolved = base
            .join(&raw_uri)
            .map(|u| u.to_string())
            .map_err(|_| HlsError {
                code: "SSRF_BLOCKED",
                status_code: 403,
                message: "BLOCKED_UNSAFE_HLS_MANIFEST_URI".to_string(),
            })?;
        if !is_safe_public_http_url(&resolved) {
            return Err(HlsError {
                code: "SSRF_BLOCKED",
                status_code: 403,
                message: "BLOCKED_UNSAFE_HLS_MANIFEST_URI".to_string(),
            });
        }
        let host = Url::parse(&resolved)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default()
            .to_lowercase()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim_end_matches('.')
            .to_string();
        let host_safe = if let Some(cached) = per_manifest_host_safety.get(&host) {
            *cached
        } else {
            let safe = is_safe_public_host_and_url(&resolved).await;
            per_manifest_host_safety.insert(host, safe);
            safe
        };
        if !host_safe {
            return Err(HlsError {
                code: "SSRF_BLOCKED",
                status_code: 403,
                message: "BLOCKED_UNSAFE_HLS_MANIFEST_URI".to_string(),
            });
        }
    }

    Ok((final_url, manifest_text))
}

async fn ensure_hls_safe_proxy_server(state: &Arc<AppState>) -> Result<String, HlsError> {
    let state_clone = Arc::clone(state);
    state
        .hls_proxy_origin
        .get_or_try_init(|| async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(|e| HlsError {
                    code: "HLS_PROXY_BIND_FAILED",
                    status_code: 502,
                    message: e.to_string(),
                })?;
            let addr = listener.local_addr().map_err(|e| HlsError {
                code: "HLS_PROXY_ADDR_FAILED",
                status_code: 502,
                message: e.to_string(),
            })?;
            let origin = format!("http://127.0.0.1:{}", addr.port());
            let app = Router::new()
                .route("/hls", get(hls_proxy_handler))
                .route("/hls/{token}/{seg}", get(hls_proxy_path_handler))
                .with_state(state_clone);
            tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            Ok(origin)
        })
        .await
        .cloned()
}

fn plain_response(status: StatusCode, ct: &str, body: Body) -> Response {
    let mut headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(ct) {
        headers.insert(header::CONTENT_TYPE, v);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let mut resp = Response::new(body);
    *resp.status_mut() = status;
    *resp.headers_mut() = headers;
    resp
}

fn record_session_blocked(session: &Arc<Mutex<HlsProxySession>>, msg: &str) {
    if let Ok(mut guard) = session.try_lock() {
        guard.blocked_error = Some(msg.to_string());
    }
}

async fn hls_proxy_path_handler(
    State(state): State<Arc<AppState>>,
    AxumPath((token, seg)): AxumPath<(String, String)>,
) -> Response {
    let session_opt = state
        .hls_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(token.as_str()).cloned());
    let Some(session) = session_opt else {
        return plain_response(
            StatusCode::FORBIDDEN,
            "text/plain; charset=utf-8",
            Body::from("Forbidden"),
        );
    };
    let target_url = session
        .lock()
        .ok()
        .and_then(|guard| guard.url_map.get(seg.as_str()).cloned())
        .unwrap_or_default();
    if target_url.is_empty() {
        return plain_response(
            StatusCode::FORBIDDEN,
            "text/plain; charset=utf-8",
            Body::from("Forbidden"),
        );
    }
    serve_hls_proxy_target(state, session, &token, &target_url).await
}

async fn hls_proxy_handler(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let token = params.get("token").map(String::as_str).unwrap_or("");
    let target_url = params.get("u").map(String::as_str).unwrap_or("");
    let session_opt = state
        .hls_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(token).cloned());
    let Some(session) = session_opt else {
        return plain_response(
            StatusCode::FORBIDDEN,
            "text/plain; charset=utf-8",
            Body::from("Forbidden"),
        );
    };
    if target_url.is_empty() {
        return plain_response(
            StatusCode::FORBIDDEN,
            "text/plain; charset=utf-8",
            Body::from("Forbidden"),
        );
    }
    serve_hls_proxy_target(state, session, token, target_url).await
}

async fn serve_hls_proxy_target(
    state: Arc<AppState>,
    session: Arc<Mutex<HlsProxySession>>,
    token: &str,
    target_url: &str,
) -> Response {
    let (resp, final_url) = match fetch_safe_redirect_url(
        &state.http_no_redirect,
        target_url,
        |u| audio_proxy_headers_for(u, ""),
        Duration::from_millis(12_000),
        5,
    )
    .await
    {
        Ok(ok) => ok,
        Err(err) => {
            if err.code == "SSRF_BLOCKED" {
                record_session_blocked(&session, &err.message);
            }
            let st = StatusCode::from_u16(err.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
            return plain_response(st, "text/plain; charset=utf-8", Body::from(err.message));
        }
    };

    if !resp.status().is_success() {
        let st = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        return plain_response(
            st,
            "text/plain; charset=utf-8",
            Body::from("Upstream error"),
        );
    }

    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let proxy_origin = state
        .hls_proxy_origin
        .get()
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1".to_string());

    if is_hls_manifest_response(&final_url, &ct, "") {
        let text = match read_bounded_text_response(resp, MAX_HLS_MANIFEST_BYTES).await {
            Ok(t) => t,
            Err(e) => {
                let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
                return plain_response(st, "text/plain; charset=utf-8", Body::from(e.message));
            }
        };
        if let Err(e) = validate_hls_manifest_safety(&state, &final_url, Some(&text)).await {
            if e.code == "SSRF_BLOCKED" {
                record_session_blocked(&session, &e.message);
            }
            let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
            return plain_response(st, "text/plain; charset=utf-8", Body::from(e.message));
        }
        return match rewrite_hls_manifest_for_session(
            &text,
            &final_url,
            &proxy_origin,
            token,
            &session,
        ) {
            Ok(rewritten) => plain_response(
                StatusCode::OK,
                "application/vnd.apple.mpegurl",
                Body::from(rewritten),
            ),
            Err(e) => {
                if e.code == "SSRF_BLOCKED" {
                    record_session_blocked(&session, &e.message);
                }
                let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::FORBIDDEN);
                plain_response(st, "text/plain; charset=utf-8", Body::from(e.message))
            }
        };
    }

    let mut stream = resp.bytes_stream();
    let first_chunk = match tokio::time::timeout(AUDIO_CHUNK_TIMEOUT, stream.next()).await {
        Ok(Some(Ok(chunk))) => chunk,
        Ok(None) => {
            let resp_ct = if ct.is_empty() {
                "application/octet-stream"
            } else {
                ct.as_str()
            };
            return plain_response(StatusCode::OK, resp_ct, Body::empty());
        }
        Ok(Some(Err(e))) => {
            return plain_response(
                StatusCode::BAD_GATEWAY,
                "text/plain; charset=utf-8",
                Body::from(e.to_string()),
            );
        }
        Err(_) => {
            return plain_response(
                StatusCode::GATEWAY_TIMEOUT,
                "text/plain; charset=utf-8",
                Body::from("Audio upstream timeout"),
            );
        }
    };

    let head_len = first_chunk.len().min(512);
    let head_text = String::from_utf8_lossy(&first_chunk[..head_len]);
    if is_hls_manifest_response(&final_url, &ct, &head_text) {
        let mut all = first_chunk.to_vec();
        while let Some(next_item) = tokio::time::timeout(AUDIO_CHUNK_TIMEOUT, stream.next())
            .await
            .ok()
            .flatten()
        {
            let Ok(chunk) = next_item else {
                return plain_response(
                    StatusCode::BAD_GATEWAY,
                    "text/plain; charset=utf-8",
                    Body::from("Upstream manifest stream error"),
                );
            };
            if all.len().saturating_add(chunk.len()) > MAX_HLS_MANIFEST_BYTES {
                return plain_response(
                    StatusCode::BAD_GATEWAY,
                    "text/plain; charset=utf-8",
                    Body::from("HLS_MANIFEST_TOO_LARGE"),
                );
            }
            all.extend_from_slice(&chunk);
        }
        let full_text = String::from_utf8_lossy(&all).into_owned();
        if let Err(e) = validate_hls_manifest_safety(&state, &final_url, Some(&full_text)).await {
            if e.code == "SSRF_BLOCKED" {
                record_session_blocked(&session, &e.message);
            }
            let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
            return plain_response(st, "text/plain; charset=utf-8", Body::from(e.message));
        }
        return match rewrite_hls_manifest_for_session(
            &full_text,
            &final_url,
            &proxy_origin,
            token,
            &session,
        ) {
            Ok(rewritten) => plain_response(
                StatusCode::OK,
                "application/vnd.apple.mpegurl",
                Body::from(rewritten),
            ),
            Err(e) => {
                if e.code == "SSRF_BLOCKED" {
                    record_session_blocked(&session, &e.message);
                }
                let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::FORBIDDEN);
                plain_response(st, "text/plain; charset=utf-8", Body::from(e.message))
            }
        };
    }

    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    tokio::spawn(async move {
        if tx.send(Ok(first_chunk)).await.is_err() {
            return;
        }
        while let Ok(Some(item)) = tokio::time::timeout(AUDIO_CHUNK_TIMEOUT, stream.next()).await {
            match item {
                Ok(c) => {
                    if tx.send(Ok(c)).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(std::io::Error::other(e.to_string()))).await;
                    break;
                }
            }
        }
    });
    let resp_ct = if ct.is_empty() {
        "application/octet-stream"
    } else {
        ct.as_str()
    };
    let body_stream = tokio_stream_wrapper(rx);
    plain_response(StatusCode::OK, resp_ct, Body::from_stream(body_stream))
}

fn tokio_stream_wrapper(
    mut rx: mpsc::Receiver<Result<Bytes, std::io::Error>>,
) -> impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send {
    futures::stream::poll_fn(move |cx| rx.poll_recv(cx))
}

fn spawn_hls_ffmpeg_child(
    ffmpeg_bin: &str,
    args: &[String],
) -> std::io::Result<tokio::process::Child> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.spawn()
}

pub fn build_hls_ffmpeg_args(manifest_url: &str) -> Vec<String> {
    [
        "-hide_banner",
        "-loglevel",
        "error",
        "-protocol_whitelist",
        "http,tcp,crypto,data",
        "-rw_timeout",
        "15000000",
        "-reconnect",
        "1",
        "-reconnect_streamed",
        "1",
        "-reconnect_delay_max",
        "2",
        "-allowed_extensions",
        "ALL",
        "-i",
        manifest_url,
        "-vn",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "192k",
        "-f",
        "mp3",
        "pipe:1",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

async fn create_hls_proxy_session_url(
    state: &Arc<AppState>,
    final_manifest_url: &str,
) -> Result<(String, Arc<Mutex<HlsProxySession>>, String), HlsError> {
    let proxy_origin = ensure_hls_safe_proxy_server(state).await?;
    let seq = HLS_TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha1::new();
    hasher.update(now_millis().to_le_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(final_manifest_url.as_bytes());
    let token = hex::encode(&hasher.finalize()[..16]);
    let session = Arc::new(Mutex::new(HlsProxySession::default()));
    let local_manifest_url =
        register_hls_session_url(&session, &proxy_origin, &token, final_manifest_url, "m3u8")?;
    if let Ok(mut guard) = state.hls_sessions.lock() {
        let now = Instant::now();
        guard.retain(|_, s| {
            s.lock()
                .map(|inner| now.saturating_duration_since(inner.created_at) < Duration::from_secs(600))
                .unwrap_or(false)
        });
        if guard.len() >= 16
            && let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, s)| s.lock().map(|g| g.created_at).unwrap_or(now))
                .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_key);
        }
        guard.insert(token.clone(), Arc::clone(&session));
    }
    Ok((token, session, local_manifest_url))
}

fn remove_hls_session(state: &AppState, token: &str) {
    if let Ok(mut guard) = state.hls_sessions.lock() {
        guard.remove(token);
    }
}

async fn transcode_hls_to_buffer(
    state: &Arc<AppState>,
    final_manifest_url: &str,
    cache_key: &str,
) -> Result<Bytes, HlsError> {
    let inflight_key = if cache_key.is_empty() {
        final_manifest_url.to_string()
    } else {
        cache_key.to_string()
    };

    let existing_rx = {
        let mut inflight = state.hls_inflight.lock().map_err(|_| HlsError {
            code: "LOCK_POISONED",
            status_code: 500,
            message: "HLS inflight lock poisoned".to_string(),
        })?;
        if let Some(tx) = inflight.get(&inflight_key) {
            Some(tx.subscribe())
        } else {
            let (tx, _) = broadcast::channel(1);
            inflight.insert(inflight_key.clone(), tx);
            None
        }
    };

    if let Some(mut rx) = existing_rx {
        return rx
            .recv()
            .await
            .map_err(|_| HlsError {
                code: "HLS_TRANSCODE_FAILED",
                status_code: 502,
                message: "HLS transcode channel closed".to_string(),
            })?
            .map_err(|msg| HlsError {
                code: if msg.contains("BLOCKED_UNSAFE") {
                    "SSRF_BLOCKED"
                } else {
                    "HLS_TRANSCODE_FAILED"
                },
                status_code: if msg.contains("BLOCKED_UNSAFE") {
                    403
                } else {
                    502
                },
                message: msg,
            });
    }

    let res = run_transcode_hls_to_buffer_inner(state, final_manifest_url, &inflight_key).await;
    if let Ok(mut inflight) = state.hls_inflight.lock()
        && let Some(tx) = inflight.remove(&inflight_key)
    {
        let payload = res
            .as_ref()
            .map(Clone::clone)
            .map_err(|e| e.message.clone());
        let _ = tx.send(payload);
    }
    res
}

async fn run_transcode_hls_to_buffer_inner(
    state: &Arc<AppState>,
    final_manifest_url: &str,
    inflight_key: &str,
) -> Result<Bytes, HlsError> {
    let (token, session, local_manifest_url) =
        create_hls_proxy_session_url(state, final_manifest_url).await?;
    let ffmpeg_bin =
        resolve_ffmpeg_binary(state.config.ffmpeg_path.as_deref(), &state.config.root_dir);
    let args = build_hls_ffmpeg_args(&local_manifest_url);

    let mut child = spawn_hls_ffmpeg_child(&ffmpeg_bin, &args).map_err(|e| {
        remove_hls_session(state, &token);
        HlsError {
            code: "HLS_FFMPEG_UNAVAILABLE",
            status_code: 502,
            message: e.to_string(),
        }
    })?;
    let _pid_guard = FfmpegPidGuard::track(&child);

    let mut stdout = child.stdout.take().ok_or_else(|| HlsError {
        code: "HLS_FFMPEG_PIPE_MISSING",
        status_code: 502,
        message: "ffmpeg stdout missing".to_string(),
    })?;
    let stderr_handle = child.stderr.take().map(|mut err_pipe| {
        tokio::spawn(async move {
            let mut tail = String::new();
            let mut buf = [0u8; 2048];
            while let Ok(n) = err_pipe.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                tail.push_str(&String::from_utf8_lossy(&buf[..n]));
                if tail.len() > 2048 {
                    let start = tail.len() - 2048;
                    tail = tail[start..].to_string();
                }
            }
            tail
        })
    });

    let mut out = Vec::new();
    let mut chunk_buf = [0u8; 32 * 1024];
    let mut first = true;
    loop {
        let timeout = if first {
            HLS_STARTUP_TIMEOUT
        } else {
            HLS_IDLE_TIMEOUT
        };
        let read_res = tokio::time::timeout(timeout, stdout.read(&mut chunk_buf)).await;
        let n = match read_res {
            Ok(Ok(n)) => n,
            Ok(Err(e)) => {
                let _ = child.kill().await;
                remove_hls_session(state, &token);
                return Err(HlsError {
                    code: "HLS_TRANSCODE_FAILED",
                    status_code: 502,
                    message: e.to_string(),
                });
            }
            Err(_) => {
                let _ = child.kill().await;
                remove_hls_session(state, &token);
                let msg = if first {
                    "HLS stream startup timeout"
                } else {
                    "HLS transcode idle timeout"
                };
                return Err(HlsError {
                    code: "HLS_TIMEOUT",
                    status_code: if first { 504 } else { 502 },
                    message: msg.to_string(),
                });
            }
        };
        if n == 0 {
            break;
        }
        first = false;
        if out.len().saturating_add(n) > HLS_CACHE_MAX_BYTES {
            let _ = child.kill().await;
            remove_hls_session(state, &token);
            return Err(HlsError {
                code: "HLS_BUFFER_LIMIT",
                status_code: 502,
                message: "HLS buffer limit exceeded".to_string(),
            });
        }
        out.extend_from_slice(&chunk_buf[..n]);
    }

    let status = child.wait().await.map_err(|e| HlsError {
        code: "HLS_TRANSCODE_FAILED",
        status_code: 502,
        message: e.to_string(),
    })?;
    remove_hls_session(state, &token);

    if let Some(blocked) = session.lock().ok().and_then(|mut g| g.blocked_error.take()) {
        return Err(HlsError {
            code: "SSRF_BLOCKED",
            status_code: 403,
            message: blocked,
        });
    }

    if status.success() && !out.is_empty() {
        let bytes = Bytes::from(out);
        set_cached_hls_audio(state, inflight_key, bytes.clone());
        return Ok(bytes);
    }

    let stderr_tail = if let Some(handle) = stderr_handle {
        handle.await.unwrap_or_default()
    } else {
        String::new()
    };
    Err(HlsError {
        code: "HLS_TRANSCODE_FAILED",
        status_code: 502,
        message: if stderr_tail.is_empty() {
            "HLS transcode failed".to_string()
        } else {
            stderr_tail
        },
    })
}

pub async fn stream_hls_via_ffmpeg(
    state: Arc<AppState>,
    audio_url: &str,
    range_header: Option<&str>,
) -> Response {
    if let Some(cached) = get_cached_hls_audio(&state, audio_url) {
        return send_audio_buffer(cached, "audio/mpeg", range_header);
    }

    let trimmed_range = range_header.map(str::trim).unwrap_or("");
    let range_start = Regex::new(r"(?i)^bytes=(\d+)-")
        .expect("valid range start regex")
        .captures(trimmed_range)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u64>().ok())
        .unwrap_or(0);
    let is_suffix = Regex::new(r"(?i)^bytes=-\d+$")
        .expect("valid suffix range regex")
        .is_match(trimmed_range);
    let is_seek_or_suffix = range_start > 0 || is_suffix;

    if is_seek_or_suffix
        && state
            .hls_inflight
            .lock()
            .map(|m| m.contains_key(audio_url))
            .unwrap_or(false)
    {
        match transcode_hls_to_buffer(&state, audio_url, audio_url).await {
            Ok(buf) => return send_audio_buffer(buf, "audio/mpeg", range_header),
            Err(e) => {
                let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
                return plain_response(st, "text/plain; charset=utf-8", Body::from(e.message));
            }
        }
    }

    let (final_manifest_url, _) = match validate_hls_manifest_safety(&state, audio_url, None).await
    {
        Ok(res) => res,
        Err(e) => {
            let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
            return plain_response(st, "text/plain; charset=utf-8", Body::from(e.message));
        }
    };

    if is_seek_or_suffix {
        match transcode_hls_to_buffer(&state, &final_manifest_url, audio_url).await {
            Ok(buf) => return send_audio_buffer(buf, "audio/mpeg", range_header),
            Err(e) => {
                let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
                return plain_response(st, "text/plain; charset=utf-8", Body::from(e.message));
            }
        }
    }

    let (token, session, local_manifest_url) =
        match create_hls_proxy_session_url(&state, &final_manifest_url).await {
            Ok(res) => res,
            Err(e) => {
                let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
                return plain_response(st, "text/plain; charset=utf-8", Body::from(e.message));
            }
        };

    let ffmpeg_bin =
        resolve_ffmpeg_binary(state.config.ffmpeg_path.as_deref(), &state.config.root_dir);
    let args = build_hls_ffmpeg_args(&local_manifest_url);
    let mut child = match spawn_hls_ffmpeg_child(&ffmpeg_bin, &args) {
        Ok(c) => c,
        Err(_) => {
            remove_hls_session(&state, &token);
            return plain_response(
                StatusCode::BAD_GATEWAY,
                "text/plain; charset=utf-8",
                Body::from("HLS ffmpeg unavailable"),
            );
        }
    };
    let pid_guard = FfmpegPidGuard::track(&child);

    let Some(mut stdout) = child.stdout.take() else {
        remove_hls_session(&state, &token);
        let _ = child.kill().await;
        return plain_response(
            StatusCode::BAD_GATEWAY,
            "text/plain; charset=utf-8",
            Body::from("HLS ffmpeg unavailable"),
        );
    };

    let stderr_handle = child.stderr.take().map(|mut err_pipe| {
        tokio::spawn(async move {
            let mut tail = String::new();
            let mut buf = [0u8; 2048];
            while let Ok(n) = err_pipe.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                tail.push_str(&String::from_utf8_lossy(&buf[..n]));
                if tail.len() > 2048 {
                    let start = tail.len() - 2048;
                    tail = tail[start..].to_string();
                }
            }
            tail
        })
    });

    let mut first_buf = vec![0u8; 32 * 1024];
    let first_n = match tokio::time::timeout(HLS_STARTUP_TIMEOUT, stdout.read(&mut first_buf)).await
    {
        Ok(Ok(n)) => n,
        Ok(Err(_)) => 0,
        Err(_) => {
            let _ = child.kill().await;
            remove_hls_session(&state, &token);
            return plain_response(
                StatusCode::GATEWAY_TIMEOUT,
                "text/plain; charset=utf-8",
                Body::from("HLS stream startup timeout"),
            );
        }
    };

    if first_n == 0 {
        let _ = child.wait().await;
        remove_hls_session(&state, &token);
        if let Some(blocked) = session.lock().ok().and_then(|mut g| g.blocked_error.take()) {
            let mut resp = plain_response(
                StatusCode::FORBIDDEN,
                "text/plain; charset=utf-8",
                Body::from(blocked),
            );
            resp.headers_mut().insert(
                header::ACCESS_CONTROL_ALLOW_ORIGIN,
                HeaderValue::from_static("*"),
            );
            return resp;
        }
        let stderr_tail = if let Some(handle) = stderr_handle {
            handle.await.unwrap_or_default()
        } else {
            String::new()
        };
        let msg = if stderr_tail.is_empty() {
            "HLS stream returned no audio".to_string()
        } else {
            stderr_tail
        };
        return plain_response(
            StatusCode::BAD_GATEWAY,
            "text/plain; charset=utf-8",
            Body::from(msg),
        );
    }

    first_buf.truncate(first_n);
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    let audio_key = audio_url.to_string();
    let state_bg = Arc::clone(&state);
    tokio::spawn(async move {
        let _pid_guard = pid_guard;
        let mut cache_buf = Vec::new();
        let mut cache_overflow = false;
        if first_buf.len() <= HLS_CACHE_MAX_BYTES {
            cache_buf.extend_from_slice(&first_buf);
        } else {
            cache_overflow = true;
        }

        if tx.send(Ok(Bytes::from(first_buf))).await.is_err() {
            let _ = child.kill().await;
            remove_hls_session(&state_bg, &token);
            return;
        }

        let mut aborted = false;
        let mut read_buf = [0u8; 32 * 1024];
        loop {
            match tokio::time::timeout(HLS_IDLE_TIMEOUT, stdout.read(&mut read_buf)).await {
                Ok(Ok(0)) => break,
                Ok(Ok(n)) => {
                    if !cache_overflow {
                        if cache_buf.len().saturating_add(n) <= HLS_CACHE_MAX_BYTES {
                            cache_buf.extend_from_slice(&read_buf[..n]);
                        } else {
                            cache_overflow = true;
                            cache_buf.clear();
                        }
                    }
                    if tx
                        .send(Ok(Bytes::copy_from_slice(&read_buf[..n])))
                        .await
                        .is_err()
                    {
                        aborted = true;
                        break;
                    }
                }
                Ok(Err(e)) => {
                    let _ = tx.send(Err(e)).await;
                    aborted = true;
                    break;
                }
                Err(_) => {
                    aborted = true;
                    break;
                }
            }
        }

        if aborted {
            let _ = child.kill().await;
            let _ = child.wait().await;
        } else if let Ok(exit) = child.wait().await
            && exit.success()
            && !cache_overflow
            && !cache_buf.is_empty()
        {
            set_cached_hls_audio(&state_bg, &audio_key, Bytes::from(cache_buf));
        }
        remove_hls_session(&state_bg, &token);
    });

    let headers = build_audio_base_headers("audio/mpeg");
    let mut resp = Response::new(Body::from_stream(tokio_stream_wrapper(rx)));
    *resp.status_mut() = StatusCode::OK;
    *resp.headers_mut() = headers;
    resp
}
