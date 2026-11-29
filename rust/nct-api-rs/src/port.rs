//! The Rust port of `nct-api.js`.

#![forbid(unsafe_code)]

use std::sync::OnceLock;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, ORIGIN, REFERER, USER_AGENT};
use serde_json::{Map, Value, json};

pub const NCT_API_BASE: &str = "https://graph.nhaccuatui.com";
pub const NCT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
pub const NCT_REFERER: &str = "https://www.nhaccuatui.com/";
pub const NCT_ORIGIN: &str = "https://www.nhaccuatui.com";
pub const DEFAULT_NCT_LRC_KEY: &str = "Lyr1cjust4nct";
pub const REQUEST_TIMEOUT_MS: u64 = 12_000;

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

fn lrc_end_marker_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| {
        compile_regex(r"(?-u)^\s*(?:\[[0-9]{1,3}:[0-9]{2}(?:[.:][0-9]{1,3})?\])+\s*$")
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn br_tag_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"(?i-u)<br\s*/?>"))
        .as_ref()
        .map_err(Clone::clone)
}

fn html_playlist_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"/(?i-u:playlist|album)/[^/]*\.([A-Za-z0-9]+)(?i-u:\.html)$"))
        .as_ref()
        .map_err(Clone::clone)
}

fn direct_playlist_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"/(?i-u:playlist|album)/([A-Za-z0-9]+)(?i-u:\.html)?$"))
        .as_ref()
        .map_err(Clone::clone)
}

fn dot_html_end_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"(?i-u)\.([A-Za-z0-9]+)\.html$"))
        .as_ref()
        .map_err(Clone::clone)
}

fn dot_html_any_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"(?i-u)\.([A-Za-z0-9]+)\.html"))
        .as_ref()
        .map_err(Clone::clone)
}

fn html_ext_end_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"(?i-u)\.html$"))
        .as_ref()
        .map_err(Clone::clone)
}

fn artist_split_re() -> Result<&'static Regex, String> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    RE.get_or_init(|| compile_regex(r"(?-u)\s*,\s*"))
        .as_ref()
        .map_err(Clone::clone)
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

fn default_nct_headers() -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(NCT_UA));
    headers.insert(REFERER, HeaderValue::from_static(NCT_REFERER));
    headers.insert(ORIGIN, HeaderValue::from_static(NCT_ORIGIN));
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    Ok(headers)
}

/// Pure-Rust HTTP client for NhacCuaTui endpoints.
#[derive(Clone, Debug)]
pub struct NctClient {
    http: reqwest::Client,
    api_base: String,
}

impl NctClient {
    /// Creates an `NctClient` targeting the production NhacCuaTui API.
    pub fn new() -> Result<Self, String> {
        Self::with_base_url(NCT_API_BASE)
    }

    /// Creates an `NctClient` with a custom base URL (e.g. for mock HTTP tests).
    pub fn with_base_url(api_base: impl Into<String>) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(4))
            .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build()
            .map_err(|e| format!("Failed to build NCT HTTP client: {e}"))?;
        let base = api_base.into().trim_end_matches('/').to_string();
        Ok(Self {
            http,
            api_base: base,
        })
    }

    async fn request_text(
        &self,
        target_url: &str,
        method: reqwest::Method,
        headers: HeaderMap,
        body: Option<&str>,
    ) -> Result<String, String> {
        let parsed = url::Url::parse(target_url)
            .map_err(|_| format!("URL NhacCuaTui không hợp lệ: {target_url}"))?;
        let mut req = self.http.request(method, parsed).headers(headers);
        if let Some(b) = body {
            req = req.body(b.to_string());
        }
        let res = req.send().await.map_err(|e| {
            if e.is_timeout() {
                format!("NCT request timeout ({REQUEST_TIMEOUT_MS}ms)")
            } else {
                format!("NCT request error: {e}")
            }
        })?;
        let status = res.status().as_u16();
        let text = res
            .text()
            .await
            .map_err(|e| format!("NCT response read error: {e}"))?;
        if status >= 400 {
            return Err(format!("NCT HTTP {status}"));
        }
        Ok(text)
    }

    async fn request_json(
        &self,
        target_url: &str,
        method: reqwest::Method,
        body: Option<&str>,
    ) -> Result<Value, String> {
        let headers = default_nct_headers()?;
        let text = self.request_text(target_url, method, headers, body).await?;
        serde_json::from_str(&text)
            .map_err(|e| format!("Phản hồi JSON từ NhacCuaTui không hợp lệ: {e}"))
    }

    /// Searches NhacCuaTui songs.
    pub async fn search(&self, keyword: &str, limit: f64, offset: f64) -> Result<Value, String> {
        let q = keyword.trim();
        if q.is_empty() {
            return Ok(json!({ "songs": [], "total": 0, "hasMore": false }));
        }
        let safe_limit = limit.clamp(1.0, 50.0);
        let safe_offset = offset.max(0.0);
        let pageindex = (safe_offset / safe_limit).floor() + 1.0;
        let url = format!(
            "{}/api/v1/search/song?keyword={}&pageindex={}&pagesize={}&correct=false",
            self.api_base,
            encode_uri_component(q),
            crate::js::number_to_string(pageindex),
            crate::js::number_to_string(safe_limit)
        );
        let json_val = self
            .request_json(&url, reqwest::Method::POST, Some("{}"))
            .await?;
        let raw_songs = json_val
            .get("data")
            .and_then(|d| d.get("songs"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let songs: Vec<Value> = raw_songs.iter().filter_map(map_song_value).collect();
        let total = match json_val.get("total") {
            Some(v) if !v.is_null() && !crate::js::is_undefined(v) => js_to_number(v),
            _ => songs.len() as f64,
        };
        let has_more = match json_val.get("loadmore") {
            Some(Value::Bool(b)) => *b && !songs.is_empty(),
            _ => (songs.len() as f64) >= safe_limit && safe_offset + (songs.len() as f64) < total,
        };
        Ok(json!({
            "songs": songs,
            "total": crate::js::number(total),
            "hasMore": has_more,
        }))
    }

    /// Resolves playable stream URL for an NCT song key.
    pub async fn song_url(&self, song_key: &str, quality: Option<&str>) -> Result<Value, String> {
        let key = song_key.trim();
        if key.is_empty() {
            return Ok(json!({
                "url": "",
                "vipOnly": false,
                "reason": "invalid_key",
                "message": "Thiếu mã bài hát NhacCuaTui.",
            }));
        }
        let url = format!(
            "{}/api/v1/song/detail/{}",
            self.api_base,
            encode_uri_component(key)
        );
        let json_val = self.request_json(&url, reqwest::Method::GET, None).await?;
        let data = json_val.get("data").and_then(Value::as_object);
        let stream_list = data
            .and_then(|d| d.get("streamURL"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut free_streams: Vec<Value> = stream_list
            .into_iter()
            .filter(|item| {
                item.as_object().is_some_and(|obj| {
                    obj.get("stream").is_some_and(js_is_truthy)
                        && !obj.get("onlyVIP").is_some_and(js_is_truthy)
                })
            })
            .collect();
        if free_streams.is_empty() {
            return Ok(json!({
                "url": "",
                "vipOnly": true,
                "reason": "vip_required",
                "message": "Bài hát yêu cầu tài khoản VIP trên NhacCuaTui; hệ thống sẽ tự động chuyển nguồn phát khác.",
            }));
        }
        let requested_quality = quality.unwrap_or("").to_ascii_lowercase();
        crate::js::sort(&mut free_streams, |a, b| {
            let rank_a = stream_type_rank(&js_str_or_empty(a.get("type")));
            let rank_b = stream_type_rank(&js_str_or_empty(b.get("type")));
            if requested_quality == "standard" {
                let std_a = if rank_a == 1 { 10 } else { -rank_a };
                let std_b = if rank_b == 1 { 10 } else { -rank_b };
                (std_b - std_a) as f64
            } else {
                (rank_b - rank_a) as f64
            }
        });
        let best = &free_streams[0];
        let best_type = js_str_or_empty(best.get("type"));
        let best_url = best.get("stream").cloned().unwrap_or(Value::Null);
        let duration = js_duration_ms(data.and_then(|d| d.get("duration")));
        Ok(json!({
            "url": best_url,
            "protocol": "http",
            "mimeType": map_stream_mime_type(&best_type),
            "quality": map_stream_quality(&best_type),
            "bitrate": map_stream_bitrate(&best_type),
            "duration": duration,
            "source": "nct",
            "vipOnly": false,
        }))
    }

    /// Fetches and decrypts lyrics for an NCT song key.
    pub async fn lyric(&self, song_key: &str) -> Result<Value, String> {
        let key = song_key.trim();
        if key.is_empty() {
            return Ok(json!({
                "lrc": "",
                "tlyric": "",
                "klyric": "",
                "plainLyrics": "",
                "synced": false,
                "source": "nct",
            }));
        }
        let url = format!(
            "{}/api/v1/song/lyric/detail?songKey={}",
            self.api_base,
            encode_uri_component(key)
        );
        let json_val = self.request_json(&url, reqwest::Method::GET, None).await?;
        let data = json_val.get("data").and_then(Value::as_object);
        let mut synced_lrc = String::new();
        if let Some(timed_val) = data
            .and_then(|d| d.get("timedLyric"))
            .filter(|v| js_is_truthy(v))
        {
            let timed_url = js_to_string(timed_val);
            let mut headers = HeaderMap::new();
            headers.insert(USER_AGENT, HeaderValue::from_static(NCT_UA));
            headers.insert(REFERER, HeaderValue::from_static(NCT_REFERER));
            if let Ok(lrc_text) = self
                .request_text(&timed_url, reqwest::Method::GET, headers, None)
                .await
            {
                let decrypt_key = data
                    .and_then(|d| d.get("keyDecryptLyric"))
                    .filter(|v| js_is_truthy(v))
                    .map(js_to_string);
                synced_lrc = decrypt_lrc_hex_str(&lrc_text, decrypt_key.as_deref())?;
            }
        }
        let raw_content = js_str_or_empty(data.and_then(|d| d.get("content")));
        let br_replaced = br_tag_re()?.replace_all(&raw_content, "\n");
        let plain_lyrics = br_replaced
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim()
            .to_string();
        let synced = !synced_lrc.is_empty();
        Ok(json!({
            "lrc": synced_lrc,
            "tlyric": "",
            "klyric": "",
            "plainLyrics": plain_lyrics,
            "synced": synced,
            "source": "nct",
        }))
    }

    /// Lists NhacCuaTui charts.
    pub async fn charts(&self) -> Result<Value, String> {
        let url = format!("{}/api/v1/playlist/charts", self.api_base);
        let json_val = self.request_json(&url, reqwest::Method::GET, None).await?;
        let list = json_val
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let charts: Vec<Value> = list
            .iter()
            .map(|item| {
                let obj = item.as_object();
                let id_key = js_str_or_empty(first_truthy(
                    obj.and_then(|o| o.get("key")),
                    obj.and_then(|o| o.get("id")),
                ));
                let title = js_str_or_empty(first_truthy(
                    obj.and_then(|o| o.get("titleDetail")),
                    first_truthy(
                        obj.and_then(|o| o.get("title")),
                        obj.and_then(|o| o.get("name")),
                    ),
                ));
                let image = js_str_or_empty(obj.and_then(|o| o.get("image")));
                let cover = js_str_or_empty(first_truthy(
                    obj.and_then(|o| o.get("cover")),
                    obj.and_then(|o| o.get("image")),
                ));
                json!({
                    "id": id_key,
                    "key": id_key,
                    "title": title,
                    "name": js_str_or_empty(obj.and_then(|o| o.get("name"))),
                    "tag": js_str_or_empty(obj.and_then(|o| o.get("tag"))),
                    "image": image,
                    "cover": cover,
                    "link": js_str_or_empty(obj.and_then(|o| o.get("linkShare"))),
                })
            })
            .collect();
        Ok(Value::Array(charts))
    }

    /// Fetches details and tracks for a chart key.
    pub async fn chart_detail(&self, chart_key: &str) -> Result<Value, String> {
        let key = chart_key.trim();
        if key.is_empty() {
            return Err("Thiếu mã bảng xếp hạng NhacCuaTui.".to_string());
        }
        let url = format!(
            "{}/api/v1/playlist/charts/{}",
            self.api_base,
            encode_uri_component(key)
        );
        let json_val = self.request_json(&url, reqwest::Method::GET, None).await?;
        let data = json_val.get("data").and_then(Value::as_object);
        let raw_items = data
            .and_then(|d| {
                d.get("items")
                    .and_then(Value::as_array)
                    .or_else(|| d.get("songs").and_then(Value::as_array))
            })
            .cloned()
            .unwrap_or_default();
        let tracks: Vec<Value> = raw_items.iter().filter_map(map_song_value).collect();
        let resolved_key = data
            .and_then(|d| d.get("key"))
            .filter(|v| js_is_truthy(v))
            .map(js_to_string)
            .unwrap_or_else(|| key.to_string());
        let title = js_str_or_empty(first_truthy(
            data.and_then(|d| d.get("titleDetail")),
            first_truthy(
                data.and_then(|d| d.get("title")),
                data.and_then(|d| d.get("name")),
            ),
        ));
        let image = js_str_or_empty(data.and_then(|d| d.get("image")));
        let cover = js_str_or_empty(first_truthy(
            data.and_then(|d| d.get("cover")),
            data.and_then(|d| d.get("image")),
        ));
        Ok(json!({
            "chart": {
                "id": resolved_key,
                "key": resolved_key,
                "title": title,
                "name": js_str_or_empty(data.and_then(|d| d.get("name"))),
                "tag": js_str_or_empty(data.and_then(|d| d.get("tag"))),
                "image": image,
                "cover": cover,
                "pubDate": js_str_or_empty(data.and_then(|d| d.get("pubDate"))),
            },
            "tracks": tracks,
            "songs": tracks,
        }))
    }

    /// Fetches NhacCuaTui Top 100 playlist groups.
    pub async fn top_100(&self) -> Result<Value, String> {
        let url = format!("{}/api/v1/app/playlist/top-100", self.api_base);
        let json_val = self.request_json(&url, reqwest::Method::GET, None).await?;
        let groups = json_val
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let out: Vec<Value> = groups
            .iter()
            .map(|group| {
                let g = group.as_object();
                let pls = g
                    .and_then(|o| o.get("data"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let mapped_pls: Vec<Value> = pls
                    .iter()
                    .map(|pl| {
                        let p = pl.as_object();
                        let key = js_str_or_empty(p.and_then(|o| o.get("key")));
                        let image = js_str_or_empty(p.and_then(|o| o.get("image")));
                        let typ = p
                            .and_then(|o| o.get("type"))
                            .filter(|v| js_is_truthy(v))
                            .map(js_to_string)
                            .unwrap_or_else(|| "playlist".to_string());
                        json!({
                            "id": key,
                            "key": key,
                            "provider": "nct",
                            "name": js_str_or_empty(p.and_then(|o| o.get("name"))),
                            "subName": js_str_or_empty(p.and_then(|o| o.get("subName"))),
                            "cover": image,
                            "image": image,
                            "type": typ,
                        })
                    })
                    .collect();
                json!({
                    "area": js_str_or_empty(g.and_then(|o| o.get("area"))),
                    "updateTime": js_str_or_empty(g.and_then(|o| o.get("updateTime"))),
                    "playlists": mapped_pls,
                })
            })
            .collect();
        Ok(Value::Array(out))
    }

    /// Fetches a NhacCuaTui playlist by key or URL.
    pub async fn playlist(&self, key_or_url: &str) -> Result<Value, String> {
        let key = extract_playlist_key_str(key_or_url)?;
        if key.is_empty() {
            return Err("Liên kết hoặc mã playlist NhacCuaTui không hợp lệ.".to_string());
        }
        let url = format!(
            "{}/api/v1/playlist/detail/{}",
            self.api_base,
            encode_uri_component(&key)
        );
        let json_val = self.request_json(&url, reqwest::Method::GET, None).await?;
        let data = json_val.get("data").and_then(Value::as_object);
        let raw_songs = data
            .and_then(|d| {
                d.get("listSong")
                    .and_then(Value::as_array)
                    .or_else(|| d.get("songs").and_then(Value::as_array))
            })
            .cloned()
            .unwrap_or_default();
        let tracks: Vec<Value> = raw_songs.iter().filter_map(map_song_value).collect();
        let resolved_id = data
            .and_then(|d| d.get("key"))
            .filter(|v| js_is_truthy(v))
            .map(js_to_string)
            .unwrap_or(key);
        let track_count = match data
            .and_then(|d| d.get("totalSongs"))
            .filter(|v| js_is_truthy(v))
        {
            Some(v) => crate::js::number(js_to_number(v)),
            None => Value::from(tracks.len() as u64),
        };
        let creator = js_str_or_empty(first_truthy(
            data.and_then(|d| d.get("userCreated")),
            data.and_then(|d| d.get("artistName")),
        ));
        Ok(json!({
            "playlist": {
                "id": resolved_id,
                "provider": "nct",
                "name": js_str_or_empty(data.and_then(|d| d.get("name"))),
                "cover": js_str_or_empty(data.and_then(|d| d.get("image"))),
                "trackCount": track_count,
                "creator": creator,
            },
            "tracks": tracks,
        }))
    }
}

fn stream_type_rank(typ: &str) -> i32 {
    let t = typ.to_ascii_lowercase();
    if t.contains("lossless") || t.contains("flac") {
        3
    } else if t.contains("320") {
        2
    } else if t.contains("128") {
        1
    } else {
        0
    }
}

fn map_stream_quality(typ: &str) -> &'static str {
    let t = typ.to_ascii_lowercase();
    if t.contains("lossless") || t.contains("flac") {
        "lossless"
    } else if t.contains("320") {
        "exhigh"
    } else {
        "standard"
    }
}

fn map_stream_bitrate(typ: &str) -> u64 {
    let t = typ.to_ascii_lowercase();
    if t.contains("lossless") || t.contains("flac") {
        999_000
    } else if t.contains("320") {
        320_000
    } else {
        128_000
    }
}

fn map_stream_mime_type(typ: &str) -> &'static str {
    let t = typ.to_ascii_lowercase();
    if t.contains("lossless") || t.contains("flac") {
        "audio/flac"
    } else {
        "audio/mpeg"
    }
}

/// Cleans BOM, CRLF, and empty NCT timestamp lines from LRC text.
pub fn clean_lrc_text_str(raw_text: &str) -> Result<String, String> {
    let stripped = raw_text.strip_prefix('\u{FEFF}').unwrap_or(raw_text);
    let normalized = stripped.replace("\r\n", "\n").replace('\r', "\n");
    let end_re = lrc_end_marker_re()?;
    let mut cleaned: Vec<&str> = Vec::new();
    for line in normalized.split('\n') {
        let trimmed_right = line.trim_end_matches([' ', '\t']);
        if end_re.is_match(trimmed_right) {
            continue;
        }
        if trimmed_right.is_empty()
            && (cleaned.is_empty() || cleaned.last().is_some_and(|s| s.is_empty()))
        {
            continue;
        }
        cleaned.push(trimmed_right);
    }
    while cleaned.last().is_some_and(|s| s.is_empty()) {
        cleaned.pop();
    }
    Ok(cleaned.join("\n"))
}

/// Decrypts hex-encoded RC4 NCT lyrics or passes through plain LRC text.
pub fn decrypt_lrc_hex_str(hex_text: &str, key: Option<&str>) -> Result<String, String> {
    if hex_text.is_empty() {
        return Ok(String::new());
    }
    let trimmed = hex_text.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with('[')
        || !trimmed.len().is_multiple_of(2)
        || !trimmed.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Ok(hex_text.to_string());
    }
    let mut cipher_bytes = Vec::with_capacity(trimmed.len() / 2);
    for pair in trimmed.as_bytes().as_chunks::<2>().0 {
        let hex_pair = std::str::from_utf8(pair).map_err(|e| format!("Invalid hex: {e}"))?;
        let byte =
            u8::from_str_radix(hex_pair, 16).map_err(|e| format!("Invalid hex byte: {e}"))?;
        cipher_bytes.push(byte);
    }
    let key_bytes = match key {
        Some(k) if !k.is_empty() => k.as_bytes(),
        _ => DEFAULT_NCT_LRC_KEY.as_bytes(),
    };
    let mut s_box = [0u8; 256];
    for (idx, slot) in s_box.iter_mut().enumerate() {
        *slot = idx as u8;
    }
    let mut j: u8 = 0;
    for i in 0..256 {
        j = j
            .wrapping_add(s_box[i])
            .wrapping_add(key_bytes[i % key_bytes.len()]);
        s_box.swap(i, j as usize);
    }
    let mut out = Vec::with_capacity(cipher_bytes.len());
    let mut i: u8 = 0;
    j = 0;
    for b in cipher_bytes {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s_box[i as usize]);
        s_box.swap(i as usize, j as usize);
        let keystream = s_box[s_box[i as usize].wrapping_add(s_box[j as usize]) as usize];
        out.push(b ^ keystream);
    }
    let utf8 = String::from_utf8_lossy(&out);
    clean_lrc_text_str(&utf8)
}

/// Extracts a NhacCuaTui playlist/album key from a raw key or URL.
pub fn extract_playlist_key_str(key_or_url: &str) -> Result<String, String> {
    let raw = key_or_url.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let lower = raw.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") && !raw.contains('/') {
        return Ok(raw.to_string());
    }
    let to_parse = if raw.starts_with("http") {
        raw.to_string()
    } else {
        format!("https://www.nhaccuatui.com/{}", raw.trim_start_matches('/'))
    };
    if let Ok(parsed) = url::Url::parse(&to_parse) {
        let pathname = parsed.path().trim_end_matches('/');
        if let Some(cap) = html_playlist_re()?
            .captures(pathname)
            .and_then(|c| c.get(1))
        {
            return Ok(cap.as_str().to_string());
        }
        if let Some(cap) = direct_playlist_re()?
            .captures(pathname)
            .and_then(|c| c.get(1))
        {
            return Ok(cap.as_str().to_string());
        }
        let last_seg = pathname.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
        if let Some(cap) = dot_html_end_re()?.captures(last_seg).and_then(|c| c.get(1)) {
            return Ok(cap.as_str().to_string());
        }
        return Ok(html_ext_end_re()?.replace(last_seg, "").to_string());
    }
    if let Some(cap) = dot_html_any_re()?.captures(raw).and_then(|c| c.get(1)) {
        return Ok(cap.as_str().to_string());
    }
    Ok(raw.to_string())
}

fn normalize_nct_artists(raw_song: &Map<String, Value>) -> Result<Vec<Value>, String> {
    if let Some(arr) = raw_song.get("artist").and_then(Value::as_array)
        && !arr.is_empty()
    {
        return Ok(arr
            .iter()
            .filter_map(|a| {
                let obj = a.as_object();
                let name = js_str_or_empty(obj.and_then(|o| o.get("name")))
                    .trim()
                    .to_string();
                if name.is_empty() {
                    return None;
                }
                let id = js_str_or_empty(first_truthy(
                    obj.and_then(|o| o.get("key")),
                    obj.and_then(|o| o.get("id")),
                ));
                Some(json!({ "id": id, "name": name }))
            })
            .collect());
    }
    let artist_name = js_str_or_empty(raw_song.get("artistName"))
        .trim()
        .to_string();
    if artist_name.is_empty() {
        return Ok(Vec::new());
    }
    let split_re = artist_split_re()?;
    Ok(split_re
        .split(&artist_name)
        .filter_map(|part| {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(json!({ "id": "", "name": trimmed }))
            }
        })
        .collect())
}

/// Normalizes a raw NhacCuaTui song JSON value into the canonical track shape.
pub fn map_song_value(s: &Value) -> Option<Value> {
    let obj = s.as_object()?;
    let key = js_str_or_empty(first_truthy(obj.get("key"), obj.get("id")))
        .trim()
        .to_string();
    if key.is_empty() {
        return None;
    }
    let artists = normalize_nct_artists(obj).ok()?;
    let artist = if let Some(v) = obj.get("artistName").filter(|v| js_is_truthy(v)) {
        js_to_string(v).trim().to_string()
    } else {
        artists
            .iter()
            .filter_map(|a| a.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(", ")
            .trim()
            .to_string()
    };
    let album_obj = obj.get("album").and_then(Value::as_object);
    let cover = js_str_or_empty(first_truthy(obj.get("image"), obj.get("imageShare")))
        .trim()
        .to_string();
    let duration_ms = js_duration_ms(obj.get("duration"));
    let name = js_str_or_empty(first_truthy(obj.get("name"), obj.get("title")))
        .trim()
        .to_string();
    let mut out = Map::new();
    out.insert("id".into(), Value::String(key.clone()));
    out.insert("provider".into(), Value::String("nct".into()));
    out.insert("source".into(), Value::String("nct".into()));
    out.insert("providerSongId".into(), Value::String(key.clone()));
    out.insert("name".into(), Value::String(name.clone()));
    out.insert("title".into(), Value::String(name));
    out.insert("artist".into(), Value::String(artist));
    out.insert("artists".into(), Value::Array(artists));
    out.insert(
        "album".into(),
        Value::String(js_str_or_empty(album_obj.and_then(|a| a.get("name")))),
    );
    out.insert(
        "albumId".into(),
        Value::String(js_str_or_empty(first_truthy(
            album_obj.and_then(|a| a.get("key")),
            album_obj.and_then(|a| a.get("id")),
        ))),
    );
    out.insert("cover".into(), Value::String(cover.clone()));
    out.insert("picUrl".into(), Value::String(cover));
    out.insert("duration".into(), duration_ms.clone());
    out.insert("dt".into(), duration_ms);
    out.insert("playable".into(), Value::Bool(true));
    out.insert(
        "url".into(),
        Value::String(format!("https://www.nhaccuatui.com/song/{key}")),
    );
    Some(Value::Object(out))
}

fn shared_client() -> Result<&'static NctClient, String> {
    static CLIENT: OnceLock<Result<NctClient, String>> = OnceLock::new();
    CLIENT
        .get_or_init(NctClient::new)
        .as_ref()
        .map_err(Clone::clone)
}

/// Port of `searchNct` (`nct-api.js:246`).
pub async fn search_nct(
    keyword: Value,
    limit: Option<f64>,
    offset: Option<f64>,
) -> Result<Value, String> {
    let q = js_str_or_empty(Some(&keyword));
    let lim = js_num_or(limit, 20.0);
    let off = js_num_or(offset, 0.0);
    shared_client()?.search(&q, lim, off).await
}

/// Port of `getNctSongUrl` (`nct-api.js:269`).
pub async fn get_nct_song_url(song_key: Value, options: Option<Value>) -> Result<Value, String> {
    let key = js_str_or_empty(Some(&song_key));
    let quality = options
        .as_ref()
        .and_then(|o| o.get("quality"))
        .filter(|v| js_is_truthy(v))
        .map(js_to_string);
    shared_client()?.song_url(&key, quality.as_deref()).await
}

/// Port of `decryptNctLrcHex` (`nct-api.js:206`).
pub fn decrypt_nct_lrc_hex(hex_text: Value, key: Option<Value>) -> Result<Value, String> {
    let Some(raw) = hex_text.as_str() else {
        return Ok(Value::String(String::new()));
    };
    let key_str = match key {
        Some(ref v) if js_is_truthy(v) => Some(js_to_string(v)),
        _ => None,
    };
    Ok(Value::String(decrypt_lrc_hex_str(raw, key_str.as_deref())?))
}

/// Port of `cleanNctLrcText` (`nct-api.js:182`).
pub fn clean_nct_lrc_text(raw_text: Value) -> Result<Value, String> {
    let input = js_str_or_empty(Some(&raw_text));
    Ok(Value::String(clean_lrc_text_str(&input)?))
}

/// Port of `getNctLyric` (`nct-api.js:320`).
pub async fn get_nct_lyric(song_key: Value) -> Result<Value, String> {
    let key = js_str_or_empty(Some(&song_key));
    shared_client()?.lyric(&key).await
}

/// Port of `getNctCharts` (`nct-api.js:361`).
pub async fn get_nct_charts() -> Result<Value, String> {
    shared_client()?.charts().await
}

/// Port of `getNctChartDetail` (`nct-api.js:377`).
pub async fn get_nct_chart_detail(chart_key: Value) -> Result<Value, String> {
    let key = js_str_or_empty(Some(&chart_key));
    shared_client()?.chart_detail(&key).await
}

/// Port of `getNctTop100` (`nct-api.js:404`).
pub async fn get_nct_top100() -> Result<Value, String> {
    shared_client()?.top_100().await
}

/// Port of `getNctPlaylist` (`nct-api.js:453`).
pub async fn get_nct_playlist(key_or_url: Value) -> Result<Value, String> {
    let raw = js_str_or_empty(Some(&key_or_url));
    shared_client()?.playlist(&raw).await
}

/// Port of `extractNctPlaylistKey` (`nct-api.js:424`).
pub fn extract_nct_playlist_key(key_or_url: Value) -> Result<Value, String> {
    let raw = js_str_or_empty(Some(&key_or_url));
    Ok(Value::String(extract_playlist_key_str(&raw)?))
}

/// Port of `mapNctSong` (`nct-api.js:122`).
pub fn map_nct_song(s: Value) -> Result<Value, String> {
    Ok(map_song_value(&s).unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn rc4_encrypt_hex(plain: &str, key: &str) -> String {
        let mut s_box = [0u8; 256];
        for (i, slot) in s_box.iter_mut().enumerate() {
            *slot = i as u8;
        }
        let kb = key.as_bytes();
        let mut j: u8 = 0;
        for i in 0..256 {
            j = j.wrapping_add(s_box[i]).wrapping_add(kb[i % kb.len()]);
            s_box.swap(i, j as usize);
        }
        let mut out = String::with_capacity(plain.len() * 2);
        let mut i: u8 = 0;
        j = 0;
        for &b in plain.as_bytes() {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s_box[i as usize]);
            s_box.swap(i as usize, j as usize);
            let ks = s_box[s_box[i as usize].wrapping_add(s_box[j as usize]) as usize];
            out.push_str(&format!("{:02X}", b ^ ks));
        }
        out
    }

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
        let handler = std::sync::Arc::new(handler);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let handler = handler.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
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
    fn rc4_decrypt_and_clean_lrc() -> Result<(), String> {
        let raw = "[00:04.66]\r\n[00:19.85]Bóng ai đó nhẹ nhàng\r\n[00:20.42]\r\n[00:20.65]vụt qua nơi đây\r\n[00:21.28]\r\n";
        let hex = rc4_encrypt_hex(raw, DEFAULT_NCT_LRC_KEY);
        let dec = decrypt_lrc_hex_str(&hex, None)?;
        assert_eq!(
            dec,
            "[00:19.85]Bóng ai đó nhẹ nhàng\n[00:20.65]vụt qua nơi đây"
        );
        assert_eq!(decrypt_lrc_hex_str("[00:01.00]Hi", None)?, "[00:01.00]Hi");
        assert_eq!(decrypt_lrc_hex_str("ABC", None)?, "ABC");
        assert_eq!(decrypt_lrc_hex_str("not-hex!", None)?, "not-hex!");
        Ok(())
    }

    #[test]
    fn playlist_key_extraction_variants() -> Result<(), String> {
        assert_eq!(
            extract_playlist_key_str(
                "https://www.nhaccuatui.com/playlist/top-100-pop-usuk.zE23R7bc8e9X.html"
            )?,
            "zE23R7bc8e9X"
        );
        assert_eq!(
            extract_playlist_key_str(
                "https://www.nhaccuatui.com/album/sky-tour.AbCd1234EfGh.html?st=1"
            )?,
            "AbCd1234EfGh"
        );
        assert_eq!(
            extract_playlist_key_str("https://www.nhaccuatui.com/playlist/zE23R7bc8e9X")?,
            "zE23R7bc8e9X"
        );
        assert_eq!(extract_playlist_key_str("zE23R7bc8e9X")?, "zE23R7bc8e9X");
        assert_eq!(extract_playlist_key_str("")?, "");
        Ok(())
    }

    #[tokio::test]
    async fn mock_http_vip_free_and_lyric_endpoints() -> Result<(), String> {
        let base_holder = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let base_ref = base_holder.clone();
        let base = spawn_mock_server(move |path| {
            if path.starts_with("/api/v1/song/detail/vipSong123") {
                return (
                    200,
                    "application/json",
                    json!({
                        "data": {
                            "key": "vipSong123",
                            "duration": 210,
                            "streamURL": [
                                { "stream": "https://vip.nct.vn/128.mp3", "onlyVIP": true, "type": "128" }
                            ]
                        }
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/api/v1/song/detail/freeSong123") {
                return (
                    200,
                    "application/json",
                    json!({
                        "data": {
                            "key": "freeSong123",
                            "duration": 245,
                            "streamURL": [
                                { "stream": "https://free.nct.vn/128.mp3", "onlyVIP": false, "type": "128" },
                                { "stream": "https://free.nct.vn/320.mp3", "onlyVIP": false, "type": "320" },
                                { "stream": "https://vip.nct.vn/lossless.flac", "onlyVIP": true, "type": "lossless" }
                            ]
                        }
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/api/v1/song/lyric/detail") {
                let server_base = base_ref.lock().map(|g| g.clone()).unwrap_or_default();
                return (
                    200,
                    "application/json",
                    json!({
                        "data": {
                            "timedLyric": format!("{server_base}/lrc.hex"),
                            "content": "Line 1<br/>Line 2"
                        }
                    })
                    .to_string(),
                );
            }
            if path == "/lrc.hex" {
                return (200, "text/plain", rc4_encrypt_hex("[00:10.00]Mock LRC\n[00:12.00]\n", DEFAULT_NCT_LRC_KEY));
            }
            (404, "application/json", "{}".to_string())
        })
        .await?;
        if let Ok(mut g) = base_holder.lock() {
            *g = base.clone();
        }

        let client = NctClient::with_base_url(&base)?;
        let vip = client.song_url("vipSong123", None).await?;
        assert_eq!(vip["vipOnly"], Value::Bool(true));
        assert_eq!(vip["reason"], Value::String("vip_required".into()));

        let hq = client.song_url("freeSong123", Some("exhigh")).await?;
        assert_eq!(
            hq["url"],
            Value::String("https://free.nct.vn/320.mp3".into())
        );
        assert_eq!(hq["bitrate"], Value::from(320_000));

        let std_q = client.song_url("freeSong123", Some("standard")).await?;
        assert_eq!(
            std_q["url"],
            Value::String("https://free.nct.vn/128.mp3".into())
        );
        assert_eq!(std_q["bitrate"], Value::from(128_000));

        let lrc = client.lyric("freeSong123").await?;
        assert_eq!(lrc["synced"], Value::Bool(true));
        assert_eq!(lrc["lrc"], Value::String("[00:10.00]Mock LRC".into()));
        assert_eq!(lrc["plainLyrics"], Value::String("Line 1\nLine 2".into()));
        Ok(())
    }
}
