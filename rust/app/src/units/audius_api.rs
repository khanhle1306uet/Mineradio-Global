//! Glue from the front door to `audius-api-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use mineradio_app::http_util::{
    js_truthy, normalize_track_with_provider, parse_query_int, query_map, query_non_empty,
    send_json_value,
};
use mineradio_app::server_routes::{normalized_paged_playlist_response, resolve_unified_song_url};
use mineradio_app::state::global_state;

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    let params = query_map(req.uri());
    match route {
        "/api/audius/search" => {
            let q = query_non_empty(&params, &["keywords", "q"]);
            let limit = parse_query_int(&params, "limit", 12);
            let offset = parse_query_int(&params, "offset", 0);
            match audius_api_rs::port::search_audius(
                Value::String(q.to_string()),
                Some(limit as f64),
            )
            .await
            {
                Ok(data) => {
                    let songs: Vec<Value> = data
                        .get("songs")
                        .or_else(|| data.get("tracks"))
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| normalize_track_with_provider(t, "audius"))
                                .collect()
                        })
                        .unwrap_or_default();
                    let total = data
                        .get("total")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(songs.len() as i64);
                    let next_offset = offset + songs.len() as i64;
                    let has_more = data.get("hasMore").is_some_and(js_truthy);
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "audius",
                            "songs": songs,
                            "tracks": songs,
                            "total": total,
                            "offset": offset,
                            "limit": limit,
                            "nextOffset": next_offset,
                            "hasMore": has_more,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "audius", "error": err, "songs": [], "tracks": [] }),
                ),
            }
        }
        "/api/audius/song/url" => {
            let id = params.get("id").map(String::as_str).unwrap_or("");
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "audius", "error": "Thiếu ID bài hát Audius." }),
                );
            }
            let state = match global_state() {
                Ok(s) => s,
                Err(e) => {
                    return send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "provider": "audius", "playable": false, "url": "", "error": e }),
                    );
                }
            };
            let mut resolve_params = params;
            resolve_params.insert("provider".to_string(), "audius".to_string());
            send_json_value(
                StatusCode::OK,
                resolve_unified_song_url(&state, &resolve_params).await,
            )
        }
        "/api/audius/charts" => {
            let limit = parse_query_int(&params, "limit", 20);
            let genre = params.get("genre").filter(|s| !s.is_empty()).cloned();
            match audius_api_rs::port::get_audius_charts(Some(limit as f64), genre).await {
                Ok(data) => {
                    let songs: Vec<Value> = data
                        .get("songs")
                        .or_else(|| data.get("tracks"))
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| normalize_track_with_provider(t, "audius"))
                                .collect()
                        })
                        .unwrap_or_default();
                    let playlists: Vec<Value> = data
                        .get("playlists")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .map(|pl| {
                                    let mut obj = pl.as_object().cloned().unwrap_or_default();
                                    obj.insert("provider".into(), Value::String("audius".into()));
                                    obj.insert("source".into(), Value::String("audius".into()));
                                    Value::Object(obj)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "audius",
                            "songs": songs,
                            "tracks": songs,
                            "playlists": playlists,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "audius", "error": err, "songs": [], "playlists": [] }),
                ),
            }
        }
        "/api/audius/playlist/tracks" => {
            let id = query_non_empty(&params, &["id", "url"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "audius", "error": "Thiếu ID hoặc liên kết playlist Audius.", "tracks": [] }),
                );
            }
            let limit = parse_query_int(&params, "limit", 0);
            let offset = parse_query_int(&params, "offset", 0);
            let is_http = id.to_lowercase().starts_with("http://")
                || id.to_lowercase().starts_with("https://");
            let data = if is_http {
                let state = match global_state() {
                    Ok(s) => s,
                    Err(e) => {
                        return send_json_value(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            json!({ "provider": "audius", "error": e, "tracks": [] }),
                        );
                    }
                };
                match state
                    .registry
                    .import_public_playlist_url(&Value::String(id.to_string()), None)
                    .await
                {
                    Ok(imported) => {
                        if !imported.get("ok").is_some_and(js_truthy) {
                            let err = imported
                                .get("error")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Không thể tải playlist Audius.");
                            return send_json_value(
                                StatusCode::BAD_REQUEST,
                                json!({ "provider": "audius", "error": err, "tracks": [] }),
                            );
                        }
                        imported
                    }
                    Err(err) => {
                        return send_json_value(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            json!({ "provider": "audius", "error": err, "tracks": [] }),
                        );
                    }
                }
            } else {
                match audius_api_rs::port::get_audius_playlist(Value::String(id.to_string())).await
                {
                    Ok(d) => d,
                    Err(err) => {
                        return send_json_value(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            json!({ "provider": "audius", "error": err, "tracks": [] }),
                        );
                    }
                }
            };
            send_json_value(
                StatusCode::OK,
                normalized_paged_playlist_response(
                    "audius",
                    id,
                    data.get("playlist"),
                    data.get("tracks"),
                    offset,
                    limit,
                ),
            )
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
