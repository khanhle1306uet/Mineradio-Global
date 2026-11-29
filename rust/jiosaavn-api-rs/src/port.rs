//! The Rust port of `jiosaavn-api.js`.
//!
//! Pure-Rust JioSaavn Web API client with FIPS 46-3 DES-ECB encrypted media URL
//! decryption, HTML entity decoding, SSRF-safe URL validation, and `rustls-tls` HTTP.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use url::Url;

use crate::js;

pub const JIOSAAVN_API_BASE: &str = "https://www.jiosaavn.com/api.php";
pub const JIOSAAVN_DES_KEY: &[u8; 8] = b"38346591";
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const REQUEST_TIMEOUT_MS: u64 = 10_000;
pub const TRANSIENT_RETRY_COUNT: usize = 2;

const DES_IP: [u8; 64] = [
    58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6,
    64, 56, 48, 40, 32, 24, 16, 8, 57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61,
    53, 45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
];
const DES_FP: [u8; 64] = [
    40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30,
    37, 5, 45, 13, 53, 21, 61, 29, 36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27,
    34, 2, 42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
];
const DES_E: [u8; 48] = [
    32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11, 12, 13, 12, 13, 14, 15, 16, 17, 16, 17, 18,
    19, 20, 21, 20, 21, 22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
];
const DES_P: [u8; 32] = [
    16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19,
    13, 30, 6, 22, 11, 4, 25,
];
const DES_PC1: [u8; 56] = [
    57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60,
    52, 44, 36, 63, 55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29,
    21, 13, 5, 28, 20, 12, 4,
];
const DES_PC2: [u8; 48] = [
    14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2, 41, 52,
    31, 37, 47, 55, 30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
];
const DES_SHIFTS: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const DES_SBOX: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9,
        1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10, 1,
        13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

static RE_WHITESPACE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s+").ok());
static RE_HTML_ENTITY: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"&(#x[0-9a-fA-F]+|#\d+|[a-zA-Z]+);").ok());
static RE_IPV4: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$").ok());
static RE_HTTP_SCHEME: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)^http://").ok());
static RE_HTTPS_SCHEME: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)^https?://").ok());
static RE_PREVIEW_96P: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u:_96_p\.mp4)(\?.*)?$").ok());
static RE_PREVIEW_TIER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u:_(96|160|320)\.mp4)(\?.*)?$").ok());
static RE_PREVIEW_HOST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)^https?://preview\.saavncdn\.com/").ok());
static RE_ARTWORK_SIZE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u:-(50x50|150x150)\.(jpg|jpeg|png|webp))(\?.*)?$").ok());
static RE_COMMA_SPLIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s*,\s*").ok());
static RE_TOKEN: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9,_-]+_$").ok());
static RE_CANDIDATE_TIER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u:_(96|160|320)(_p)?\.mp4)(\?.*)?$").ok());
static RE_SONG_ID: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9_-]{1,64}$").ok());

static DEFAULT_HTTP_CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
        .build()
        .map_err(|e| format!("JIOSAAVN_CLIENT_INIT: {e}"))
});

/// Pure-Rust JioSaavn error with machine-readable code and optional HTTP status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JioSaavnError {
    pub code: String,
    pub message: String,
    pub status: Option<u16>,
}

impl JioSaavnError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            status: None,
        }
    }

    fn with_status(code: &str, message: impl Into<String>, status: u16) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            status: Some(status),
        }
    }
}

impl std::fmt::Display for JioSaavnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl From<JioSaavnError> for String {
    fn from(err: JioSaavnError) -> Self {
        err.message
    }
}

/// Configurable JioSaavn HTTP client for library callers (`providers-registry-rs`, `rust/app`, and tests).
#[derive(Clone)]
pub struct JioSaavnClient {
    http: reqwest::Client,
    api_base: String,
    allow_private_hosts: bool,
}

impl JioSaavnClient {
    /// Creates a production JioSaavn client backed by `reqwest` (`rustls-tls`).
    pub fn new() -> Result<Self, JioSaavnError> {
        let http = DEFAULT_HTTP_CLIENT
            .as_ref()
            .map_err(|e| JioSaavnError::new("JIOSAAVN_CLIENT_INIT", e.clone()))?
            .clone();
        Ok(Self {
            http,
            api_base: JIOSAAVN_API_BASE.to_string(),
            allow_private_hosts: false,
        })
    }

    /// Creates a JioSaavn client pointing at a custom base URL (useful for local mock HTTP tests).
    pub fn with_base(
        api_base: impl Into<String>,
        allow_private_hosts: bool,
    ) -> Result<Self, JioSaavnError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_millis(REQUEST_TIMEOUT_MS))
            .build()
            .map_err(|e| JioSaavnError::new("JIOSAAVN_CLIENT_INIT", e.to_string()))?;
        Ok(Self {
            http,
            api_base: api_base.into(),
            allow_private_hosts,
        })
    }

    fn validate_url(&self, raw_url: &str, label: &str) -> Result<String, JioSaavnError> {
        if self.allow_private_hosts {
            let trimmed = normalize_text_str(raw_url);
            let parsed = Url::parse(&trimmed).map_err(|_| {
                JioSaavnError::new(
                    "JIOSAAVN_INVALID_URL",
                    format!("Invalid or unsafe {label}."),
                )
            })?;
            if parsed.scheme() != "http" && parsed.scheme() != "https" {
                return Err(JioSaavnError::new(
                    "JIOSAAVN_INVALID_URL",
                    format!("Invalid or unsafe {label}."),
                ));
            }
            return Ok(parsed.to_string());
        }
        assert_valid_http_url(raw_url, label)
    }

    fn sanitize_url(&self, raw_url: &str) -> String {
        if self.allow_private_hosts {
            let trimmed = normalize_text_str(raw_url);
            if let Ok(parsed) = Url::parse(&trimmed)
                && (parsed.scheme() == "http" || parsed.scheme() == "https")
                && parsed.username().is_empty()
                && parsed.password().is_none()
            {
                return parsed.to_string();
            }
            return String::new();
        }
        sanitize_http_url(raw_url, "")
    }

    async fn fetch_with_retry(
        &self,
        url: &str,
        method: reqwest::Method,
        range_header: Option<&str>,
    ) -> Result<reqwest::Response, JioSaavnError> {
        let safe_url = self.validate_url(url, "JioSaavn URL")?;
        let mut last_err = JioSaavnError::new("JIOSAAVN_FETCH_FAILED", "JioSaavn request failed.");

        for attempt in 0..=TRANSIENT_RETRY_COUNT {
            let mut req = self
                .http
                .request(method.clone(), &safe_url)
                .header(reqwest::header::USER_AGENT, USER_AGENT)
                .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
                .header(reqwest::header::REFERER, "https://www.jiosaavn.com/");
            if let Some(range) = range_header {
                req = req.header(reqwest::header::RANGE, range);
            }
            match req.send().await {
                Ok(res) => return Ok(res),
                Err(err) => {
                    if err.is_timeout() {
                        return Err(JioSaavnError::new(
                            "JIOSAAVN_TIMEOUT",
                            format!("JioSaavn request timed out ({REQUEST_TIMEOUT_MS}ms)."),
                        ));
                    }
                    let transient = err.is_connect() || err.is_request() || err.is_body();
                    last_err = JioSaavnError::new("JIOSAAVN_FETCH_FAILED", err.to_string());
                    if attempt < TRANSIENT_RETRY_COUNT && transient {
                        tokio::time::sleep(Duration::from_millis(150 * (attempt as u64 + 1))).await;
                        continue;
                    }
                    return Err(last_err);
                }
            }
        }
        Err(last_err)
    }

    async fn fetch_json(
        &self,
        call_method: &str,
        params: &[(&str, String)],
    ) -> Result<Value, JioSaavnError> {
        let mut url = Url::parse(&self.api_base).map_err(|_| {
            JioSaavnError::new("JIOSAAVN_INVALID_URL", "Invalid or unsafe JioSaavn URL.")
        })?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("_format", "json");
            qp.append_pair("_marker", "0");
            qp.append_pair("api_version", "4");
            qp.append_pair("ctx", "web6dot0");
            qp.append_pair("__call", call_method);
            for (k, v) in params {
                if !v.is_empty() {
                    qp.append_pair(k, v);
                }
            }
        }

        let res = self
            .fetch_with_retry(url.as_str(), reqwest::Method::GET, None)
            .await?;
        let status = res.status().as_u16();
        if !res.status().is_success() {
            let code = if status == 404 {
                "JIOSAAVN_NOT_FOUND"
            } else {
                "JIOSAAVN_API_ERROR"
            };
            return Err(JioSaavnError::with_status(
                code,
                format!("JioSaavn API returned HTTP {status}."),
                status,
            ));
        }
        let text = res.text().await.map_err(|e| {
            JioSaavnError::new(
                "JIOSAAVN_INVALID_JSON",
                format!("Invalid JSON from JioSaavn: {e}"),
            )
        })?;
        serde_json::from_str(&text).map_err(|e| {
            JioSaavnError::new(
                "JIOSAAVN_INVALID_JSON",
                format!("Invalid JSON from JioSaavn: {e}"),
            )
        })
    }

    async fn probe_playable_audio_url(&self, candidate_url: &str) -> bool {
        let safe_url = self.sanitize_url(candidate_url);
        if safe_url.is_empty() {
            return false;
        }
        if let Ok(head_res) = self
            .fetch_with_retry(&safe_url, reqwest::Method::HEAD, None)
            .await
            && head_res.status().is_success()
        {
            return true;
        }
        if let Ok(range_res) = self
            .fetch_with_retry(&safe_url, reqwest::Method::GET, Some("bytes=0-1"))
            .await
        {
            return range_res.status().is_success();
        }
        false
    }

    /// Searches JioSaavn songs by keyword and limit (1..=50, default 12).
    pub async fn search(
        &self,
        keywords: &Value,
        limit: Option<f64>,
    ) -> Result<Value, JioSaavnError> {
        let q = normalize_text(keywords);
        if q.is_empty() {
            let mut out = IndexMap::new();
            out.insert("songs".into(), Value::Array(vec![]));
            out.insert("tracks".into(), Value::Array(vec![]));
            out.insert("total".into(), Value::from(0));
            out.insert("hasMore".into(), Value::Bool(false));
            return Ok(map_to_value(out));
        }
        let safe_limit = clamp_limit(limit, 12.0, 50.0);
        let limit_str = js::number_to_string(safe_limit);
        let data = self
            .fetch_json(
                "search.getResults",
                &[("q", q), ("n", limit_str), ("p", "1".into())],
            )
            .await?;

        let results = data
            .get("results")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let results_len = results.len();
        let max_items = safe_limit.floor().max(0.0) as usize;
        let songs: Vec<Value> = results
            .iter()
            .filter_map(map_jio_saavn_track_opt)
            .take(max_items)
            .collect();
        let total = data
            .get("total")
            .and_then(|v| {
                let n = js_number(v);
                if js_truthy_number(v, n) {
                    Some(n)
                } else {
                    None
                }
            })
            .unwrap_or(songs.len() as f64);
        let has_more = (songs.len() as f64) < total && (results_len as f64) >= safe_limit;

        let mut out = IndexMap::new();
        out.insert("songs".into(), Value::Array(songs.clone()));
        out.insert("tracks".into(), Value::Array(songs));
        out.insert("total".into(), js::number(total));
        out.insert("hasMore".into(), Value::Bool(has_more));
        Ok(map_to_value(out))
    }

    /// Fetches JioSaavn playlist details and normalized tracks by ID or URL/token.
    pub async fn get_playlist(&self, id: &Value) -> Result<Value, JioSaavnError> {
        let raw_id = normalize_text(id);
        if raw_id.is_empty() {
            return Err(JioSaavnError::new(
                "JIOSAAVN_INVALID_ID",
                "Invalid JioSaavn playlist ID.",
            ));
        }
        let token = extract_jio_saavn_token(&raw_id, "playlist");
        let data = if !token.is_empty() {
            self.fetch_json(
                "webapi.get",
                &[("type", "playlist".into()), ("token", token)],
            )
            .await?
        } else {
            self.fetch_json("playlist.getDetails", &[("listid", raw_id)])
                .await?
        };
        if let Some(err_msg) = extract_api_error(&data) {
            let msg = if err_msg.is_empty() {
                "JioSaavn playlist not found.".to_string()
            } else {
                decode_html_entities_str(&err_msg)
            };
            return Err(JioSaavnError::new("JIOSAAVN_NOT_FOUND", msg));
        }

        let raw_list = extract_track_array(&data);
        let tracks: Vec<Value> = raw_list
            .iter()
            .filter_map(map_jio_saavn_track_opt)
            .collect();
        let summary = map_jio_saavn_playlist_summary(&data, &tracks);

        let mut out = IndexMap::new();
        out.insert("kind".into(), Value::String("playlist".into()));
        out.insert("playlist".into(), summary);
        out.insert("tracks".into(), Value::Array(tracks));
        Ok(map_to_value(out))
    }

    /// Fetches JioSaavn chart playlists and populates songs from the top chart playlist.
    pub async fn get_charts(&self, limit: Option<f64>) -> Result<Value, JioSaavnError> {
        let safe_limit = clamp_limit(limit, 20.0, 50.0);
        let raw_charts = self.fetch_json("content.getCharts", &[]).await?;
        let chart_list = if let Some(arr) = raw_charts.as_array() {
            arr.clone()
        } else if let Some(arr) = raw_charts.get("charts").and_then(Value::as_array) {
            arr.clone()
        } else {
            vec![]
        };

        let playlists: Vec<Value> = chart_list
            .iter()
            .map(|pl| map_jio_saavn_playlist_summary(pl, &[]))
            .filter(|pl| {
                !pl.get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .is_empty()
            })
            .collect();

        let mut songs = Vec::new();
        if let Some(first_id) = playlists
            .first()
            .and_then(|pl| pl.get("id"))
            .and_then(Value::as_str)
            && let Ok(first_chart) = self
                .get_playlist(&Value::String(first_id.to_string()))
                .await
            && let Some(tracks) = first_chart.get("tracks").and_then(Value::as_array)
        {
            songs = tracks
                .iter()
                .take(safe_limit.floor().max(0.0) as usize)
                .cloned()
                .collect();
        }

        let mut out = IndexMap::new();
        out.insert("songs".into(), Value::Array(songs.clone()));
        out.insert("tracks".into(), Value::Array(songs));
        out.insert("playlists".into(), Value::Array(playlists));
        Ok(map_to_value(out))
    }

    /// Fetches JioSaavn album metadata and normalized tracks by album ID, URL, or token.
    pub async fn get_album(&self, id: &Value) -> Result<Value, JioSaavnError> {
        let raw_id = normalize_text(id);
        if raw_id.is_empty() {
            return Err(JioSaavnError::new(
                "JIOSAAVN_INVALID_ID",
                "Invalid JioSaavn album ID.",
            ));
        }
        let token = extract_jio_saavn_token(&raw_id, "album");
        let data = if !token.is_empty() {
            self.fetch_json("webapi.get", &[("type", "album".into()), ("token", token)])
                .await?
        } else {
            let primary = self
                .fetch_json("album.getDetails", &[("albumid", raw_id.clone())])
                .await?;
            if extract_api_error(&primary).is_some() {
                self.fetch_json("content.getAlbumDetails", &[("albumid", raw_id.clone())])
                    .await?
            } else {
                primary
            }
        };
        if let Some(err_msg) = extract_api_error(&data) {
            let msg = if err_msg.is_empty() {
                "JioSaavn album not found.".to_string()
            } else {
                decode_html_entities_str(&err_msg)
            };
            return Err(JioSaavnError::new("JIOSAAVN_NOT_FOUND", msg));
        }

        let raw_list = extract_track_array(&data);
        let tracks: Vec<Value> = raw_list
            .iter()
            .filter_map(map_jio_saavn_track_opt)
            .collect();

        let album_id = first_truthy_text(&[data.get("id"), data.get("albumid")])
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| raw_id.clone());
        let album_name =
            decode_html_entities_opt(first_truthy_value(&[data.get("title"), data.get("name")]));
        let img = upgrade_jio_saavn_artwork(data.get("image").unwrap_or(&Value::Null));
        let cover = if !img.is_empty() {
            img
        } else {
            tracks
                .first()
                .and_then(|t| t.get("cover"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let artist = decode_html_entities_opt(first_truthy_value(&[
            data.get("primary_artists"),
            data.get("subtitle"),
            tracks.first().and_then(|t| t.get("artist")),
        ]));
        let track_count = data
            .get("list_count")
            .and_then(|v| {
                let n = js_number(v);
                if js_truthy_number(v, n) {
                    Some(js::number(n))
                } else {
                    None
                }
            })
            .unwrap_or_else(|| Value::from(tracks.len() as u64));

        let mut album_obj = IndexMap::new();
        album_obj.insert("id".into(), Value::String(album_id));
        album_obj.insert("provider".into(), Value::String("jiosaavn".into()));
        album_obj.insert("name".into(), Value::String(album_name));
        album_obj.insert("cover".into(), Value::String(cover));
        album_obj.insert("artist".into(), Value::String(artist));
        album_obj.insert("trackCount".into(), track_count);
        album_obj.insert(
            "url".into(),
            Value::String(sanitize_http_url(
                &js_to_string(data.get("perma_url").unwrap_or(&Value::Null)),
                "",
            )),
        );

        let mut out = IndexMap::new();
        out.insert("kind".into(), Value::String("album".into()));
        out.insert("album".into(), map_to_value(album_obj));
        out.insert("tracks".into(), Value::Array(tracks));
        Ok(map_to_value(out))
    }

    /// Resolves and verifies the highest-quality playable MP4 stream URL for a JioSaavn song ID.
    pub async fn get_song_url(&self, id: &Value) -> Result<Value, JioSaavnError> {
        let song_id = normalize_text(id);
        let valid_id = RE_SONG_ID.as_ref().is_some_and(|re| re.is_match(&song_id));
        if song_id.is_empty() || !valid_id {
            return Err(JioSaavnError::new(
                "JIOSAAVN_INVALID_ID",
                "Invalid JioSaavn song ID.",
            ));
        }

        let data = self
            .fetch_json("song.getDetails", &[("pids", song_id.clone())])
            .await?;
        let raw_song = data
            .get("songs")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .or_else(|| data.get(&song_id))
            .filter(|v| v.is_object());
        let Some(raw_song) = raw_song else {
            return Err(JioSaavnError::new(
                "JIOSAAVN_NOT_FOUND",
                "JioSaavn song not found.",
            ));
        };

        let track = map_jio_saavn_track_opt(raw_song).unwrap_or(Value::Null);
        let more_info = raw_song.get("more_info").and_then(Value::as_object);
        let enc_url = normalize_text(
            more_info
                .and_then(|m| m.get("encrypted_media_url"))
                .filter(|v| js_is_truthy(v))
                .or_else(|| raw_song.get("encrypted_media_url"))
                .unwrap_or(&Value::Null),
        );
        let preview_url = normalize_text(
            more_info
                .and_then(|m| m.get("media_preview_url"))
                .filter(|v| js_is_truthy(v))
                .or_else(|| raw_song.get("media_preview_url"))
                .unwrap_or(&Value::Null),
        );
        let kbps_flag = more_info
            .and_then(|m| m.get("320kbps"))
            .filter(|v| js_is_truthy(v))
            .or_else(|| raw_song.get("320kbps"))
            .map(js_to_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "true".to_string());
        let supports_320 = kbps_flag.to_lowercase() == "true";

        let mut candidates: Vec<(String, u64)> = Vec::new();
        if !enc_url.is_empty()
            && let Ok(decrypted) =
                decrypt_jio_saavn_url_with_sanitize(&enc_url, self.allow_private_hosts)
        {
            candidates.extend(build_quality_candidates_inner(
                &decrypted,
                supports_320,
                self.allow_private_hosts,
            ));
        }

        if !preview_url.is_empty() {
            for kbps in [320u64, 160, 96] {
                let upgraded = upgrade_media_preview_url_with_sanitize(
                    &preview_url,
                    Some(kbps as f64),
                    self.allow_private_hosts,
                );
                if !upgraded.is_empty() && !candidates.iter().any(|(u, _)| u == &upgraded) {
                    candidates.push((upgraded, kbps * 1000));
                }
            }
        }

        if candidates.is_empty() {
            return Err(JioSaavnError::new(
                "JIOSAAVN_NO_PLAYABLE_STREAM",
                "No playable media URL found for JioSaavn song.",
            ));
        }

        let mut chosen = None;
        for (url, bitrate) in candidates {
            if self.probe_playable_audio_url(&url).await {
                chosen = Some((url, bitrate));
                break;
            }
        }
        let Some((url, bitrate)) = chosen else {
            return Err(JioSaavnError::new(
                "JIOSAAVN_NO_PLAYABLE_STREAM",
                "All JioSaavn stream candidates failed verification.",
            ));
        };

        let mut out = IndexMap::new();
        out.insert("url".into(), Value::String(url));
        out.insert("bitrate".into(), Value::from(bitrate));
        out.insert("type".into(), Value::String("audio/mp4".into()));
        out.insert("mimeType".into(), Value::String("audio/mp4".into()));
        out.insert("source".into(), Value::String("jiosaavn".into()));
        out.insert("track".into(), track);
        Ok(map_to_value(out))
    }
}

fn map_to_value(map: IndexMap<String, Value>) -> Value {
    let mut obj = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k, v);
    }
    Value::Object(obj)
}

fn js_is_truthy(v: &Value) -> bool {
    if js::is_undefined(v) {
        return false;
    }
    if let Some(n) = js::as_number(v) {
        return n != 0.0 && !n.is_nan();
    }
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
        Value::Number(_) => false,
    }
}

fn js_truthy_number(v: &Value, n: f64) -> bool {
    js_is_truthy(v) && n != 0.0 && !n.is_nan()
}

fn js_to_string(v: &Value) -> String {
    if js::is_undefined(v) {
        return "undefined".to_string();
    }
    if let Some(n) = js::as_number(v) {
        return js::number_to_string(n);
    }
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .map(|item| {
                if item.is_null() || js::is_undefined(item) {
                    String::new()
                } else {
                    js_to_string(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
        Value::Number(_) => String::new(),
    }
}

fn js_number(v: &Value) -> f64 {
    if js::is_undefined(v) {
        return f64::NAN;
    }
    if let Some(n) = js::as_number(v) {
        return n;
    }
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Array(arr) => match arr.len() {
            0 => 0.0,
            1 => {
                if arr[0].is_null() || js::is_undefined(&arr[0]) {
                    0.0
                } else {
                    js_number(&arr[0])
                }
            }
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
        Value::Number(_) => f64::NAN,
    }
}

fn clamp_limit(limit: Option<f64>, default_val: f64, max_val: f64) -> f64 {
    let raw = match limit {
        Some(n) if n != 0.0 && !n.is_nan() => n,
        _ => default_val,
    };
    raw.min(max_val).max(1.0)
}

fn normalize_text_str(raw: &str) -> String {
    let replaced = match RE_WHITESPACE.as_ref() {
        Some(re) => re.replace_all(raw, " "),
        None => std::borrow::Cow::Borrowed(raw),
    };
    replaced.trim().to_string()
}

fn normalize_text(value: &Value) -> String {
    if value.is_null() || js::is_undefined(value) {
        return String::new();
    }
    normalize_text_str(&js_to_string(value))
}

/// Decodes HTML named and numeric character entities and normalizes whitespace.
pub fn decode_html_entities_str(raw: &str) -> String {
    if raw.is_empty() || !raw.contains('&') {
        return normalize_text_str(raw);
    }
    let Some(re) = RE_HTML_ENTITY.as_ref() else {
        return normalize_text_str(raw);
    };
    let decoded = re.replace_all(raw, |caps: &regex::Captures<'_>| {
        let full = caps.get(0).map_or("", |m| m.as_str());
        let entity = caps.get(1).map_or("", |m| m.as_str());
        if let Some(hex) = entity
            .strip_prefix("#x")
            .or_else(|| entity.strip_prefix("#X"))
        {
            if let Ok(cp) = u32::from_str_radix(hex, 16)
                && cp > 0
                && cp <= 0x10_FFFF
                && let Some(ch) = char::from_u32(cp)
            {
                return ch.to_string();
            }
            return full.to_string();
        }
        if let Some(dec) = entity.strip_prefix('#') {
            if let Ok(cp) = dec.parse::<u32>()
                && cp > 0
                && cp <= 0x10_FFFF
                && let Some(ch) = char::from_u32(cp)
            {
                return ch.to_string();
            }
            return full.to_string();
        }
        match entity.to_ascii_lowercase().as_str() {
            "amp" => "&".to_string(),
            "quot" => "\"".to_string(),
            "apos" => "'".to_string(),
            "lt" => "<".to_string(),
            "gt" => ">".to_string(),
            "nbsp" => " ".to_string(),
            _ => full.to_string(),
        }
    });
    normalize_text_str(&decoded)
}

fn decode_html_entities_opt(value: Option<&Value>) -> String {
    match value {
        Some(v) if !v.is_null() && !js::is_undefined(v) => {
            decode_html_entities_str(&js_to_string(v))
        }
        _ => String::new(),
    }
}

fn is_private_or_unsafe_host(hostname: &str) -> bool {
    let host = hostname
        .to_ascii_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if host.is_empty() {
        return true;
    }
    if host == "localhost" || host.ends_with(".localhost") || host == "0.0.0.0" {
        return true;
    }
    if host == "::1"
        || host.starts_with("fe80:")
        || host.starts_with("fc")
        || host.starts_with("fd")
    {
        return true;
    }
    if let Some(re) = RE_IPV4.as_ref()
        && let Some(caps) = re.captures(&host)
        && let (Ok(a), Ok(b)) = (
            caps.get(1).map_or("", |m| m.as_str()).parse::<u32>(),
            caps.get(2).map_or("", |m| m.as_str()).parse::<u32>(),
        )
    {
        if a == 10 || a == 127 || a == 0 {
            return true;
        }
        if a == 169 && b == 254 {
            return true;
        }
        if a == 172 && (16..=31).contains(&b) {
            return true;
        }
        if a == 192 && b == 168 {
            return true;
        }
    }
    false
}

/// Validates an HTTP/HTTPS URL, rejecting credentials and private/loopback hosts.
pub fn sanitize_http_url(raw_url: &str, fallback: &str) -> String {
    let input = normalize_text_str(raw_url);
    if input.is_empty() {
        return fallback.to_string();
    }
    let Ok(parsed) = Url::parse(&input) else {
        return fallback.to_string();
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return fallback.to_string();
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return fallback.to_string();
    }
    let host = parsed.host_str().unwrap_or("");
    if is_private_or_unsafe_host(host) {
        return fallback.to_string();
    }
    parsed.to_string()
}

pub fn assert_valid_http_url(raw_url: &str, label: &str) -> Result<String, JioSaavnError> {
    let safe = sanitize_http_url(raw_url, "");
    if safe.is_empty() {
        return Err(JioSaavnError::new(
            "JIOSAAVN_INVALID_URL",
            format!("Invalid or unsafe {label}."),
        ));
    }
    Ok(safe)
}

fn decode_node_base64(input: &str) -> Vec<u8> {
    let mut sextets = Vec::with_capacity(input.len());
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        sextets.push(val);
    }
    let mut out = Vec::with_capacity((sextets.len() * 3) / 4);
    for chunk in sextets.chunks(4) {
        match chunk.len() {
            4 => {
                out.push((chunk[0] << 2) | (chunk[1] >> 4));
                out.push((chunk[1] << 4) | (chunk[2] >> 2));
                out.push((chunk[2] << 6) | chunk[3]);
            }
            3 => {
                out.push((chunk[0] << 2) | (chunk[1] >> 4));
                out.push((chunk[1] << 4) | (chunk[2] >> 2));
            }
            2 => {
                out.push((chunk[0] << 2) | (chunk[1] >> 4));
            }
            _ => {}
        }
    }
    out
}

fn get_bit(buf: &[u8], pos: u8) -> u8 {
    let p = (pos - 1) as usize;
    (buf[p >> 3] >> (7 - (p & 7))) & 1
}

fn set_bit(buf: &mut [u8], pos: usize, val: u8) {
    if val == 0 {
        return;
    }
    let p = pos - 1;
    buf[p >> 3] |= 1 << (7 - (p & 7));
}

fn permute_bits(input: &[u8], table: &[u8], out_bytes: usize) -> Vec<u8> {
    let mut out = vec![0u8; out_bytes];
    for (i, &pos) in table.iter().enumerate() {
        set_bit(&mut out, i + 1, get_bit(input, pos));
    }
    out
}

fn build_des_subkeys(key: &[u8; 8]) -> [[u8; 6]; 16] {
    let pc1 = permute_bits(key, &DES_PC1, 7);
    let mut c: u32 = 0;
    let mut d: u32 = 0;
    for i in 0..28u8 {
        c = (c << 1) | u32::from(get_bit(&pc1, i + 1));
    }
    for i in 0..28u8 {
        d = (d << 1) | u32::from(get_bit(&pc1, i + 29));
    }

    let mut subkeys = [[0u8; 6]; 16];
    for (r, &shift) in DES_SHIFTS.iter().enumerate() {
        c = ((c << shift) | (c >> (28 - shift))) & 0x0fff_ffff;
        d = ((d << shift) | (d >> (28 - shift))) & 0x0fff_ffff;
        let mut cd = [0u8; 7];
        for i in 0..28usize {
            set_bit(&mut cd, i + 1, ((c >> (27 - i)) & 1) as u8);
        }
        for i in 0..28usize {
            set_bit(&mut cd, i + 29, ((d >> (27 - i)) & 1) as u8);
        }
        let sk = permute_bits(&cd, &DES_PC2, 6);
        subkeys[r].copy_from_slice(&sk);
    }
    subkeys
}

fn des_feistel(r_buf: &[u8; 4], subkey: &[u8; 6]) -> [u8; 4] {
    let mut expanded = permute_bits(r_buf, &DES_E, 6);
    for (b, k) in expanded.iter_mut().zip(subkey.iter()) {
        *b ^= *k;
    }
    let mut s_out = [0u8; 4];
    for box_idx in 0..8usize {
        let base = (box_idx * 6 + 1) as u8;
        let b0 = get_bit(&expanded, base);
        let b1 = get_bit(&expanded, base + 1);
        let b2 = get_bit(&expanded, base + 2);
        let b3 = get_bit(&expanded, base + 3);
        let b4 = get_bit(&expanded, base + 4);
        let b5 = get_bit(&expanded, base + 5);
        let row = usize::from((b0 << 1) | b5);
        let col = usize::from((b1 << 3) | (b2 << 2) | (b3 << 1) | b4);
        let val = DES_SBOX[box_idx][row * 16 + col];
        if (box_idx & 1) != 0 {
            s_out[box_idx >> 1] |= val;
        } else {
            s_out[box_idx >> 1] |= val << 4;
        }
    }
    let p = permute_bits(&s_out, &DES_P, 4);
    [p[0], p[1], p[2], p[3]]
}

/// Decrypts DES-ECB ciphertext bytes using the 8-byte key and strips valid PKCS#5/7 padding.
pub fn decrypt_des_ecb(cipher: &[u8], key: &[u8; 8]) -> Result<String, JioSaavnError> {
    if cipher.is_empty() || !cipher.len().is_multiple_of(8) {
        return Err(JioSaavnError::new(
            "JIOSAAVN_DECRYPT_FAILED",
            "Invalid DES-ECB ciphertext length.",
        ));
    }
    let subkeys = build_des_subkeys(key);
    let mut out = vec![0u8; cipher.len()];
    for (off, block) in cipher.as_chunks::<8>().0.iter().enumerate() {
        let ip = permute_bits(block, &DES_IP, 8);
        let mut left = [ip[0], ip[1], ip[2], ip[3]];
        let mut right = [ip[4], ip[5], ip[6], ip[7]];
        for r in (0..16).rev() {
            let f = des_feistel(&right, &subkeys[r]);
            let next_right = [
                left[0] ^ f[0],
                left[1] ^ f[1],
                left[2] ^ f[2],
                left[3] ^ f[3],
            ];
            left = right;
            right = next_right;
        }
        let combined = [
            right[0], right[1], right[2], right[3], left[0], left[1], left[2], left[3],
        ];
        let fp = permute_bits(&combined, &DES_FP, 8);
        out[off * 8..(off + 1) * 8].copy_from_slice(&fp);
    }
    if let Some(&pad) = out.last() {
        let pad_len = usize::from(pad);
        if (1..=8).contains(&pad_len) && out[out.len() - pad_len..].iter().all(|&b| b == pad) {
            return Ok(String::from_utf8_lossy(&out[..out.len() - pad_len]).into_owned());
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn decrypt_jio_saavn_url_with_sanitize(
    raw: &str,
    allow_private: bool,
) -> Result<String, JioSaavnError> {
    let trimmed = normalize_text_str(raw);
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let cipher_buf = decode_node_base64(&trimmed);
    if cipher_buf.is_empty() {
        return Ok(String::new());
    }
    let decrypted = decrypt_des_ecb(&cipher_buf, JIOSAAVN_DES_KEY)?;
    let https_url = match RE_HTTP_SCHEME.as_ref() {
        Some(re) => re.replace(&decrypted, "https://").into_owned(),
        None => decrypted,
    };
    if allow_private {
        let norm = normalize_text_str(&https_url);
        if let Ok(u) = Url::parse(&norm)
            && (u.scheme() == "http" || u.scheme() == "https")
            && u.username().is_empty()
            && u.password().is_none()
        {
            return Ok(u.to_string());
        }
        return Ok(String::new());
    }
    Ok(sanitize_http_url(&https_url, ""))
}

/// Decrypts a JioSaavn base64-encoded DES-ECB `encrypted_media_url` into a sanitized HTTPS URL.
pub fn decrypt_jiosaavn_url_str(encrypted_media_url: &str) -> Result<String, JioSaavnError> {
    decrypt_jio_saavn_url_with_sanitize(encrypted_media_url, false)
}

fn upgrade_media_preview_url_with_sanitize(
    preview_url: &str,
    target_kbps: Option<f64>,
    allow_private: bool,
) -> String {
    let safe = if allow_private {
        let norm = normalize_text_str(preview_url);
        Url::parse(&norm)
            .ok()
            .filter(|u| {
                (u.scheme() == "http" || u.scheme() == "https")
                    && u.username().is_empty()
                    && u.password().is_none()
            })
            .map(|u| u.to_string())
            .unwrap_or_default()
    } else {
        sanitize_http_url(preview_url, "")
    };
    if safe.is_empty() {
        return String::new();
    }
    let kbps = match target_kbps {
        Some(n) if n != 0.0 && !n.is_nan() => n,
        _ => 320.0,
    };
    let suffix = format!("_{}.mp4", js::number_to_string(kbps));
    let mut upgraded = match RE_PREVIEW_96P.as_ref() {
        Some(re) => re.replace(&safe, format!("{suffix}$1")).into_owned(),
        None => safe.clone(),
    };
    if upgraded == safe
        && let Some(re) = RE_PREVIEW_TIER.as_ref()
    {
        upgraded = re.replace(&safe, format!("{suffix}$2")).into_owned();
    }
    if let Some(re) = RE_PREVIEW_HOST.as_ref() {
        upgraded = re
            .replace(&upgraded, "https://aac.saavncdn.com/")
            .into_owned();
    }
    if allow_private {
        let norm = normalize_text_str(&upgraded);
        Url::parse(&norm)
            .ok()
            .filter(|u| {
                (u.scheme() == "http" || u.scheme() == "https")
                    && u.username().is_empty()
                    && u.password().is_none()
            })
            .map(|u| u.to_string())
            .unwrap_or_default()
    } else {
        sanitize_http_url(&upgraded, "")
    }
}

/// Upgrades a JioSaavn `media_preview_url` to the requested bitrate on `aac.saavncdn.com`.
pub fn upgrade_media_preview_url_str(preview_url: &str, target_kbps: Option<f64>) -> String {
    upgrade_media_preview_url_with_sanitize(preview_url, target_kbps, false)
}

fn upgrade_jio_saavn_artwork(image_val: &Value) -> String {
    let safe = sanitize_http_url(&normalize_text(image_val), "");
    if safe.is_empty() {
        return String::new();
    }
    match RE_ARTWORK_SIZE.as_ref() {
        Some(re) => re.replace(&safe, "-500x500.$2$3").into_owned(),
        None => safe,
    }
}

fn first_truthy_value<'a>(candidates: &[Option<&'a Value>]) -> Option<&'a Value> {
    candidates
        .iter()
        .flatten()
        .copied()
        .find(|v| js_is_truthy(v))
}

fn first_truthy_text(candidates: &[Option<&Value>]) -> Option<String> {
    first_truthy_value(candidates).map(normalize_text)
}

fn extract_jio_saavn_artists(
    raw: &Value,
    more_info: Option<&serde_json::Map<String, Value>>,
) -> Vec<Value> {
    let artist_map = more_info
        .and_then(|m| m.get("artistMap"))
        .and_then(Value::as_object);
    let primary = artist_map
        .and_then(|am| am.get("primary_artists"))
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .or_else(|| {
            artist_map
                .and_then(|am| am.get("artists"))
                .and_then(Value::as_array)
                .filter(|arr| !arr.is_empty())
        });

    let mut seen = HashSet::new();
    let mut artists = Vec::new();
    if let Some(list) = primary {
        for a in list {
            let name = decode_html_entities_opt(a.get("name"));
            if name.is_empty() {
                continue;
            }
            let key = name.to_lowercase();
            if seen.insert(key) {
                let mut item = IndexMap::new();
                item.insert(
                    "id".into(),
                    Value::String(normalize_text(a.get("id").unwrap_or(&Value::Null))),
                );
                item.insert("name".into(), Value::String(name));
                artists.push(map_to_value(item));
            }
        }
    }

    if artists.is_empty() {
        let fallback_str = decode_html_entities_opt(first_truthy_value(&[
            more_info.and_then(|m| m.get("singers")),
            raw.get("primary_artists"),
            raw.get("singers"),
            more_info.and_then(|m| m.get("music")),
            raw.get("music"),
        ]));
        if !fallback_str.is_empty() {
            let parts: Vec<&str> = match RE_COMMA_SPLIT.as_ref() {
                Some(re) => re.split(&fallback_str).collect(),
                None => fallback_str.split(',').collect(),
            };
            for part in parts {
                let name = normalize_text_str(part);
                if !name.is_empty() && seen.insert(name.to_lowercase()) {
                    let mut item = IndexMap::new();
                    item.insert("id".into(), Value::String(String::new()));
                    item.insert("name".into(), Value::String(name));
                    artists.push(map_to_value(item));
                }
            }
        }
    }
    artists
}

fn map_jio_saavn_track_opt(raw: &Value) -> Option<Value> {
    if !raw.is_object() && !raw.is_array() {
        return None;
    }
    let id = normalize_text(raw.get("id").unwrap_or(&Value::Null));
    if id.is_empty() {
        return None;
    }
    let more_info = raw.get("more_info").and_then(Value::as_object);
    let title = decode_html_entities_opt(first_truthy_value(&[raw.get("title"), raw.get("song")]));
    let artists = extract_jio_saavn_artists(raw, more_info);
    let artist_names: Vec<&str> = artists
        .iter()
        .filter_map(|a| a.get("name").and_then(Value::as_str))
        .collect();
    let artist_str = if artist_names.is_empty() {
        "JioSaavn".to_string()
    } else {
        artist_names.join(", ")
    };
    let album = decode_html_entities_opt(first_truthy_value(&[
        more_info.and_then(|m| m.get("album")),
        raw.get("album"),
    ]));
    let album_id = first_truthy_text(&[
        more_info.and_then(|m| m.get("album_id")),
        raw.get("albumid"),
    ])
    .unwrap_or_default();
    let cover = upgrade_jio_saavn_artwork(raw.get("image").unwrap_or(&Value::Null));

    let duration_val = first_truthy_value(&[
        more_info.and_then(|m| m.get("duration")),
        raw.get("duration"),
    ]);
    let duration_sec = duration_val.map(js_number).unwrap_or(0.0);
    let finite_sec = if duration_sec.is_finite() {
        duration_sec
    } else {
        0.0
    };
    let duration_ms = js::math_round(finite_sec * 1000.0).max(0.0);

    let perma_raw = first_truthy_text(&[raw.get("perma_url"), raw.get("url")]).unwrap_or_default();
    let perma_url = sanitize_http_url(&perma_raw, "");
    let has_media_hint = first_truthy_value(&[
        more_info.and_then(|m| m.get("encrypted_media_url")),
        raw.get("encrypted_media_url"),
        more_info.and_then(|m| m.get("media_preview_url")),
        raw.get("media_preview_url"),
    ])
    .is_some()
        || !id.is_empty();
    let language = decode_html_entities_opt(raw.get("language"));

    let mut track = IndexMap::new();
    track.insert("id".into(), Value::String(id.clone()));
    track.insert("provider".into(), Value::String("jiosaavn".into()));
    track.insert("source".into(), Value::String("jiosaavn".into()));
    track.insert("providerSongId".into(), Value::String(id));
    track.insert("name".into(), Value::String(title.clone()));
    track.insert("title".into(), Value::String(title));
    track.insert("artist".into(), Value::String(artist_str));
    track.insert("artists".into(), Value::Array(artists));
    track.insert("album".into(), Value::String(album));
    track.insert("albumId".into(), Value::String(album_id));
    track.insert("cover".into(), Value::String(cover.clone()));
    track.insert("picUrl".into(), Value::String(cover));
    track.insert("duration".into(), js::number(duration_ms));
    track.insert("dt".into(), js::number(duration_ms));
    track.insert("playable".into(), Value::Bool(has_media_hint));
    track.insert("url".into(), Value::String(perma_url));
    track.insert("isLiveStream".into(), Value::Bool(false));
    if !language.is_empty() {
        track.insert("tags".into(), Value::Array(vec![Value::String(language)]));
    }
    Some(map_to_value(track))
}

fn map_jio_saavn_playlist_summary(raw: &Value, fallback_tracks: &[Value]) -> Value {
    let pl_obj = raw.as_object();
    let more_info = pl_obj
        .and_then(|m| m.get("more_info"))
        .and_then(Value::as_object);
    let img =
        upgrade_jio_saavn_artwork(pl_obj.and_then(|m| m.get("image")).unwrap_or(&Value::Null));
    let cover = if !img.is_empty() {
        img
    } else {
        fallback_tracks
            .first()
            .and_then(|t| t.get("cover"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let id = first_truthy_text(&[
        pl_obj.and_then(|m| m.get("id")),
        pl_obj.and_then(|m| m.get("listid")),
    ])
    .unwrap_or_default();
    let name = decode_html_entities_opt(first_truthy_value(&[
        pl_obj.and_then(|m| m.get("title")),
        pl_obj.and_then(|m| m.get("listname")),
    ]));
    let count_val = first_truthy_value(&[
        pl_obj.and_then(|m| m.get("count")),
        pl_obj.and_then(|m| m.get("list_count")),
    ]);
    let track_count = count_val
        .map(|v| js::number(js_number(v)))
        .unwrap_or_else(|| Value::from(fallback_tracks.len() as u64));
    let creator_val = first_truthy_value(&[
        more_info.and_then(|m| m.get("firstname")),
        pl_obj.and_then(|m| m.get("firstname")),
    ]);
    let creator = match creator_val {
        Some(v) => decode_html_entities_opt(Some(v)),
        None => "JioSaavn".to_string(),
    };
    let url = sanitize_http_url(
        &pl_obj
            .and_then(|m| m.get("perma_url"))
            .map(normalize_text)
            .unwrap_or_default(),
        "",
    );

    let mut out = IndexMap::new();
    out.insert("id".into(), Value::String(id));
    out.insert("provider".into(), Value::String("jiosaavn".into()));
    out.insert("name".into(), Value::String(name));
    out.insert("cover".into(), Value::String(cover));
    out.insert("trackCount".into(), track_count);
    out.insert("creator".into(), Value::String(creator));
    out.insert("url".into(), Value::String(url));
    map_to_value(out)
}

fn extract_jio_saavn_token(id_or_url: &str, expected_type: &str) -> String {
    let raw = normalize_text_str(id_or_url);
    if raw.is_empty() {
        return String::new();
    }
    if RE_HTTPS_SCHEME.as_ref().is_some_and(|re| re.is_match(&raw)) {
        let Ok(parsed) = Url::parse(&raw) else {
            return String::new();
        };
        return parsed
            .path_segments()
            .and_then(|mut segs| segs.rfind(|s| !s.is_empty()))
            .unwrap_or("")
            .to_string();
    }
    if !expected_type.is_empty() && RE_TOKEN.as_ref().is_some_and(|re| re.is_match(&raw)) {
        return raw;
    }
    String::new()
}

fn extract_api_error(data: &Value) -> Option<String> {
    if data.is_null() || !js_is_truthy(data) {
        return Some(String::new());
    }
    let err = data.get("error")?;
    if !js_is_truthy(err) {
        return None;
    }
    let msg = err
        .get("msg")
        .filter(|v| js_is_truthy(v))
        .map(js_to_string)
        .unwrap_or_default();
    Some(msg)
}

fn extract_track_array(data: &Value) -> Vec<Value> {
    data.get("list")
        .and_then(Value::as_array)
        .or_else(|| data.get("songs").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default()
}

fn build_quality_candidates_inner(
    base_url: &str,
    supports_320: bool,
    allow_private: bool,
) -> Vec<(String, u64)> {
    let safe_base = if allow_private {
        let norm = normalize_text_str(base_url);
        Url::parse(&norm)
            .ok()
            .filter(|u| {
                (u.scheme() == "http" || u.scheme() == "https")
                    && u.username().is_empty()
                    && u.password().is_none()
            })
            .map(|u| u.to_string())
            .unwrap_or_default()
    } else {
        sanitize_http_url(base_url, "")
    };
    if safe_base.is_empty() {
        return Vec::new();
    }
    let tiers: &[u64] = if supports_320 {
        &[320, 160, 96]
    } else {
        &[160, 96]
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for &kbps in tiers {
        let candidate = match RE_CANDIDATE_TIER.as_ref() {
            Some(re) => re
                .replace(&safe_base, format!("_{kbps}.mp4$3"))
                .into_owned(),
            None => safe_base.clone(),
        };
        let safe_candidate = if allow_private {
            let norm = normalize_text_str(&candidate);
            Url::parse(&norm)
                .ok()
                .filter(|u| {
                    (u.scheme() == "http" || u.scheme() == "https")
                        && u.username().is_empty()
                        && u.password().is_none()
                })
                .map(|u| u.to_string())
                .unwrap_or_default()
        } else {
            sanitize_http_url(&candidate, "")
        };
        if !safe_candidate.is_empty() && seen.insert(safe_candidate.clone()) {
            out.push((safe_candidate, kbps * 1000));
        }
    }
    if !seen.contains(&safe_base) {
        out.push((safe_base, 96_000));
    }
    out
}

/// Port of `searchJioSaavn` (`jiosaavn-api.js:592`).
pub async fn search_jio_saavn(keywords: Value, limit: Option<f64>) -> Result<Value, String> {
    JioSaavnClient::new()?
        .search(&keywords, limit)
        .await
        .map_err(Into::into)
}

/// Port of `getJioSaavnCharts` (`jiosaavn-api.js:646`).
pub async fn get_jio_saavn_charts(limit: Option<f64>) -> Result<Value, String> {
    JioSaavnClient::new()?
        .get_charts(limit)
        .await
        .map_err(Into::into)
}

/// Port of `getJioSaavnPlaylist` (`jiosaavn-api.js:615`).
pub async fn get_jio_saavn_playlist(id: Value) -> Result<Value, String> {
    JioSaavnClient::new()?
        .get_playlist(&id)
        .await
        .map_err(Into::into)
}

/// Port of `getJioSaavnAlbum` (`jiosaavn-api.js:674`).
pub async fn get_jio_saavn_album(id: Value) -> Result<Value, String> {
    JioSaavnClient::new()?
        .get_album(&id)
        .await
        .map_err(Into::into)
}

/// Port of `getJioSaavnSongUrl` (`jiosaavn-api.js:760`).
pub async fn get_jio_saavn_song_url(id: Value) -> Result<Value, String> {
    JioSaavnClient::new()?
        .get_song_url(&id)
        .await
        .map_err(Into::into)
}

/// Port of `mapJioSaavnTrack` (`jiosaavn-api.js:510`).
pub fn map_jio_saavn_track(raw: Value) -> Result<Value, String> {
    Ok(map_jio_saavn_track_opt(&raw).unwrap_or(Value::Null))
}

/// Port of `decodeHtmlEntities` (`jiosaavn-api.js:70`).
pub fn decode_html_entities(value: Value) -> Result<Value, String> {
    let raw = if value.is_null() || js::is_undefined(&value) {
        String::new()
    } else {
        js_to_string(&value)
    };
    Ok(Value::String(decode_html_entities_str(&raw)))
}

/// Port of `decryptJioSaavnUrl` (`jiosaavn-api.js:231`).
pub fn decrypt_jio_saavn_url(encrypted_media_url: Value) -> Result<Value, String> {
    let raw = normalize_text(&encrypted_media_url);
    decrypt_jiosaavn_url_str(&raw)
        .map(Value::String)
        .map_err(Into::into)
}

/// Port of `upgradeMediaPreviewUrl` (`jiosaavn-api.js:256`).
pub fn upgrade_media_preview_url(
    preview_url: Value,
    target_kbps: Option<f64>,
) -> Result<Value, String> {
    let raw = normalize_text(&preview_url);
    Ok(Value::String(upgrade_media_preview_url_str(
        &raw,
        target_kbps,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server<F>(
        handler: F,
    ) -> Result<(String, tokio::task::JoinHandle<()>), String>
    where
        F: Fn(&str, &str) -> (u16, &'static str, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let handle = tokio::spawn(async move {
            for _ in 0..16 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let Ok(n) = sock.read(&mut buf).await else {
                    continue;
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let mut parts = first_line.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");
                let (status, ct, body) = handler(method, path);
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        Ok((format!("http://{addr}"), handle))
    }

    #[test]
    fn decodes_html_entities_and_upgrades_preview_urls() {
        assert!(RE_WHITESPACE.is_some());
        assert!(RE_HTML_ENTITY.is_some());
        assert!(RE_IPV4.is_some());
        assert!(RE_HTTP_SCHEME.is_some());
        assert!(RE_HTTPS_SCHEME.is_some());
        assert!(RE_PREVIEW_96P.is_some());
        assert!(RE_PREVIEW_TIER.is_some());
        assert!(RE_PREVIEW_HOST.is_some());
        assert!(RE_ARTWORK_SIZE.is_some());
        assert!(RE_COMMA_SPLIT.is_some());
        assert!(RE_TOKEN.is_some());
        assert!(RE_CANDIDATE_TIER.is_some());
        assert!(RE_SONG_ID.is_some());

        assert_eq!(
            decode_html_entities_str("Love &amp; &quot;Peace&quot; &#039;24 &#x2605;"),
            "Love & \"Peace\" '24 \u{2605}"
        );
        assert_eq!(
            upgrade_media_preview_url_str(
                "https://preview.saavncdn.com/123/abc_96_p.mp4",
                Some(320.0)
            ),
            "https://aac.saavncdn.com/123/abc_320.mp4"
        );
        assert_eq!(
            upgrade_media_preview_url_str(
                "https://preview.saavncdn.com/123/abc_96_p.mp4",
                Some(160.0)
            ),
            "https://aac.saavncdn.com/123/abc_160.mp4"
        );
    }

    #[test]
    fn decrypts_jiosaavn_des_ecb_sample_and_rejects_bad_lengths() {
        let sample = "ID2ieOjCrwfgWvL5sXl4B1ImC5QfbsDy8nVlJ30W/JWSHLJuuQw3aQwm7MpPuw33buRfgf8pZQ4/IwtEzJQ4+Rw7tS9a8Gtq";
        let decrypted = decrypt_jiosaavn_url_str(sample);
        assert_eq!(
            decrypted.as_deref(),
            Ok("https://aac.saavncdn.com/423/852ad6cc81d7733c5e9bfc46d7b063e2_96.mp4")
        );
        let bad = decrypt_jiosaavn_url_str("AAAA");
        assert!(bad.is_err());
    }

    #[test]
    fn sanitize_http_url_blocks_ssrf_and_credentials() {
        assert_eq!(sanitize_http_url("javascript:alert(1)", ""), "");
        assert_eq!(sanitize_http_url("file:///C:/Windows/win.ini", ""), "");
        assert_eq!(
            sanitize_http_url("https://user:pass@example.com/audio.mp3", ""),
            ""
        );
        assert_eq!(sanitize_http_url("http://127.0.0.1:8080/stream", ""), "");
        assert_eq!(
            sanitize_http_url("http://169.254.169.254/latest/meta-data/", ""),
            ""
        );
        assert_eq!(
            sanitize_http_url("https://cdn.example.com/track.mp3", ""),
            "https://cdn.example.com/track.mp3"
        );
    }

    #[tokio::test]
    async fn mock_http_search_and_song_url_probe_fallback() -> Result<(), String> {
        let (base, handle) = spawn_mock_server(|method, path| {
            if path.contains("__call=search.getResults") {
                return (
                    200,
                    "application/json",
                    r#"{"total":1,"results":[{"id":"song01","title":"Tum &amp; Main","image":"https://c.saavncdn.com/100/test-150x150.jpg","perma_url":"https://www.jiosaavn.com/song/tum/abc","language":"hindi","more_info":{"album":"Best &amp; Hits","album_id":"555","duration":"245","320kbps":"true","artistMap":{"primary_artists":[{"id":"1","name":"Arijit &amp; Co"}]}}}]}"#.to_string(),
                );
            }
            if path.contains("__call=song.getDetails") {
                return (
                    200,
                    "application/json",
                    r#"{"songs":[{"id":"song01","title":"Tum &amp; Main","image":"https://c.saavncdn.com/100/test-150x150.jpg","perma_url":"https://www.jiosaavn.com/song/tum/abc","language":"hindi","more_info":{"album":"Best &amp; Hits","album_id":"555","duration":"245","320kbps":"true","media_preview_url":"__BASE__/media/xyz_96_p.mp4","artistMap":{"primary_artists":[{"id":"1","name":"Arijit &amp; Co"}]}}}]}"#.to_string(),
                );
            }
            if path.ends_with("xyz_320.mp4") {
                return (404, "text/plain", String::new());
            }
            if path.ends_with("xyz_160.mp4") && method == "HEAD" {
                return (405, "text/plain", String::new());
            }
            if path.ends_with("xyz_160.mp4") && method == "GET" {
                return (206, "audio/mp4", "ok".to_string());
            }
            (404, "text/plain", String::new())
        })
        .await?;

        let base_clone = base.clone();
        let (api_base, handle2) = spawn_mock_server(move |method, path| {
            if path.contains("__call=song.getDetails") {
                let body = format!(
                    r#"{{"songs":[{{"id":"song01","title":"Tum &amp; Main","image":"https://c.saavncdn.com/100/test-150x150.jpg","perma_url":"https://www.jiosaavn.com/song/tum/abc","language":"hindi","more_info":{{"album":"Best &amp; Hits","album_id":"555","duration":"245","320kbps":"true","media_preview_url":"{base_clone}/media/xyz_96_p.mp4","artistMap":{{"primary_artists":[{{"id":"1","name":"Arijit &amp; Co"}}]}}}}}}]}}"#
                );
                return (200, "application/json", body);
            }
            if path.contains("__call=search.getResults") {
                return (
                    200,
                    "application/json",
                    r#"{"total":1,"results":[{"id":"song01","title":"Tum &amp; Main","image":"https://c.saavncdn.com/100/test-150x150.jpg","perma_url":"https://www.jiosaavn.com/song/tum/abc","language":"hindi","more_info":{"album":"Best &amp; Hits","album_id":"555","duration":"245","320kbps":"true","artistMap":{"primary_artists":[{"id":"1","name":"Arijit &amp; Co"}]}}}]}"#.to_string(),
                );
            }
            let _ = method;
            (404, "text/plain", String::new())
        })
        .await?;

        let client = JioSaavnClient::with_base(format!("{api_base}/api.php"), true)
            .map_err(|e| e.message)?;
        let search_res = client
            .search(&Value::String("tum".into()), Some(5.0))
            .await
            .map_err(|e| e.message)?;
        assert_eq!(search_res["songs"][0]["name"], "Tum & Main");
        assert_eq!(search_res["songs"][0]["duration"], 245_000);
        assert_eq!(
            search_res["songs"][0]["cover"],
            "https://c.saavncdn.com/100/test-500x500.jpg"
        );

        let song_res = client
            .get_song_url(&Value::String("song01".into()))
            .await
            .map_err(|e| e.message)?;
        assert_eq!(song_res["bitrate"], 160_000);
        assert_eq!(song_res["type"], "audio/mp4");
        assert!(
            song_res["url"]
                .as_str()
                .is_some_and(|u| u.ends_with("/media/xyz_160.mp4"))
        );

        handle.abort();
        handle2.abort();
        Ok(())
    }
}
