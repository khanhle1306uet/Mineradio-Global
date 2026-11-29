//! Pure-Rust port of `ytmusic-api.js` using YouTube InnerTube HTTP over `reqwest` (`rustls-tls`).
//!
//! Preserves all 14 exported functions, schemas, error codes, validation-before-execution ordering,
//! `yt-dlp` binary hardening, and injectable HTTP/process transports for deterministic tests and
//! `rust/app` integration.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use base64::Engine as _;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::process::Command;
use tokio::sync::{Mutex, OnceCell, RwLock};
use url::Url;

use crate::js;

const ALLOWED_YT_HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtu.be",
    "www.youtube-nocookie.com",
    "youtube-nocookie.com",
];
const CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const IOS_UA: &str = "com.google.ios.youtube/20.11.6 (iPhone10,4; U; CPU iOS 16_7_7 like Mac OS X)";
const ANDROID_UA: &str = "com.google.android.youtube/21.03.36(Linux; U; Android 16; en_US; SM-S908E Build/TP1A.220624.014) gzip";

const STREAM_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const STREAM_PROBE_TIMEOUT_MS: u64 = 6_000;
const YTDLP_TIMEOUT_MS: u64 = 20_000;
const YTDLP_DOWNLOAD_TIMEOUT_MS: u64 = 30_000;
const YTDLP_CHECKSUMS_TIMEOUT_MS: u64 = 8_000;
const YTDLP_MIN_SIZE_BYTES: usize = 1024 * 1024;
const DEFAULT_INNERTUBE_BASE_URL: &str = "https://www.youtube.com/youtubei/v1";
const DEFAULT_YTDLP_RELEASE_BASE: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const YT_FLEX_COL_RENDERER: &str = "musicResponsiveListItemFlexColumnRenderer"; // recorded-literal: YouTube InnerTube JSON key from youtubei.js
const YT_PAGE_PODCAST_SHOW: &str = "MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE"; // recorded-literal: YouTube InnerTube pageType from youtubei.js
const YT_WATCH_ENDPOINT: &str = "watchEndpoint"; // recorded-literal: YouTube InnerTube endpoint key from youtubei.js

static VIDEO_ID_RE: OnceLock<Regex> = OnceLock::new();
static PLAYLIST_ID_RE: OnceLock<Regex> = OnceLock::new();
static DURATION_RE: OnceLock<Regex> = OnceLock::new();
static NOISE_PUNCT_RE: OnceLock<Regex> = OnceLock::new();
static NOISE_TYPE_RE: OnceLock<Regex> = OnceLock::new();
static NOISE_META_RE: OnceLock<Regex> = OnceLock::new();
static NOISE_YEAR_RE: OnceLock<Regex> = OnceLock::new();
static TRACK_COUNT_RE: OnceLock<Regex> = OnceLock::new();
static PLAYLIST_PREFIX_RE: OnceLock<Regex> = OnceLock::new();
static HOME_CHART_RE: OnceLock<Regex> = OnceLock::new();
static EXPLORE_CHART_RE: OnceLock<Regex> = OnceLock::new();
static PODCAST_QUERY_RE: OnceLock<Regex> = OnceLock::new();
static WEBM_MIME_RE: OnceLock<Regex> = OnceLock::new();
static SHA256_LINE_RE: OnceLock<Regex> = OnceLock::new();
static SHA256_HEX_RE: OnceLock<Regex> = OnceLock::new();
static VISITOR_COUNTER: AtomicU64 = AtomicU64::new(1);

fn re_get(cell: &'static OnceLock<Regex>, pat: &str) -> Result<&'static Regex, YtMusicError> {
    if let Some(re) = cell.get() {
        return Ok(re);
    }
    let re = Regex::new(pat).map_err(|e| YtMusicError::ApiError(format!("regex error: {e}")))?;
    let _ = cell.set(re);
    cell.get()
        .ok_or_else(|| YtMusicError::ApiError("regex init failed".into()))
}

/// Typed error carrying exact Mineradio/YTMusic error codes and JS-compatible messages.
#[derive(Debug, Clone, Error)]
pub enum YtMusicError {
    #[error("{0}")]
    InvalidVideoId(String),
    #[error("{0}")]
    InvalidPlaylistId(String),
    #[error("{0}")]
    InvalidAlbumId(String),
    #[error("{0}")]
    InitFailed(String),
    #[error("{0}")]
    NoPlayableStream(String),
    #[error("{0}")]
    YtDlpNoStreamUrl(String),
    #[error("{0}")]
    YtDlpStreamUnplayable(String),
    #[error("{0}")]
    YtDlpDownloadFailed(String),
    #[error("{0}")]
    YtDlpChecksumUnavailable(String),
    #[error("{0}")]
    YtDlpChecksumMismatch(String),
    #[error("TypeError: {0}")]
    TypeError(String),
    #[error("{0}")]
    ApiError(String),
}

impl YtMusicError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidVideoId(_) => "YTMUSIC_INVALID_VIDEO_ID",
            Self::InvalidPlaylistId(_) => "YTMUSIC_INVALID_PLAYLIST_ID",
            Self::InvalidAlbumId(_) => "YTMUSIC_INVALID_ALBUM_ID",
            Self::InitFailed(_) => "YTMUSIC_INIT_FAILED",
            Self::NoPlayableStream(_) => "YTMUSIC_NO_PLAYABLE_STREAM",
            Self::YtDlpNoStreamUrl(_) => "YTDLP_NO_STREAM_URL",
            Self::YtDlpStreamUnplayable(_) => "YTDLP_STREAM_UNPLAYABLE",
            Self::YtDlpDownloadFailed(_) => "YTDLP_DOWNLOAD_FAILED",
            Self::YtDlpChecksumUnavailable(_) => "YTDLP_CHECKSUM_UNAVAILABLE",
            Self::YtDlpChecksumMismatch(_) => "YTDLP_CHECKSUM_MISMATCH",
            Self::TypeError(_) => "ERR_TYPE",
            Self::ApiError(_) => "YTMUSIC_API_ERROR",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::TypeError(msg) => format!("TypeError: {msg}"),
            other => other.to_string(),
        }
    }
}

impl From<YtMusicError> for String {
    fn from(err: YtMusicError) -> Self {
        err.message()
    }
}

/// Probe result from `Range: bytes=0-` HTTP check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeResult {
    pub ok: bool,
    pub status: u16,
    pub bytes_read: usize,
}

/// Injectable HTTP transport trait for InnerTube calls, range probes, and binary downloads.
#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn post_json(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
    ) -> Result<(u16, Value), YtMusicError>;
    async fn probe_range_zero(
        &self,
        url: &str,
        user_agent: &str,
    ) -> Result<ProbeResult, YtMusicError>;
    async fn fetch_bytes(&self, url: &str, timeout_ms: u64)
    -> Result<(u16, Vec<u8>), YtMusicError>;
    async fn fetch_text(&self, url: &str, timeout_ms: u64) -> Result<(u16, String), YtMusicError>;
}

/// Injectable subprocess runner trait (never executes through a shell).
#[async_trait]
pub trait ProcessRunner: Send + Sync {
    async fn exec(
        &self,
        bin: &str,
        args: &[String],
        timeout_ms: u64,
    ) -> Result<String, YtMusicError>;
}

/// Pure-Rust `reqwest` (`rustls-tls`, no OpenSSL) HTTP transport.
#[derive(Debug, Clone)]
pub struct ReqwestTransport {
    client: reqwest::Client,
}

impl ReqwestTransport {
    pub fn new() -> Result<Self, YtMusicError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| {
                YtMusicError::InitFailed(format!("Failed to build reqwest client: {e}"))
            })?;
        Ok(Self { client })
    }
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn post_json(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
    ) -> Result<(u16, Value), YtMusicError> {
        let mut req = self.client.post(url).json(body);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| YtMusicError::ApiError(format!("InnerTube HTTP POST failed: {e}")))?;
        let status = resp.status().as_u16();
        let val = resp
            .json::<Value>()
            .await
            .map_err(|e| YtMusicError::ApiError(format!("InnerTube invalid JSON: {e}")))?;
        Ok((status, val))
    }

    async fn probe_range_zero(
        &self,
        url: &str,
        user_agent: &str,
    ) -> Result<ProbeResult, YtMusicError> {
        if url.trim().is_empty() {
            return Ok(ProbeResult {
                ok: false,
                status: 0,
                bytes_read: 0,
            });
        }
        let req = self
            .client
            .get(url)
            .header("Range", "bytes=0-")
            .header("User-Agent", user_agent);
        let Ok(Ok(mut resp)) =
            tokio::time::timeout(Duration::from_millis(STREAM_PROBE_TIMEOUT_MS), req.send()).await
        else {
            return Ok(ProbeResult {
                ok: false,
                status: 0,
                bytes_read: 0,
            });
        };
        let status = resp.status().as_u16();
        if status == 200 || status == 206 {
            let chunk_res =
                tokio::time::timeout(Duration::from_millis(STREAM_PROBE_TIMEOUT_MS), resp.chunk())
                    .await;
            let bytes_read = match chunk_res {
                Ok(Ok(Some(bytes))) => bytes.len(),
                _ => 0,
            };
            drop(resp);
            return Ok(ProbeResult {
                ok: bytes_read > 0,
                status,
                bytes_read,
            });
        }
        drop(resp);
        Ok(ProbeResult {
            ok: false,
            status,
            bytes_read: 0,
        })
    }

    async fn fetch_bytes(
        &self,
        url: &str,
        timeout_ms: u64,
    ) -> Result<(u16, Vec<u8>), YtMusicError> {
        let resp = tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            self.client.get(url).send(),
        )
        .await
        .map_err(|_| YtMusicError::YtDlpDownloadFailed("Download timed out".into()))?
        .map_err(|e| YtMusicError::YtDlpDownloadFailed(format!("Download request failed: {e}")))?;
        let status = resp.status().as_u16();
        let bytes = tokio::time::timeout(Duration::from_millis(timeout_ms), resp.bytes())
            .await
            .map_err(|_| YtMusicError::YtDlpDownloadFailed("Download body timed out".into()))?
            .map_err(|e| {
                YtMusicError::YtDlpDownloadFailed(format!("Failed reading download body: {e}"))
            })?;
        Ok((status, bytes.to_vec()))
    }

    async fn fetch_text(&self, url: &str, timeout_ms: u64) -> Result<(u16, String), YtMusicError> {
        let resp = tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            self.client.get(url).send(),
        )
        .await
        .map_err(|_| YtMusicError::ApiError("Text fetch timed out".into()))?
        .map_err(|e| YtMusicError::ApiError(format!("Text fetch failed: {e}")))?;
        let status = resp.status().as_u16();
        let text = tokio::time::timeout(Duration::from_millis(timeout_ms), resp.text())
            .await
            .map_err(|_| YtMusicError::ApiError("Text body timed out".into()))?
            .map_err(|e| YtMusicError::ApiError(format!("Text body read failed: {e}")))?;
        Ok((status, text))
    }
}

/// Direct subprocess runner (`Command::new` with discrete arguments, never a shell).
#[derive(Debug, Default, Clone, Copy)]
pub struct TokioProcessRunner;

#[async_trait]
impl ProcessRunner for TokioProcessRunner {
    async fn exec(
        &self,
        bin: &str,
        args: &[String],
        timeout_ms: u64,
    ) -> Result<String, YtMusicError> {
        let mut cmd = Command::new(bin);
        cmd.args(args);
        cmd.kill_on_drop(true);
        let output = tokio::time::timeout(Duration::from_millis(timeout_ms), cmd.output())
            .await
            .map_err(|_| YtMusicError::ApiError(format!("Subprocess {bin} timed out")))?
            .map_err(|e| YtMusicError::ApiError(format!("Subprocess {bin} failed: {e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(YtMusicError::ApiError(format!(
                "Subprocess {bin} exited {}: {}",
                output.status,
                stderr.trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// Client configuration supporting custom InnerTube base URL for testing and `rust/app`.
#[derive(Debug, Clone)]
pub struct YtMusicConfig {
    pub innertube_base_url: String,
    pub sw_js_data_url: String,
    pub ytdlp_release_base: String,
    pub ytdlp_cache_dir: Option<PathBuf>,
    pub ytdlp_bin_path: Option<PathBuf>,
    pub lang: String,
    pub location: String,
}

impl Default for YtMusicConfig {
    fn default() -> Self {
        let base = std::env::var("YTMUSIC_INNERTUBE_BASE_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_INNERTUBE_BASE_URL.to_string());
        let sw_js_data_url = Url::parse(&base)
            .ok()
            .map(|u| u.origin().ascii_serialization())
            .filter(|orig| orig != "null")
            .map(|orig| format!("{orig}/sw.js_data"))
            .unwrap_or_else(|| "https://www.youtube.com/sw.js_data".to_string());
        let ytdlp_release_base = std::env::var("YTMUSIC_YTDLP_RELEASE_BASE")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_YTDLP_RELEASE_BASE.to_string());
        Self {
            innertube_base_url: base,
            sw_js_data_url,
            ytdlp_release_base,
            ytdlp_cache_dir: None,
            ytdlp_bin_path: None,
            lang: "vi".to_string(),
            location: "VN".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
struct InnertubeSession {
    visitor_data: String,
    ytmusic_version: String,
    web_version: String,
}

#[derive(Debug, Clone)]
struct CachedStream {
    expires_at: Instant,
    value: Value,
}

#[derive(Debug, Clone, Copy)]
enum ClientProfile {
    YtMusic,
    Web,
    Ios,
    Android,
}

impl ClientProfile {
    fn client_name_id(self) -> &'static str {
        match self {
            Self::YtMusic => "67",
            Self::Web => "1",
            Self::Ios => "5",
            Self::Android => "3",
        }
    }
    fn client_name(self) -> &'static str {
        match self {
            Self::YtMusic => "WEB_REMIX",
            Self::Web => "WEB",
            Self::Ios => "iOS",
            Self::Android => "ANDROID",
        }
    }
    fn user_agent(self) -> &'static str {
        match self {
            Self::YtMusic | Self::Web => CHROME_UA,
            Self::Ios => IOS_UA,
            Self::Android => ANDROID_UA,
        }
    }
}

type InflightSlot = Arc<OnceCell<Result<Value, YtMusicError>>>;
type InflightMap = Mutex<HashMap<String, InflightSlot>>;

/// Pure-Rust YouTube Music client with injectable HTTP transport and subprocess runner.
pub struct YtMusicClient {
    config: YtMusicConfig,
    transport: Arc<dyn HttpTransport>,
    runner: Arc<dyn ProcessRunner>,
    session: Mutex<Option<InnertubeSession>>,
    stream_cache: RwLock<HashMap<String, CachedStream>>,
    stream_inflight: InflightMap,
}

impl YtMusicClient {
    pub fn with_transport(
        config: YtMusicConfig,
        transport: Arc<dyn HttpTransport>,
        runner: Arc<dyn ProcessRunner>,
    ) -> Self {
        Self {
            config,
            transport,
            runner,
            session: Mutex::new(None),
            stream_cache: RwLock::new(HashMap::new()),
            stream_inflight: Mutex::new(HashMap::new()),
        }
    }

    pub fn default_client() -> Result<Self, YtMusicError> {
        Ok(Self::with_transport(
            YtMusicConfig::default(),
            Arc::new(ReqwestTransport::new()?),
            Arc::new(TokioProcessRunner),
        ))
    }

    async fn get_session(&self) -> Result<InnertubeSession, YtMusicError> {
        {
            let guard = self.session.lock().await;
            if let Some(sess) = guard.as_ref() {
                return Ok(sess.clone());
            }
        }
        let sess = match self.init_session_once().await {
            Ok(s) => s,
            Err(_) => self.init_session_once().await?,
        };
        let mut guard = self.session.lock().await;
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.clone());
        }
        *guard = Some(sess.clone());
        Ok(sess)
    }

    async fn init_session_once(&self) -> Result<InnertubeSession, YtMusicError> {
        let mut visitor_data = generate_local_visitor_data();
        if let Ok((status, text)) = self
            .transport
            .fetch_text(&self.config.sw_js_data_url, 8_000)
            .await
            && (200..300).contains(&status)
        {
            let trimmed = text
                .strip_prefix(")]}'\n")
                .or_else(|| text.strip_prefix(")]}'"))
                .unwrap_or(&text);
            if let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
                && let Some(vd) = parsed
                    .get(0)
                    .and_then(|v| v.get(2))
                    .and_then(|v| v.get(0))
                    .and_then(|v| v.get(0))
                    .and_then(|v| v.get(13))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
            {
                visitor_data = vd.to_string();
            }
        }
        Ok(InnertubeSession {
            visitor_data,
            ytmusic_version: "1.20250219.01.00".to_string(),
            web_version: "2.20260623.01.00".to_string(),
        })
    }

    async fn innertube_post(
        &self,
        endpoint: &str,
        profile: ClientProfile,
        extra: IndexMap<String, Value>,
    ) -> Result<Value, YtMusicError> {
        let session = self.get_session().await?;
        let url = format!(
            "{}/{}?prettyPrint=false&alt=json",
            self.config.innertube_base_url,
            endpoint.trim_start_matches('/')
        );
        let client_version = match profile {
            ClientProfile::YtMusic => session.ytmusic_version.as_str(),
            ClientProfile::Web => session.web_version.as_str(),
            ClientProfile::Ios => "20.11.6",
            ClientProfile::Android => "21.03.36",
        };
        let mut client_obj = serde_json::Map::new();
        client_obj.insert("hl".into(), Value::String(self.config.lang.clone()));
        client_obj.insert("gl".into(), Value::String(self.config.location.clone()));
        client_obj.insert(
            "clientName".into(),
            Value::String(profile.client_name().into()),
        );
        client_obj.insert("clientVersion".into(), Value::String(client_version.into()));
        client_obj.insert(
            "visitorData".into(),
            Value::String(session.visitor_data.clone()),
        );
        match profile {
            ClientProfile::YtMusic => {
                client_obj.insert("platform".into(), Value::String("DESKTOP".into()));
            }
            ClientProfile::Web => {
                client_obj.insert("platform".into(), Value::String("DESKTOP".into()));
                client_obj.insert("browserName".into(), Value::String("Chrome".into()));
                client_obj.insert("osName".into(), Value::String("Windows".into()));
                client_obj.insert("osVersion".into(), Value::String("10.0".into()));
            }
            ClientProfile::Ios => {
                client_obj.insert("deviceMake".into(), Value::String("Apple".into()));
                client_obj.insert("deviceModel".into(), Value::String("iPhone10,4".into()));
                client_obj.insert("osName".into(), Value::String("iOS".into()));
                client_obj.insert("osVersion".into(), Value::String("16.7.7.20H330".into()));
                client_obj.insert("platform".into(), Value::String("MOBILE".into()));
            }
            ClientProfile::Android => {
                client_obj.insert("androidSdkVersion".into(), serde_json::json!(36));
                client_obj.insert("osName".into(), Value::String("Android".into()));
                client_obj.insert("osVersion".into(), Value::String("13".into()));
                client_obj.insert("platform".into(), Value::String("MOBILE".into()));
                client_obj.insert(
                    "clientFormFactor".into(),
                    Value::String("SMALL_FORM_FACTOR".into()),
                );
            }
        }
        let mut body = serde_json::Map::new();
        let mut ctx = serde_json::Map::new();
        ctx.insert("client".into(), Value::Object(client_obj));
        body.insert("context".into(), Value::Object(ctx));
        if matches!(profile, ClientProfile::YtMusic) {
            body.insert("isAudioOnly".into(), Value::Bool(true));
        }
        for (k, v) in extra {
            body.insert(k, v);
        }

        let mut headers = vec![
            ("Accept".into(), "*/*".into()),
            ("Accept-Language".into(), "*".into()),
            ("Content-Type".into(), "application/json".into()),
            ("X-Goog-Visitor-Id".into(), session.visitor_data),
            (
                "X-Youtube-Client-Name".into(),
                profile.client_name_id().into(),
            ),
            ("X-Youtube-Client-Version".into(), client_version.into()),
            ("User-Agent".into(), profile.user_agent().into()),
            ("Origin".into(), "https://www.youtube.com".into()),
        ];
        if matches!(profile, ClientProfile::Android) {
            headers.push(("X-GOOG-API-FORMAT-VERSION".into(), "2".into()));
        }
        let (status, json) = self
            .transport
            .post_json(&url, &headers, &Value::Object(body))
            .await?;
        if !(200..300).contains(&status) {
            return Err(YtMusicError::ApiError(format!(
                "InnerTube {endpoint} returned HTTP {status}"
            )));
        }
        Ok(json)
    }

    pub async fn search_yt_music(
        &self,
        query: &Value,
        options: Option<&Value>,
    ) -> Result<Value, YtMusicError> {
        let q = normalize_text_js(query);
        if q.is_empty() {
            return Ok(build_search_result(Vec::new(), Vec::new(), false));
        }
        let opts = match options {
            Some(Value::Null) => {
                return Err(YtMusicError::TypeError(
                    "Cannot read properties of null (reading 'type')".into(),
                ));
            }
            Some(v) if !js::is_undefined(v) => Some(v),
            _ => None,
        };
        let search_type = opts
            .and_then(|o| o.get("type"))
            .filter(|v| !v.is_null() && !js::is_undefined(v) && !js_is_falsy_val(v))
            .map(|v| js_to_string(v).to_ascii_lowercase());
        let Some(limit) = js_clamp_limit(opts.and_then(|o| o.get("limit")), 20.0, 1.0, 100.0)
        else {
            return Ok(build_search_result(Vec::new(), Vec::new(), false));
        };
        let offset = js_clamp_offset(opts.and_then(|o| o.get("offset")));

        let mut extra = IndexMap::new();
        extra.insert("query".into(), Value::String(q));
        if let Some(ref ty) = search_type
            && let Some(params) = search_filter_params(ty)
        {
            extra.insert("params".into(), Value::String(params.into()));
        }

        let first_page = self
            .innertube_post("search", ClientProfile::YtMusic, extra)
            .await?;
        let (mut collected_nodes, mut next_cont) = extract_search_nodes_and_cont(&first_page);

        let target_count = offset.saturating_add(limit);
        let mut guard = 0usize;
        while collected_nodes.len() < target_count && next_cont.is_some() && guard < 3 {
            guard += 1;
            let Some(token) = next_cont.take() else { break };
            let mut cont_extra = IndexMap::new();
            cont_extra.insert("continuation".into(), Value::String(token));
            match self
                .innertube_post("search", ClientProfile::YtMusic, cont_extra)
                .await
            {
                Ok(page) => {
                    let (nodes, c) = extract_search_nodes_and_cont(&page);
                    collected_nodes.extend(nodes);
                    next_cont = c;
                }
                Err(_) => break,
            }
        }

        let mut songs_all = Vec::new();
        let mut playlists_all = Vec::new();
        let is_playlist_only = search_type.as_deref() == Some("playlist");
        for node in &collected_nodes {
            if is_message_node(node) {
                continue;
            }
            if let Some(pl) = map_yt_music_playlist_summary(node) {
                playlists_all.push(pl);
                continue;
            }
            if !is_playlist_only && let Some(track) = map_yt_music_track_value(node) {
                songs_all.push(track);
            }
        }

        let deduped_songs = dedupe_by_id(songs_all);
        let deduped_playlists = dedupe_by_id(playlists_all);
        let songs = if is_playlist_only {
            Vec::new()
        } else {
            slice_vec(&deduped_songs, offset, limit)
        };
        let playlists = slice_vec(&deduped_playlists, offset, limit);
        let has_more = next_cont.is_some()
            || if is_playlist_only {
                deduped_playlists.len() > offset.saturating_add(limit)
            } else {
                deduped_songs.len() > offset.saturating_add(limit)
            };
        Ok(build_search_result(songs, playlists, has_more))
    }

    pub async fn get_yt_music_home(&self, options: Option<&Value>) -> Result<Value, YtMusicError> {
        let _ = self.get_session().await?;
        let opts = match options {
            Some(Value::Null) => {
                return Err(YtMusicError::TypeError(
                    "Cannot read properties of null (reading 'limit')".into(),
                ));
            }
            Some(v) if !js::is_undefined(v) => Some(v),
            _ => None,
        };
        let limit_songs =
            js_clamp_limit(opts.and_then(|o| o.get("limit")), 20.0, 1.0, 50.0).unwrap_or(0);

        let mut home_extra = IndexMap::new();
        home_extra.insert("browseId".into(), Value::String("FEmusic_home".into()));
        let mut explore_extra = IndexMap::new();
        explore_extra.insert("browseId".into(), Value::String("FEmusic_explore".into()));
        let (home_res, explore_res) = tokio::join!(
            self.innertube_post("browse", ClientProfile::YtMusic, home_extra),
            self.innertube_post("browse", ClientProfile::YtMusic, explore_extra)
        );

        let mut daily_songs = Vec::new();
        let mut playlists = Vec::new();
        let mut charts = Vec::new();
        let home_chart_re = re_get(
            &HOME_CHART_RE,
            r"(?i-u)thịnh hành|chart|trending|bảng xếp hạng|top",
        )?;
        let explore_chart_re = re_get(
            &EXPLORE_CHART_RE,
            r"(?i-u)thịnh hành|chart|trending|video nhạc mới|top",
        )?;

        if let Ok(home_json) = home_res {
            for (sec_title, items) in extract_browse_sections(&home_json) {
                let is_chart = home_chart_re.is_match(&sec_title.to_lowercase());
                for item in &items {
                    if let Some(pl) = map_yt_music_playlist_summary(item) {
                        playlists.push(pl);
                    } else if let Some(track) = map_yt_music_track_value(item) {
                        if is_chart {
                            charts.push(track);
                        } else {
                            daily_songs.push(track);
                        }
                    }
                }
            }
        }
        if let Ok(explore_json) = explore_res {
            for (sec_title, items) in extract_browse_sections(&explore_json) {
                let is_chart = explore_chart_re.is_match(&sec_title.to_lowercase());
                for item in &items {
                    if let Some(pl) = map_yt_music_playlist_summary(item) {
                        playlists.push(pl);
                    } else if let Some(track) = map_yt_music_track_value(item) {
                        if is_chart || charts.len() < limit_songs {
                            charts.push(track.clone());
                        }
                        if daily_songs.len() < limit_songs {
                            daily_songs.push(track);
                        }
                    }
                }
            }
        }

        if daily_songs.len() < 6 || playlists.len() < 4 {
            let (need_songs, need_playlists) = (daily_songs.len() < 6, playlists.len() < 4);
            let song_opts = serde_json::json!({ "type": "song", "limit": 15 });
            let pl_opts = serde_json::json!({ "type": "playlist", "limit": 10 });
            let (fb_songs, fb_pls) = tokio::join!(
                async {
                    if need_songs {
                        self.search_yt_music(
                            &Value::String("V-Pop Hits Việt Nam".into()),
                            Some(&song_opts),
                        )
                        .await
                        .ok()
                    } else {
                        None
                    }
                },
                async {
                    if need_playlists {
                        self.search_yt_music(
                            &Value::String("Top Hits V-Pop Global".into()),
                            Some(&pl_opts),
                        )
                        .await
                        .ok()
                    } else {
                        None
                    }
                }
            );
            if let Some(arr) = fb_songs
                .as_ref()
                .and_then(|v| v.get("songs"))
                .and_then(|s| s.as_array())
            {
                daily_songs.extend(arr.iter().cloned());
            }
            if let Some(arr) = fb_pls
                .as_ref()
                .and_then(|v| v.get("playlists"))
                .and_then(|s| s.as_array())
            {
                playlists.extend(arr.iter().cloned());
            }
        }
        if charts.len() < 6 {
            charts.extend(daily_songs.iter().cloned());
        }

        let mut out = IndexMap::new();
        out.insert(
            "dailySongs".into(),
            Value::Array(
                dedupe_by_id(daily_songs)
                    .into_iter()
                    .take(limit_songs)
                    .collect(),
            ),
        );
        out.insert(
            "playlists".into(),
            Value::Array(
                dedupe_by_id(playlists)
                    .into_iter()
                    .take(limit_songs)
                    .collect(),
            ),
        );
        out.insert(
            "charts".into(),
            Value::Array(dedupe_by_id(charts).into_iter().take(limit_songs).collect()),
        );
        Ok(indexmap_to_value(out))
    }

    pub async fn get_yt_music_lyric(&self, video_id_or_url: &Value) -> Result<Value, YtMusicError> {
        let Some(video_id) = extract_video_id_opt(video_id_or_url) else {
            return Err(YtMusicError::InvalidVideoId(
                "Invalid YouTube video ID or URL".into(),
            ));
        };
        let _ = self.get_session().await?;

        let mut plain_lyrics = String::new();
        let mut next_extra = IndexMap::new();
        next_extra.insert("videoId".into(), Value::String(video_id));
        if let Ok(next_json) = self
            .innertube_post("next", ClientProfile::YtMusic, next_extra)
            .await
            && let Some(browse_id) = extract_lyrics_browse_id(&next_json)
        {
            let mut browse_extra = IndexMap::new();
            browse_extra.insert("browseId".into(), Value::String(browse_id));
            if let Ok(lyrics_json) = self
                .innertube_post("browse", ClientProfile::YtMusic, browse_extra)
                .await
            {
                plain_lyrics = extract_lyrics_text(&lyrics_json).trim().to_string();
            }
        }

        let mut out = IndexMap::new();
        out.insert("lrc".into(), Value::String(String::new()));
        out.insert("tlyric".into(), Value::String(String::new()));
        out.insert("klyric".into(), Value::String(String::new()));
        out.insert("plainLyrics".into(), Value::String(plain_lyrics));
        out.insert("synced".into(), Value::Bool(false));
        out.insert("source".into(), Value::String("ytmusic".into()));
        Ok(indexmap_to_value(out))
    }

    pub async fn get_yt_music_playlist(
        &self,
        id_or_url: &Value,
        options: Option<&Value>,
    ) -> Result<Value, YtMusicError> {
        let Some(playlist_id) = extract_playlist_id_opt(id_or_url) else {
            return Err(YtMusicError::InvalidPlaylistId(
                "Invalid YouTube playlist ID or URL".into(),
            ));
        };
        if matches!(options, Some(Value::Null)) {
            return Err(YtMusicError::TypeError(
                "Cannot read properties of null (reading 'limit')".into(),
            ));
        }
        let limit =
            js_clamp_limit(options.and_then(|o| o.get("limit")), 100.0, 1.0, 200.0).unwrap_or(0);
        let _ = self.get_session().await?;

        let vl_id = if playlist_id.starts_with("VL") {
            playlist_id.clone()
        } else {
            format!("VL{playlist_id}")
        };
        let mut primary_extra = IndexMap::new();
        primary_extra.insert("browseId".into(), Value::String(vl_id));

        let mut parsed_music = None;
        if let Ok(raw_music) = self
            .innertube_post("browse", ClientProfile::YtMusic, primary_extra)
            .await
        {
            let parsed = parse_music_playlist(&raw_music, limit);
            if !parsed.items.is_empty() {
                parsed_music = Some(parsed);
            }
        }

        let parsed = if let Some(p) = parsed_music {
            p
        } else {
            let web_browse_id = format!(
                "VL{}",
                playlist_id.strip_prefix("VL").unwrap_or(&playlist_id)
            );
            let mut web_extra = IndexMap::new();
            web_extra.insert("browseId".into(), Value::String(web_browse_id));
            let raw_web = self
                .innertube_post("browse", ClientProfile::Web, web_extra)
                .await?;
            if let Some(alert_err) = extract_playlist_error_alert(&raw_web) {
                return Err(YtMusicError::ApiError(alert_err));
            }
            let p = parse_web_playlist(&raw_web);
            if p.items.is_empty() && p.name == "YouTube Music Playlist" {
                return Err(YtMusicError::ApiError(
                    "Danh sách phát không tồn tại.".into(),
                ));
            }
            p
        };

        let tracks: Vec<Value> = dedupe_by_id(
            parsed
                .items
                .iter()
                .filter_map(map_yt_music_track_value)
                .collect(),
        )
        .into_iter()
        .take(limit)
        .collect();
        let final_cover = if !parsed.cover.is_empty() {
            parsed.cover
        } else {
            str_at(tracks.first().unwrap_or(&Value::Null), &["cover"]).to_string()
        };
        let final_count = if parsed.track_count > 0 {
            parsed.track_count
        } else {
            tracks.len()
        };

        let mut pl_obj = IndexMap::new();
        pl_obj.insert("id".into(), Value::String(playlist_id));
        pl_obj.insert("provider".into(), Value::String("ytmusic".into()));
        pl_obj.insert("name".into(), Value::String(parsed.name));
        pl_obj.insert("cover".into(), Value::String(final_cover));
        pl_obj.insert(
            "trackCount".into(),
            Value::Number(serde_json::Number::from(final_count)),
        );
        pl_obj.insert("creator".into(), Value::String(parsed.creator));

        let mut out = IndexMap::new();
        out.insert("playlist".into(), indexmap_to_value(pl_obj));
        out.insert("tracks".into(), Value::Array(tracks));
        Ok(indexmap_to_value(out))
    }

    pub async fn get_yt_music_album(
        &self,
        id_or_url: &Value,
        options: Option<&Value>,
    ) -> Result<Value, YtMusicError> {
        let Some(album_id) = extract_album_id_opt(id_or_url) else {
            return Err(YtMusicError::InvalidAlbumId(
                "Invalid YouTube Music album ID or URL".into(),
            ));
        };
        if matches!(options, Some(Value::Null)) {
            return Err(YtMusicError::TypeError(
                "Cannot read properties of null (reading 'limit')".into(),
            ));
        }
        let limit =
            js_clamp_limit(options.and_then(|o| o.get("limit")), 80.0, 1.0, 200.0).unwrap_or(0);
        let _ = self.get_session().await?;

        if album_id.starts_with("MPR")
            || album_id.starts_with("FEmusic_library_privately_owned_release")
        {
            let mut extra = IndexMap::new();
            extra.insert("browseId".into(), Value::String(album_id.clone()));
            if let Ok(raw_album) = self
                .innertube_post("browse", ClientProfile::YtMusic, extra)
                .await
                && let Some(res) = parse_music_album(&raw_album, &album_id, limit)
            {
                return Ok(res);
            }
        }

        let pl = self
            .get_yt_music_playlist(id_or_url, Some(&serde_json::json!({ "limit": limit })))
            .await?;
        let tracks = pl
            .get("tracks")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let pl_info = pl.get("playlist").unwrap_or(&Value::Null);
        let id = non_empty(str_at(pl_info, &["id"]), &album_id);
        let name = non_empty(str_at(pl_info, &["name"]), "YouTube Music Album");
        let first_track = tracks.first().unwrap_or(&Value::Null);
        let cover = non_empty(str_at(pl_info, &["cover"]), str_at(first_track, &["cover"]));
        let artist = non_empty(
            str_at(pl_info, &["creator"]),
            str_at(first_track, &["artist"]),
        );

        let mut alb = IndexMap::new();
        alb.insert("id".into(), Value::String(id));
        alb.insert("provider".into(), Value::String("ytmusic".into()));
        alb.insert("name".into(), Value::String(name));
        alb.insert("cover".into(), Value::String(cover));
        alb.insert("artist".into(), Value::String(artist));

        let mut out = IndexMap::new();
        out.insert("album".into(), indexmap_to_value(alb));
        out.insert("songs".into(), Value::Array(tracks));
        Ok(indexmap_to_value(out))
    }

    pub async fn search_yt_music_podcasts(
        &self,
        query: &Value,
        limit: Option<f64>,
    ) -> Result<Value, YtMusicError> {
        let q_raw = normalize_text_js(query);
        let q = if q_raw.is_empty() {
            "podcast".to_string()
        } else {
            q_raw
        };
        let max_items = clamp_num_limit(limit, 15.0, 1.0, 50.0);

        let primary = self
            .search_yt_music(
                &Value::String(q.clone()),
                Some(&serde_json::json!({ "type": "podcast", "limit": max_items })),
            )
            .await?;
        if let Some(arr) = primary.get("songs").and_then(|v| v.as_array())
            && !arr.is_empty()
        {
            return Ok(build_items_result(
                arr.iter().take(max_items).cloned().collect(),
            ));
        }

        let pod_re = re_get(&PODCAST_QUERY_RE, r"(?i-u)podcast|radio|mix|dj")?;
        let fallback_q = if pod_re.is_match(&q) {
            q
        } else {
            format!("{q} podcast")
        };

        let secondary = self
            .search_yt_music(
                &Value::String(fallback_q.clone()),
                Some(&serde_json::json!({ "type": "video", "limit": max_items })),
            )
            .await?;
        if let Some(arr) = secondary.get("songs").and_then(|v| v.as_array())
            && !arr.is_empty()
        {
            return Ok(build_items_result(
                arr.iter().take(max_items).cloned().collect(),
            ));
        }

        let tertiary = self
            .search_yt_music(
                &Value::String(fallback_q),
                Some(&serde_json::json!({ "type": "song", "limit": max_items })),
            )
            .await?;
        let t_songs = tertiary
            .get("songs")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(build_items_result(
            t_songs.into_iter().take(max_items).collect(),
        ))
    }

    pub async fn get_yt_music_hot_podcasts(
        &self,
        limit: Option<f64>,
    ) -> Result<Value, YtMusicError> {
        let max_items = clamp_num_limit(limit, 15.0, 1.0, 50.0);
        let mut collected = Vec::new();
        for q in ["podcast vietnam", "lofi chill mix radio"] {
            if collected.len() >= max_items {
                break;
            }
            if let Ok(res) = self
                .search_yt_music_podcasts(&Value::String(q.into()), Some(max_items as f64))
                .await
                && let Some(items) = res.get("items").and_then(|v| v.as_array())
            {
                collected.extend(items.iter().cloned());
            }
        }
        Ok(build_items_result(
            dedupe_by_id(collected)
                .into_iter()
                .take(max_items)
                .collect(),
        ))
    }

    pub async fn probe_stream_url(&self, url: &str) -> Result<ProbeResult, YtMusicError> {
        self.transport.probe_range_zero(url, CHROME_UA).await
    }

    pub async fn ensure_yt_dlp_binary(&self) -> Result<String, YtMusicError> {
        let dir = self
            .config
            .ytdlp_cache_dir
            .clone()
            .unwrap_or_else(get_default_ytdlp_cache_dir);
        let exe_name = ytdlp_exe_name();
        let target_path = dir.join(exe_name);
        if target_path.exists() {
            if is_valid_existing_ytdlp_file(&target_path, current_platform()) {
                return Ok(target_path.to_string_lossy().into_owned());
            }
            let _ = std::fs::remove_file(&target_path);
        }
        std::fs::create_dir_all(&dir).map_err(|e| {
            YtMusicError::YtDlpDownloadFailed(format!("Failed to create cache dir: {e}"))
        })?;

        let download_url = format!("{}/{}", self.config.ytdlp_release_base, exe_name);
        let (status, bytes) = self
            .transport
            .fetch_bytes(&download_url, YTDLP_DOWNLOAD_TIMEOUT_MS)
            .await?;
        if !(200..300).contains(&status) {
            return Err(YtMusicError::YtDlpDownloadFailed(format!(
                "Failed to download yt-dlp ({status})"
            )));
        }
        if !is_valid_ytdlp_binary_buffer(&bytes, current_platform()) {
            return Err(YtMusicError::YtDlpDownloadFailed(
                "Downloaded yt-dlp binary failed size or magic-byte validation".into(),
            ));
        }

        let sums_url = format!("{}/SHA2-256SUMS", self.config.ytdlp_release_base);
        let sums_text = match self
            .transport
            .fetch_text(&sums_url, YTDLP_CHECKSUMS_TIMEOUT_MS)
            .await
        {
            Ok((sum_status, text)) if (200..300).contains(&sum_status) => text,
            _ => String::new(),
        };
        let expected_hash = parse_sha256_sums_for_file(&sums_text, exe_name)?;
        let allow_unverified =
            std::env::var("MINERADIO_YTDLP_ALLOW_UNVERIFIED").as_deref() == Ok("1");
        if expected_hash.is_empty() && !allow_unverified {
            return Err(YtMusicError::YtDlpChecksumUnavailable(format!(
                "Unable to verify SHA-256 checksum for {exe_name} from release SHA2-256SUMS"
            )));
        }
        let actual_hash = sha256_hex(&bytes);
        if !expected_hash.is_empty() && actual_hash != expected_hash {
            return Err(YtMusicError::YtDlpChecksumMismatch(format!(
                "Downloaded yt-dlp SHA-256 mismatch (expected {expected_hash}, got {actual_hash})"
            )));
        }

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let tmp_path = dir.join(format!("{exe_name}.tmp-{}-{nonce}", std::process::id()));
        std::fs::write(&tmp_path, &bytes).map_err(|e| {
            YtMusicError::YtDlpDownloadFailed(format!("Failed writing temp yt-dlp: {e}"))
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o755));
        }
        std::fs::rename(&tmp_path, &target_path).map_err(|e| {
            YtMusicError::YtDlpDownloadFailed(format!("Failed finalizing yt-dlp: {e}"))
        })?;
        if !expected_hash.is_empty() {
            let _ = std::fs::write(
                format!("{}.sha256", target_path.display()),
                format!("{expected_hash}\n"),
            );
        }
        Ok(target_path.to_string_lossy().into_owned())
    }

    pub async fn resolve_yt_dlp_binary(&self) -> Result<String, YtMusicError> {
        if let Some(ref p) = self.config.ytdlp_bin_path
            && p.exists()
        {
            return Ok(p.to_string_lossy().into_owned());
        }
        if let Ok(custom) = std::env::var("MINERADIO_YTDLP_PATH") {
            let trimmed = normalize_str(&custom);
            if !trimmed.is_empty() && Path::new(&trimmed).exists() {
                return Ok(trimmed);
            }
        }
        let dir = self
            .config
            .ytdlp_cache_dir
            .clone()
            .unwrap_or_else(get_default_ytdlp_cache_dir);
        let cached = dir.join(ytdlp_exe_name());
        if is_valid_existing_ytdlp_file(&cached, current_platform()) {
            return Ok(cached.to_string_lossy().into_owned());
        }
        let lookup_cmd = if cfg!(windows) { "where.exe" } else { "which" };
        if let Ok(stdout) = self
            .runner
            .exec(lookup_cmd, &["yt-dlp".into()], 3_000)
            .await
        {
            for line in stdout.lines() {
                let first = line.trim();
                if !first.is_empty() && Path::new(first).exists() {
                    return Ok(first.to_string());
                }
            }
        }
        self.ensure_yt_dlp_binary().await
    }

    async fn resolve_via_ytdlp(&self, video_id: &str) -> Result<Value, YtMusicError> {
        let bin = self.resolve_yt_dlp_binary().await?;
        let args = vec![
            "--no-playlist".into(),
            "--no-warnings".into(),
            "--no-cache-dir".into(),
            "-g".into(),
            "-f".into(),
            "bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio/best".into(),
            format!("https://www.youtube.com/watch?v={video_id}"),
        ];
        let stdout = self.runner.exec(&bin, &args, YTDLP_TIMEOUT_MS).await?;
        let stream_url = stdout
            .lines()
            .map(|l| l.trim())
            .find(|l| l.starts_with("https://") || l.starts_with("http://"))
            .map(|s| s.to_string())
            .ok_or_else(|| {
                YtMusicError::YtDlpNoStreamUrl("yt-dlp returned no playable stream URL".into())
            })?;
        let webm_re = re_get(
            &WEBM_MIME_RE,
            r"(?i-u)(?:[?&]mime=audio%2Fwebm|mime=audio/webm)",
        )?;
        let mime_type = if webm_re.is_match(&stream_url) {
            "audio/webm"
        } else {
            "audio/mp4"
        };
        Ok(build_stream_result(
            &stream_url,
            mime_type,
            128_000,
            0,
            "yt-dlp",
        ))
    }

    async fn resolve_via_youtubei(&self, video_id: &str) -> Result<Option<Value>, YtMusicError> {
        let _ = self.get_session().await?;
        for profile in [
            ClientProfile::Ios,
            ClientProfile::Web,
            ClientProfile::Android,
        ] {
            let mut extra = IndexMap::new();
            extra.insert("videoId".into(), Value::String(video_id.into()));
            extra.insert("racyCheckOk".into(), Value::Bool(true));
            extra.insert("contentCheckOk".into(), Value::Bool(true));
            extra.insert(
                "playbackContext".into(),
                serde_json::json!({
                    "contentPlaybackContext": { "vis": 0, "splay": false, "lactMilliseconds": "-1" }
                }),
            );
            let Ok(player_json) = self.innertube_post("player", profile, extra).await else {
                continue;
            };
            let Some(chosen) = choose_best_audio_format(&player_json) else {
                continue;
            };
            let Ok(probe) = self.probe_stream_url(&chosen.url).await else {
                continue;
            };
            if probe.ok {
                return Ok(Some(build_stream_result(
                    &chosen.url,
                    &chosen.mime_type,
                    chosen.bitrate,
                    chosen.duration_ms,
                    "youtubei",
                )));
            }
        }
        Ok(None)
    }

    async fn try_ytdlp_with_probe(
        &self,
        video_id: &str,
        err_slot: &mut Option<YtMusicError>,
    ) -> Option<Value> {
        match self.resolve_via_ytdlp(video_id).await {
            Ok(cand) => {
                let url = str_at(&cand, &["url"]);
                if url.is_empty() {
                    return None;
                }
                match self.probe_stream_url(url).await {
                    Ok(p) if p.ok => Some(cand),
                    Ok(p) => {
                        if err_slot.is_none() {
                            *err_slot = Some(YtMusicError::YtDlpStreamUnplayable(format!(
                                "yt-dlp stream returned HTTP {}",
                                p.status
                            )));
                        }
                        None
                    }
                    Err(e) => {
                        if err_slot.is_none() {
                            *err_slot = Some(e);
                        }
                        None
                    }
                }
            }
            Err(e) => {
                if err_slot.is_none() {
                    *err_slot = Some(e);
                }
                None
            }
        }
    }

    pub async fn get_yt_music_song_url(
        &self,
        video_id_or_url: &Value,
        options: Option<&Value>,
    ) -> Result<Value, YtMusicError> {
        let Some(video_id) = extract_video_id_opt(video_id_or_url) else {
            return Err(YtMusicError::InvalidVideoId(
                "Invalid YouTube video ID or URL".into(),
            ));
        };
        if matches!(options, Some(Value::Null)) {
            return Err(YtMusicError::TypeError(
                "Cannot read properties of null (reading 'skipCache')".into(),
            ));
        }
        let skip_cache = options
            .and_then(|o| o.get("skipCache"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let force_refresh = options
            .and_then(|o| o.get("forceRefresh"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        if !skip_cache && !force_refresh {
            let now = Instant::now();
            if let Some(val) = self
                .stream_cache
                .read()
                .await
                .get(&video_id)
                .filter(|e| now < e.expires_at)
                .map(|e| e.value.clone())
            {
                return Ok(val);
            }
        }

        let (cell, is_owner) = {
            let mut guard = self.stream_inflight.lock().await;
            if let Some(existing) = guard.get(&video_id) {
                (Arc::clone(existing), false)
            } else {
                let new_cell = Arc::new(OnceCell::new());
                guard.insert(video_id.clone(), Arc::clone(&new_cell));
                (new_cell, true)
            }
        };

        let prefer_youtubei = options
            .and_then(|o| o.get("preferYoutubei"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let force_youtubei = options
            .and_then(|o| o.get("forceYoutubei"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let force_ytdlp = options
            .and_then(|o| o.get("forceYtDlp"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let result = cell
            .get_or_init(|| async {
                let mut primary_err: Option<YtMusicError> = None;
                let resolved = if prefer_youtubei || force_youtubei {
                    let mut r = self
                        .resolve_via_youtubei(&video_id)
                        .await
                        .unwrap_or_else(|e| {
                            primary_err.get_or_insert(e);
                            None
                        });
                    if r.is_none() && !force_youtubei {
                        r = self.try_ytdlp_with_probe(&video_id, &mut primary_err).await;
                    }
                    r
                } else if force_ytdlp {
                    self.try_ytdlp_with_probe(&video_id, &mut primary_err).await
                } else {
                    let mut r = self.try_ytdlp_with_probe(&video_id, &mut primary_err).await;
                    if r.is_none() {
                        r = self
                            .resolve_via_youtubei(&video_id)
                            .await
                            .unwrap_or_else(|e| {
                                primary_err.get_or_insert(e);
                                None
                            });
                    }
                    r
                };
                match resolved {
                    Some(val) => {
                        self.stream_cache.write().await.insert(
                            video_id.clone(),
                            CachedStream {
                                expires_at: Instant::now() + STREAM_CACHE_TTL,
                                value: val.clone(),
                            },
                        );
                        Ok(val)
                    }
                    None => Err(primary_err.unwrap_or_else(|| {
                        YtMusicError::NoPlayableStream(
                            "Không tìm thấy luồng phát khả dụng cho YouTube Music.".into(),
                        )
                    })),
                }
            })
            .await
            .clone();

        if is_owner {
            self.stream_inflight.lock().await.remove(&video_id);
        }
        result
    }
}

static GLOBAL_CLIENT: OnceLock<Result<YtMusicClient, YtMusicError>> = OnceLock::new();

fn global_client() -> Result<&'static YtMusicClient, String> {
    match GLOBAL_CLIENT.get_or_init(YtMusicClient::default_client) {
        Ok(c) => Ok(c),
        Err(e) => Err(e.message()),
    }
}

// ============================================================================
// Pure Extraction, Normalization & Mapping Helpers
// ============================================================================

fn val_at<'a>(mut v: &'a Value, path: &[&str]) -> &'a Value {
    for key in path {
        let Some(next) = v.get(*key) else {
            return &Value::Null;
        };
        v = next;
    }
    v
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    val_at(v, path).as_str().unwrap_or("")
}

fn non_empty(primary: &str, fallback: &str) -> String {
    if !primary.is_empty() {
        primary.to_string()
    } else {
        fallback.to_string()
    }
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
        Value::Number(n) => n.as_f64().map(js::number_to_string).unwrap_or_default(),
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
    }
}

fn js_is_falsy_val(v: &Value) -> bool {
    match v {
        Value::Bool(false) => true,
        Value::String(s) if s.is_empty() => true,
        Value::Number(n) if n.as_f64() == Some(0.0) => true,
        _ => js::as_number(v).is_some_and(|n| n == 0.0 || n.is_nan()),
    }
}

fn normalize_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = true;
    for ch in s.chars() {
        if ch.is_whitespace() || ch == '\u{FEFF}' {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn normalize_text_js(v: &Value) -> String {
    if v.is_null() || js::is_undefined(v) {
        String::new()
    } else {
        normalize_str(&js_to_string(v))
    }
}

fn text_from_node(node: &Value) -> String {
    if node.is_null() || js::is_undefined(node) {
        return String::new();
    }
    if let Some(s) = node.as_str() {
        return normalize_str(s);
    }
    if let Some(n) = js::as_number(node) {
        return js::number_to_string(n);
    }
    if let Some(obj) = node.as_object() {
        for k in ["text", "simpleText", "content", "name"] {
            if let Some(s) = obj.get(k).and_then(|v| v.as_str()) {
                return normalize_str(s);
            }
        }
        if let Some(runs) = obj.get("runs").and_then(|v| v.as_array()) {
            let joined: String = runs
                .iter()
                .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                .collect();
            return normalize_str(&joined);
        }
    }
    String::new()
}

fn js_to_number(v: &Value) -> f64 {
    if v.is_null() {
        return 0.0;
    }
    if js::is_undefined(v) {
        return f64::NAN;
    }
    if let Some(n) = js::as_number(v) {
        return n;
    }
    match v {
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Array(arr) => match arr.len() {
            0 => 0.0,
            1 => js_to_number(&arr[0]),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
        Value::Null => 0.0,
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
    }
}

fn js_is_truthy(v: &Value) -> bool {
    if v.is_null() || js::is_undefined(v) {
        return false;
    }
    if let Some(n) = js::as_number(v) {
        return n != 0.0 && !n.is_nan();
    }
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
        Value::Null | Value::Number(_) => false,
    }
}

fn js_clamp_limit(v: Option<&Value>, default: f64, min: f64, max: f64) -> Option<usize> {
    let raw = match v {
        Some(val) if js_is_truthy(val) => js_to_number(val),
        _ => default,
    };
    if raw.is_nan() {
        None
    } else {
        Some(raw.min(max).max(min).trunc() as usize)
    }
}

fn js_clamp_offset(v: Option<&Value>) -> usize {
    let raw = match v {
        Some(val) if js_is_truthy(val) => js_to_number(val),
        _ => 0.0,
    };
    if raw.is_nan() || raw <= 0.0 {
        0
    } else if raw.is_infinite() {
        usize::MAX
    } else {
        raw.trunc() as usize
    }
}

fn clamp_num_limit(limit: Option<f64>, default: f64, min: f64, max: f64) -> usize {
    let raw = match limit {
        Some(n) if n != 0.0 && !n.is_nan() => n,
        _ => default,
    };
    raw.min(max).max(min).trunc() as usize
}

fn is_allowed_yt_url(raw: &str) -> Option<(Url, String)> {
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    ALLOWED_YT_HOSTS
        .contains(&host.as_str())
        .then_some((parsed, host))
}

pub(crate) fn extract_video_id_opt(id_or_url: &Value) -> Option<String> {
    let raw = id_or_url.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let re = re_get(&VIDEO_ID_RE, r"\A[A-Za-z0-9_-]{11}\z").ok()?;
    if re.is_match(raw) {
        return Some(raw.to_string());
    }
    let (parsed, host) = is_allowed_yt_url(raw)?;
    let candidate = if host == "youtu.be" {
        parsed
            .path()
            .trim_start_matches('/')
            .split('/')
            .next()
            .unwrap_or("")
            .to_string()
    } else if let Some((_, v)) = parsed
        .query_pairs()
        .find(|(k, v)| k == "v" && !v.is_empty())
    {
        v.into_owned()
    } else {
        let parts: Vec<&str> = parsed
            .path()
            .trim_start_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 2 && matches!(parts[0], "embed" | "shorts" | "live" | "v" | "watch") {
            parts[1].to_string()
        } else {
            String::new()
        }
    };
    let clean = candidate.trim();
    re.is_match(clean).then(|| clean.to_string())
}

pub(crate) fn extract_playlist_id_opt(id_or_url: &Value) -> Option<String> {
    extract_list_or_browse_id(id_or_url, false)
}

pub(crate) fn extract_album_id_opt(id_or_url: &Value) -> Option<String> {
    extract_list_or_browse_id(id_or_url, true)
}

fn extract_list_or_browse_id(id_or_url: &Value, allow_browse: bool) -> Option<String> {
    let raw = id_or_url.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let re = re_get(&PLAYLIST_ID_RE, r"\A[A-Za-z0-9_-]{8,128}\z").ok()?;
    if re.is_match(raw) {
        return Some(raw.to_string());
    }
    let (parsed, _) = is_allowed_yt_url(raw)?;
    if let Some((_, list_val)) = parsed.query_pairs().find(|(k, _)| k == "list") {
        let clean = list_val.trim();
        if re.is_match(clean) {
            return Some(clean.to_string());
        }
    }
    let parts: Vec<&str> = parsed
        .path()
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 2
        && (parts[0] == "playlist" || (allow_browse && parts[0] == "browse"))
        && re.is_match(parts[1])
    {
        return Some(parts[1].to_string());
    }
    None
}

fn pick_best_thumbnail(raw: &Value) -> String {
    if raw.is_null() || js::is_undefined(raw) {
        return String::new();
    }
    let candidates = if let Some(arr) = raw.as_array() {
        Some(arr)
    } else if let Some(arr) = raw.get("contents").and_then(|v| v.as_array()) {
        Some(arr)
    } else if let Some(arr) = raw.get("thumbnails").and_then(|v| v.as_array()) {
        Some(arr)
    } else if let Some(inner) = raw
        .get("thumbnail")
        .filter(|v| !v.is_null() && !js::is_undefined(v))
    {
        return pick_best_thumbnail(inner);
    } else if let Some(arr) = val_at(raw, &["content_image", "image"]).as_array() {
        Some(arr)
    } else if !val_at(raw, &["musicThumbnailRenderer", "thumbnail"]).is_null() {
        return pick_best_thumbnail(val_at(raw, &["musicThumbnailRenderer", "thumbnail"]));
    } else if !val_at(raw, &["croppedSquareThumbnailRenderer", "thumbnail"]).is_null() {
        return pick_best_thumbnail(val_at(
            raw,
            &["croppedSquareThumbnailRenderer", "thumbnail"],
        ));
    } else if !val_at(raw, &["thumbnailRenderer"]).is_null() {
        return pick_best_thumbnail(val_at(raw, &["thumbnailRenderer"]));
    } else if let Some(arr) = raw.get("sources").and_then(|v| v.as_array()) {
        Some(arr)
    } else {
        val_at(
            raw,
            &["contentImage", "thumbnailViewModel", "image", "sources"],
        )
        .as_array()
    };

    let Some(list) = candidates else {
        return String::new();
    };
    let mut best_url = String::new();
    let mut best_area = -1.0f64;
    for item in list {
        let url = str_at(item, &["url"]);
        if url.is_empty() {
            continue;
        }
        let w = item.get("width").map(js_to_number).unwrap_or(0.0);
        let h = item.get("height").map(js_to_number).unwrap_or(0.0);
        let area = if w > 0.0 && h > 0.0 {
            w * h
        } else if w != 0.0 && !w.is_nan() {
            w
        } else if h != 0.0 && !h.is_nan() {
            h
        } else {
            0.0
        };
        if area > best_area || best_url.is_empty() {
            best_area = area;
            best_url = url.to_string();
        }
    }
    best_url
}

fn parse_duration_to_ms(duration: &Value) -> i64 {
    if duration.is_null() || js::is_undefined(duration) {
        return 0;
    }
    if let Some(n) = js::as_number(duration) {
        return if n.is_finite() && n > 0.0 {
            js::math_round(n * 1000.0) as i64
        } else {
            0
        };
    }
    if let Some(obj) = duration.as_object() {
        if let Some(secs) = obj
            .get("seconds")
            .and_then(js::as_number)
            .filter(|n| n.is_finite())
        {
            return (js::math_round(secs * 1000.0) as i64).max(0);
        }
        if let Some(ms) = obj
            .get("ms")
            .and_then(js::as_number)
            .filter(|n| n.is_finite())
        {
            return (js::math_round(ms) as i64).max(0);
        }
        if let Some(text) = obj.get("text").filter(|v| v.is_string()) {
            return parse_duration_to_ms(text);
        }
        return 0;
    }
    if let Some(s) = duration.as_str() {
        let clean = s.trim();
        if !re_get(&DURATION_RE, r"\A[0-9]{1,2}(:[0-9]{2}){1,2}\z")
            .is_ok_and(|re| re.is_match(clean))
        {
            return 0;
        }
        let secs = clean
            .split(':')
            .filter_map(|p| p.parse::<i64>().ok())
            .fold(0i64, |acc, p| acc.saturating_mul(60).saturating_add(p));
        return secs.saturating_mul(1000);
    }
    0
}

fn is_metadata_noise_run(text: &str) -> bool {
    let t = normalize_str(text);
    if t.is_empty() {
        return true;
    }
    if re_get(&NOISE_PUNCT_RE, r"\A[•·|,\-/]+\z").is_ok_and(|re| re.is_match(&t))
        || re_get(&DURATION_RE, r"\A[0-9]{1,2}(:[0-9]{2}){1,2}\z").is_ok_and(|re| re.is_match(&t))
        || re_get(&NOISE_YEAR_RE, r"\A[0-9]{4}\z").is_ok_and(|re| re.is_match(&t))
    {
        return true;
    }
    let lower = t.to_lowercase();
    re_get(&NOISE_TYPE_RE, r"\A(?:song|video|album|playlist|podcast|episode|single|ep|bài hát|tập|danh sách phát)\z").is_ok_and(|re| re.is_match(&lower))
        || re_get(&NOISE_META_RE, r"(?-u)(?:\blượt xem\b|\bviews?\b|\blượt phát\b|\bplays?\b|\bsubscribers?\b|\bngười đăng ký\b|\btrước\b|\bago\b)").is_ok_and(|re| re.is_match(&lower))
}

fn unwrap_renderer(raw: &Value) -> &Value {
    for key in [
        "musicResponsiveListItemRenderer",
        "musicTwoRowItemRenderer",
        "playlistPanelVideoRenderer",
        "compactVideoRenderer",
        "playlistVideoRenderer",
        "musicMultiRowListItemRenderer",
        "lockupViewModel",
    ] {
        if let Some(inner) = raw.get(key) {
            return inner;
        }
    }
    raw
}

fn is_message_node(raw: &Value) -> bool {
    let r = unwrap_renderer(raw);
    matches!(str_at(r, &["type"]), "Message" | "MusicNavigationButton")
        || raw.get("messageRenderer").is_some()
        || raw.get("musicNavigationButtonRenderer").is_some()
        || raw.get("continuationItemRenderer").is_some()
}

fn run_endpoint_browse_info(run: &Value) -> (&str, &str) {
    let payload = val_at(run, &["endpoint", "payload"]);
    let p = if payload.is_null() {
        val_at(run, &["navigationEndpoint"])
    } else {
        payload
    };
    let browse = p.get("browseEndpoint").unwrap_or(p);
    let page_type = str_at(
        browse,
        &[
            "browseEndpointContextSupportedConfigs",
            "browseEndpointContextMusicConfig",
            "pageType",
        ],
    );
    let browse_id = str_at(browse, &["browseId"]);
    (page_type, browse_id)
}

fn push_artist_entry(artists: &mut Vec<Value>, seen: &mut HashSet<String>, name: &str, id: &str) {
    let clean = normalize_str(name);
    if clean.is_empty() || is_metadata_noise_run(&clean) || !seen.insert(clean.to_lowercase()) {
        return;
    }
    let mut obj = IndexMap::new();
    obj.insert("id".into(), Value::String(normalize_str(id)));
    obj.insert("name".into(), Value::String(clean));
    artists.push(indexmap_to_value(obj));
}

fn extract_artists_and_album(raw: &Value) -> (Vec<Value>, String, String) {
    let mut artists: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut album = String::new();
    let mut album_id = String::new();

    for field in ["artists", "authors"] {
        if artists.is_empty()
            && let Some(arr) = raw.get(field).and_then(|v| v.as_array())
        {
            for a in arr {
                if a.is_null() || js::is_undefined(a) {
                    continue;
                }
                let name = non_empty(&normalize_str(str_at(a, &["name"])), &text_from_node(a));
                let id = non_empty(
                    str_at(a, &["channel_id"]),
                    non_empty(
                        str_at(a, &["id"]),
                        str_at(a, &["endpoint", "payload", "browseId"]),
                    )
                    .as_str(),
                );
                push_artist_entry(&mut artists, &mut seen, &name, &id);
            }
        }
    }
    if artists.is_empty()
        && let Some(author) = raw
            .get("author")
            .filter(|v| !v.is_null() && !js::is_undefined(v))
    {
        if let Some(s) = author.as_str() {
            push_artist_entry(&mut artists, &mut seen, s, "");
        } else {
            let name = non_empty(
                &normalize_str(str_at(author, &["name"])),
                &text_from_node(author),
            );
            let id = non_empty(
                str_at(author, &["channel_id"]),
                non_empty(
                    str_at(author, &["id"]),
                    str_at(author, &["endpoint", "payload", "browseId"]),
                )
                .as_str(),
            );
            push_artist_entry(&mut artists, &mut seen, &name, &id);
        }
    }

    if let Some(alb) = raw
        .get("album")
        .filter(|v| !v.is_null() && !js::is_undefined(v))
    {
        if let Some(s) = alb.as_str() {
            album = normalize_str(s);
        } else {
            album = non_empty(&normalize_str(str_at(alb, &["name"])), &text_from_node(alb));
            album_id = normalize_str(&non_empty(
                str_at(alb, &["id"]),
                str_at(alb, &["endpoint", "payload", "browseId"]),
            ));
        }
    }

    // Raw InnerTube `musicResponsiveListItemRenderer`: extract UC* artists & MPR* album like youtubei.js
    if artists.is_empty()
        && let Some(cols) = raw.get("flexColumns").and_then(|v| v.as_array())
    {
        if let Some(runs) = val_at(
            cols.get(1).unwrap_or(&Value::Null),
            &[YT_FLEX_COL_RENDERER, "text", "runs"],
        )
        .as_array()
        {
            for run in runs {
                let (pt, bid) = run_endpoint_browse_info(run);
                if bid.starts_with("UC")
                    && (pt.is_empty()
                        || pt == "MUSIC_PAGE_TYPE_ARTIST"
                        || pt == "MUSIC_PAGE_TYPE_USER_CHANNEL")
                {
                    push_artist_entry(&mut artists, &mut seen, str_at(run, &["text"]), bid);
                }
            }
        }
        for col in cols.iter().skip(1).take(2) {
            if let Some(runs) = val_at(col, &[YT_FLEX_COL_RENDERER, "text", "runs"]).as_array() {
                for run in runs {
                    let (_, bid) = run_endpoint_browse_info(run);
                    if bid.starts_with("MPR") {
                        if album.is_empty() {
                            album = normalize_str(str_at(run, &["text"]));
                        }
                        if album_id.is_empty() {
                            album_id = normalize_str(bid);
                        }
                    }
                }
            }
        }
    }

    let mut candidate_runs: Vec<Value> = Vec::new();
    for key in ["flex_columns", "flexColumns"] {
        if let Some(cols) = raw.get(key).and_then(|v| v.as_array()) {
            for col in cols.iter().skip(1) {
                let txt = col
                    .get("title")
                    .filter(|v| !v.is_null())
                    .unwrap_or_else(|| val_at(col, &[YT_FLEX_COL_RENDERER, "text"]));
                if let Some(runs) = txt.get("runs").and_then(|r| r.as_array()) {
                    candidate_runs.extend(runs.iter().cloned());
                }
            }
        }
    }
    for key in ["subtitle", "shortBylineText", "longBylineText"] {
        if let Some(runs) = val_at(raw, &[key, "runs"]).as_array() {
            candidate_runs.extend(runs.iter().cloned());
        }
    }
    let meta_rows = val_at(raw, &["metadata", "metadata", "metadata_rows"])
        .as_array()
        .or_else(|| {
            val_at(
                raw,
                &[
                    "metadata",
                    "lockupMetadataViewModel",
                    "metadata",
                    "contentMetadataViewModel",
                    "metadataRows",
                ],
            )
            .as_array()
        });
    if let Some(rows) = meta_rows {
        for row in rows {
            if let Some(parts) = row
                .get("metadata_parts")
                .or_else(|| row.get("metadataParts"))
                .and_then(|v| v.as_array())
            {
                for part in parts {
                    if let Some(runs) = val_at(part, &["text", "runs"]).as_array() {
                        candidate_runs.extend(runs.iter().cloned());
                    } else {
                        let s = non_empty(
                            str_at(part, &["text", "text"]),
                            str_at(part, &["text", "content"]),
                        );
                        if !s.is_empty() {
                            candidate_runs.push(serde_json::json!({ "text": s }));
                        }
                    }
                }
            }
        }
    }

    for run in &candidate_runs {
        let run_text = str_at(run, &["text"]);
        if run_text.is_empty() {
            continue;
        }
        let (page_type, browse_id) = run_endpoint_browse_info(run);
        if page_type == "MUSIC_PAGE_TYPE_ALBUM" {
            if album.is_empty() {
                album = normalize_str(run_text);
            }
            if album_id.is_empty() {
                album_id = normalize_str(browse_id);
            }
            continue;
        }
        if artists.is_empty()
            && !is_metadata_noise_run(run_text)
            && (page_type == "MUSIC_PAGE_TYPE_ARTIST"
                || page_type == "MUSIC_PAGE_TYPE_USER_CHANNEL"
                || page_type.is_empty())
        {
            push_artist_entry(&mut artists, &mut seen, run_text, browse_id);
        }
    }

    if artists.is_empty() {
        let sub_text = [
            text_from_node(val_at(raw, &["subtitle"])),
            text_from_node(
                val_at(raw, &["flex_columns"])
                    .get(1)
                    .and_then(|c| c.get("title"))
                    .unwrap_or(&Value::Null),
            ),
            text_from_node(
                val_at(raw, &["flexColumns"])
                    .get(1)
                    .map(|c| val_at(c, &[YT_FLEX_COL_RENDERER, "text"]))
                    .unwrap_or(&Value::Null),
            ),
            text_from_node(val_at(raw, &["shortBylineText"])),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();
        for seg in sub_text
            .split(['•', '·'])
            .map(normalize_str)
            .filter(|s| !s.is_empty())
        {
            if !is_metadata_noise_run(&seg) {
                push_artist_entry(&mut artists, &mut seen, &seg, "");
                break;
            }
        }
    }

    (artists, album, album_id)
}

pub(crate) fn map_yt_music_track_value(raw_input: &Value) -> Option<Value> {
    if !raw_input.is_object() || is_message_node(raw_input) {
        return None;
    }
    let raw = unwrap_renderer(raw_input);
    if matches!(str_at(raw, &["item_type"]), "playlist" | "album" | "artist") {
        return None;
    }
    let page_type = str_at(
        raw,
        &[
            "navigationEndpoint",
            "browseEndpoint",
            "browseEndpointContextSupportedConfigs",
            "browseEndpointContextMusicConfig",
            "pageType",
        ],
    );
    if page_type == YT_PAGE_PODCAST_SHOW
        || matches!(
            page_type,
            "MUSIC_PAGE_TYPE_PLAYLIST"
                | "MUSIC_PAGE_TYPE_ALBUM"
                | "MUSIC_PAGE_TYPE_ARTIST"
                | "MUSIC_PAGE_TYPE_USER_CHANNEL"
        )
    {
        return None;
    }

    let id_candidates = [
        val_at(raw, &["video_id"]),
        val_at(raw, &["videoId"]),
        val_at(raw, &["id"]),
        val_at(raw, &["content_id"]),
        val_at(raw, &["contentId"]),
        val_at(raw, &["playlistItemData", "videoId"]),
        val_at(raw, &["endpoint", "payload", "videoId"]),
        val_at(raw, &["navigationEndpoint", YT_WATCH_ENDPOINT, "videoId"]),
        val_at(raw, &["navigation_endpoint", "payload", "videoId"]),
        val_at(raw, &["title", "endpoint", "payload", "videoId"]),
        val_at(
            raw.get("flex_columns")
                .and_then(|f| f.get(0))
                .unwrap_or(&Value::Null),
            &["title", "endpoint", "payload", "videoId"],
        ),
        val_at(
            val_at(
                raw.get("flexColumns")
                    .and_then(|f| f.get(0))
                    .unwrap_or(&Value::Null),
                &[YT_FLEX_COL_RENDERER, "text", "runs"],
            )
            .get(0)
            .unwrap_or(&Value::Null),
            &["navigationEndpoint", YT_WATCH_ENDPOINT, "videoId"],
        ),
        val_at(
            raw,
            &["overlay", "content", "endpoint", "payload", "videoId"],
        ),
        val_at(
            raw,
            &[
                "overlay",
                "musicItemThumbnailOverlayRenderer",
                "content",
                "musicPlayButtonRenderer",
                "playNavigationEndpoint",
                YT_WATCH_ENDPOINT,
                "videoId",
            ],
        ),
    ];
    let video_id = id_candidates.into_iter().find_map(extract_video_id_opt)?;

    let name = [
        text_from_node(val_at(raw, &["title"])),
        text_from_node(val_at(raw, &["name"])),
        text_from_node(val_at(raw, &["metadata", "title"])),
        text_from_node(val_at(
            raw,
            &["metadata", "lockupMetadataViewModel", "title"],
        )),
        text_from_node(val_at(
            raw.get("flex_columns")
                .and_then(|f| f.get(0))
                .unwrap_or(&Value::Null),
            &["title"],
        )),
        text_from_node(val_at(
            raw.get("flexColumns")
                .and_then(|f| f.get(0))
                .unwrap_or(&Value::Null),
            &[YT_FLEX_COL_RENDERER, "text"],
        )),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_else(|| "Untitled Track".to_string());

    let (artists, album, album_id) = extract_artists_and_album(raw);
    let artist_joined = artists
        .iter()
        .filter_map(|a| a.get("name").and_then(|v| v.as_str()))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let artist = if artist_joined.is_empty() {
        "Unknown Artist".to_string()
    } else {
        artist_joined
    };

    let best_thumb = [
        pick_best_thumbnail(val_at(raw, &["thumbnail"])),
        pick_best_thumbnail(val_at(raw, &["thumbnails"])),
        pick_best_thumbnail(val_at(raw, &["thumbnailRenderer"])),
        pick_best_thumbnail(val_at(raw, &["content_image", "image"])),
        pick_best_thumbnail(val_at(raw, &["contentImage"])),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"));

    let mut duration_ms = [
        parse_duration_to_ms(val_at(raw, &["duration"])),
        parse_duration_to_ms(val_at(raw, &["duration_seconds"])),
        parse_duration_to_ms(val_at(raw, &["length_seconds"])),
        val_at(raw, &["lengthSeconds"])
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .map(|n| js::math_round(n * 1000.0) as i64)
            .unwrap_or_else(|| parse_duration_to_ms(val_at(raw, &["lengthSeconds"]))),
        parse_duration_to_ms(val_at(raw, &["length_text"])),
        parse_duration_to_ms(val_at(raw, &["lengthText"])),
    ]
    .into_iter()
    .find(|&d| d > 0)
    .unwrap_or(0);

    if duration_ms == 0 {
        for key in ["flex_columns", "flexColumns"] {
            if let Some(cols) = raw.get(key).and_then(|v| v.as_array()) {
                'outer: for col in cols {
                    let txt = col
                        .get("title")
                        .filter(|v| !v.is_null())
                        .unwrap_or_else(|| val_at(col, &[YT_FLEX_COL_RENDERER, "text"]));
                    if let Some(runs) = txt.get("runs").and_then(|r| r.as_array()) {
                        for run in runs {
                            let p = parse_duration_to_ms(val_at(run, &["text"]));
                            if p > 0 {
                                duration_ms = p;
                                break 'outer;
                            }
                        }
                    }
                }
            }
            if duration_ms > 0 {
                break;
            }
        }
    }
    if duration_ms == 0 {
        for key in ["fixed_columns", "fixedColumns"] {
            if let Some(cols) = raw.get(key).and_then(|v| v.as_array()) {
                for col in cols {
                    let txt = col
                        .get("title")
                        .filter(|v| !v.is_null())
                        .unwrap_or_else(|| {
                            val_at(col, &["musicResponsiveListItemFixedColumnRenderer", "text"])
                        });
                    let p = parse_duration_to_ms(&Value::String(text_from_node(txt)));
                    if p > 0 {
                        duration_ms = p;
                        break;
                    }
                }
            }
            if duration_ms > 0 {
                break;
            }
        }
    }

    let mut track = IndexMap::new();
    track.insert("id".into(), Value::String(video_id.clone()));
    track.insert("provider".into(), Value::String("ytmusic".into()));
    track.insert("source".into(), Value::String("ytmusic".into()));
    track.insert("providerSongId".into(), Value::String(video_id.clone()));
    track.insert("name".into(), Value::String(name.clone()));
    track.insert("title".into(), Value::String(name));
    track.insert("artist".into(), Value::String(artist));
    track.insert("artists".into(), Value::Array(artists));
    track.insert("album".into(), Value::String(album));
    track.insert("albumId".into(), Value::String(album_id));
    track.insert("cover".into(), Value::String(best_thumb.clone()));
    track.insert("picUrl".into(), Value::String(best_thumb));
    track.insert(
        "duration".into(),
        Value::Number(serde_json::Number::from(duration_ms)),
    );
    track.insert(
        "dt".into(),
        Value::Number(serde_json::Number::from(duration_ms)),
    );
    track.insert("playable".into(), Value::Bool(true));
    track.insert(
        "url".into(),
        Value::String(format!("https://music.youtube.com/watch?v={video_id}")),
    );
    Some(indexmap_to_value(track))
}

fn map_yt_music_playlist_summary(raw_input: &Value) -> Option<Value> {
    if !raw_input.is_object() || is_message_node(raw_input) {
        return None;
    }
    let raw = unwrap_renderer(raw_input);
    let browse_candidates = [
        val_at(raw, &["id"]),
        val_at(raw, &["content_id"]),
        val_at(raw, &["contentId"]),
        val_at(raw, &["endpoint", "payload", "browseId"]),
        val_at(raw, &["navigationEndpoint", "browseEndpoint", "browseId"]),
        val_at(raw, &["navigation_endpoint", "payload", "browseId"]),
    ];
    let playlist_id = browse_candidates
        .into_iter()
        .find_map(extract_playlist_id_opt)?;

    let page_type = non_empty(
        str_at(
            raw,
            &[
                "endpoint",
                "payload",
                "browseEndpointContextSupportedConfigs",
                "browseEndpointContextMusicConfig",
                "pageType",
            ],
        ),
        str_at(
            raw,
            &[
                "navigationEndpoint",
                "browseEndpoint",
                "browseEndpointContextSupportedConfigs",
                "browseEndpointContextMusicConfig",
                "pageType",
            ],
        ),
    );
    let looks_like_playlist = str_at(raw, &["item_type"]) == "playlist"
        || page_type == "MUSIC_PAGE_TYPE_PLAYLIST"
        || str_at(raw, &["contentType"]) == "LOCKUP_CONTENT_TYPE_PLAYLIST"
        || re_get(&PLAYLIST_PREFIX_RE, r"\A(?:VL|PL|RD|OLAK|UU|LL)")
            .is_ok_and(|re| re.is_match(&playlist_id));
    if !looks_like_playlist {
        return None;
    }

    let name = [
        text_from_node(val_at(raw, &["title"])),
        text_from_node(val_at(raw, &["name"])),
        text_from_node(val_at(raw, &["metadata", "title"])),
        text_from_node(val_at(
            raw,
            &["metadata", "lockupMetadataViewModel", "title"],
        )),
        text_from_node(val_at(
            raw.get("flex_columns")
                .and_then(|f| f.get(0))
                .unwrap_or(&Value::Null),
            &["title"],
        )),
        text_from_node(val_at(
            raw.get("flexColumns")
                .and_then(|f| f.get(0))
                .unwrap_or(&Value::Null),
            &[YT_FLEX_COL_RENDERER, "text"],
        )),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_else(|| "YouTube Music Playlist".to_string());

    let cover = [
        pick_best_thumbnail(val_at(raw, &["thumbnail"])),
        pick_best_thumbnail(val_at(raw, &["thumbnails"])),
        pick_best_thumbnail(val_at(raw, &["thumbnailRenderer"])),
        pick_best_thumbnail(val_at(raw, &["content_image", "image"])),
        pick_best_thumbnail(val_at(raw, &["contentImage"])),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();

    let raw_author = non_empty(
        str_at(raw, &["author", "name"]),
        &text_from_node(val_at(raw, &["author"])),
    );
    let raw_authors_0 = raw
        .get("authors")
        .and_then(|a| a.get(0))
        .map(|a| non_empty(str_at(a, &["name"]), &text_from_node(a)))
        .unwrap_or_default();
    let uc_author = raw
        .get("flexColumns")
        .and_then(|f| f.get(1))
        .and_then(|c| val_at(c, &[YT_FLEX_COL_RENDERER, "text", "runs"]).as_array())
        .and_then(|runs| {
            runs.iter()
                .find(|r| run_endpoint_browse_info(r).1.starts_with("UC"))
        })
        .map(|r| str_at(r, &["text"]).to_string())
        .unwrap_or_default();
    let creator = [
        raw_author,
        raw_authors_0,
        uc_author,
        text_from_node(val_at(raw, &["subtitle"])),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();

    let count_source = [
        text_from_node(val_at(raw, &["song_count"])),
        text_from_node(val_at(raw, &["item_count"])),
        text_from_node(val_at(raw, &["subtitle"])),
        text_from_node(val_at(
            raw.get("flexColumns")
                .and_then(|f| f.get(1))
                .unwrap_or(&Value::Null),
            &[YT_FLEX_COL_RENDERER, "text"],
        )),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    let track_count = parse_track_count(&count_source);

    let mut out = IndexMap::new();
    out.insert("id".into(), Value::String(playlist_id.clone()));
    out.insert("provider".into(), Value::String("ytmusic".into()));
    out.insert("source".into(), Value::String("ytmusic".into()));
    out.insert("name".into(), Value::String(name.clone()));
    out.insert("title".into(), Value::String(name));
    out.insert("cover".into(), Value::String(cover.clone()));
    out.insert("picUrl".into(), Value::String(cover));
    out.insert("creator".into(), Value::String(creator));
    out.insert(
        "trackCount".into(),
        Value::Number(serde_json::Number::from(track_count)),
    );
    out.insert(
        "url".into(),
        Value::String(format!(
            "https://music.youtube.com/playlist?list={}",
            playlist_id.strip_prefix("VL").unwrap_or(&playlist_id)
        )),
    );
    Some(indexmap_to_value(out))
}

fn parse_track_count(text: &str) -> usize {
    let Ok(re) = re_get(
        &TRACK_COUNT_RE,
        r"(?i-u)([0-9][0-9.,]*)\s*(?:bản nhạc|bài hát|tracks?|songs?|videos?)",
    ) else {
        return 0;
    };
    re.captures(&text.to_lowercase())
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().replace(['.', ','], "").parse::<usize>().ok())
        .unwrap_or(0)
}

fn dedupe_by_id(items: Vec<Value>) -> Vec<Value> {
    let mut out = Vec::with_capacity(items.len());
    let mut seen = HashSet::new();
    for item in items {
        let id = str_at(&item, &["id"]);
        if !id.is_empty() && seen.insert(id.to_string()) {
            out.push(item);
        }
    }
    out
}

fn slice_vec(items: &[Value], offset: usize, limit: usize) -> Vec<Value> {
    if offset >= items.len() || limit == 0 {
        Vec::new()
    } else {
        items[offset..offset.saturating_add(limit).min(items.len())].to_vec()
    }
}

fn indexmap_to_value(map: IndexMap<String, Value>) -> Value {
    let mut obj = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k, v);
    }
    Value::Object(obj)
}

fn build_search_result(songs: Vec<Value>, playlists: Vec<Value>, has_more: bool) -> Value {
    let mut out = IndexMap::new();
    out.insert("songs".into(), Value::Array(songs));
    out.insert("playlists".into(), Value::Array(playlists));
    out.insert("hasMore".into(), Value::Bool(has_more));
    indexmap_to_value(out)
}

fn build_items_result(items: Vec<Value>) -> Value {
    let mut out = IndexMap::new();
    out.insert("items".into(), Value::Array(items));
    indexmap_to_value(out)
}

fn build_stream_result(
    url: &str,
    mime_type: &str,
    bitrate: u64,
    duration: i64,
    engine: &str,
) -> Value {
    let mut out = IndexMap::new();
    out.insert("url".into(), Value::String(url.into()));
    out.insert("protocol".into(), Value::String("http".into()));
    out.insert("mimeType".into(), Value::String(mime_type.into()));
    out.insert("quality".into(), Value::String("exhigh".into()));
    out.insert(
        "bitrate".into(),
        Value::Number(serde_json::Number::from(bitrate)),
    );
    out.insert(
        "duration".into(),
        Value::Number(serde_json::Number::from(duration)),
    );
    out.insert("source".into(), Value::String("ytmusic".into()));
    out.insert("engine".into(), Value::String(engine.into()));
    indexmap_to_value(out)
}

// ============================================================================
// InnerTube Raw JSON Extractors
// ============================================================================

fn search_filter_params(search_type: &str) -> Option<&'static str> {
    match search_type {
        "song" => Some("EgWKAQIIAQ%3D%3D"),
        "video" => Some("EgWKAQIQAQ%3D%3D"),
        "album" => Some("EgWKAQIYAQ%3D%3D"),
        "artist" => Some("EgWKAQIgAQ%3D%3D"),
        "playlist" => Some("EgWKAQIoAQ%3D%3D"),
        "podcast" => Some("EgOKAQA%3D"),
        _ => None,
    }
}

fn extract_continuation_token(obj: &Value) -> Option<String> {
    obj.get("continuations")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .map(|first| str_at(first, &["nextContinuationData", "continuation"]))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            obj.get("contents")
                .and_then(|c| c.as_array())
                .and_then(|arr| {
                    arr.iter().find_map(|i| {
                        let t = str_at(
                            i,
                            &[
                                "continuationItemRenderer",
                                "continuationEndpoint",
                                "continuationCommand",
                                "token",
                            ],
                        );
                        (!t.is_empty()).then(|| t.to_string())
                    })
                })
        })
}

fn collect_search_section(sec: &Value, nodes: &mut Vec<Value>, next_cont: &mut Option<String>) {
    if let Some(shelf) = sec.get("musicShelfRenderer") {
        if let Some(arr) = shelf.get("contents").and_then(|c| c.as_array()) {
            nodes.extend(arr.iter().cloned());
        }
        if next_cont.is_none() {
            *next_cont = extract_continuation_token(shelf);
        }
    } else if let Some(card) = sec.get("musicCardShelfRenderer") {
        if let Some(on_tap) = card.get("onTap") {
            let mut node = serde_json::Map::new();
            for k in ["title", "subtitle", "thumbnail"] {
                if let Some(v) = card.get(k) {
                    node.insert(k.into(), v.clone());
                }
            }
            node.insert("navigationEndpoint".into(), on_tap.clone());
            nodes.push(Value::Object(node));
        }
        if let Some(arr) = card.get("contents").and_then(|c| c.as_array()) {
            nodes.extend(arr.iter().cloned());
        }
    } else if let Some(arr) = val_at(sec, &["itemSectionRenderer", "contents"]).as_array() {
        for item in arr {
            if item.get("musicShelfRenderer").is_some() || item.get("itemSectionRenderer").is_some()
            {
                collect_search_section(item, nodes, next_cont);
            } else {
                nodes.push(item.clone());
            }
        }
    }
}

fn extract_search_nodes_and_cont(json: &Value) -> (Vec<Value>, Option<String>) {
    let mut nodes = Vec::new();
    let mut next_cont = None;

    let cont_shelf = val_at(json, &["continuationContents", "musicShelfContinuation"]);
    if !cont_shelf.is_null() {
        if let Some(arr) = cont_shelf.get("contents").and_then(|c| c.as_array()) {
            nodes.extend(arr.iter().cloned());
        }
        next_cont = extract_continuation_token(cont_shelf);
        return (nodes, next_cont);
    }

    let Some(tabs) = val_at(json, &["contents", "tabbedSearchResultsRenderer", "tabs"]).as_array()
    else {
        return (nodes, next_cont);
    };
    let selected = tabs
        .iter()
        .find(|t| val_at(t, &["tabRenderer", "selected"]).as_bool() == Some(true))
        .or_else(|| tabs.first());
    if let Some(secs) = selected.and_then(|t| {
        val_at(
            t,
            &["tabRenderer", "content", "sectionListRenderer", "contents"],
        )
        .as_array()
    }) {
        for sec in secs {
            collect_search_section(sec, &mut nodes, &mut next_cont);
        }
    }
    (nodes, next_cont)
}

fn extract_browse_sections(json: &Value) -> Vec<(String, Vec<Value>)> {
    let mut out = Vec::new();
    let Some(tabs) = val_at(
        json,
        &["contents", "singleColumnBrowseResultsRenderer", "tabs"],
    )
    .as_array() else {
        return out;
    };
    let selected = tabs
        .iter()
        .find(|t| val_at(t, &["tabRenderer", "selected"]).as_bool() == Some(true))
        .or_else(|| tabs.first());
    let Some(secs) = selected.and_then(|t| {
        val_at(
            t,
            &["tabRenderer", "content", "sectionListRenderer", "contents"],
        )
        .as_array()
    }) else {
        return out;
    };
    for sec in secs {
        let shelf = sec
            .get("musicCarouselShelfRenderer")
            .or_else(|| sec.get("musicShelfRenderer"))
            .or_else(|| sec.get("gridRenderer"));
        if let Some(s) = shelf {
            let title = text_from_node(
                val_at(
                    s,
                    &["header", "musicCarouselShelfBasicHeaderRenderer", "title"],
                )
                .is_null()
                .then(|| val_at(s, &["header", "gridHeaderRenderer", "title"]))
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| {
                    val_at(
                        s,
                        &["header", "musicCarouselShelfBasicHeaderRenderer", "title"],
                    )
                }),
            );
            let final_title = if title.is_empty() {
                text_from_node(val_at(s, &["title"]))
            } else {
                title
            };
            let items = s
                .get("contents")
                .or_else(|| s.get("items"))
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            out.push((final_title, items));
        }
    }
    out
}

fn extract_lyrics_browse_id(next_json: &Value) -> Option<String> {
    let tabs = val_at(
        next_json,
        &[
            "contents",
            "singleColumnMusicWatchNextResultsRenderer",
            "tabbedRenderer",
            "watchNextTabbedResultsRenderer",
            "tabs",
        ],
    )
    .as_array()?;
    for tab in tabs {
        let browse = val_at(tab, &["tabRenderer", "endpoint", "browseEndpoint"]);
        if str_at(
            browse,
            &[
                "browseEndpointContextSupportedConfigs",
                "browseEndpointContextMusicConfig",
                "pageType",
            ],
        ) == "MUSIC_PAGE_TYPE_TRACK_LYRICS"
        {
            let id = str_at(browse, &["browseId"]);
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn extract_lyrics_text(lyrics_json: &Value) -> String {
    let Some(arr) = val_at(
        lyrics_json,
        &["contents", "sectionListRenderer", "contents"],
    )
    .as_array() else {
        return String::new();
    };
    for sec in arr {
        let desc = val_at(sec, &["musicDescriptionShelfRenderer", "description"]);
        if let Some(runs) = desc.get("runs").and_then(|r| r.as_array()) {
            return runs
                .iter()
                .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                .collect();
        }
        if let Some(s) = desc.get("simpleText").and_then(|v| v.as_str()) {
            return s.to_string();
        }
    }
    String::new()
}

struct ParsedPlaylist {
    name: String,
    cover: String,
    creator: String,
    track_count: usize,
    items: Vec<Value>,
}

fn find_header_renderer(json: &Value) -> Option<&Value> {
    let direct = json.get("header").and_then(|h| {
        h.get("musicResponsiveHeaderRenderer")
            .or_else(|| h.get("musicDetailHeaderRenderer"))
    });
    if direct.is_some() {
        return direct;
    }
    let first = val_at(
        json,
        &["contents", "twoColumnBrowseResultsRenderer", "tabs"],
    )
    .get(0)
    .and_then(|t| {
        val_at(
            t,
            &["tabRenderer", "content", "sectionListRenderer", "contents"],
        )
        .get(0)
    })?;
    first
        .get("musicResponsiveHeaderRenderer")
        .or_else(|| first.get("musicDetailHeaderRenderer"))
}

fn parse_music_playlist(json: &Value, limit: usize) -> ParsedPlaylist {
    let mut name = "YouTube Music Playlist".to_string();
    let mut cover = String::new();
    let mut creator = String::new();
    let mut track_count = 0usize;

    if let Some(hdr) = find_header_renderer(json) {
        let t = text_from_node(val_at(hdr, &["title"]));
        if !t.is_empty() {
            name = t;
        }
        cover = pick_best_thumbnail(val_at(hdr, &["thumbnail"]));
        creator = text_from_node(
            hdr.get("straplineTextOne")
                .unwrap_or_else(|| val_at(hdr, &["subtitle"])),
        );
        track_count = parse_track_count(&text_from_node(val_at(hdr, &["secondSubtitle"])));
    }

    let mut items = Vec::new();
    let containers = [
        val_at(
            json,
            &["contents", "singleColumnBrowseResultsRenderer", "tabs"],
        )
        .get(0)
        .and_then(|t| {
            val_at(
                t,
                &["tabRenderer", "content", "sectionListRenderer", "contents"],
            )
            .as_array()
        }),
        val_at(
            json,
            &[
                "contents",
                "twoColumnBrowseResultsRenderer",
                "secondaryContents",
                "sectionListRenderer",
                "contents",
            ],
        )
        .as_array(),
    ];
    for container in containers.into_iter().flatten() {
        for sec in container {
            let shelf = sec
                .get("musicPlaylistShelfRenderer")
                .or_else(|| sec.get("musicShelfRenderer"));
            if let Some(arr) = shelf
                .and_then(|s| s.get("contents"))
                .and_then(|c| c.as_array())
            {
                items.extend(arr.iter().take(limit.saturating_mul(2)).cloned());
            }
        }
    }
    ParsedPlaylist {
        name,
        cover,
        creator,
        track_count,
        items,
    }
}

fn extract_playlist_error_alert(json: &Value) -> Option<String> {
    json.get("alerts")?.as_array()?.iter().find_map(|alert| {
        let r = alert.get("alertRenderer")?;
        (str_at(r, &["type"]) == "ERROR")
            .then(|| text_from_node(val_at(r, &["text"])))
            .filter(|t| !t.is_empty())
    })
}

fn parse_web_playlist(json: &Value) -> ParsedPlaylist {
    let mut name = non_empty(
        &normalize_str(str_at(
            json,
            &["metadata", "playlistMetadataRenderer", "title"],
        )),
        "YouTube Music Playlist",
    );
    let mut cover = String::new();
    let mut creator = String::new();
    let mut track_count = 0usize;

    if let Some(sidebar_items) =
        val_at(json, &["sidebar", "playlistSidebarRenderer", "items"]).as_array()
    {
        for item in sidebar_items {
            if let Some(primary) = item.get("playlistSidebarPrimaryInfoRenderer") {
                if name == "YouTube Music Playlist" {
                    let t = text_from_node(val_at(primary, &["title"]));
                    if !t.is_empty() {
                        name = t;
                    }
                }
                if cover.is_empty() {
                    cover = pick_best_thumbnail(val_at(
                        primary,
                        &[
                            "thumbnailRenderer",
                            "playlistVideoThumbnailRenderer",
                            "thumbnail",
                        ],
                    ));
                }
                if let Some(stats) = primary.get("stats").and_then(|s| s.as_array()) {
                    for st in stats {
                        let c = parse_track_count(&text_from_node(st));
                        if c > 0 {
                            track_count = c;
                            break;
                        }
                    }
                }
            }
            if let Some(sec) = item.get("playlistSidebarSecondaryInfoRenderer") {
                let owner =
                    text_from_node(val_at(sec, &["videoOwner", "videoOwnerRenderer", "title"]));
                if !owner.is_empty() {
                    creator = owner;
                }
            }
        }
    }

    let mut items = Vec::new();
    if let Some(secs) = val_at(
        json,
        &["contents", "twoColumnBrowseResultsRenderer", "tabs"],
    )
    .get(0)
    .and_then(|t| {
        val_at(
            t,
            &["tabRenderer", "content", "sectionListRenderer", "contents"],
        )
        .as_array()
    }) {
        for sec in secs {
            if let Some(item_secs) = val_at(sec, &["itemSectionRenderer", "contents"]).as_array() {
                for isec in item_secs {
                    if let Some(arr) =
                        val_at(isec, &["playlistVideoListRenderer", "contents"]).as_array()
                    {
                        items.extend(arr.iter().cloned());
                    }
                }
            }
        }
    }
    ParsedPlaylist {
        name,
        cover,
        creator,
        track_count,
        items,
    }
}

fn parse_music_album(json: &Value, album_id: &str, limit: usize) -> Option<Value> {
    let parsed = parse_music_playlist(json, limit);
    if parsed.items.is_empty() {
        return None;
    }
    let hdr = find_header_renderer(json);
    let name = hdr
        .map(|h| text_from_node(val_at(h, &["title"])))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "YouTube Music Album".to_string());
    let cover = hdr
        .map(|h| pick_best_thumbnail(val_at(h, &["thumbnail"])))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| pick_best_thumbnail(val_at(json, &["background"])));

    let mut artist = hdr
        .map(|h| text_from_node(val_at(h, &["straplineTextOne"])))
        .unwrap_or_default();
    if artist.is_empty()
        && let Some(runs) = hdr.and_then(|h| val_at(h, &["subtitle", "runs"]).as_array())
    {
        artist = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .map(normalize_str)
            .filter(|t| !t.is_empty() && !is_metadata_noise_run(t))
            .collect::<Vec<_>>()
            .join(", ");
    }

    let mapped_songs: Vec<Value> = dedupe_by_id(
        parsed
            .items
            .iter()
            .filter_map(map_yt_music_track_value)
            .collect(),
    )
    .into_iter()
    .take(limit)
    .map(|song| {
        let mut obj = song.as_object().cloned().unwrap_or_default();
        let existing_artist = obj
            .get("artist")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let resolved_artist = if !existing_artist.is_empty() && existing_artist != "Unknown Artist"
        {
            existing_artist
        } else if !artist.is_empty() {
            artist.clone()
        } else {
            "Unknown Artist".to_string()
        };
        let existing_artists = obj
            .get("artists")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let resolved_artists = if !existing_artists.is_empty() {
            existing_artists
        } else if !resolved_artist.is_empty() && resolved_artist != "Unknown Artist" {
            vec![serde_json::json!({ "id": "", "name": resolved_artist })]
        } else {
            Vec::new()
        };
        if obj
            .get("album")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
        {
            obj.insert("album".into(), Value::String(name.clone()));
        }
        if obj
            .get("albumId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
        {
            obj.insert("albumId".into(), Value::String(album_id.to_string()));
        }
        if obj
            .get("cover")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
        {
            obj.insert("cover".into(), Value::String(cover.clone()));
            obj.insert("picUrl".into(), Value::String(cover.clone()));
        }
        obj.insert("artist".into(), Value::String(resolved_artist));
        obj.insert("artists".into(), Value::Array(resolved_artists));
        Value::Object(obj)
    })
    .collect();
    if mapped_songs.is_empty() {
        return None;
    }

    let first_song = mapped_songs.first().unwrap_or(&Value::Null);
    let mut alb = IndexMap::new();
    alb.insert("id".into(), Value::String(album_id.to_string()));
    alb.insert("provider".into(), Value::String("ytmusic".into()));
    alb.insert("name".into(), Value::String(name));
    alb.insert(
        "cover".into(),
        Value::String(non_empty(&cover, str_at(first_song, &["cover"]))),
    );
    alb.insert(
        "artist".into(),
        Value::String(non_empty(&artist, str_at(first_song, &["artist"]))),
    );

    let mut out = IndexMap::new();
    out.insert("album".into(), indexmap_to_value(alb));
    out.insert("songs".into(), Value::Array(mapped_songs));
    Some(indexmap_to_value(out))
}

struct ChosenFormat {
    url: String,
    mime_type: String,
    bitrate: u64,
    duration_ms: i64,
}

fn choose_best_audio_format(player_json: &Value) -> Option<ChosenFormat> {
    let streaming = player_json.get("streamingData")?;
    let mut all_formats = Vec::new();
    for key in ["formats", "adaptiveFormats"] {
        if let Some(arr) = streaming.get(key).and_then(|v| v.as_array()) {
            all_formats.extend(arr.iter());
        }
    }
    let video_dur_sec = val_at(player_json, &["videoDetails", "lengthSeconds"])
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| js::as_number(val_at(player_json, &["videoDetails", "lengthSeconds"])))
        .unwrap_or(0.0);

    let mut candidates = Vec::new();
    for fmt in all_formats {
        let url = str_at(fmt, &["url"]);
        if url.is_empty() {
            continue;
        }
        let mime = non_empty(str_at(fmt, &["mimeType"]), "audio/mp4");
        let has_audio = fmt.get("audioBitrate").is_some()
            || fmt.get("audioQuality").is_some()
            || mime.starts_with("audio/");
        let has_video = fmt.get("qualityLabel").is_some()
            || fmt.get("width").and_then(|w| w.as_u64()).unwrap_or(0) > 0
            || mime.starts_with("video/");
        if !has_audio || has_video || fmt.get("captionTrack").is_some() {
            continue;
        }
        let is_mp4 = mime.contains("mp4");
        let is_original = val_at(fmt, &["audioTrack", "audioIsDefault"])
            .as_bool()
            .unwrap_or(true);
        let bitrate = fmt
            .get("bitrate")
            .or_else(|| fmt.get("averageBitrate"))
            .and_then(|v| v.as_u64())
            .unwrap_or(128_000);
        let approx_ms = fmt
            .get("approxDurationMs")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| v.as_i64())
            })
            .unwrap_or(0);
        let duration_ms = if approx_ms > 0 {
            approx_ms
        } else if video_dur_sec > 0.0 {
            js::math_round(video_dur_sec * 1000.0) as i64
        } else {
            0
        };
        candidates.push((
            is_mp4,
            is_original,
            bitrate,
            url.to_string(),
            mime,
            duration_ms,
        ));
    }

    let has_mp4 = candidates.iter().any(|c| c.0);
    candidates.retain(|c| !has_mp4 || c.0);
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
    candidates.into_iter().next().map(
        |(_, _, bitrate, url, mime_type, duration_ms)| ChosenFormat {
            url,
            mime_type,
            bitrate,
            duration_ms,
        },
    )
}

// ============================================================================
// yt-dlp Cache, Binary Hardening & VisitorData Encoding
// ============================================================================

fn current_platform() -> &'static str {
    if cfg!(windows) { "win32" } else { "linux" }
}

fn ytdlp_exe_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

pub(crate) fn get_default_ytdlp_cache_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MINERADIO_YTDLP_CACHE_DIR")
        && !dir.trim().is_empty()
    {
        return PathBuf::from(dir.trim());
    }
    if let Ok(ud) = std::env::var("MINERADIO_USER_DATA_DIR")
        && !ud.trim().is_empty()
    {
        return PathBuf::from(ud.trim()).join("bin");
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA").or_else(|_| std::env::var("APPDATA"))
        && !base.trim().is_empty()
    {
        return PathBuf::from(base.trim()).join("Mineradio").join("bin");
    }
    std::env::temp_dir().join("mineradio-bin")
}

pub(crate) fn is_valid_ytdlp_magic(header: &[u8], platform: &str) -> bool {
    if header.len() < 2 {
        return false;
    }
    if platform == "win32" {
        return header[0] == 0x4d && header[1] == 0x5a;
    }
    (header.len() >= 4
        && header[0] == 0x7f
        && header[1] == 0x45
        && header[2] == 0x4c
        && header[3] == 0x46)
        || (header[0] == 0x23 && header[1] == 0x21)
}

pub(crate) fn is_valid_ytdlp_binary_buffer(buf: &[u8], platform: &str) -> bool {
    buf.len() >= YTDLP_MIN_SIZE_BYTES && is_valid_ytdlp_magic(buf, platform)
}

pub(crate) fn is_valid_existing_ytdlp_file(path: &Path, platform: &str) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || (meta.len() as usize) < YTDLP_MIN_SIZE_BYTES {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 4];
    use std::io::Read as _;
    let Ok(n) = file.read(&mut header) else {
        return false;
    };
    if n < 2 || !is_valid_ytdlp_magic(&header[..n], platform) {
        return false;
    }
    let sidecar = PathBuf::from(format!("{}.sha256", path.display()));
    if sidecar.exists() {
        let Ok(expected_raw) = std::fs::read_to_string(&sidecar) else {
            return false;
        };
        let expected = expected_raw.trim().to_ascii_lowercase();
        if !re_get(&SHA256_HEX_RE, r"\A[a-f0-9]{64}\z").is_ok_and(|re| re.is_match(&expected)) {
            return false;
        }
        let Ok(data) = std::fs::read(path) else {
            return false;
        };
        if sha256_hex(&data) != expected {
            return false;
        }
    }
    true
}

pub(crate) fn parse_sha256_sums_for_file(
    sums_text: &str,
    file_name: &str,
) -> Result<String, YtMusicError> {
    if sums_text.trim().is_empty() {
        return Ok(String::new());
    }
    let re = re_get(&SHA256_LINE_RE, r"\A([a-fA-F0-9]{64})\s+\*?(\S+)\z")?;
    for line in sums_text.lines() {
        if let Some(caps) = re.captures(line.trim())
            && caps.get(2).map(|m| m.as_str()) == Some(file_name)
            && let Some(h) = caps.get(1)
        {
            return Ok(h.as_str().to_ascii_lowercase());
        }
    }
    Ok(String::new())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn generate_local_visitor_data() -> String {
    const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000);
    let mut seed = ts
        .wrapping_mul(6364136223846793005)
        .wrapping_add(VISITOR_COUNTER.fetch_add(1, Ordering::Relaxed));
    let mut proto = vec![0x0a, 11];
    for _ in 0..11 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        proto.push(ALPHA[((seed >> 33) as usize) % ALPHA.len()]);
    }
    proto.push(0x28);
    let mut v = ts;
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        proto.push(byte);
        if v == 0 {
            break;
        }
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(proto)
}

// ============================================================================
// Generated napi-compatible Exported Functions
// ============================================================================

/// Port of `extractVideoId` (`ytmusic-api.js:73`).
pub fn extract_video_id(id_or_url: serde_json::Value) -> Result<serde_json::Value, String> {
    Ok(extract_video_id_opt(&id_or_url)
        .map(Value::String)
        .unwrap_or(Value::Null))
}

/// Port of `extractPlaylistId` (`ytmusic-api.js:117`).
pub fn extract_playlist_id(id_or_url: serde_json::Value) -> Result<serde_json::Value, String> {
    Ok(extract_playlist_id_opt(&id_or_url)
        .map(Value::String)
        .unwrap_or(Value::Null))
}

/// Port of `extractAlbumId` (`ytmusic-api.js:150`).
pub fn extract_album_id(id_or_url: serde_json::Value) -> Result<serde_json::Value, String> {
    Ok(extract_album_id_opt(&id_or_url)
        .map(Value::String)
        .unwrap_or(Value::Null))
}

/// Port of `mapYtMusicTrack` (`ytmusic-api.js:400`).
pub fn map_yt_music_track(raw: serde_json::Value) -> Result<serde_json::Value, String> {
    Ok(map_yt_music_track_value(&raw).unwrap_or(Value::Null))
}

/// Port of `searchYtMusic` (`ytmusic-api.js:580`).
pub async fn search_yt_music(
    query: serde_json::Value,
    options: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if normalize_text_js(&query).is_empty() {
        return Ok(build_search_result(Vec::new(), Vec::new(), false));
    }
    global_client()?
        .search_yt_music(&query, Some(&options))
        .await
        .map_err(Into::into)
}

/// Port of `getYtMusicHome` (`ytmusic-api.js:645`).
pub async fn get_yt_music_home(options: serde_json::Value) -> Result<serde_json::Value, String> {
    global_client()?
        .get_yt_music_home(Some(&options))
        .await
        .map_err(Into::into)
}

/// Port of `getYtMusicSongUrl` (`ytmusic-api.js:1072`).
pub async fn get_yt_music_song_url(
    video_id_or_url: serde_json::Value,
    options: serde_json::Value,
) -> Result<serde_json::Value, String> {
    global_client()?
        .get_yt_music_song_url(&video_id_or_url, Some(&options))
        .await
        .map_err(Into::into)
}

/// Port of `getYtMusicLyric` (`ytmusic-api.js:1150`).
pub async fn get_yt_music_lyric(
    video_id_or_url: serde_json::Value,
) -> Result<serde_json::Value, String> {
    global_client()?
        .get_yt_music_lyric(&video_id_or_url)
        .await
        .map_err(Into::into)
}

/// Port of `getYtMusicPlaylist` (`ytmusic-api.js:1175`).
pub async fn get_yt_music_playlist(
    id_or_url: serde_json::Value,
    options: serde_json::Value,
) -> Result<serde_json::Value, String> {
    global_client()?
        .get_yt_music_playlist(&id_or_url, Some(&options))
        .await
        .map_err(Into::into)
}

/// Port of `getYtMusicAlbum` (`ytmusic-api.js:1239`).
pub async fn get_yt_music_album(
    id_or_url: serde_json::Value,
    options: serde_json::Value,
) -> Result<serde_json::Value, String> {
    global_client()?
        .get_yt_music_album(&id_or_url, Some(&options))
        .await
        .map_err(Into::into)
}

/// Port of `searchYtMusicPodcasts` (`ytmusic-api.js:1333`).
pub async fn search_yt_music_podcasts(
    query: serde_json::Value,
    limit: Option<f64>,
) -> Result<serde_json::Value, String> {
    global_client()?
        .search_yt_music_podcasts(&query, limit)
        .await
        .map_err(Into::into)
}

/// Port of `getYtMusicHotPodcasts` (`ytmusic-api.js:1352`).
pub async fn get_yt_music_hot_podcasts(limit: Option<f64>) -> Result<serde_json::Value, String> {
    global_client()?
        .get_yt_music_hot_podcasts(limit)
        .await
        .map_err(Into::into)
}

/// Port of `resolveYtDlpBinary` (`ytmusic-api.js:947`).
pub async fn resolve_yt_dlp_binary() -> Result<serde_json::Value, String> {
    global_client()?
        .resolve_yt_dlp_binary()
        .await
        .map(Value::String)
        .map_err(Into::into)
}

/// Port of `ensureYtDlpBinary` (`ytmusic-api.js:868`).
pub async fn ensure_yt_dlp_binary() -> Result<serde_json::Value, String> {
    global_client()?
        .ensure_yt_dlp_binary()
        .await
        .map(Value::String)
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    type PostHandler =
        Box<dyn Fn(&str, &Value) -> Result<(u16, Value), YtMusicError> + Send + Sync>;
    type ProbeHandler = Box<dyn Fn(&str, &str) -> Result<ProbeResult, YtMusicError> + Send + Sync>;
    type BytesHandler = Box<dyn Fn(&str) -> Result<(u16, Vec<u8>), YtMusicError> + Send + Sync>;
    type TextHandler = Box<dyn Fn(&str) -> Result<(u16, String), YtMusicError> + Send + Sync>;
    type ExecHandler = Box<dyn Fn(&str, &[String]) -> Result<String, YtMusicError> + Send + Sync>;

    struct MockTransport {
        post_handler: PostHandler,
        probe_handler: ProbeHandler,
        bytes_handler: BytesHandler,
        text_handler: TextHandler,
    }

    impl MockTransport {
        fn new() -> Self {
            Self {
                post_handler: Box::new(|_, _| Ok((200, serde_json::json!({})))),
                probe_handler: Box::new(|_, _| {
                    Ok(ProbeResult {
                        ok: true,
                        status: 206,
                        bytes_read: 4,
                    })
                }),
                bytes_handler: Box::new(|_| Ok((404, Vec::new()))),
                text_handler: Box::new(|_| Ok((404, String::new()))),
            }
        }
    }

    #[async_trait]
    impl HttpTransport for MockTransport {
        async fn post_json(
            &self,
            url: &str,
            _headers: &[(String, String)],
            body: &Value,
        ) -> Result<(u16, Value), YtMusicError> {
            (self.post_handler)(url, body)
        }
        async fn probe_range_zero(
            &self,
            url: &str,
            user_agent: &str,
        ) -> Result<ProbeResult, YtMusicError> {
            (self.probe_handler)(url, user_agent)
        }
        async fn fetch_bytes(
            &self,
            url: &str,
            _timeout_ms: u64,
        ) -> Result<(u16, Vec<u8>), YtMusicError> {
            (self.bytes_handler)(url)
        }
        async fn fetch_text(
            &self,
            url: &str,
            _timeout_ms: u64,
        ) -> Result<(u16, String), YtMusicError> {
            (self.text_handler)(url)
        }
    }

    struct MockRunner {
        handler: ExecHandler,
    }

    #[async_trait]
    impl ProcessRunner for MockRunner {
        async fn exec(
            &self,
            bin: &str,
            args: &[String],
            _timeout_ms: u64,
        ) -> Result<String, YtMusicError> {
            (self.handler)(bin, args)
        }
    }

    #[test]
    fn test_extract_video_playlist_album_ids() {
        assert_eq!(
            extract_video_id(serde_json::json!("qHpE45b4INk")),
            Ok(serde_json::json!("qHpE45b4INk"))
        );
        assert_eq!(
            extract_video_id(serde_json::json!("  dQw4w9WgXcQ  ")),
            Ok(serde_json::json!("dQw4w9WgXcQ"))
        );
        assert_eq!(
            extract_video_id(serde_json::json!("https://youtu.be/qHpE45b4INk?t=42")),
            Ok(serde_json::json!("qHpE45b4INk"))
        );
        assert_eq!(
            extract_video_id(serde_json::json!(
                "https://www.youtube.com/shorts/qHpE45b4INk"
            )),
            Ok(serde_json::json!("qHpE45b4INk"))
        );
        assert_eq!(
            extract_video_id(serde_json::json!(
                "https://www.youtube.com/embed/qHpE45b4INk"
            )),
            Ok(serde_json::json!("qHpE45b4INk"))
        );
        assert_eq!(
            extract_video_id(serde_json::json!("qHpE45b4INk; rm -rf /")),
            Ok(Value::Null)
        );
        assert_eq!(
            extract_video_id(serde_json::json!(
                "https://evil.example.com/watch?v=qHpE45b4INk"
            )),
            Ok(Value::Null)
        );
        assert_eq!(
            extract_playlist_id(serde_json::json!(
                "https://music.youtube.com/playlist?list=PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY"
            )),
            Ok(serde_json::json!("PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY"))
        );
        assert_eq!(
            extract_playlist_id(serde_json::json!("PL12345;whoami")),
            Ok(Value::Null)
        );
        assert_eq!(
            extract_album_id(serde_json::json!(
                "https://music.youtube.com/browse/MPREb_wu5shzfVUs3"
            )),
            Ok(serde_json::json!("MPREb_wu5shzfVUs3"))
        );
        assert_eq!(
            extract_album_id(serde_json::json!(
                "https://evil.example.com/browse/MPREb_wu5shzfVUs3"
            )),
            Ok(Value::Null)
        );
    }

    #[test]
    fn test_map_yt_music_track_shapes() {
        let responsive = map_yt_music_track(serde_json::json!({
            "type": "MusicResponsiveListItem", "id": "qHpE45b4INk", "item_type": "song", "title": "Nơi Này Có Anh",
            "artists": [{ "name": "Sơn Tùng M-TP", "channel_id": "UC3muIvzjhubNpJ4Pn_0kCQw" }],
            "album": { "id": "MPREb_wu5shzfVUs3", "name": "Nơi Này Có Anh" },
            "duration": { "text": "4:21", "seconds": 261 },
            "thumbnail": { "contents": [{ "url": "https://example.com/small.jpg", "width": 60, "height": 60 }, { "url": "https://example.com/large.jpg", "width": 544, "height": 544 }] }
        }));
        assert_eq!(
            responsive.ok().and_then(|v| v.get("cover").cloned()),
            Some(serde_json::json!("https://example.com/large.jpg"))
        );
        let compact = map_yt_music_track(serde_json::json!({
            "type": "CompactVideo", "id": "xyz98765432",
            "flex_columns": [
                { "title": { "text": "Flex Track", "endpoint": { "payload": { "videoId": "xyz98765432" } } } },
                { "title": { "runs": [
                    { "text": "Nghệ Sĩ X", "endpoint": { "payload": { "browseId": "UCartistX", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } } },
                    { "text": " • " },
                    { "text": "Album Y", "endpoint": { "payload": { "browseId": "MPREalbumY", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } } } } },
                    { "text": " • " }, { "text": "5:10" }
                ] } }
            ]
        }));
        assert_eq!(
            compact.ok().and_then(|v| v.get("duration").cloned()),
            Some(serde_json::json!(310000))
        );
        assert_eq!(
            map_yt_music_track(serde_json::json!({ "type": "Message" })),
            Ok(Value::Null)
        );
        assert_eq!(
            map_yt_music_track(
                serde_json::json!({ "item_type": "playlist", "id": "PL1234567890" })
            ),
            Ok(Value::Null)
        );
    }

    #[tokio::test]
    async fn test_validation_before_execution() {
        let touched = Arc::new(AtomicUsize::new(0));
        let (t1, t2) = (Arc::clone(&touched), Arc::clone(&touched));
        let mut transport = MockTransport::new();
        transport.post_handler = Box::new(move |_, _| {
            t1.fetch_add(1, Ordering::SeqCst);
            Err(YtMusicError::ApiError("no".into()))
        });
        let runner = MockRunner {
            handler: Box::new(move |_, _| {
                t2.fetch_add(1, Ordering::SeqCst);
                Err(YtMusicError::ApiError("no".into()))
            }),
        };
        let client = YtMusicClient::with_transport(
            YtMusicConfig::default(),
            Arc::new(transport),
            Arc::new(runner),
        );
        assert_eq!(
            client
                .get_yt_music_song_url(&serde_json::json!("bad;id"), None)
                .await
                .err()
                .map(|e| e.code().to_string()),
            Some("YTMUSIC_INVALID_VIDEO_ID".to_string())
        );
        assert_eq!(
            client
                .get_yt_music_lyric(&serde_json::json!("$(calc)"))
                .await
                .err()
                .map(|e| e.code().to_string()),
            Some("YTMUSIC_INVALID_VIDEO_ID".to_string())
        );
        assert_eq!(
            client
                .get_yt_music_playlist(&serde_json::json!("bad;list"), None)
                .await
                .err()
                .map(|e| e.code().to_string()),
            Some("YTMUSIC_INVALID_PLAYLIST_ID".to_string())
        );
        assert_eq!(
            client
                .get_yt_music_album(&serde_json::json!("bad;album"), None)
                .await
                .err()
                .map(|e| e.code().to_string()),
            Some("YTMUSIC_INVALID_ALBUM_ID".to_string())
        );
        assert_eq!(touched.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn test_search_home_lyric_album_playlist_and_streams() {
        let mut transport = MockTransport::new();
        transport.post_handler = Box::new(|url, body| {
            if url.contains("/search") {
                return Ok((
                    200,
                    serde_json::json!({
                        "contents": { "tabbedSearchResultsRenderer": { "tabs": [{ "tabRenderer": { "selected": true, "content": { "sectionListRenderer": { "contents": [
                            { "itemSectionRenderer": { "contents": [{ "musicResponsiveListItemRenderer": {
                                "playlistItemData": { "videoId": "qHpE45b4INk" },
                                "flexColumns": [
                                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Nơi Này Có Anh" }] } } },
                                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Sơn Tùng M-TP", "navigationEndpoint": { "browseEndpoint": { "browseId": "UC123" } } }, { "text": " • " }, { "text": "4:21" }] } } }
                                ]
                            } }] } }
                        ] } } } }] } }
                    }),
                ));
            }
            if url.contains("/next") {
                return Ok((
                    200,
                    serde_json::json!({
                        "contents": { "singleColumnMusicWatchNextResultsRenderer": { "tabbedRenderer": { "watchNextTabbedResultsRenderer": { "tabs": [{ "tabRenderer": { "endpoint": { "browseEndpoint": {
                            "browseId": "MPLYt_1", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_TRACK_LYRICS" } }
                        } } } }] } } } }
                    }),
                ));
            }
            if url.contains("/browse") {
                let bid = str_at(body, &["browseId"]);
                if bid == "MPLYt_1" {
                    return Ok((
                        200,
                        serde_json::json!({ "contents": { "sectionListRenderer": { "contents": [{ "musicDescriptionShelfRenderer": { "description": { "runs": [{ "text": "Em là ai" }] } } }] } } }),
                    ));
                }
                if bid == "MPREb_wu5shzfVUs3" || bid == "VLP12345678" {
                    return Ok((
                        200,
                        serde_json::json!({
                            "header": { "musicDetailHeaderRenderer": { "title": { "runs": [{ "text": "Test Album" }] }, "subtitle": { "runs": [{ "text": "Album" }, { "text": " • " }, { "text": "Test Artist" }] } } },
                            "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{ "musicShelfRenderer": { "contents": [{ "musicResponsiveListItemRenderer": {
                                "playlistItemData": { "videoId": "qHpE45b4INk" },
                                "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Track One" }] } } }]
                            } }] } }] } } } }] } }
                        }),
                    ));
                }
            }
            if url.contains("/player") {
                return Ok((
                    200,
                    serde_json::json!({
                        "videoDetails": { "lengthSeconds": "200" },
                        "streamingData": { "adaptiveFormats": [{ "itag": 140, "url": "https://cdn.example.com/ok.m4a", "mimeType": "audio/mp4", "bitrate": 129000, "audioQuality": "AUDIO_QUALITY_MEDIUM" }] }
                    }),
                ));
            }
            Ok((200, serde_json::json!({})))
        });
        let runner = MockRunner {
            handler: Box::new(|_, _| Err(YtMusicError::ApiError("no ytdlp".into()))),
        };
        let client = YtMusicClient::with_transport(
            YtMusicConfig::default(),
            Arc::new(transport),
            Arc::new(runner),
        );

        let sr = client
            .search_yt_music(&serde_json::json!("Son Tung"), None)
            .await;
        assert_eq!(
            sr.ok()
                .and_then(|v| v["songs"][0]["id"].as_str().map(str::to_string)),
            Some("qHpE45b4INk".into())
        );
        let lyr = client
            .get_yt_music_lyric(&serde_json::json!("qHpE45b4INk"))
            .await;
        assert_eq!(
            lyr.ok()
                .and_then(|v| v["plainLyrics"].as_str().map(str::to_string)),
            Some("Em là ai".into())
        );
        let alb = client
            .get_yt_music_album(&serde_json::json!("MPREb_wu5shzfVUs3"), None)
            .await;
        assert_eq!(
            alb.ok()
                .and_then(|v| v["songs"][0]["artist"].as_str().map(str::to_string)),
            Some("Test Artist".into())
        );
        let pl = client
            .get_yt_music_playlist(&serde_json::json!("VLP12345678"), None)
            .await;
        assert_eq!(
            pl.ok()
                .and_then(|v| v["tracks"][0]["id"].as_str().map(str::to_string)),
            Some("qHpE45b4INk".into())
        );
        let fb = client.resolve_via_youtubei("dQw4w9WgXcQ").await;
        assert_eq!(
            fb.ok()
                .flatten()
                .and_then(|v| v["engine"].as_str().map(str::to_string)),
            Some("youtubei".into())
        );
    }

    #[test]
    fn test_ytdlp_binary_validation_and_checksums() {
        let mut win_buf = vec![0x90u8; YTDLP_MIN_SIZE_BYTES + 16];
        win_buf[0] = 0x4d;
        win_buf[1] = 0x5a;
        assert!(is_valid_ytdlp_binary_buffer(&win_buf, "win32"));
        assert!(!is_valid_ytdlp_binary_buffer(&win_buf[..1024], "win32"));
        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  yt-dlp.exe\n";
        assert_eq!(
            parse_sha256_sums_for_file(sums, "yt-dlp.exe").ok(),
            Some("a".repeat(64))
        );
    }
}
