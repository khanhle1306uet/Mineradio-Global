//! The Rust port of `audius-api.js`.

#![forbid(unsafe_code)]

use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use indexmap::IndexSet;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, RANGE, USER_AGENT};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;

pub const AUDIUS_DISCOVERY_API: &str = "https://api.audius.co";
pub const AUDIUS_FALLBACK_HOST: &str = "https://discoveryprovider.audius.co";
pub const AUDIUS_APP_NAME: &str = "MineradioGlobal";
pub const AUDIUS_USER_AGENT: &str = "Mineradio-Global/3.0.0";
pub const DISCOVERY_CACHE_TTL_MS: u64 = 15 * 60 * 1000;
pub const REQUEST_TIMEOUT_MS: u64 = 10_000;

const ENCODE_URI_COMPONENT_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn encode_uri_component(input: &str) -> String {
    utf8_percent_encode(input, ENCODE_URI_COMPONENT_SET).to_string()
}

fn compile_regex(pattern: &str) -> Result<Regex, String> {
    Regex::new(pattern).map_err(|e| format!("Invalid regex: {e}"))
}

fn ws_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"[\s\uFEFF]+"))
        .as_ref()
        .map_err(Clone::clone)
}

fn ipv4_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| {
        compile_regex(r"(?-u)^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})$")
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn audius_id_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"(?-u)^[a-zA-Z0-9_-]{1,64}$"))
        .as_ref()
        .map_err(Clone::clone)
}

fn http_prefix_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"(?i-u)^https?://"))
        .as_ref()
        .map_err(Clone::clone)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn js_is_truthy(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) => true,
        Value::Object(_) => {
            if crate::js::is_undefined(val) {
                false
            } else if let Some(x) = crate::js::as_number(val) {
                x != 0.0 && !x.is_nan()
            } else {
                true
            }
        }
    }
}

fn js_to_string(val: &Value) -> String {
    match val {
        Value::Null => "null".to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Number(n) => crate::js::number_to_string(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .map(|item| {
                if item.is_null() || crate::js::is_undefined(item) {
                    String::new()
                } else {
                    js_to_string(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => {
            if crate::js::is_undefined(val) {
                "undefined".to_string()
            } else if let Some(x) = crate::js::as_number(val) {
                crate::js::number_to_string(x)
            } else if let Some(units) = crate::js::string_units(val) {
                String::from_utf16_lossy(&units)
            } else {
                "[object Object]".to_string()
            }
        }
    }
}

fn js_to_number(val: &Value) -> f64 {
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
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else if t == "Infinity" || t == "+Infinity" {
                f64::INFINITY
            } else if t == "-Infinity" {
                f64::NEG_INFINITY
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                0.0
            } else if arr.len() == 1 {
                js_to_number(&arr[0])
            } else {
                f64::NAN
            }
        }
        Value::Object(_) => {
            if crate::js::is_undefined(val) {
                f64::NAN
            } else {
                crate::js::as_number(val).unwrap_or(f64::NAN)
            }
        }
    }
}

fn js_num_or(val: Option<f64>, default: f64) -> f64 {
    match val {
        Some(n) if n != 0.0 && !n.is_nan() => n,
        _ => default,
    }
}

fn first_truthy<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    match a {
        Some(v) if js_is_truthy(v) => Some(v),
        _ => match b {
            Some(v) if js_is_truthy(v) => Some(v),
            _ => None,
        },
    }
}

/// Normalizes a JS value into collapsed single-space trimmed text.
pub fn normalize_text(val: Option<&Value>) -> Result<String, String> {
    let raw = match val {
        None | Some(Value::Null) => String::new(),
        Some(v) if crate::js::is_undefined(v) => String::new(),
        Some(v) => js_to_string(v),
    };
    Ok(ws_re()?.replace_all(&raw, " ").trim().to_string())
}

/// Checks whether a hostname refers to localhost, loopback, link-local, or private ranges.
pub fn is_private_or_unsafe_host(hostname: &str) -> Result<bool, String> {
    let lower = hostname.to_ascii_lowercase();
    let trimmed_start = lower.strip_prefix('[').unwrap_or(&lower);
    let host = trimmed_start.strip_suffix(']').unwrap_or(trimmed_start);
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host == "0.0.0.0"
        || host == "::1"
        || host.starts_with("fe80:")
        || host.starts_with("fc")
        || host.starts_with("fd")
    {
        return Ok(true);
    }
    if let Some(cap) = ipv4_re()?.captures(host) {
        let a: u16 = cap
            .get(1)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(999);
        let b: u16 = cap
            .get(2)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(999);
        if a == 10
            || a == 127
            || a == 0
            || (a == 169 && b == 254)
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Validates and sanitizes an HTTP/HTTPS URL, rejecting credentials and private hosts.
pub fn sanitize_http_url(raw_url: Option<&Value>, fallback: &str) -> Result<String, String> {
    let input = normalize_text(raw_url)?;
    if input.is_empty() {
        return Ok(fallback.to_string());
    }
    let Ok(parsed) = url::Url::parse(&input) else {
        return Ok(fallback.to_string());
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Ok(fallback.to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Ok(fallback.to_string());
    }
    let host = parsed.host_str().unwrap_or("");
    if is_private_or_unsafe_host(host)? {
        return Ok(fallback.to_string());
    }
    Ok(parsed.to_string())
}

fn sanitize_http_str(raw: &str, fallback: &str) -> Result<String, String> {
    sanitize_http_url(Some(&Value::String(raw.to_string())), fallback)
}

fn assert_valid_http_url(raw_url: &str, label: &str) -> Result<String, String> {
    let safe = sanitize_http_str(raw_url, "")?;
    if safe.is_empty() {
        return Err(format!("Invalid or unsafe {label}."));
    }
    Ok(safe)
}

fn is_valid_audius_id(value: &str) -> Result<bool, String> {
    Ok(audius_id_re()?.is_match(value))
}

fn js_duration_ms(raw: Option<&Value>) -> Value {
    let base = match raw {
        Some(v) if js_is_truthy(v) => js_to_number(v),
        _ => 0.0,
    };
    let rounded = crate::js::math_round(base * 1000.0);
    if rounded.is_nan() {
        Value::Null
    } else {
        crate::js::number(if rounded > 0.0 { rounded } else { 0.0 })
    }
}

fn pick_audius_artwork(artwork: Option<&Value>) -> Result<String, String> {
    let Some(val) = artwork else {
        return Ok(String::new());
    };
    if let Some(s) = val.as_str() {
        return sanitize_http_str(s, "");
    }
    let Some(obj) = val.as_object() else {
        return Ok(String::new());
    };
    for key in ["480x480", "1000x1000", "150x150"] {
        let s = sanitize_http_url(obj.get(key), "")?;
        if !s.is_empty() {
            return Ok(s);
        }
    }
    Ok(String::new())
}

fn extract_audius_tags(raw: &Map<String, Value>) -> Result<Vec<Value>, String> {
    let mut set = IndexSet::new();
    match raw.get("tags") {
        Some(Value::String(s)) if !s.trim().is_empty() => {
            for part in s.split(',') {
                let t = ws_re()?.replace_all(part, " ").trim().to_string();
                if !t.is_empty() {
                    set.insert(t);
                }
            }
        }
        Some(Value::Array(arr)) => {
            for part in arr {
                let t = normalize_text(Some(part))?;
                if !t.is_empty() {
                    set.insert(t);
                }
            }
        }
        _ => {}
    }
    let genre = normalize_text(raw.get("genre"))?;
    if !genre.is_empty() {
        set.insert(genre);
    }
    Ok(set.into_iter().map(Value::String).collect())
}

/// Normalizes a raw Audius track JSON object into the canonical track schema.
pub fn map_track_value(raw: &Value) -> Result<Option<Value>, String> {
    let Some(obj) = raw.as_object() else {
        return Ok(None);
    };
    let id = normalize_text(first_truthy(obj.get("id"), obj.get("track_id")))?;
    if id.is_empty() {
        return Ok(None);
    }
    let user = obj.get("user").and_then(Value::as_object);
    let artist_src = first_truthy(
        user.and_then(|u| u.get("name")),
        user.and_then(|u| u.get("handle")),
    );
    let artist_name = match artist_src {
        Some(v) => normalize_text(Some(v))?,
        None => "Audius".to_string(),
    };
    let artist_id = normalize_text(first_truthy(
        user.and_then(|u| u.get("id")),
        obj.get("user_id"),
    ))?;
    let title = normalize_text(obj.get("title"))?;
    let cover = pick_audius_artwork(obj.get("artwork"))?;
    let duration_ms = js_duration_ms(obj.get("duration"));
    let album_backlink = obj.get("album_backlink").and_then(Value::as_object);
    let album = normalize_text(album_backlink.and_then(|a| a.get("playlist_name")))?;
    let album_id = normalize_text(album_backlink.and_then(|a| a.get("playlist_id")))?;
    let mut permalink = String::new();
    if let Some(p_val) = obj.get("permalink").filter(|v| js_is_truthy(v)) {
        let raw_link = js_to_string(p_val).trim().to_string();
        let full = if http_prefix_re()?.is_match(&raw_link) {
            raw_link
        } else {
            format!(
                "https://audius.co{}{}",
                if raw_link.starts_with('/') { "" } else { "/" },
                raw_link
            )
        };
        permalink = sanitize_http_str(&full, "")?;
    }
    let playable = obj.get("is_streamable") != Some(&Value::Bool(false))
        && !obj.get("is_delete").is_some_and(js_is_truthy)
        && !obj.get("is_stream_gated").is_some_and(js_is_truthy);
    let tags = extract_audius_tags(obj)?;
    let artists = if artist_name.is_empty() {
        Vec::new()
    } else {
        vec![json!({ "id": artist_id, "name": artist_name })]
    };

    let mut out = Map::new();
    out.insert("id".into(), Value::String(id.clone()));
    out.insert("provider".into(), Value::String("audius".into()));
    out.insert("source".into(), Value::String("audius".into()));
    out.insert("providerSongId".into(), Value::String(id));
    out.insert("name".into(), Value::String(title.clone()));
    out.insert("title".into(), Value::String(title));
    out.insert("artist".into(), Value::String(artist_name));
    out.insert("artists".into(), Value::Array(artists));
    out.insert("album".into(), Value::String(album));
    out.insert("albumId".into(), Value::String(album_id));
    out.insert("cover".into(), Value::String(cover.clone()));
    out.insert("picUrl".into(), Value::String(cover));
    out.insert("duration".into(), duration_ms.clone());
    out.insert("dt".into(), duration_ms);
    out.insert("playable".into(), Value::Bool(playable));
    out.insert("url".into(), Value::String(permalink));
    out.insert("isLiveStream".into(), Value::Bool(false));
    if !tags.is_empty() {
        out.insert("tags".into(), Value::Array(tags));
    }
    Ok(Some(Value::Object(out)))
}

fn map_playlist_summary(raw: &Value, fallback_tracks: &[Value]) -> Result<Value, String> {
    let pl = raw.as_object();
    let user = pl.and_then(|o| o.get("user")).and_then(Value::as_object);
    let mut cover = pick_audius_artwork(pl.and_then(|o| o.get("artwork")))?;
    if cover.is_empty() {
        cover = fallback_tracks
            .first()
            .and_then(|t| t.get("cover"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
    }
    let raw_permalink = normalize_text(pl.and_then(|o| o.get("permalink")))?;
    let url = if raw_permalink.is_empty() {
        String::new()
    } else {
        let full = if http_prefix_re()?.is_match(&raw_permalink) {
            raw_permalink
        } else {
            format!(
                "https://audius.co{}{}",
                if raw_permalink.starts_with('/') {
                    ""
                } else {
                    "/"
                },
                raw_permalink
            )
        };
        sanitize_http_str(&full, "")?
    };
    let name = normalize_text(first_truthy(
        pl.and_then(|o| o.get("playlist_name")),
        first_truthy(
            pl.and_then(|o| o.get("name")),
            pl.and_then(|o| o.get("title")),
        ),
    ))?;
    let creator_src = first_truthy(
        user.and_then(|u| u.get("name")),
        user.and_then(|u| u.get("handle")),
    );
    let creator = match creator_src {
        Some(v) => normalize_text(Some(v))?,
        None => "Audius".to_string(),
    };
    let track_count = match pl
        .and_then(|o| o.get("track_count"))
        .filter(|v| js_is_truthy(v))
    {
        Some(v) => crate::js::number(js_to_number(v)),
        None => Value::from(fallback_tracks.len() as u64),
    };
    Ok(json!({
        "id": normalize_text(first_truthy(pl.and_then(|o| o.get("id")), pl.and_then(|o| o.get("playlist_id"))))?,
        "provider": "audius",
        "name": name,
        "cover": cover,
        "trackCount": track_count,
        "creator": creator,
        "url": url,
    }))
}

#[derive(Default)]
struct DiscoveryCache {
    host: String,
    expires_at_ms: u64,
}

/// Pure-Rust HTTP client for Audius Discovery API.
#[derive(Clone)]
pub struct AudiusClient {
    http: reqwest::Client,
    discovery_api: String,
    fallback_host: String,
    allow_private_hosts: bool,
    cache: Arc<Mutex<DiscoveryCache>>,
}

impl AudiusClient {
    /// Creates a production `AudiusClient` with SSRF protection enabled.
    pub fn new() -> Result<Self, String> {
        Self::with_endpoints(AUDIUS_DISCOVERY_API, AUDIUS_FALLBACK_HOST, false)
    }

    /// Creates an `AudiusClient` with custom discovery/fallback endpoints (for testing).
    pub fn with_endpoints(
        discovery_api: impl Into<String>,
        fallback_host: impl Into<String>,
        allow_private_hosts: bool,
    ) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(10))
            .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build()
            .map_err(|e| format!("Failed to build Audius HTTP client: {e}"))?;
        Ok(Self {
            http,
            discovery_api: discovery_api.into(),
            fallback_host: fallback_host.into().trim_end_matches('/').to_string(),
            allow_private_hosts,
            cache: Arc::new(Mutex::new(DiscoveryCache::default())),
        })
    }

    fn validate_url(&self, raw_url: &str, label: &str) -> Result<String, String> {
        if self.allow_private_hosts {
            let parsed = url::Url::parse(raw_url.trim())
                .map_err(|_| format!("Invalid or unsafe {label}."))?;
            if (parsed.scheme() != "http" && parsed.scheme() != "https")
                || !parsed.username().is_empty()
                || parsed.password().is_some()
            {
                return Err(format!("Invalid or unsafe {label}."));
            }
            return Ok(parsed.to_string());
        }
        assert_valid_http_url(raw_url, label)
    }

    async fn fetch_with_timeout(
        &self,
        raw_url: &str,
        method: reqwest::Method,
        extra_headers: Option<HeaderMap>,
    ) -> Result<reqwest::Response, String> {
        let safe_url = self.validate_url(raw_url, "Audius URL")?;
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(AUDIUS_USER_AGENT));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        if let Some(eh) = extra_headers {
            for (k, v) in &eh {
                headers.insert(k, v.clone());
            }
        }
        self.http
            .request(method, &safe_url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    format!("Audius request timed out ({REQUEST_TIMEOUT_MS}ms).")
                } else {
                    format!("Audius request error: {e}")
                }
            })
    }

    /// Resolves and caches a healthy Audius discovery host for 15 minutes.
    pub async fn get_discovery_host(&self, force_refresh: bool) -> Result<String, String> {
        let now = now_ms();
        {
            let guard = self.cache.lock().await;
            if !force_refresh && !guard.host.is_empty() && now < guard.expires_at_ms {
                return Ok(guard.host.clone());
            }
        }
        let mut chosen = self.fallback_host.clone();
        if let Ok(res) = self
            .fetch_with_timeout(&self.discovery_api, reqwest::Method::GET, None)
            .await
            && res.status().is_success()
            && let Ok(json_val) = res.json::<Value>().await
            && let Some(hosts) = json_val.get("data").and_then(Value::as_array)
        {
            for candidate in hosts {
                if let Some(s) = candidate.as_str()
                    && let Ok(safe) = self.validate_url(s, "Audius discovery host")
                {
                    chosen = safe.trim_end_matches('/').to_string();
                    break;
                }
            }
        }
        let mut guard = self.cache.lock().await;
        guard.host = chosen.clone();
        guard.expires_at_ms = now_ms() + DISCOVERY_CACHE_TTL_MS;
        Ok(chosen)
    }

    fn build_api_url(
        &self,
        host: &str,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<String, String> {
        let base = self.validate_url(host, "Audius discovery host")?;
        let base = base.trim_end_matches('/');
        let clean_path = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        let mut parsed = url::Url::parse(&format!("{base}{clean_path}"))
            .map_err(|_| "Invalid or unsafe Audius API URL.".to_string())?;
        {
            let mut qp = parsed.query_pairs_mut();
            qp.append_pair("app_name", AUDIUS_APP_NAME);
            for (k, v) in params {
                if !v.is_empty() {
                    qp.append_pair(k, v);
                }
            }
        }
        Ok(parsed.to_string())
    }

    async fn fetch_audius_json(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Value, String> {
        let host = self.get_discovery_host(false).await?;
        let candidates = if host == self.fallback_host {
            vec![host]
        } else {
            vec![host, self.fallback_host.clone()]
        };
        let mut last_err: Option<String> = None;
        for (idx, current_host) in candidates.iter().enumerate() {
            let target_url = self.build_api_url(current_host, path, params)?;
            match self
                .fetch_with_timeout(&target_url, reqwest::Method::GET, None)
                .await
            {
                Ok(res) => {
                    let status = res.status().as_u16();
                    if !res.status().is_success() {
                        let msg = format!("Audius API returned HTTP {status}.");
                        if status >= 500 && idx + 1 < candidates.len() {
                            last_err = Some(msg);
                            continue;
                        }
                        return Err(msg);
                    }
                    return res
                        .json::<Value>()
                        .await
                        .map_err(|e| format!("Invalid Audius JSON response: {e}"));
                }
                Err(err) => {
                    last_err = Some(err.clone());
                    if idx + 1 < candidates.len() {
                        continue;
                    }
                    return Err(err);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| "Audius API request failed.".to_string()))
    }

    /// Searches Audius tracks.
    pub async fn search(&self, keywords: &str, limit: f64) -> Result<Value, String> {
        let query = ws_re()?.replace_all(keywords, " ").trim().to_string();
        if query.is_empty() {
            return Ok(json!({ "songs": [], "tracks": [], "total": 0, "hasMore": false }));
        }
        let safe_limit = limit.clamp(1.0, 50.0);
        let json_val = self
            .fetch_audius_json(
                "/v1/tracks/search",
                &[
                    ("query", query),
                    ("limit", crate::js::number_to_string(safe_limit)),
                ],
            )
            .await?;
        let list = json_val
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut songs = Vec::new();
        for item in &list {
            if let Some(mapped) = map_track_value(item)? {
                songs.push(mapped);
                if (songs.len() as f64) >= safe_limit {
                    break;
                }
            }
        }
        let total = songs.len() as u64;
        Ok(json!({
            "songs": songs,
            "tracks": songs,
            "total": total,
            "hasMore": false,
        }))
    }

    /// Fetches trending Audius tracks and playlists.
    pub async fn charts(&self, limit: f64, genre: &str) -> Result<Value, String> {
        let safe_limit = limit.clamp(1.0, 50.0);
        let mut params = vec![("limit", crate::js::number_to_string(safe_limit))];
        let clean_genre = ws_re()?.replace_all(genre, " ").trim().to_string();
        if !clean_genre.is_empty() {
            params.push(("genre", clean_genre));
        }
        let pl_params = [("limit", "6".to_string())];
        let (tracks_res, playlists_res) = tokio::join!(
            self.fetch_audius_json("/v1/tracks/trending", &params),
            self.fetch_audius_json("/v1/playlists/trending", &pl_params)
        );
        let tracks_json = tracks_res?;
        let raw_tracks = tracks_json
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut songs = Vec::new();
        for item in &raw_tracks {
            if let Some(mapped) = map_track_value(item)? {
                songs.push(mapped);
                if (songs.len() as f64) >= safe_limit {
                    break;
                }
            }
        }
        let playlists_json = playlists_res.unwrap_or_else(|_| json!({ "data": [] }));
        let raw_pls = playlists_json
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut playlists = Vec::new();
        for pl in &raw_pls {
            if !pl.is_object() {
                continue;
            }
            let mut embedded = Vec::new();
            if let Some(arr) = pl.get("tracks").and_then(Value::as_array) {
                for t in arr {
                    if let Some(m) = map_track_value(t)? {
                        embedded.push(m);
                    }
                }
            }
            let summary = map_playlist_summary(pl, &embedded)?;
            if summary
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                playlists.push(summary);
            }
        }
        Ok(json!({
            "songs": songs,
            "tracks": songs,
            "playlists": playlists,
        }))
    }

    /// Fetches an Audius playlist by ID.
    pub async fn playlist(&self, playlist_id: &str) -> Result<Value, String> {
        let id = ws_re()?.replace_all(playlist_id, " ").trim().to_string();
        if !is_valid_audius_id(&id)? {
            return Err("Invalid Audius playlist ID.".to_string());
        }
        let path = format!("/v1/playlists/{}", encode_uri_component(&id));
        let json_val = self.fetch_audius_json(&path, &[]).await?;
        let raw_list = match json_val.get("data") {
            Some(Value::Array(arr)) => arr.first().cloned(),
            Some(v) => Some(v.clone()),
            None => None,
        };
        let Some(raw_obj) = raw_list.filter(|v| v.is_object()) else {
            return Err("Audius playlist not found.".to_string());
        };
        let mut raw_tracks = raw_obj
            .get("tracks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if raw_tracks.is_empty()
            && let Ok(tracks_json) = self
                .fetch_audius_json(
                    &format!("/v1/playlists/{}/tracks", encode_uri_component(&id)),
                    &[],
                )
                .await
            && let Some(arr) = tracks_json.get("data").and_then(Value::as_array)
        {
            raw_tracks = arr.clone();
        }
        let mut tracks = Vec::new();
        for t in &raw_tracks {
            if let Some(m) = map_track_value(t)? {
                tracks.push(m);
            }
        }
        let playlist = map_playlist_summary(&raw_obj, &tracks)?;
        Ok(json!({
            "kind": "playlist",
            "playlist": playlist,
            "tracks": tracks,
        }))
    }

    async fn probe_stream(&self, stream_endpoint: &str) -> Result<(String, String), String> {
        let safe_endpoint = self.validate_url(stream_endpoint, "Audius stream URL")?;
        if let Ok(head_res) = self
            .fetch_with_timeout(&safe_endpoint, reqwest::Method::HEAD, None)
            .await
            && head_res.status().is_success()
        {
            let final_url =
                self.validate_url(head_res.url().as_str(), "Audius resolved stream URL")?;
            let ct = head_res
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let norm_ct = ws_re()?.replace_all(ct, " ").trim().to_string();
            return Ok((
                final_url,
                if norm_ct.is_empty() {
                    "audio/mpeg".to_string()
                } else {
                    norm_ct
                },
            ));
        }

        let mut range_headers = HeaderMap::new();
        range_headers.insert(RANGE, HeaderValue::from_static("bytes=0-1023"));
        let range_res = self
            .fetch_with_timeout(&safe_endpoint, reqwest::Method::GET, Some(range_headers))
            .await?;
        let status = range_res.status().as_u16();
        if !range_res.status().is_success() {
            return Err(format!("Audius stream probe failed (HTTP {status})."));
        }
        let final_url =
            self.validate_url(range_res.url().as_str(), "Audius resolved stream URL")?;
        let ct = range_res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let norm_ct = ws_re()?.replace_all(ct, " ").trim().to_string();
        Ok((
            final_url,
            if norm_ct.is_empty() {
                "audio/mpeg".to_string()
            } else {
                norm_ct
            },
        ))
    }

    /// Resolves a playable Audius stream URL for a track ID.
    pub async fn song_url(&self, track_id: &str) -> Result<Value, String> {
        let id = ws_re()?.replace_all(track_id, " ").trim().to_string();
        if !is_valid_audius_id(&id)? {
            return Err("Invalid Audius track ID.".to_string());
        }
        let host = self.get_discovery_host(false).await?;
        let encoded_id = encode_uri_component(&id);
        let track_json = self
            .fetch_audius_json(&format!("/v1/tracks/{encoded_id}"), &[])
            .await?;
        let track = match track_json.get("data").filter(|v| js_is_truthy(v)) {
            Some(raw) => map_track_value(raw)?,
            None => None,
        };
        if let Some(ref t) = track
            && t.get("playable") == Some(&Value::Bool(false))
        {
            return Err("Audius track is not streamable.".to_string());
        }
        let stream_path = format!("/v1/tracks/{encoded_id}/stream");
        let stream_endpoint = self.build_api_url(&host, &stream_path, &[])?;
        let (final_url, content_type) = match self.probe_stream(&stream_endpoint).await {
            Ok(res) => res,
            Err(err) => {
                if host != self.fallback_host {
                    let fallback_endpoint =
                        self.build_api_url(&self.fallback_host, &stream_path, &[])?;
                    self.probe_stream(&fallback_endpoint).await?
                } else {
                    return Err(err);
                }
            }
        };
        let mime_first = content_type.split(';').next().unwrap_or("").trim();
        let mime_type = if mime_first.is_empty() {
            "audio/mpeg"
        } else {
            mime_first
        };
        let bitrate: u64 = if mime_type.contains("flac") {
            999_000
        } else {
            320_000
        };
        Ok(json!({
            "url": final_url,
            "bitrate": bitrate,
            "type": mime_type,
            "mimeType": mime_type,
            "source": "audius",
            "track": track.unwrap_or(Value::Null),
        }))
    }
}

fn shared_client() -> Result<&'static AudiusClient, String> {
    static CLIENT: OnceLock<Result<AudiusClient, String>> = OnceLock::new();
    CLIENT
        .get_or_init(AudiusClient::new)
        .as_ref()
        .map_err(Clone::clone)
}

/// Port of `searchAudius` (`audius-api.js:294`).
pub async fn search_audius(keywords: Value, limit: Option<f64>) -> Result<Value, String> {
    let query = normalize_text(Some(&keywords))?;
    let lim = js_num_or(limit, 12.0);
    shared_client()?.search(&query, lim).await
}

/// Port of `getAudiusCharts` (`audius-api.js:314`).
pub async fn get_audius_charts(limit: Option<f64>, genre: Option<String>) -> Result<Value, String> {
    let lim = js_num_or(limit, 20.0);
    shared_client()?
        .charts(lim, genre.as_deref().unwrap_or(""))
        .await
}

/// Port of `getAudiusPlaylist` (`audius-api.js:344`).
pub async fn get_audius_playlist(playlist_id: Value) -> Result<Value, String> {
    let id = normalize_text(Some(&playlist_id))?;
    shared_client()?.playlist(&id).await
}

/// Port of `getAudiusSongUrl` (`audius-api.js:417`).
pub async fn get_audius_song_url(track_id: Value) -> Result<Value, String> {
    let id = normalize_text(Some(&track_id))?;
    shared_client()?.song_url(&id).await
}

/// Port of `mapAudiusTrack` (`audius-api.js:218`).
pub fn map_audius_track(raw: Value) -> Result<Value, String> {
    Ok(map_track_value(&raw)?.unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server<F>(handler: F) -> Result<String, String>
    where
        F: Fn(&str, &str) -> (u16, &'static str, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind failed: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("addr failed: {e}"))?;
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let handler = handler.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let path = parts.next().unwrap_or("/");
                    let (status, ctype, body) = handler(method, path);
                    let resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                });
            }
        });
        Ok(format!("http://{addr}"))
    }

    #[test]
    fn url_validation_and_track_mapping() -> Result<(), String> {
        assert_eq!(sanitize_http_str("javascript:alert(1)", "")?, "");
        assert_eq!(sanitize_http_str("file:///C:/Windows/win.ini", "")?, "");
        assert_eq!(
            sanitize_http_str("https://user:pass@example.com/a.mp3", "")?,
            ""
        );
        assert_eq!(sanitize_http_str("http://127.0.0.1:8080/stream", "")?, "");
        assert_eq!(sanitize_http_str("http://169.254.169.254/latest", "")?, "");
        assert_eq!(
            sanitize_http_str("https://cdn.example.com/track.mp3", "")?,
            "https://cdn.example.com/track.mp3"
        );

        let raw = json!({
            "id": "tr123",
            "title": "Midnight Horizon",
            "duration": 185.4,
            "genre": "Electronic",
            "tags": "synthwave, ambient",
            "permalink": "/artist-one/midnight-horizon",
            "is_streamable": true,
            "artwork": {
                "150x150": "https://cdn.audius.co/150.jpg",
                "480x480": "https://cdn.audius.co/480.jpg"
            },
            "user": { "id": "u9", "name": "Artist One", "handle": "artistone" }
        });
        let mapped = map_track_value(&raw)?.ok_or("expected mapped track")?;
        assert_eq!(mapped["duration"], Value::from(185400));
        assert_eq!(
            mapped["tags"],
            json!(["synthwave", "ambient", "Electronic"])
        );
        assert_eq!(
            mapped["cover"],
            Value::String("https://cdn.audius.co/480.jpg".into())
        );
        Ok(())
    }

    #[tokio::test]
    async fn mock_http_discovery_search_playlist_and_stream_range_fallback() -> Result<(), String> {
        let discovery_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let dc = discovery_calls.clone();
        let base_holder = Arc::new(std::sync::Mutex::new(String::new()));
        let base_ref = base_holder.clone();
        let sample_track = json!({
            "id": "tr123",
            "title": "Midnight Horizon",
            "duration": 185.4,
            "genre": "Electronic",
            "tags": "synthwave, ambient",
            "permalink": "/artist-one/midnight-horizon",
            "is_streamable": true,
            "artwork": { "480x480": "https://cdn.audius.co/480.jpg" },
            "user": { "id": "u9", "name": "Artist One" }
        });

        let base = spawn_mock_server(move |method, path| {
            if path == "/discovery" {
                dc.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let host = base_ref.lock().map(|g| g.clone()).unwrap_or_default();
                return (200, "application/json", json!({ "data": [host] }).to_string());
            }
            if path.starts_with("/v1/tracks/search") {
                return (200, "application/json", json!({ "data": [sample_track] }).to_string());
            }
            if path.starts_with("/v1/playlists/pl1") {
                return (
                    200,
                    "application/json",
                    json!({ "data": [{ "id": "pl1", "playlist_name": "Night Drive", "tracks": [sample_track], "user": { "name": "Curator" } }] }).to_string(),
                );
            }
            if path.starts_with("/v1/tracks/tr123/stream") {
                if method == "HEAD" {
                    return (405, "text/plain", String::new());
                }
                return (206, "audio/mpeg", "ID3\x04".to_string());
            }
            if path.starts_with("/v1/tracks/tr123") {
                return (200, "application/json", json!({ "data": sample_track }).to_string());
            }
            (404, "application/json", "{}".to_string())
        })
        .await?;
        if let Ok(mut g) = base_holder.lock() {
            *g = base.clone();
        }

        let client = AudiusClient::with_endpoints(format!("{base}/discovery"), &base, true)?;
        let sr = client.search("midnight", 10.0).await?;
        assert_eq!(sr["songs"].as_array().map(|a| a.len()), Some(1));
        let pl = client.playlist("pl1").await?;
        assert_eq!(pl["playlist"]["name"], Value::String("Night Drive".into()));
        let stream = client.song_url("tr123").await?;
        assert_eq!(stream["type"], Value::String("audio/mpeg".into()));
        assert_eq!(stream["bitrate"], Value::from(320_000));
        assert_eq!(discovery_calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        Ok(())
    }
}
