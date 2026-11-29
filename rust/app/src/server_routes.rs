//! Core `server.js` HTTP routes, unified search/home/playback resolution, and cover/audio proxies.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use bytes::Bytes;
use futures::StreamExt;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use url::Url;

use crate::bundle::get_index_module_bundle;
use crate::hls::{
    AUDIO_CHUNK_TIMEOUT, AUDIO_CONNECT_TIMEOUT, is_hls_stream_request, stream_hls_via_ffmpeg,
};
use crate::http_util::{
    interleave_unique_playlists, interleave_unique_tracks, js_number, js_truthy,
    normalize_track_with_provider, now_millis, parse_provider_prefixed_id, parse_query_int,
    query_map, query_non_empty, read_request_body_json, send_json_value, slice_items,
};
use crate::listen_sync::{handle_listen_total, handle_platform_listen_report};
use crate::ssrf::{
    audio_content_type_for_url, audio_proxy_headers_for, cover_proxy_headers_for,
    fetch_safe_redirect_url, is_safe_public_host_and_url,
};
use crate::state::{AppState, DISCOVER_HOME_CACHE_TTL, DiscoverHomeCache, global_state};
use crate::static_files::serve_static_request;

fn plain_err_response(status: StatusCode, body: impl Into<Body>) -> Response {
    let mut resp = Response::new(body.into());
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

pub fn merge_provider_prefix(provider: &str, mut val: Value) -> Value {
    if let Some(obj) = val.as_object_mut() {
        let mut merged = Map::new();
        merged.insert("provider".to_string(), Value::String(provider.to_string()));
        for (k, v) in obj.iter() {
            merged.insert(k.clone(), v.clone());
        }
        return Value::Object(merged);
    }
    json!({ "provider": provider })
}

fn tokio_stream_wrapper(
    mut rx: mpsc::Receiver<Result<Bytes, std::io::Error>>,
) -> impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send {
    futures::stream::poll_fn(move |cx| rx.poll_recv(cx))
}

/// Fallback handler for routes owned directly by `server.js` and static assets.
pub async fn handle_fallback(req: Request) -> Response {
    let state = match global_state() {
        Ok(s) => s,
        Err(e) => {
            return send_json_value(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "ok": false, "error": e }),
            );
        }
    };
    let pn = req.uri().path().to_string();

    if pn == "/api/app/version" {
        return send_json_value(
            StatusCode::OK,
            json!({
                "name": state.package.name,
                "productName": state.package.product_name,
                "version": state.package.version,
                "update": {
                    "provider": state.package.update_provider,
                    "configured": false,
                    "disabled": true,
                    "owner": "",
                    "repo": "",
                    "preview": false,
                    "manifestOverride": false,
                },
            }),
        );
    }

    if pn == "/api/platform/capabilities" {
        return send_json_value(
            StatusCode::OK,
            json!({
                "ytmusic": { "playlists": true, "search": true, "home": true, "podcasts": true, "likeRead": false, "likeWrite": false, "lyrics": true, "loginRequired": false },
                "soundcloud": { "playlists": true, "search": true, "home": true, "likeRead": false, "likeWrite": false, "lyrics": true, "loginRequired": false },
                "audius": { "playlists": true, "search": true, "home": true, "charts": true, "likeRead": false, "likeWrite": false, "lyrics": true, "loginRequired": false },
                "deezer": { "playlists": true, "search": true, "home": true, "charts": true, "albumRead": true, "previewOrFallback": true, "likeRead": false, "likeWrite": false, "lyrics": true, "loginRequired": false },
                "jiosaavn": { "playlists": true, "search": true, "home": true, "charts": true, "albumRead": true, "likeRead": false, "likeWrite": false, "lyrics": true, "loginRequired": false },
                "radio": { "search": true, "home": true, "top": true, "countries": true, "liveStream": true, "lyrics": false, "loginRequired": false },
                "nct": { "playlists": true, "search": true, "home": true, "likeRead": false, "likeWrite": false, "lyrics": true, "loginRequired": false },
                "spotify": { "playlists": true, "search": true, "likeRead": true, "likeWrite": true, "albumRead": true, "albumCollect": true, "playbackMode": "recommend-match", "loginRequired": true },
                "local": { "playlists": true, "lyrics": true, "loginRequired": false },
            }),
        );
    }

    if pn == "/api/login/status" {
        return send_json_value(
            StatusCode::OK,
            json!({
                "loggedIn": false,
                "guestReady": true,
                "mode": "no-login-required",
                "providers": {
                    "ytmusic": { "loggedIn": true, "guestReady": true },
                    "soundcloud": { "loggedIn": true, "guestReady": true },
                    "audius": { "loggedIn": true, "guestReady": true },
                    "deezer": { "loggedIn": true, "guestReady": true },
                    "jiosaavn": { "loggedIn": true, "guestReady": true },
                    "radio": { "loggedIn": true, "guestReady": true },
                    "nct": { "loggedIn": true, "guestReady": true },
                },
            }),
        );
    }

    if pn == "/api/logout" {
        return send_json_value(StatusCode::OK, json!({ "ok": true }));
    }

    if pn == "/api/user/playlists" {
        return send_json_value(
            StatusCode::OK,
            json!({ "loggedIn": false, "playlists": [] }),
        );
    }

    if pn == "/api/listen/report" {
        if req.method() != Method::POST {
            return send_json_value(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "accepted": false, "error": "METHOD_NOT_ALLOWED" }),
            );
        }
        let body = read_request_body_json(req).await;
        return send_json_value(StatusCode::OK, handle_platform_listen_report(&state, &body));
    }

    if pn == "/api/listen/total" {
        let params = query_map(req.uri());
        let raw_prov = params
            .get("provider")
            .map(String::as_str)
            .unwrap_or("local");
        return send_json_value(StatusCode::OK, handle_listen_total(&state, raw_prov));
    }

    if pn == "/api/update/latest" {
        return send_json_value(
            StatusCode::OK,
            json!({
                "currentVersion": state.package.version,
                "latestVersion": state.package.version,
                "hasUpdate": false,
                "updateAvailable": false,
                "disabled": true,
                "configured": false,
                "message": "Chế độ tự động cập nhật từ repo gốc đã tắt.",
            }),
        );
    }

    if matches!(
        pn.as_str(),
        "/api/update/download"
            | "/api/update/download/status"
            | "/api/update/patch"
            | "/api/update/patch/status"
    ) {
        return send_json_value(
            StatusCode::GONE,
            json!({
                "ok": false,
                "externalOnly": true,
                "error": "UPDATE_EXTERNAL_ONLY",
                "message": "Mineradio đã tắt tải bản cập nhật cục bộ và vá nhanh; vui lòng tải từ trang phát hành chính thức.",
            }),
        );
    }

    if pn == "/api/bundle/index-modules.js" {
        if req.method() != Method::GET && req.method() != Method::HEAD {
            let mut resp = Response::new(Body::from("Method Not Allowed"));
            *resp.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
            resp.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            );
            return resp;
        }
        let is_head = req.method() == Method::HEAD;
        let if_none_match = req
            .headers()
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim()
            .to_string();
        let bundle = match get_index_module_bundle(&state).await {
            Ok(b) => b,
            Err(_) => {
                let mut resp = Response::new(Body::from("Failed to build index module bundle"));
                *resp.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                resp.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/plain; charset=utf-8"),
                );
                resp.headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                return resp;
            }
        };
        let etag_matches = if_none_match == bundle.etag
            || (if_none_match.contains(',')
                && if_none_match
                    .split(',')
                    .map(str::trim)
                    .any(|item| item == bundle.etag));
        if etag_matches {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::NOT_MODIFIED;
            if let Ok(val) = HeaderValue::from_str(&bundle.etag) {
                resp.headers_mut().insert(header::ETAG, val);
            }
            resp.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            );
            return resp;
        }
        let body = if is_head {
            Body::empty()
        } else {
            Body::from(bundle.bytes.clone())
        };
        let mut resp = Response::new(body);
        *resp.status_mut() = StatusCode::OK;
        let headers = resp.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/javascript; charset=utf-8"),
        );
        if let Ok(len_val) = HeaderValue::from_str(&bundle.bytes.len().to_string()) {
            headers.insert(header::CONTENT_LENGTH, len_val);
        }
        if let Ok(etag_val) = HeaderValue::from_str(&bundle.etag) {
            headers.insert(header::ETAG, etag_val);
        }
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=3600"),
        );
        return resp;
    }

    if pn == "/api/cover" {
        return handle_cover_proxy(&state, req).await;
    }

    if pn == "/api/audio" {
        return handle_audio_proxy(state, req).await;
    }

    serve_static_request(&state, &pn).await
}

async fn handle_cover_proxy(state: &AppState, req: Request) -> Response {
    let params = query_map(req.uri());
    let Some(cover_url) = params.get("url").filter(|s| !s.is_empty()).cloned() else {
        return plain_err_response(StatusCode::BAD_REQUEST, "Missing cover url");
    };
    if !is_safe_public_host_and_url(&cover_url).await {
        return plain_err_response(StatusCode::FORBIDDEN, "Blocked unsafe cover url");
    }
    let (resp, _) = match fetch_safe_redirect_url(
        &state.http_no_redirect,
        &cover_url,
        cover_proxy_headers_for,
        Duration::from_millis(12_000),
        5,
    )
    .await
    {
        Ok(ok) => ok,
        Err(e) => {
            let st = if e.code == "SSRF_BLOCKED" {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_GATEWAY
            };
            return plain_err_response(st, Body::empty());
        }
    };

    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::OK);
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .unwrap_or("image/jpeg")
        .to_string();
    let cl = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let mut headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&ct) {
        headers.insert(header::CONTENT_TYPE, v);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    if let Some(len) = cl
        && let Ok(v) = HeaderValue::from_str(&len)
    {
        headers.insert(header::CONTENT_LENGTH, v);
    }

    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    let mut stream = resp.bytes_stream();
    tokio::spawn(async move {
        while let Ok(Some(item)) =
            tokio::time::timeout(Duration::from_millis(12_000), stream.next()).await
        {
            match item {
                Ok(c) => {
                    if tx.send(Ok(c)).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(std::io::Error::other(e.to_string()))).await;
                    break;
                }
            }
        }
    });
    let mut out = Response::new(Body::from_stream(tokio_stream_wrapper(rx)));
    *out.status_mut() = status;
    *out.headers_mut() = headers;
    out
}

async fn handle_audio_proxy(state: Arc<AppState>, req: Request) -> Response {
    let params = query_map(req.uri());
    let Some(audio_url) = params.get("url").filter(|s| !s.is_empty()).cloned() else {
        return plain_err_response(StatusCode::BAD_REQUEST, "Missing url");
    };
    let Ok(parsed_url) = Url::parse(&audio_url) else {
        return plain_err_response(StatusCode::BAD_REQUEST, "Invalid url");
    };
    if !is_safe_public_host_and_url(parsed_url.as_str()).await {
        return plain_err_response(StatusCode::FORBIDDEN, "Blocked unsafe audio url");
    }

    let range_header = req
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let protocol_param = params.get("protocol").map(String::as_str).unwrap_or("");
    if is_hls_stream_request(&audio_url, protocol_param) {
        return stream_hls_via_ffmpeg(state, &audio_url, range_header.as_deref()).await;
    }

    let is_live_param = params.get("live").map(String::as_str) == Some("1");
    let effective_range = if is_live_param {
        String::new()
    } else {
        range_header.unwrap_or_default()
    };

    let (up, final_url) = match fetch_safe_redirect_url(
        &state.http_no_redirect,
        &audio_url,
        |u| {
            let mut h = audio_proxy_headers_for(u, &effective_range);
            if is_live_param {
                h.insert(
                    reqwest::header::HeaderName::from_static("icy-metadata"),
                    HeaderValue::from_static("0"),
                );
            }
            h
        },
        AUDIO_CONNECT_TIMEOUT,
        5,
    )
    .await
    {
        Ok(ok) => ok,
        Err(e) => {
            let st = StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY);
            if e.code == "SSRF_BLOCKED" {
                return plain_err_response(st, e.message);
            }
            return plain_err_response(st, Body::empty());
        }
    };

    let up_status = StatusCode::from_u16(up.status().as_u16()).unwrap_or(StatusCode::OK);
    let up_ct = up
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let cl = up
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let cr = up
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let icy_name = up
        .headers()
        .get("icy-name")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let has_icy = up.headers().contains_key("icy-metaint")
        || up.headers().contains_key("icy-name")
        || up.headers().contains_key("icy-br");
    let up_ct_lower = up_ct.to_lowercase();
    let looks_stream_mime = up_ct_lower.starts_with("audio/mpeg")
        || up_ct_lower.starts_with("audio/aac")
        || up_ct_lower.starts_with("audio/aacp")
        || up_ct_lower.starts_with("audio/ogg")
        || up_ct_lower.starts_with("audio/opus");
    let is_icy_or_live = is_live_param || (cl.is_none() && (has_icy || looks_stream_mime));

    let mut headers = HeaderMap::new();
    let ct = audio_content_type_for_url(
        if final_url.is_empty() {
            &audio_url
        } else {
            &final_url
        },
        &up_ct,
    );
    if let Ok(v) = HeaderValue::from_str(&ct) {
        headers.insert(header::CONTENT_TYPE, v);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCEPT_RANGES,
        HeaderValue::from_static(if is_icy_or_live && cl.is_none() {
            "none"
        } else {
            "bytes"
        }),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(name) = icy_name
        && let Ok(v) = HeaderValue::from_str(&name)
    {
        headers.insert(header::HeaderName::from_static("icy-name"), v);
    }
    if let Some(len) = cl
        && let Ok(v) = HeaderValue::from_str(&len)
    {
        headers.insert(header::CONTENT_LENGTH, v);
    }
    if let Some(range_val) = cr
        && let Ok(v) = HeaderValue::from_str(&range_val)
    {
        headers.insert(header::CONTENT_RANGE, v);
    }

    let chunk_timeout = if is_icy_or_live {
        AUDIO_CHUNK_TIMEOUT.max(Duration::from_millis(45_000))
    } else {
        AUDIO_CHUNK_TIMEOUT
    };
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    let mut stream = up.bytes_stream();
    tokio::spawn(async move {
        while let Ok(Some(item)) = tokio::time::timeout(chunk_timeout, stream.next()).await {
            match item {
                Ok(c) => {
                    if tx.send(Ok(c)).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(std::io::Error::other(e.to_string()))).await;
                    break;
                }
            }
        }
    });
    let mut out = Response::new(Body::from_stream(tokio_stream_wrapper(rx)));
    *out.status_mut() = up_status;
    *out.headers_mut() = headers;
    out
}

pub async fn handle_discover_home(state: &AppState) -> Value {
    if let Ok(guard) = state.discover_home_cache.lock()
        && let Some(cached) = guard.as_ref()
        && Instant::now() < cached.expires_at
    {
        let mut val = cached.data.clone();
        if let Some(obj) = val.as_object_mut() {
            obj.insert("cached".to_string(), Value::Bool(true));
        }
        return val;
    }

    let yt_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(12_000),
            ytmusic_api_rs::port::get_yt_music_home(json!({ "limit": 24 })),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| json!({ "dailySongs": [], "playlists": [], "charts": [] }))
    });
    let nct_charts_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(9_000),
            nct_api_rs::port::get_nct_charts(),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
    });
    let nct_top_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(9_000),
            nct_api_rs::port::get_nct_top100(),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
    });
    let sc_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(10_000),
            soundcloud_api_rs::port::get_sound_cloud_charts(Some(json!({ "limit": 20 }))),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| json!({ "songs": [], "playlists": [] }))
    });
    let podcast_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(10_000),
            ytmusic_api_rs::port::get_yt_music_hot_podcasts(Some(8.0)),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|v| v.get("items").and_then(|i| i.as_array()).cloned())
        .unwrap_or_default()
    });
    let audius_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(7_500),
            audius_api_rs::port::get_audius_charts(Some(16.0), None),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| json!({ "songs": [], "playlists": [] }))
    });
    let deezer_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(7_500),
            deezer_api_rs::port::get_deezer_charts(Some(16.0)),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| json!({ "songs": [], "playlists": [] }))
    });
    let jiosaavn_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(7_500),
            jiosaavn_api_rs::port::get_jio_saavn_charts(Some(16.0)),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| json!({ "songs": [], "playlists": [] }))
    });
    let radio_fut = tokio::spawn(async {
        tokio::time::timeout(
            Duration::from_millis(7_500),
            radiobrowser_api_rs::port::get_top_radio_stations(Some(json!({ "limit": 16 }))),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| json!({ "stations": [] }))
    });

    let (
        yt_data,
        nct_charts,
        nct_top_groups,
        sc_data,
        podcasts,
        audius_data,
        deezer_data,
        jiosaavn_data,
        radio_data,
    ) = tokio::join!(
        yt_fut,
        nct_charts_fut,
        nct_top_fut,
        sc_fut,
        podcast_fut,
        audius_fut,
        deezer_fut,
        jiosaavn_fut,
        radio_fut
    );

    let yt_data = yt_data.unwrap_or_else(|_| json!({}));
    let nct_charts = nct_charts.unwrap_or_default();
    let nct_top_groups = nct_top_groups.unwrap_or_default();
    let sc_data = sc_data.unwrap_or_else(|_| json!({}));
    let podcasts = podcasts.unwrap_or_default();
    let audius_data = audius_data.unwrap_or_else(|_| json!({}));
    let deezer_data = deezer_data.unwrap_or_else(|_| json!({}));
    let jiosaavn_data = jiosaavn_data.unwrap_or_else(|_| json!({}));
    let radio_data = radio_data.unwrap_or_else(|_| json!({}));

    let mut nct_songs = Vec::new();
    let chart_keys: Vec<String> = nct_charts
        .iter()
        .take(2)
        .filter_map(|c| {
            c.get("key")
                .or_else(|| c.get("id"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .collect();
    if !chart_keys.is_empty() {
        let mut detail_handles = Vec::new();
        for key in chart_keys {
            detail_handles.push(tokio::spawn(async move {
                tokio::time::timeout(
                    Duration::from_millis(7_000),
                    nct_api_rs::port::get_nct_chart_detail(Value::String(key)),
                )
                .await
                .ok()
                .and_then(Result::ok)
            }));
        }
        for h in detail_handles {
            if let Ok(Some(detail)) = h.await
                && let Some(tracks) = detail.get("tracks").and_then(|v| v.as_array())
            {
                nct_songs.extend(tracks.iter().cloned());
            }
        }
    }

    let yt_daily_arr = yt_data
        .get("dailySongs")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let yt_charts_arr = yt_data
        .get("charts")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let yt_tracks: Vec<Value> = yt_daily_arr
        .iter()
        .chain(yt_charts_arr.iter())
        .filter_map(|t| normalize_track_with_provider(t, "ytmusic"))
        .collect();
    let nct_tracks: Vec<Value> = nct_songs
        .iter()
        .filter_map(|t| normalize_track_with_provider(t, "nct"))
        .collect();
    let sc_songs_arr = sc_data
        .get("songs")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let sc_tracks: Vec<Value> = sc_songs_arr
        .iter()
        .filter_map(|t| normalize_track_with_provider(t, "soundcloud"))
        .collect();
    let audius_tracks: Vec<Value> = audius_data
        .get("songs")
        .or_else(|| audius_data.get("tracks"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|t| normalize_track_with_provider(t, "audius"))
                .collect()
        })
        .unwrap_or_default();
    let deezer_tracks: Vec<Value> = deezer_data
        .get("songs")
        .or_else(|| deezer_data.get("tracks"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|t| normalize_track_with_provider(t, "deezer"))
                .collect()
        })
        .unwrap_or_default();
    let jiosaavn_tracks: Vec<Value> = jiosaavn_data
        .get("songs")
        .or_else(|| jiosaavn_data.get("tracks"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|t| normalize_track_with_provider(t, "jiosaavn"))
                .collect()
        })
        .unwrap_or_default();

    let radio_stations: Vec<Value> = radio_data
        .get("stations")
        .or_else(|| radio_data.get("songs"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let mut norm = normalize_track_with_provider(s, "radio")?;
                    if let Some(obj) = norm.as_object_mut() {
                        obj.insert("isLiveStream".to_string(), Value::Bool(true));
                        obj.insert(
                            "country".to_string(),
                            Value::String(
                                s.get("country")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                            ),
                        );
                        obj.insert(
                            "countryCode".to_string(),
                            Value::String(
                                s.get("countryCode")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                            ),
                        );
                        let br = s.get("bitrate").map(js_number).unwrap_or(0.0);
                        obj.insert(
                            "bitrate".to_string(),
                            json!(if br.is_finite() { br as i64 } else { 0 }),
                        );
                        obj.insert(
                            "codec".to_string(),
                            Value::String(
                                s.get("codec")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                            ),
                        );
                        let tags = s
                            .get("tags")
                            .and_then(|v| v.as_array())
                            .cloned()
                            .unwrap_or_default();
                        obj.insert("tags".to_string(), Value::Array(tags));
                    }
                    let id_ok = norm
                        .get("id")
                        .and_then(|v| v.as_str())
                        .is_some_and(|id| !id.is_empty());
                    if id_ok { Some(norm) } else { None }
                })
                .collect()
        })
        .unwrap_or_default();

    let core_daily = interleave_unique_tracks(vec![yt_tracks, nct_tracks, sc_tracks.clone()], 24);
    let daily_songs = interleave_unique_tracks(
        vec![
            core_daily,
            audius_tracks.clone(),
            deezer_tracks.clone(),
            jiosaavn_tracks.clone(),
        ],
        48,
    );

    let map_provider_playlists = |val: &Value, prov: &str| -> Vec<Value> {
        val.get("playlists")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|pl| {
                        let mut cloned = pl.clone();
                        if let Some(obj) = cloned.as_object_mut() {
                            obj.insert("provider".to_string(), Value::String(prov.to_string()));
                            obj.insert("source".to_string(), Value::String(prov.to_string()));
                        }
                        cloned
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let yt_playlists = map_provider_playlists(&yt_data, "ytmusic");
    let nct_top_playlists: Vec<Value> = nct_top_groups
        .iter()
        .flat_map(|g| {
            g.get("playlists")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let nct_chart_playlists: Vec<Value> = nct_charts
        .iter()
        .filter_map(|c| {
            let id = c
                .get("key")
                .or_else(|| c.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let name = c
                .get("title")
                .or_else(|| c.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if id.is_empty() || name.is_empty() {
                return None;
            }
            let cover = c
                .get("cover")
                .or_else(|| c.get("image"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            Some(json!({
                "id": id,
                "key": id,
                "provider": "nct",
                "source": "nct",
                "type": "playlist",
                "name": name,
                "cover": cover,
                "creator": "NhacCuaTui",
            }))
        })
        .collect();
    let mut combined_nct_playlists = nct_top_playlists;
    combined_nct_playlists.extend(nct_chart_playlists);

    let sc_playlists = map_provider_playlists(&sc_data, "soundcloud");
    let deezer_playlists = map_provider_playlists(&deezer_data, "deezer");
    let audius_playlists = map_provider_playlists(&audius_data, "audius");
    let jiosaavn_playlists = map_provider_playlists(&jiosaavn_data, "jiosaavn");

    let playlists = interleave_unique_playlists(
        vec![
            yt_playlists,
            combined_nct_playlists,
            sc_playlists,
            deezer_playlists,
            audius_playlists,
            jiosaavn_playlists,
        ],
        24,
    );

    let daily_total = daily_songs.len();
    let payload = json!({
        "loggedIn": true,
        "guestReady": true,
        "mode": "live",
        "dailySongs": daily_songs,
        "dailySongTotal": daily_total,
        "dailySongsComplete": true,
        "playlists": playlists,
        "podcasts": podcasts,
        "radioStations": radio_stations,
        "charts": {
            "ytmusic": yt_charts_arr.into_iter().take(20).collect::<Vec<_>>(),
            "nct": nct_charts,
            "soundcloud": sc_songs_arr.into_iter().take(20).collect::<Vec<_>>(),
            "audius": audius_tracks.into_iter().take(20).collect::<Vec<_>>(),
            "deezer": deezer_tracks.into_iter().take(20).collect::<Vec<_>>(),
            "jiosaavn": jiosaavn_tracks.into_iter().take(20).collect::<Vec<_>>(),
            "radio": radio_stations.into_iter().take(16).collect::<Vec<_>>(),
        },
        "updatedAt": now_millis(),
    });

    if daily_total > 0
        && let Ok(mut guard) = state.discover_home_cache.lock()
    {
        *guard = Some(DiscoverHomeCache {
            data: payload.clone(),
            expires_at: Instant::now() + DISCOVER_HOME_CACHE_TTL,
        });
    }
    payload
}

pub async fn handle_unified_search(
    state: &AppState,
    keywords: &str,
    provider: &str,
    limit: i64,
    offset: i64,
) -> Result<Value, String> {
    let q = keywords.trim();
    let prov_trim = provider.trim().to_lowercase();
    let prov = if prov_trim.is_empty() {
        "all"
    } else {
        prov_trim.as_str()
    };
    let safe_limit = limit.clamp(1, 50);
    let safe_offset = offset.max(0);

    if q.is_empty() {
        return Ok(json!({
            "provider": prov,
            "songs": [],
            "offset": safe_offset,
            "limit": safe_limit,
            "nextOffset": safe_offset,
            "hasMore": false,
        }));
    }

    match prov {
        "ytmusic" => {
            let res = ytmusic_api_rs::port::search_yt_music(
                Value::String(q.to_string()),
                json!({ "type": "song", "limit": safe_limit, "offset": safe_offset }),
            )
            .await?;
            let songs: Vec<Value> = res
                .get("songs")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "ytmusic"))
                        .collect()
                })
                .unwrap_or_default();
            let playlists = res.get("playlists").cloned().unwrap_or_else(|| json!([]));
            let next_offset = safe_offset + songs.len() as i64;
            let has_more = res.get("hasMore").is_some_and(js_truthy);
            Ok(json!({
                "provider": "ytmusic",
                "songs": songs,
                "playlists": playlists,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": has_more,
            }))
        }
        "soundcloud" => {
            let res = soundcloud_api_rs::port::search_sound_cloud(
                Value::String(q.to_string()),
                Some(safe_limit as f64),
                Some(safe_offset as f64),
                None,
            )
            .await?;
            let songs: Vec<Value> = res
                .get("songs")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "soundcloud"))
                        .collect()
                })
                .unwrap_or_default();
            let total = res
                .get("total")
                .and_then(|v| v.as_i64())
                .unwrap_or(songs.len() as i64);
            let next_offset = safe_offset + songs.len() as i64;
            let has_more = res.get("hasMore").is_some_and(js_truthy);
            Ok(json!({
                "provider": "soundcloud",
                "songs": songs,
                "total": total,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": has_more,
            }))
        }
        "audius" => {
            let res = audius_api_rs::port::search_audius(
                Value::String(q.to_string()),
                Some(safe_limit as f64),
            )
            .await?;
            let songs: Vec<Value> = res
                .get("songs")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "audius"))
                        .collect()
                })
                .unwrap_or_default();
            let total = res
                .get("total")
                .and_then(|v| v.as_i64())
                .unwrap_or(songs.len() as i64);
            let next_offset = safe_offset + songs.len() as i64;
            let has_more = res.get("hasMore").is_some_and(js_truthy);
            Ok(json!({
                "provider": "audius",
                "songs": songs,
                "total": total,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": has_more,
            }))
        }
        "deezer" => {
            let res = deezer_api_rs::port::search_deezer(
                Value::String(q.to_string()),
                Some(safe_limit as f64),
            )
            .await?;
            let songs: Vec<Value> = res
                .get("songs")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "deezer"))
                        .collect()
                })
                .unwrap_or_default();
            let total = res
                .get("total")
                .and_then(|v| v.as_i64())
                .unwrap_or(songs.len() as i64);
            let next_offset = safe_offset + songs.len() as i64;
            let has_more = res.get("hasMore").is_some_and(js_truthy);
            Ok(json!({
                "provider": "deezer",
                "songs": songs,
                "total": total,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": has_more,
            }))
        }
        "jiosaavn" => {
            let res = jiosaavn_api_rs::port::search_jio_saavn(
                Value::String(q.to_string()),
                Some(safe_limit as f64),
            )
            .await?;
            let songs: Vec<Value> = res
                .get("songs")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "jiosaavn"))
                        .collect()
                })
                .unwrap_or_default();
            let total = res
                .get("total")
                .and_then(|v| v.as_i64())
                .unwrap_or(songs.len() as i64);
            let next_offset = safe_offset + songs.len() as i64;
            let has_more = res.get("hasMore").is_some_and(js_truthy);
            Ok(json!({
                "provider": "jiosaavn",
                "songs": songs,
                "total": total,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": has_more,
            }))
        }
        "radio" => {
            let res = radiobrowser_api_rs::port::search_radio_stations(
                Value::String(q.to_string()),
                Some(json!({ "limit": safe_limit })),
            )
            .await?;
            let stations: Vec<Value> = res
                .get("stations")
                .or_else(|| res.get("songs"))
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|s| normalize_track_with_provider(s, "radio"))
                        .collect()
                })
                .unwrap_or_default();
            let total = res
                .get("total")
                .and_then(|v| v.as_i64())
                .unwrap_or(stations.len() as i64);
            let next_offset = safe_offset + stations.len() as i64;
            Ok(json!({
                "provider": "radio",
                "songs": stations,
                "stations": stations,
                "total": total,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": false,
            }))
        }
        "nct" => {
            let res = nct_api_rs::port::search_nct(
                Value::String(q.to_string()),
                Some(safe_limit as f64),
                Some(safe_offset as f64),
            )
            .await?;
            let songs: Vec<Value> = res
                .get("songs")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "nct"))
                        .collect()
                })
                .unwrap_or_default();
            let total = res
                .get("total")
                .and_then(|v| v.as_i64())
                .unwrap_or(songs.len() as i64);
            let next_offset = safe_offset + songs.len() as i64;
            let has_more = res.get("hasMore").is_some_and(js_truthy);
            Ok(json!({
                "provider": "nct",
                "songs": songs,
                "total": total,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": has_more,
            }))
        }
        "spotify" => state
            .spotify
            .handle_search(
                &Value::String(q.to_string()),
                &json!(safe_limit.min(20)),
                &json!(safe_offset),
            )
            .await
            .map_err(|e| e.message.clone()),
        _ => {
            let per_limit = ((safe_limit + 5 + 3) / 4).max(4);
            let per_offset = safe_offset / 4;
            let q_owned = q.to_string();
            let yt_q = q_owned.clone();
            let sc_q = q_owned.clone();
            let au_q = q_owned.clone();
            let dz_q = q_owned.clone();
            let jio_q = q_owned.clone();
            let nct_q = q_owned;

            let (yt_res, sc_res, au_res, dz_res, jio_res, nct_res) = tokio::join!(
                tokio::time::timeout(
                    Duration::from_millis(8_500),
                    ytmusic_api_rs::port::search_yt_music(
                        Value::String(yt_q),
                        json!({ "type": "song", "limit": per_limit, "offset": per_offset }),
                    ),
                ),
                tokio::time::timeout(
                    Duration::from_millis(8_500),
                    soundcloud_api_rs::port::search_sound_cloud(
                        Value::String(sc_q),
                        Some(per_limit as f64),
                        Some(per_offset as f64),
                        None,
                    ),
                ),
                tokio::time::timeout(
                    Duration::from_millis(8_500),
                    audius_api_rs::port::search_audius(Value::String(au_q), Some(per_limit as f64),),
                ),
                tokio::time::timeout(
                    Duration::from_millis(8_500),
                    deezer_api_rs::port::search_deezer(Value::String(dz_q), Some(per_limit as f64),),
                ),
                tokio::time::timeout(
                    Duration::from_millis(8_500),
                    jiosaavn_api_rs::port::search_jio_saavn(
                        Value::String(jio_q),
                        Some(per_limit as f64),
                    ),
                ),
                tokio::time::timeout(
                    Duration::from_millis(8_500),
                    nct_api_rs::port::search_nct(
                        Value::String(nct_q),
                        Some(per_limit as f64),
                        Some(per_offset as f64),
                    ),
                ),
            );

            let extract =
                |res: Result<Result<Value, String>, _>, prov_name: &str| -> (Vec<Value>, bool) {
                    match res {
                        Ok(Ok(val)) => {
                            let songs = val
                                .get("songs")
                                .and_then(|v| v.as_array())
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|t| normalize_track_with_provider(t, prov_name))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let more = val.get("hasMore").is_some_and(js_truthy);
                            (songs, more)
                        }
                        _ => (Vec::new(), false),
                    }
                };

            let (yt_songs, yt_more) = extract(yt_res, "ytmusic");
            let (sc_songs, sc_more) = extract(sc_res, "soundcloud");
            let (au_songs, au_more) = extract(au_res, "audius");
            let (dz_songs, dz_more) = extract(dz_res, "deezer");
            let (jio_songs, jio_more) = extract(jio_res, "jiosaavn");
            let (nct_songs, nct_more) = extract(nct_res, "nct");

            let songs = interleave_unique_tracks(
                vec![yt_songs, sc_songs, au_songs, dz_songs, jio_songs, nct_songs],
                safe_limit as usize,
            );
            let has_more = yt_more || sc_more || au_more || dz_more || jio_more || nct_more;
            let next_offset = safe_offset + songs.len() as i64;
            Ok(json!({
                "provider": "all",
                "songs": songs,
                "offset": safe_offset,
                "limit": safe_limit,
                "nextOffset": next_offset,
                "hasMore": has_more,
            }))
        }
    }
}

pub async fn resolve_unified_song_url(state: &AppState, params: &HashMap<String, String>) -> Value {
    let raw_id = params.get("id").map(String::as_str).unwrap_or("");
    let raw_prov = params.get("provider").map(String::as_str).unwrap_or("");
    let (parsed_prov, song_id) = parse_provider_prefixed_id(raw_id, raw_prov);
    let provider = if parsed_prov.is_empty() {
        "ytmusic".to_string()
    } else {
        parsed_prov
    };
    let quality = params
        .get("quality")
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| "exhigh".to_string());
    let use_fallback = params
        .get("fallback")
        .is_some_and(|v| v == "1" || v == "true");
    let duration = params
        .get("duration")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(0.0);

    let song_meta = json!({
        "provider": provider,
        "id": song_id,
        "name": params.get("name").map(|s| s.trim()).unwrap_or(""),
        "artist": params.get("artist").map(|s| s.trim()).unwrap_or(""),
        "album": params.get("album").map(|s| s.trim()).unwrap_or(""),
        "duration": duration,
    });

    let mut primary: Option<Value> = None;
    let mut primary_err: Option<String> = None;

    if !song_id.is_empty() {
        match provider.as_str() {
            "ytmusic" => {
                match ytmusic_api_rs::port::get_yt_music_song_url(
                    Value::String(song_id.clone()),
                    json!({ "quality": quality }),
                )
                .await
                {
                    Ok(v) => primary = Some(v),
                    Err(e) => primary_err = Some(e),
                }
            }
            "soundcloud" => {
                match soundcloud_api_rs::port::get_sound_cloud_song_url(
                    Value::String(song_id.clone()),
                    Some(json!({ "quality": quality })),
                )
                .await
                {
                    Ok(v) => primary = Some(v),
                    Err(e) => primary_err = Some(e),
                }
            }
            "audius" => {
                match audius_api_rs::port::get_audius_song_url(Value::String(song_id.clone())).await
                {
                    Ok(v) => primary = Some(v),
                    Err(e) => primary_err = Some(e),
                }
            }
            "jiosaavn" => {
                match jiosaavn_api_rs::port::get_jio_saavn_song_url(Value::String(song_id.clone()))
                    .await
                {
                    Ok(v) => primary = Some(v),
                    Err(e) => primary_err = Some(e),
                }
            }
            "radio" => {
                match radiobrowser_api_rs::port::get_radio_station_url(Value::String(
                    song_id.clone(),
                ))
                .await
                {
                    Ok(v) => primary = Some(v),
                    Err(e) => primary_err = Some(e),
                }
                if let Some(mut p) = primary
                    && p.get("url")
                        .and_then(|v| v.as_str())
                        .is_some_and(|u| !u.is_empty())
                {
                    if let Some(obj) = p.as_object_mut() {
                        obj.insert("provider".into(), Value::String("radio".into()));
                        obj.insert("source".into(), Value::String("radio".into()));
                        obj.insert("id".into(), Value::String(song_id));
                        obj.insert("isLiveStream".into(), Value::Bool(true));
                        obj.insert("level".into(), Value::String("live".into()));
                        obj.insert("quality".into(), Value::String("live".into()));
                        obj.insert("playable".into(), Value::Bool(true));
                    }
                    return p;
                }
                return json!({
                    "provider": "radio",
                    "source": "radio",
                    "id": song_id,
                    "url": "",
                    "isLiveStream": true,
                    "level": "live",
                    "quality": "live",
                    "playable": false,
                    "reason": "radio_unavailable",
                    "message": primary_err.unwrap_or_else(|| "Đài phát thanh hiện không khả dụng.".to_string()),
                });
            }
            "deezer" => {
                match state
                    .registry
                    .resolve_deezer_song_url(&song_meta, Some(&json!({ "quality": quality })))
                    .await
                {
                    Ok(mut p) => {
                        if p.get("url")
                            .and_then(|v| v.as_str())
                            .is_some_and(|u| !u.is_empty())
                        {
                            let resolved_quality = p
                                .get("quality")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&quality)
                                .to_string();
                            let p_prov = p
                                .get("provider")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("deezer")
                                .to_string();
                            let p_src = p
                                .get("source")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("deezer")
                                .to_string();
                            if let Some(obj) = p.as_object_mut() {
                                obj.insert("provider".into(), Value::String(p_prov));
                                obj.insert("source".into(), Value::String(p_src));
                                obj.insert(
                                    "requestedProvider".into(),
                                    Value::String("deezer".into()),
                                );
                                obj.insert("id".into(), Value::String(song_id));
                                obj.insert("level".into(), Value::String(resolved_quality.clone()));
                                obj.insert("quality".into(), Value::String(resolved_quality));
                                obj.insert("playable".into(), Value::Bool(true));
                            }
                            return p;
                        }
                        primary = Some(p);
                    }
                    Err(e) => primary_err = Some(e),
                }
            }
            "nct" => {
                match nct_api_rs::port::get_nct_song_url(
                    Value::String(song_id.clone()),
                    Some(json!({ "quality": quality })),
                )
                .await
                {
                    Ok(v) => primary = Some(v),
                    Err(e) => primary_err = Some(e),
                }
            }
            _ => {}
        }
    }

    if let Some(mut p) = primary.clone()
        && p.get("url")
            .and_then(|v| v.as_str())
            .is_some_and(|u| !u.is_empty())
        && !p.get("vipOnly").is_some_and(js_truthy)
    {
        let resolved_quality = p
            .get("quality")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&quality)
            .to_string();
        let src = p
            .get("source")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&provider)
            .to_string();
        if let Some(obj) = p.as_object_mut() {
            obj.insert("provider".into(), Value::String(provider));
            obj.insert("source".into(), Value::String(src));
            obj.insert("id".into(), Value::String(song_id));
            obj.insert("level".into(), Value::String(resolved_quality.clone()));
            obj.insert("quality".into(), Value::String(resolved_quality));
            obj.insert("playable".into(), Value::Bool(true));
        }
        return p;
    }

    let is_vip = primary
        .as_ref()
        .is_some_and(|p| p.get("vipOnly").is_some_and(js_truthy));
    if provider == "spotify" || use_fallback || is_vip {
        let exclude = if provider == "spotify" {
            ""
        } else {
            provider.as_str()
        };
        if let Ok(mut fb) = state
            .registry
            .resolve_playable_fallback(
                &song_meta,
                Some(&json!({ "quality": quality, "excludeProvider": exclude })),
            )
            .await
            && fb
                .get("url")
                .and_then(|v| v.as_str())
                .is_some_and(|u| !u.is_empty())
        {
            let resolved_quality = fb
                .get("quality")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&quality)
                .to_string();
            let fb_prov = fb
                .get("fallbackProvider")
                .or_else(|| fb.get("source"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&provider)
                .to_string();
            let fb_src = fb
                .get("source")
                .or_else(|| fb.get("fallbackProvider"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&provider)
                .to_string();
            if let Some(obj) = fb.as_object_mut() {
                obj.insert("provider".into(), Value::String(fb_prov));
                obj.insert("source".into(), Value::String(fb_src));
                obj.insert("requestedProvider".into(), Value::String(provider));
                obj.insert("id".into(), Value::String(song_id));
                obj.insert("level".into(), Value::String(resolved_quality.clone()));
                obj.insert("quality".into(), Value::String(resolved_quality));
                obj.insert("playable".into(), Value::Bool(true));
                obj.insert("sourceMatch".into(), Value::Bool(true));
            }
            return fb;
        }
    }

    let reason = primary
        .as_ref()
        .and_then(|p| p.get("reason").and_then(|v| v.as_str()))
        .filter(|s| !s.is_empty())
        .unwrap_or("url_unavailable")
        .to_string();
    let message = primary
        .as_ref()
        .and_then(|p| p.get("message").and_then(|v| v.as_str()))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(primary_err)
        .unwrap_or_else(|| "Không tìm thấy luồng phát nhạc khả dụng.".to_string());

    json!({
        "provider": provider,
        "source": provider,
        "id": song_id,
        "url": "",
        "level": quality,
        "quality": quality,
        "playable": false,
        "vipOnly": is_vip,
        "reason": reason,
        "message": message,
    })
}

pub async fn resolve_spotify_playable_url(
    state: &AppState,
    params: &HashMap<String, String>,
) -> Value {
    let prefix_re = regex::Regex::new(r"(?i)^spotify:track:").expect("valid spotify regex");
    let raw_id = query_non_empty(params, &["id", "providerSongId", "spotifyId"]);
    let track_id = prefix_re.replace(raw_id.trim(), "").to_string();

    let mut name = params
        .get("name")
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    let mut artist = params
        .get("artist")
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    let mut album = params
        .get("album")
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    let mut duration = params
        .get("duration")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(0.0);

    if name.is_empty() && !track_id.is_empty() {
        let configured = spotify_api_rs::port::get_spotify_config()
            .ok()
            .and_then(|c| c.get("configured").map(js_truthy))
            .unwrap_or(false);
        if configured {
            let enc_id =
                url::form_urlencoded::byte_serialize(track_id.as_bytes()).collect::<String>();
            if let Ok(track) = state
                .spotify
                .spotify_get(&format!("/tracks/{enc_id}"), &[], false, true, 12_000)
                .await
                && let Some(t_name) = track.get("name").and_then(|v| v.as_str())
                && !t_name.is_empty()
            {
                name = t_name.to_string();
                artist = track
                    .get("artists")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_default();
                album = track
                    .get("album")
                    .and_then(|a| a.get("name"))
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string();
                duration = track
                    .get("duration_ms")
                    .map(js_number)
                    .filter(|x| x.is_finite())
                    .unwrap_or(0.0);
            }
        }
    }

    let quality = params
        .get("quality")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| "exhigh".to_string());

    if !name.is_empty()
        && let Ok(mut resolved) = state
            .registry
            .resolve_playable_fallback(
                &json!({
                    "provider": "spotify",
                    "id": track_id,
                    "name": name,
                    "artist": artist,
                    "album": album,
                    "duration": duration,
                }),
                Some(&json!({
                    "order": ["ytmusic", "soundcloud", "nct"],
                    "quality": quality,
                })),
            )
            .await
        && resolved
            .get("url")
            .and_then(|v| v.as_str())
            .is_some_and(|u| !u.is_empty())
    {
        let prov = resolved
            .get("fallbackProvider")
            .or_else(|| resolved.get("source"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("ytmusic")
            .to_string();
        let src = resolved
            .get("source")
            .or_else(|| resolved.get("fallbackProvider"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("ytmusic")
            .to_string();
        let lvl = resolved
            .get("quality")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("exhigh")
            .to_string();
        if let Some(obj) = resolved.as_object_mut() {
            obj.insert("id".into(), Value::String(track_id));
            obj.insert("provider".into(), Value::String(prov));
            obj.insert("source".into(), Value::String(src));
            obj.insert("level".into(), Value::String(lvl));
            obj.insert("playable".into(), Value::Bool(true));
            obj.insert(
                "playbackMode".into(),
                Value::String("recommend-match".into()),
            );
            obj.insert("matchedFrom".into(), Value::String("spotify".into()));
            obj.insert("sourceMatch".into(), Value::Bool(true));
        }
        return resolved;
    }

    let mut base = spotify_api_rs::port::handle_spotify_song_url(json!({ "id": track_id }))
        .await
        .unwrap_or_else(
            |e| json!({ "provider": "spotify", "url": "", "playable": false, "error": e }),
        );
    if let Some(obj) = base.as_object_mut() {
        obj.insert("matchedFrom".into(), Value::String("spotify".into()));
        obj.insert("sourceMatch".into(), Value::Bool(false));
    }
    base
}

pub fn build_album_not_found_payload(provider: &str, id: &str) -> Value {
    let mut map = IndexMap::new();
    map.insert(
        "provider".to_string(),
        Value::String(if provider.is_empty() {
            "unknown".to_string()
        } else {
            provider.to_string()
        }),
    );
    map.insert("id".to_string(), Value::String(id.to_string()));
    map.insert("album".to_string(), Value::Null);
    map.insert("songs".to_string(), Value::Array(Vec::new()));
    map.insert("total".to_string(), Value::Number(0.into()));
    serde_json::to_value(map).unwrap_or(Value::Null)
}

pub fn extract_playlist_id_digits(raw: &str) -> String {
    let re = regex::Regex::new(r"(?i)/playlist/(\d+)").expect("valid playlist regex");
    re.captures(raw)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| raw.to_string())
}

pub fn normalized_paged_playlist_response(
    provider: &str,
    id: &str,
    playlist_val: Option<&Value>,
    tracks_val: Option<&Value>,
    offset: i64,
    limit: i64,
) -> Value {
    let normalized: Vec<Value> = tracks_val
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| normalize_track_with_provider(t, provider))
                .collect()
        })
        .unwrap_or_default();
    let paged = slice_items(normalized, offset, limit);
    let mut meta = playlist_val
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| {
            json!({
                "id": id,
                "provider": provider,
                "name": "",
                "cover": "",
                "trackCount": paged.total,
            })
        });
    if let Some(obj) = meta.as_object_mut()
        && !obj.get("trackCount").is_some_and(js_truthy)
    {
        obj.insert("trackCount".to_string(), json!(paged.total));
    }
    json!({
        "provider": provider,
        "playlist": meta,
        "tracks": paged.items,
        "total": paged.total,
        "offset": paged.offset,
        "limit": paged.limit,
        "nextOffset": paged.next_offset,
        "hasMore": paged.has_more,
    })
}

pub fn parse_positive_clamped(
    params: &HashMap<String, String>,
    key: &str,
    default_val: i64,
    min_val: i64,
    max_val: i64,
) -> i64 {
    parse_query_int(params, key, default_val).clamp(min_val, max_val)
}
