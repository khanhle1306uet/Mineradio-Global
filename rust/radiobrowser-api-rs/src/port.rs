//! The Rust port of `radiobrowser-api.js`.

#![forbid(unsafe_code)]

use std::fmt;
use std::time::Duration;

use reqwest::Client;
use serde_json::{Map, Value, json};
use url::Url;

use crate::js;

pub const RADIOBROWSER_MIRRORS: [&str; 4] = [
    "https://de1.api.radio-browser.info",
    "https://de2.api.radio-browser.info",
    "https://nl1.api.radio-browser.info",
    "https://fi1.api.radio-browser.info",
];
pub const USER_AGENT: &str = "Mineradio-Global/3.0.0";
pub const FALLBACK_RADIO_COVER: &str = "https://www.radio-browser.info/favicon.ico";
pub const REQUEST_TIMEOUT_MS: u64 = 10_000;

/// Structured error returned by the pure-Rust [`RadioBrowserClient`] API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioError {
    pub code: String,
    pub message: String,
    pub status: Option<u16>,
}

impl RadioError {
    fn new(code: impl Into<String>, message: impl Into<String>, status: Option<u16>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            status,
        }
    }
}

impl fmt::Display for RadioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RadioError {}

/// Pure-Rust Radio Browser API client with configurable mirror list for tests and `rust/app`.
#[derive(Debug, Clone)]
pub struct RadioBrowserClient {
    http: Client,
    mirrors: Vec<String>,
    enforce_ssrf_on_mirrors: bool,
}

impl Default for RadioBrowserClient {
    fn default() -> Self {
        Self::new()
    }
}

impl RadioBrowserClient {
    pub fn new() -> Self {
        Self::build(
            RADIOBROWSER_MIRRORS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            true,
        )
    }

    pub fn with_mirrors(mirrors: Vec<String>) -> Self {
        Self::build(
            mirrors
                .into_iter()
                .map(|m| m.trim_end_matches('/').to_string())
                .collect(),
            false,
        )
    }

    fn build(mirrors: Vec<String>, enforce_ssrf: bool) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            http,
            mirrors,
            enforce_ssrf_on_mirrors: enforce_ssrf,
        }
    }

    async fn fetch_mirror_json(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Value, RadioError> {
        let clean = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        let mut last_err: Option<RadioError> = None;
        for mirror in &self.mirrors {
            let mut url = Url::parse(&format!("{mirror}{clean}")).map_err(|_| {
                RadioError::new(
                    "RADIO_INVALID_URL",
                    "Invalid or unsafe Radio Browser API URL.",
                    None,
                )
            })?;
            {
                let mut pairs = url.query_pairs_mut();
                for (k, v) in params {
                    if !v.is_empty() {
                        pairs.append_pair(k, v);
                    }
                }
            }
            let target_url = if self.enforce_ssrf_on_mirrors {
                assert_valid_http_url(&Value::String(url.to_string()), "Radio Browser API URL")?
            } else {
                url.to_string()
            };
            match self
                .http
                .get(&target_url)
                .header(reqwest::header::USER_AGENT, USER_AGENT)
                .header(reqwest::header::ACCEPT, "application/json")
                .send()
                .await
            {
                Ok(res) => {
                    let status = res.status().as_u16();
                    if !res.status().is_success() {
                        let code = if status == 404 {
                            "RADIO_NOT_FOUND"
                        } else {
                            "RADIO_API_ERROR"
                        };
                        let err = RadioError::new(
                            code,
                            format!("Radio Browser returned HTTP {status}."),
                            Some(status),
                        );
                        if status >= 500 {
                            last_err = Some(err);
                            continue;
                        }
                        return Err(err);
                    }
                    match res.json::<Value>().await {
                        Ok(data) => return Ok(data),
                        Err(e) => {
                            last_err = Some(RadioError::new("RADIO_API_ERROR", e.to_string(), None))
                        }
                    }
                }
                Err(err) => {
                    if err.is_timeout() {
                        last_err = Some(RadioError::new(
                            "RADIO_TIMEOUT",
                            format!("Radio Browser request timed out ({REQUEST_TIMEOUT_MS}ms)."),
                            None,
                        ));
                        continue;
                    }
                    last_err = Some(RadioError::new("RADIO_API_ERROR", err.to_string(), None));
                }
            }
        }
        Err(last_err.unwrap_or_else(|| {
            RadioError::new("RADIO_API_ERROR", "All Radio Browser mirrors failed.", None)
        }))
    }

    pub async fn search_stations(
        &self,
        keywords: &Value,
        opts: Option<&Value>,
    ) -> Result<Value, RadioError> {
        let (limit, country_code, tag) = parse_station_opts(opts, 20.0, 100.0);
        let query = normalize_text(keywords);
        let mut params = vec![
            ("limit", js::number_to_string(limit)),
            ("hidebroken", "true".into()),
            ("order", "clickcount".into()),
            ("reverse", "true".into()),
        ];
        if !query.is_empty() {
            params.push(("name", query));
        }
        if !country_code.is_empty() {
            params.push(("countrycode", country_code));
        }
        if !tag.is_empty() {
            params.push(("tag", tag));
        }
        let data = self
            .fetch_mirror_json("/json/stations/search", &params)
            .await?;
        Ok(format_station_list(&data, limit))
    }

    pub async fn top_stations(&self, opts: Option<&Value>) -> Result<Value, RadioError> {
        let (limit, country_code, tag) = parse_station_opts(opts, 20.0, 100.0);
        let data = if !country_code.is_empty() || !tag.is_empty() {
            let mut params = vec![
                ("limit", js::number_to_string(limit)),
                ("hidebroken", "true".into()),
                ("order", "votes".into()),
                ("reverse", "true".into()),
            ];
            if !country_code.is_empty() {
                params.push(("countrycode", country_code));
            }
            if !tag.is_empty() {
                params.push(("tag", tag));
            }
            self.fetch_mirror_json("/json/stations/search", &params)
                .await?
        } else {
            let lim_str = js::number_to_string(limit);
            self.fetch_mirror_json(
                &format!("/json/stations/topvote/{lim_str}"),
                &[("hidebroken", "true".into())],
            )
            .await?
        };
        Ok(format_station_list(&data, limit))
    }

    pub async fn countries(&self, limit: Option<f64>) -> Result<Value, RadioError> {
        let raw = limit.unwrap_or(30.0);
        let lim = if raw.is_nan() || raw == 0.0 {
            30.0
        } else {
            raw
        };
        let safe_limit = js_math_max(1.0, js_math_min(250.0, lim));
        let max_items = if safe_limit.is_finite() && safe_limit >= 0.0 {
            safe_limit.trunc() as usize
        } else {
            0
        };
        let data = self
            .fetch_mirror_json(
                "/json/countries",
                &[
                    ("order", "stationcount".into()),
                    ("reverse", "true".into()),
                    ("hidebroken", "true".into()),
                ],
            )
            .await?;
        let list = data.as_array().map(|a| a.as_slice()).unwrap_or(&[]).iter()
            .filter(|c| js_is_truthy(c) && !normalize_text(c.get("name").unwrap_or(&Value::Null)).is_empty())
            .take(max_items)
            .map(|c| {
                let name = normalize_text(c.get("name").unwrap_or(&Value::Null));
                let code = normalize_text(c.get("iso_3166_1").unwrap_or(&Value::Null)).to_uppercase();
                let count = js_number_or_zero(c.get("stationcount").unwrap_or(&Value::Null));
                json!({ "name": name, "code": code, "countryCode": code, "stationCount": js::number(count) })
            })
            .collect();
        Ok(Value::Array(list))
    }

    pub async fn station_url(&self, stationuuid: &Value) -> Result<Value, RadioError> {
        let uuid = normalize_text(stationuuid);
        if !is_valid_station_uuid(&uuid) {
            return Err(RadioError::new(
                "RADIO_INVALID_UUID",
                "Invalid Radio Browser station UUID.",
                None,
            ));
        }
        let url_path = format!("/json/url/{uuid}");
        let meta_params = [("uuids", uuid.clone())];
        let click_fut = self.fetch_mirror_json(&url_path, &[]);
        let meta_fut = async {
            self.fetch_mirror_json("/json/stations/byuuid", &meta_params)
                .await
                .unwrap_or_else(|_| json!([]))
        };
        let (click_res_r, meta_list) = futures::join!(click_fut, meta_fut);
        let click_res = click_res_r?;
        let track = meta_list
            .as_array()
            .and_then(|a| a.first())
            .map(map_station_value)
            .filter(|v| !v.is_null());
        let click_url = sanitize_http_url(click_res.get("url").unwrap_or(&Value::Null), "");
        let resolved_url = if !click_url.is_empty() {
            click_url
        } else {
            track
                .as_ref()
                .and_then(|t| t.get("url"))
                .map(|u| sanitize_http_url(u, ""))
                .unwrap_or_default()
        };
        if resolved_url.is_empty() {
            return Err(RadioError::new(
                "RADIO_STREAM_UNAVAILABLE",
                "Radio station stream URL is missing or unsafe.",
                None,
            ));
        }
        let codec = track
            .as_ref()
            .and_then(|t| t.get("codec"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let track_br = track
            .as_ref()
            .and_then(|t| t.get("bitrate"))
            .filter(|v| js_is_truthy(v))
            .map(js_to_number)
            .unwrap_or(0.0);
        let bitrate = if track_br != 0.0 {
            track_br * 1000.0
        } else {
            128_000.0
        };
        let mime_type = guess_radio_mime_type(&codec, &resolved_url);
        let click_ok = js_is_truthy(&click_res) && click_res.get("ok") != Some(&Value::Bool(false));
        let fb_name = {
            let n = normalize_text(click_res.get("name").unwrap_or(&Value::Null));
            if n.is_empty() { "Live Radio".into() } else { n }
        };
        let out_track = track.unwrap_or_else(|| json!({
            "id": uuid, "provider": "radio", "source": "radio", "providerSongId": uuid,
            "name": fb_name, "title": fb_name, "artist": "Global Radio",
            "artists": [{ "id": "", "name": "Global Radio" }], "album": "Live FM / Internet Radio",
            "albumId": "", "cover": FALLBACK_RADIO_COVER, "picUrl": FALLBACK_RADIO_COVER,
            "duration": 0, "dt": 0, "playable": true, "url": resolved_url, "isLiveStream": true,
        }));
        Ok(json!({
            "url": resolved_url, "bitrate": js::number(bitrate), "type": mime_type, "mimeType": mime_type,
            "codec": codec, "isLiveStream": true, "clickOk": click_ok, "source": "radio", "track": out_track,
        }))
    }
}

fn parse_station_opts(
    opts: Option<&Value>,
    default_limit: f64,
    max_limit: f64,
) -> (f64, String, String) {
    let options = opts.filter(|v| v.is_object());
    let lim_raw = options
        .and_then(|o| o.get("limit"))
        .filter(|v| js_is_truthy(v))
        .map(js_to_number)
        .filter(|n| !n.is_nan() && *n != 0.0)
        .unwrap_or(default_limit);
    let limit = js_math_max(1.0, js_math_min(max_limit, lim_raw));
    let cc = options
        .and_then(|o| o.get("countryCode"))
        .map(normalize_text)
        .unwrap_or_default()
        .to_uppercase();
    let tag = options
        .and_then(|o| o.get("tag"))
        .map(normalize_text)
        .unwrap_or_default();
    (limit, cc, tag)
}

fn format_station_list(data: &Value, limit: f64) -> Value {
    let max_items = if limit.is_finite() && limit >= 0.0 {
        limit.trunc() as usize
    } else {
        0
    };
    let songs: Vec<Value> = data
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .map(map_station_value)
        .filter(|s| !s.is_null() && s.get("playable").and_then(|v| v.as_bool()).unwrap_or(false))
        .take(max_items)
        .collect();
    let total = songs.len();
    json!({ "songs": songs, "tracks": songs, "stations": songs, "total": total, "hasMore": false })
}

fn is_js_ws(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

fn js_to_str(value: &Value, in_array: bool) -> String {
    if value.is_null() || js::is_undefined(value) {
        return if in_array {
            ""
        } else if value.is_null() {
            "null"
        } else {
            "undefined"
        }
        .to_string();
    }
    if let Some(n) = js::as_number(value) {
        return js::number_to_string(n);
    }
    match value {
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .map(|e| js_to_str(e, true))
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(obj) => {
            if obj.len() == 1
                && obj.contains_key("$utf16")
                && let Some(u) = js::string_units(value)
            {
                return String::from_utf16_lossy(&u);
            }
            "[object Object]".to_string()
        }
        Value::Null | Value::Number(_) => String::new(),
    }
}

pub fn normalize_text(value: &Value) -> String {
    if value.is_null() || js::is_undefined(value) {
        return String::new();
    }
    let raw = js_to_str(value, false);
    let mut out = String::with_capacity(raw.len());
    let mut prev_ws = false;
    for ch in raw.chars() {
        if is_js_ws(ch) {
            if !out.is_empty() && !prev_ws {
                out.push(' ');
            }
            prev_ws = true;
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn js_is_truthy(value: &Value) -> bool {
    if value.is_null() || js::is_undefined(value) {
        return false;
    }
    if let Some(n) = js::as_number(value) {
        return n != 0.0 && !n.is_nan();
    }
    match value {
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
        Value::Null | Value::Number(_) => false,
    }
}

fn js_to_number(value: &Value) -> f64 {
    if value.is_null() {
        return 0.0;
    }
    if js::is_undefined(value) {
        return f64::NAN;
    }
    if let Some(n) = js::as_number(value) {
        return n;
    }
    match value {
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::String(s) => match s.trim_matches(is_js_ws) {
            "" => 0.0,
            "Infinity" | "+Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            t => t.parse::<f64>().unwrap_or(f64::NAN),
        },
        Value::Array(a) => {
            if a.is_empty() {
                0.0
            } else if a.len() == 1 {
                js_to_number(&a[0])
            } else {
                f64::NAN
            }
        }
        Value::Object(_) => f64::NAN,
        Value::Null | Value::Number(_) => 0.0,
    }
}

fn js_number_or_zero(value: &Value) -> f64 {
    if !js_is_truthy(value) {
        return 0.0;
    }
    let n = js_to_number(value);
    if n.is_nan() || n == 0.0 { 0.0 } else { n }
}

fn js_math_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else {
        b
    }
}

fn js_math_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else {
        b
    }
}

fn is_private_or_unsafe_host(hostname: &str) -> bool {
    let mut host = hostname.to_ascii_lowercase();
    if let Some(r) = host.strip_prefix('[') {
        host = r.to_string();
    }
    if let Some(r) = host.strip_suffix(']') {
        host = r.to_string();
    }
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host == "0.0.0.0"
        || host == "::1"
        || host.starts_with("fe80:")
        || host.starts_with("fc")
        || host.starts_with("fd")
    {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
        && let (Ok(a), Ok(b)) = (parts[0].parse::<u16>(), parts[1].parse::<u16>())
    {
        return a == 10
            || a == 127
            || a == 0
            || (a == 169 && b == 254)
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168);
    }
    false
}

pub fn sanitize_http_url(raw_url: &Value, fallback: &str) -> String {
    let input = normalize_text(raw_url);
    if input.is_empty() {
        return fallback.to_string();
    }
    let Ok(parsed) = Url::parse(&input) else {
        return fallback.to_string();
    };
    if (parsed.scheme() != "http" && parsed.scheme() != "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || is_private_or_unsafe_host(parsed.host_str().unwrap_or(""))
    {
        return fallback.to_string();
    }
    parsed.to_string()
}

pub fn assert_valid_http_url(raw_url: &Value, label: &str) -> Result<String, RadioError> {
    let safe = sanitize_http_url(raw_url, "");
    if safe.is_empty() {
        return Err(RadioError::new(
            "RADIO_INVALID_URL",
            format!("Invalid or unsafe {label}."),
            None,
        ));
    }
    Ok(safe)
}

fn is_valid_station_uuid(value: &str) -> bool {
    (8..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn parse_radio_tags(raw_tags: &Value) -> Vec<String> {
    if let Some(arr) = raw_tags.as_array() {
        return arr
            .iter()
            .map(normalize_text)
            .filter(|t| !t.is_empty())
            .collect();
    }
    let str_val = normalize_text(raw_tags);
    if str_val.is_empty() {
        return Vec::new();
    }
    str_val
        .split(',')
        .map(|t| normalize_text(&Value::String(t.to_string())))
        .filter(|t| !t.is_empty())
        .collect()
}

fn format_country_label(country: &str, country_code: &str) -> String {
    let raw = normalize_text(&Value::String(country.to_string()));
    if raw.is_empty() {
        return if !country_code.is_empty() {
            country_code.to_string()
        } else {
            "Global Radio".to_string()
        };
    }
    match raw.to_lowercase().as_str() {
        "the united kingdom of great britain and northern ireland"
        | "united kingdom of great britain and northern ireland" => "United Kingdom".into(),
        "the united states of america" | "united states of america" => "United States".into(),
        "the russian federation" | "russian federation" => "Russia".into(),
        "the netherlands" => "Netherlands".into(),
        "the united arab emirates" | "united arab emirates" => "UAE".into(),
        "republic of korea" | "korea, republic of" => "South Korea".into(),
        "viet nam" => "Vietnam".into(),
        "islamic republic of iran" => "Iran".into(),
        "bolivarian republic of venezuela" => "Venezuela".into(),
        _ => raw,
    }
}

fn guess_radio_mime_type(codec: &str, url: &str) -> &'static str {
    let (c, u) = (codec.to_lowercase(), url.to_lowercase());
    if c.contains("aac") || u.contains(".aac") {
        "audio/aac"
    } else if c.contains("ogg") || u.contains(".ogg") {
        "audio/ogg"
    } else if c.contains("flac") || u.contains(".flac") {
        "audio/flac"
    } else if u.contains(".m3u8") {
        "application/vnd.apple.mpegurl"
    } else {
        "audio/mpeg"
    }
}

fn map_station_value(raw: &Value) -> Value {
    if !raw.is_object() {
        return Value::Null;
    }
    let id = normalize_text(
        raw.get("stationuuid")
            .filter(|v| js_is_truthy(v))
            .or_else(|| raw.get("id"))
            .unwrap_or(&Value::Null),
    );
    if id.is_empty() {
        return Value::Null;
    }
    let name = {
        let n = normalize_text(raw.get("name").unwrap_or(&Value::Null));
        if n.is_empty() { "Live Radio".into() } else { n }
    };
    let resolved = sanitize_http_url(raw.get("url_resolved").unwrap_or(&Value::Null), "");
    let stream_url = if !resolved.is_empty() {
        resolved
    } else {
        sanitize_http_url(raw.get("url").unwrap_or(&Value::Null), "")
    };
    let raw_country = normalize_text(raw.get("country").unwrap_or(&Value::Null));
    let country_code =
        normalize_text(raw.get("countrycode").unwrap_or(&Value::Null)).to_uppercase();
    let country = format_country_label(&raw_country, &country_code);
    let bitrate = js_number_or_zero(raw.get("bitrate").unwrap_or(&Value::Null));
    let cover = {
        let f = sanitize_http_url(raw.get("favicon").unwrap_or(&Value::Null), "");
        if f.is_empty() {
            FALLBACK_RADIO_COVER.into()
        } else {
            f
        }
    };
    let first_part = if !country.is_empty() {
        country.clone()
    } else if !country_code.is_empty() {
        country_code.clone()
    } else {
        "Global Radio".into()
    };
    let artist_label = if bitrate != 0.0 {
        format!("{first_part} - {} kbps", js::number_to_string(bitrate))
    } else {
        first_part
    };
    let tags = parse_radio_tags(raw.get("tags").unwrap_or(&Value::Null));
    let state = normalize_text(raw.get("state").unwrap_or(&Value::Null));
    let codec = normalize_text(raw.get("codec").unwrap_or(&Value::Null));
    let meta_fallback = if !tags.is_empty() {
        tags.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
    } else if !codec.is_empty() {
        format!("{} Live", codec.to_uppercase())
    } else {
        "Live FM Radio".into()
    };
    let clean_album = if !state.is_empty()
        && state.to_lowercase() != country.to_lowercase()
        && state.to_lowercase() != raw_country.to_lowercase()
    {
        state
    } else {
        meta_fallback
    };
    let votes = js_number_or_zero(raw.get("votes").unwrap_or(&Value::Null));
    let artists_name = if country.is_empty() {
        "Global Radio"
    } else {
        country.as_str()
    };

    let mut map = Map::new();
    map.insert("id".into(), Value::String(id.clone()));
    map.insert("provider".into(), Value::String("radio".into()));
    map.insert("source".into(), Value::String("radio".into()));
    map.insert("providerSongId".into(), Value::String(id));
    map.insert("name".into(), Value::String(name.clone()));
    map.insert("title".into(), Value::String(name));
    map.insert("artist".into(), Value::String(artist_label));
    map.insert(
        "artists".into(),
        json!([{ "id": country_code, "name": artists_name }]),
    );
    map.insert("album".into(), Value::String(clean_album));
    map.insert("albumId".into(), Value::String(country_code.clone()));
    map.insert("cover".into(), Value::String(cover.clone()));
    map.insert("picUrl".into(), Value::String(cover));
    map.insert("duration".into(), json!(0));
    map.insert("dt".into(), json!(0));
    map.insert("playable".into(), Value::Bool(!stream_url.is_empty()));
    map.insert("url".into(), Value::String(stream_url));
    map.insert("isLiveStream".into(), Value::Bool(true));
    map.insert("country".into(), Value::String(country));
    map.insert("countryCode".into(), Value::String(country_code));
    map.insert("codec".into(), Value::String(codec));
    map.insert("bitrate".into(), js::number(bitrate));
    map.insert("votes".into(), js::number(votes));
    if !tags.is_empty() {
        map.insert(
            "tags".into(),
            Value::Array(tags.into_iter().map(Value::String).collect()),
        );
    }
    Value::Object(map)
}

pub async fn search_radio_stations(keywords: Value, opts: Option<Value>) -> Result<Value, String> {
    RadioBrowserClient::new()
        .search_stations(&keywords, opts.as_ref())
        .await
        .map_err(|e| e.message)
}
pub async fn get_top_radio_stations(opts: Option<Value>) -> Result<Value, String> {
    RadioBrowserClient::new()
        .top_stations(opts.as_ref())
        .await
        .map_err(|e| e.message)
}
pub async fn get_radio_countries(limit: Option<f64>) -> Result<Value, String> {
    RadioBrowserClient::new()
        .countries(limit)
        .await
        .map_err(|e| e.message)
}
pub async fn get_radio_station_url(stationuuid: Value) -> Result<Value, String> {
    RadioBrowserClient::new()
        .station_url(&stationuuid)
        .await
        .map_err(|e| e.message)
}
pub fn map_radio_station(raw: Value) -> Result<Value, String> {
    Ok(map_station_value(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_mirror(
        routes: Vec<(&'static str, u16, &'static str)>,
    ) -> Result<String, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (status, body) = routes
                        .iter()
                        .find(|(p, _, _)| path.starts_with(p))
                        .map(|(_, s, b)| (*s, *b))
                        .unwrap_or((404, "not found"));
                    let resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });
        Ok(format!("http://{addr}"))
    }

    #[test]
    fn map_radio_station_contract_and_country_labels() -> Result<(), Box<dyn std::error::Error>> {
        let station = json!({
            "stationuuid": "78012206-1aa1-11e9-a80b-52543be04c81", "name": "  Mango   FM  ",
            "url": "https://stream.example.org/mango.mp3", "url_resolved": "https://stream.example.org/mango-live.mp3",
            "favicon": "", "tags": "jazz, chill, lofi", "country": "the united kingdom of great britain and northern ireland",
            "countrycode": "gb", "codec": "MP3", "bitrate": 192, "votes": 420
        });
        let mapped = map_radio_station(station)?;
        assert_eq!(mapped["name"], "Mango FM");
        assert_eq!(mapped["country"], "United Kingdom");
        assert_eq!(mapped["cover"], FALLBACK_RADIO_COVER);
        assert_eq!(mapped["playable"], true);
        assert_eq!(mapped["isLiveStream"], true);
        assert_eq!(mapped["tags"], json!(["jazz", "chill", "lofi"]));
        Ok(())
    }

    #[tokio::test]
    async fn client_mirror_failover_and_click_tracking() -> Result<(), Box<dyn std::error::Error>> {
        let bad = spawn_mock_mirror(vec![("/", 503, "unavailable")]).await?;
        let good = spawn_mock_mirror(vec![
            ("/json/stations/search", 200, r#"[{"stationuuid":"78012206-1aa1-11e9-a80b-52543be04c81","name":"Mango FM","url_resolved":"https://stream.example.org/mango-live.mp3","country":"Germany","countrycode":"de","codec":"MP3","bitrate":192}]"#),
            ("/json/url/78012206-1aa1-11e9-a80b-52543be04c81", 200, r#"{"ok":true,"stationuuid":"78012206-1aa1-11e9-a80b-52543be04c81","name":"Mango FM","url":"https://stream.example.org/mango-live.mp3"}"#),
            ("/json/stations/byuuid", 200, r#"[{"stationuuid":"78012206-1aa1-11e9-a80b-52543be04c81","name":"Mango FM","url_resolved":"https://stream.example.org/mango-live.mp3","country":"Germany","countrycode":"de","codec":"MP3","bitrate":192}]"#),
        ]).await?;
        let client = RadioBrowserClient::with_mirrors(vec![bad, good]);
        assert_eq!(
            client
                .search_stations(
                    &json!("mango"),
                    Some(&json!({"limit": 5, "countryCode": "DE"}))
                )
                .await?["total"],
            1
        );
        let url_res = client
            .station_url(&json!("78012206-1aa1-11e9-a80b-52543be04c81"))
            .await?;
        assert_eq!(url_res["url"], "https://stream.example.org/mango-live.mp3");
        assert_eq!(url_res["clickOk"], true);
        assert_eq!(
            client
                .station_url(&json!("bad"))
                .await
                .err()
                .map(|e| e.code),
            Some("RADIO_INVALID_UUID".into())
        );
        Ok(())
    }
}
