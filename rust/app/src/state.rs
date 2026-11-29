//! Shared application configuration, state, and embedded server types.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use providers_registry_rs::port::ProviderRegistry;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spotify_api_rs::port::SpotifyClient;
use tokio::sync::{OnceCell, broadcast};

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const DISCOVER_HOME_CACHE_TTL: Duration = Duration::from_secs(3 * 60);
pub const HLS_CACHE_MAX_BYTES: usize = 48 * 1024 * 1024;
pub const HLS_CACHE_MAX_ENTRIES: usize = 4;

/// Configuration for starting the Mineradio HTTP backend (standalone or embedded in Tauri).
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub root_dir: PathBuf,
    pub public_dir: PathBuf,
    pub beatmap_cache_dir: PathBuf,
    pub cuefield_feedback_file: PathBuf,
    pub listen_sync_file: PathBuf,
    pub app_version_override: Option<String>,
    pub ffmpeg_path: Option<String>,
}

impl ServerConfig {
    /// Builds server configuration from process environment variables matching `server.js`.
    pub fn from_env() -> Self {
        let root_dir = resolve_default_root_dir();
        let public_dir = std::env::var("MINERADIO_PUBLIC_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root_dir.join("public"));
        let beatmap_cache_dir = std::env::var("MINERADIO_BEAT_CACHE_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"D:\MineradioCache\beatmaps"));
        let cuefield_feedback_file = std::env::var("CUEFIELD_FEEDBACK_FILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root_dir.join("data").join("cuefield-feedback.jsonl"));
        let listen_sync_file = std::env::var("MINERADIO_LISTEN_SYNC_FILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root_dir.join("data").join("listen-sync-journal.json"));
        let host = std::env::var("HOST")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "0.0.0.0".to_string());
        let port = std::env::var("PORT")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(3000);
        let app_version_override = std::env::var("MINERADIO_VERSION")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let ffmpeg_path = std::env::var("MINERADIO_FFMPEG_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("FFMPEG_PATH")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });

        Self {
            host,
            port,
            root_dir,
            public_dir,
            beatmap_cache_dir,
            cuefield_feedback_file,
            listen_sync_file,
            app_version_override,
            ffmpeg_path,
        }
    }
}

fn resolve_default_root_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("MINERADIO_ROOT_DIR")
        && !explicit.trim().is_empty()
    {
        return PathBuf::from(explicit);
    }
    if let Ok(cwd) = std::env::current_dir()
        && cwd.join("public").is_dir()
    {
        return cwd;
    }
    if let Some(repo) = option_env!("RUST_ANYTHING_REPO") {
        let p = PathBuf::from(repo);
        if p.join("public").is_dir() {
            return p;
        }
    }
    let manifest_parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    if manifest_parent.join("public").is_dir() {
        return std::fs::canonicalize(&manifest_parent).unwrap_or(manifest_parent);
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[derive(Debug, Clone)]
pub struct PackageInfo {
    pub name: String,
    pub product_name: String,
    pub version: String,
    pub update_provider: String,
}

impl PackageInfo {
    pub fn load(root_dir: &Path, version_override: Option<&str>) -> Self {
        let pkg_path = root_dir.join("package.json");
        let parsed: Value = std::fs::read_to_string(pkg_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or(Value::Null);
        let name = parsed
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("mineradio")
            .to_string();
        let product_name = parsed
            .get("productName")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Mineradio")
            .to_string();
        let version = version_override
            .map(str::to_string)
            .or_else(|| {
                parsed
                    .get("version")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "2.2.0".to_string());
        let update_provider = parsed
            .get("mineradio")
            .and_then(|m| m.get("update"))
            .and_then(|u| u.get("provider"))
            .and_then(|p| p.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("none")
            .to_string();
        Self {
            name,
            product_name,
            version,
            update_provider,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListenSyncEntry {
    pub provider: String,
    #[serde(rename = "songId")]
    pub song_id: String,
    #[serde(rename = "listenMs")]
    pub listen_ms: u64,
    #[serde(rename = "durationMs")]
    pub duration_ms: u64,
    #[serde(rename = "submittedAt")]
    pub submitted_at: u64,
    #[serde(rename = "accountDurationSync")]
    pub account_duration_sync: String,
    #[serde(rename = "historySynced")]
    pub history_synced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListenSyncJournal {
    pub version: u32,
    pub entries: IndexMap<String, ListenSyncEntry>,
}

impl Default for ListenSyncJournal {
    fn default() -> Self {
        Self {
            version: 1,
            entries: IndexMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiscoverHomeCache {
    pub data: Value,
    pub expires_at: Instant,
}

#[derive(Debug, Default)]
pub struct HlsAudioCache {
    pub entries: HashMap<String, Vec<u8>>,
    pub order: VecDeque<String>,
    pub total_bytes: usize,
}

#[derive(Debug, Default)]
pub struct HlsProxySession {
    pub blocked_error: Option<String>,
    pub url_map: HashMap<String, String>,
    pub next_id: u64,
}

#[derive(Debug, Clone)]
pub struct IndexModuleBundle {
    pub bytes: Vec<u8>,
    pub etag: String,
    pub mtime_max_ms: u128,
    pub checked_at: Instant,
}

#[derive(Debug, Default)]
pub struct BundleCacheState {
    pub module_paths: Option<Vec<PathBuf>>,
    pub cached: Option<IndexModuleBundle>,
}

pub type HlsInflightMap = HashMap<String, broadcast::Sender<Result<Vec<u8>, String>>>;

/// Shared runtime state across all routes and embedded instances.
pub struct AppState {
    pub config: ServerConfig,
    pub package: PackageInfo,
    pub registry: ProviderRegistry,
    pub spotify: SpotifyClient,
    pub http_no_redirect: reqwest::Client,
    pub http_default: reqwest::Client,
    pub listen_journal: Mutex<ListenSyncJournal>,
    pub discover_home_cache: Mutex<Option<DiscoverHomeCache>>,
    pub hls_cache: Mutex<HlsAudioCache>,
    pub hls_inflight: Mutex<HlsInflightMap>,
    pub hls_sessions: Mutex<HashMap<String, Arc<Mutex<HlsProxySession>>>>,
    pub hls_proxy_origin: OnceCell<String>,
    pub bundle_cache: Mutex<BundleCacheState>,
}

impl AppState {
    pub fn build(config: ServerConfig) -> Result<Self, String> {
        let package = PackageInfo::load(&config.root_dir, config.app_version_override.as_deref());
        let registry = ProviderRegistry::new()?;
        let spotify = SpotifyClient::new().map_err(|e| e.message.clone())?;
        let http_no_redirect = reqwest::Client::builder()
            .redirect(Policy::none())
            .build()
            .map_err(|e| format!("Failed to build HTTP proxy client: {e}"))?;
        let http_default = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {e}"))?;
        let journal = load_listen_sync_journal(&config.listen_sync_file);
        Ok(Self {
            config,
            package,
            registry,
            spotify,
            http_no_redirect,
            http_default,
            listen_journal: Mutex::new(journal),
            discover_home_cache: Mutex::new(None),
            hls_cache: Mutex::new(HlsAudioCache::default()),
            hls_inflight: Mutex::new(HashMap::new()),
            hls_sessions: Mutex::new(HashMap::new()),
            hls_proxy_origin: OnceCell::new(),
            bundle_cache: Mutex::new(BundleCacheState::default()),
        })
    }
}

fn load_listen_sync_journal(path: &Path) -> ListenSyncJournal {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return ListenSyncJournal::default();
    };
    serde_json::from_str::<ListenSyncJournal>(&raw).unwrap_or_default()
}

static GLOBAL_STATE: OnceLock<RwLock<Option<Arc<AppState>>>> = OnceLock::new();

fn state_slot() -> &'static RwLock<Option<Arc<AppState>>> {
    GLOBAL_STATE.get_or_init(|| RwLock::new(None))
}

/// Sets the active global state (used at startup for standalone and embedded servers).
pub fn set_global_state(state: Arc<AppState>) {
    if let Ok(mut guard) = state_slot().write() {
        *guard = Some(state);
    }
}

/// Returns the active global state, lazily initializing from environment if needed.
pub fn global_state() -> Result<Arc<AppState>, String> {
    if let Ok(guard) = state_slot().read()
        && let Some(existing) = guard.as_ref()
    {
        return Ok(Arc::clone(existing));
    }
    let created = Arc::new(AppState::build(ServerConfig::from_env())?);
    if let Ok(mut guard) = state_slot().write() {
        if let Some(existing) = guard.as_ref() {
            return Ok(Arc::clone(existing));
        }
        *guard = Some(Arc::clone(&created));
    }
    Ok(created)
}
