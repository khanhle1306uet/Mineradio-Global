//! Pure-Rust port of `providers-registry.js` using static `match` dispatch over Wave 0 crates.

#![forbid(unsafe_code)]

use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use indexmap::IndexSet;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;
use url::Url;

use audius_api_rs::port::{
    AUDIUS_APP_NAME, AUDIUS_DISCOVERY_API, AUDIUS_FALLBACK_HOST, AUDIUS_USER_AGENT, AudiusClient,
    DISCOVERY_CACHE_TTL_MS, map_track_value as map_audius_track_value,
};
use deezer_api_rs::port::{DEEZER_API_BASE, DeezerClient};
use jiosaavn_api_rs::port::{JIOSAAVN_API_BASE, JioSaavnClient};
use lrclib_api_rs::port::{LRCLIB_BASE, LRCLIB_USER_AGENT, LrclibClient};
use nct_api_rs::port::{
    DEFAULT_NCT_LRC_KEY, NCT_API_BASE, NCT_ORIGIN, NCT_REFERER, NCT_UA, NctClient,
};
use radiobrowser_api_rs::port::{
    FALLBACK_RADIO_COVER, RADIOBROWSER_MIRRORS, RadioBrowserClient, USER_AGENT as RADIO_USER_AGENT,
};
use soundcloud_api_rs::port::{
    CLIENT_ID_TTL_MS, MAX_TRACKS_BATCH, STREAM_URL_TTL_MS, SoundCloudClient,
};
use ytmusic_api_rs::port::YtMusicClient;

use crate::js;

pub const DEFAULT_FALLBACK_ORDER: [&str; 5] =
    ["ytmusic", "soundcloud", "audius", "jiosaavn", "nct"];
pub const UNWANTED_EDIT_KEYWORDS: [&str; 11] = [
    "remix",
    "8d",
    "slowed",
    "reverb",
    "nightcore",
    "cover",
    "karaoke",
    "instrumental",
    "mashup",
    "sped up",
    "speed up",
];

static RE_NON_WORD_UNICODE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}\s]").ok());
static RE_WHITESPACE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s+").ok());
static RE_COMMA_SPLIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s*,\s*").ok());
static RE_NCT_HOST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)(?:^|\.)nhaccuatui\.com$").ok());
static RE_NCT_PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)/(?:playlist|album)/").ok());
static RE_YT_HOST: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i-u)(?:^|\.)(?:youtube\.com|music\.youtube\.com|youtu\.be)$").ok()
});
static RE_YT_PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)/playlist(?:/|$)").ok());
static RE_SC_HOST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)(?:^|\.)(?:soundcloud\.com|on\.soundcloud\.com)$").ok());
static RE_DZ_HOST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)(?:^|\.)deezer\.com$").ok());
static RE_DZ_PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)/playlist/(\d+)").ok());
static RE_AU_HOST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)(?:^|\.)audius\.co$").ok());
static RE_AU_ID: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)/playlists/([a-zA-Z0-9_-]+)").ok());
static RE_AU_PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)/(?:playlist|album)/").ok());
static RE_JIO_HOST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)(?:^|\.)(?:jiosaavn|saavn)\.com$").ok());
static RE_JIO_PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)/(?:featured|s/playlist|playlist)/").ok());

static SHARED_REGISTRY: OnceLock<Result<ProviderRegistry, String>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    YtMusic,
    SoundCloud,
    Audius,
    Deezer,
    JioSaavn,
    Radio,
    Nct,
    Lrclib,
    Spotify,
}

impl ProviderId {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ytmusic" => Some(Self::YtMusic),
            "soundcloud" => Some(Self::SoundCloud),
            "audius" => Some(Self::Audius),
            "deezer" => Some(Self::Deezer),
            "jiosaavn" => Some(Self::JioSaavn),
            "radio" => Some(Self::Radio),
            "nct" => Some(Self::Nct),
            "lrclib" => Some(Self::Lrclib),
            "spotify" => Some(Self::Spotify),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::YtMusic => "ytmusic",
            Self::SoundCloud => "soundcloud",
            Self::Audius => "audius",
            Self::Deezer => "deezer",
            Self::JioSaavn => "jiosaavn",
            Self::Radio => "radio",
            Self::Nct => "nct",
            Self::Lrclib => "lrclib",
            Self::Spotify => "spotify",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub provider: String,
    pub source: String,
    pub provider_song_id: String,
    pub name: String,
    pub title: String,
    pub artist: String,
    pub artists: Vec<ArtistRef>,
    pub album: String,
    pub album_id: String,
    pub cover: String,
    pub pic_url: String,
    pub duration: f64,
    pub dt: f64,
    pub playable: bool,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_live_stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricResult {
    pub lrc: String,
    pub tlyric: String,
    pub klyric: String,
    pub plain_lyrics: String,
    pub synced: bool,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedPlaylist {
    pub provider: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_id: Option<String>,
    pub parsed: String,
}

/// Pure-Rust provider registry dispatching statically over the Wave 0 provider crates.
pub struct ProviderRegistry {
    ytmusic: YtMusicClient,
    soundcloud: SoundCloudClient,
    audius: AudiusClient,
    deezer: DeezerClient,
    jiosaavn: JioSaavnClient,
    radio: RadioBrowserClient,
    nct: NctClient,
    lrclib: LrclibClient,
    http: reqwest::Client,
    audius_resolve_endpoints: Vec<String>,
}

impl ProviderRegistry {
    pub fn new() -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_millis(9_000))
            .build()
            .map_err(|e| format!("Failed to build registry HTTP client: {e}"))?;
        Ok(Self {
            ytmusic: YtMusicClient::default_client().map_err(String::from)?,
            soundcloud: SoundCloudClient::new()?,
            audius: AudiusClient::new()?,
            deezer: DeezerClient::new(),
            jiosaavn: JioSaavnClient::new().map_err(String::from)?,
            radio: RadioBrowserClient::new(),
            nct: NctClient::new()?,
            lrclib: LrclibClient::new(),
            http,
            audius_resolve_endpoints: vec![
                AUDIUS_DISCOVERY_API.to_string(),
                AUDIUS_FALLBACK_HOST.to_string(),
            ],
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_clients(
        ytmusic: YtMusicClient,
        soundcloud: SoundCloudClient,
        audius: AudiusClient,
        deezer: DeezerClient,
        jiosaavn: JioSaavnClient,
        radio: RadioBrowserClient,
        nct: NctClient,
        lrclib: LrclibClient,
        audius_resolve_endpoints: Vec<String>,
    ) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_millis(9_000))
            .build()
            .map_err(|e| format!("Failed to build registry HTTP client: {e}"))?;
        Ok(Self {
            ytmusic,
            soundcloud,
            audius,
            deezer,
            jiosaavn,
            radio,
            nct,
            lrclib,
            http,
            audius_resolve_endpoints,
        })
    }

    pub fn shared() -> Result<&'static Self, String> {
        SHARED_REGISTRY
            .get_or_init(Self::new)
            .as_ref()
            .map_err(Clone::clone)
    }

    pub fn ytmusic(&self) -> &YtMusicClient {
        &self.ytmusic
    }
    pub fn soundcloud(&self) -> &SoundCloudClient {
        &self.soundcloud
    }
    pub fn audius(&self) -> &AudiusClient {
        &self.audius
    }
    pub fn deezer(&self) -> &DeezerClient {
        &self.deezer
    }
    pub fn jiosaavn(&self) -> &JioSaavnClient {
        &self.jiosaavn
    }
    pub fn radio(&self) -> &RadioBrowserClient {
        &self.radio
    }
    pub fn nct(&self) -> &NctClient {
        &self.nct
    }
    pub fn lrclib(&self) -> &LrclibClient {
        &self.lrclib
    }

    pub async fn search_tracks(
        &self,
        provider: ProviderId,
        query: &str,
        limit: f64,
    ) -> Result<Vec<Value>, String> {
        let q = Value::String(query.to_string());
        let res = match provider {
            ProviderId::YtMusic => {
                let opts = Value::from(limit);
                self.ytmusic
                    .search_yt_music(&q, Some(&opts))
                    .await
                    .map_err(String::from)?
            }
            ProviderId::SoundCloud => self.soundcloud.search(query, limit, 0.0, false).await?,
            ProviderId::Audius => self.audius.search(query, limit).await?,
            ProviderId::Deezer => self
                .deezer
                .search(&q, Some(limit))
                .await
                .map_err(|e| e.to_string())?,
            ProviderId::JioSaavn => self
                .jiosaavn
                .search(&q, Some(limit))
                .await
                .map_err(String::from)?,
            ProviderId::Radio => {
                let mut opts = Map::new();
                opts.insert("limit".into(), js::number(limit));
                self.radio
                    .search_stations(&q, Some(&Value::Object(opts)))
                    .await
                    .map_err(|e| e.to_string())?
            }
            ProviderId::Nct => self.nct.search(query, limit, 0.0).await?,
            ProviderId::Lrclib | ProviderId::Spotify => return Ok(Vec::new()),
        };
        Ok(extract_track_array(&res))
    }

    pub async fn fetch_song_url(
        &self,
        provider: ProviderId,
        song_id: &str,
        options: Option<&Value>,
    ) -> Result<Option<Value>, String> {
        if song_id.is_empty() {
            return Ok(None);
        }
        let id_val = Value::String(song_id.to_string());
        let out = match provider {
            ProviderId::YtMusic => self
                .ytmusic
                .get_yt_music_song_url(&id_val, options)
                .await
                .map_err(String::from)?,
            ProviderId::SoundCloud => {
                let obj = options.and_then(Value::as_object);
                let allow_preview = obj
                    .and_then(|o| o.get("allowPreview"))
                    .is_some_and(js_is_truthy);
                let force_refresh = obj
                    .and_then(|o| o.get("forceRefresh"))
                    .is_some_and(js_is_truthy);
                self.soundcloud
                    .song_url(song_id, allow_preview, force_refresh)
                    .await?
            }
            ProviderId::Audius => self.audius.song_url(song_id).await?,
            ProviderId::Deezer => self
                .deezer
                .song_url(&id_val)
                .await
                .map_err(|e| e.to_string())?,
            ProviderId::JioSaavn => self
                .jiosaavn
                .get_song_url(&id_val)
                .await
                .map_err(String::from)?,
            ProviderId::Radio => self
                .radio
                .station_url(&id_val)
                .await
                .map_err(|e| e.to_string())?,
            ProviderId::Nct => {
                let quality = options
                    .and_then(|o| o.get("quality"))
                    .filter(|v| js_is_truthy(v))
                    .map(js_to_string);
                self.nct.song_url(song_id, quality.as_deref()).await?
            }
            ProviderId::Lrclib | ProviderId::Spotify => return Ok(None),
        };
        Ok(if out.is_null() { None } else { Some(out) })
    }

    pub async fn resolve_playable_fallback(
        &self,
        song: &Value,
        options: Option<&Value>,
    ) -> Result<Value, String> {
        resolve_playable_fallback_with_registry(Some(self), song, options).await
    }

    pub async fn resolve_deezer_song_url(
        &self,
        song: &Value,
        options: Option<&Value>,
    ) -> Result<Value, String> {
        resolve_deezer_song_url_with_registry(Some(self), song, options).await
    }

    pub async fn resolve_unified_lyrics(
        &self,
        song: &Value,
        options: Option<&Value>,
    ) -> Result<Value, String> {
        resolve_unified_lyrics_with_registry(Some(self), song, options).await
    }

    pub async fn import_public_playlist_url(
        &self,
        raw_url: &Value,
        deps: Option<&Value>,
    ) -> Result<Value, String> {
        import_public_playlist_url_with_registry(Some(self), raw_url, deps).await
    }
}

fn js_is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) => true,
        Value::Object(_) => {
            if js::is_undefined(v) {
                false
            } else if let Some(x) = js::as_number(v) {
                x != 0.0 && !x.is_nan()
            } else {
                true
            }
        }
    }
}

fn try_js_to_string(v: &Value) -> Result<String, String> {
    if let Some(o) = v.as_object()
        && !js::is_undefined(v)
        && js::as_number(v).is_none()
        && o.get("toString").is_some_and(Value::is_null)
        && o.get("valueOf").is_some_and(Value::is_null)
    {
        return Err("TypeError: Cannot convert object to primitive value".to_string());
    }
    Ok(js_to_string(v))
}

fn js_to_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => js::number_to_string(n.as_f64().unwrap_or(0.0)),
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
        Value::Object(_) => {
            if js::is_undefined(v) {
                "undefined".to_string()
            } else if let Some(x) = js::as_number(v) {
                js::number_to_string(x)
            } else {
                "[object Object]".to_string()
            }
        }
    }
}

fn first_truthy<'a>(obj: Option<&'a Map<String, Value>>, keys: &[&str]) -> Option<&'a Value> {
    let map = obj?;
    for k in keys {
        if let Some(v) = map.get(*k)
            && js_is_truthy(v)
        {
            return Some(v);
        }
    }
    None
}

fn str_from_truthy(obj: Option<&Map<String, Value>>, keys: &[&str]) -> String {
    first_truthy(obj, keys)
        .map(js_to_string)
        .unwrap_or_default()
}

fn js_to_number(v: Option<&Value>) -> f64 {
    match v {
        None | Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Some(Value::Array(arr)) => {
            if arr.is_empty() {
                0.0
            } else if arr.len() == 1 {
                js_to_number(Some(&arr[0]))
            } else {
                f64::NAN
            }
        }
        Some(Value::Object(_)) => v.and_then(js::as_number).unwrap_or(f64::NAN),
    }
}

fn is_js_object_or_array(v: &Value) -> bool {
    (v.is_object() && !js::is_undefined(v) && js::as_number(v).is_none()) || v.is_array()
}

fn extract_track_array(res: &Value) -> Vec<Value> {
    if let Some(arr) = res.as_array() {
        return arr.clone();
    }
    if let Some(obj) = res.as_object() {
        for key in ["songs", "tracks", "items"] {
            if let Some(arr) = obj.get(key).and_then(Value::as_array) {
                return arr.clone();
            }
        }
    }
    Vec::new()
}

fn provider_descriptor(name: &str) -> Option<Value> {
    match name {
        "ytmusic" => Some(serde_json::json!({
            "provider": "ytmusic",
            "module": "./ytmusic-api"
        })),
        "soundcloud" => Some(serde_json::json!({
            "provider": "soundcloud",
            "CLIENT_ID_TTL_MS": CLIENT_ID_TTL_MS,
            "STREAM_URL_TTL_MS": STREAM_URL_TTL_MS,
            "MAX_TRACKS_BATCH": MAX_TRACKS_BATCH
        })),
        "audius" => Some(serde_json::json!({
            "provider": "audius",
            "AUDIUS_DISCOVERY_API": AUDIUS_DISCOVERY_API,
            "AUDIUS_FALLBACK_HOST": AUDIUS_FALLBACK_HOST,
            "AUDIUS_APP_NAME": AUDIUS_APP_NAME,
            "DISCOVERY_CACHE_TTL_MS": DISCOVERY_CACHE_TTL_MS
        })),
        "deezer" => Some(serde_json::json!({
            "provider": "deezer",
            "DEEZER_API_BASE": DEEZER_API_BASE
        })),
        "jiosaavn" => Some(serde_json::json!({
            "provider": "jiosaavn",
            "JIOSAAVN_API_BASE": JIOSAAVN_API_BASE
        })),
        "radio" => Some(serde_json::json!({
            "provider": "radio",
            "RADIOBROWSER_MIRRORS": RADIOBROWSER_MIRRORS,
            "FALLBACK_RADIO_COVER": FALLBACK_RADIO_COVER,
            "USER_AGENT": RADIO_USER_AGENT
        })),
        "nct" => Some(serde_json::json!({
            "NCT_API_BASE": NCT_API_BASE,
            "NCT_HEADERS": {
                "User-Agent": NCT_UA,
                "Referer": NCT_REFERER,
                "Origin": NCT_ORIGIN,
                "Content-Type": "application/json"
            },
            "DEFAULT_NCT_LRC_KEY": DEFAULT_NCT_LRC_KEY
        })),
        "lrclib" => Some(serde_json::json!({
            "LRCLIB_BASE": LRCLIB_BASE,
            "LRCLIB_USER_AGENT": LRCLIB_USER_AGENT
        })),
        _ => None,
    }
}

fn find_override<'a>(name: &str, deps: Option<&'a Value>) -> Option<&'a Value> {
    let deps_val = deps.filter(|v| js_is_truthy(v))?;
    let root = deps_val
        .get("providers")
        .filter(|v| js_is_truthy(v))
        .unwrap_or(deps_val);
    root.get(name).filter(|v| js_is_truthy(v))
}

/// Port of `loadProviderModule` (`providers-registry.js:25`).
pub fn load_provider_module(name: Value, deps: Value) -> Result<Value, String> {
    let key = if name.is_null() || js::is_undefined(&name) {
        String::new()
    } else {
        js_to_string(&name)
    };
    if let Some(ov) = find_override(&key, Some(&deps)) {
        return Ok(ov.clone());
    }
    Ok(provider_descriptor(&key).unwrap_or(Value::Null))
}

pub fn normalize_match_text(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let nfd_clean: String = input
        .nfd()
        .filter(|&c| !('\u{0300}'..='\u{036f}').contains(&c))
        .map(|c| match c {
            '\u{0111}' | '\u{0110}' => 'd',
            other => other,
        })
        .collect();
    let lowered = nfd_clean.to_lowercase();
    let replaced = match RE_NON_WORD_UNICODE.as_ref() {
        Some(re) => re.replace_all(&lowered, " ").into_owned(),
        None => lowered,
    };
    let collapsed = match RE_WHITESPACE.as_ref() {
        Some(re) => re.replace_all(&replaced, " ").into_owned(),
        None => replaced,
    };
    collapsed.trim().to_string()
}

pub fn tokenize_normalized(norm_str: &str) -> Vec<&str> {
    if norm_str.is_empty() {
        Vec::new()
    } else {
        norm_str.split(' ').filter(|s| !s.is_empty()).collect()
    }
}

pub fn token_overlap_ratio(a_norm: &str, b_norm: &str) -> f64 {
    let a_tokens: IndexSet<&str> = tokenize_normalized(a_norm).into_iter().collect();
    let b_tokens: IndexSet<&str> = tokenize_normalized(b_norm).into_iter().collect();
    if a_tokens.is_empty() || b_tokens.is_empty() {
        return 0.0;
    }
    let shared = a_tokens.iter().filter(|t| b_tokens.contains(*t)).count();
    (shared as f64) / (a_tokens.len().max(b_tokens.len()) as f64)
}

pub fn has_edit_keyword(norm_text: &str, keyword: &str) -> bool {
    if norm_text.is_empty() {
        return false;
    }
    let pat = format!(r"(?i-u)(?:^|\s){}(?:$|\s)", regex::escape(keyword));
    Regex::new(&pat)
        .map(|re| re.is_match(norm_text))
        .unwrap_or(false)
}

pub fn extract_duration_sec(track: &Value) -> f64 {
    if !is_js_object_or_array(track) {
        return 0.0;
    }
    let obj = track.as_object();
    let dur_sec = js_to_number(obj.and_then(|o| o.get("durationSec")));
    if dur_sec > 0.0 {
        return dur_sec;
    }
    let ms_or_sec = js_to_number(first_truthy(obj, &["duration", "dt"]));
    if ms_or_sec <= 0.0 || ms_or_sec.is_nan() {
        return 0.0;
    }
    if ms_or_sec > 1000.0 {
        ms_or_sec / 1000.0
    } else {
        ms_or_sec
    }
}

fn map_artist_entries(arr: &[Value], allow_string: bool) -> Vec<Value> {
    let mut out = Vec::new();
    for item in arr {
        if allow_string && let Some(s) = item.as_str() {
            let name = s.trim().to_string();
            if !name.is_empty() {
                let mut m = Map::new();
                m.insert("id".into(), Value::String(String::new()));
                m.insert("name".into(), Value::String(name));
                out.push(Value::Object(m));
            }
            continue;
        }
        let obj = item.as_object();
        let name = str_from_truthy(obj, &["name"]).trim().to_string();
        if !name.is_empty() {
            let id = str_from_truthy(obj, &["id", "key"]);
            let mut m = Map::new();
            m.insert("id".into(), Value::String(id));
            m.insert("name".into(), Value::String(name));
            out.push(Value::Object(m));
        }
    }
    out
}

/// Port of `normalizeTrack` (`providers-registry.js:92`).
pub fn normalize_track(raw: Value, provider: Value) -> Result<Value, String> {
    if !is_js_object_or_array(&raw) {
        return Ok(Value::Null);
    }
    let obj = raw.as_object();

    let resolved_provider = if js_is_truthy(&provider) {
        js_to_string(&provider)
    } else {
        let p = str_from_truthy(obj, &["provider", "source"]);
        if p.is_empty() {
            "unknown".to_string()
        } else {
            p
        }
    }
    .to_lowercase();

    let id = str_from_truthy(obj, &["id", "providerSongId", "key", "videoId"])
        .trim()
        .to_string();
    let name = str_from_truthy(obj, &["name", "title"]).trim().to_string();

    let mut artists = if let Some(arr) = obj
        .and_then(|o| o.get("artists"))
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
    {
        map_artist_entries(arr, true)
    } else if let Some(arr) = obj
        .and_then(|o| o.get("artist"))
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
    {
        map_artist_entries(arr, false)
    } else {
        Vec::new()
    };

    let artist_str = match obj.and_then(|o| o.get("artist")).and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => {
            if let Some(v) = first_truthy(obj, &["artistName"]) {
                js_to_string(v).trim().to_string()
            } else {
                artists
                    .iter()
                    .filter_map(|a| a.get("name").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(", ")
                    .trim()
                    .to_string()
            }
        }
    };

    if artists.is_empty() && !artist_str.is_empty() {
        let parts: Vec<String> = match RE_COMMA_SPLIT.as_ref() {
            Some(re) => re
                .split(&artist_str)
                .map(|s| s.trim().to_string())
                .collect(),
            None => artist_str
                .split(',')
                .map(|s| s.trim().to_string())
                .collect(),
        };
        for part in parts {
            if !part.is_empty() {
                let mut m = Map::new();
                m.insert("id".into(), Value::String(String::new()));
                m.insert("name".into(), Value::String(part));
                artists.push(Value::Object(m));
            }
        }
    }

    let album_obj = obj
        .and_then(|o| o.get("album"))
        .filter(|v| v.is_object() && !js::is_undefined(v) && js::as_number(v).is_none())
        .and_then(Value::as_object);
    let album = if let Some(ao) = album_obj {
        str_from_truthy(Some(ao), &["name"])
    } else {
        str_from_truthy(obj, &["album", "albumName"])
    };
    let album_id = if let Some(v) = first_truthy(obj, &["albumId"]) {
        js_to_string(v)
    } else {
        str_from_truthy(album_obj, &["id", "key"])
    };
    let cover = if let Some(v) = first_truthy(obj, &["cover", "picUrl", "artwork", "image"]) {
        js_to_string(v)
    } else {
        str_from_truthy(album_obj, &["picUrl"])
    }
    .trim()
    .to_string();

    let raw_duration = js_to_number(first_truthy(obj, &["duration", "dt"]));
    let raw_dur_sec = js_to_number(obj.and_then(|o| o.get("durationSec")));
    let duration_ms = if (raw_duration <= 0.0 || raw_duration.is_nan()) && raw_dur_sec > 0.0 {
        js::math_round(raw_dur_sec * 1000.0)
    } else {
        let rounded = js::math_round(raw_duration);
        if rounded.is_nan() {
            f64::NAN
        } else if rounded <= 0.0 {
            0.0
        } else {
            rounded
        }
    };

    let provider_song_id = if let Some(v) = first_truthy(obj, &["providerSongId"]) {
        js_to_string(v)
    } else {
        id.clone()
    };
    let playable = obj.and_then(|o| o.get("playable")) != Some(&Value::Bool(false));
    let url = str_from_truthy(obj, &["url", "permalink_url", "linkShare"]);

    let mut out = Map::new();
    out.insert("id".into(), Value::String(id));
    out.insert("provider".into(), Value::String(resolved_provider.clone()));
    out.insert("source".into(), Value::String(resolved_provider.clone()));
    out.insert("providerSongId".into(), Value::String(provider_song_id));
    out.insert("name".into(), Value::String(name.clone()));
    out.insert("title".into(), Value::String(name));
    out.insert("artist".into(), Value::String(artist_str));
    out.insert("artists".into(), Value::Array(artists));
    out.insert("album".into(), Value::String(album));
    out.insert("albumId".into(), Value::String(album_id));
    out.insert("cover".into(), Value::String(cover.clone()));
    out.insert("picUrl".into(), Value::String(cover));
    out.insert("duration".into(), js::number(duration_ms));
    out.insert("dt".into(), js::number(duration_ms));
    out.insert("playable".into(), Value::Bool(playable));
    out.insert("url".into(), Value::String(url));

    if obj
        .and_then(|o| o.get("isLiveStream"))
        .is_some_and(js_is_truthy)
        || resolved_provider == "radio"
    {
        out.insert("isLiveStream".into(), Value::Bool(true));
    }
    for key in ["previewUrl", "streamUrl", "country", "countryCode"] {
        if let Some(v) = obj.and_then(|o| o.get(key)).filter(|v| js_is_truthy(v)) {
            out.insert(key.into(), Value::String(js_to_string(v)));
        }
    }
    let bitrate = js_to_number(obj.and_then(|o| o.get("bitrate")));
    if bitrate > 0.0 {
        out.insert("bitrate".into(), js::number(bitrate));
    }
    if let Some(v) = obj.and_then(|o| o.get("codec")).filter(|v| js_is_truthy(v)) {
        out.insert("codec".into(), Value::String(js_to_string(v)));
    }
    if let Some(tags) = obj
        .and_then(|o| o.get("tags"))
        .and_then(Value::as_array)
        .filter(|t| !t.is_empty())
    {
        out.insert("tags".into(), Value::Array(tags.clone()));
    }

    Ok(Value::Object(out))
}

/// Port of `scoreTrackMatch` (`providers-registry.js:163`).
pub fn score_track_match(target: Value, candidate: Value) -> Result<Value, String> {
    if !js_is_truthy(&target) || !js_is_truthy(&candidate) {
        return Ok(js::number(0.0));
    }
    let target_obj = target.as_object();
    let cand_obj = candidate.as_object();

    let target_raw_title = str_from_truthy(target_obj, &["name", "title"]);
    let cand_raw_title = str_from_truthy(cand_obj, &["name", "title"]);
    let target_clean_title = normalize_match_text(&LrclibClient::clean_title(&target_raw_title));
    let cand_clean_title = normalize_match_text(&LrclibClient::clean_title(&cand_raw_title));
    let target_full_title_norm = normalize_match_text(&target_raw_title);
    let cand_full_title_norm = normalize_match_text(&cand_raw_title);

    if target_clean_title.is_empty() || cand_clean_title.is_empty() {
        return Ok(js::number(0.0));
    }

    let mut score = 0.0;
    let target_u16_len = target_clean_title.encode_utf16().count();
    let cand_u16_len = cand_clean_title.encode_utf16().count();
    if cand_clean_title == target_clean_title {
        score += 55.0;
    } else if cand_u16_len >= 6
        && target_u16_len >= 6
        && (cand_clean_title.contains(&target_clean_title)
            || target_clean_title.contains(&cand_clean_title))
    {
        score += 38.0;
    } else {
        let title_ratio = token_overlap_ratio(&cand_clean_title, &target_clean_title);
        if title_ratio == 0.0 {
            return Ok(js::number(0.0));
        }
        score += js::math_round(title_ratio * 36.0);
    }

    let target_artist_str = str_from_truthy(target_obj, &["artist", "artistName"]);
    let cand_artist_str = str_from_truthy(cand_obj, &["artist", "artistName"]);
    let target_artist_full = normalize_match_text(&target_artist_str);
    let cand_artist_full = normalize_match_text(&cand_artist_str);
    let target_primary_artist =
        normalize_match_text(&LrclibClient::clean_artist(&target_artist_str));
    let cand_primary_artist = normalize_match_text(&LrclibClient::clean_artist(&cand_artist_str));

    if !target_artist_full.is_empty() && !cand_artist_full.is_empty() {
        if cand_artist_full == target_artist_full
            || (!target_primary_artist.is_empty() && cand_primary_artist == target_primary_artist)
        {
            score += 30.0;
        } else if (target_primary_artist.encode_utf16().count() >= 3
            && cand_artist_full.contains(&target_primary_artist))
            || (cand_primary_artist.encode_utf16().count() >= 3
                && target_artist_full.contains(&cand_primary_artist))
            || (target_artist_full.encode_utf16().count() >= 3
                && cand_artist_full.contains(&target_artist_full))
            || (cand_artist_full.encode_utf16().count() >= 3
                && target_artist_full.contains(&cand_artist_full))
        {
            score += 22.0;
        } else {
            let artist_ratio = token_overlap_ratio(&cand_artist_full, &target_artist_full);
            score += if artist_ratio > 0.0 {
                js::math_round(artist_ratio * 18.0)
            } else {
                -12.0
            };
        }
    }

    let target_sec = extract_duration_sec(&target);
    let cand_sec = extract_duration_sec(&candidate);
    if target_sec > 0.0 && cand_sec > 0.0 {
        let diff = (cand_sec - target_sec).abs();
        if diff <= 5.0 {
            score += 20.0;
        } else if diff <= 12.0 {
            score += 10.0;
        } else if diff > 40.0 {
            score -= 20.0;
        }
    }

    let mut unwanted_hits = 0usize;
    for kw in UNWANTED_EDIT_KEYWORDS {
        if has_edit_keyword(&cand_full_title_norm, kw)
            && !has_edit_keyword(&target_full_title_norm, kw)
        {
            unwanted_hits += 1;
        }
    }
    if unwanted_hits > 0 {
        score -= 45.0 + ((unwanted_hits - 1) as f64) * 20.0;
    }

    if cand_obj.and_then(|o| o.get("playable")) == Some(&Value::Bool(false)) {
        score -= 40.0;
    }

    Ok(js::number(js::math_round(score).max(0.0)))
}

/// Port of `searchProviderTracks` (`providers-registry.js:242`).
pub async fn search_provider_tracks(
    _provider_name: Value,
    r#mod: Value,
    _query: Value,
    _limit: Option<f64>,
) -> Result<Value, String> {
    if !js_is_truthy(&r#mod) {
        return Ok(Value::Array(Vec::new()));
    }
    // Over JSON/NAPI, `mod` carries no JS functions, matching JS returning `[]`.
    Ok(Value::Array(Vec::new()))
}

/// Port of `fetchProviderSongUrl` (`providers-registry.js:269`).
pub async fn fetch_provider_song_url(
    _provider_name: Value,
    r#mod: Value,
    song_id: Value,
    _options: Option<Value>,
) -> Result<Value, String> {
    if !js_is_truthy(&r#mod) || !js_is_truthy(&song_id) {
        return Ok(Value::Null);
    }
    Ok(Value::Null)
}

fn fallback_error_response(reason: &str, message: &str) -> Value {
    let mut m = Map::new();
    m.insert("url".into(), Value::String(String::new()));
    m.insert("vipOnly".into(), Value::Bool(false));
    m.insert("reason".into(), Value::String(reason.to_string()));
    m.insert("message".into(), Value::String(message.to_string()));
    m.insert("matchedSong".into(), Value::Null);
    m.insert("fallbackProvider".into(), Value::String(String::new()));
    Value::Object(m)
}

async fn search_for_provider(
    registry: Option<&ProviderRegistry>,
    provider_name: &str,
    deps: Option<&Value>,
    query: &str,
    limit: f64,
) -> Vec<Value> {
    if find_override(provider_name, deps).is_some() {
        return Vec::new();
    }
    let Some(reg) = registry else {
        return Vec::new();
    };
    let Some(pid) = ProviderId::parse(provider_name) else {
        return Vec::new();
    };
    reg.search_tracks(pid, query, limit)
        .await
        .unwrap_or_default()
}

async fn fetch_url_for_provider(
    registry: Option<&ProviderRegistry>,
    provider_name: &str,
    deps: Option<&Value>,
    song_id: &str,
    options: Option<&Value>,
) -> Option<Value> {
    if find_override(provider_name, deps).is_some() || song_id.is_empty() {
        return None;
    }
    let reg = registry?;
    let pid = ProviderId::parse(provider_name)?;
    reg.fetch_song_url(pid, song_id, options)
        .await
        .ok()
        .flatten()
}

async fn resolve_playable_fallback_with_registry(
    registry: Option<&ProviderRegistry>,
    song: &Value,
    options: Option<&Value>,
) -> Result<Value, String> {
    if !is_js_object_or_array(song) {
        return Ok(fallback_error_response(
            "invalid_song",
            "Thiếu thông tin bài hát để tìm nguồn phát thay thế.",
        ));
    }

    let song_obj = song.as_object();
    let clean_title = LrclibClient::clean_title(&str_from_truthy(song_obj, &["name", "title"]));
    let clean_artist =
        LrclibClient::clean_artist(&str_from_truthy(song_obj, &["artist", "artistName"]));
    let query = [clean_title, clean_artist]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    if query.is_empty() {
        return Ok(fallback_error_response(
            "empty_query",
            "Không đủ tên bài hát để tìm nguồn phát thay thế.",
        ));
    }

    let opts_obj = options.and_then(Value::as_object);
    let order: Vec<String> = match opts_obj
        .and_then(|o| o.get("order"))
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
    {
        Some(arr) => arr
            .iter()
            .map(|p| {
                if js_is_truthy(p) {
                    js_to_string(p).to_lowercase()
                } else {
                    String::new()
                }
            })
            .collect(),
        None => DEFAULT_FALLBACK_ORDER
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    };

    let include_same = opts_obj
        .and_then(|o| o.get("includeSameProvider"))
        .is_some_and(js_is_truthy);
    let excluded = if include_same {
        String::new()
    } else if let Some(v) = opts_obj
        .and_then(|o| o.get("excludeProvider"))
        .filter(|v| js_is_truthy(v))
    {
        js_to_string(v).to_lowercase()
    } else {
        str_from_truthy(song_obj, &["provider", "source"]).to_lowercase()
    };

    let min_score_raw = opts_obj
        .and_then(|o| o.get("minScore"))
        .map(|v| js_to_number(Some(v)))
        .filter(|n| n.is_finite())
        .unwrap_or(48.0);

    let deps = opts_obj.and_then(|o| o.get("providers").or_else(|| o.get("deps")));

    for provider_name in &order {
        if provider_name.is_empty() || (!excluded.is_empty() && provider_name == &excluded) {
            continue;
        }
        if find_override(provider_name, deps).is_none()
            && provider_descriptor(provider_name).is_none()
        {
            continue;
        }

        let raw_candidates = search_for_provider(registry, provider_name, deps, &query, 8.0).await;
        let mut scored: Vec<(Value, f64)> = Vec::new();
        for item in raw_candidates {
            let normalized = normalize_track(item, Value::String(provider_name.clone()))?;
            let has_id = normalized.get("id").is_some_and(js_is_truthy);
            if !normalized.is_null() && has_id {
                let score_val = score_track_match(song.clone(), normalized.clone())?;
                let score = js_to_number(Some(&score_val));
                if score >= min_score_raw {
                    scored.push((normalized, score));
                }
            }
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));

        for (track, score) in scored.into_iter().take(3) {
            let tid = track.get("id").and_then(Value::as_str).unwrap_or_default();
            if let Some(payload) =
                fetch_url_for_provider(registry, provider_name, deps, tid, options).await
                && let Some(p_obj) = payload.as_object()
                && p_obj.get("url").is_some_and(js_is_truthy)
                && !p_obj.get("vipOnly").is_some_and(js_is_truthy)
            {
                let mut merged = p_obj.clone();
                merged.insert("matchedSong".into(), track);
                merged.insert(
                    "fallbackProvider".into(),
                    Value::String(provider_name.clone()),
                );
                merged.insert("matchScore".into(), js::number(score));
                return Ok(Value::Object(merged));
            }
        }
    }

    Ok(fallback_error_response(
        "fallback_not_found",
        "Không tìm thấy nguồn phát thay thế khả dụng.",
    ))
}

/// Port of `resolvePlayableFallback` (`providers-registry.js:298`).
pub async fn resolve_playable_fallback(
    song: Value,
    options: Option<Value>,
) -> Result<Value, String> {
    let reg = ProviderRegistry::shared().ok();
    resolve_playable_fallback_with_registry(reg, &song, options.as_ref()).await
}

fn normalize_lyric_result(raw: Option<&Value>, default_source: &str) -> Value {
    let obj = raw
        .filter(|v| is_js_object_or_array(v))
        .and_then(Value::as_object);
    let lrc = str_from_truthy(obj, &["lrc", "lyric"]).trim().to_string();
    let plain_lyrics = str_from_truthy(obj, &["plainLyrics", "plain"])
        .trim()
        .to_string();
    let tlyric = str_from_truthy(obj, &["tlyric"]);
    let klyric = str_from_truthy(obj, &["klyric"]);
    let synced = !lrc.is_empty() && obj.and_then(|o| o.get("synced")) != Some(&Value::Bool(false));
    let source = if let Some(v) = first_truthy(obj, &["source"]) {
        js_to_string(v)
    } else {
        default_source.to_string()
    };

    let mut out = Map::new();
    out.insert("lrc".into(), Value::String(lrc));
    out.insert("tlyric".into(), Value::String(tlyric));
    out.insert("klyric".into(), Value::String(klyric));
    out.insert("plainLyrics".into(), Value::String(plain_lyrics));
    out.insert("synced".into(), Value::Bool(synced));
    out.insert("source".into(), Value::String(source));
    Value::Object(out)
}

fn lyric_is_synced(res: &Value) -> bool {
    res.get("synced") == Some(&Value::Bool(true))
}

fn lyric_has_content(res: &Value) -> bool {
    res.get("lrc").is_some_and(js_is_truthy) || res.get("plainLyrics").is_some_and(js_is_truthy)
}

async fn fetch_nct_search_lyric(
    registry: Option<&ProviderRegistry>,
    song: &Value,
    deps: Option<&Value>,
) -> Option<Value> {
    if find_override("nct", deps).is_some() {
        return None;
    }
    let reg = registry?;
    let song_obj = song.as_object();
    let clean_title = LrclibClient::clean_title(&str_from_truthy(song_obj, &["name", "title"]));
    let clean_artist =
        LrclibClient::clean_artist(&str_from_truthy(song_obj, &["artist", "artistName"]));
    let query = [clean_title, clean_artist]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    if query.is_empty() {
        return None;
    }
    let search_res = reg.nct.search(&query, 5.0, 0.0).await.ok()?;
    let songs = search_res
        .get("songs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut list: Vec<(Value, f64)> = Vec::new();
    for item in songs {
        if let Ok(norm) = normalize_track(item, Value::String("nct".into()))
            && !norm.is_null()
            && let Ok(score_val) = score_track_match(song.clone(), norm.clone())
        {
            let score = js_to_number(Some(&score_val));
            if score >= 45.0 {
                list.push((norm, score));
            }
        }
    }
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    let first_id = list.first()?.0.get("id").and_then(Value::as_str)?;
    let lyric_res = reg.nct.lyric(first_id).await.ok()?;
    Some(normalize_lyric_result(Some(&lyric_res), "nct"))
}

async fn fetch_from_lrclib(
    registry: Option<&ProviderRegistry>,
    song: &Value,
    deps: Option<&Value>,
) -> Option<Value> {
    if find_override("lrclib", deps).is_some() {
        return None;
    }
    let reg = registry?;
    let song_obj = song.as_object();
    let album = match song_obj.and_then(|o| o.get("album")) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(ao)) => str_from_truthy(Some(ao), &["name"]),
        _ => String::new(),
    };
    let mut req = Map::new();
    req.insert(
        "name".into(),
        Value::String(str_from_truthy(song_obj, &["name", "title"])),
    );
    req.insert(
        "artist".into(),
        Value::String(str_from_truthy(song_obj, &["artist", "artistName"])),
    );
    req.insert("album".into(), Value::String(album));
    req.insert("durationSec".into(), js::number(extract_duration_sec(song)));
    let res = reg
        .lrclib
        .fetch_lyrics(Some(&Value::Object(req)))
        .await
        .ok()?;
    Some(normalize_lyric_result(Some(&res), "lrclib"))
}

async fn resolve_unified_lyrics_with_registry(
    registry: Option<&ProviderRegistry>,
    song: &Value,
    options: Option<&Value>,
) -> Result<Value, String> {
    let empty = normalize_lyric_result(None, "");
    if !is_js_object_or_array(song) {
        return Ok(empty);
    }
    let song_obj = song.as_object();
    let deps = options.and_then(|o| o.get("providers").or_else(|| o.get("deps")));
    let provider = str_from_truthy(song_obj, &["provider", "source"]).to_lowercase();
    let song_id = str_from_truthy(song_obj, &["id", "providerSongId"])
        .trim()
        .to_string();

    let mut plain_candidates: Vec<Value> = Vec::new();

    if provider == "nct" {
        if !song_id.is_empty()
            && find_override("nct", deps).is_none()
            && let Some(reg) = registry
            && let Ok(raw) = reg.nct.lyric(&song_id).await
        {
            let nct_res = normalize_lyric_result(Some(&raw), "nct");
            if lyric_is_synced(&nct_res) {
                return Ok(nct_res);
            }
            if lyric_has_content(&nct_res) {
                plain_candidates.push(nct_res);
            }
        }
        if let Some(lrc_res) = fetch_from_lrclib(registry, song, deps).await {
            if lyric_is_synced(&lrc_res) {
                return Ok(lrc_res);
            }
            if lyric_has_content(&lrc_res) {
                plain_candidates.push(lrc_res);
            }
        }
    } else if provider == "ytmusic" {
        if let Some(lrc_res) = fetch_from_lrclib(registry, song, deps).await {
            if lyric_is_synced(&lrc_res) {
                return Ok(lrc_res);
            }
            if lyric_has_content(&lrc_res) {
                plain_candidates.push(lrc_res);
            }
        }
        if let Some(nct_res) = fetch_nct_search_lyric(registry, song, deps).await {
            if lyric_is_synced(&nct_res) {
                return Ok(nct_res);
            }
            if lyric_has_content(&nct_res) {
                plain_candidates.push(nct_res);
            }
        }
        if !song_id.is_empty()
            && find_override("ytmusic", deps).is_none()
            && let Some(reg) = registry
            && let Ok(raw) = reg
                .ytmusic
                .get_yt_music_lyric(&Value::String(song_id))
                .await
        {
            let yt_res = normalize_lyric_result(Some(&raw), "ytmusic");
            if lyric_is_synced(&yt_res) {
                return Ok(yt_res);
            }
            if lyric_has_content(&yt_res) {
                plain_candidates.push(yt_res);
            }
        }
    } else {
        if let Some(lrc_res) = fetch_from_lrclib(registry, song, deps).await {
            if lyric_is_synced(&lrc_res) {
                return Ok(lrc_res);
            }
            if lyric_has_content(&lrc_res) {
                plain_candidates.push(lrc_res);
            }
        }
        if let Some(nct_res) = fetch_nct_search_lyric(registry, song, deps).await {
            if lyric_is_synced(&nct_res) {
                return Ok(nct_res);
            }
            if lyric_has_content(&nct_res) {
                plain_candidates.push(nct_res);
            }
        }
    }

    Ok(plain_candidates.into_iter().next().unwrap_or(empty))
}

/// Port of `resolveUnifiedLyrics` (`providers-registry.js:436`).
pub async fn resolve_unified_lyrics(song: Value, options: Option<Value>) -> Result<Value, String> {
    let reg = ProviderRegistry::shared().ok();
    resolve_unified_lyrics_with_registry(reg, &song, options.as_ref()).await
}

fn build_detected_playlist(
    provider: &str,
    url: &str,
    list_id: Option<String>,
    _href: &str,
) -> Value {
    let mut m = Map::new();
    m.insert("provider".into(), Value::String(provider.to_string()));
    m.insert("url".into(), Value::String(url.to_string()));
    if let Some(id) = list_id {
        m.insert("listId".into(), Value::String(id));
    }
    m.insert("parsed".into(), Value::Object(Map::new()));
    Value::Object(m)
}

/// Port of `detectPlaylistProvider` (`providers-registry.js:490`).
pub fn detect_playlist_provider(raw_url: Value) -> Result<Value, String> {
    let input = if raw_url.is_null() || js::is_undefined(&raw_url) {
        String::new()
    } else {
        try_js_to_string(&raw_url)?.trim().to_string()
    };
    if input.is_empty() {
        return Ok(Value::Null);
    }
    let Ok(parsed) = Url::parse(&input) else {
        return Ok(Value::Null);
    };
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let pathname = parsed.path();
    let href = parsed.as_str();

    if RE_NCT_HOST.as_ref().is_some_and(|re| re.is_match(&host))
        && RE_NCT_PATH.as_ref().is_some_and(|re| re.is_match(pathname))
    {
        return Ok(build_detected_playlist("nct", &input, None, href));
    }

    let has_list_param = parsed.query_pairs().any(|(k, _)| k == "list");
    if RE_YT_HOST.as_ref().is_some_and(|re| re.is_match(&host))
        && (has_list_param || RE_YT_PATH.as_ref().is_some_and(|re| re.is_match(pathname)))
    {
        let query_list = parsed
            .query_pairs()
            .find(|(k, _)| k == "list")
            .map(|(_, v)| v.into_owned())
            .filter(|s| !s.is_empty());
        let list_id = query_list.unwrap_or_else(|| {
            pathname
                .split('/')
                .rfind(|s| !s.is_empty())
                .unwrap_or("")
                .to_string()
        });
        return Ok(build_detected_playlist(
            "ytmusic",
            &input,
            Some(list_id),
            href,
        ));
    }

    if RE_SC_HOST.as_ref().is_some_and(|re| re.is_match(&host)) {
        return Ok(build_detected_playlist("soundcloud", &input, None, href));
    }

    if RE_DZ_HOST.as_ref().is_some_and(|re| re.is_match(&host))
        && let Some(caps) = RE_DZ_PATH.as_ref().and_then(|re| re.captures(pathname))
        && let Some(id_m) = caps.get(1)
    {
        return Ok(build_detected_playlist(
            "deezer",
            &input,
            Some(id_m.as_str().to_string()),
            href,
        ));
    }

    if RE_AU_HOST.as_ref().is_some_and(|re| re.is_match(&host)) {
        let id_match = RE_AU_ID
            .as_ref()
            .and_then(|re| re.captures(pathname))
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string());
        if id_match.is_some() || RE_AU_PATH.as_ref().is_some_and(|re| re.is_match(pathname)) {
            return Ok(build_detected_playlist(
                "audius",
                &input,
                Some(id_match.unwrap_or_default()),
                href,
            ));
        }
    }

    if RE_JIO_HOST.as_ref().is_some_and(|re| re.is_match(&host))
        && RE_JIO_PATH.as_ref().is_some_and(|re| re.is_match(pathname))
    {
        return Ok(build_detected_playlist("jiosaavn", &input, None, href));
    }

    Ok(Value::Null)
}

async fn resolve_audius_playlist_input(
    registry: &ProviderRegistry,
    detected: &Map<String, Value>,
) -> Result<Value, String> {
    let list_id = str_from_truthy(Some(detected), &["listId"]);
    if !list_id.is_empty() {
        return registry.audius.playlist(&list_id).await;
    }
    let raw_url = str_from_truthy(Some(detected), &["url"]);
    let encoded: String = url::form_urlencoded::byte_serialize(raw_url.as_bytes()).collect();
    for base in &registry.audius_resolve_endpoints {
        let endpoint = format!(
            "{}/v1/resolve?url={}&app_name=MineradioGlobal",
            base.trim_end_matches('/'),
            encoded
        );
        let Ok(resp) = registry
            .http
            .get(&endpoint)
            .header("User-Agent", AUDIUS_USER_AGENT)
            .header("Accept", "application/json")
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(json) = resp.json::<Value>().await else {
            continue;
        };
        let raw = match json.get("data") {
            Some(Value::Array(arr)) => arr.first(),
            other => other,
        };
        let raw_obj = raw.and_then(Value::as_object);
        let resolved_id = str_from_truthy(raw_obj, &["id", "playlist_id"])
            .trim()
            .to_string();
        if !resolved_id.is_empty() {
            return registry.audius.playlist(&resolved_id).await;
        }
        if let Some(tracks_arr) = raw_obj
            .and_then(|o| o.get("tracks"))
            .and_then(Value::as_array)
        {
            let art = raw_obj
                .and_then(|o| o.get("artwork"))
                .and_then(Value::as_object);
            let cover = str_from_truthy(art, &["480x480", "150x150"]);
            let user = raw_obj
                .and_then(|o| o.get("user"))
                .and_then(Value::as_object);
            let creator = {
                let c = str_from_truthy(user, &["name", "handle"]);
                if c.is_empty() {
                    "Audius".to_string()
                } else {
                    c
                }
            };
            let track_count = {
                let n = js_to_number(raw_obj.and_then(|o| o.get("track_count")));
                if n != 0.0 && !n.is_nan() {
                    n
                } else {
                    tracks_arr.len() as f64
                }
            };
            let mut playlist = Map::new();
            playlist.insert("id".into(), Value::String(resolved_id));
            playlist.insert(
                "name".into(),
                Value::String(str_from_truthy(raw_obj, &["playlist_name", "name"])),
            );
            playlist.insert("cover".into(), Value::String(cover));
            playlist.insert("trackCount".into(), js::number(track_count));
            playlist.insert("creator".into(), Value::String(creator));

            let mut mapped_tracks = Vec::new();
            for t in tracks_arr {
                if let Ok(Some(mapped)) = map_audius_track_value(t) {
                    mapped_tracks.push(mapped);
                }
            }
            let mut out = Map::new();
            out.insert("playlist".into(), Value::Object(playlist));
            out.insert("tracks".into(), Value::Array(mapped_tracks));
            return Ok(Value::Object(out));
        }
    }
    if let Ok(u) = Url::parse(&raw_url)
        && let Some(slug) = u.path().split('/').rfind(|s| !s.is_empty())
        && !slug.is_empty()
    {
        return registry.audius.playlist(slug).await;
    }
    Err("Không thể phân giải playlist Audius từ liên kết này.".to_string())
}

async fn resolve_deezer_song_url_with_registry(
    registry: Option<&ProviderRegistry>,
    song: &Value,
    options: Option<&Value>,
) -> Result<Value, String> {
    let target_map = if is_js_object_or_array(song) {
        song.as_object().cloned().unwrap_or_default()
    } else {
        Map::new()
    };
    let song_id = str_from_truthy(Some(&target_map), &["id", "providerSongId"])
        .trim()
        .to_string();
    let opts_obj = options.and_then(Value::as_object);
    let deps = opts_obj.and_then(|o| o.get("providers").or_else(|| o.get("deps")));

    let deezer_payload = if !song_id.is_empty() {
        fetch_url_for_provider(registry, "deezer", deps, &song_id, options).await
    } else {
        None
    };
    let dz_obj = deezer_payload.as_ref().and_then(Value::as_object);
    let dz_track_obj = dz_obj
        .and_then(|o| o.get("track"))
        .and_then(Value::as_object);

    let mut enriched = dz_track_obj.cloned().unwrap_or_default();
    for (k, v) in &target_map {
        enriched.insert(k.clone(), v.clone());
    }
    enriched.insert("provider".into(), Value::String("deezer".into()));
    enriched.insert("id".into(), Value::String(song_id.clone()));
    let name_val = first_truthy(Some(&target_map), &["name", "title"])
        .or_else(|| first_truthy(dz_track_obj, &["name"]))
        .map(js_to_string)
        .unwrap_or_default();
    let artist_val = first_truthy(Some(&target_map), &["artist", "artistName"])
        .or_else(|| first_truthy(dz_track_obj, &["artist"]))
        .map(js_to_string)
        .unwrap_or_default();
    let dur_val = first_truthy(Some(&target_map), &["duration", "dt"])
        .or_else(|| first_truthy(dz_track_obj, &["duration"]))
        .map(|v| {
            let n = js_to_number(Some(v));
            if n.is_finite() && n != 0.0 { n } else { 0.0 }
        })
        .unwrap_or(0.0);
    enriched.insert("name".into(), Value::String(name_val.clone()));
    enriched.insert("artist".into(), Value::String(artist_val));
    enriched.insert("duration".into(), js::number(dur_val));
    let enriched_val = Value::Object(enriched);

    if !name_val.is_empty() {
        let mut fb_opts = opts_obj.cloned().unwrap_or_default();
        fb_opts.insert("excludeProvider".into(), Value::String("deezer".into()));
        let has_order = opts_obj
            .and_then(|o| o.get("order"))
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
        if !has_order {
            fb_opts.insert(
                "order".into(),
                Value::Array(
                    DEFAULT_FALLBACK_ORDER
                        .iter()
                        .map(|s| Value::String((*s).to_string()))
                        .collect(),
                ),
            );
        }
        let fb_res = resolve_playable_fallback_with_registry(
            registry,
            &enriched_val,
            Some(&Value::Object(fb_opts)),
        )
        .await?;
        if let Some(fb_obj) = fb_res.as_object()
            && fb_obj.get("url").is_some_and(js_is_truthy)
        {
            let fb_prov = str_from_truthy(Some(fb_obj), &["fallbackProvider", "source"]);
            let fb_src = str_from_truthy(Some(fb_obj), &["source", "fallbackProvider"]);
            let mut out = fb_obj.clone();
            out.insert(
                "provider".into(),
                Value::String(if fb_prov.is_empty() {
                    "ytmusic".into()
                } else {
                    fb_prov
                }),
            );
            out.insert(
                "source".into(),
                Value::String(if fb_src.is_empty() {
                    "ytmusic".into()
                } else {
                    fb_src
                }),
            );
            out.insert("requestedProvider".into(), Value::String("deezer".into()));
            out.insert("id".into(), Value::String(song_id));
            out.insert("isPreview".into(), Value::Bool(false));
            out.insert("playable".into(), Value::Bool(true));
            out.insert("sourceMatch".into(), Value::Bool(true));
            return Ok(Value::Object(out));
        }
    }

    let preview_url = first_truthy(dz_obj, &["previewUrl", "url"])
        .or_else(|| first_truthy(Some(&target_map), &["previewUrl"]))
        .map(|v| js_to_string(v).trim().to_string())
        .unwrap_or_default();
    if !preview_url.is_empty() {
        let mut out = dz_obj.cloned().unwrap_or_default();
        let bitrate = {
            let b = js_to_number(dz_obj.and_then(|o| o.get("bitrate")));
            if b != 0.0 && !b.is_nan() {
                b
            } else {
                128_000.0
            }
        };
        let mime = str_from_truthy(dz_obj, &["mimeType"]);
        let typ = str_from_truthy(dz_obj, &["type"]);
        out.insert("id".into(), Value::String(song_id));
        out.insert("url".into(), Value::String(preview_url.clone()));
        out.insert("previewUrl".into(), Value::String(preview_url));
        out.insert("provider".into(), Value::String("deezer".into()));
        out.insert("source".into(), Value::String("deezer".into()));
        out.insert("requestedProvider".into(), Value::String("deezer".into()));
        out.insert("bitrate".into(), js::number(bitrate));
        out.insert(
            "type".into(),
            Value::String(if typ.is_empty() {
                "audio/mpeg".into()
            } else {
                typ
            }),
        );
        out.insert(
            "mimeType".into(),
            Value::String(if mime.is_empty() {
                "audio/mpeg".into()
            } else {
                mime
            }),
        );
        out.insert("isPreview".into(), Value::Bool(true));
        out.insert("playable".into(), Value::Bool(true));
        out.insert("track".into(), enriched_val);
        return Ok(Value::Object(out));
    }

    let mut unavailable = Map::new();
    unavailable.insert("provider".into(), Value::String("deezer".into()));
    unavailable.insert("source".into(), Value::String("deezer".into()));
    unavailable.insert("id".into(), Value::String(song_id));
    unavailable.insert("url".into(), Value::String(String::new()));
    unavailable.insert("playable".into(), Value::Bool(false));
    unavailable.insert("isPreview".into(), Value::Bool(false));
    unavailable.insert("reason".into(), Value::String("deezer_unavailable".into()));
    unavailable.insert(
        "message".into(),
        Value::String("Không tìm thấy luồng phát Deezer khả dụng.".into()),
    );
    Ok(Value::Object(unavailable))
}

/// Port of `resolveDeezerSongUrl` (`providers-registry.js:588`).
pub async fn resolve_deezer_song_url(song: Value, options: Option<Value>) -> Result<Value, String> {
    let reg = ProviderRegistry::shared().ok();
    resolve_deezer_song_url_with_registry(reg, &song, options.as_ref()).await
}

fn import_error(provider: &str, error: &str) -> Value {
    let mut m = Map::new();
    m.insert("ok".into(), Value::Bool(false));
    m.insert("provider".into(), Value::String(provider.to_string()));
    m.insert("error".into(), Value::String(error.to_string()));
    Value::Object(m)
}

async fn import_public_playlist_url_with_registry(
    registry: Option<&ProviderRegistry>,
    raw_url: &Value,
    deps: Option<&Value>,
) -> Result<Value, String> {
    let detected = detect_playlist_provider(raw_url.clone())?;
    let Some(det_obj) = detected.as_object() else {
        return Ok(import_error(
            "",
            "Liên kết không được hỗ trợ. Vui lòng nhập URL công khai từ YouTube/YT Music, SoundCloud, Audius, Deezer, JioSaavn hoặc NhacCuaTui.",
        ));
    };
    let provider = str_from_truthy(Some(det_obj), &["provider"]);

    if find_override(&provider, deps).is_some() {
        let msg = match provider.as_str() {
            "nct" => "Thiếu trình xử lý playlist NhacCuaTui.",
            "ytmusic" => "Thiếu trình xử lý playlist YouTube Music.",
            "soundcloud" => "Thiếu trình xử lý playlist SoundCloud.",
            "deezer" => "Thiếu trình xử lý playlist Deezer.",
            "jiosaavn" => "Thiếu trình xử lý playlist JioSaavn.",
            _ => "Không thể phân giải playlist Audius từ liên kết này.",
        };
        return Ok(import_error(&provider, msg));
    }

    let Some(reg) = registry else {
        return Ok(import_error(
            &provider,
            &format!("Nguồn phát {provider} hiện chưa khả dụng."),
        ));
    };

    let url = str_from_truthy(Some(det_obj), &["url"]);
    let list_id = str_from_truthy(Some(det_obj), &["listId"]);
    let fetched = match provider.as_str() {
        "nct" => reg.nct.playlist(&url).await,
        "ytmusic" => {
            let target = if !list_id.is_empty() {
                list_id.clone()
            } else {
                url.clone()
            };
            reg.ytmusic
                .get_yt_music_playlist(&Value::String(target), None)
                .await
                .map_err(String::from)
        }
        "soundcloud" => reg.soundcloud.playlist(&url).await,
        "deezer" => {
            let target = if !list_id.is_empty() {
                list_id.clone()
            } else {
                url.clone()
            };
            reg.deezer
                .playlist(&Value::String(target))
                .await
                .map_err(|e| e.to_string())
        }
        "audius" => resolve_audius_playlist_input(reg, det_obj).await,
        "jiosaavn" => reg
            .jiosaavn
            .get_playlist(&Value::String(url.clone()))
            .await
            .map_err(String::from),
        _ => Err(format!("Nguồn phát {provider} hiện chưa khả dụng.")),
    };

    let result = match fetched {
        Ok(v) => v,
        Err(msg) => {
            let err_text = if msg.is_empty() {
                "Không thể nhập playlist từ liên kết đã chọn."
            } else {
                &msg
            };
            return Ok(import_error(&provider, err_text));
        }
    };

    let raw_tracks = extract_track_array(&result);
    let mut tracks = Vec::with_capacity(raw_tracks.len());
    for t in raw_tracks {
        let norm = normalize_track(t, Value::String(provider.clone()))?;
        if !norm.is_null() {
            tracks.push(norm);
        }
    }

    let raw_pl = result.get("playlist").and_then(Value::as_object);
    let pl_id = first_truthy(raw_pl, &["id"])
        .map(js_to_string)
        .unwrap_or_else(|| list_id.clone());
    let pl_count = {
        let n = js_to_number(raw_pl.and_then(|o| o.get("trackCount")));
        if n != 0.0 && !n.is_nan() {
            n
        } else {
            tracks.len() as f64
        }
    };
    let mut playlist = Map::new();
    playlist.insert("id".into(), Value::String(pl_id));
    playlist.insert("provider".into(), Value::String(provider.clone()));
    playlist.insert(
        "name".into(),
        Value::String(str_from_truthy(raw_pl, &["name", "title"])),
    );
    playlist.insert(
        "cover".into(),
        Value::String(str_from_truthy(raw_pl, &["cover", "picUrl"])),
    );
    playlist.insert("trackCount".into(), js::number(pl_count));
    playlist.insert(
        "creator".into(),
        Value::String(str_from_truthy(raw_pl, &["creator", "author"])),
    );

    let mut ok_out = Map::new();
    ok_out.insert("ok".into(), Value::Bool(true));
    ok_out.insert("provider".into(), Value::String(provider));
    ok_out.insert("playlist".into(), Value::Object(playlist));
    ok_out.insert("tracks".into(), Value::Array(tracks));
    Ok(Value::Object(ok_out))
}

/// Port of `importPublicPlaylistUrl` (`providers-registry.js:657`).
pub async fn import_public_playlist_url(
    raw_url: Value,
    deps: Option<Value>,
) -> Result<Value, String> {
    let reg = ProviderRegistry::shared().ok();
    import_public_playlist_url_with_registry(reg, &raw_url, deps.as_ref()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server(
        handler: impl Fn(&str) -> (u16, String) + Send + Sync + 'static,
    ) -> Result<(String, tokio::task::JoinHandle<()>), String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf).await else {
                    continue;
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                let (status, body) = handler(path);
                let reason = if status == 404 { "Not Found" } else { "OK" };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        Ok((format!("http://{addr}"), handle))
    }

    fn build_test_registry(base: &str) -> Result<ProviderRegistry, String> {
        ProviderRegistry::with_clients(
            YtMusicClient::default_client().map_err(String::from)?,
            SoundCloudClient::with_endpoints(base, base, None, true)?,
            AudiusClient::with_endpoints(base, base, true)?,
            DeezerClient::with_base_url(base),
            JioSaavnClient::with_base(base, true).map_err(String::from)?,
            RadioBrowserClient::with_mirrors(vec![base.to_string()]),
            NctClient::with_base_url(base)?,
            LrclibClient::with_base_url(base),
            vec![base.to_string()],
        )
    }

    #[test]
    fn test_score_track_match_and_edit_penalties() -> Result<(), String> {
        let target = serde_json::json!({
            "name": "Hãy Trao Cho Anh",
            "artist": "Sơn Tùng M-TP",
            "duration": 245000
        });
        let exact = serde_json::json!({
            "name": "Hay Trao Cho Anh",
            "artist": "Son Tung M-TP",
            "duration": 246000
        });
        let bad_8d = serde_json::json!({
            "name": "Hãy Trao Cho Anh (8D Audio)",
            "artist": "Sơn Tùng M-TP",
            "duration": 245000
        });
        let bad_slowed = serde_json::json!({
            "name": "Hãy Trao Cho Anh (Slowed + Reverb)",
            "artist": "Sơn Tùng M-TP",
            "duration": 290000
        });
        let bad_cover = serde_json::json!({
            "name": "Hãy Trao Cho Anh (Cover)",
            "artist": "Random Singer",
            "duration": 245000
        });

        let exact_score = js_to_number(Some(&score_track_match(target.clone(), exact)?));
        let bad_8d_score = js_to_number(Some(&score_track_match(target.clone(), bad_8d)?));
        let bad_slowed_score = js_to_number(Some(&score_track_match(target.clone(), bad_slowed)?));
        let bad_cover_score = js_to_number(Some(&score_track_match(target, bad_cover)?));
        assert!(exact_score >= 90.0, "exact_score={exact_score}");
        assert!(bad_8d_score < 50.0, "bad_8d_score={bad_8d_score}");
        assert!(
            bad_slowed_score < 40.0,
            "bad_slowed_score={bad_slowed_score}"
        );
        assert!(bad_cover_score < 40.0, "bad_cover_score={bad_cover_score}");

        let remix_target = serde_json::json!({
            "name": "Hãy Trao Cho Anh (Remix)",
            "artist": "Sơn Tùng M-TP",
            "duration": 220000
        });
        let remix_score = js_to_number(Some(&score_track_match(
            remix_target.clone(),
            remix_target,
        )?));
        assert!(remix_score >= 95.0, "remix_score={remix_score}");
        Ok(())
    }

    #[test]
    fn test_normalize_track_and_detect_playlist_provider() -> Result<(), String> {
        let track = normalize_track(
            serde_json::json!({
                "key": "k1",
                "title": "Lac Troi",
                "artist": [{"key": "a1", "name": "Son Tung M-TP"}],
                "durationSec": 233.4,
                "album": {"id": "al1", "name": "Single", "picUrl": "https://img/1.jpg"}
            }),
            serde_json::json!("NCT"),
        )?;
        assert_eq!(track["provider"], "nct");
        assert_eq!(track["id"], "k1");
        assert_eq!(track["duration"], 233400);
        assert_eq!(track["album"], "Single");

        let dz =
            detect_playlist_provider(serde_json::json!("https://www.deezer.com/playlist/98765"))?;
        assert_eq!(dz["provider"], "deezer");
        assert_eq!(dz["listId"], "98765");

        let au = detect_playlist_provider(serde_json::json!("https://audius.co/u/playlists/pl-9"))?;
        assert_eq!(au["provider"], "audius");
        assert_eq!(au["listId"], "pl-9");

        let bad = detect_playlist_provider(serde_json::json!("not-a-url"))?;
        assert_eq!(bad, Value::Null);
        Ok(())
    }

    #[tokio::test]
    async fn test_registry_fallback_and_deezer_with_mock_http() -> Result<(), String> {
        let (base, handle) = spawn_mock_server(|path| {
            if path.contains("/api/v1/search/song") {
                return (
                    200,
                    serde_json::json!({
                        "data": {
                            "total": 1,
                            "songs": [{
                                "key": "nct-exact",
                                "title": "Hay Trao Cho Anh",
                                "artists": [{"artistId": "a1", "name": "Son Tung M-TP"}],
                                "duration": 245,
                                "thumbnail": "https://img/nct.jpg"
                            }]
                        }
                    })
                    .to_string(),
                );
            }
            if path.contains("/api/v1/song/detail/nct-exact") {
                return (
                    200,
                    serde_json::json!({
                        "data": {
                            "key": "nct-exact",
                            "duration": 245,
                            "streamURL": [{
                                "stream": "https://cdn.nct.vn/free320.mp3",
                                "onlyVIP": false,
                                "type": "320",
                                "status": 1
                            }]
                        }
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/track/dz1") {
                return (
                    200,
                    serde_json::json!({
                        "id": 1,
                        "title": "Hay Trao Cho Anh",
                        "duration": 245,
                        "preview": "https://cdns-preview.dzcdn.net/dz1.mp3",
                        "artist": {"id": 10, "name": "Son Tung M-TP"},
                        "album": {"id": 20, "title": "Sky"}
                    })
                    .to_string(),
                );
            }
            (404, "{}".to_string())
        })
        .await?;

        let reg = build_test_registry(&base)?;
        let song = serde_json::json!({
            "id": "dz1",
            "provider": "deezer",
            "name": "Hãy Trao Cho Anh",
            "artist": "Sơn Tùng M-TP",
            "duration": 245000
        });
        let fb_opts = serde_json::json!({ "order": ["nct"] });
        let fb = reg.resolve_playable_fallback(&song, Some(&fb_opts)).await?;
        assert_eq!(fb["fallbackProvider"], "nct");
        assert_eq!(fb["url"], "https://cdn.nct.vn/free320.mp3");
        assert_eq!(fb["matchedSong"]["id"], "nct-exact");

        let dz = reg.resolve_deezer_song_url(&song, Some(&fb_opts)).await?;
        assert_eq!(dz["provider"], "nct");
        assert_eq!(dz["requestedProvider"], "deezer");
        assert_eq!(dz["isPreview"], false);
        assert_eq!(dz["url"], "https://cdn.nct.vn/free320.mp3");

        handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn test_registry_unified_lyrics_and_playlist_import_with_mock_http() -> Result<(), String>
    {
        let (base, handle) = spawn_mock_server(|path| {
            if path.starts_with("/api/get") {
                return (
                    200,
                    serde_json::json!({
                        "id": 7,
                        "trackName": "Blinding Lights",
                        "artistName": "The Weeknd",
                        "duration": 200,
                        "syncedLyrics": "[00:10.00]Synced from LRCLIB",
                        "plainLyrics": "Synced from LRCLIB"
                    })
                    .to_string(),
                );
            }
            if path.starts_with("/playlist/555") {
                return (
                    200,
                    serde_json::json!({
                        "id": 555,
                        "title": "Deezer Mock Mix",
                        "picture_medium": "https://img/dz.jpg",
                        "creator": {"name": "DZUser"},
                        "tracks": {
                            "data": [{
                                "id": 99,
                                "title": "Song A",
                                "duration": 200,
                                "artist": {"id": 1, "name": "Artist A"},
                                "album": {"id": 2, "title": "Alb A", "cover_medium": "https://img/a.jpg"}
                            }]
                        }
                    })
                    .to_string(),
                );
            }
            (404, "{}".to_string())
        })
        .await?;

        let reg = build_test_registry(&base)?;
        let lyrics = reg
            .resolve_unified_lyrics(
                &serde_json::json!({
                    "id": "yt1",
                    "provider": "ytmusic",
                    "name": "Blinding Lights",
                    "artist": "The Weeknd",
                    "duration": 200000
                }),
                None,
            )
            .await?;
        assert_eq!(lyrics["source"], "lrclib");
        assert_eq!(lyrics["synced"], true);

        let pl = reg
            .import_public_playlist_url(
                &serde_json::json!("https://www.deezer.com/playlist/555"),
                None,
            )
            .await?;
        assert_eq!(pl["ok"], true);
        assert_eq!(pl["provider"], "deezer");
        assert_eq!(pl["playlist"]["name"], "Deezer Mock Mix");
        assert_eq!(pl["tracks"][0]["provider"], "deezer");
        assert_eq!(pl["tracks"][0]["id"], "99");

        handle.abort();
        Ok(())
    }
}
