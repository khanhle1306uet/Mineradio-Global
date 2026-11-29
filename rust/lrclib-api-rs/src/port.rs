//! The Rust port of `lrclib-api.js`.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::fmt;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use indexmap::IndexMap;
use regex::Regex;
use reqwest::Client;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;
use url::Url;

use crate::js;

pub const LRCLIB_BASE: &str = "https://lrclib.net";
pub const LRCLIB_USER_AGENT: &str = "Mineradio/2.3.0 (https://github.com/mineradio-vn)";
pub const LRCLIB_CACHE_MAX: usize = 500;
pub const LRCLIB_CACHE_TTL_MS: u128 = 6 * 60 * 60 * 1000;
pub const REQUEST_TIMEOUT_MS: u64 = 10_000;

/// Structured error returned by the pure-Rust [`LrclibClient`] API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LrclibError {
    pub message: String,
    pub status: Option<u16>,
}

impl LrclibError {
    fn new(message: impl Into<String>, status: Option<u16>) -> Self {
        Self {
            message: message.into(),
            status,
        }
    }
}

impl fmt::Display for LrclibError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for LrclibError {}

#[derive(Debug, Clone)]
struct CacheEntry {
    at_ms: u128,
    value: Value,
}

static GLOBAL_LRC_CACHE: OnceLock<Mutex<IndexMap<String, CacheEntry>>> = OnceLock::new();

fn global_cache() -> &'static Mutex<IndexMap<String, CacheEntry>> {
    GLOBAL_LRC_CACHE.get_or_init(|| Mutex::new(IndexMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn get_cached_from(cache: &Mutex<IndexMap<String, CacheEntry>>, key: &str) -> Option<Value> {
    let mut guard = cache.lock().ok()?;
    let entry = guard.get(key)?.clone();
    if now_ms().saturating_sub(entry.at_ms) > LRCLIB_CACHE_TTL_MS {
        guard.shift_remove(key);
        return None;
    }
    guard.shift_remove(key);
    guard.insert(key.to_string(), entry.clone());
    Some(entry.value)
}

fn set_cached_in(cache: &Mutex<IndexMap<String, CacheEntry>>, key: String, value: Value) {
    let Ok(mut guard) = cache.lock() else {
        return;
    };
    if guard.contains_key(&key) {
        guard.shift_remove(&key);
    } else if guard.len() >= LRCLIB_CACHE_MAX {
        guard.shift_remove_index(0);
    }
    guard.insert(
        key,
        CacheEntry {
            at_ms: now_ms(),
            value,
        },
    );
}

/// Pure-Rust LRCLIB client with configurable base URL and isolated or shared LRU cache.
#[derive(Debug)]
pub struct LrclibClient {
    http: Client,
    base_url: String,
    local_cache: Option<Mutex<IndexMap<String, CacheEntry>>>,
}

impl Default for LrclibClient {
    fn default() -> Self {
        Self::new()
    }
}

impl LrclibClient {
    pub fn new() -> Self {
        Self::build(LRCLIB_BASE, None)
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self::build(&base_url.into(), Some(Mutex::new(IndexMap::new())))
    }

    fn build(base_url: &str, local_cache: Option<Mutex<IndexMap<String, CacheEntry>>>) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            local_cache,
        }
    }

    fn cache(&self) -> &Mutex<IndexMap<String, CacheEntry>> {
        match self.local_cache.as_ref() {
            Some(c) => c,
            None => global_cache(),
        }
    }

    pub fn clear_cache(&self) {
        if let Ok(mut guard) = self.cache().lock() {
            guard.clear();
        }
    }

    pub fn clean_title(title: &str) -> String {
        clean_track_title_str(title)
    }

    pub fn clean_artist(artist: &str) -> String {
        clean_artist_name_str(artist)
    }

    pub fn normalize_compare(input: &str) -> String {
        normalize_for_compare(input)
    }

    async fn request_json(&self, endpoint_path: &str) -> Result<(u16, Value), LrclibError> {
        let base = Url::parse(&self.base_url).map_err(|e| LrclibError::new(e.to_string(), None))?;
        let url = base
            .join(endpoint_path)
            .map_err(|e| LrclibError::new(e.to_string(), None))?;
        let res = self
            .http
            .get(url)
            .header(reqwest::header::USER_AGENT, LRCLIB_USER_AGENT)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|err| {
                if err.is_timeout() {
                    LrclibError::new(
                        format!("LRCLIB request timeout ({REQUEST_TIMEOUT_MS}ms)"),
                        None,
                    )
                } else {
                    LrclibError::new(err.to_string(), None)
                }
            })?;

        let status = res.status().as_u16();
        if status == 404 {
            return Ok((404, Value::Null));
        }
        let text = res
            .text()
            .await
            .map_err(|e| LrclibError::new(e.to_string(), Some(status)))?;
        if status >= 400 {
            return Err(LrclibError::new(
                format!("LRCLIB HTTP {status}"),
                Some(status),
            ));
        }
        let data: Value = serde_json::from_str(&text).map_err(|e| {
            LrclibError::new(
                format!("Phản hồi JSON từ LRCLIB không hợp lệ: {e}"),
                Some(status),
            )
        })?;
        Ok((status, data))
    }

    pub async fn fetch_lyrics(&self, arg0: Option<&Value>) -> Result<Value, LrclibError> {
        let opts = match arg0 {
            None => Value::Object(serde_json::Map::new()),
            Some(v) if js::is_undefined(v) => Value::Object(serde_json::Map::new()),
            Some(Value::Null) => {
                return Err(LrclibError::new(
                    "TypeError: Cannot destructure property 'name' of 'undefined' as it is null.",
                    None,
                ));
            }
            Some(v) => v.clone(),
        };

        let raw_title = opts
            .get("name")
            .filter(|v| js_is_truthy(v))
            .or_else(|| opts.get("title").filter(|v| js_is_truthy(v)))
            .cloned()
            .unwrap_or_else(|| Value::String(String::new()));
        let clean_title = clean_track_title_str(&js_to_string_or_empty(&raw_title));
        let artist_raw = opts
            .get("artist")
            .filter(|v| !js::is_undefined(v))
            .map(js_to_string_or_empty)
            .unwrap_or_default();
        let clean_artist = clean_artist_name_str(&artist_raw);
        let clean_album = opts
            .get("album")
            .filter(|v| !js::is_undefined(v))
            .map(js_to_string_or_empty)
            .unwrap_or_default()
            .trim_matches(is_js_ws)
            .to_string();

        let dur_sec = opts
            .get("durationSec")
            .filter(|v| !js::is_undefined(v))
            .map(js_to_number)
            .unwrap_or(0.0);
        let dur_raw = opts
            .get("duration")
            .filter(|v| !js::is_undefined(v))
            .map(js_to_number)
            .unwrap_or(0.0);
        let resolved_dur = if dur_sec > 0.0 {
            js::math_round(dur_sec)
        } else if dur_raw > 1000.0 {
            js::math_round(dur_raw / 1000.0)
        } else {
            js::math_round(if dur_raw.is_nan() || dur_raw == 0.0 {
                0.0
            } else {
                dur_raw
            })
        };

        if clean_title.is_empty() {
            return Ok(format_lrclib_response(None));
        }

        let cache_key = format!(
            "{}|{}|{}|{}",
            clean_title.to_lowercase(),
            clean_artist.to_lowercase(),
            clean_album.to_lowercase(),
            js::number_to_string(resolved_dur)
        );
        if let Some(cached) = get_cached_from(self.cache(), &cache_key) {
            return Ok(cached);
        }

        let mut get_candidate: Option<Value> = None;
        if !clean_artist.is_empty() {
            let qs = {
                let mut ser = url::form_urlencoded::Serializer::new(String::new());
                ser.append_pair("track_name", &clean_title);
                ser.append_pair("artist_name", &clean_artist);
                if !clean_album.is_empty() {
                    ser.append_pair("album_name", &clean_album);
                }
                if resolved_dur > 0.0 {
                    ser.append_pair("duration", &js::number_to_string(resolved_dur));
                }
                ser.finish()
            };
            if let Ok((status, data)) = self.request_json(&format!("/api/get?{qs}")).await
                && status == 200
                && js_is_truthy(&data)
            {
                if data.get("syncedLyrics").is_some_and(js_is_truthy) {
                    let payload = format_lrclib_response(Some(&data));
                    set_cached_in(self.cache(), cache_key, payload.clone());
                    return Ok(payload);
                }
                get_candidate = Some(data);
            }
        }

        let mut candidates: Vec<Value> = Vec::new();
        let primary_q = if clean_artist.is_empty() {
            clean_title.clone()
        } else {
            format!("{clean_title} {clean_artist}")
        };
        if let Ok((_, data)) = self
            .request_json(&format!(
                "/api/search?q={}",
                encode_uri_component(&primary_q)
            ))
            .await
            && let Some(arr) = data.as_array()
        {
            candidates.extend(arr.iter().cloned());
        }

        let has_synced = candidates
            .iter()
            .any(|item| item.get("syncedLyrics").is_some_and(js_is_truthy));
        if (candidates.is_empty() || !has_synced)
            && !clean_artist.is_empty()
            && let Ok((_, data2)) = self
                .request_json(&format!(
                    "/api/search?q={}",
                    encode_uri_component(&clean_title)
                ))
                .await
            && let Some(arr) = data2.as_array()
        {
            candidates.extend(arr.iter().cloned());
        }
        if let Some(cand) = get_candidate {
            candidates.push(cand);
        }

        let target = json!({ "cleanTitle": clean_title, "cleanArtist": clean_artist, "durationSec": js::number(resolved_dur) });
        let mut best: Option<Value> = None;
        let mut best_score = 25.0;
        for item in &candidates {
            if let Ok(score) = score_candidate_f64(item, &target)
                && score > best_score
            {
                best_score = score;
                best = Some(item.clone());
            }
        }

        let payload = format_lrclib_response(best.as_ref());
        set_cached_in(self.cache(), cache_key, payload.clone());
        Ok(payload)
    }
}

fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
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

fn js_to_string_or_empty(value: &Value) -> String {
    if !js_is_truthy(value) {
        String::new()
    } else {
        js_to_str(value, false)
    }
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

fn collapse_ws_and_trim(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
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

fn normalize_for_compare(input: &str) -> String {
    static RE_NON_ALNUM: OnceLock<Regex> = OnceLock::new();
    let re = RE_NON_ALNUM
        .get_or_init(|| Regex::new(r"[^\p{L}\p{N}\s]").expect("INFALLIBLE: static regex"));
    let nfd: String = input
        .nfd()
        .filter(|&c| !('\u{0300}'..='\u{036F}').contains(&c))
        .map(|c| {
            if c == '\u{0111}' || c == '\u{0110}' {
                'd'
            } else {
                c
            }
        })
        .collect();
    collapse_ws_and_trim(&re.replace_all(&nfd.to_lowercase(), " "))
}

fn clean_track_title_str(title: &str) -> String {
    static RE_PIPE: OnceLock<Regex> = OnceLock::new();
    static RE_TOPIC: OnceLock<Regex> = OnceLock::new();
    static RE_TRAILING: OnceLock<Regex> = OnceLock::new();
    static RE_BRACKET: OnceLock<Regex> = OnceLock::new();
    static RE_FEAT: OnceLock<Regex> = OnceLock::new();
    static RE_DASH: OnceLock<Regex> = OnceLock::new();

    let mut text = title.trim_matches(is_js_ws).to_string();
    if text.is_empty() {
        return String::new();
    }

    let re_pipe = RE_PIPE.get_or_init(|| {
        Regex::new(r"\s*\|\s*[^\n\r\u{2028}\u{2029}]*$").expect("INFALLIBLE: static regex")
    });
    let re_topic = RE_TOPIC
        .get_or_init(|| Regex::new(r"\s*[-–—]\s*(?i-u:topic)$").expect("INFALLIBLE: static regex"));
    let re_trailing = RE_TRAILING.get_or_init(|| Regex::new(
        r"\s*[-–—]\s*(?i-u:official(?:(?u:\s)+(?:music(?u:\s)+)?(?:video|mv|audio|lyric(?:(?u:\s)+video)?|visualizer))?|music(?u:\s)+video|mv|audio|lyrics?|lyric(?u:\s)+video|visualizer|live(?:(?u:\s)+performance)?)\s*$"
    ).expect("INFALLIBLE: static regex"));
    let re_bracket = RE_BRACKET.get_or_init(|| Regex::new(
        r"\s*[\(\[]\s*(?:(?i-u:official(?:(?u:\s)+(?:music(?u:\s)+)?(?:video|mv|audio|lyric(?:(?u:\s)+video)?|visualizer))?|music(?u:\s)+video|mv|audio|lyrics?|lyric(?u:\s)+video|visualizer)|(?i-u:live)(?:\s+(?:(?i-u:at)\s+[^\)\]]+|(?i-u:version|session|performance)))?|(?i-u:hd|4k|hq)|(?i-u:vietsub)(?:\s*\+\s*(?i-u:kara(?:oke)?))?|(?i-u:karaoke)|(?i-u:full)\s*(?i-u:mv|audio|hd)|(?i-u:remaster(?:ed)?)(?:\s+[0-9]{4})?|(?i-u:feat|ft|featuring|prod)\.?\s+[^\)\]]+)\s*[\)\]]"
    ).expect("INFALLIBLE: static regex"));
    let re_feat = RE_FEAT.get_or_init(|| {
        Regex::new(r"\s+(?i-u:feat|ft|featuring)\.?\s+[^()\[\]]+$")
            .expect("INFALLIBLE: static regex")
    });
    let re_dash =
        RE_DASH.get_or_init(|| Regex::new(r"[\s\-–—]+$").expect("INFALLIBLE: static regex"));

    text = re_pipe.replace_all(&text, "").into_owned();
    text = re_topic.replace(&text, "").into_owned();
    text = re_trailing.replace(&text, "").into_owned();
    loop {
        let next = re_bracket.replace_all(&text, "").into_owned();
        if next == text {
            break;
        }
        text = next;
    }
    text = re_feat.replace(&text, "").into_owned();
    text = re_dash.replace_all(&text, "").into_owned();
    collapse_ws_and_trim(&text)
}

fn clean_artist_name_str(artist: &str) -> String {
    static RE_TOPIC: OnceLock<Regex> = OnceLock::new();
    static RE_BRACKET: OnceLock<Regex> = OnceLock::new();
    static RE_SPLIT: OnceLock<Regex> = OnceLock::new();

    let trimmed = artist.trim_matches(is_js_ws);
    if trimmed.is_empty() {
        return String::new();
    }

    let re_topic = RE_TOPIC
        .get_or_init(|| Regex::new(r"\s*[-–—]\s*(?i-u:topic)$").expect("INFALLIBLE: static regex"));
    let re_bracket = RE_BRACKET.get_or_init(|| {
        Regex::new(r"\s*[\(\[]\s*(?i-u:official|topic|artist)\s*[\)\]]")
            .expect("INFALLIBLE: static regex")
    });
    let re_split = RE_SPLIT.get_or_init(|| {
        Regex::new(
            r"\s*(?:,|/|&|;|\s+(?-u:\b)(?i-u:feat|ft|featuring|with|vs|x)(?-u:\b)\.?\s+|×)\s*",
        )
        .expect("INFALLIBLE: static regex")
    });

    let t1 = re_topic.replace(trimmed, "");
    let t2 = re_bracket.replace_all(&t1, "");
    let text = collapse_ws_and_trim(&t2);
    let primary = re_split
        .split(&text)
        .next()
        .unwrap_or("")
        .trim_matches(is_js_ws)
        .to_string();
    if primary.is_empty() { text } else { primary }
}

fn token_overlap_ratio(a_norm: &str, b_norm: &str) -> f64 {
    if a_norm.is_empty() || b_norm.is_empty() {
        return 0.0;
    }
    let a: HashSet<&str> = a_norm.split(' ').filter(|s| !s.is_empty()).collect();
    let b: HashSet<&str> = b_norm.split(' ').filter(|s| !s.is_empty()).collect();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let shared = a.iter().filter(|t| b.contains(*t)).count();
    (shared as f64) / (a.len().max(b.len()) as f64)
}

fn is_js_object(value: &Value) -> bool {
    if value.is_array() {
        return true;
    }
    let Some(obj) = value.as_object() else {
        return false;
    };
    !(obj.len() == 1
        && (obj.contains_key("$undefined")
            || obj.contains_key("$num")
            || obj.contains_key("$utf16")))
}

fn score_candidate_f64(item: &Value, target: &Value) -> Result<f64, String> {
    if !is_js_object(item) {
        return Ok(f64::NEG_INFINITY);
    }
    if target.is_null() || js::is_undefined(target) {
        return Err("TypeError: Cannot read properties of null or undefined".to_string());
    }
    let cand_title_raw = item
        .get("trackName")
        .filter(|v| js_is_truthy(v))
        .or_else(|| item.get("name"))
        .map(js_to_string_or_empty)
        .unwrap_or_default();
    let cand_artist_raw = item
        .get("artistName")
        .map(js_to_string_or_empty)
        .unwrap_or_default();
    let target_title_raw = target
        .get("cleanTitle")
        .map(js_to_string_or_empty)
        .unwrap_or_default();
    let target_artist_raw = target
        .get("cleanArtist")
        .map(js_to_string_or_empty)
        .unwrap_or_default();

    let cand_title = normalize_for_compare(&clean_track_title_str(&cand_title_raw));
    let cand_artist = normalize_for_compare(&clean_artist_name_str(&cand_artist_raw));
    let target_title = normalize_for_compare(&target_title_raw);
    let target_artist = normalize_for_compare(&target_artist_raw);
    if cand_title.is_empty() || target_title.is_empty() {
        return Ok(f64::NEG_INFINITY);
    }

    let mut score = if cand_title == target_title {
        50.0
    } else if cand_title.contains(&target_title) || target_title.contains(&cand_title) {
        30.0
    } else {
        let ratio = token_overlap_ratio(&cand_title, &target_title);
        if ratio == 0.0 {
            return Ok(-100.0);
        }
        js::math_round(ratio * 28.0)
    };

    if !target_artist.is_empty() {
        if cand_artist == target_artist {
            score += 35.0;
        } else if !cand_artist.is_empty()
            && (cand_artist.contains(&target_artist) || target_artist.contains(&cand_artist))
        {
            score += 22.0;
        } else {
            let a_ratio = token_overlap_ratio(&cand_artist, &target_artist);
            score += if a_ratio > 0.0 {
                js::math_round(a_ratio * 18.0)
            } else {
                -15.0
            };
        }
    }

    let target_dur = target
        .get("durationSec")
        .filter(|v| js_is_truthy(v))
        .map(js_to_number)
        .unwrap_or(0.0);
    let cand_dur = item
        .get("duration")
        .filter(|v| js_is_truthy(v))
        .map(js_to_number)
        .unwrap_or(0.0);
    if target_dur > 0.0 && cand_dur > 0.0 {
        let diff = (cand_dur - target_dur).abs();
        if diff <= 3.0 {
            score += 25.0;
        } else if diff <= 8.0 {
            score += 15.0;
        } else if diff <= 15.0 {
            score += 5.0;
        } else if diff > 30.0 {
            score -= 25.0;
        }
    }

    if item.get("syncedLyrics").is_some_and(js_is_truthy) {
        score += 30.0;
    } else if item.get("plainLyrics").is_some_and(js_is_truthy) {
        score += 5.0;
    }
    Ok(score)
}

fn format_lrclib_response(best: Option<&Value>) -> Value {
    let synced_lyrics = best
        .and_then(|b| b.get("syncedLyrics"))
        .filter(|v| js_is_truthy(v))
        .map(js_to_string_or_empty)
        .map(|s| s.trim_matches(is_js_ws).to_string())
        .unwrap_or_default();
    let plain_lyrics = best
        .and_then(|b| b.get("plainLyrics"))
        .filter(|v| js_is_truthy(v))
        .map(js_to_string_or_empty)
        .map(|s| s.trim_matches(is_js_ws).to_string())
        .unwrap_or_default();
    let synced = !synced_lyrics.is_empty();
    let instrumental = best
        .and_then(|b| b.get("instrumental"))
        .is_some_and(js_is_truthy);
    json!({ "lrc": synced_lyrics, "tlyric": "", "klyric": "", "plainLyrics": plain_lyrics, "synced": synced, "instrumental": instrumental, "source": "lrclib" })
}

pub fn clean_track_title_for_lyrics(title: Value) -> Result<Value, String> {
    Ok(Value::String(clean_track_title_str(
        &js_to_string_or_empty(&title),
    )))
}
pub fn clean_artist_name_for_lyrics(artist: Value) -> Result<Value, String> {
    Ok(Value::String(clean_artist_name_str(
        &js_to_string_or_empty(&artist),
    )))
}
pub async fn fetch_lrclib_lyrics(arg0: Value) -> Result<Value, String> {
    LrclibClient::new()
        .fetch_lyrics(Some(&arg0))
        .await
        .map_err(|e| e.message)
}
pub fn score_lrclib_candidate(item: Value, target: Value) -> Result<Value, String> {
    Ok(js::number(score_candidate_f64(&item, &target)?))
}
pub fn clear_lrclib_cache() -> Result<Value, String> {
    if let Ok(mut guard) = global_cache().lock() {
        guard.clear();
    }
    Ok(js::undefined())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_lrclib() -> Result<(String, Arc<AtomicUsize>), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let counter = Arc::new(AtomicUsize::new(0));
        let counter_clone = counter.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let cnt = counter_clone.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    cnt.fetch_add(1, Ordering::SeqCst);
                    let path = String::from_utf8_lossy(&buf[..n])
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    let (status, body) = if path.starts_with("/api/get") {
                        (404, r#"{"message":"Not found"}"#)
                    } else {
                        (
                            200,
                            r#"[{"id":1,"trackName":"Lạc Trôi","artistName":"Sơn Tùng M-TP","duration":233,"syncedLyrics":"","plainLyrics":"Người theo hương hoa"},{"id":2,"trackName":"Lạc Trôi","artistName":"Sơn Tùng M-TP","duration":234,"syncedLyrics":"[00:15.00]Người theo hương hoa","plainLyrics":"Người theo hương hoa"}]"#,
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });
        Ok((format!("http://{addr}"), counter))
    }

    #[test]
    fn cleaning_matches_js_tests() -> Result<(), String> {
        assert_eq!(
            clean_track_title_for_lyrics(json!(
                "Hãy Trao Cho Anh (Official MV) [Lyrics] | Sơn Tùng M-TP"
            ))?,
            "Hãy Trao Cho Anh"
        );
        assert_eq!(
            clean_track_title_for_lyrics(json!("Blinding Lights (Official Audio) (Visualizer)"))?,
            "Blinding Lights"
        );
        assert_eq!(
            clean_track_title_for_lyrics(json!(
                "See You Again (feat. Charlie Puth) (Official Video)"
            ))?,
            "See You Again"
        );
        assert_eq!(
            clean_track_title_for_lyrics(json!("Shape of You (Live) - Topic"))?,
            "Shape of You"
        );
        assert_eq!(
            clean_artist_name_for_lyrics(json!("Sơn Tùng M-TP - Topic"))?,
            "Sơn Tùng M-TP"
        );
        assert_eq!(
            clean_artist_name_for_lyrics(json!("Sơn Tùng M-TP, Snoop Dogg"))?,
            "Sơn Tùng M-TP"
        );
        Ok(())
    }

    #[tokio::test]
    async fn client_search_fallback_and_lru_cache() -> Result<(), Box<dyn std::error::Error>> {
        let (base, calls) = spawn_mock_lrclib().await?;
        let client = LrclibClient::with_base_url(base);
        let res1 = client.fetch_lyrics(Some(&json!({ "name": "Lạc Trôi (Official Video)", "artist": "Sơn Tùng M-TP - Topic", "durationSec": 235 }))).await?;
        assert_eq!(res1["synced"], true);
        assert_eq!(res1["source"], "lrclib");
        assert!(res1["lrc"].as_str().unwrap_or("").contains("[00:15.00]"));
        let before = calls.load(Ordering::SeqCst);
        let res2 = client
            .fetch_lyrics(Some(
                &json!({ "name": "Lạc Trôi", "artist": "Sơn Tùng M-TP", "durationSec": 235 }),
            ))
            .await?;
        assert_eq!(res2["lrc"], res1["lrc"]);
        assert_eq!(calls.load(Ordering::SeqCst), before);
        Ok(())
    }
}
