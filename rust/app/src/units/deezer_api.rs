//! Glue from the front door to `deezer-api-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use mineradio_app::http_util::{
    js_truthy, normalize_track_with_provider, parse_query_int, query_map, query_non_empty,
    send_json_value,
};
use mineradio_app::server_routes::{
    extract_playlist_id_digits, normalized_paged_playlist_response, resolve_unified_song_url,
};
use mineradio_app::state::global_state;

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    let params = query_map(req.uri());
    match route {
        "/api/deezer/search" => {
            let q = query_non_empty(&params, &["keywords", "q"]);
            let limit = parse_query_int(&params, "limit", 12);
            let offset = parse_query_int(&params, "offset", 0);
            match deezer_api_rs::port::search_deezer(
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
                                .filter_map(|t| normalize_track_with_provider(t, "deezer"))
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
                            "provider": "deezer",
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
                    json!({ "provider": "deezer", "error": err, "songs": [], "tracks": [] }),
                ),
            }
        }
        "/api/deezer/song/url" => {
            let id = params.get("id").map(String::as_str).unwrap_or("");
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "deezer", "error": "Thiếu ID bài hát Deezer." }),
                );
            }
            let preview_only = params.get("previewOnly").map(String::as_str) == Some("1")
                || params.get("full").map(String::as_str) == Some("0");
            if preview_only {
                return match deezer_api_rs::port::get_deezer_song_url(Value::String(id.to_string()))
                    .await
                {
                    Ok(preview_data) => {
                        let playable = preview_data
                            .get("url")
                            .and_then(|v| v.as_str())
                            .is_some_and(|u| !u.is_empty());
                        let mut out = preview_data.as_object().cloned().unwrap_or_default();
                        out.insert("provider".into(), Value::String("deezer".into()));
                        out.insert("playable".into(), Value::Bool(playable));
                        send_json_value(StatusCode::OK, Value::Object(out))
                    }
                    Err(err) => send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "provider": "deezer", "playable": false, "url": "", "error": err }),
                    ),
                };
            }
            let state = match global_state() {
                Ok(s) => s,
                Err(e) => {
                    return send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "provider": "deezer", "playable": false, "url": "", "error": e }),
                    );
                }
            };
            let mut resolve_params = params;
            resolve_params.insert("provider".to_string(), "deezer".to_string());
            if !resolve_params.contains_key("fallback") {
                resolve_params.insert("fallback".to_string(), "1".to_string());
            }
            send_json_value(
                StatusCode::OK,
                resolve_unified_song_url(&state, &resolve_params).await,
            )
        }
        "/api/deezer/charts" => {
            let limit = parse_query_int(&params, "limit", 20);
            match deezer_api_rs::port::get_deezer_charts(Some(limit as f64)).await {
                Ok(data) => {
                    let songs: Vec<Value> = data
                        .get("songs")
                        .or_else(|| data.get("tracks"))
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| normalize_track_with_provider(t, "deezer"))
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
                                    obj.insert("provider".into(), Value::String("deezer".into()));
                                    obj.insert("source".into(), Value::String("deezer".into()));
                                    Value::Object(obj)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "deezer",
                            "songs": songs,
                            "tracks": songs,
                            "playlists": playlists,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "deezer", "error": err, "songs": [], "playlists": [] }),
                ),
            }
        }
        "/api/deezer/playlist/tracks" => {
            let id = query_non_empty(&params, &["id", "url"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "deezer", "error": "Thiếu ID playlist Deezer.", "tracks": [] }),
                );
            }
            let limit = parse_query_int(&params, "limit", 0);
            let offset = parse_query_int(&params, "offset", 0);
            let clean_id = extract_playlist_id_digits(id);
            match deezer_api_rs::port::get_deezer_playlist(Value::String(clean_id.clone())).await {
                Ok(data) => send_json_value(
                    StatusCode::OK,
                    normalized_paged_playlist_response(
                        "deezer",
                        &clean_id,
                        data.get("playlist"),
                        data.get("tracks"),
                        offset,
                        limit,
                    ),
                ),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "deezer", "error": err, "tracks": [] }),
                ),
            }
        }
        "/api/deezer/album/detail" => {
            let id = query_non_empty(&params, &["id", "albumId"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "deezer", "error": "Thiếu ID album Deezer.", "songs": [] }),
                );
            }
            match deezer_api_rs::port::get_deezer_album(Value::String(id.to_string())).await {
                Ok(data) => {
                    let songs: Vec<Value> = data
                        .get("songs")
                        .or_else(|| data.get("tracks"))
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| normalize_track_with_provider(t, "deezer"))
                                .collect()
                        })
                        .unwrap_or_default();
                    let total = songs.len();
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "deezer",
                            "album": data.get("album").cloned().unwrap_or(Value::Null),
                            "songs": songs,
                            "total": total,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "deezer", "error": err, "album": Value::Null, "songs": [], "total": 0 }),
                ),
            }
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
