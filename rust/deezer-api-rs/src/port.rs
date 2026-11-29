//! The Rust port of `deezer-api.js`.

#![forbid(unsafe_code)]

use std::fmt;
use std::time::Duration;

use reqwest::Client;
use serde_json::{Value, json};
use url::Url;

use crate::js;

pub const DEEZER_API_BASE: &str = "https://api.deezer.com";
pub const USER_AGENT: &str = "Mineradio-Global/3.0.0";
pub const REQUEST_TIMEOUT_MS: u64 = 10_000;

/// Structured error returned by the pure-Rust [`DeezerClient`] API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeezerError {
    pub code: String,
    pub message: String,
    pub status: Option<u16>,
}

impl DeezerError {
    fn new(code: impl Into<String>, message: impl Into<String>, status: Option<u16>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            status,
        }
    }
}

impl fmt::Display for DeezerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for DeezerError {}

/// Pure-Rust Deezer API client with configurable base URL for tests and `rust/app`.
#[derive(Debug, Clone)]
pub struct DeezerClient {
    http: Client,
    base_url: String,
    enforce_ssrf_on_base: bool,
}

impl Default for DeezerClient {
    fn default() -> Self {
        Self::new()
    }
}

impl DeezerClient {
    pub fn new() -> Self {
        Self::build(DEEZER_API_BASE, true)
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self::build(&base_url.into(), false)
    }

    fn build(base_url: &str, enforce_ssrf: bool) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            enforce_ssrf_on_base: enforce_ssrf,
        }
    }

    async fn fetch_json(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Value, DeezerError> {
        let clean = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        let mut url = Url::parse(&format!("{}{clean}", self.base_url)).map_err(|_| {
            DeezerError::new(
                "DEEZER_INVALID_URL",
                "Invalid or unsafe Deezer API URL.",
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
        let target_url = if self.enforce_ssrf_on_base {
            assert_valid_http_url(&Value::String(url.to_string()), "Deezer API URL")?
        } else {
            url.to_string()
        };

        let res = self
            .http
            .get(&target_url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|err| {
                if err.is_timeout() {
                    DeezerError::new(
                        "DEEZER_TIMEOUT",
                        format!("Deezer request timed out ({REQUEST_TIMEOUT_MS}ms)."),
                        None,
                    )
                } else {
                    DeezerError::new("DEEZER_NETWORK_ERROR", err.to_string(), None)
                }
            })?;

        let status = res.status().as_u16();
        if !res.status().is_success() {
            let code = if status == 404 {
                "DEEZER_NOT_FOUND"
            } else {
                "DEEZER_API_ERROR"
            };
            return Err(DeezerError::new(
                code,
                format!("Deezer API returned HTTP {status}."),
                Some(status),
            ));
        }

        let data: Value = res
            .json()
            .await
            .map_err(|e| DeezerError::new("DEEZER_API_ERROR", e.to_string(), Some(status)))?;
        if let Some(err_obj) = data.get("error").filter(|e| js_is_truthy(e)) {
            let msg = err_obj
                .get("message")
                .filter(|v| js_is_truthy(v))
                .or_else(|| err_obj.get("type").filter(|v| js_is_truthy(v)))
                .cloned()
                .unwrap_or_else(|| Value::String("Deezer API error".to_string()));
            let code = if err_obj.get("code").map(js_to_number).unwrap_or(0.0) == 800.0 {
                "DEEZER_NOT_FOUND"
            } else {
                "DEEZER_API_ERROR"
            };
            return Err(DeezerError::new(code, normalize_text(&msg), None));
        }
        Ok(data)
    }

    pub async fn search(&self, keywords: &Value, limit: Option<f64>) -> Result<Value, DeezerError> {
        let q = normalize_text(keywords);
        if q.is_empty() {
            return Ok(json!({ "songs": [], "tracks": [], "total": 0, "hasMore": false }));
        }
        let safe_limit = clamp_limit(limit, 12.0);
        let data = self
            .fetch_json(
                "/search",
                &[("q", q), ("limit", js::number_to_string(safe_limit))],
            )
            .await?;
        let raw_list = data
            .get("data")
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        let max_items = if safe_limit.is_finite() && safe_limit >= 0.0 {
            safe_limit.trunc() as usize
        } else {
            0
        };
        let songs: Vec<Value> = raw_list
            .iter()
            .map(|i| map_track_value(i, None))
            .filter(|v| !v.is_null())
            .take(max_items)
            .collect();
        let total = data
            .get("total")
            .filter(|v| js_is_truthy(v))
            .map(js_to_number)
            .unwrap_or(songs.len() as f64);
        let has_more = data.get("next").is_some_and(js_is_truthy);
        Ok(
            json!({ "songs": songs, "tracks": songs, "total": js::number(total), "hasMore": has_more }),
        )
    }

    pub async fn charts(&self, limit: Option<f64>) -> Result<Value, DeezerError> {
        let safe_limit = clamp_limit(limit, 20.0);
        let tracks_params = [("limit", js::number_to_string(safe_limit))];
        let pl_params = [("limit", "10".to_string())];
        let tracks_fut = self.fetch_json("/chart/0/tracks", &tracks_params);
        let pl_fut = async {
            self.fetch_json("/chart/0/playlists", &pl_params)
                .await
                .unwrap_or_else(|_| json!({ "data": [] }))
        };
        let (tracks_res, playlists_data) = futures::join!(tracks_fut, pl_fut);
        let tracks_data = tracks_res?;
        let max_items = if safe_limit.is_finite() && safe_limit >= 0.0 {
            safe_limit.trunc() as usize
        } else {
            0
        };
        let songs: Vec<Value> = tracks_data
            .get("data")
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|i| map_track_value(i, None))
            .filter(|v| !v.is_null())
            .take(max_items)
            .collect();
        let playlists: Vec<Value> = playlists_data
            .get("data")
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|pl| map_deezer_playlist_summary(pl, &[]))
            .filter(|pl| {
                pl.get("id")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.is_empty())
            })
            .collect();
        Ok(json!({ "songs": songs, "tracks": songs, "playlists": playlists }))
    }

    pub async fn playlist(&self, playlist_id: &Value) -> Result<Value, DeezerError> {
        let id = normalize_text(playlist_id);
        if !is_valid_deezer_id(&id) {
            return Err(DeezerError::new(
                "DEEZER_INVALID_ID",
                "Invalid Deezer playlist ID.",
                None,
            ));
        }
        let data = self.fetch_json(&format!("/playlist/{id}"), &[]).await?;
        let raw_tracks = data
            .get("tracks")
            .and_then(|t| t.get("data"))
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        let tracks: Vec<Value> = raw_tracks
            .iter()
            .map(|i| map_track_value(i, None))
            .filter(|v| !v.is_null())
            .collect();
        Ok(
            json!({ "kind": "playlist", "playlist": map_deezer_playlist_summary(&data, &tracks), "tracks": tracks }),
        )
    }

    pub async fn album(&self, album_id: &Value) -> Result<Value, DeezerError> {
        let id = normalize_text(album_id);
        if !is_valid_deezer_id(&id) {
            return Err(DeezerError::new(
                "DEEZER_INVALID_ID",
                "Invalid Deezer album ID.",
                None,
            ));
        }
        let data = self.fetch_json(&format!("/album/{id}"), &[]).await?;
        let album_meta = json!({
            "id": normalize_text(data.get("id").unwrap_or(&Value::Null)),
            "title": normalize_text(data.get("title").unwrap_or(&Value::Null)),
            "cover": data.get("cover").cloned().unwrap_or(Value::Null),
            "cover_medium": data.get("cover_medium").cloned().unwrap_or(Value::Null),
            "cover_big": data.get("cover_big").cloned().unwrap_or(Value::Null),
            "cover_xl": data.get("cover_xl").cloned().unwrap_or(Value::Null),
        });
        let raw_tracks = data
            .get("tracks")
            .and_then(|t| t.get("data"))
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        let tracks: Vec<Value> = raw_tracks
            .iter()
            .map(|i| map_track_value(i, Some(&album_meta)))
            .filter(|v| !v.is_null())
            .collect();
        let artist_name = data
            .get("artist")
            .filter(|v| v.is_object())
            .and_then(|a| a.get("name"))
            .map(normalize_text)
            .unwrap_or_default();
        let track_count = data
            .get("nb_tracks")
            .filter(|v| js_is_truthy(v))
            .map(js_to_number)
            .unwrap_or(tracks.len() as f64);
        let aid = album_meta
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&id);
        let atitle = album_meta
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        Ok(json!({
            "kind": "album",
            "album": {
                "id": aid,
                "provider": "deezer",
                "name": atitle,
                "cover": pick_deezer_album_cover(Some(&album_meta), None),
                "artist": artist_name,
                "trackCount": js::number(track_count),
                "releaseDate": normalize_text(data.get("release_date").unwrap_or(&Value::Null)),
                "url": sanitize_http_url(data.get("link").unwrap_or(&Value::Null), ""),
            },
            "tracks": tracks,
        }))
    }

    pub async fn track(&self, track_id: &Value) -> Result<Value, DeezerError> {
        let id = normalize_text(track_id);
        if !is_valid_deezer_id(&id) {
            return Err(DeezerError::new(
                "DEEZER_INVALID_ID",
                "Invalid Deezer track ID.",
                None,
            ));
        }
        let data = self.fetch_json(&format!("/track/{id}"), &[]).await?;
        let track = map_track_value(&data, None);
        if track.is_null() {
            return Err(DeezerError::new(
                "DEEZER_NOT_FOUND",
                "Deezer track not found.",
                None,
            ));
        }
        Ok(track)
    }

    pub async fn song_url(&self, track_id: &Value) -> Result<Value, DeezerError> {
        let track = self.track(track_id).await?;
        let preview_raw = track
            .get("previewUrl")
            .filter(|v| js_is_truthy(v))
            .or_else(|| track.get("preview"))
            .unwrap_or(&Value::Null);
        let preview_url = sanitize_http_url(preview_raw, "");
        if preview_url.is_empty() {
            return Err(DeezerError::new(
                "DEEZER_NO_PREVIEW",
                "Deezer track has no valid preview audio URL.",
                None,
            ));
        }
        Ok(json!({
            "url": preview_url, "previewUrl": preview_url, "isPreview": true,
            "bitrate": 128000, "type": "audio/mpeg", "mimeType": "audio/mpeg",
            "source": "deezer", "track": track,
        }))
    }
}

fn clamp_limit(limit: Option<f64>, default: f64) -> f64 {
    let raw = limit.unwrap_or(default);
    let val = if raw.is_nan() || raw == 0.0 {
        default
    } else {
        raw
    };
    js_math_max(1.0, js_math_min(50.0, val))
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

pub fn assert_valid_http_url(raw_url: &Value, label: &str) -> Result<String, DeezerError> {
    let safe = sanitize_http_url(raw_url, "");
    if safe.is_empty() {
        return Err(DeezerError::new(
            "DEEZER_INVALID_URL",
            format!("Invalid or unsafe {label}."),
            None,
        ));
    }
    Ok(safe)
}

fn is_valid_deezer_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 20 && value.bytes().all(|b| b.is_ascii_digit())
}

fn first_safe_url<'a>(candidates: impl IntoIterator<Item = Option<&'a Value>>) -> String {
    for cand in candidates.into_iter().flatten() {
        let s = sanitize_http_url(cand, "");
        if !s.is_empty() {
            return s;
        }
    }
    String::new()
}

fn pick_deezer_album_cover(album_obj: Option<&Value>, raw_track: Option<&Value>) -> String {
    let a = album_obj.filter(|v| v.is_object());
    let art = raw_track
        .and_then(|r| r.get("artist"))
        .filter(|v| v.is_object());
    first_safe_url([
        a.and_then(|o| o.get("cover_big")),
        a.and_then(|o| o.get("cover_xl")),
        a.and_then(|o| o.get("cover_medium")),
        a.and_then(|o| o.get("cover")),
        art.and_then(|o| o.get("picture_big")),
        art.and_then(|o| o.get("picture_medium")),
    ])
}

fn map_track_value(raw: &Value, fallback_album: Option<&Value>) -> Value {
    if !raw.is_object() {
        return Value::Null;
    }
    let id = normalize_text(raw.get("id").unwrap_or(&Value::Null));
    if id.is_empty() {
        return Value::Null;
    }
    let title = normalize_text(
        raw.get("title")
            .filter(|v| js_is_truthy(v))
            .or_else(|| raw.get("title_short"))
            .unwrap_or(&Value::Null),
    );
    let artist_obj = raw.get("artist").filter(|v| v.is_object());
    let mut artists: Vec<Value> = Vec::new();
    if let Some(contribs) = raw
        .get("contributors")
        .and_then(|v| v.as_array())
        .filter(|c| !c.is_empty())
    {
        for c in contribs {
            let cname = normalize_text(c.get("name").unwrap_or(&Value::Null));
            if !cname.is_empty() {
                artists.push(json!({ "id": normalize_text(c.get("id").unwrap_or(&Value::Null)), "name": cname }));
            }
        }
    } else if let Some(a_obj) = artist_obj {
        let aname = normalize_text(a_obj.get("name").unwrap_or(&Value::Null));
        if !aname.is_empty() {
            artists.push(json!({ "id": normalize_text(a_obj.get("id").unwrap_or(&Value::Null)), "name": aname }));
        }
    }

    let artist_joined = artists
        .iter()
        .filter_map(|a| a.get("name").and_then(|v| v.as_str()))
        .collect::<Vec<_>>()
        .join(", ");
    let artist_str = if let Some(nv) = artist_obj
        .and_then(|a| a.get("name"))
        .filter(|v| js_is_truthy(v))
    {
        normalize_text(nv)
    } else if !artist_joined.is_empty() {
        normalize_text(&Value::String(artist_joined))
    } else {
        "Deezer".to_string()
    };
    if artists.is_empty() && !artist_str.is_empty() {
        let aid = artist_obj
            .and_then(|a| a.get("id"))
            .map(normalize_text)
            .unwrap_or_default();
        artists.push(json!({ "id": aid, "name": artist_str }));
    }

    let album_obj = raw
        .get("album")
        .filter(|v| v.is_object())
        .or_else(|| fallback_album.filter(|v| v.is_object()));
    let album = album_obj
        .and_then(|a| a.get("title"))
        .map(normalize_text)
        .unwrap_or_default();
    let album_id = album_obj
        .and_then(|a| a.get("id"))
        .map(normalize_text)
        .unwrap_or_default();
    let cover = pick_deezer_album_cover(album_obj, Some(raw));
    let raw_dur = raw
        .get("duration")
        .filter(|v| js_is_truthy(v))
        .map(js_to_number)
        .unwrap_or(0.0);
    let duration_ms = js_math_max(0.0, js::math_round(raw_dur * 1000.0));
    let preview_url = sanitize_http_url(raw.get("preview").unwrap_or(&Value::Null), "");
    let link_clean = sanitize_http_url(raw.get("link").unwrap_or(&Value::Null), "");
    let link_url = if link_clean.is_empty() {
        preview_url.clone()
    } else {
        link_clean
    };
    let playable = raw.get("readable") != Some(&Value::Bool(false))
        && (!preview_url.is_empty() || !id.is_empty());

    json!({
        "id": id, "provider": "deezer", "source": "deezer", "providerSongId": id,
        "name": title, "title": title, "artist": artist_str, "artists": artists,
        "album": album, "albumId": album_id, "cover": cover, "picUrl": cover,
        "duration": js::number(duration_ms), "dt": js::number(duration_ms),
        "playable": playable, "url": link_url, "preview": preview_url, "previewUrl": preview_url,
        "isPreview": !preview_url.is_empty(), "isLiveStream": false,
    })
}

fn map_deezer_playlist_summary(raw: &Value, fallback_tracks: &[Value]) -> Value {
    let pl = raw.as_object();
    let creator_obj = pl
        .and_then(|m| m.get("creator"))
        .filter(|v| v.is_object())
        .or_else(|| pl.and_then(|m| m.get("user")).filter(|v| js_is_truthy(v)));
    let mut cover = first_safe_url([
        pl.and_then(|m| m.get("picture_big")),
        pl.and_then(|m| m.get("picture_xl")),
        pl.and_then(|m| m.get("picture_medium")),
        pl.and_then(|m| m.get("picture")),
    ]);
    if cover.is_empty() {
        cover = fallback_tracks
            .first()
            .and_then(|t| t.get("cover"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
    }
    let id = pl
        .and_then(|m| m.get("id"))
        .map(normalize_text)
        .unwrap_or_default();
    let name = pl
        .and_then(|m| {
            m.get("title")
                .filter(|v| js_is_truthy(v))
                .or_else(|| m.get("name"))
        })
        .map(normalize_text)
        .unwrap_or_default();
    let nb_tracks = pl
        .and_then(|m| m.get("nb_tracks"))
        .filter(|v| js_is_truthy(v))
        .map(js_to_number)
        .unwrap_or(fallback_tracks.len() as f64);
    let creator = creator_obj
        .and_then(|c| c.get("name"))
        .filter(|v| js_is_truthy(v))
        .map(normalize_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Deezer".to_string());
    let url = pl
        .and_then(|m| m.get("link"))
        .map(|v| sanitize_http_url(v, ""))
        .unwrap_or_default();
    json!({ "id": id, "provider": "deezer", "name": name, "cover": cover, "trackCount": js::number(nb_tracks), "creator": creator, "url": url })
}

pub async fn search_deezer(keywords: Value, limit: Option<f64>) -> Result<Value, String> {
    DeezerClient::new()
        .search(&keywords, limit)
        .await
        .map_err(|e| e.message)
}
pub async fn get_deezer_charts(limit: Option<f64>) -> Result<Value, String> {
    DeezerClient::new()
        .charts(limit)
        .await
        .map_err(|e| e.message)
}
pub async fn get_deezer_playlist(playlist_id: Value) -> Result<Value, String> {
    DeezerClient::new()
        .playlist(&playlist_id)
        .await
        .map_err(|e| e.message)
}
pub async fn get_deezer_album(album_id: Value) -> Result<Value, String> {
    DeezerClient::new()
        .album(&album_id)
        .await
        .map_err(|e| e.message)
}
pub async fn get_deezer_track(track_id: Value) -> Result<Value, String> {
    DeezerClient::new()
        .track(&track_id)
        .await
        .map_err(|e| e.message)
}
pub async fn get_deezer_song_url(track_id: Value) -> Result<Value, String> {
    DeezerClient::new()
        .song_url(&track_id)
        .await
        .map_err(|e| e.message)
}
pub fn map_deezer_track(raw: Value, fallback_album: Option<Value>) -> Result<Value, String> {
    Ok(map_track_value(&raw, fallback_album.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server(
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
                        .unwrap_or((404, r#"{"error":{"message":"not found","code":800}}"#));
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
    fn sanitize_url_rejects_unsafe_inputs() {
        assert_eq!(sanitize_http_url(&json!("javascript:alert(1)"), ""), "");
        assert_eq!(
            sanitize_http_url(&json!("file:///C:/Windows/win.ini"), ""),
            ""
        );
        assert_eq!(
            sanitize_http_url(&json!("https://user:pass@example.com/a.mp3"), ""),
            ""
        );
        assert_eq!(
            sanitize_http_url(&json!("http://127.0.0.1:8080/stream"), ""),
            ""
        );
        assert_eq!(
            sanitize_http_url(&json!("http://169.254.169.254/latest/"), ""),
            ""
        );
        assert_eq!(sanitize_http_url(&json!("http://[::1]/test.png"), ""), "");
        assert_eq!(
            sanitize_http_url(&json!("https://cdn.example.com/track.mp3"), ""),
            "https://cdn.example.com/track.mp3"
        );
    }

    #[test]
    fn map_deezer_track_contract_and_fallbacks() -> Result<(), String> {
        let raw = json!({
            "id": 67238732, "title": "Instant   Crush", "duration": 337, "readable": true,
            "link": "https://www.deezer.com/track/67238732", "preview": "https://cdnt-preview.dzcdn.net/api/1/1/d/6/b/0/test.mp3",
            "artist": { "id": 27, "name": "Daft Punk" },
            "album": { "id": 302127, "title": "Random Access Memories", "cover_big": "https://e-cdns-images.dzcdn.net/images/cover/big.jpg" }
        });
        let mapped = map_deezer_track(raw, None)?;
        assert_eq!(mapped["id"], "67238732");
        assert_eq!(mapped["provider"], "deezer");
        assert_eq!(mapped["name"], "Instant Crush");
        assert_eq!(mapped["duration"], 337000);
        assert_eq!(mapped["dt"], 337000);
        assert_eq!(mapped["playable"], true);
        assert_eq!(mapped["isPreview"], true);
        assert_eq!(mapped["isLiveStream"], false);
        assert_eq!(map_deezer_track(json!(null), None)?, Value::Null);
        Ok(())
    }

    #[tokio::test]
    async fn client_search_charts_track_song_url_and_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let base = spawn_mock_server(vec![
            ("/search", 200, r#"{"data":[{"id":67238732,"title":"Instant Crush","duration":337,"readable":true,"link":"https://www.deezer.com/track/67238732","preview":"https://cdnt-preview.dzcdn.net/test.mp3","artist":{"id":27,"name":"Daft Punk"},"album":{"id":302127,"title":"RAM","cover_big":"https://e-cdns-images.dzcdn.net/big.jpg"}}],"total":1}"#),
            ("/chart/0/tracks", 200, r#"{"data":[{"id":67238732,"title":"Instant Crush","duration":337,"preview":"https://cdnt-preview.dzcdn.net/test.mp3","artist":{"id":27,"name":"Daft Punk"}}]}"#),
            ("/chart/0/playlists", 200, r#"{"data":[{"id":100,"title":"Top Hits","nb_tracks":50}]}"#),
            ("/playlist/42", 200, r#"{"id":42,"title":"Best Of","nb_tracks":1,"tracks":{"data":[{"id":67238732,"title":"Instant Crush","duration":337,"preview":"https://cdnt-preview.dzcdn.net/test.mp3","artist":{"id":27,"name":"Daft Punk"}}]}}"#),
            ("/album/302127", 200, r#"{"id":302127,"title":"RAM","cover_big":"https://e-cdns-images.dzcdn.net/big.jpg","artist":{"name":"Daft Punk"},"nb_tracks":1,"tracks":{"data":[{"id":67238732,"title":"Instant Crush","duration":337,"preview":"https://cdnt-preview.dzcdn.net/test.mp3","artist":{"id":27,"name":"Daft Punk"}}]}}"#),
            ("/track/67238732", 200, r#"{"id":67238732,"title":"Instant Crush","duration":337,"preview":"https://cdnt-preview.dzcdn.net/test.mp3","artist":{"id":27,"name":"Daft Punk"}}"#),
            ("/track/99999999", 200, r#"{"error":{"type":"DataException","message":"no data","code":800}}"#),
            ("/track/111111", 200, r#"{"id":111111,"title":"No Preview","duration":100,"artist":{"id":1,"name":"A"}}"#),
        ]).await?;

        let client = DeezerClient::with_base_url(base);
        assert_eq!(client.search(&json!("   "), None).await?["total"], 0);
        assert_eq!(
            client.search(&json!("daft punk"), Some(5.0)).await?["songs"][0]["duration"],
            337000
        );
        let charts = client.charts(Some(5.0)).await?;
        assert_eq!(charts["songs"].as_array().map(|a| a.len()), Some(1));
        assert_eq!(charts["playlists"][0]["name"], "Top Hits");
        assert_eq!(
            client.playlist(&json!("42")).await?["playlist"]["name"],
            "Best Of"
        );
        let alb = client.album(&json!("302127")).await?;
        assert_eq!(alb["album"]["name"], "RAM");
        assert_eq!(alb["tracks"][0]["albumId"], "302127");
        let song_url = client.song_url(&json!("67238732")).await?;
        assert_eq!(song_url["isPreview"], true);
        assert_eq!(song_url["bitrate"], 128000);
        assert_eq!(
            client.track(&json!("99999999")).await.err().map(|e| e.code),
            Some("DEEZER_NOT_FOUND".into())
        );
        assert_eq!(
            client.playlist(&json!("bad")).await.err().map(|e| e.code),
            Some("DEEZER_INVALID_ID".into())
        );
        assert_eq!(
            client
                .song_url(&json!("111111"))
                .await
                .err()
                .map(|e| e.code),
            Some("DEEZER_NO_PREVIEW".into())
        );
        Ok(())
    }
}
