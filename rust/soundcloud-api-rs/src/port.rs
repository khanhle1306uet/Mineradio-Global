//! The Rust port of `soundcloud-api.js`.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use indexmap::IndexSet;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;

pub const SOUNDCLOUD_WEB_URL: &str = "https://soundcloud.com";
pub const SOUNDCLOUD_API_BASE: &str = "https://api-v2.soundcloud.com";
pub const SOUNDCLOUD_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub const CLIENT_ID_TTL_MS: u64 = 6 * 60 * 60 * 1000;
pub const STREAM_URL_TTL_MS: u64 = 5 * 60 * 1000;
pub const REQUEST_TIMEOUT_MS: u64 = 10_000;
pub const MAX_BUNDLES_TO_SCAN: usize = 8;
pub const MAX_TRACKS_BATCH: usize = 50;
pub const ALLOWED_SOUNDCLOUD_HOSTS: &[&str] =
    &["soundcloud.com", "on.soundcloud.com", "sndcdn.com"];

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

fn sc_id_re() -> Result<&'static Regex, String> {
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

fn bundle_url_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r#"https://a-v2\.sndcdn\.com/assets/[^\s"']+\.js"#))
        .as_ref()
        .map_err(Clone::clone)
}

fn client_id_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r#"(?-u)client_id[:=]["']([a-zA-Z0-9]{24,40})["']"#))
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

fn js_str_or_empty(val: Option<&Value>) -> String {
    match val {
        Some(v) if js_is_truthy(v) => js_to_string(v),
        _ => String::new(),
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

fn normalize_text_val(val: Option<&Value>) -> Result<String, String> {
    let raw = match val {
        None | Some(Value::Null) => String::new(),
        Some(v) if crate::js::is_undefined(v) => String::new(),
        Some(v) => js_to_string(v),
    };
    Ok(ws_re()?.replace_all(&raw, " ").trim().to_string())
}

fn normalize_text_str(raw: &str) -> Result<String, String> {
    Ok(ws_re()?.replace_all(raw, " ").trim().to_string())
}

fn is_valid_sc_id(value: &str) -> Result<bool, String> {
    Ok(sc_id_re()?.is_match(value.trim()))
}

/// Validates that a URL points to an allowed SoundCloud host over HTTP/HTTPS without credentials.
pub fn validate_soundcloud_url_str(raw_url: &str) -> Result<String, String> {
    let input = normalize_text_str(raw_url)?;
    if input.is_empty() {
        return Err("URL SoundCloud không được để trống.".to_string());
    }
    let parsed = url::Url::parse(&input).map_err(|_| "URL SoundCloud không hợp lệ.".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Chỉ hỗ trợ giao thức http hoặc https cho SoundCloud.".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URL SoundCloud không được chứa thông tin đăng nhập.".to_string());
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let allowed = ALLOWED_SOUNDCLOUD_HOSTS
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")));
    if !allowed {
        return Err("Tên miền URL không thuộc SoundCloud (soundcloud.com / on.soundcloud.com / sndcdn.com).".to_string());
    }
    Ok(parsed.to_string())
}

/// Upgrades `-large.` artwork URLs to `-t500x500.`.
pub fn upscale_artwork_str(url: Option<&Value>) -> Result<String, String> {
    let raw = normalize_text_val(url)?;
    if raw.is_empty() {
        return Ok(String::new());
    }
    Ok(raw.replace("-large.", "-t500x500."))
}

/// Returns `true` when a SoundCloud track has `SNIP` policy or only snipped transcodings.
pub fn is_snipped_only_val(raw: &Value) -> bool {
    let Some(obj) = raw.as_object() else {
        return true;
    };
    if js_str_or_empty(obj.get("policy")).eq_ignore_ascii_case("SNIP") {
        return true;
    }
    let transcodings = obj
        .get("media")
        .and_then(Value::as_object)
        .and_then(|m| m.get("transcodings"))
        .and_then(Value::as_array);
    let Some(list) = transcodings else {
        return true;
    };
    if list.is_empty() {
        return true;
    }
    list.iter().all(|tc| {
        tc.as_object()
            .is_some_and(|o| o.get("snipped").is_some_and(js_is_truthy))
    })
}

fn normalize_transcoding(tc: &Value) -> Option<Value> {
    let obj = tc.as_object()?;
    let fmt = obj.get("format").and_then(Value::as_object);
    let duration = match obj.get("duration").filter(|v| js_is_truthy(v)) {
        Some(v) => crate::js::number(js_to_number(v)),
        None => Value::from(0),
    };
    Some(json!({
        "url": obj.get("url").filter(|v| js_is_truthy(v)).cloned().unwrap_or_else(|| Value::String(String::new())),
        "preset": obj.get("preset").filter(|v| js_is_truthy(v)).cloned().unwrap_or_else(|| Value::String(String::new())),
        "duration": duration,
        "snipped": obj.get("snipped").is_some_and(js_is_truthy),
        "quality": obj.get("quality").filter(|v| js_is_truthy(v)).cloned().unwrap_or_else(|| Value::String(String::new())),
        "format": {
            "protocol": fmt.and_then(|f| f.get("protocol")).filter(|v| js_is_truthy(v)).cloned().unwrap_or_else(|| Value::String(String::new())),
            "mime_type": fmt.and_then(|f| f.get("mime_type")).filter(|v| js_is_truthy(v)).cloned().unwrap_or_else(|| Value::String(String::new())),
        }
    }))
}

/// Normalizes a raw SoundCloud track object into the canonical track schema.
pub fn map_track_value(raw: &Value) -> Result<Value, String> {
    let empty_map = Map::new();
    let track = raw.as_object().unwrap_or(&empty_map);
    let user = track.get("user").and_then(Value::as_object);
    let artist_name = match first_truthy(
        user.and_then(|u| u.get("username")),
        user.and_then(|u| u.get("full_name")),
    ) {
        Some(v) => v.clone(),
        None => Value::String("SoundCloud".to_string()),
    };
    let cover_src = first_truthy(
        track.get("artwork_url"),
        user.and_then(|u| u.get("avatar_url")),
    );
    let cover = upscale_artwork_str(cover_src)?;
    let duration = match track.get("duration").filter(|v| js_is_truthy(v)) {
        Some(v) => crate::js::number(js_to_number(v)),
        None => Value::from(0),
    };
    let snipped_only = is_snipped_only_val(raw);
    let raw_transcodings = track
        .get("media")
        .and_then(Value::as_object)
        .and_then(|m| m.get("transcodings"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let transcodings: Vec<Value> = raw_transcodings
        .iter()
        .filter_map(normalize_transcoding)
        .collect();
    let id = js_str_or_empty(track.get("id"));
    let title = track
        .get("title")
        .filter(|v| js_is_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    let album = track
        .get("publisher_metadata")
        .and_then(Value::as_object)
        .and_then(|p| p.get("album_title"))
        .filter(|v| js_is_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    let permalink = track
        .get("permalink_url")
        .filter(|v| js_is_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    let user_id = js_str_or_empty(user.and_then(|u| u.get("id")));

    Ok(json!({
        "id": id,
        "provider": "soundcloud",
        "source": "soundcloud",
        "providerSongId": id,
        "name": title,
        "title": title,
        "artist": artist_name,
        "artists": [{ "id": user_id, "name": artist_name }],
        "album": album,
        "albumId": "",
        "cover": cover,
        "picUrl": cover,
        "duration": duration,
        "dt": duration,
        "playable": !snipped_only,
        "previewOnly": snipped_only,
        "url": permalink,
        "permalink": permalink,
        "transcodings": transcodings,
    }))
}

fn filter_and_sort_tracks(
    raw_tracks: &[Value],
    include_previews: bool,
) -> Result<Vec<Value>, String> {
    let mut mapped = Vec::new();
    for item in raw_tracks {
        if let Some(obj) = item.as_object()
            && let Some(id_val) = obj.get("id")
            && !id_val.is_null()
            && !crate::js::is_undefined(id_val)
        {
            mapped.push(map_track_value(item)?);
        }
    }
    if include_previews {
        crate::js::sort(&mut mapped, |a, b| {
            let pa = i32::from(a.get("playable") == Some(&Value::Bool(true)));
            let pb = i32::from(b.get("playable") == Some(&Value::Bool(true)));
            f64::from(pb - pa)
        });
        return Ok(mapped);
    }
    let playable: Vec<Value> = mapped
        .iter()
        .filter(|t| t.get("playable") == Some(&Value::Bool(true)))
        .cloned()
        .collect();
    if !playable.is_empty() {
        Ok(playable)
    } else {
        Ok(mapped)
    }
}

fn map_playlist_summary(raw: &Value, fallback_tracks: &[Value]) -> Result<Value, String> {
    let pl = raw.as_object();
    let user = pl.and_then(|o| o.get("user")).and_then(Value::as_object);
    let first_cover = fallback_tracks
        .first()
        .and_then(|t| t.get("cover"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut cover = upscale_artwork_str(first_truthy(
        pl.and_then(|o| o.get("artwork_url")),
        user.and_then(|u| u.get("avatar_url")),
    ))?;
    if cover.is_empty() {
        cover = first_cover;
    }
    let creator = match first_truthy(
        user.and_then(|u| u.get("username")),
        user.and_then(|u| u.get("full_name")),
    ) {
        Some(v) => v.clone(),
        None => Value::String("SoundCloud".to_string()),
    };
    let track_count = match pl
        .and_then(|o| o.get("track_count"))
        .filter(|v| js_is_truthy(v))
    {
        Some(v) => crate::js::number(js_to_number(v)),
        None => Value::from(fallback_tracks.len() as u64),
    };
    Ok(json!({
        "id": js_str_or_empty(pl.and_then(|o| o.get("id"))),
        "provider": "soundcloud",
        "name": pl.and_then(|o| o.get("title")).filter(|v| js_is_truthy(v)).cloned().unwrap_or_else(|| Value::String(String::new())),
        "cover": cover,
        "trackCount": track_count,
        "creator": creator,
        "url": pl.and_then(|o| o.get("permalink_url")).filter(|v| js_is_truthy(v)).cloned().unwrap_or_else(|| Value::String(String::new())),
    }))
}

fn score_transcoding(tc: &Value) -> i32 {
    let fmt = tc.get("format").and_then(Value::as_object);
    let protocol = js_str_or_empty(fmt.and_then(|f| f.get("protocol"))).to_ascii_lowercase();
    let mime = js_str_or_empty(fmt.and_then(|f| f.get("mime_type"))).to_ascii_lowercase();
    let preset = js_str_or_empty(tc.get("preset")).to_ascii_lowercase();
    if protocol == "progressive" {
        if mime.contains("audio/mpeg") { 100 } else { 90 }
    } else if protocol == "hls" {
        if mime.contains("audio/mpeg") {
            70
        } else if mime.contains("audio/ogg") {
            60
        } else if mime.contains("audio/mp4") {
            if preset.contains("160") { 55 } else { 50 }
        } else if mime.contains("audio/mpegurl") || preset == "abr_sq" {
            10
        } else {
            40
        }
    } else {
        1
    }
}

fn pick_ranked_transcodings(raw_track: &Value) -> Vec<Value> {
    let list = raw_track
        .get("media")
        .and_then(Value::as_object)
        .and_then(|m| m.get("transcodings"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut candidates: Vec<Value> = list
        .into_iter()
        .filter(|tc| {
            tc.as_object().is_some_and(|o| {
                o.get("url").is_some_and(js_is_truthy)
                    && !o.get("snipped").is_some_and(js_is_truthy)
            })
        })
        .collect();
    crate::js::sort(&mut candidates, |a, b| {
        f64::from(score_transcoding(b) - score_transcoding(a))
    });
    candidates
}

#[derive(Default)]
struct ClientIdCache {
    value: String,
    expires_at_ms: u64,
}

#[derive(Clone)]
struct CachedStream {
    value: Value,
    expires_at_ms: u64,
}

/// Pure-Rust HTTP client for SoundCloud Web + API v2.
#[derive(Clone)]
pub struct SoundCloudClient {
    http: reqwest::Client,
    web_url: String,
    api_base: String,
    bundle_prefix_override: Option<String>,
    allow_any_url_host: bool,
    client_id_cache: Arc<Mutex<ClientIdCache>>,
    stream_url_cache: Arc<Mutex<HashMap<String, CachedStream>>>,
}

impl SoundCloudClient {
    /// Creates a production `SoundCloudClient`.
    pub fn new() -> Result<Self, String> {
        Self::with_endpoints(SOUNDCLOUD_WEB_URL, SOUNDCLOUD_API_BASE, None, false)
    }

    /// Creates a `SoundCloudClient` with custom base URLs (for mock HTTP tests).
    pub fn with_endpoints(
        web_url: impl Into<String>,
        api_base: impl Into<String>,
        bundle_prefix_override: Option<String>,
        allow_any_url_host: bool,
    ) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build()
            .map_err(|e| format!("Failed to build SoundCloud HTTP client: {e}"))?;
        Ok(Self {
            http,
            web_url: web_url.into().trim_end_matches('/').to_string(),
            api_base: api_base.into().trim_end_matches('/').to_string(),
            bundle_prefix_override,
            allow_any_url_host,
            client_id_cache: Arc::new(Mutex::new(ClientIdCache::default())),
            stream_url_cache: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    async fn fetch_with_timeout(
        &self,
        url: &str,
        accept: Option<&str>,
    ) -> Result<reqwest::Response, String> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(SOUNDCLOUD_UA));
        let accept_val =
            HeaderValue::from_str(accept.unwrap_or("application/json, text/plain, */*"))
                .map_err(|e| format!("Invalid Accept header: {e}"))?;
        headers.insert(ACCEPT, accept_val);
        self.http
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    format!("Yêu cầu SoundCloud vượt quá thời gian chờ ({REQUEST_TIMEOUT_MS}ms).")
                } else {
                    format!("SoundCloud request error: {e}")
                }
            })
    }

    async fn extract_client_id_from_web(&self) -> Result<String, String> {
        let home_res = self
            .fetch_with_timeout(&self.web_url, Some("text/html,application/xhtml+xml"))
            .await?;
        let status = home_res.status().as_u16();
        if !home_res.status().is_success() {
            return Err(format!(
                "Không thể tải trang chủ SoundCloud (HTTP {status})."
            ));
        }
        let html = home_res
            .text()
            .await
            .map_err(|e| format!("Failed reading SoundCloud HTML: {e}"))?;
        let mut unique_bundles = IndexSet::new();
        for m in bundle_url_re()?.find_iter(&html) {
            unique_bundles.insert(m.as_str().to_string());
        }
        let bundles: Vec<String> = unique_bundles.into_iter().collect();
        let start = bundles.len().saturating_sub(MAX_BUNDLES_TO_SCAN);
        let id_re = client_id_re()?;
        for bundle_url in bundles[start..].iter().rev() {
            let fetch_url = match &self.bundle_prefix_override {
                Some(prefix) => {
                    bundle_url.replacen("https://a-v2.sndcdn.com", prefix.trim_end_matches('/'), 1)
                }
                None => bundle_url.clone(),
            };
            if let Ok(js_res) = self
                .fetch_with_timeout(
                    &fetch_url,
                    Some("application/javascript, text/javascript, */*"),
                )
                .await
                && js_res.status().is_success()
                && let Ok(js_text) = js_res.text().await
                && let Some(cap) = id_re.captures(&js_text)
                && let Some(cid) = cap.get(1)
            {
                return Ok(cid.as_str().to_string());
            }
        }
        Err("Không tìm thấy client_id hợp lệ trong các bundle JS của SoundCloud.".to_string())
    }

    /// Extracts and caches the public SoundCloud `client_id` for 6 hours.
    pub async fn get_client_id(&self, force_refresh: bool) -> Result<String, String> {
        let now = now_ms();
        if !force_refresh {
            let guard = self.client_id_cache.lock().await;
            if !guard.value.is_empty() && now < guard.expires_at_ms {
                return Ok(guard.value.clone());
            }
        }
        let client_id = self.extract_client_id_from_web().await?;
        let mut guard = self.client_id_cache.lock().await;
        guard.value = client_id.clone();
        guard.expires_at_ms = now_ms() + CLIENT_ID_TTL_MS;
        Ok(client_id)
    }

    fn build_api_url(
        &self,
        url_or_path: &str,
        client_id: &str,
        extra_params: &[(&str, String)],
    ) -> Result<String, String> {
        let raw = if http_prefix_re()?.is_match(url_or_path) {
            url_or_path.to_string()
        } else {
            let sep = if url_or_path.starts_with('/') {
                ""
            } else {
                "/"
            };
            format!("{}{sep}{url_or_path}", self.api_base)
        };
        let mut parsed =
            url::Url::parse(&raw).map_err(|e| format!("Invalid SoundCloud API URL: {e}"))?;
        let mut pairs: Vec<(String, String)> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let mut set_param = |k: &str, v: &str| {
            if let Some(entry) = pairs.iter_mut().find(|(ek, _)| ek == k) {
                entry.1 = v.to_string();
            } else {
                pairs.push((k.to_string(), v.to_string()));
            }
        };
        if !client_id.is_empty() {
            set_param("client_id", client_id);
        }
        for (k, v) in extra_params {
            if !v.is_empty() {
                set_param(k, v);
            }
        }
        parsed.query_pairs_mut().clear().extend_pairs(pairs);
        Ok(parsed.to_string())
    }

    async fn fetch_api_json(
        &self,
        url_or_path: &str,
        extra_params: &[(&str, String)],
    ) -> Result<Value, String> {
        let mut client_id = self.get_client_id(false).await?;
        let mut target_url = self.build_api_url(url_or_path, &client_id, extra_params)?;
        let mut res = self.fetch_with_timeout(&target_url, None).await?;
        let mut status = res.status().as_u16();
        if status == 401 || status == 403 {
            client_id = self.get_client_id(true).await?;
            target_url = self.build_api_url(url_or_path, &client_id, extra_params)?;
            res = self.fetch_with_timeout(&target_url, None).await?;
            status = res.status().as_u16();
        }
        if !res.status().is_success() {
            return Err(format!("Lỗi API SoundCloud (HTTP {status})."));
        }
        res.json::<Value>()
            .await
            .map_err(|e| format!("Invalid SoundCloud JSON: {e}"))
    }

    /// Searches SoundCloud tracks.
    pub async fn search(
        &self,
        query: &str,
        limit: f64,
        offset: f64,
        include_previews: bool,
    ) -> Result<Value, String> {
        let q = normalize_text_str(query)?;
        if q.is_empty() {
            return Ok(json!({ "songs": [], "total": 0, "hasMore": false }));
        }
        let safe_limit = limit.clamp(1.0, 50.0);
        let safe_offset = offset.max(0.0);
        let data = self
            .fetch_api_json(
                "/search/tracks",
                &[
                    ("q", q),
                    ("limit", crate::js::number_to_string(safe_limit)),
                    ("offset", crate::js::number_to_string(safe_offset)),
                ],
            )
            .await?;
        let collection = data
            .get("collection")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let songs = filter_and_sort_tracks(&collection, include_previews)?;
        let total = match data.get("total_results").filter(|v| js_is_truthy(v)) {
            Some(v) => js_to_number(v),
            None => songs.len() as f64,
        };
        let has_more = data.get("next_href").is_some_and(js_is_truthy)
            || safe_offset + (collection.len() as f64) < total;
        Ok(json!({
            "songs": songs,
            "total": crate::js::number(total),
            "hasMore": has_more,
        }))
    }

    /// Fetches SoundCloud charts with search/playlist fallback.
    pub async fn charts(
        &self,
        kind: &str,
        genre: &str,
        limit: f64,
        fallback_query: &str,
        include_previews: bool,
    ) -> Result<Value, String> {
        let safe_kind = normalize_text_str(kind)?;
        let safe_kind = if safe_kind.is_empty() {
            "trending".to_string()
        } else {
            safe_kind
        };
        let safe_genre = normalize_text_str(genre)?;
        let safe_genre = if safe_genre.is_empty() {
            "soundcloud:genres:all-music".to_string()
        } else {
            safe_genre
        };
        let safe_limit = limit.clamp(1.0, 50.0);

        if let Ok(data) = self
            .fetch_api_json(
                "/charts",
                &[
                    ("kind", safe_kind),
                    ("genre", safe_genre),
                    ("limit", crate::js::number_to_string(safe_limit)),
                ],
            )
            .await
        {
            let collection = data
                .get("collection")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let raw_tracks: Vec<Value> = collection
                .iter()
                .map(|item| {
                    item.get("track")
                        .filter(|v| js_is_truthy(v))
                        .unwrap_or(item)
                        .clone()
                })
                .collect();
            let songs = filter_and_sort_tracks(&raw_tracks, include_previews)?;
            if !songs.is_empty() {
                return Ok(json!({ "songs": songs, "playlists": [] }));
            }
        }

        let fb_q = normalize_text_str(fallback_query)?;
        let fb_q = if fb_q.is_empty() {
            "top hits".to_string()
        } else {
            fb_q
        };
        let pl_params = [
            ("q", fb_q.clone()),
            ("limit", "6".to_string()),
            ("offset", "0".to_string()),
        ];
        let (tracks_res, playlist_res) = tokio::join!(
            self.search(&fb_q, safe_limit, 0.0, include_previews),
            self.fetch_api_json("/search/playlists", &pl_params)
        );
        let songs = tracks_res
            .ok()
            .and_then(|v| v.get("songs").cloned())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        let raw_pls = playlist_res
            .ok()
            .and_then(|v| v.get("collection").and_then(Value::as_array).cloned())
            .unwrap_or_default();
        let mut playlists = Vec::new();
        for pl in &raw_pls {
            if pl
                .get("id")
                .is_some_and(|v| !v.is_null() && !crate::js::is_undefined(v))
            {
                let mut embedded = Vec::new();
                if let Some(arr) = pl.get("tracks").and_then(Value::as_array) {
                    for t in arr {
                        if t.get("title").is_some_and(js_is_truthy) {
                            embedded.push(map_track_value(t)?);
                        }
                    }
                }
                playlists.push(map_playlist_summary(pl, &embedded)?);
            }
        }
        Ok(json!({ "songs": songs, "playlists": playlists }))
    }

    async fn hydrate_playlist_tracks(&self, raw_tracks: &[Value]) -> Result<Vec<Value>, String> {
        if raw_tracks.is_empty() {
            return Ok(Vec::new());
        }
        let mut missing_ids = Vec::new();
        let mut seen = IndexSet::new();
        for item in raw_tracks {
            if let Some(obj) = item.as_object()
                && let Some(id_val) = obj.get("id")
                && !id_val.is_null()
                && !crate::js::is_undefined(id_val)
            {
                let needs = !obj.get("title").is_some_and(js_is_truthy)
                    || obj
                        .get("media")
                        .and_then(Value::as_object)
                        .and_then(|m| m.get("transcodings"))
                        .and_then(Value::as_array)
                        .is_none();
                if needs {
                    let id_str = js_to_string(id_val);
                    if seen.insert(id_str.clone()) {
                        missing_ids.push(id_str);
                    }
                }
            }
        }
        let mut hydrated_by_id: HashMap<String, Value> = HashMap::new();
        for chunk in missing_ids.chunks(MAX_TRACKS_BATCH) {
            let ids_param = chunk
                .iter()
                .map(|s| encode_uri_component(s))
                .collect::<Vec<_>>()
                .join(",");
            let batch_data = self
                .fetch_api_json(&format!("/tracks?ids={ids_param}"), &[])
                .await?;
            if let Some(arr) = batch_data.as_array() {
                for full in arr {
                    if let Some(id_val) = full
                        .get("id")
                        .filter(|v| !v.is_null() && !crate::js::is_undefined(v))
                    {
                        hydrated_by_id.insert(js_to_string(id_val), full.clone());
                    }
                }
            }
        }
        let mut out = Vec::new();
        for item in raw_tracks {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(id_val) = obj
                .get("id")
                .filter(|v| !v.is_null() && !crate::js::is_undefined(v))
            else {
                continue;
            };
            let id_str = js_to_string(id_val);
            let merged = hydrated_by_id.get(&id_str).unwrap_or(item);
            if !merged.get("title").is_some_and(js_is_truthy)
                && !merged.get("permalink_url").is_some_and(js_is_truthy)
            {
                continue;
            }
            out.push(map_track_value(merged)?);
        }
        Ok(out)
    }

    async fn build_playlist_response(&self, playlist_data: &Value) -> Result<Value, String> {
        let raw_tracks = playlist_data
            .get("tracks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let tracks = self.hydrate_playlist_tracks(&raw_tracks).await?;
        Ok(json!({
            "kind": "playlist",
            "playlist": map_playlist_summary(playlist_data, &tracks)?,
            "tracks": tracks,
        }))
    }

    /// Resolves a SoundCloud track or playlist URL.
    pub async fn resolve_url(&self, raw_url: &str) -> Result<Value, String> {
        let normalized_url = if self.allow_any_url_host {
            raw_url.trim().to_string()
        } else {
            validate_soundcloud_url_str(raw_url)?
        };
        let data = self
            .fetch_api_json("/resolve", &[("url", normalized_url)])
            .await?;
        let Some(obj) = data.as_object() else {
            return Err("Không thể phân giải liên kết SoundCloud.".to_string());
        };
        let kind = js_str_or_empty(obj.get("kind"));
        if kind == "playlist" || kind == "system-playlist" {
            return self.build_playlist_response(&data).await;
        }
        if kind == "track" {
            return Ok(json!({
                "kind": "track",
                "track": map_track_value(&data)?,
            }));
        }
        Ok(json!({
            "kind": if kind.is_empty() { "unknown".to_string() } else { kind },
            "data": data,
        }))
    }

    /// Fetches a SoundCloud playlist by ID or URL.
    pub async fn playlist(&self, id_or_url: &str) -> Result<Value, String> {
        let raw = normalize_text_str(id_or_url)?;
        if raw.is_empty() {
            return Err("ID hoặc URL playlist SoundCloud không hợp lệ.".to_string());
        }
        if http_prefix_re()?.is_match(&raw) {
            let resolved = self.resolve_url(&raw).await?;
            if resolved.get("kind").and_then(Value::as_str) != Some("playlist") {
                return Err("Liên kết SoundCloud không trỏ tới một playlist.".to_string());
            }
            return Ok(resolved);
        }
        if !is_valid_sc_id(&raw)? {
            return Err("ID playlist SoundCloud không hợp lệ.".to_string());
        }
        let data = self
            .fetch_api_json(&format!("/playlists/{}", encode_uri_component(&raw)), &[])
            .await?;
        self.build_playlist_response(&data).await
    }

    /// Resolves a playable SoundCloud stream URL (progressive MP3 preferred over HLS).
    pub async fn song_url(
        &self,
        track_id_or_url: &str,
        allow_preview: bool,
        force_refresh: bool,
    ) -> Result<Value, String> {
        let input = normalize_text_str(track_id_or_url)?;
        if input.is_empty() {
            return Err("ID hoặc URL bài hát SoundCloud không hợp lệ.".to_string());
        }
        let track_id = if http_prefix_re()?.is_match(&input) {
            let resolved = self.resolve_url(&input).await?;
            let tid = resolved
                .get("track")
                .and_then(|t| t.get("id"))
                .filter(|v| js_is_truthy(v))
                .map(js_to_string)
                .unwrap_or_default();
            if resolved.get("kind").and_then(Value::as_str) != Some("track") || tid.is_empty() {
                return Err("Liên kết SoundCloud không trỏ tới một bài hát.".to_string());
            }
            tid
        } else {
            if !is_valid_sc_id(&input)? {
                return Err("ID bài hát SoundCloud không hợp lệ.".to_string());
            }
            input
        };

        let now = now_ms();
        if !force_refresh {
            let guard = self.stream_url_cache.lock().await;
            if let Some(cached) = guard.get(&track_id)
                && now < cached.expires_at_ms
            {
                return Ok(cached.value.clone());
            }
        }

        let track_data = self
            .fetch_api_json(&format!("/tracks/{}", encode_uri_component(&track_id)), &[])
            .await?;
        if !track_data.is_object() {
            return Err("Không tìm thấy bài hát SoundCloud.".to_string());
        }
        if is_snipped_only_val(&track_data) && !allow_preview {
            return Err(
                "Bài hát SoundCloud này chỉ hỗ trợ nghe thử (preview/snipped).".to_string(),
            );
        }
        let candidates = pick_ranked_transcodings(&track_data);
        let effective_candidates: Vec<Value> = if !candidates.is_empty() {
            candidates
        } else if allow_preview {
            track_data
                .get("media")
                .and_then(Value::as_object)
                .and_then(|m| m.get("transcodings"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|tc| {
                    tc.as_object()
                        .is_some_and(|o| o.get("url").is_some_and(js_is_truthy))
                })
                .collect()
        } else {
            Vec::new()
        };
        if effective_candidates.is_empty() {
            return Err("Không tìm thấy luồng phát hợp lệ cho bài hát SoundCloud.".to_string());
        }

        let mut last_error: Option<String> = None;
        for tc in &effective_candidates {
            let tc_url = js_str_or_empty(tc.get("url"));
            let mut extra = Vec::new();
            if let Some(auth) = track_data
                .get("track_authorization")
                .filter(|v| js_is_truthy(v))
            {
                extra.push(("track_authorization", js_to_string(auth)));
            }
            match self.fetch_api_json(&tc_url, &extra).await {
                Ok(payload) => {
                    if let Some(stream_url) = payload.get("url").filter(|v| js_is_truthy(v)) {
                        let fmt = tc.get("format").and_then(Value::as_object);
                        let protocol =
                            if fmt.and_then(|f| f.get("protocol")).and_then(Value::as_str)
                                == Some("progressive")
                            {
                                "progressive"
                            } else {
                                "hls"
                            };
                        let mime_type = match fmt
                            .and_then(|f| f.get("mime_type"))
                            .filter(|v| js_is_truthy(v))
                        {
                            Some(v) => js_to_string(v),
                            None => {
                                if protocol == "progressive" {
                                    "audio/mpeg".to_string()
                                } else {
                                    "application/vnd.apple.mpegurl".to_string()
                                }
                            }
                        };
                        let duration =
                            match first_truthy(track_data.get("duration"), tc.get("duration")) {
                                Some(v) => crate::js::number(js_to_number(v)),
                                None => Value::from(0),
                            };
                        let result = json!({
                            "url": stream_url,
                            "protocol": protocol,
                            "mimeType": mime_type,
                            "quality": if protocol == "progressive" { "exhigh" } else { "standard" },
                            "bitrate": 128_000,
                            "duration": duration,
                            "source": "soundcloud",
                            "snipped": tc.get("snipped").is_some_and(js_is_truthy),
                            "requestId": uuid::Uuid::new_v4().to_string(),
                        });
                        let mut guard = self.stream_url_cache.lock().await;
                        guard.insert(
                            track_id,
                            CachedStream {
                                value: result.clone(),
                                expires_at_ms: now_ms() + STREAM_URL_TTL_MS,
                            },
                        );
                        return Ok(result);
                    }
                }
                Err(err) => {
                    last_error = Some(err);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| {
            "Không thể lấy liên kết phát nhạc từ các transcoding của SoundCloud.".to_string()
        }))
    }
}

fn shared_client() -> Result<&'static SoundCloudClient, String> {
    static CLIENT: OnceLock<Result<SoundCloudClient, String>> = OnceLock::new();
    CLIENT
        .get_or_init(SoundCloudClient::new)
        .as_ref()
        .map_err(Clone::clone)
}

/// Port of `getSoundCloudClientId` (`soundcloud-api.js:144`).
pub async fn get_sound_cloud_client_id(force_refresh: Option<bool>) -> Result<Value, String> {
    let cid = shared_client()?
        .get_client_id(force_refresh.unwrap_or(false))
        .await?;
    Ok(Value::String(cid))
}

/// Port of `upscaleArtwork` (`soundcloud-api.js:213`).
pub fn upscale_artwork(url: Value) -> Result<Value, String> {
    Ok(Value::String(upscale_artwork_str(Some(&url))?))
}

/// Port of `isSnippedOnly` (`soundcloud-api.js:219`).
pub fn is_snipped_only(raw: Value) -> Result<Value, String> {
    Ok(Value::Bool(is_snipped_only_val(&raw)))
}

/// Port of `mapSoundCloudTrack` (`soundcloud-api.js:244`).
pub fn map_sound_cloud_track(raw: Value) -> Result<Value, String> {
    map_track_value(&raw)
}

/// Port of `searchSoundCloud` (`soundcloud-api.js:294`).
pub async fn search_sound_cloud(
    query: Value,
    limit: Option<f64>,
    offset: Option<f64>,
    options: Option<Value>,
) -> Result<Value, String> {
    let q = normalize_text_val(Some(&query))?;
    let lim = js_num_or(limit, 20.0);
    let off = js_num_or(offset, 0.0);
    let include_previews = options
        .as_ref()
        .and_then(|o| o.get("includePreviews"))
        .is_some_and(js_is_truthy);
    shared_client()?
        .search(&q, lim, off, include_previews)
        .await
}

/// Port of `getSoundCloudCharts` (`soundcloud-api.js:335`).
pub async fn get_sound_cloud_charts(options: Option<Value>) -> Result<Value, String> {
    let obj = options.as_ref().and_then(Value::as_object);
    let kind = js_str_or_empty(obj.and_then(|o| o.get("kind")));
    let genre = js_str_or_empty(obj.and_then(|o| o.get("genre")));
    let limit = obj
        .and_then(|o| o.get("limit"))
        .and_then(|v| {
            if js_is_truthy(v) {
                Some(js_to_number(v))
            } else {
                None
            }
        })
        .filter(|n| !n.is_nan())
        .unwrap_or(20.0);
    let fallback_query = js_str_or_empty(obj.and_then(|o| o.get("fallbackQuery")));
    let include_previews = obj
        .and_then(|o| o.get("includePreviews"))
        .is_some_and(js_is_truthy);
    shared_client()?
        .charts(&kind, &genre, limit, &fallback_query, include_previews)
        .await
}

/// Port of `resolveSoundCloudUrl` (`soundcloud-api.js:442`).
pub async fn resolve_sound_cloud_url(raw_url: Value) -> Result<Value, String> {
    let raw = normalize_text_val(Some(&raw_url))?;
    shared_client()?.resolve_url(&raw).await
}

/// Port of `getSoundCloudSongUrl` (`soundcloud-api.js:522`).
pub async fn get_sound_cloud_song_url(
    track_id_or_url: Value,
    options: Option<Value>,
) -> Result<Value, String> {
    let raw = normalize_text_val(Some(&track_id_or_url))?;
    let obj = options.as_ref().and_then(Value::as_object);
    let allow_preview = obj
        .and_then(|o| o.get("allowPreview"))
        .is_some_and(js_is_truthy);
    let force_refresh = obj
        .and_then(|o| o.get("forceRefresh"))
        .is_some_and(js_is_truthy);
    shared_client()?
        .song_url(&raw, allow_preview, force_refresh)
        .await
}

/// Port of `getSoundCloudPlaylist` (`soundcloud-api.js:468`).
pub async fn get_sound_cloud_playlist(id_or_url: Value) -> Result<Value, String> {
    let raw = normalize_text_val(Some(&id_or_url))?;
    shared_client()?.playlist(&raw).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server<F>(handler: F) -> Result<String, String>
    where
        F: Fn(&str) -> (u16, &'static str, String) + Send + Sync + 'static,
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
                    let path = first.split_whitespace().nth(1).unwrap_or("/");
                    let (status, ctype, body) = handler(path);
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
    fn artwork_snip_and_url_validation() -> Result<(), String> {
        assert_eq!(
            upscale_artwork_str(Some(&Value::String(
                "https://i1.sndcdn.com/artworks-abc123-large.jpg".into()
            )))?,
            "https://i1.sndcdn.com/artworks-abc123-t500x500.jpg"
        );
        assert!(is_snipped_only_val(
            &json!({ "policy": "SNIP", "media": { "transcodings": [{ "snipped": false }] } })
        ));
        assert!(!is_snipped_only_val(
            &json!({ "policy": "ALLOW", "media": { "transcodings": [{ "snipped": false }] } })
        ));
        assert!(validate_soundcloud_url_str("https://evil-soundcloud.com/x").is_err());
        assert!(validate_soundcloud_url_str("https://soundcloud.com/user/track").is_ok());
        Ok(())
    }

    #[tokio::test]
    async fn mock_http_client_id_search_playlist_and_stream() -> Result<(), String> {
        let base_holder = Arc::new(std::sync::Mutex::new(String::new()));
        let base_ref = base_holder.clone();
        let base = spawn_mock_server(move |path| {
            let server_base = base_ref.lock().map(|g| g.clone()).unwrap_or_default();
            if path == "/" {
                return (
                    200,
                    "text/html",
                    r#"<html><script src="https://a-v2.sndcdn.com/assets/1-bundle.js"></script></html>"#.to_string(),
                );
            }
            if path == "/assets/1-bundle.js" {
                return (200, "application/javascript", r#"var cfg={client_id:"AbCdEfGhIjKlMnOpQrStUvWxYz123456"};"#.to_string());
            }
            if path.starts_with("/search/tracks") {
                return (
                    200,
                    "application/json",
                    json!({
                        "collection": [{
                            "id": 101,
                            "title": "Track 101",
                            "duration": 215000,
                            "policy": "ALLOW",
                            "user": { "id": 9101, "username": "Artist" },
                            "media": { "transcodings": [{ "url": format!("{server_base}/media/101"), "snipped": false, "format": { "protocol": "progressive", "mime_type": "audio/mpeg" } }] }
                        }],
                        "total_results": 1
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/tracks/101") {
                return (
                    200,
                    "application/json",
                    json!({
                        "id": 101,
                        "title": "Track 101",
                        "duration": 215000,
                        "policy": "ALLOW",
                        "media": { "transcodings": [{ "url": format!("{server_base}/media/101"), "snipped": false, "format": { "protocol": "progressive", "mime_type": "audio/mpeg" } }] }
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/media/101") {
                return (200, "application/json", json!({ "url": "https://cf-media.sndcdn.com/101.mp3" }).to_string());
            }
            (404, "application/json", "{}".to_string())
        })
        .await?;
        if let Ok(mut g) = base_holder.lock() {
            *g = base.clone();
        }

        let client = SoundCloudClient::with_endpoints(&base, &base, Some(base.clone()), true)?;
        let cid = client.get_client_id(false).await?;
        assert_eq!(cid, "AbCdEfGhIjKlMnOpQrStUvWxYz123456");
        let sr = client.search("test", 10.0, 0.0, false).await?;
        assert_eq!(sr["songs"].as_array().map(|a| a.len()), Some(1));
        let stream = client.song_url("101", false, false).await?;
        assert_eq!(stream["protocol"], Value::String("progressive".into()));
        assert_eq!(
            stream["url"],
            Value::String("https://cf-media.sndcdn.com/101.mp3".into())
        );
        Ok(())
    }
}
