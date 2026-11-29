//! Static file serving from `public/` and `build/icon.ico` with path-traversal protection.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

use crate::state::AppState;

pub fn mime_type_for_path(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "bin" => "application/octet-stream",
        "gif" => "image/gif",
        "woff2" => "font/woff2",
        _ => "text/plain; charset=utf-8",
    }
}

fn resolve_lexical_under(base: &Path, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for seg in rel.replace('\\', "/").split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            out.pop();
        } else {
            out.push(seg);
        }
    }
    out
}

pub async fn serve_static_request(state: &AppState, url_path: &str) -> Response {
    if url_path == "/favicon.ico" {
        let icon = state.config.root_dir.join("build").join("icon.ico");
        return serve_file_bytes(&icon, Some(&icon)).await;
    }

    let rel = if url_path == "/" {
        "index.html"
    } else {
        url_path.trim_start_matches('/')
    };
    if rel.contains('\0') {
        return forbidden_response();
    }

    let public_base = std::fs::canonicalize(&state.config.public_dir)
        .unwrap_or_else(|_| state.config.public_dir.clone());
    let candidate = resolve_lexical_under(&public_base, rel);

    // Lexical containment check before touching filesystem.
    for comp in candidate.components() {
        if matches!(comp, Component::ParentDir) {
            return forbidden_response();
        }
    }
    if candidate != public_base && !candidate.starts_with(&public_base) {
        return forbidden_response();
    }

    let build_icon = state.config.root_dir.join("build").join("icon.ico");
    let canonical_target = match tokio::fs::canonicalize(&candidate).await {
        Ok(p) => p,
        Err(_) => return not_found_response(),
    };
    let canonical_icon = tokio::fs::canonicalize(&build_icon).await.ok();
    let inside_public =
        canonical_target == public_base || canonical_target.starts_with(&public_base);
    let is_icon = canonical_icon
        .as_ref()
        .is_some_and(|icon| *icon == canonical_target);

    if !inside_public && !is_icon {
        return forbidden_response();
    }

    serve_file_bytes(&canonical_target, None).await
}

async fn serve_file_bytes(file_path: &Path, _allowed_icon: Option<&Path>) -> Response {
    let Ok(bytes) = tokio::fs::read(file_path).await else {
        return not_found_response();
    };
    let mime = mime_type_for_path(file_path);
    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    if let Ok(ct) = HeaderValue::from_str(mime) {
        headers.insert(header::CONTENT_TYPE, ct);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate, proxy-revalidate"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(header::EXPIRES, HeaderValue::from_static("0"));
    resp
}

fn forbidden_response() -> Response {
    let mut resp = Response::new(Body::from("Forbidden"));
    *resp.status_mut() = StatusCode::FORBIDDEN;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    resp
}

pub fn not_found_response() -> Response {
    let mut resp = Response::new(Body::from("Not Found"));
    *resp.status_mut() = StatusCode::NOT_FOUND;
    resp
}
