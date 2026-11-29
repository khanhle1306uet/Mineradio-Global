//! The Rust port of `spotify-api.js`.
//!
//! Pure-Rust Spotify Web API + PKCE OAuth client with token/config persistence,
//! singleflight refresh locking, bounded 429/5xx retries, and `rustls-tls` HTTP.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;
use url::Url;

use crate::js;

pub const DEFAULT_SPOTIFY_REDIRECT_URI: &str = "http://127.0.0.1:43879/callback";
pub const DEFAULT_SPOTIFY_SCOPES: &[&str] = &[
    "user-read-private",
    "playlist-read-private",
    "playlist-read-collaborative",
    "user-library-read",
    "user-library-modify",
    "user-top-read",
    "playlist-modify-private",
    "playlist-modify-public",
];
pub const SPOTIFY_LIKED_PLAYLIST_ID: &str = "spotify-liked";
pub const SPOTIFY_UA: &str = "Mineradio/2.1.0 (Spotify Web API bridge)";
pub const SPOTIFY_SEARCH_LIMIT_MAX: f64 = 10.0;
pub const SPOTIFY_PLAYLIST_PAGE_LIMIT: f64 = 50.0;
const SPOTIFY_PROFILE_CACHE_TTL_MS: i64 = 60_000;
const SPOTIFY_SEARCH_CACHE_TTL_MS: i64 = 120_000;
const SPOTIFY_SHORT_RATE_LIMIT_WAIT_MAX_MS: u64 = 5000;
const SPOTIFY_TRANSIENT_RETRY_DELAYS_MS: [u64; 2] = [320, 900];

static RE_WHITESPACE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s+").ok());
static RE_CLIENT_ID: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9]{16,128}$").ok());
static RE_SCOPE_SPLIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[\s,;]+").ok());
static RE_SCOPE_ERR: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)scope|permission|insufficient").ok());
static RE_TRANSIENT_ERR: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i-u)SPOTIFY_REQUEST_TIMEOUT|ECONNRESET|ECONNREFUSED|EAI_AGAIN|ENETUNREACH|ETIMEDOUT",
    )
    .ok()
});
static RE_FULL_URI: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i-u:^spotify:(?:track|album|playlist|episode|show|audiobook|artist|user):)[^:]+$",
    )
    .ok()
});
static RE_URI_PREFIX: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)^spotify:(?:track|album|playlist):").ok());
static RE_ENTITY_TYPE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(?:track|album|playlist|episode|show|audiobook|artist|user)$").ok()
});
static RE_SPOTIFY_PREFIX: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i-u)^spotify:").ok());

static DEFAULT_HTTP_CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_millis(12_000))
        .build()
        .map_err(|e| format!("SPOTIFY_CLIENT_INIT: {e}"))
});

#[derive(Default, Clone)]
struct ClientTokenCache {
    token: String,
    expires_at: i64,
}

#[derive(Default, Clone)]
struct ProfileCache {
    value: Option<Value>,
    at: i64,
}

static CLIENT_TOKEN_CACHE: LazyLock<Mutex<ClientTokenCache>> =
    LazyLock::new(|| Mutex::new(ClientTokenCache::default()));
static PROFILE_CACHE: LazyLock<Mutex<ProfileCache>> =
    LazyLock::new(|| Mutex::new(ProfileCache::default()));
static SEARCH_CACHE: LazyLock<Mutex<IndexMap<String, (i64, Value)>>> =
    LazyLock::new(|| Mutex::new(IndexMap::new()));
static CLIENT_REFRESH_LOCK: LazyLock<AsyncMutex<()>> = LazyLock::new(|| AsyncMutex::new(()));
static USER_REFRESH_LOCK: LazyLock<AsyncMutex<()>> = LazyLock::new(|| AsyncMutex::new(()));
static PROFILE_FETCH_LOCK: LazyLock<AsyncMutex<()>> = LazyLock::new(|| AsyncMutex::new(()));

/// Fields inside a boxed [`SpotifyError`].
#[derive(Debug, Clone)]
pub struct SpotifyErrorData {
    pub code: String,
    pub message: String,
    pub status_code: u16,
    pub body: String,
    pub retry_after: String,
    pub retry_after_ms: u64,
    pub reauth_required: bool,
    pub missing_scopes: Vec<String>,
}

/// Structured error returned by Spotify client operations (boxed to keep `Result` small).
#[derive(Debug, Clone)]
pub struct SpotifyError(Box<SpotifyErrorData>);

impl std::ops::Deref for SpotifyError {
    type Target = SpotifyErrorData;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SpotifyError {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl SpotifyError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self(Box::new(SpotifyErrorData {
            code: code.to_string(),
            message: message.into(),
            status_code: 0,
            body: String::new(),
            retry_after: String::new(),
            retry_after_ms: 0,
            reauth_required: false,
            missing_scopes: Vec::new(),
        }))
    }
}

impl std::fmt::Display for SpotifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.message)
    }
}

impl From<SpotifyError> for String {
    fn from(err: SpotifyError) -> Self {
        err.0.message
    }
}

/// Configurable Spotify API & OAuth client for `rust/app`, `providers-registry-rs`, and tests.
#[derive(Clone)]
pub struct SpotifyClient {
    http: reqwest::Client,
    accounts_base: Option<String>,
    api_base: Option<String>,
    config_file: Option<String>,
    token_file: Option<String>,
    client_id_override: Option<String>,
}

impl SpotifyClient {
    /// Creates a production client using `reqwest` (`rustls-tls`) and env-configured endpoints.
    pub fn new() -> Result<Self, SpotifyError> {
        let http = DEFAULT_HTTP_CLIENT
            .as_ref()
            .map_err(|e| SpotifyError::new("SPOTIFY_CLIENT_INIT", e.clone()))?
            .clone();
        Ok(Self {
            http,
            accounts_base: None,
            api_base: None,
            config_file: None,
            token_file: None,
            client_id_override: None,
        })
    }

    /// Creates a client with explicit `accounts_base` and `api_base` URLs (useful for mock HTTP tests).
    pub fn with_bases(
        accounts_base: impl Into<String>,
        api_base: impl Into<String>,
    ) -> Result<Self, SpotifyError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_millis(12_000))
            .build()
            .map_err(|e| SpotifyError::new("SPOTIFY_CLIENT_INIT", e.to_string()))?;
        Ok(Self {
            http,
            accounts_base: Some(accounts_base.into().trim_end_matches('/').to_string()),
            api_base: Some(api_base.into().trim_end_matches('/').to_string()),
            config_file: None,
            token_file: None,
            client_id_override: None,
        })
    }

    /// Overrides the credential config file, token file, and client ID for isolated instances.
    pub fn with_overrides(
        mut self,
        config_file: impl Into<String>,
        token_file: impl Into<String>,
        client_id: impl Into<String>,
    ) -> Self {
        self.config_file = Some(config_file.into());
        self.token_file = Some(token_file.into());
        self.client_id_override = Some(client_id.into());
        self
    }

    fn token_file(&self) -> String {
        self.token_file
            .clone()
            .unwrap_or_else(get_spotify_token_file)
    }

    fn config_file(&self) -> String {
        self.config_file
            .clone()
            .unwrap_or_else(get_spotify_config_file)
    }

    fn oauth_config(&self) -> OAuthConfig {
        let mut cfg = get_oauth_config_struct_with_file(self.config_file.as_deref());
        if let Some(ref cid) = self.client_id_override
            && !cid.is_empty()
        {
            cfg.client_id = cid.clone();
            cfg.client_id_valid = spotify_client_id_looks_valid(cid);
            cfg.missing.retain(|m| m != "SPOTIFY_CLIENT_ID");
            cfg.configured = cfg.missing.is_empty() && cfg.client_id_valid && cfg.redirect_check.ok;
        }
        cfg
    }

    fn read_token(&self) -> StoredToken {
        read_stored_spotify_token_at(&self.token_file())
    }

    fn save_token(&self, payload: &Value) -> Result<Value, SpotifyError> {
        save_spotify_oauth_token_at(payload, &self.token_file())
    }

    fn clear_token(&self) -> Result<Value, SpotifyError> {
        clear_spotify_token_at(&self.token_file())
    }

    fn invalidate_access_token(&self) {
        invalidate_spotify_access_token_at(&self.token_file());
    }

    fn config_value(&self) -> Result<Value, String> {
        get_spotify_config_with(&self.oauth_config(), &self.read_token())
    }

    fn require_scopes(&self, required: &[&str]) -> Result<(), SpotifyError> {
        require_spotify_scopes_at(required, &self.token_file())
    }

    pub fn save_config(&self, input: Value) -> Result<Value, String> {
        save_spotify_config_at(input, &self.config_file())
    }

    fn accounts_base(&self) -> String {
        if let Some(b) = &self.accounts_base {
            return b.clone();
        }
        std::env::var("SPOTIFY_ACCOUNTS_BASE")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "https://accounts.spotify.com".to_string())
    }

    fn api_base(&self) -> String {
        if let Some(b) = &self.api_base {
            return b.clone();
        }
        std::env::var("SPOTIFY_API_BASE")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "https://api.spotify.com/v1".to_string())
    }

    fn spotify_url(
        &self,
        pathname: &str,
        params: &[(&str, String)],
    ) -> Result<String, SpotifyError> {
        let clean = pathname.trim_start_matches('/');
        let base = format!("{}/", self.api_base());
        let mut url = Url::parse(&base)
            .and_then(|b| b.join(clean))
            .map_err(|e| SpotifyError::new("SPOTIFY_URL_INVALID", e.to_string()))?;
        {
            let mut qp = url.query_pairs_mut();
            for (k, v) in params {
                if !v.is_empty() {
                    qp.append_pair(k, v);
                }
            }
        }
        Ok(url.to_string())
    }

    async fn request_text(
        &self,
        target_url: &str,
        method: reqwest::Method,
        headers: Vec<(&str, String)>,
        body: Option<String>,
        timeout_ms: u64,
    ) -> Result<String, SpotifyError> {
        let mut req = self
            .http
            .request(method, target_url)
            .timeout(Duration::from_millis(timeout_ms.max(1)))
            .header(reqwest::header::USER_AGENT, SPOTIFY_UA);
        for (k, v) in headers {
            req = req.header(k, v);
        }
        if let Some(b) = body {
            req = req.body(b);
        }
        let res = req.send().await.map_err(|e| {
            if e.is_timeout() {
                SpotifyError::new("SPOTIFY_REQUEST_TIMEOUT", "SPOTIFY_REQUEST_TIMEOUT")
            } else {
                SpotifyError::new("SPOTIFY_NETWORK_ERROR", e.to_string())
            }
        })?;
        let status = res.status().as_u16();
        let retry_after = res
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let text = res
            .text()
            .await
            .map_err(|e| SpotifyError::new("SPOTIFY_NETWORK_ERROR", e.to_string()))?;
        if (200..300).contains(&status) {
            return Ok(text);
        }
        let mut err = SpotifyError::new(
            &format!("SPOTIFY_HTTP_{status}"),
            format!("SPOTIFY_HTTP_{status}"),
        );
        err.status_code = status;
        err.body = text;
        err.retry_after = retry_after;
        Err(err)
    }

    async fn request_json(
        &self,
        target_url: &str,
        method: reqwest::Method,
        headers: Vec<(&str, String)>,
        body: Option<String>,
        timeout_ms: u64,
    ) -> Result<Value, SpotifyError> {
        let text = self
            .request_text(target_url, method, headers, body, timeout_ms)
            .await?;
        if text.is_empty() {
            return Ok(Value::Object(serde_json::Map::new()));
        }
        serde_json::from_str(&text).map_err(|e| {
            SpotifyError::new(
                "SPOTIFY_JSON_PARSE_FAILED",
                format!("SPOTIFY_JSON_PARSE_FAILED: {e}"),
            )
        })
    }

    async fn request_spotify_token(
        &self,
        body_params: Vec<(&str, String)>,
        use_client_secret: bool,
    ) -> Result<Value, SpotifyError> {
        let cfg = self.oauth_config();
        if cfg.client_id.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_CLIENT_ID_REQUIRED",
                "SPOTIFY_CLIENT_ID_REQUIRED",
            ));
        }
        let body = {
            let mut form = url::form_urlencoded::Serializer::new(String::new());
            form.append_pair("client_id", &cfg.client_id);
            for (k, v) in body_params {
                form.append_pair(k, &v);
            }
            form.finish()
        };
        let mut headers = vec![
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_string(),
            ),
            ("Accept", "application/json".to_string()),
        ];
        if use_client_secret && !cfg.client_secret.is_empty() {
            let raw = format!("{}:{}", cfg.client_id, cfg.client_secret);
            let encoded = base64::engine::general_purpose::STANDARD.encode(raw.as_bytes());
            headers.push(("Authorization", format!("Basic {encoded}")));
        }
        let token_url = format!("{}/api/token", self.accounts_base());
        self.request_json(&token_url, reqwest::Method::POST, headers, Some(body), 9000)
            .await
    }

    async fn get_client_credentials_access_token(&self) -> Result<String, SpotifyError> {
        let cfg = self.oauth_config();
        if cfg.client_id.is_empty() || cfg.client_secret.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_CREDENTIALS_REQUIRED",
                "SPOTIFY_CREDENTIALS_REQUIRED",
            ));
        }
        {
            let guard = CLIENT_TOKEN_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.token.is_empty() && now_ms() < guard.expires_at - 30_000 {
                return Ok(guard.token.clone());
            }
        }
        let _refresh_guard = CLIENT_REFRESH_LOCK.lock().await;
        {
            let guard = CLIENT_TOKEN_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.token.is_empty() && now_ms() < guard.expires_at - 30_000 {
                return Ok(guard.token.clone());
            }
        }
        let json = self
            .request_spotify_token(vec![("grant_type", "client_credentials".into())], true)
            .await?;
        let token = normalize_text(json.get("access_token").unwrap_or(&Value::Null));
        if token.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_TOKEN_MISSING",
                "SPOTIFY_TOKEN_MISSING",
            ));
        }
        let expires_in = json
            .get("expires_in")
            .map(js_number)
            .filter(|n| n.is_finite() && *n > 0.0)
            .unwrap_or(3600.0)
            .max(60.0) as i64;
        let mut guard = CLIENT_TOKEN_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        guard.token = token.clone();
        guard.expires_at = now_ms() + expires_in * 1000;
        Ok(token)
    }

    async fn refresh_user_token(&self) -> Result<StoredToken, SpotifyError> {
        let _lock = USER_REFRESH_LOCK.lock().await;
        let stored = self.read_token();
        if !stored.access_token.is_empty() && now_ms() < stored.expires_at - 30_000 {
            return Ok(stored);
        }
        if stored.refresh_token.is_empty() {
            let mut err = SpotifyError::new(
                "SPOTIFY_REFRESH_TOKEN_MISSING",
                "SPOTIFY_REFRESH_TOKEN_MISSING",
            );
            err.reauth_required = true;
            return Err(err);
        }
        let res = self
            .request_spotify_token(
                vec![
                    ("grant_type", "refresh_token".into()),
                    ("refresh_token", stored.refresh_token.clone()),
                ],
                false,
            )
            .await;
        let json = match res {
            Ok(v) => v,
            Err(mut err) => {
                if spotify_invalid_grant(&err) {
                    let _ = self.clear_token();
                    err.code = "SPOTIFY_REAUTH_REQUIRED".to_string();
                    err.reauth_required = true;
                }
                return Err(err);
            }
        };
        let token = normalize_text(json.get("access_token").unwrap_or(&Value::Null));
        if token.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_TOKEN_MISSING",
                "SPOTIFY_TOKEN_MISSING",
            ));
        }
        let mut merged = json.as_object().cloned().unwrap_or_default();
        if !js_is_truthy(merged.get("refresh_token").unwrap_or(&Value::Null)) {
            merged.insert("refresh_token".into(), Value::String(stored.refresh_token));
        }
        if !js_is_truthy(merged.get("scope").unwrap_or(&Value::Null)) {
            merged.insert("scope".into(), Value::String(stored.scope));
        }
        merged.insert("authorizedAt".into(), Value::from(stored.authorized_at));
        self.save_token(&Value::Object(merged))?;
        Ok(self.read_token())
    }

    /// Returns a valid user access token, refreshing via singleflight lock if expired.
    pub async fn get_user_access_token(&self) -> Result<String, SpotifyError> {
        let stored = self.read_token();
        if !stored.access_token.is_empty() && now_ms() < stored.expires_at - 30_000 {
            return Ok(stored.access_token);
        }
        let refreshed = self.refresh_user_token().await?;
        if refreshed.access_token.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_TOKEN_MISSING",
                "SPOTIFY_TOKEN_MISSING",
            ));
        }
        Ok(refreshed.access_token)
    }

    async fn get_api_access_token(&self, prefer_user: bool) -> Result<String, SpotifyError> {
        if prefer_user {
            let stored = self.read_token();
            if !stored.access_token.is_empty() || !stored.refresh_token.is_empty() {
                match self.get_user_access_token().await {
                    Ok(tok) => return Ok(tok),
                    Err(err) => {
                        let cfg = self.oauth_config();
                        if cfg.client_id.is_empty() || cfg.client_secret.is_empty() {
                            return Err(err);
                        }
                    }
                }
            }
        }
        self.get_client_credentials_access_token().await
    }

    /// Executes an authenticated GET request against the Spotify Web API with 401/429/5xx retries.
    pub async fn spotify_get(
        &self,
        pathname: &str,
        params: &[(&str, String)],
        user_only: bool,
        prefer_user: bool,
        timeout_ms: u64,
    ) -> Result<Value, SpotifyError> {
        let effective_prefer = user_only || prefer_user;
        let mut token = if user_only {
            self.get_user_access_token().await?
        } else {
            self.get_api_access_token(effective_prefer).await?
        };
        let mut auth_retried = false;
        let mut transient_attempt = 0usize;
        let url = self.spotify_url(pathname, params)?;

        loop {
            let headers = vec![
                ("Authorization", format!("Bearer {token}")),
                ("Accept", "application/json".to_string()),
            ];
            match self
                .request_json(&url, reqwest::Method::GET, headers, None, timeout_ms)
                .await
            {
                Ok(v) => return Ok(v),
                Err(mut err) => {
                    if err.status_code == 401 && !auth_retried {
                        auth_retried = true;
                        let stored = self.read_token();
                        if user_only
                            || (effective_prefer
                                && (!stored.access_token.is_empty()
                                    || !stored.refresh_token.is_empty()))
                        {
                            self.invalidate_access_token();
                            token = self.get_user_access_token().await?;
                        } else {
                            if let Ok(mut g) = CLIENT_TOKEN_CACHE.lock() {
                                g.token.clear();
                                g.expires_at = 0;
                            }
                            token = self.get_client_credentials_access_token().await?;
                        }
                        continue;
                    }
                    if err.status_code == 429 {
                        let wait_ms = spotify_retry_after_ms(&err);
                        err.retry_after_ms = wait_ms;
                        if transient_attempt == 0
                            && wait_ms > 0
                            && wait_ms <= SPOTIFY_SHORT_RATE_LIMIT_WAIT_MAX_MS
                        {
                            transient_attempt += 1;
                            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                            continue;
                        }
                    } else if transient_attempt < SPOTIFY_TRANSIENT_RETRY_DELAYS_MS.len()
                        && spotify_transient_error(&err)
                    {
                        let wait_ms = SPOTIFY_TRANSIENT_RETRY_DELAYS_MS[transient_attempt];
                        transient_attempt += 1;
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }

    async fn spotify_user_request(
        &self,
        pathname: &str,
        method: reqwest::Method,
        params: &[(&str, String)],
        payload: Option<&Value>,
        timeout_ms: u64,
    ) -> Result<Value, SpotifyError> {
        let mut token = self.get_user_access_token().await?;
        let mut auth_retried = false;
        let mut transient_attempt = 0usize;
        let url = self.spotify_url(pathname, params)?;
        let body = payload.map(|p| serde_json::to_string(p).unwrap_or_default());

        loop {
            let mut headers = vec![
                ("Authorization", format!("Bearer {token}")),
                ("Accept", "application/json".to_string()),
            ];
            if let Some(ref b) = body {
                headers.push(("Content-Type", "application/json".to_string()));
                headers.push(("Content-Length", b.len().to_string()));
            }
            match self
                .request_json(&url, method.clone(), headers, body.clone(), timeout_ms)
                .await
            {
                Ok(v) => return Ok(v),
                Err(mut err) => {
                    if err.status_code == 401 && !auth_retried {
                        auth_retried = true;
                        self.invalidate_access_token();
                        token = self.get_user_access_token().await?;
                        continue;
                    }
                    if err.status_code == 429 {
                        let wait_ms = spotify_retry_after_ms(&err);
                        err.retry_after_ms = wait_ms;
                        if transient_attempt == 0
                            && wait_ms > 0
                            && wait_ms <= SPOTIFY_SHORT_RATE_LIMIT_WAIT_MAX_MS
                        {
                            transient_attempt += 1;
                            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                            continue;
                        }
                    } else if transient_attempt < SPOTIFY_TRANSIENT_RETRY_DELAYS_MS.len()
                        && spotify_transient_error(&err)
                    {
                        let wait_ms = SPOTIFY_TRANSIENT_RETRY_DELAYS_MS[transient_attempt];
                        transient_attempt += 1;
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }

    pub async fn get_profile(&self, force: bool, timeout_ms: u64) -> Result<Value, SpotifyError> {
        if !force {
            let guard = PROFILE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref v) = guard.value
                && now_ms() - guard.at < SPOTIFY_PROFILE_CACHE_TTL_MS
            {
                return Ok(v.clone());
            }
        }
        let _lock = PROFILE_FETCH_LOCK.lock().await;
        if !force {
            let guard = PROFILE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref v) = guard.value
                && now_ms() - guard.at < SPOTIFY_PROFILE_CACHE_TTL_MS
            {
                return Ok(v.clone());
            }
        }
        let profile = self.spotify_get("/me", &[], true, true, timeout_ms).await?;
        let mut guard = PROFILE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        guard.value = Some(profile.clone());
        guard.at = now_ms();
        Ok(profile)
    }

    pub async fn exchange_oauth_code(&self, options: &Value) -> Result<Value, SpotifyError> {
        let cfg = self.oauth_config();
        if !cfg.configured {
            return Err(SpotifyError::new(
                "SPOTIFY_OAUTH_NOT_CONFIGURED",
                "SPOTIFY_OAUTH_NOT_CONFIGURED",
            ));
        }
        let code = normalize_text(options.get("code").unwrap_or(&Value::Null));
        let verifier = normalize_text(
            first_truthy_value(&[options.get("codeVerifier"), options.get("code_verifier")])
                .unwrap_or(&Value::Null),
        );
        if code.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_OAUTH_CODE_MISSING",
                "SPOTIFY_OAUTH_CODE_MISSING",
            ));
        }
        if verifier.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_PKCE_VERIFIER_MISSING",
                "SPOTIFY_PKCE_VERIFIER_MISSING",
            ));
        }
        let redirect_uri = {
            let r = normalize_text(options.get("redirectUri").unwrap_or(&Value::Null));
            if r.is_empty() { cfg.redirect_uri } else { r }
        };
        let json = self
            .request_spotify_token(
                vec![
                    ("grant_type", "authorization_code".into()),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                    ("code_verifier", verifier),
                ],
                false,
            )
            .await?;
        let mut merged = json.as_object().cloned().unwrap_or_default();
        merged.insert("newAuthorization".into(), Value::Bool(true));
        self.save_token(&Value::Object(merged))?;
        self.handle_status().await
    }

    pub async fn handle_status(&self) -> Result<Value, SpotifyError> {
        let config_val = self
            .config_value()
            .map_err(|e| SpotifyError::new("SPOTIFY_CONFIG_ERROR", e))?;
        let config_map = value_to_index_map(&config_val);
        let token = self.read_token();
        let mut profile: Option<Value> = None;
        let mut profile_error = String::new();
        let mut profile_error_detail: Option<IndexMap<String, Value>> = None;
        let mut logged_in = false;
        if !token.access_token.is_empty() || !token.refresh_token.is_empty() {
            match self.get_profile(false, 9000).await {
                Ok(p) => {
                    profile = Some(p);
                    logged_in = true;
                }
                Err(err) => {
                    profile_error = if err.message.is_empty() {
                        "SPOTIFY_PROFILE_FAILED".to_string()
                    } else {
                        err.message.clone()
                    };
                    profile_error_detail = Some(spotify_error_details_map(&err));
                }
            }
        }
        let current_token = self.read_token();
        let token_scopes = normalize_scopes(&Value::String(current_token.scope.clone()));
        let missing_write_scopes: Vec<Value> = [
            "user-library-modify",
            "playlist-modify-private",
            "playlist-modify-public",
        ]
        .iter()
        .filter(|s| !token_scopes.iter().any(|ts| ts == *s))
        .map(|s| Value::String((*s).to_string()))
        .collect();
        let normalized = normalize_spotify_profile_map(profile.as_ref().unwrap_or(&Value::Null));

        let mut out = config_map.clone();
        for (k, v) in normalized {
            out.insert(k, v);
        }
        let was_configured = out
            .get("configured")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let client_creds_ok = out
            .get("clientCredentialsConfigured")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let base_msg = out
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut caps = out
            .get("capabilities")
            .map(value_to_index_map)
            .unwrap_or_default();
        caps.insert("search".into(), Value::Bool(client_creds_ok || logged_in));
        caps.insert("metadata".into(), Value::Bool(client_creds_ok || logged_in));
        caps.insert("userPlaylists".into(), Value::Bool(logged_in));
        caps.insert("likedTracks".into(), Value::Bool(logged_in));
        caps.insert(
            "likeWrite".into(),
            Value::Bool(logged_in && token_scopes.iter().any(|s| s == "user-library-modify")),
        );
        caps.insert(
            "playlistWrite".into(),
            Value::Bool(
                logged_in
                    && (token_scopes.iter().any(|s| s == "playlist-modify-private")
                        || token_scopes.iter().any(|s| s == "playlist-modify-public")),
            ),
        );
        caps.insert("lyric".into(), Value::Bool(false));
        caps.insert("playableUrl".into(), Value::Bool(false));

        let has_token =
            !current_token.access_token.is_empty() || !current_token.refresh_token.is_empty();
        let token_ready =
            !current_token.access_token.is_empty() && now_ms() < current_token.expires_at - 30_000;
        let reauth_req = profile_error_detail
            .as_ref()
            .and_then(|d| d.get("reauthRequired"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let err_str = profile_error_detail
            .as_ref()
            .and_then(|d| d.get("error"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or(profile_error);
        let err_msg = profile_error_detail
            .as_ref()
            .and_then(|d| d.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        out.insert("clientSecret".into(), Value::String(String::new()));
        out.insert("loggedIn".into(), Value::Bool(logged_in));
        out.insert(
            "configured".into(),
            Value::Bool(was_configured || logged_in),
        );
        out.insert("profileReady".into(), Value::Bool(logged_in));
        out.insert("tokenConfigured".into(), Value::Bool(has_token));
        out.insert("tokenReady".into(), Value::Bool(token_ready));
        out.insert(
            "authorizedAt".into(),
            Value::from(current_token.authorized_at),
        );
        out.insert("stale".into(), Value::Bool(!logged_in && has_token));
        out.insert("reauthRequired".into(), Value::Bool(reauth_req));
        out.insert("error".into(), Value::String(err_str));
        out.insert("errorMessage".into(), Value::String(err_msg));
        out.insert("capabilities".into(), map_to_value(caps));
        let account_write_ready = logged_in && missing_write_scopes.is_empty();
        let message = if logged_in {
            if !missing_write_scopes.is_empty() {
                "Đã kết nối Spotify; hãy ủy quyền lại một lần để bật quyền lưu bài hát yêu thích và playlist. Khi phát vẫn tự động chuyển nguồn.".to_string()
            } else {
                "Đã lưu phiên đăng nhập Spotify, có thể đồng bộ gói tài khoản, bài yêu thích và playlist; khi phát vẫn tự động chuyển nguồn.".to_string()
            }
        } else {
            base_msg
        };
        out.insert(
            "missingWriteScopes".into(),
            Value::Array(missing_write_scopes),
        );
        out.insert("accountWriteReady".into(), Value::Bool(account_write_ready));
        out.insert("message".into(), Value::String(message));
        Ok(map_to_value(out))
    }

    pub async fn handle_setup_diagnostics(&self) -> Result<Value, SpotifyError> {
        let config = self
            .config_value()
            .map_err(|e| SpotifyError::new("SPOTIFY_CONFIG_ERROR", e))?;
        let token = self.read_token();
        let token_scopes = normalize_scopes(&Value::String(token.scope.clone()));
        let mut checks: Vec<Value> = Vec::new();
        let push_check = |checks: &mut Vec<Value>,
                          id: &str,
                          ok: bool,
                          title: &str,
                          message: &str,
                          extra: Option<IndexMap<String, Value>>| {
            let mut m = IndexMap::new();
            m.insert("id".into(), Value::String(id.into()));
            m.insert("ok".into(), Value::Bool(ok));
            m.insert("title".into(), Value::String(title.into()));
            m.insert("message".into(), Value::String(normalize_text_str(message)));
            if let Some(ext) = extra {
                for (k, v) in ext {
                    m.insert(k, v);
                }
            }
            checks.push(map_to_value(m));
        };

        let client_id = config.get("clientId").and_then(Value::as_str).unwrap_or("");
        let client_id_valid = config
            .get("clientIdValid")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let redirect_valid = config
            .get("redirectValid")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let redirect_uri = config
            .get("redirectUri")
            .and_then(Value::as_str)
            .unwrap_or("");
        let oauth_configured = config
            .get("oauthConfigured")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let market = config.get("market").and_then(Value::as_str).unwrap_or("US");

        push_check(
            &mut checks,
            "client",
            !client_id.is_empty() && client_id_valid,
            "Client ID",
            if !client_id.is_empty() && client_id_valid {
                "Định dạng Client ID hợp lệ và đã được lưu an toàn trên máy."
            } else {
                "Vui lòng dán Client ID từ Spotify Dashboard."
            },
            None,
        );
        let mut redir_extra = IndexMap::new();
        redir_extra.insert("redirectUri".into(), Value::String(redirect_uri.into()));
        push_check(
            &mut checks,
            "redirect",
            redirect_valid,
            "Địa chỉ callback",
            if redirect_valid {
                "Địa chỉ callback khớp chính xác với quy tắc 127.0.0.1 của Spotify."
            } else {
                "Địa chỉ callback bắt buộc phải dùng đúng địa chỉ 127.0.0.1 do Mineradio hiển thị."
            },
            Some(redir_extra),
        );
        let has_token = !token.access_token.is_empty() || !token.refresh_token.is_empty();
        push_check(
            &mut checks,
            "token",
            has_token,
            "Ủy quyền OAuth",
            if has_token {
                "Đã nhận và lưu ủy quyền người dùng PKCE."
            } else {
                "Chưa nhận được ủy quyền người dùng từ Spotify."
            },
            None,
        );

        let mut profile: Option<Value> = None;
        let mut profile_detail: Option<IndexMap<String, Value>> = None;
        if has_token {
            match self.get_profile(true, 9000).await {
                Ok(p) => {
                    let who = normalize_text(
                        first_truthy_value(&[p.get("display_name"), p.get("id")])
                            .unwrap_or(&Value::Null),
                    );
                    let label = if who.is_empty() {
                        "Người dùng Spotify"
                    } else {
                        &who
                    };
                    push_check(
                        &mut checks,
                        "profile",
                        true,
                        "Xác minh tài khoản",
                        &format!("Đã xác minh qua Spotify /me: {label}."),
                        None,
                    );
                    profile = Some(p);
                }
                Err(err) => {
                    let d = spotify_error_details_map(&err);
                    let msg = d
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    push_check(
                        &mut checks,
                        "profile",
                        false,
                        "Xác minh tài khoản",
                        &msg,
                        Some(d.clone()),
                    );
                    profile_detail = Some(d);
                }
            }
        } else {
            push_check(
                &mut checks,
                "profile",
                false,
                "Xác minh tài khoản",
                "Sau khi hoàn tất ủy quyền OAuth, Mineradio sẽ tự động xác minh.",
                None,
            );
        }

        let required_read_scopes = [
            "user-read-private",
            "user-library-read",
            "playlist-read-private",
        ];
        let missing_read_scopes: Vec<String> = required_read_scopes
            .iter()
            .filter(|s| !token_scopes.iter().any(|ts| ts == *s))
            .map(|s| (*s).to_string())
            .collect();
        let scopes_msg = if profile.is_none() {
            "Đang chờ xác minh tài khoản.".to_string()
        } else if !missing_read_scopes.is_empty() {
            format!(
                "Thiếu quyền: {}, vui lòng ủy quyền lại.",
                missing_read_scopes.join(", ")
            )
        } else {
            "Đã đủ quyền đọc gói tài khoản, bài hát yêu thích và playlist riêng tư.".to_string()
        };
        let mut scope_extra = IndexMap::new();
        scope_extra.insert(
            "missingScopes".into(),
            Value::Array(
                missing_read_scopes
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
        push_check(
            &mut checks,
            "scopes",
            profile.is_some() && missing_read_scopes.is_empty(),
            "Phạm vi quyền",
            &scopes_msg,
            Some(scope_extra),
        );

        let mut library_ready = false;
        let mut playlists_ready = false;
        if profile.is_some() && missing_read_scopes.is_empty() {
            match self
                .spotify_get(
                    "/me/tracks",
                    &[
                        ("limit", "1".into()),
                        ("offset", "0".into()),
                        ("market", market.into()),
                    ],
                    true,
                    true,
                    9000,
                )
                .await
            {
                Ok(_) => {
                    library_ready = true;
                    push_check(
                        &mut checks,
                        "library",
                        true,
                        "Bài hát yêu thích",
                        "API Liked Songs đã thông suốt.",
                        None,
                    );
                }
                Err(err) => {
                    let d = spotify_error_details_map(&err);
                    let msg = d
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    push_check(
                        &mut checks,
                        "library",
                        false,
                        "Bài hát yêu thích",
                        &msg,
                        Some(d),
                    );
                }
            }
            match self
                .spotify_get(
                    "/me/playlists",
                    &[("limit", "1".into()), ("offset", "0".into())],
                    true,
                    true,
                    9000,
                )
                .await
            {
                Ok(_) => {
                    playlists_ready = true;
                    push_check(
                        &mut checks,
                        "playlists",
                        true,
                        "API Playlist",
                        "API playlist cá nhân đã thông suốt.",
                        None,
                    );
                }
                Err(err) => {
                    let d = spotify_error_details_map(&err);
                    let msg = d
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    push_check(
                        &mut checks,
                        "playlists",
                        false,
                        "API Playlist",
                        &msg,
                        Some(d),
                    );
                }
            }
        } else {
            push_check(
                &mut checks,
                "library",
                false,
                "Bài hát yêu thích",
                "Sẽ tự động kiểm tra sau khi xác minh quyền thành công.",
                None,
            );
            push_check(
                &mut checks,
                "playlists",
                false,
                "API Playlist",
                "Sẽ tự động kiểm tra sau khi xác minh quyền thành công.",
                None,
            );
        }

        let ready =
            profile.is_some() && missing_read_scopes.is_empty() && library_ready && playlists_ready;
        let nickname = profile
            .as_ref()
            .and_then(|p| first_truthy_value(&[p.get("display_name"), p.get("id")]))
            .map(normalize_text)
            .unwrap_or_default();
        let product = profile
            .as_ref()
            .and_then(|p| p.get("product"))
            .map(normalize_text)
            .map(|s| s.to_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".to_string());
        let current_step = if !oauth_configured {
            1
        } else if !has_token {
            3
        } else if ready {
            4
        } else {
            3
        };
        let message = if ready {
            "Tài khoản Spotify, bài hát yêu thích và API playlist đều đã sẵn sàng.".to_string()
        } else {
            profile_detail
                .as_ref()
                .and_then(|d| d.get("message"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(
                    "Tiếp tục theo các bước hiện tại, Mineradio sẽ tự động kiểm tra ở mỗi bước.",
                )
                .to_string()
        };

        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("ok".into(), Value::Bool(ready));
        out.insert("ready".into(), Value::Bool(ready));
        out.insert("loggedIn".into(), Value::Bool(profile.is_some()));
        out.insert("configured".into(), Value::Bool(oauth_configured));
        out.insert("clientId".into(), Value::String(client_id.into()));
        out.insert("clientIdValid".into(), Value::Bool(client_id_valid));
        out.insert("redirectUri".into(), Value::String(redirect_uri.into()));
        out.insert("redirectValid".into(), Value::Bool(redirect_valid));
        out.insert("nickname".into(), Value::String(nickname));
        out.insert("product".into(), Value::String(product));
        out.insert("checks".into(), Value::Array(checks));
        out.insert("currentStep".into(), Value::from(current_step));
        out.insert("message".into(), Value::String(message));
        Ok(map_to_value(out))
    }

    pub async fn handle_search(
        &self,
        keywords: &Value,
        limit_val: &Value,
        offset_val: &Value,
    ) -> Result<Value, SpotifyError> {
        let kw = normalize_text(keywords);
        let limit = clamp_num(limit_val, 8.0, 1.0, 20.0);
        let offset = clamp_num(offset_val, 0.0, 0.0, f64::INFINITY);
        let status = self
            .config_value()
            .map_err(|e| SpotifyError::new("SPOTIFY_CONFIG_ERROR", e))?;
        let configured = status
            .get("configured")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let message = status
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if kw.is_empty() {
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("configured".into(), Value::Bool(configured));
            out.insert("songs".into(), Value::Array(vec![]));
            out.insert("message".into(), Value::String(message));
            return Ok(map_to_value(out));
        }
        let can_search = status
            .get("capabilities")
            .and_then(|c| c.get("search"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !can_search {
            let oauth_missing = status.get("oauthMissing").and_then(Value::as_array);
            let missing = oauth_missing
                .filter(|a| !a.is_empty())
                .cloned()
                .or_else(|| status.get("missing").and_then(Value::as_array).cloned())
                .unwrap_or_default();
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("configured".into(), Value::Bool(configured));
            out.insert("songs".into(), Value::Array(vec![]));
            out.insert(
                "error".into(),
                Value::String("SPOTIFY_AUTH_REQUIRED".into()),
            );
            out.insert(
                "reason".into(),
                Value::String("missing_spotify_auth".into()),
            );
            out.insert("message".into(), Value::String(message));
            out.insert("missing".into(), Value::Array(missing));
            return Ok(map_to_value(out));
        }

        let market = status
            .get("market")
            .and_then(Value::as_str)
            .unwrap_or("US")
            .to_string();
        let token_configured = status
            .get("tokenConfigured")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cache_key = format!(
            "{}|{}|{}|{}|{}",
            kw.to_lowercase(),
            js::number_to_string(limit),
            js::number_to_string(offset),
            market,
            if token_configured { "user" } else { "client" }
        );
        {
            let guard = SEARCH_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, val)) = guard.get(&cache_key)
                && now_ms() - *at < SPOTIFY_SEARCH_CACHE_TTL_MS
            {
                return Ok(val.clone());
            }
        }

        let mut pages: Vec<Value> = Vec::new();
        let mut page_offset = offset;
        let mut has_more = false;
        let mut total = 0.0;
        while (pages.len() as f64) < limit {
            let page_limit = SPOTIFY_SEARCH_LIMIT_MAX.min(limit - pages.len() as f64);
            let json = self
                .spotify_get(
                    "/search",
                    &[
                        ("q", kw.clone()),
                        ("type", "track".into()),
                        ("market", market.clone()),
                        ("limit", js::number_to_string(page_limit)),
                        ("offset", js::number_to_string(page_offset)),
                    ],
                    false,
                    true,
                    9000,
                )
                .await?;
            let tracks_obj = json.get("tracks");
            let items = tracks_obj
                .and_then(|t| t.get("items"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let items_len = items.len();
            pages.extend(items);
            if let Some(t) = tracks_obj.and_then(|t| t.get("total")).map(js_number)
                && t.is_finite()
                && t != 0.0
            {
                total = t;
            }
            has_more = tracks_obj
                .and_then(|t| t.get("next"))
                .is_some_and(js_is_truthy);
            if items_len == 0 || !has_more {
                break;
            }
            page_offset += items_len as f64;
        }
        let mapped: Vec<Value> = pages
            .iter()
            .enumerate()
            .filter_map(|(i, item)| map_spotify_track(item, i, &kw))
            .collect();
        let songs: Vec<Value> = dedupe_spotify_songs(mapped)
            .into_iter()
            .take(limit.floor().max(0.0) as usize)
            .collect();
        let msg = if songs.is_empty() {
            "Spotify không trả về kết quả phù hợp."
        } else {
            ""
        };
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("configured".into(), Value::Bool(true));
        out.insert("market".into(), Value::String(market));
        out.insert("songs".into(), Value::Array(songs));
        out.insert("rawCount".into(), Value::from(pages.len() as u64));
        out.insert("total".into(), js::number(total));
        out.insert("offset".into(), js::number(offset));
        out.insert("limit".into(), js::number(limit));
        out.insert("nextOffset".into(), js::number(offset + pages.len() as f64));
        out.insert("hasMore".into(), Value::Bool(has_more));
        out.insert("message".into(), Value::String(msg.into()));
        let val = map_to_value(out);

        let mut guard = SEARCH_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(cache_key, (now_ms(), val.clone()));
        if guard.len() > 80
            && let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
        {
            guard.shift_remove(&oldest_key);
        }
        Ok(val)
    }

    pub async fn handle_recommendations(&self, limit_val: &Value) -> Result<Value, SpotifyError> {
        let limit = clamp_num(limit_val, 10.0, 1.0, SPOTIFY_SEARCH_LIMIT_MAX);
        let status = self
            .config_value()
            .map_err(|e| SpotifyError::new("SPOTIFY_CONFIG_ERROR", e))?;
        let token = self.read_token();
        let scopes = normalize_scopes(&Value::String(token.scope.clone()));
        if token.access_token.is_empty() && token.refresh_token.is_empty() {
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("loggedIn".into(), Value::Bool(false));
            out.insert("songs".into(), Value::Array(vec![]));
            out.insert("mode".into(), Value::String("unavailable".into()));
            out.insert("provenance".into(), Value::String("spotify-web-api".into()));
            out.insert(
                "error".into(),
                Value::String("SPOTIFY_AUTH_REQUIRED".into()),
            );
            out.insert(
                "message".into(),
                Value::String("Kết nối Spotify để hiển thị các bài hát bạn thường nghe.".into()),
            );
            return Ok(map_to_value(out));
        }
        let mut items: Vec<Value> = Vec::new();
        let mut mode = String::new();
        if scopes.iter().any(|s| s == "user-top-read")
            && let Ok(json) = self
                .spotify_get(
                    "/me/top/tracks",
                    &[
                        ("limit", js::number_to_string(limit)),
                        ("offset", "0".into()),
                        ("time_range", "medium_term".into()),
                    ],
                    true,
                    true,
                    9000,
                )
                .await
        {
            items = json
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            mode = "personal-top".to_string();
        }
        if items.is_empty() && scopes.iter().any(|s| s == "user-library-read") {
            let market = status.get("market").and_then(Value::as_str).unwrap_or("US");
            if let Ok(json) = self
                .spotify_get(
                    "/me/tracks",
                    &[
                        ("limit", js::number_to_string(limit)),
                        ("offset", "0".into()),
                        ("market", market.into()),
                    ],
                    true,
                    true,
                    9000,
                )
                .await
            {
                let rows = json
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                items = rows
                    .into_iter()
                    .filter_map(|r| r.get("track").filter(|t| js_is_truthy(t)).cloned())
                    .collect();
                mode = "liked-affinity".to_string();
            }
        }
        let mapped: Vec<Value> = items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| map_spotify_track(item, i, "personal"))
            .collect();
        let songs: Vec<Value> = dedupe_spotify_songs(mapped)
            .into_iter()
            .take(limit.floor().max(0.0) as usize)
            .collect();
        let msg = if songs.is_empty() {
            "Ủy quyền hiện tại chưa có bài hát thường nghe hoặc yêu thích để đọc; hãy kết nối lại Spotify để bật gợi ý cá nhân."
        } else {
            ""
        };
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("loggedIn".into(), Value::Bool(true));
        out.insert("songs".into(), Value::Array(songs));
        out.insert(
            "mode".into(),
            Value::String(if mode.is_empty() {
                "unavailable".into()
            } else {
                mode
            }),
        );
        out.insert("provenance".into(), Value::String("spotify-web-api".into()));
        out.insert("updatedAt".into(), Value::from(now_ms()));
        out.insert("message".into(), Value::String(msg.into()));
        Ok(map_to_value(out))
    }

    async fn build_liked_playlist_card(&self, profile: &Value) -> Value {
        let creator = {
            let c = normalize_text(
                first_truthy_value(&[profile.get("display_name"), profile.get("id")])
                    .unwrap_or(&Value::Null),
            );
            if c.is_empty() {
                "Spotify".to_string()
            } else {
                c
            }
        };
        let market = self
            .config_value()
            .ok()
            .and_then(|c| c.get("market").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| "US".to_string());
        match self
            .spotify_get(
                "/me/tracks",
                &[
                    ("limit", "1".into()),
                    ("offset", "0".into()),
                    ("market", market),
                ],
                true,
                true,
                9000,
            )
            .await
        {
            Ok(json) => {
                let first = json
                    .get("items")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(|r| r.get("track"));
                let cover = first
                    .and_then(|t| t.get("album"))
                    .and_then(|a| a.get("images"))
                    .map(spotify_image)
                    .unwrap_or_default();
                let total = json
                    .get("total")
                    .map(js_number)
                    .filter(|n| n.is_finite())
                    .unwrap_or(0.0);
                let mut out = IndexMap::new();
                out.insert("provider".into(), Value::String("spotify".into()));
                out.insert("source".into(), Value::String("spotify".into()));
                out.insert("id".into(), Value::String(SPOTIFY_LIKED_PLAYLIST_ID.into()));
                out.insert("virtual".into(), Value::Bool(true));
                out.insert(
                    "name".into(),
                    Value::String("Bài hát yêu thích trên Spotify".into()),
                );
                out.insert("cover".into(), Value::String(cover));
                out.insert("creator".into(), Value::String(creator));
                out.insert("trackCount".into(), js::number(total));
                out.insert("playCount".into(), Value::from(0));
                out.insert("subscribed".into(), Value::Bool(false));
                out.insert("shelfPane".into(), Value::String("fav".into()));
                map_to_value(out)
            }
            Err(err) => {
                let detail = spotify_error_details_map(&err);
                let err_msg = detail
                    .get("message")
                    .cloned()
                    .unwrap_or(Value::String(String::new()));
                let err_code = detail
                    .get("error")
                    .cloned()
                    .unwrap_or(Value::String(String::new()));
                let mut out = IndexMap::new();
                out.insert("provider".into(), Value::String("spotify".into()));
                out.insert("source".into(), Value::String("spotify".into()));
                out.insert("id".into(), Value::String(SPOTIFY_LIKED_PLAYLIST_ID.into()));
                out.insert("virtual".into(), Value::Bool(true));
                out.insert(
                    "name".into(),
                    Value::String("Bài hát yêu thích trên Spotify".into()),
                );
                out.insert("cover".into(), Value::String(String::new()));
                out.insert("creator".into(), Value::String(creator));
                out.insert("trackCount".into(), Value::from(0));
                out.insert("playCount".into(), Value::from(0));
                out.insert("subscribed".into(), Value::Bool(false));
                out.insert("shelfPane".into(), Value::String("fav".into()));
                out.insert("warning".into(), err_msg.clone());
                out.insert("error".into(), err_code);
                out.insert("message".into(), err_msg);
                map_to_value(out)
            }
        }
    }

    pub async fn handle_user_playlists(&self, options: &Value) -> Result<Value, SpotifyError> {
        let status = self.handle_status().await?;
        if !status
            .get("loggedIn")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("loggedIn".into(), Value::Bool(false));
            out.insert("playlists".into(), Value::Array(vec![]));
            out.insert(
                "message".into(),
                status
                    .get("message")
                    .cloned()
                    .unwrap_or(Value::String(String::new())),
            );
            out.insert(
                "error".into(),
                status
                    .get("error")
                    .cloned()
                    .unwrap_or(Value::String(String::new())),
            );
            return Ok(map_to_value(out));
        }
        let profile = self.get_profile(false, 9000).await?;
        let max_total = clamp_num(
            options.get("limit").unwrap_or(&Value::Null),
            300.0,
            1.0,
            500.0,
        );
        let start_offset = clamp_num(
            options.get("offset").unwrap_or(&Value::Null),
            0.0,
            0.0,
            f64::INFINITY,
        );
        let mut offset = start_offset;
        let mut playlists: Vec<Value> = Vec::new();
        let mut playlist_error: Option<IndexMap<String, Value>> = None;
        let mut last_page: Option<Value> = None;
        while (playlists.len() as f64) < max_total {
            let page_limit = SPOTIFY_PLAYLIST_PAGE_LIMIT.min(max_total - playlists.len() as f64);
            match self
                .spotify_get(
                    "/me/playlists",
                    &[
                        ("limit", js::number_to_string(page_limit)),
                        ("offset", js::number_to_string(offset)),
                    ],
                    true,
                    true,
                    9000,
                )
                .await
            {
                Ok(json) => {
                    let items = json
                        .get("items")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    for item in &items {
                        if let Some(mapped) = map_spotify_playlist(item, &profile) {
                            playlists.push(mapped);
                        }
                    }
                    let has_next = json.get("next").is_some_and(js_is_truthy);
                    last_page = Some(json);
                    if items.is_empty() || !has_next {
                        break;
                    }
                    offset += items.len() as f64;
                }
                Err(err) => {
                    playlist_error = Some(spotify_error_details_map(&err));
                    break;
                }
            }
        }
        let liked_card = self.build_liked_playlist_card(&profile).await;
        let page_total = last_page
            .as_ref()
            .and_then(|p| p.get("total"))
            .map(js_number)
            .filter(|n| n.is_finite())
            .unwrap_or(0.0);
        let total = (playlists.len() as f64 + start_offset).max(page_total) + 1.0;
        let next_offset = start_offset + playlists.len() as f64;
        let has_more = last_page
            .as_ref()
            .and_then(|p| p.get("next"))
            .is_some_and(js_is_truthy)
            && next_offset < total;

        let mut combined = Vec::with_capacity(playlists.len() + 1);
        if start_offset == 0.0 {
            combined.push(liked_card);
        }
        combined.extend(playlists);

        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("loggedIn".into(), Value::Bool(true));
        out.insert(
            "userId".into(),
            Value::String(normalize_text(profile.get("id").unwrap_or(&Value::Null))),
        );
        out.insert("playlists".into(), Value::Array(combined));
        out.insert("total".into(), js::number(total));
        out.insert("offset".into(), js::number(start_offset));
        out.insert("limit".into(), js::number(max_total));
        out.insert("nextOffset".into(), js::number(next_offset));
        out.insert("hasMore".into(), Value::Bool(has_more));
        out.insert("partial".into(), Value::Bool(true));
        out.insert(
            "error".into(),
            playlist_error
                .as_ref()
                .and_then(|e| e.get("error"))
                .cloned()
                .unwrap_or(Value::String(String::new())),
        );
        out.insert(
            "message".into(),
            playlist_error
                .as_ref()
                .and_then(|e| e.get("message"))
                .cloned()
                .unwrap_or(Value::String(String::new())),
        );
        Ok(map_to_value(out))
    }

    pub async fn handle_playlist_tracks(
        &self,
        playlist_id_val: &Value,
        opts: &Value,
    ) -> Result<Value, SpotifyError> {
        let playlist_id = normalize_text(playlist_id_val);
        let status = self.handle_status().await?;
        if !status
            .get("loggedIn")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let mut pl = IndexMap::new();
            pl.insert("id".into(), Value::String(playlist_id));
            pl.insert("provider".into(), Value::String("spotify".into()));
            pl.insert("name".into(), Value::String(String::new()));
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("loggedIn".into(), Value::Bool(false));
            out.insert("playlist".into(), map_to_value(pl));
            out.insert("tracks".into(), Value::Array(vec![]));
            out.insert(
                "message".into(),
                status
                    .get("message")
                    .cloned()
                    .unwrap_or(Value::String(String::new())),
            );
            out.insert(
                "error".into(),
                status
                    .get("error")
                    .cloned()
                    .unwrap_or(Value::String(String::new())),
            );
            return Ok(map_to_value(out));
        }
        let limit = clamp_num(
            opts.get("limit").unwrap_or(&Value::Null),
            48.0,
            1.0,
            SPOTIFY_PLAYLIST_PAGE_LIMIT,
        );
        let offset = clamp_num(
            opts.get("offset").unwrap_or(&Value::Null),
            0.0,
            0.0,
            f64::INFINITY,
        );
        let market = {
            let m = normalize_text(opts.get("market").unwrap_or(&Value::Null));
            if !m.is_empty() {
                m
            } else {
                status
                    .get("market")
                    .and_then(Value::as_str)
                    .unwrap_or("US")
                    .to_string()
            }
        };
        let is_liked = playlist_id.is_empty()
            || playlist_id == SPOTIFY_LIKED_PLAYLIST_ID
            || playlist_id == "liked";
        if is_liked {
            let json = match self
                .spotify_get(
                    "/me/tracks",
                    &[
                        ("limit", js::number_to_string(limit)),
                        ("offset", js::number_to_string(offset)),
                        ("market", market),
                    ],
                    true,
                    true,
                    12_000,
                )
                .await
            {
                Ok(v) => v,
                Err(err) => {
                    return Ok(playlist_error_response(
                        SPOTIFY_LIKED_PLAYLIST_ID,
                        "Bài hát yêu thích trên Spotify",
                        offset,
                        limit,
                        spotify_error_details_map(&err),
                    ));
                }
            };
            let items = json
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let offset_u = offset.floor().max(0.0) as usize;
            let tracks: Vec<Value> = items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    map_spotify_track(
                        item.get("track").unwrap_or(&Value::Null),
                        offset_u + i,
                        "liked",
                    )
                })
                .collect();
            let total = json
                .get("total")
                .map(js_number)
                .filter(|n| n.is_finite() && *n != 0.0)
                .unwrap_or(tracks.len() as f64);
            let mut pl = IndexMap::new();
            pl.insert("provider".into(), Value::String("spotify".into()));
            pl.insert("id".into(), Value::String(SPOTIFY_LIKED_PLAYLIST_ID.into()));
            pl.insert(
                "name".into(),
                Value::String("Bài hát yêu thích trên Spotify".into()),
            );
            pl.insert("trackCount".into(), js::number(total));
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("loggedIn".into(), Value::Bool(true));
            out.insert("playlist".into(), map_to_value(pl));
            out.insert("tracks".into(), Value::Array(tracks));
            out.insert("total".into(), js::number(total));
            out.insert("offset".into(), js::number(offset));
            out.insert("limit".into(), js::number(limit));
            out.insert("nextOffset".into(), js::number(offset + items.len() as f64));
            out.insert(
                "hasMore".into(),
                Value::Bool(json.get("next").is_some_and(js_is_truthy)),
            );
            out.insert("partial".into(), Value::Bool(true));
            return Ok(map_to_value(out));
        }

        let encoded_id = encode_uri_component(&playlist_id);
        let json = match self
            .spotify_get(
                &format!("/playlists/{encoded_id}/items"),
                &[
                    ("limit", js::number_to_string(limit)),
                    ("offset", js::number_to_string(offset)),
                    ("market", market),
                ],
                true,
                true,
                12_000,
            )
            .await
        {
            Ok(v) => v,
            Err(err) => {
                let mut detail = spotify_error_details_map(&err);
                if detail.get("statusCode").and_then(Value::as_u64) == Some(403) {
                    let stored_scopes = normalize_scopes(&Value::String(self.read_token().scope));
                    let missing: Vec<Value> =
                        ["playlist-read-private", "playlist-read-collaborative"]
                            .iter()
                            .filter(|s| !stored_scopes.iter().any(|st| st == *s))
                            .map(|s| Value::String((*s).to_string()))
                            .collect();
                    if !missing.is_empty() {
                        detail.insert("message".into(), Value::String("Ủy quyền Spotify hiện tại thiếu quyền đọc playlist, vui lòng ủy quyền lại trong trang tài khoản rồi thử lại.".into()));
                        detail.insert(
                            "error".into(),
                            Value::String("SPOTIFY_PLAYLIST_SCOPE_REQUIRED".into()),
                        );
                        detail.insert("missingScopes".into(), Value::Array(missing));
                    } else {
                        detail.insert("message".into(), Value::String("Spotify hiện chỉ cho phép mở danh sách bài hát của playlist do chính bạn tạo hoặc cộng tác; playlist theo dõi của người khác chỉ đồng bộ được tên và ảnh bìa.".into()));
                        detail.insert(
                            "error".into(),
                            Value::String("SPOTIFY_PLAYLIST_ITEMS_RESTRICTED".into()),
                        );
                    }
                }
                return Ok(playlist_error_response(
                    &playlist_id,
                    "",
                    offset,
                    limit,
                    detail,
                ));
            }
        };
        let items = json
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let offset_u = offset.floor().max(0.0) as usize;
        let tracks: Vec<Value> = items
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                let item = first_truthy_value(&[entry.get("item"), entry.get("track")])?;
                if let Some(ty) = item.get("type").and_then(Value::as_str)
                    && !ty.is_empty()
                    && ty != "track"
                {
                    return None;
                }
                map_spotify_track(item, offset_u + i, &playlist_id)
            })
            .collect();
        let total = json
            .get("total")
            .map(js_number)
            .filter(|n| n.is_finite() && *n != 0.0)
            .unwrap_or(tracks.len() as f64);
        let mut pl = IndexMap::new();
        pl.insert("provider".into(), Value::String("spotify".into()));
        pl.insert("id".into(), Value::String(playlist_id));
        pl.insert("name".into(), Value::String(String::new()));
        pl.insert("trackCount".into(), js::number(total));
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("loggedIn".into(), Value::Bool(true));
        out.insert("playlist".into(), map_to_value(pl));
        out.insert("tracks".into(), Value::Array(tracks));
        out.insert("total".into(), js::number(total));
        out.insert("offset".into(), js::number(offset));
        out.insert("limit".into(), js::number(limit));
        out.insert("nextOffset".into(), js::number(offset + items.len() as f64));
        out.insert(
            "hasMore".into(),
            Value::Bool(json.get("next").is_some_and(js_is_truthy)),
        );
        out.insert("partial".into(), Value::Bool(true));
        Ok(map_to_value(out))
    }

    pub async fn handle_album_detail(
        &self,
        album_id: &Value,
        opts: &Value,
    ) -> Result<Value, SpotifyError> {
        let id = normalize_text(album_id);
        let limit_raw = opts
            .get("limit")
            .map(js_number)
            .filter(|n| n.is_finite() && *n != 0.0)
            .unwrap_or(80.0);
        let limit = limit_raw.clamp(1.0, 100.0);
        let cfg = self
            .config_value()
            .map_err(|e| SpotifyError::new("SPOTIFY_CONFIG_ERROR", e))?;
        let market = {
            let m = normalize_text(opts.get("market").unwrap_or(&Value::Null));
            if !m.is_empty() {
                m
            } else {
                cfg.get("market")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            }
        };
        if id.is_empty() {
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("error".into(), Value::String("MISSING_ALBUM_ID".into()));
            out.insert("album".into(), Value::Null);
            out.insert("songs".into(), Value::Array(vec![]));
            return Ok(map_to_value(out));
        }
        let encoded_id = encode_uri_component(&id);
        let params: Vec<(&str, String)> = if market.is_empty() {
            vec![]
        } else {
            vec![("market", market.clone())]
        };
        let album = self
            .spotify_get(
                &format!("/albums/{encoded_id}"),
                &params,
                false,
                true,
                12_000,
            )
            .await?;

        let album_real_id = {
            let v = normalize_text(album.get("id").unwrap_or(&Value::Null));
            if v.is_empty() { id.clone() } else { v }
        };
        let artists_arr: Vec<Value> = album
            .get("artists")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| {
                        let name = normalize_text(a.get("name").unwrap_or(&Value::Null));
                        if name.is_empty() {
                            return None;
                        }
                        let mut m = IndexMap::new();
                        m.insert(
                            "id".into(),
                            Value::String(normalize_text(a.get("id").unwrap_or(&Value::Null))),
                        );
                        m.insert("name".into(), Value::String(name));
                        m.insert(
                            "uri".into(),
                            Value::String(normalize_text(a.get("uri").unwrap_or(&Value::Null))),
                        );
                        Some(map_to_value(m))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let artist_str = artists_arr
            .iter()
            .filter_map(|a| a.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" / ");
        let album_name = normalize_text(album.get("name").unwrap_or(&Value::Null));
        let album_uri = normalize_text(album.get("uri").unwrap_or(&Value::Null));
        let album_images = album.get("images").cloned().unwrap_or(Value::Null);
        let track_count = album
            .get("total_tracks")
            .map(js_number)
            .filter(|n| n.is_finite())
            .unwrap_or(0.0);

        let mut album_info = IndexMap::new();
        album_info.insert("provider".into(), Value::String("spotify".into()));
        album_info.insert("id".into(), Value::String(album_real_id.clone()));
        album_info.insert("albumId".into(), Value::String(album_real_id.clone()));
        album_info.insert("name".into(), Value::String(album_name.clone()));
        album_info.insert("artist".into(), Value::String(artist_str));
        album_info.insert("artists".into(), Value::Array(artists_arr));
        album_info.insert("cover".into(), Value::String(spotify_image(&album_images)));
        album_info.insert(
            "releaseDate".into(),
            Value::String(normalize_text(
                album.get("release_date").unwrap_or(&Value::Null),
            )),
        );
        album_info.insert("trackCount".into(), js::number(track_count));
        album_info.insert(
            "spotifyUrl".into(),
            Value::String(
                album
                    .get("external_urls")
                    .and_then(|e| e.get("spotify"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            ),
        );
        album_info.insert("spotifyUri".into(), Value::String(album_uri.clone()));

        let mut items = album
            .get("tracks")
            .and_then(|t| t.get("items"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut offset = items.len();
        let has_more_tracks = album
            .get("tracks")
            .and_then(|t| t.get("next"))
            .is_some_and(js_is_truthy);
        while (items.len() as f64) < limit && has_more_tracks {
            let page_limit = 50.0f64.min(limit - items.len() as f64);
            let mut p = vec![
                ("limit", js::number_to_string(page_limit)),
                ("offset", offset.to_string()),
            ];
            if !market.is_empty() {
                p.push(("market", market.clone()));
            }
            let page = self
                .spotify_get(
                    &format!("/albums/{encoded_id}/tracks"),
                    &p,
                    false,
                    true,
                    12_000,
                )
                .await?;
            let page_items = page
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let page_len = page_items.len();
            items.extend(page_items);
            offset += page_len;
            if !page.get("next").is_some_and(js_is_truthy) || page_len == 0 {
                break;
            }
        }
        let mut album_stub = serde_json::Map::new();
        album_stub.insert("id".into(), Value::String(album_real_id));
        album_stub.insert("name".into(), Value::String(album_name));
        album_stub.insert("uri".into(), Value::String(album_uri));
        album_stub.insert("images".into(), album_images);
        let album_stub_val = Value::Object(album_stub);

        let songs: Vec<Value> = items
            .into_iter()
            .take(limit.floor().max(0.0) as usize)
            .enumerate()
            .filter_map(|(i, track)| {
                let mut obj = track.as_object()?.clone();
                obj.insert("album".into(), album_stub_val.clone());
                map_spotify_track(&Value::Object(obj), i, &format!("album:{id}"))
            })
            .collect();
        let total = if track_count != 0.0 {
            track_count
        } else {
            songs.len() as f64
        };
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("album".into(), map_to_value(album_info));
        out.insert("songs".into(), Value::Array(songs));
        out.insert("total".into(), js::number(total));
        Ok(map_to_value(out))
    }

    pub async fn handle_library_check(
        &self,
        ty: &Value,
        values: &Value,
    ) -> Result<Value, SpotifyError> {
        let raw: Vec<Value> = if let Some(arr) = values.as_array() {
            arr.clone()
        } else {
            let s = if values.is_null() || js::is_undefined(values) {
                String::new()
            } else {
                js_to_string(values)
            };
            s.split(',').map(|p| Value::String(p.to_string())).collect()
        };
        let pairs: Vec<(String, String)> = raw
            .iter()
            .filter_map(|val| {
                let id = if let Some(obj) = val.as_object() {
                    normalize_text(
                        first_truthy_value(&[
                            obj.get("spotifyId"),
                            obj.get("providerSongId"),
                            obj.get("albumId"),
                            obj.get("id"),
                            obj.get("spotifyUri"),
                            obj.get("uri"),
                        ])
                        .unwrap_or(&Value::Null),
                    )
                } else {
                    normalize_text(val)
                };
                let uri = spotify_library_uri(ty, val);
                if id.is_empty() || uri.is_empty() {
                    None
                } else {
                    Some((id, uri))
                }
            })
            .take(40)
            .collect();
        if pairs.is_empty() {
            let mut out = IndexMap::new();
            out.insert("provider".into(), Value::String("spotify".into()));
            out.insert("ids".into(), Value::Array(vec![]));
            out.insert("liked".into(), Value::Object(serde_json::Map::new()));
            return Ok(map_to_value(out));
        }
        let uris = pairs
            .iter()
            .map(|(_, u)| u.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let result = self
            .spotify_get("/me/library/contains", &[("uris", uris)], true, true, 9000)
            .await?;
        let values_out = result.as_array().cloned().unwrap_or_default();
        let mut liked = IndexMap::new();
        let mut ids = Vec::with_capacity(pairs.len());
        for (idx, (id, _)) in pairs.into_iter().enumerate() {
            let flag = values_out.get(idx).is_some_and(js_is_truthy);
            liked.insert(id.clone(), Value::Bool(flag));
            ids.push(Value::String(id));
        }
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("loggedIn".into(), Value::Bool(true));
        out.insert("ids".into(), Value::Array(ids));
        out.insert("liked".into(), map_to_value(liked));
        Ok(map_to_value(out))
    }

    pub async fn handle_library_set(
        &self,
        ty: &Value,
        value: &Value,
        saved: &Value,
    ) -> Result<Value, SpotifyError> {
        self.require_scopes(&["user-library-modify"])?;
        let uri = spotify_library_uri(ty, value);
        if uri.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_ITEM_ID_REQUIRED",
                "SPOTIFY_ITEM_ID_REQUIRED",
            ));
        }
        let is_false = saved.as_bool() == Some(false);
        let method = if is_false {
            reqwest::Method::DELETE
        } else {
            reqwest::Method::PUT
        };
        self.spotify_user_request("/me/library", method, &[("uris", uri.clone())], None, 9000)
            .await?;
        let item_id = uri.split(':').next_back().unwrap_or("").to_string();
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("loggedIn".into(), Value::Bool(true));
        out.insert("id".into(), Value::String(item_id));
        out.insert("uri".into(), Value::String(uri));
        out.insert("liked".into(), Value::Bool(!is_false));
        out.insert("saved".into(), Value::Bool(!is_false));
        out.insert("success".into(), Value::Bool(true));
        Ok(map_to_value(out))
    }

    pub async fn handle_playlist_add_song(
        &self,
        playlist_id_val: &Value,
        song: &Value,
    ) -> Result<Value, SpotifyError> {
        let token_scopes = normalize_scopes(&Value::String(self.read_token().scope));
        if !token_scopes.iter().any(|s| s == "playlist-modify-private")
            && !token_scopes.iter().any(|s| s == "playlist-modify-public")
        {
            self.require_scopes(&["playlist-modify-private"])?;
        }
        let raw_pid = normalize_text(playlist_id_val);
        let pid = match RE_SPOTIFY_PREFIX.as_ref() {
            Some(re) => re.replace(&raw_pid, "").into_owned(),
            None => raw_pid,
        };
        let uri = spotify_library_uri(&Value::String("track".into()), song);
        if pid.is_empty() || uri.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_PLAYLIST_OR_TRACK_REQUIRED",
                "SPOTIFY_PLAYLIST_OR_TRACK_REQUIRED",
            ));
        }
        let payload = serde_json::json!({ "uris": [uri.clone()] });
        let encoded_pid = encode_uri_component(&pid);
        let result = self
            .spotify_user_request(
                &format!("/playlists/{encoded_pid}/items"),
                reqwest::Method::POST,
                &[],
                Some(&payload),
                10_000,
            )
            .await?;
        let item_id = uri.split(':').next_back().unwrap_or("").to_string();
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("loggedIn".into(), Value::Bool(true));
        out.insert("pid".into(), Value::String(pid));
        out.insert("id".into(), Value::String(item_id));
        out.insert("uri".into(), Value::String(uri));
        out.insert(
            "snapshotId".into(),
            Value::String(normalize_text(
                result.get("snapshot_id").unwrap_or(&Value::Null),
            )),
        );
        out.insert("success".into(), Value::Bool(true));
        Ok(map_to_value(out))
    }

    pub async fn handle_create_playlist(
        &self,
        name_val: &Value,
        opts: &Value,
    ) -> Result<Value, SpotifyError> {
        let name = normalize_text(name_val);
        if name.is_empty() {
            return Err(SpotifyError::new(
                "SPOTIFY_PLAYLIST_NAME_REQUIRED",
                "SPOTIFY_PLAYLIST_NAME_REQUIRED",
            ));
        }
        let is_public = opts.get("public").and_then(Value::as_bool) == Some(true);
        self.require_scopes(&[if is_public {
            "playlist-modify-public"
        } else {
            "playlist-modify-private"
        }])?;
        let profile = self.get_profile(false, 9000).await?;
        let description = {
            let d = normalize_text(opts.get("description").unwrap_or(&Value::Null));
            if d.is_empty() {
                "Created with Mineradio".to_string()
            } else {
                d
            }
        };
        let payload = serde_json::json!({
            "name": name,
            "public": is_public,
            "collaborative": false,
            "description": description,
        });
        let created = self
            .spotify_user_request(
                "/me/playlists",
                reqwest::Method::POST,
                &[],
                Some(&payload),
                10_000,
            )
            .await?;
        let mut out = IndexMap::new();
        out.insert("provider".into(), Value::String("spotify".into()));
        out.insert("loggedIn".into(), Value::Bool(true));
        out.insert(
            "playlist".into(),
            map_spotify_playlist(&created, &profile).unwrap_or(Value::Null),
        );
        out.insert("body".into(), created);
        out.insert("success".into(), Value::Bool(true));
        Ok(map_to_value(out))
    }
}

fn playlist_error_response(
    playlist_id: &str,
    name: &str,
    offset: f64,
    limit: f64,
    detail: IndexMap<String, Value>,
) -> Value {
    let mut pl = IndexMap::new();
    pl.insert("provider".into(), Value::String("spotify".into()));
    pl.insert("id".into(), Value::String(playlist_id.into()));
    pl.insert("name".into(), Value::String(name.into()));
    pl.insert("trackCount".into(), Value::from(0));
    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("loggedIn".into(), Value::Bool(true));
    out.insert("playlist".into(), map_to_value(pl));
    out.insert("tracks".into(), Value::Array(vec![]));
    out.insert("total".into(), Value::from(0));
    out.insert("offset".into(), js::number(offset));
    out.insert("limit".into(), js::number(limit));
    out.insert("nextOffset".into(), js::number(offset));
    out.insert("hasMore".into(), Value::Bool(false));
    out.insert("partial".into(), Value::Bool(true));
    for (k, v) in detail {
        out.insert(k, v);
    }
    map_to_value(out)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn normalize_windows_drive(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        let bytes = s.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_lowercase() {
            let mut chars: Vec<char> = s.chars().collect();
            if let Some(first) = chars.first_mut() {
                *first = first.to_ascii_uppercase();
            }
            return PathBuf::from(chars.into_iter().collect::<String>());
        }
    }
    path
}

fn base_dir() -> PathBuf {
    let manifest_parent = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent);
    if let Some(root) = manifest_parent
        && root.join("spotify-api.js").exists()
    {
        return normalize_windows_drive(root.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir()
        && cwd.join("spotify-api.js").exists()
    {
        return normalize_windows_drive(cwd);
    }
    normalize_windows_drive(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn default_spotify_config_file() -> PathBuf {
    base_dir().join(".spotify-credentials.json")
}

fn default_spotify_token_file() -> PathBuf {
    base_dir().join(".spotify-token.json")
}

fn map_to_value(map: IndexMap<String, Value>) -> Value {
    let mut obj = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k, v);
    }
    Value::Object(obj)
}

fn value_to_index_map(v: &Value) -> IndexMap<String, Value> {
    let mut out = IndexMap::new();
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            out.insert(k.clone(), val.clone());
        }
    }
    out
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
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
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
        Value::Object(_) | Value::Number(_) => f64::NAN,
    }
}

fn clamp_num(val: &Value, default_val: f64, min_val: f64, max_val: f64) -> f64 {
    let n = js_number(val);
    let eff = if n == 0.0 || n.is_nan() {
        default_val
    } else {
        n
    };
    eff.min(max_val).max(min_val)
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

fn first_truthy_value<'a>(candidates: &[Option<&'a Value>]) -> Option<&'a Value> {
    candidates
        .iter()
        .flatten()
        .copied()
        .find(|v| js_is_truthy(v))
}

fn first_env(keys: &[&str]) -> String {
    for key in keys {
        if let Ok(val) = std::env::var(key) {
            let norm = normalize_text_str(&val);
            if !norm.is_empty() {
                return norm;
            }
        }
    }
    String::new()
}

fn unique_list(items: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in items {
        let item = normalize_text_str(&raw);
        if !item.is_empty() && seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

fn normalize_scopes(value: &Value) -> Vec<String> {
    if let Some(arr) = value.as_array() {
        return unique_list(arr.iter().map(normalize_text).collect());
    }
    if value.is_null() || js::is_undefined(value) {
        return Vec::new();
    }
    let s = js_to_string(value);
    let parts: Vec<String> = match RE_SCOPE_SPLIT.as_ref() {
        Some(re) => re.split(&s).map(str::to_string).collect(),
        None => s.split_whitespace().map(str::to_string).collect(),
    };
    unique_list(parts)
}

pub fn spotify_client_id_looks_valid(value: &str) -> bool {
    let norm = normalize_text_str(value);
    RE_CLIENT_ID.as_ref().is_some_and(|re| re.is_match(&norm))
}

struct RedirectInspect {
    ok: bool,
    value: Value,
}

fn inspect_spotify_redirect_uri(raw: &str) -> RedirectInspect {
    let val = normalize_text_str(if raw.is_empty() {
        DEFAULT_SPOTIFY_REDIRECT_URI
    } else {
        raw
    });
    let Ok(parsed) = Url::parse(&val) else {
        let mut out = IndexMap::new();
        out.insert("ok".into(), Value::Bool(false));
        out.insert("value".into(), Value::String(val));
        out.insert(
            "error".into(),
            Value::String("SPOTIFY_REDIRECT_URI_INVALID".into()),
        );
        return RedirectInspect {
            ok: false,
            value: map_to_value(out),
        };
    };
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let loopback = host == "127.0.0.1" || host == "[::1]" || host == "::1";
    let path_trimmed = parsed.path().trim_end_matches('/');
    let path_name = if path_trimmed.is_empty() {
        "/"
    } else {
        path_trimmed
    };
    let port = parsed.port().unwrap_or(0);
    let ok = parsed.scheme() == "http"
        && loopback
        && port > 0
        && path_name == "/callback"
        && parsed.username().is_empty()
        && parsed.password().is_none();

    let mut out = IndexMap::new();
    out.insert("ok".into(), Value::Bool(ok));
    out.insert("value".into(), Value::String(parsed.to_string()));
    out.insert(
        "protocol".into(),
        Value::String(format!("{}:", parsed.scheme())),
    );
    out.insert("host".into(), Value::String(host));
    out.insert("port".into(), Value::from(port));
    out.insert("path".into(), Value::String(path_name.into()));
    out.insert("loopback".into(), Value::Bool(loopback));
    RedirectInspect {
        ok,
        value: map_to_value(out),
    }
}

fn resolve_abs(p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn spotify_config_file_candidates_with(explicit_file: Option<&str>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let mut push = |p: PathBuf| {
        if !candidates.contains(&p) {
            candidates.push(p);
        }
    };
    if let Some(f) = explicit_file
        && !f.is_empty()
    {
        push(resolve_abs(f));
    }
    let env_file = first_env(&["SPOTIFY_CONFIG_FILE", "MINERADIO_SPOTIFY_CONFIG_FILE"]);
    if !env_file.is_empty() {
        push(resolve_abs(&env_file));
    }
    push(default_spotify_config_file());
    push(base_dir().join("spotify-credentials.json"));
    candidates
}

struct FileConfig {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    scopes: Vec<String>,
    market: String,
    file: String,
    source: String,
}

fn normalize_file_config(raw: Option<&Value>, file: &str) -> FileConfig {
    let root = raw.and_then(|v| v.as_object());
    let sp = root
        .and_then(|o| o.get("spotify"))
        .and_then(Value::as_object)
        .or(root);
    let get = |keys: &[&str]| -> String {
        sp.and_then(|o| first_truthy_value(&keys.iter().map(|k| o.get(*k)).collect::<Vec<_>>()))
            .map(normalize_text)
            .unwrap_or_default()
    };
    let scopes = sp
        .and_then(|o| first_truthy_value(&[o.get("scopes"), o.get("scope")]))
        .map(normalize_scopes)
        .unwrap_or_default();
    FileConfig {
        client_id: get(&["clientId", "client_id", "id"]),
        client_secret: get(&["clientSecret", "client_secret", "secret"]),
        redirect_uri: get(&["redirectUri", "redirect_uri", "callbackUrl", "callback_url"]),
        scopes,
        market: get(&["market", "country"]),
        file: file.to_string(),
        source: if file.is_empty() {
            String::new()
        } else {
            "file".to_string()
        },
    }
}

fn read_spotify_file_config_with(explicit_file: Option<&str>) -> FileConfig {
    for file in spotify_config_file_candidates_with(explicit_file) {
        if !file.exists() {
            continue;
        }
        let Ok(raw_text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let cleaned = raw_text.trim_start_matches('\u{FEFF}');
        let Ok(parsed) = serde_json::from_str::<Value>(cleaned) else {
            continue;
        };
        let cfg = normalize_file_config(Some(&parsed), &file.to_string_lossy());
        if !cfg.client_id.is_empty()
            || !cfg.client_secret.is_empty()
            || !cfg.redirect_uri.is_empty()
            || !cfg.scopes.is_empty()
            || !cfg.market.is_empty()
        {
            return cfg;
        }
    }
    normalize_file_config(None, "")
}

fn get_spotify_config_file() -> String {
    for key in ["SPOTIFY_CONFIG_FILE", "MINERADIO_SPOTIFY_CONFIG_FILE"] {
        if let Ok(v) = std::env::var(key)
            && !v.is_empty()
        {
            return v;
        }
    }
    default_spotify_config_file().to_string_lossy().into_owned()
}

fn get_spotify_token_file() -> String {
    for key in ["SPOTIFY_TOKEN_FILE", "MINERADIO_SPOTIFY_TOKEN_FILE"] {
        if let Ok(v) = std::env::var(key)
            && !v.is_empty()
        {
            return v;
        }
    }
    default_spotify_token_file().to_string_lossy().into_owned()
}

#[derive(Clone)]
pub struct StoredToken {
    pub file: String,
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub scope: String,
    pub expires_at: i64,
    pub created_at: i64,
    pub authorized_at: i64,
}

pub fn read_stored_spotify_token() -> StoredToken {
    read_stored_spotify_token_at(&get_spotify_token_file())
}

pub fn read_stored_spotify_token_at(file: &str) -> StoredToken {
    let file = file.to_string();
    let empty = StoredToken {
        file: file.clone(),
        access_token: String::new(),
        refresh_token: String::new(),
        token_type: String::new(),
        scope: String::new(),
        expires_at: 0,
        created_at: 0,
        authorized_at: 0,
    };
    let path = Path::new(&file);
    if file.is_empty() || !path.exists() {
        return empty;
    }
    let Ok(raw_text) = std::fs::read_to_string(path) else {
        return empty;
    };
    let Ok(raw) = serde_json::from_str::<Value>(raw_text.trim_start_matches('\u{FEFF}')) else {
        return empty;
    };
    let scope_val = first_truthy_value(&[raw.get("scope"), raw.get("scopes")]);
    let scope = match scope_val {
        Some(Value::Array(arr)) => arr.iter().map(js_to_string).collect::<Vec<_>>().join(" "),
        Some(v) => normalize_text(v),
        None => String::new(),
    };
    let tt = normalize_text(
        first_truthy_value(&[raw.get("tokenType"), raw.get("token_type")]).unwrap_or(&Value::Null),
    );
    let num_field = |k1: &str, k2: &str| -> i64 {
        first_truthy_value(&[raw.get(k1), raw.get(k2)])
            .map(js_number)
            .filter(|n| n.is_finite())
            .unwrap_or(0.0) as i64
    };
    StoredToken {
        file,
        access_token: normalize_text(
            first_truthy_value(&[raw.get("accessToken"), raw.get("access_token")])
                .unwrap_or(&Value::Null),
        ),
        refresh_token: normalize_text(
            first_truthy_value(&[raw.get("refreshToken"), raw.get("refresh_token")])
                .unwrap_or(&Value::Null),
        ),
        token_type: if tt.is_empty() { "Bearer".into() } else { tt },
        scope,
        expires_at: num_field("expiresAt", "expires_at"),
        created_at: num_field("createdAt", "created_at"),
        authorized_at: num_field("authorizedAt", "authorized_at"),
    }
}

fn write_json_file(file: &str, payload: &Value) -> Result<(), SpotifyError> {
    let path = Path::new(file);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| SpotifyError::new("SPOTIFY_FS_ERROR", e.to_string()))?;
    }
    let text = serde_json::to_string_pretty(payload)
        .map_err(|e| SpotifyError::new("SPOTIFY_JSON_ERROR", e.to_string()))?;
    std::fs::write(path, text).map_err(|e| SpotifyError::new("SPOTIFY_FS_ERROR", e.to_string()))
}

fn save_spotify_oauth_token_inner(payload: &Value) -> Result<Value, SpotifyError> {
    save_spotify_oauth_token_at(payload, &get_spotify_token_file())
}

fn save_spotify_oauth_token_at(payload: &Value, token_file: &str) -> Result<Value, SpotifyError> {
    let prev = read_stored_spotify_token_at(token_file);
    let expires_in = first_truthy_value(&[payload.get("expires_in"), payload.get("expiresIn")])
        .map(js_number)
        .filter(|n| n.is_finite() && *n != 0.0)
        .unwrap_or(3600.0)
        .max(60.0) as i64;
    let now = now_ms();
    let access_token = normalize_text(
        first_truthy_value(&[payload.get("access_token"), payload.get("accessToken")])
            .unwrap_or(&Value::Null),
    );
    let refresh_token = {
        let rt = normalize_text(
            first_truthy_value(&[payload.get("refresh_token"), payload.get("refreshToken")])
                .unwrap_or(&Value::Null),
        );
        if rt.is_empty() {
            prev.refresh_token
        } else {
            rt
        }
    };
    let token_type = {
        let tt = normalize_text(
            first_truthy_value(&[payload.get("token_type"), payload.get("tokenType")])
                .unwrap_or(&Value::Null),
        );
        if tt.is_empty() { "Bearer".into() } else { tt }
    };
    let scope = {
        let sc = normalize_text(payload.get("scope").unwrap_or(&Value::Null));
        if !sc.is_empty() {
            sc
        } else if !prev.scope.is_empty() {
            prev.scope
        } else {
            DEFAULT_SPOTIFY_SCOPES.join(" ")
        }
    };
    let expires_at = first_truthy_value(&[payload.get("expiresAt"), payload.get("expires_at")])
        .map(js_number)
        .filter(|n| n.is_finite() && *n != 0.0)
        .map(|n| n as i64)
        .unwrap_or(now + expires_in * 1000);
    let new_auth = payload.get("newAuthorization").is_some_and(js_is_truthy)
        || payload.get("new_authorization").is_some_and(js_is_truthy);
    let authorized_at = if new_auth {
        now
    } else {
        first_truthy_value(&[payload.get("authorizedAt"), payload.get("authorized_at")])
            .map(js_number)
            .filter(|n| n.is_finite() && *n != 0.0)
            .map(|n| n as i64)
            .unwrap_or(if prev.authorized_at != 0 {
                prev.authorized_at
            } else {
                now
            })
    };
    if access_token.is_empty() && refresh_token.is_empty() {
        return Err(SpotifyError::new(
            "SPOTIFY_TOKEN_MISSING",
            "SPOTIFY_TOKEN_MISSING",
        ));
    }

    let mut saved = IndexMap::new();
    saved.insert("accessToken".into(), Value::String(access_token.clone()));
    saved.insert("refreshToken".into(), Value::String(refresh_token.clone()));
    saved.insert("tokenType".into(), Value::String(token_type));
    saved.insert("scope".into(), Value::String(scope.clone()));
    saved.insert("expiresAt".into(), Value::from(expires_at));
    saved.insert("createdAt".into(), Value::from(now));
    saved.insert("authorizedAt".into(), Value::from(authorized_at));
    write_json_file(token_file, &map_to_value(saved))?;

    if let Ok(mut g) = PROFILE_CACHE.lock() {
        g.value = None;
        g.at = 0;
    }

    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("loggedIn".into(), Value::Bool(!access_token.is_empty()));
    out.insert(
        "tokenConfigured".into(),
        Value::Bool(!access_token.is_empty() || !refresh_token.is_empty()),
    );
    out.insert("expiresAt".into(), Value::from(expires_at));
    out.insert("scope".into(), Value::String(scope));
    Ok(map_to_value(out))
}

fn clear_spotify_token_inner() -> Result<Value, SpotifyError> {
    clear_spotify_token_at(&get_spotify_token_file())
}

fn clear_spotify_token_at(file: &str) -> Result<Value, SpotifyError> {
    if !file.is_empty() && Path::new(file).exists() {
        let _ = std::fs::remove_file(file);
    }
    if let Ok(mut g) = PROFILE_CACHE.lock() {
        g.value = None;
        g.at = 0;
    }
    let mut out = IndexMap::new();
    out.insert("ok".into(), Value::Bool(true));
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("loggedIn".into(), Value::Bool(false));
    Ok(map_to_value(out))
}

fn invalidate_spotify_access_token_at(token_file: &str) {
    let stored = read_stored_spotify_token_at(token_file);
    if stored.refresh_token.is_empty() {
        let _ = clear_spotify_token_at(token_file);
        return;
    }
    let mut saved = IndexMap::new();
    saved.insert("accessToken".into(), Value::String(String::new()));
    saved.insert("refreshToken".into(), Value::String(stored.refresh_token));
    saved.insert(
        "tokenType".into(),
        Value::String(if stored.token_type.is_empty() {
            "Bearer".into()
        } else {
            stored.token_type
        }),
    );
    saved.insert(
        "scope".into(),
        Value::String(if stored.scope.is_empty() {
            DEFAULT_SPOTIFY_SCOPES.join(" ")
        } else {
            stored.scope
        }),
    );
    saved.insert("expiresAt".into(), Value::from(0));
    saved.insert("createdAt".into(), Value::from(stored.created_at));
    saved.insert("authorizedAt".into(), Value::from(stored.authorized_at));
    let _ = write_json_file(token_file, &map_to_value(saved));
}

struct OAuthConfig {
    configured: bool,
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    client_id_valid: bool,
    redirect_check: RedirectInspect,
    scopes: Vec<String>,
    scope: String,
    market: String,
    credentials_file: String,
    config_source: String,
    missing: Vec<String>,
}

fn get_oauth_config_struct() -> OAuthConfig {
    get_oauth_config_struct_with_file(None)
}

fn get_oauth_config_struct_with_file(explicit_file: Option<&str>) -> OAuthConfig {
    let file_cfg = read_spotify_file_config_with(explicit_file);
    let env_client_id = first_env(&["SPOTIFY_CLIENT_ID", "MINERADIO_SPOTIFY_CLIENT_ID"]);
    let env_client_secret =
        first_env(&["SPOTIFY_CLIENT_SECRET", "MINERADIO_SPOTIFY_CLIENT_SECRET"]);
    let env_redirect_uri = first_env(&["SPOTIFY_REDIRECT_URI", "MINERADIO_SPOTIFY_REDIRECT_URI"]);
    let env_scopes = normalize_scopes(&Value::String(first_env(&[
        "SPOTIFY_SCOPES",
        "SPOTIFY_SCOPE",
        "MINERADIO_SPOTIFY_SCOPES",
    ])));
    let client_id = if !env_client_id.is_empty() {
        env_client_id.clone()
    } else {
        file_cfg.client_id
    };
    let client_secret = env_client_secret.clone();
    let redirect_uri = if !env_redirect_uri.is_empty() {
        env_redirect_uri.clone()
    } else if !file_cfg.redirect_uri.is_empty() {
        file_cfg.redirect_uri
    } else {
        DEFAULT_SPOTIFY_REDIRECT_URI.to_string()
    };
    let configured_scopes = if !env_scopes.is_empty() {
        env_scopes.clone()
    } else {
        file_cfg.scopes
    };
    let mut base_scopes: Vec<String> = DEFAULT_SPOTIFY_SCOPES
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    base_scopes.extend(configured_scopes);
    let scopes = unique_list(base_scopes);
    let scope = scopes.join(" ");
    let default_market = first_env(&["MINERADIO_SPOTIFY_MARKET", "SPOTIFY_MARKET"]);
    let market = if !default_market.is_empty() {
        default_market
    } else if !file_cfg.market.is_empty() {
        file_cfg.market
    } else {
        "US".to_string()
    }
    .to_uppercase();
    let mut missing = Vec::new();
    if client_id.is_empty() {
        missing.push("SPOTIFY_CLIENT_ID".to_string());
    }
    let client_id_valid = spotify_client_id_looks_valid(&client_id);
    let redirect_check = inspect_spotify_redirect_uri(&redirect_uri);
    let config_source = if !env_client_id.is_empty()
        || !env_client_secret.is_empty()
        || !env_redirect_uri.is_empty()
        || !env_scopes.is_empty()
    {
        "env".to_string()
    } else if !file_cfg.source.is_empty() {
        file_cfg.source
    } else if redirect_uri == DEFAULT_SPOTIFY_REDIRECT_URI {
        "default".to_string()
    } else {
        String::new()
    };
    OAuthConfig {
        configured: missing.is_empty() && client_id_valid && redirect_check.ok,
        client_id,
        client_secret,
        redirect_uri,
        client_id_valid,
        redirect_check,
        scopes,
        scope,
        market,
        credentials_file: file_cfg.file,
        config_source,
        missing,
    }
}

fn spotify_token_error_body(err: &SpotifyError) -> Value {
    if err.body.is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    serde_json::from_str(&err.body).unwrap_or_else(|_| Value::Object(serde_json::Map::new()))
}

fn spotify_invalid_grant(err: &SpotifyError) -> bool {
    let body = spotify_token_error_body(err);
    normalize_text(body.get("error").unwrap_or(&Value::Null)).to_lowercase() == "invalid_grant"
}

fn spotify_retry_after_ms(err: &SpotifyError) -> u64 {
    let trimmed = err.retry_after.trim();
    if trimmed.is_empty() {
        return 0;
    }
    if let Ok(sec) = trimmed.parse::<f64>()
        && sec.is_finite()
        && sec >= 0.0
    {
        return (sec * 1000.0).ceil() as u64;
    }
    0
}

fn spotify_transient_error(err: &SpotifyError) -> bool {
    err.status_code == 500
        || err.status_code == 502
        || err.status_code == 503
        || RE_TRANSIENT_ERR
            .as_ref()
            .is_some_and(|re| re.is_match(&err.code) || re.is_match(&err.message))
}

fn spotify_error_details_map(err: &SpotifyError) -> IndexMap<String, Value> {
    let mut api_message = String::new();
    let mut api_status = 0u16;
    let mut api_reason = String::new();
    if let Ok(body) = serde_json::from_str::<Value>(&err.body)
        && let Some(err_val) = body.get("error")
    {
        if let Some(s) = err_val.as_str() {
            api_message = body
                .get("error_description")
                .and_then(Value::as_str)
                .unwrap_or(s)
                .to_string();
        } else if let Some(obj) = err_val.as_object() {
            api_message = obj
                .get("message")
                .or_else(|| obj.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            api_status = obj.get("status").and_then(Value::as_u64).unwrap_or(0) as u16;
            api_reason = obj
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        }
    }
    let status_code = if err.status_code != 0 {
        err.status_code
    } else {
        api_status
    };
    let oauth_code = normalize_text(
        spotify_token_error_body(err)
            .get("error")
            .unwrap_or(&Value::Null),
    );
    let code = {
        let c = if !err.code.is_empty() {
            err.code.clone()
        } else if !oauth_code.is_empty() {
            oauth_code.clone()
        } else if status_code != 0 {
            format!("SPOTIFY_HTTP_{status_code}")
        } else {
            err.message.clone()
        };
        let norm = normalize_text_str(&c);
        if norm.is_empty() {
            "SPOTIFY_ERROR".into()
        } else {
            norm
        }
    };
    let mut message = if !api_message.is_empty() {
        api_message.clone()
    } else if !err.message.is_empty() {
        normalize_text_str(&err.message)
    } else {
        "Yêu cầu Spotify thất bại".to_string()
    };
    let reauth_required =
        err.reauth_required || code == "SPOTIFY_REAUTH_REQUIRED" || oauth_code == "invalid_grant";
    let retry_ms = if err.retry_after_ms != 0 {
        err.retry_after_ms
    } else {
        spotify_retry_after_ms(err)
    };
    if reauth_required || status_code == 401 || code == "SPOTIFY_REFRESH_TOKEN_MISSING" {
        message = "Phiên đăng nhập Spotify đã hết hạn, vui lòng kết nối lại Spotify.".into();
    } else if status_code == 429 {
        let seconds = ((retry_ms as f64) / 1000.0).ceil().max(1.0) as u64;
        message = if api_reason == "QUOTA_EXCEEDED" {
            "Hạn mức API dùng chung của tài khoản nhà phát triển Spotify đã hết, vui lòng thử lại sau.".into()
        } else {
            format!("Gửi yêu cầu Spotify quá nhanh, vui lòng thử lại sau khoảng {seconds} giây.")
        };
    } else if status_code == 403 {
        message = "Spotify đã từ chối ứng dụng phát triển hiện tại. Hãy xác nhận chủ sở hữu App dùng gói Premium và tài khoản đăng nhập đã được thêm vào Users Management.".into();
    } else if status_code == 404 {
        message = "Không tìm thấy playlist Spotify này; có thể playlist đã bị xóa, đặt riêng tư hoặc tài khoản hiện tại không có quyền truy cập.".into();
    } else if status_code == 500 || status_code == 502 || status_code == 503 {
        message = "Dịch vụ Spotify tạm thời không khả dụng, Mineradio đã thử lại giới hạn, vui lòng thử lại sau.".into();
    } else if RE_SCOPE_ERR.as_ref().is_some_and(|re| {
        re.is_match(if !api_message.is_empty() {
            &api_message
        } else {
            &code
        })
    }) {
        message = "Quyền ủy quyền Spotify chưa đủ, vui lòng kết nối lại Spotify rồi đồng bộ lại playlist.".into();
    }
    let mut out = IndexMap::new();
    out.insert("error".into(), Value::String(code));
    out.insert("message".into(), Value::String(message));
    out.insert("statusCode".into(), Value::from(status_code));
    out.insert("spotifyApiMessage".into(), Value::String(api_message));
    out.insert("spotifyApiReason".into(), Value::String(api_reason.clone()));
    out.insert(
        "quotaExceeded".into(),
        Value::Bool(api_reason == "QUOTA_EXCEEDED"),
    );
    out.insert(
        "retryAfterSeconds".into(),
        Value::from(((retry_ms as f64) / 1000.0).ceil() as u64),
    );
    out.insert("reauthRequired".into(), Value::Bool(reauth_required));
    out
}

fn spotify_image(images: &Value) -> String {
    let Some(arr) = images.as_array() else {
        return String::new();
    };
    let mut best_url = String::new();
    let mut best_width = f64::NEG_INFINITY;
    for item in arr {
        if let Some(u) = item.get("url").and_then(Value::as_str)
            && !u.is_empty()
        {
            let w = item
                .get("width")
                .map(js_number)
                .filter(|n| n.is_finite())
                .unwrap_or(0.0);
            if w > best_width {
                best_width = w;
                best_url = u.to_string();
            }
        }
    }
    best_url
}

fn map_spotify_track(track: &Value, index: usize, query: &str) -> Option<Value> {
    let id = normalize_text(track.get("id").unwrap_or(&Value::Null));
    let name = normalize_text(track.get("name").unwrap_or(&Value::Null));
    if id.is_empty() || name.is_empty() || track.get("is_local").is_some_and(js_is_truthy) {
        return None;
    }
    let album = track.get("album");
    let artists: Vec<Value> = track
        .get("artists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let aname = normalize_text(a.get("name").unwrap_or(&Value::Null));
                    if aname.is_empty() {
                        return None;
                    }
                    let aid = normalize_text(a.get("id").unwrap_or(&Value::Null));
                    let mut m = IndexMap::new();
                    m.insert("id".into(), Value::String(aid.clone()));
                    m.insert("name".into(), Value::String(aname));
                    m.insert("mid".into(), Value::String(aid));
                    m.insert(
                        "uri".into(),
                        Value::String(normalize_text(a.get("uri").unwrap_or(&Value::Null))),
                    );
                    Some(map_to_value(m))
                })
                .collect()
        })
        .unwrap_or_default();
    let artist_text = artists
        .iter()
        .filter_map(|a| a.get("name").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" / ");
    let dur_ms = track
        .get("duration_ms")
        .map(js_number)
        .filter(|n| n.is_finite())
        .unwrap_or(0.0);
    let dur_sec = js::math_round(dur_ms / 1000.0).max(0.0);
    let popularity = track
        .get("popularity")
        .map(js_number)
        .filter(|n| n.is_finite())
        .unwrap_or(0.0);
    let uri = normalize_text(track.get("uri").unwrap_or(&Value::Null));

    let mut restriction = IndexMap::new();
    restriction.insert("category".into(), Value::String("provider_limited".into()));
    restriction.insert(
        "reason".into(),
        Value::String("spotify_metadata_only".into()),
    );
    restriction.insert("message".into(), Value::String("Spotify Web API chính thức hiện đóng vai trò nguồn tìm kiếm và playlist; khi phát hệ thống sẽ tự động tìm bản phát khả dụng khác.".into()));
    restriction.insert("action".into(), Value::String("switch_source".into()));

    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("source".into(), Value::String("spotify".into()));
    out.insert("type".into(), Value::String("spotify".into()));
    out.insert("id".into(), Value::String(id.clone()));
    out.insert("providerSongId".into(), Value::String(id.clone()));
    out.insert("spotifyId".into(), Value::String(id));
    out.insert("uri".into(), Value::String(uri.clone()));
    out.insert("spotifyUri".into(), Value::String(uri));
    out.insert(
        "spotifyUrl".into(),
        Value::String(
            track
                .get("external_urls")
                .and_then(|e| e.get("spotify"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
    );
    out.insert("name".into(), Value::String(name));
    out.insert("artist".into(), Value::String(artist_text));
    out.insert("artists".into(), Value::Array(artists));
    out.insert(
        "album".into(),
        Value::String(normalize_text(
            album.and_then(|a| a.get("name")).unwrap_or(&Value::Null),
        )),
    );
    out.insert(
        "albumId".into(),
        Value::String(normalize_text(
            album.and_then(|a| a.get("id")).unwrap_or(&Value::Null),
        )),
    );
    out.insert(
        "albumUri".into(),
        Value::String(normalize_text(
            album.and_then(|a| a.get("uri")).unwrap_or(&Value::Null),
        )),
    );
    out.insert(
        "cover".into(),
        Value::String(
            album
                .and_then(|a| a.get("images"))
                .map(spotify_image)
                .unwrap_or_default(),
        ),
    );
    out.insert("duration".into(), js::number(dur_sec));
    out.insert("durationMs".into(), js::number(dur_ms));
    out.insert("popularity".into(), js::number(popularity));
    out.insert(
        "explicit".into(),
        Value::Bool(track.get("explicit").is_some_and(js_is_truthy)),
    );
    out.insert("fee".into(), Value::from(0));
    out.insert("playable".into(), Value::Bool(false));
    out.insert(
        "playbackMode".into(),
        Value::String("recommend-match".into()),
    );
    out.insert(
        "recommendationSource".into(),
        Value::String("spotify-web-api".into()),
    );
    out.insert("spotifyRank".into(), Value::from(index as u64));
    out.insert("spotifyQuery".into(), Value::String(query.into()));
    out.insert(
        "previewUrl".into(),
        Value::String(
            track
                .get("preview_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
    );
    out.insert("restriction".into(), map_to_value(restriction));
    Some(map_to_value(out))
}

fn dedupe_spotify_songs(songs: Vec<Value>) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for song in songs {
        let id = song.get("id").and_then(Value::as_str).unwrap_or("");
        let name = song.get("name").and_then(Value::as_str).unwrap_or("");
        let artist = song.get("artist").and_then(Value::as_str).unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let key = format!(
            "{id}|{}|{}",
            normalize_text_str(name).to_lowercase(),
            normalize_text_str(artist).to_lowercase()
        );
        if seen.insert(key) {
            out.push(song);
        }
    }
    out
}

pub fn normalize_spotify_profile_map(profile: &Value) -> IndexMap<String, Value> {
    let product = normalize_text(profile.get("product").unwrap_or(&Value::Null)).to_lowercase();
    let is_premium = product == "premium";
    let display_name = normalize_text(profile.get("display_name").unwrap_or(&Value::Null));
    let nickname = if display_name.is_empty() {
        "Spotify".into()
    } else {
        display_name
    };
    let vip_label = if is_premium {
        "Premium".into()
    } else if !product.is_empty() {
        product.to_uppercase()
    } else {
        "Chưa rõ gói".into()
    };
    let mut out = IndexMap::new();
    out.insert(
        "userId".into(),
        Value::String(normalize_text(profile.get("id").unwrap_or(&Value::Null))),
    );
    out.insert(
        "accountId".into(),
        Value::String(normalize_text(
            profile.get("account_id").unwrap_or(&Value::Null),
        )),
    );
    out.insert("nickname".into(), Value::String(nickname));
    out.insert(
        "avatar".into(),
        Value::String(profile.get("images").map(spotify_image).unwrap_or_default()),
    );
    out.insert(
        "country".into(),
        Value::String(normalize_text(
            profile.get("country").unwrap_or(&Value::Null),
        )),
    );
    out.insert(
        "product".into(),
        Value::String(if product.is_empty() {
            "unknown".into()
        } else {
            product.clone()
        }),
    );
    out.insert(
        "vipType".into(),
        Value::from(if is_premium { 1 } else { 0 }),
    );
    out.insert(
        "vipLevel".into(),
        Value::String(if is_premium {
            "vip".into()
        } else {
            "none".into()
        }),
    );
    out.insert("vipLabel".into(), Value::String(vip_label));
    out.insert("membershipKnown".into(), Value::Bool(!product.is_empty()));
    out.insert("isVip".into(), Value::Bool(is_premium));
    out.insert("isSvip".into(), Value::Bool(false));
    out
}

fn map_spotify_playlist(item: &Value, profile: &Value) -> Option<Value> {
    let id = normalize_text(item.get("id").unwrap_or(&Value::Null));
    if id.is_empty() {
        return None;
    }
    let owner = item.get("owner");
    let owner_id = normalize_text(owner.and_then(|o| o.get("id")).unwrap_or(&Value::Null));
    let profile_id = normalize_text(profile.get("id").unwrap_or(&Value::Null));
    let owned = !profile_id.is_empty() && owner_id == profile_id;
    let name = {
        let n = normalize_text(item.get("name").unwrap_or(&Value::Null));
        if n.is_empty() {
            "Spotify Playlist".into()
        } else {
            n
        }
    };
    let creator = {
        let c = normalize_text(
            first_truthy_value(&[
                owner.and_then(|o| o.get("display_name")),
                owner.and_then(|o| o.get("id")),
            ])
            .unwrap_or(&Value::Null),
        );
        if c.is_empty() { "Spotify".into() } else { c }
    };
    let track_count = item
        .get("items")
        .and_then(|i| i.get("total"))
        .or_else(|| item.get("tracks").and_then(|t| t.get("total")))
        .map(js_number)
        .filter(|n| n.is_finite() && *n != 0.0)
        .unwrap_or(0.0);

    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("source".into(), Value::String("spotify".into()));
    out.insert("id".into(), Value::String(id));
    out.insert("name".into(), Value::String(name));
    out.insert(
        "cover".into(),
        Value::String(item.get("images").map(spotify_image).unwrap_or_default()),
    );
    out.insert("creator".into(), Value::String(creator));
    out.insert("trackCount".into(), js::number(track_count));
    out.insert("playCount".into(), Value::from(0));
    out.insert("subscribed".into(), Value::Bool(!owned));
    out.insert(
        "shelfPane".into(),
        Value::String(if owned { "mine".into() } else { "fav".into() }),
    );
    out.insert(
        "public".into(),
        item.get("public").cloned().unwrap_or_else(js::undefined),
    );
    out.insert(
        "collaborative".into(),
        Value::Bool(item.get("collaborative").is_some_and(js_is_truthy)),
    );
    out.insert(
        "spotifyUrl".into(),
        Value::String(
            item.get("external_urls")
                .and_then(|e| e.get("spotify"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
    );
    out.insert(
        "spotifyUri".into(),
        Value::String(normalize_text(item.get("uri").unwrap_or(&Value::Null))),
    );
    Some(map_to_value(out))
}

pub fn spotify_library_uri(ty_val: &Value, val: &Value) -> String {
    let ty_raw = normalize_text(ty_val).to_lowercase();
    let ty = if ty_raw.is_empty() {
        "track".to_string()
    } else {
        ty_raw
    };
    let mut value = if let Some(obj) = val.as_object() {
        normalize_text(
            first_truthy_value(&[
                obj.get("spotifyUri"),
                obj.get("uri"),
                obj.get("spotifyId"),
                obj.get("providerSongId"),
                obj.get("albumId"),
                obj.get("id"),
            ])
            .unwrap_or(&Value::Null),
        )
    } else {
        normalize_text(val)
    };
    if RE_FULL_URI.as_ref().is_some_and(|re| re.is_match(&value)) {
        return value;
    }
    if let Some(re) = RE_URI_PREFIX.as_ref() {
        value = re.replace(&value, "").into_owned();
    }
    if !RE_ENTITY_TYPE.as_ref().is_some_and(|re| re.is_match(&ty)) || value.is_empty() {
        return String::new();
    }
    format!("spotify:{ty}:{value}")
}

fn require_spotify_scopes_at(required: &[&str], token_file: &str) -> Result<(), SpotifyError> {
    let req = unique_list(required.iter().map(|s| (*s).to_string()).collect());
    let granted = normalize_scopes(&Value::String(
        read_stored_spotify_token_at(token_file).scope,
    ));
    let missing: Vec<String> = req
        .into_iter()
        .filter(|s| !granted.iter().any(|g| g == s))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut err = SpotifyError::new(
        "SPOTIFY_WRITE_SCOPE_REQUIRED",
        "SPOTIFY_WRITE_SCOPE_REQUIRED",
    );
    err.status_code = 403;
    err.missing_scopes = missing;
    err.reauth_required = true;
    Err(err)
}

fn encode_uri_component(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// Resets in-memory Spotify token, profile, and search caches (used by tests).
pub fn reset_spotify_runtime_state_for_tests() {
    if let Ok(mut g) = CLIENT_TOKEN_CACHE.lock() {
        *g = ClientTokenCache::default();
    }
    if let Ok(mut g) = PROFILE_CACHE.lock() {
        *g = ProfileCache::default();
    }
    if let Ok(mut g) = SEARCH_CACHE.lock() {
        g.clear();
    }
}

/// Port of `getSpotifyConfig` (`spotify-api.js:297`).
pub fn get_spotify_config() -> Result<Value, String> {
    get_spotify_config_with(&get_oauth_config_struct(), &read_stored_spotify_token())
}

fn get_spotify_config_with(oauth: &OAuthConfig, token: &StoredToken) -> Result<Value, String> {
    let token_file_exists = !token.file.is_empty() && Path::new(&token.file).exists();
    let credentials_file_exists =
        !oauth.credentials_file.is_empty() && Path::new(&oauth.credentials_file).exists();
    let client_creds_ok = !oauth.client_id.is_empty() && !oauth.client_secret.is_empty();
    let oauth_ok = !oauth.client_id.is_empty()
        && oauth.client_id_valid
        && !oauth.redirect_uri.is_empty()
        && oauth.redirect_check.ok;
    let token_configured = !token.access_token.is_empty() || !token.refresh_token.is_empty();
    let local_config_missing =
        !token_configured && oauth.client_id.is_empty() && !credentials_file_exists;
    let message = if client_creds_ok || token_configured {
        "Đã kết nối Spotify Web API; khi phát nhạc hệ thống sẽ tự động khớp nguồn phát khả dụng."
    } else if local_config_missing {
        "Chưa kết nối Spotify: vui lòng dán Client ID để lưu cấu hình trước khi mở ủy quyền OAuth chính thức."
    } else {
        "Đã lưu Client ID Spotify, có thể mở ủy quyền OAuth chính thức; bản desktop dùng PKCE nên không lưu Client Secret."
    };
    let mut missing = Vec::new();
    let mut cc_missing = Vec::new();
    if oauth.client_id.is_empty() {
        missing.push(Value::String("SPOTIFY_CLIENT_ID".into()));
        cc_missing.push(Value::String("SPOTIFY_CLIENT_ID".into()));
    }
    if oauth.client_secret.is_empty() {
        cc_missing.push(Value::String("SPOTIFY_CLIENT_SECRET".into()));
    }
    let mut caps = IndexMap::new();
    caps.insert(
        "search".into(),
        Value::Bool(client_creds_ok || token_configured),
    );
    caps.insert(
        "metadata".into(),
        Value::Bool(client_creds_ok || token_configured),
    );
    caps.insert("lyric".into(), Value::Bool(false));
    caps.insert("playableUrl".into(), Value::Bool(false));
    caps.insert("userPlaylists".into(), Value::Bool(token_configured));
    caps.insert("likedTracks".into(), Value::Bool(token_configured));

    let token_ready = !token.access_token.is_empty() && now_ms() < token.expires_at - 30_000;
    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert(
        "configured".into(),
        Value::Bool(client_creds_ok || oauth_ok || token_configured),
    );
    out.insert("loggedIn".into(), Value::Bool(false));
    out.insert("clientId".into(), Value::String(oauth.client_id.clone()));
    out.insert(
        "clientSecret".into(),
        Value::String(oauth.client_secret.clone()),
    );
    out.insert(
        "redirectUri".into(),
        Value::String(oauth.redirect_uri.clone()),
    );
    out.insert("clientIdValid".into(), Value::Bool(oauth.client_id_valid));
    out.insert("redirectValid".into(), Value::Bool(oauth.redirect_check.ok));
    out.insert(
        "scopes".into(),
        Value::Array(oauth.scopes.iter().cloned().map(Value::String).collect()),
    );
    out.insert("scope".into(), Value::String(oauth.scope.clone()));
    out.insert("market".into(), Value::String(oauth.market.clone()));
    out.insert(
        "clientCredentialsConfigured".into(),
        Value::Bool(client_creds_ok),
    );
    out.insert("clientCredentialsMissing".into(), Value::Array(cc_missing));
    out.insert("oauthConfigured".into(), Value::Bool(oauth_ok));
    out.insert(
        "oauthMissing".into(),
        Value::Array(oauth.missing.iter().cloned().map(Value::String).collect()),
    );
    out.insert("tokenConfigured".into(), Value::Bool(token_configured));
    out.insert("tokenFileExists".into(), Value::Bool(token_file_exists));
    out.insert("tokenReady".into(), Value::Bool(token_ready));
    out.insert("authorizedAt".into(), Value::from(token.authorized_at));
    out.insert("tokenFile".into(), Value::String(token.file.clone()));
    out.insert(
        "credentialsFile".into(),
        Value::String(oauth.credentials_file.clone()),
    );
    out.insert(
        "credentialsFileExists".into(),
        Value::Bool(credentials_file_exists),
    );
    out.insert(
        "localConfigMissing".into(),
        Value::Bool(local_config_missing),
    );
    out.insert(
        "configSource".into(),
        Value::String(oauth.config_source.clone()),
    );
    out.insert("missing".into(), Value::Array(missing));
    out.insert(
        "playbackMode".into(),
        Value::String("recommend-match".into()),
    );
    out.insert("capabilities".into(), map_to_value(caps));
    out.insert("message".into(), Value::String(message.into()));
    Ok(map_to_value(out))
}

/// Port of `getSpotifyOAuthConfig` (`spotify-api.js:258`).
pub fn get_spotify_o_auth_config() -> Result<Value, String> {
    let oauth = get_oauth_config_struct();
    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("configured".into(), Value::Bool(oauth.configured));
    out.insert("clientId".into(), Value::String(oauth.client_id));
    out.insert("clientSecret".into(), Value::String(oauth.client_secret));
    out.insert("redirectUri".into(), Value::String(oauth.redirect_uri));
    out.insert("clientIdValid".into(), Value::Bool(oauth.client_id_valid));
    out.insert("redirectValid".into(), Value::Bool(oauth.redirect_check.ok));
    out.insert("redirectCheck".into(), oauth.redirect_check.value);
    out.insert(
        "scopes".into(),
        Value::Array(oauth.scopes.into_iter().map(Value::String).collect()),
    );
    out.insert("scope".into(), Value::String(oauth.scope));
    out.insert("market".into(), Value::String(oauth.market));
    out.insert(
        "credentialsFile".into(),
        Value::String(oauth.credentials_file),
    );
    out.insert("configSource".into(), Value::String(oauth.config_source));
    out.insert(
        "missing".into(),
        Value::Array(oauth.missing.into_iter().map(Value::String).collect()),
    );
    Ok(map_to_value(out))
}

/// Port of `saveSpotifyConfig` (`spotify-api.js:139`).
pub fn save_spotify_config(input: Value) -> Result<Value, String> {
    save_spotify_config_at(input, &get_spotify_config_file())
}

fn save_spotify_config_at(input: Value, file_path: &str) -> Result<Value, String> {
    let client_id = normalize_text(
        first_truthy_value(&[
            input.get("clientId"),
            input.get("client_id"),
            input.get("id"),
        ])
        .unwrap_or(&Value::Null),
    );
    let redirect_uri = {
        let r = normalize_text(
            first_truthy_value(&[
                input.get("redirectUri"),
                input.get("redirect_uri"),
                input.get("callbackUrl"),
                input.get("callback_url"),
            ])
            .unwrap_or(&Value::Null),
        );
        if r.is_empty() {
            DEFAULT_SPOTIFY_REDIRECT_URI.into()
        } else {
            r
        }
    };
    let scopes = normalize_scopes(
        first_truthy_value(&[input.get("scopes"), input.get("scope")]).unwrap_or(&Value::Null),
    );
    let default_market = first_env(&["MINERADIO_SPOTIFY_MARKET", "SPOTIFY_MARKET"]);
    let market = {
        let m = normalize_text(
            first_truthy_value(&[input.get("market"), input.get("country")])
                .unwrap_or(&Value::Null),
        );
        if !m.is_empty() {
            m
        } else if !default_market.is_empty() {
            default_market
        } else {
            "US".into()
        }
    }
    .to_uppercase();

    if client_id.is_empty() {
        return Err("SPOTIFY_CLIENT_ID_REQUIRED".into());
    }
    if !spotify_client_id_looks_valid(&client_id) {
        return Err("SPOTIFY_CLIENT_ID_INVALID".into());
    }
    if !inspect_spotify_redirect_uri(&redirect_uri).ok {
        return Err("SPOTIFY_REDIRECT_URI_INVALID".into());
    }

    let eff_scopes: Vec<String> = if scopes.is_empty() {
        DEFAULT_SPOTIFY_SCOPES
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    } else {
        scopes
    };
    let file = file_path.to_string();
    let mut inner = IndexMap::new();
    inner.insert("clientId".into(), Value::String(client_id.clone()));
    inner.insert("redirectUri".into(), Value::String(redirect_uri.clone()));
    inner.insert(
        "scopes".into(),
        Value::Array(eff_scopes.iter().cloned().map(Value::String).collect()),
    );
    inner.insert("market".into(), Value::String(market.clone()));
    let mut wrapper = IndexMap::new();
    wrapper.insert("spotify".into(), map_to_value(inner));
    write_json_file(&file, &map_to_value(wrapper)).map_err(String::from)?;

    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("ok".into(), Value::Bool(true));
    out.insert("saved".into(), Value::Bool(true));
    out.insert("credentialsFile".into(), Value::String(file));
    out.insert("credentialsFileExists".into(), Value::Bool(true));
    out.insert("clientId".into(), Value::String(client_id));
    out.insert("redirectUri".into(), Value::String(redirect_uri));
    out.insert("scope".into(), Value::String(eff_scopes.join(" ")));
    out.insert("market".into(), Value::String(market));
    Ok(map_to_value(out))
}

/// Port of `buildSpotifyOAuthAuthorizeUrl` (`spotify-api.js:830`).
pub fn build_spotify_o_auth_authorize_url(options: Value) -> Result<Value, String> {
    let cfg = get_oauth_config_struct();
    if !cfg.configured {
        return Err("SPOTIFY_OAUTH_NOT_CONFIGURED".into());
    }
    let code_challenge = normalize_text(
        first_truthy_value(&[options.get("codeChallenge"), options.get("code_challenge")])
            .unwrap_or(&Value::Null),
    );
    if code_challenge.is_empty() {
        return Err("SPOTIFY_PKCE_CHALLENGE_REQUIRED".into());
    }
    let redirect_uri = {
        let r = normalize_text(options.get("redirectUri").unwrap_or(&Value::Null));
        if r.is_empty() { cfg.redirect_uri } else { r }
    };
    let scope = {
        let s = normalize_text(options.get("scope").unwrap_or(&Value::Null));
        if !s.is_empty() {
            s
        } else if !cfg.scope.is_empty() {
            cfg.scope
        } else {
            DEFAULT_SPOTIFY_SCOPES.join(" ")
        }
    };
    let base = std::env::var("SPOTIFY_ACCOUNTS_BASE")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://accounts.spotify.com".to_string());
    let mut url = Url::parse(&format!("{base}/authorize")).map_err(|e| e.to_string())?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("client_id", &cfg.client_id);
        qp.append_pair("response_type", "code");
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("code_challenge_method", "S256");
        qp.append_pair("code_challenge", &code_challenge);
        qp.append_pair("scope", &scope);
        if let Some(st) = options.get("state").filter(|v| js_is_truthy(v)) {
            qp.append_pair("state", &js_to_string(st));
        }
        if options.get("showDialog").is_some_and(js_is_truthy) {
            qp.append_pair("show_dialog", "true");
        }
    }
    Ok(Value::String(url.to_string()))
}

/// Port of `exchangeSpotifyOAuthCode` (`spotify-api.js:858`).
pub async fn exchange_spotify_o_auth_code(options: Value) -> Result<Value, String> {
    SpotifyClient::new()?
        .exchange_oauth_code(&options)
        .await
        .map_err(Into::into)
}

/// Port of `saveSpotifyOAuthToken` (`spotify-api.js:215`).
pub fn save_spotify_o_auth_token(payload: Value) -> Result<Value, String> {
    save_spotify_oauth_token_inner(&payload).map_err(Into::into)
}

/// Port of `clearSpotifyToken` (`spotify-api.js:247`).
pub fn clear_spotify_token() -> Result<Value, String> {
    clear_spotify_token_inner().map_err(Into::into)
}

/// Port of `handleSpotifyStatus` (`spotify-api.js:881`).
pub async fn handle_spotify_status() -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_status()
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifySetupDiagnostics` (`spotify-api.js:940`).
pub async fn handle_spotify_setup_diagnostics() -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_setup_diagnostics()
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifySearch` (`spotify-api.js:1042`).
pub async fn handle_spotify_search(
    keywords: Value,
    limit: Value,
    offset: Value,
) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_search(&keywords, &limit, &offset)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyRecommendations` (`spotify-api.js:1098`).
pub async fn handle_spotify_recommendations(limit: Value) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_recommendations(&limit)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyUserPlaylists` (`spotify-api.js:1219`).
pub async fn handle_spotify_user_playlists(options: Value) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_user_playlists(&options)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyPlaylistTracks` (`spotify-api.js:1267`).
pub async fn handle_spotify_playlist_tracks(
    playlist_id: Value,
    opts: Value,
) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_playlist_tracks(&playlist_id, &opts)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyAlbumDetail` (`spotify-api.js:1382`).
pub async fn handle_spotify_album_detail(album_id: Value, opts: Value) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_album_detail(&album_id, &opts)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyLibraryCheck` (`spotify-api.js:1459`).
pub async fn handle_spotify_library_check(r#type: Value, values: Value) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_library_check(&r#type, &values)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyLibrarySet` (`spotify-api.js:1482`).
pub async fn handle_spotify_library_set(
    r#type: Value,
    value: Value,
    saved: Value,
) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_library_set(&r#type, &value, &saved)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyPlaylistAddSong` (`spotify-api.js:1502`).
pub async fn handle_spotify_playlist_add_song(
    playlist_id: Value,
    song: Value,
) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_playlist_add_song(&playlist_id, &song)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifyCreatePlaylist` (`spotify-api.js:1532`).
pub async fn handle_spotify_create_playlist(name: Value, opts: Value) -> Result<Value, String> {
    SpotifyClient::new()?
        .handle_create_playlist(&name, &opts)
        .await
        .map_err(Into::into)
}

/// Port of `handleSpotifySongUrl` (`spotify-api.js:1558`).
pub async fn handle_spotify_song_url(track: Value) -> Result<Value, String> {
    let id = normalize_text(
        first_truthy_value(&[
            track.get("id"),
            track.get("providerSongId"),
            track.get("spotifyId"),
        ])
        .unwrap_or(&Value::Null),
    );
    let mut restriction = IndexMap::new();
    restriction.insert("category".into(), Value::String("provider_limited".into()));
    restriction.insert(
        "reason".into(),
        Value::String("spotify_metadata_only".into()),
    );
    restriction.insert("message".into(), Value::String("Spotify Web API chính thức không cung cấp liên kết âm thanh trực tiếp cho Mineradio phát, hệ thống đang tự động chuyển nguồn.".into()));
    restriction.insert("action".into(), Value::String("switch_source".into()));

    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("id".into(), Value::String(id));
    out.insert("url".into(), Value::String(String::new()));
    out.insert("playable".into(), Value::Bool(false));
    out.insert(
        "playbackMode".into(),
        Value::String("recommend-match".into()),
    );
    out.insert("reason".into(), Value::String("provider_limited".into()));
    out.insert("restriction".into(), map_to_value(restriction));
    Ok(map_to_value(out))
}

/// Port of `handleSpotifyLyric` (`spotify-api.js:1576`).
pub async fn handle_spotify_lyric(id: Value) -> Result<Value, String> {
    let mut out = IndexMap::new();
    out.insert("provider".into(), Value::String("spotify".into()));
    out.insert("id".into(), Value::String(normalize_text(&id)));
    out.insert("lyric".into(), Value::String(String::new()));
    out.insert("tlyric".into(), Value::String(String::new()));
    out.insert("yrc".into(), Value::String(String::new()));
    out.insert("ytlrc".into(), Value::String(String::new()));
    out.insert("source".into(), Value::String("none".into()));
    out.insert(
        "message".into(),
        Value::String("Spotify Web API không cung cấp lời bài hát; Mineradio sẽ dùng nguồn lời đa nền tảng dự phòng.".into()),
    );
    Ok(map_to_value(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server<F>(
        handler: F,
    ) -> Result<(String, tokio::task::JoinHandle<()>), String>
    where
        F: Fn(&str, &str, &str) -> (u16, &'static str, Vec<(&'static str, &'static str)>, String)
            + Send
            + Sync
            + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let handler = Arc::new(handler);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let h = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 2048];
                    let mut header_end = None;
                    let mut content_len = 0usize;
                    loop {
                        let Ok(n) = sock.read(&mut tmp).await else {
                            return;
                        };
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if header_end.is_none()
                            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                            let hdrs = String::from_utf8_lossy(&buf[..pos]);
                            for line in hdrs.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(end) = header_end
                            && buf.len() >= end + content_len
                        {
                            break;
                        }
                    }
                    let req = String::from_utf8_lossy(&buf);
                    let first_line = req.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let path = parts.next().unwrap_or("/");
                    let body_str = header_end
                        .map(|e| String::from_utf8_lossy(&buf[e..]).into_owned())
                        .unwrap_or_default();
                    let (status, ct, extra_headers, body) = h(method, path, &body_str);
                    let mut resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in extra_headers {
                        resp.push_str(&format!("{k}: {v}\r\n"));
                    }
                    resp.push_str("\r\n");
                    resp.push_str(&body);
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        Ok((format!("http://{addr}"), handle))
    }

    #[test]
    fn validates_client_id_redirect_uri_and_profile_mapping() {
        assert!(RE_WHITESPACE.is_some());
        assert!(RE_CLIENT_ID.is_some());
        assert!(RE_SCOPE_SPLIT.is_some());
        assert!(RE_SCOPE_ERR.is_some());
        assert!(RE_TRANSIENT_ERR.is_some());
        assert!(RE_FULL_URI.is_some());
        assert!(RE_URI_PREFIX.is_some());
        assert!(RE_ENTITY_TYPE.is_some());
        assert!(RE_SPOTIFY_PREFIX.is_some());

        assert!(spotify_client_id_looks_valid(
            "0123456789abcdef0123456789abcdef"
        ));
        assert!(!spotify_client_id_looks_valid("not a client id"));
        assert!(inspect_spotify_redirect_uri("http://127.0.0.1:43879/callback").ok);
        assert!(!inspect_spotify_redirect_uri("https://localhost/callback").ok);

        let p1 = normalize_spotify_profile_map(&serde_json::json!({ "id": "numeric-or-id-only" }));
        assert_eq!(p1.get("nickname"), Some(&Value::String("Spotify".into())));
        let p2 = normalize_spotify_profile_map(
            &serde_json::json!({ "id": "user-id", "account_id": "stable-account", "display_name": "平台昵称" }),
        );
        assert_eq!(p2.get("nickname"), Some(&Value::String("平台昵称".into())));
        assert_eq!(
            p2.get("accountId"),
            Some(&Value::String("stable-account".into()))
        );
    }

    #[tokio::test]
    async fn resilience_singleflight_refresh_401_429_503_and_writes() -> Result<(), String> {
        let tmp_dir = std::env::temp_dir().join(format!("mineradio-spotify-rs-{}", now_ms()));
        std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
        let cfg_file = tmp_dir.join(".spotify-credentials.json");
        let tok_file = tmp_dir.join(".spotify-token.json");
        let valid_client_id = "0123456789abcdef0123456789abcdef";

        let refresh_calls = Arc::new(AtomicUsize::new(0));
        let api_calls = Arc::new(AtomicUsize::new(0));
        let rate_calls = Arc::new(AtomicUsize::new(0));
        let transient_calls = Arc::new(AtomicUsize::new(0));
        let rc = Arc::clone(&refresh_calls);
        let ac = Arc::clone(&api_calls);
        let rlc = Arc::clone(&rate_calls);
        let tc = Arc::clone(&transient_calls);

        let (base, handle) = spawn_mock_server(move |method, path, body| {
            if path.starts_with("/api/token") {
                rc.fetch_add(1, Ordering::SeqCst);
                if body.contains("invalid-refresh") {
                    return (
                        400,
                        "application/json",
                        vec![],
                        r#"{"error":"invalid_grant","error_description":"Refresh token expired"}"#.into(),
                    );
                }
                return (
                    200,
                    "application/json",
                    vec![],
                    r#"{"access_token":"refreshed-once","expires_in":3600}"#.into(),
                );
            }
            if path.starts_with("/v1/me/library/contains") {
                return (200, "application/json", vec![], "[true,false]".into());
            }
            if path.starts_with("/v1/me/library") && method == "PUT" {
                return (200, "application/json", vec![], String::new());
            }
            if path.starts_with("/v1/me/tracks") {
                return (200, "application/json", vec![], r#"{"items":[],"total":0}"#.into());
            }
            if path.starts_with("/v1/me/playlists") && method == "GET" {
                return (200, "application/json", vec![], r#"{"items":[],"total":0}"#.into());
            }
            if path.starts_with("/v1/me/playlists") && method == "POST" {
                return (
                    201,
                    "application/json",
                    vec![],
                    r#"{"id":"playlist-new","name":"New List","owner":{"id":"owner-1"},"items":{"total":0}}"#.into(),
                );
            }
            if path.starts_with("/v1/playlists/playlist-1/items") && method == "POST" {
                return (201, "application/json", vec![], r#"{"snapshot_id":"snap-1"}"#.into());
            }
            if path.starts_with("/v1/me") {
                let n = tc.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    return (503, "application/json", vec![], r#"{"error":{"status":503,"message":"temp"}}"#.into());
                }
                return (
                    200,
                    "application/json",
                    vec![],
                    r#"{"id":"owner-1","display_name":"Diagnostic User","product":"premium"}"#.into(),
                );
            }
            if path.starts_with("/v1/search") {
                let n = rlc.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    return (
                        429,
                        "application/json",
                        vec![("retry-after", "0.01")],
                        r#"{"error":{"status":429,"message":"slow down"}}"#.into(),
                    );
                }
                let _ = ac.fetch_add(1, Ordering::SeqCst);
                return (
                    200,
                    "application/json",
                    vec![],
                    r#"{"tracks":{"items":[{"id":"t1","name":"Song 1","uri":"spotify:track:t1","duration_ms":180000,"artists":[{"id":"a1","name":"Artist 1"}],"album":{"id":"al1","name":"Album 1","images":[]}}],"total":1,"next":null}}"#.into(),
                );
            }
            (404, "text/plain", vec![], String::new())
        })
        .await?;

        let client = SpotifyClient::with_bases(&base, format!("{base}/v1"))?.with_overrides(
            cfg_file.to_string_lossy().as_ref(),
            tok_file.to_string_lossy().as_ref(),
            valid_client_id,
        );

        assert_eq!(
            client
                .save_config(serde_json::json!({ "clientId": "bad" }))
                .err()
                .as_deref(),
            Some("SPOTIFY_CLIENT_ID_INVALID")
        );
        client.save_config(serde_json::json!({
            "clientId": valid_client_id,
            "clientSecret": "must-not-be-stored"
        }))?;
        let saved_cfg_text = std::fs::read_to_string(&cfg_file).map_err(|e| e.to_string())?;
        assert!(!saved_cfg_text.contains("must-not-be-stored"));

        reset_spotify_runtime_state_for_tests();
        client.save_token(&serde_json::json!({
            "access_token": "expired-access",
            "refresh_token": "refresh-one",
            "expiresAt": now_ms() - 1000,
            "scope": "user-read-private user-library-read user-library-modify playlist-read-private playlist-modify-private",
            "newAuthorization": true
        }))?;

        let mut futs = Vec::new();
        for _ in 0..12 {
            futs.push(client.get_user_access_token());
        }
        let tokens = futures::future::join_all(futs).await;
        for t in tokens {
            assert_eq!(t?, "refreshed-once");
        }
        assert_eq!(refresh_calls.load(Ordering::SeqCst), 1);

        let diag = client.handle_setup_diagnostics().await?;
        assert_eq!(diag["ready"], true);
        assert_eq!(diag["product"], "premium");
        assert_eq!(transient_calls.load(Ordering::SeqCst), 2);

        let search = client
            .handle_search(
                &Value::String("test".into()),
                &Value::from(5),
                &Value::from(0),
            )
            .await?;
        assert_eq!(search["songs"][0]["id"], "t1");
        assert_eq!(rate_calls.load(Ordering::SeqCst), 2);

        let checked = client
            .handle_library_check(
                &Value::String("track".into()),
                &serde_json::json!(["track-1", "track-2"]),
            )
            .await?;
        assert_eq!(checked["liked"]["track-1"], true);
        assert_eq!(checked["liked"]["track-2"], false);

        let added = client
            .handle_playlist_add_song(
                &Value::String("playlist-1".into()),
                &serde_json::json!({ "spotifyId": "track-2" }),
            )
            .await?;
        assert_eq!(added["snapshotId"], "snap-1");

        let created = client
            .handle_create_playlist(
                &Value::String("New List".into()),
                &serde_json::json!({ "public": false }),
            )
            .await?;
        assert_eq!(created["playlist"]["id"], "playlist-new");

        // Verify invalid_grant clears token file and flags reauthRequired
        reset_spotify_runtime_state_for_tests();
        client.save_token(&serde_json::json!({
            "access_token": "expired",
            "refresh_token": "invalid-refresh",
            "expiresAt": now_ms() - 1000,
            "newAuthorization": true
        }))?;
        let reauth_err = client.get_user_access_token().await.err();
        assert!(
            reauth_err
                .as_ref()
                .is_some_and(|e| e.reauth_required && e.code == "SPOTIFY_REAUTH_REQUIRED")
        );
        assert!(!tok_file.exists());

        handle.abort();
        let _ = std::fs::remove_dir_all(&tmp_dir);
        Ok(())
    }
}
