//! HTTP serialization, CORS preflight, request parsing, and JS-parity utility helpers.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::Response;
use indexmap::IndexMap;
use providers_registry_rs::port::normalize_track;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Builds a JSON response matching `server.js` `sendJSON(res, data, status)` headers.
pub fn send_json<T: Serialize>(status: StatusCode, data: &T) -> Response {
    let body = serde_json::to_string(data).unwrap_or_else(|_| "{}".to_string());
    build_json_response(status, body)
}

pub fn send_json_value(status: StatusCode, data: Value) -> Response {
    let body = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_string());
    build_json_response(status, body)
}

fn build_json_response(status: StatusCode, body: String) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate, proxy-revalidate"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(header::EXPIRES, HeaderValue::from_static("0"));
    let mut resp = Response::new(Body::from(body));
    *resp.status_mut() = status;
    *resp.headers_mut() = headers;
    resp
}

pub fn cors_preflight_response() -> Response {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::NO_CONTENT;
    let headers = resp.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, PUT, DELETE, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Content-Type, Range"),
    );
    resp
}

/// Middleware answering all `OPTIONS` requests with 204 CORS headers, matching `server.js:2521`.
pub async fn cors_preflight_middleware(req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        return cors_preflight_response();
    }
    next.run(req).await
}

/// Returns `Some(204)` CORS preflight response when method is `OPTIONS`.
pub fn preflight_if_options(req: &Request) -> Option<Response> {
    if req.method() == Method::OPTIONS {
        Some(cors_preflight_response())
    } else {
        None
    }
}

/// Parses URL query parameters (last value wins, matching `URLSearchParams.get`).
pub fn query_map(uri: &Uri) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(q) = uri.query() {
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            out.insert(k.into_owned(), v.into_owned());
        }
    }
    out
}

pub fn query_non_empty<'a>(params: &'a HashMap<String, String>, keys: &[&str]) -> &'a str {
    for k in keys {
        if let Some(v) = params.get(*k)
            && !v.is_empty()
        {
            return v.as_str();
        }
    }
    ""
}

pub fn parse_query_int(params: &HashMap<String, String>, key: &str, default_val: i64) -> i64 {
    params
        .get(key)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|n| *n != 0)
        .unwrap_or(default_val)
}

/// Reads up to 8 MiB request body and parses as JSON or form-urlencoded, returning `{}` on empty/error.
pub async fn read_request_body_json(req: Request) -> Value {
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), MAX_BODY_BYTES).await else {
        return Value::Object(serde_json::Map::new());
    };
    if bytes.is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    let raw = String::from_utf8_lossy(&bytes);
    if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
        return parsed;
    }
    let mut map = serde_json::Map::new();
    for (k, v) in url::form_urlencoded::parse(bytes.as_ref()) {
        map.insert(k.into_owned(), Value::String(v.into_owned()));
    }
    Value::Object(map)
}

/// JS `Math.round(x)` semantics: ties round toward +infinity (`-2.5 -> -2.0`).
pub fn js_math_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    if (-0.5..0.0).contains(&x) {
        return 0.0;
    }
    (x + 0.5).floor()
}

/// Parses a `serde_json::Value` roughly as JS `Number(v)`.
pub fn js_number(val: &Value) -> f64 {
    match val {
        Value::Null => 0.0,
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        _ => f64::NAN,
    }
}

pub fn js_truthy(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

pub fn value_to_string(val: Option<&Value>) -> String {
    match val {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(other) => other.to_string(),
    }
}

/// Truncates a string to at most `max_units` UTF-16 code units, matching JS `.slice(0, n)`.
pub fn utf16_slice_prefix(s: &str, max_units: usize) -> String {
    let mut units = 0usize;
    let mut end_byte = 0usize;
    for (idx, ch) in s.char_indices() {
        let len16 = ch.len_utf16();
        if units + len16 > max_units {
            break;
        }
        units += len16;
        end_byte = idx + ch.len_utf8();
    }
    s[..end_byte].to_string()
}

/// Normalizes a raw track object using `providers_registry_rs::port::normalize_track`,
/// matching `server.js:1405` `normalizeTrackWithProvider`.
pub fn normalize_track_with_provider(raw: &Value, default_provider: &str) -> Option<Value> {
    let obj = raw.as_object()?;
    let provider = obj
        .get("provider")
        .or_else(|| obj.get("source"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(default_provider)
        .to_lowercase();
    let base = normalize_track(raw.clone(), Value::String(provider.clone())).ok()?;
    let base_obj = base.as_object()?;
    let id_non_empty = base_obj
        .get("id")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.is_empty());
    if !id_non_empty {
        return None;
    }
    let mut merged = obj.clone();
    for (k, v) in base_obj {
        merged.insert(k.clone(), v.clone());
    }
    let resolved_prov = base_obj
        .get("provider")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&provider)
        .to_string();
    let resolved_src = base_obj
        .get("source")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&provider)
        .to_string();
    merged.insert("provider".to_string(), Value::String(resolved_prov));
    merged.insert("source".to_string(), Value::String(resolved_src));
    if !merged.contains_key("type") || merged.get("type").is_some_and(|v| !js_truthy(v)) {
        merged.insert("type".to_string(), Value::String("song".to_string()));
    }
    Some(Value::Object(merged))
}

pub fn interleave_unique_tracks(lists: Vec<Vec<Value>>, limit: usize) -> Vec<Value> {
    let mut queues: Vec<VecDeque<Value>> = lists.into_iter().map(VecDeque::from).collect();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    while out.len() < limit {
        let mut pushed = false;
        for q in &mut queues {
            while let Some(item) = q.pop_front() {
                let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if id.is_empty() {
                    continue;
                }
                let prov = item
                    .get("provider")
                    .or_else(|| item.get("source"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let key = format!("{prov}:{id}");
                if !seen.insert(key) {
                    continue;
                }
                out.push(item);
                pushed = true;
                break;
            }
            if out.len() >= limit {
                break;
            }
        }
        if !pushed {
            break;
        }
    }
    out
}

pub fn interleave_unique_playlists(lists: Vec<Vec<Value>>, limit: usize) -> Vec<Value> {
    let mut queues: Vec<VecDeque<Value>> = lists.into_iter().map(VecDeque::from).collect();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    while out.len() < limit {
        let mut pushed = false;
        for q in &mut queues {
            while let Some(pl) = q.pop_front() {
                let id = pl.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let name = pl.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if id.is_empty() || name.is_empty() {
                    continue;
                }
                let prov = pl
                    .get("provider")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let key = format!("{prov}:{id}");
                if !seen.insert(key) {
                    continue;
                }
                out.push(pl);
                pushed = true;
                break;
            }
            if out.len() >= limit {
                break;
            }
        }
        if !pushed {
            break;
        }
    }
    out
}

pub fn parse_provider_prefixed_id(raw_id: &str, explicit_provider: &str) -> (String, String) {
    static PREFIX_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = PREFIX_RE.get_or_init(|| {
        Regex::new(r"(?i)^(ytmusic|soundcloud|audius|deezer|jiosaavn|radio|nct|spotify):(.+)$")
            .expect("valid provider prefix regex")
    });
    let raw = raw_id.trim();
    let explicit = explicit_provider.trim().to_lowercase();
    if let Some(caps) = re.captures(raw) {
        let prov = if explicit.is_empty() {
            caps.get(1)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default()
        } else {
            explicit
        };
        let id = caps
            .get(2)
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default();
        return (prov, id);
    }
    (explicit, raw.to_string())
}

pub fn format_lyric_contract(result: &Value) -> IndexMap<String, Value> {
    let lrc = result
        .get("lrc")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let plain_lyrics = result
        .get("plainLyrics")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let tlyric = value_to_string(result.get("tlyric"));
    let synced = result.get("synced").is_some_and(js_truthy);
    let source = result
        .get("source")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("none")
        .to_string();
    let lyric = if !lrc.is_empty() {
        lrc.clone()
    } else if !plain_lyrics.is_empty() {
        plain_lyrics.clone()
    } else {
        String::new()
    };

    let mut out = IndexMap::new();
    out.insert("lyric".into(), Value::String(lyric));
    out.insert("lrc".into(), Value::String(lrc));
    out.insert("tlyric".into(), Value::String(tlyric));
    out.insert("klyric".into(), Value::String(String::new()));
    out.insert("plainLyrics".into(), Value::String(plain_lyrics));
    out.insert("synced".into(), Value::Bool(synced));
    out.insert("source".into(), Value::String(source));
    out
}

pub struct SlicedItems {
    pub items: Vec<Value>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub next_offset: usize,
    pub has_more: bool,
}

pub fn slice_items(items: Vec<Value>, offset: i64, limit: i64) -> SlicedItems {
    let total = items.len();
    let safe_offset = offset.max(0) as usize;
    let safe_limit = if limit > 0 {
        limit.max(1) as usize
    } else {
        total
    };
    let sliced: Vec<Value> = items
        .into_iter()
        .skip(safe_offset)
        .take(safe_limit)
        .collect();
    let next_offset = safe_offset + sliced.len();
    let has_more = next_offset < total;
    SlicedItems {
        items: sliced,
        total,
        offset: safe_offset,
        limit: safe_limit,
        next_offset,
        has_more,
    }
}
