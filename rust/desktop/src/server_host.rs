use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use mineradio_app::{BoundServer, ServerConfig};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::local_music::{LocalImportInput, LocalMusicLibrary};
use crate::state::{
    AppPaths, CURRENT_FX_AUTOSAVE_MAX_BYTES, CacheSettings, DesktopState,
    read_current_fx_autosave_file, write_current_fx_autosave_file,
};
use crate::wallpaper::WallpaperEngineLibrary;

#[derive(Clone)]
pub struct HelperServerState {
    pub desktop_token: String,
    pub app_origin: String,
    pub user_data_dir: std::path::PathBuf,
    pub local_library: Arc<LocalMusicLibrary>,
    pub wallpaper_library: Arc<WallpaperEngineLibrary>,
    pub fx_flush_notify: Arc<tokio::sync::Notify>,
}

static HELPER_STATE: OnceLock<Arc<DesktopState>> = OnceLock::new();

pub fn register_desktop_state_for_protocols(state: Arc<DesktopState>) {
    let _ = HELPER_STATE.set(state);
}

pub fn desktop_state_for_protocols() -> Option<&'static Arc<DesktopState>> {
    HELPER_STATE.get()
}

pub fn configure_server_environment(paths: &AppPaths, cache: &CacheSettings) {
    // SAFETY: called once during single-threaded Tauri setup before spawning worker tasks.
    unsafe {
        std::env::set_var("HOST", "127.0.0.1");
        std::env::set_var("MINERADIO_BEAT_CACHE_DIR", &cache.beatmaps_path);
        std::env::set_var(
            "CUEFIELD_FEEDBACK_FILE",
            paths.user_data_dir.join("cuefield-feedback.jsonl"),
        );
        std::env::set_var(
            "MINERADIO_LISTEN_SYNC_FILE",
            paths.user_data_dir.join("listen-sync-journal.json"),
        );
        std::env::set_var(
            "SPOTIFY_TOKEN_FILE",
            paths.user_data_dir.join(".spotify-token.json"),
        );
        if std::env::var_os("SPOTIFY_CONFIG_FILE").is_none()
            && std::env::var_os("MINERADIO_SPOTIFY_CONFIG_FILE").is_none()
        {
            std::env::set_var(
                "SPOTIFY_CONFIG_FILE",
                paths.user_data_dir.join(".spotify-credentials.json"),
            );
        }
    }
}

pub const DEFAULT_DESKTOP_APP_PORT: u16 = 17430;
const DESKTOP_APP_PORT_SPAN: u16 = 20;

async fn bind_deterministic_app_listener() -> Result<tokio::net::TcpListener, String> {
    if let Ok(raw_port) = std::env::var("MINERADIO_APP_PORT")
        && let Ok(env_port) = raw_port.trim().parse::<u16>()
        && env_port > 0
        && let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", env_port)).await
    {
        return Ok(listener);
    }

    for offset in 0..DESKTOP_APP_PORT_SPAN {
        let port = DEFAULT_DESKTOP_APP_PORT + offset;
        if let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            return Ok(listener);
        }
    }

    tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed to bind fallback app listener: {e}"))
}

pub async fn start_app_backend(
    paths: &AppPaths,
    cache: &CacheSettings,
) -> Result<BoundServer, String> {
    configure_server_environment(paths, cache);
    let listener = bind_deterministic_app_listener().await?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to read bound app port: {e}"))?
        .port();

    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port,
        root_dir: paths.root_dir.clone(),
        public_dir: paths.public_dir.clone(),
        beatmap_cache_dir: Path::new(&cache.beatmaps_path).to_path_buf(),
        cuefield_feedback_file: paths.user_data_dir.join("cuefield-feedback.jsonl"),
        listen_sync_file: paths.user_data_dir.join("listen-sync-journal.json"),
        app_version_override: Some(env!("CARGO_PKG_VERSION").to_string()),
        ffmpeg_path: std::env::var("MINERADIO_FFMPEG_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("FFMPEG_PATH")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            }),
    };

    mineradio_app::start_embedded_server_on_listener(config, listener)
        .await
        .map_err(|e| format!("Failed to start embedded Mineradio backend: {e}"))
}

pub struct BoundDesktopHelper {
    pub port: u16,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl Drop for BoundDesktopHelper {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub async fn start_desktop_helper_server(
    state: HelperServerState,
) -> Result<BoundDesktopHelper, String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed to bind desktop helper server: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to read helper addr: {e}"))?
        .port();

    let app = Router::new()
        .route(
            "/__desktop/fx-autosave",
            get(handle_fx_autosave_get)
                .post(handle_fx_autosave_post)
                .options(handle_cors_preflight),
        )
        .route(
            "/__desktop/local-media/{kind}/{id}",
            get(handle_local_media)
                .head(handle_local_media)
                .options(handle_cors_preflight),
        )
        .route(
            "/__desktop/wallpaper-media/{kind}/{id}",
            get(handle_wallpaper_media)
                .head(handle_wallpaper_media)
                .options(handle_cors_preflight),
        )
        .route(
            "/__desktop/local-library/import-upload",
            post(handle_local_library_upload).options(handle_cors_preflight),
        )
        .layer(DefaultBodyLimit::max(512 * 1024 * 1024))
        .with_state(state);

    let (tx, rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            })
            .await;
    });

    Ok(BoundDesktopHelper {
        port,
        shutdown_tx: Some(tx),
    })
}

fn check_token(
    state: &HelperServerState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> bool {
    let q = query.get("token").map(String::as_str).unwrap_or("");
    let h = headers
        .get("x-mineradio-desktop-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    !state.desktop_token.is_empty() && (q == state.desktop_token || h == state.desktop_token)
}

fn attach_cors_headers(resp: &mut Response, app_origin: &str) {
    let headers = resp.headers_mut();
    if let Ok(val) = HeaderValue::from_str(app_origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, HEAD, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Content-Type, Range, X-Mineradio-Desktop-Token"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
        HeaderValue::from_static("true"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
}

fn json_resp(status: StatusCode, val: Value, app_origin: &str) -> Response {
    let body = serde_json::to_vec(&val).unwrap_or_else(|_| b"{}".to_vec());
    let mut resp = Response::new(Body::from(body));
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    attach_cors_headers(&mut resp, app_origin);
    resp
}

async fn handle_cors_preflight(State(state): State<HelperServerState>) -> Response {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::NO_CONTENT;
    attach_cors_headers(&mut resp, &state.app_origin);
    resp
}

async fn handle_fx_autosave_get(
    State(state): State<HelperServerState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if !check_token(&state, &headers, &query) {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "INVALID_DESKTOP_TOKEN" }),
            &state.app_origin,
        );
    }
    let payload = read_current_fx_autosave_file(&state.user_data_dir);
    json_resp(
        StatusCode::OK,
        json!({ "ok": true, "payload": payload }),
        &state.app_origin,
    )
}

async fn handle_fx_autosave_post(
    State(state): State<HelperServerState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> Response {
    if !check_token(&state, &headers, &query) {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "INVALID_DESKTOP_TOKEN" }),
            &state.app_origin,
        );
    }
    if body.len() > CURRENT_FX_AUTOSAVE_MAX_BYTES {
        return json_resp(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "ok": false, "error": "AUTOSAVE_PAYLOAD_TOO_LARGE" }),
            &state.app_origin,
        );
    }
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "INVALID_AUTOSAVE_PAYLOAD" }),
            &state.app_origin,
        );
    };
    let result = write_current_fx_autosave_file(&state.user_data_dir, &payload);
    state.fx_flush_notify.notify_waiters();
    json_resp(StatusCode::OK, result, &state.app_origin)
}

async fn handle_local_media(
    State(state): State<HelperServerState>,
    AxumPath((kind, id)): AxumPath<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let cap = query.get("cap").map(String::as_str).unwrap_or("");
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let is_head = method == Method::HEAD;
    let mut resp = state
        .local_library
        .serve_http_media(&kind, &id, cap, is_head, range)
        .await;
    attach_cors_headers(&mut resp, &state.app_origin);
    resp
}

async fn handle_wallpaper_media(
    State(state): State<HelperServerState>,
    AxumPath((kind, id)): AxumPath<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let token = query.get("token").map(String::as_str).unwrap_or("");
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let is_head = method == Method::HEAD;
    let mut resp = state
        .wallpaper_library
        .serve_http_media(&kind, &id, token, is_head, range)
        .await;
    attach_cors_headers(&mut resp, &state.app_origin);
    resp
}

async fn handle_local_library_upload(
    State(state): State<HelperServerState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    mut multipart: Multipart,
) -> Response {
    if !check_token(&state, &headers, &query) {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "count": 0, "tracks": [], "error": "INVALID_DESKTOP_TOKEN" }),
            &state.app_origin,
        );
    }
    let staging_dir = state
        .user_data_dir
        .join("local-music-library")
        .join("imported");
    if let Err(e) = tokio::fs::create_dir_all(&staging_dir).await {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "ok": false, "count": 0, "tracks": [], "error": format!("UPLOAD_DIR_FAILED: {e}") }),
            &state.app_origin,
        );
    }

    let mut inputs: Vec<LocalImportInput> = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        let raw_name = field
            .file_name()
            .unwrap_or("track")
            .replace('\0', "")
            .to_string();
        let rel_path = raw_name.replace('\\', "/");
        let base_name = Path::new(&rel_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("track")
            .chars()
            .map(|c| {
                if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                    '_'
                } else {
                    c
                }
            })
            .collect::<String>();
        let Ok(data) = field.bytes().await else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        let target = staging_dir.join(&base_name);
        if tokio::fs::write(&target, &data).await.is_err() {
            continue;
        }
        let ext = target
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase)
            .unwrap_or_default();
        if matches!(
            ext.as_str(),
            "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus"
        ) {
            inputs.push(LocalImportInput {
                path: target.to_string_lossy().into_owned(),
                relative_path: rel_path,
            });
        }
    }

    if inputs.is_empty() {
        return json_resp(
            StatusCode::OK,
            json!({ "ok": false, "count": 0, "tracks": [], "error": "NO_SUPPORTED_LOCAL_AUDIO" }),
            &state.app_origin,
        );
    }

    let result = state.local_library.import_files(inputs, false).await;
    json_resp(StatusCode::OK, result, &state.app_origin)
}

/// Custom `mineradio-local://` URI scheme handler for Tauri Webview.
pub fn handle_local_scheme_request(
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    tokio::spawn(async move {
        let Some(state) = desktop_state_for_protocols() else {
            let resp = tauri::http::Response::builder()
                .status(503)
                .body(Vec::new())
                .unwrap_or_default();
            responder.respond(resp);
            return;
        };
        let uri_str = request.uri().to_string();
        let method = request.method().as_str();
        let range = request
            .headers()
            .get("range")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let resp = state
            .local_library
            .serve_custom_scheme(&uri_str, method, range.as_deref())
            .await;
        responder.respond(resp);
    });
}

/// Custom `mineradio-wallpaper://` URI scheme handler for Tauri Webview.
pub fn handle_wallpaper_scheme_request(
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    tokio::spawn(async move {
        let Some(state) = desktop_state_for_protocols() else {
            let resp = tauri::http::Response::builder()
                .status(503)
                .body(Vec::new())
                .unwrap_or_default();
            responder.respond(resp);
            return;
        };
        let uri_str = request.uri().to_string();
        let method = request.method().as_str();
        let range = request
            .headers()
            .get("range")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let resp = state
            .wallpaper_library
            .serve_custom_scheme(&uri_str, method, range.as_deref())
            .await;
        responder.respond(resp);
    });
}
