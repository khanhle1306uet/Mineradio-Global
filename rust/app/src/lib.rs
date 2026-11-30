//! Pure-Rust Mineradio backend library shared by standalone `server` and desktop embeds.

pub extern crate reqwest_client as reqwest;
extern crate self as mineradio_app;

pub mod beatmap_cache;
pub mod bundle;
pub mod hls;
pub mod http_util;
pub mod listen_sync;
pub mod server_routes;
pub mod ssrf;
pub mod state;
pub mod static_files;
pub mod units;
pub mod weather;

#[cfg(test)]
mod tests;

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::serve::ListenerExt;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub use state::{AppState, ServerConfig, global_state, set_global_state};

/// Error returned when starting or running the Mineradio HTTP server.
#[derive(Debug, Clone)]
pub struct ServerError {
    pub message: String,
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ServerError {}

impl From<String> for ServerError {
    fn from(message: String) -> Self {
        Self { message }
    }
}

/// Handle to a running embedded or standalone Mineradio HTTP server.
pub struct BoundServer {
    pub addr: SocketAddr,
    pub url: String,
    shutdown_tx: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl BoundServer {
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn base_url(&self) -> &str {
        &self.url
    }

    /// Gracefully shuts down the server and awaits completion of its task.
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.task.take() {
            let _ = handle.await;
        }
    }

    /// Waits for `signal` (or background task exit), then gracefully stops the server.
    pub async fn run_until<F>(mut self, signal: F)
    where
        F: Future<Output = ()> + Send,
    {
        if let Some(handle) = self.task.take() {
            let mut handle = handle;
            tokio::select! {
                _ = signal => {
                    if let Some(tx) = self.shutdown_tx.take() {
                        let _ = tx.send(());
                    }
                    let _ = handle.await;
                }
                _ = &mut handle => {
                    self.shutdown_tx.take();
                }
            }
        }
    }
}

impl Drop for BoundServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Builds the full pure-Rust Axum router with global CORS preflight handling.
pub fn build_router() -> Router {
    units::router().layer(axum::middleware::from_fn(
        http_util::cors_preflight_middleware,
    ))
}

/// Initializes [`AppState`] from `config`, binds a TCP listener (including `port: 0`),
/// and spawns the Mineradio HTTP server in-process.
pub async fn start_embedded_server(config: ServerConfig) -> Result<BoundServer, ServerError> {
    let host_ip: IpAddr = config
        .host
        .parse()
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let bind_addr = SocketAddr::from((host_ip, config.port));

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .map_err(|e| ServerError {
            message: format!("Failed to bind {bind_addr}: {e}"),
        })?;
    start_embedded_server_on_listener(config, listener).await
}

/// Initializes [`AppState`] from `config` and spawns the Mineradio HTTP server on an
/// already-bound [`tokio::net::TcpListener`] (useful for deterministic port probing).
pub async fn start_embedded_server_on_listener(
    mut config: ServerConfig,
    listener: tokio::net::TcpListener,
) -> Result<BoundServer, ServerError> {
    let local_addr = listener.local_addr().map_err(|e| ServerError {
        message: format!("Failed to read bound address: {e}"),
    })?;
    config.port = local_addr.port();

    let app_state = AppState::build(config).map_err(ServerError::from)?;
    set_global_state(Arc::new(app_state));

    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });

    let display_host = if local_addr.ip().is_unspecified() {
        "127.0.0.1".to_string()
    } else {
        local_addr.ip().to_string()
    };
    let url = format!("http://{display_host}:{}", local_addr.port());

    let (tx, rx) = oneshot::channel::<()>();
    let app = build_router();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            })
            .await;
    });

    Ok(BoundServer {
        addr: local_addr,
        url,
        shutdown_tx: Some(tx),
        task: Some(task),
    })
}
