//! Glue from the front door to `soundcloud-api-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use mineradio_app::http_util::{
    format_lyric_contract, js_number, js_truthy, normalize_track_with_provider, parse_query_int,
    query_map, query_non_empty, send_json, send_json_value,
};
use mineradio_app::server_routes::{
    merge_provider_prefix, normalized_paged_playlist_response, parse_positive_clamped,
};
use mineradio_app::state::global_state;

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    let params = query_map(req.uri());
    match route {
        "/api/soundcloud/search" => {
            let kw = query_non_empty(&params, &["keywords", "q"]);
            let limit = parse_positive_clamped(&params, "limit", 20, 1, 50);
            let offset = parse_query_int(&params, "offset", 0).max(0);
            match soundcloud_api_rs::port::search_sound_cloud(
                Value::String(kw.to_string()),
                Some(limit as f64),
                Some(offset as f64),
                None,
            )
            .await
            {
                Ok(res_data) => {
                    let songs: Vec<Value> = res_data
                        .get("songs")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| normalize_track_with_provider(t, "soundcloud"))
                                .collect()
                        })
                        .unwrap_or_default();
                    let total = res_data
                        .get("total")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(songs.len() as i64);
                    let next_offset = offset + songs.len() as i64;
                    let has_more = res_data.get("hasMore").is_some_and(js_truthy);
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "soundcloud",
                            "songs": songs,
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
                    json!({ "provider": "soundcloud", "error": err, "songs": [] }),
                ),
            }
        }
        "/api/soundcloud/song/url" => {
            let raw_id = query_non_empty(&params, &["id", "url"]);
            let trimmed_id = raw_id.trim();
            let id =
                if trimmed_id.len() > 11 && trimmed_id[..11].eq_ignore_ascii_case("soundcloud:") {
                    trimmed_id[11..].trim()
                } else {
                    trimmed_id
                };
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "soundcloud", "url": "", "error": "Thiếu ID hoặc URL bài hát SoundCloud." }),
                );
            }
            let allow_preview = params.get("allowPreview").map(String::as_str) == Some("1");
            let force_refresh = params.get("forceRefresh").map(String::as_str) == Some("1");
            match soundcloud_api_rs::port::get_sound_cloud_song_url(
                Value::String(id.to_string()),
                Some(json!({ "allowPreview": allow_preview, "forceRefresh": force_refresh })),
            )
            .await
            {
                Ok(data) => {
                    let playable = data
                        .get("url")
                        .and_then(|v| v.as_str())
                        .is_some_and(|u| !u.is_empty());
                    let mut out = data.as_object().cloned().unwrap_or_default();
                    out.insert("provider".into(), Value::String("soundcloud".into()));
                    out.insert("id".into(), Value::String(id.to_string()));
                    out.insert("playable".into(), Value::Bool(playable));
                    send_json_value(StatusCode::OK, Value::Object(out))
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "soundcloud", "url": "", "playable": false, "error": err, "message": err }),
                ),
            }
        }
        "/api/soundcloud/lyric" => {
            let state = match global_state() {
                Ok(s) => s,
                Err(_) => {
                    return send_json(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        &format_lyric_contract(&json!({})),
                    );
                }
            };
            let song = json!({
                "provider": "soundcloud",
                "id": params.get("id").map(String::as_str).unwrap_or(""),
                "name": params.get("name").map(String::as_str).unwrap_or(""),
                "artist": params.get("artist").map(String::as_str).unwrap_or(""),
                "album": params.get("album").map(String::as_str).unwrap_or(""),
                "duration": params.get("duration").map(|s| js_number(&Value::String(s.clone()))).filter(|x| x.is_finite()).unwrap_or(0.0),
            });
            match state.registry.resolve_unified_lyrics(&song, None).await {
                Ok(result) => send_json(StatusCode::OK, &format_lyric_contract(&result)),
                Err(_) => send_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format_lyric_contract(&json!({})),
                ),
            }
        }
        "/api/soundcloud/charts" => {
            let kind = params
                .get("kind")
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or("trending");
            let genre = params
                .get("genre")
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or("soundcloud:genres:all-music");
            let limit = parse_positive_clamped(&params, "limit", 20, 1, 50);
            match soundcloud_api_rs::port::get_sound_cloud_charts(Some(json!({
                "kind": kind,
                "genre": genre,
                "limit": limit,
            })))
            .await
            {
                Ok(data) => {
                    send_json_value(StatusCode::OK, merge_provider_prefix("soundcloud", data))
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "soundcloud", "error": err, "songs": [], "playlists": [] }),
                ),
            }
        }
        "/api/soundcloud/playlist/tracks" => {
            let id = query_non_empty(&params, &["id", "url"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "soundcloud", "error": "Thiếu ID hoặc URL playlist SoundCloud.", "tracks": [] }),
                );
            }
            let limit = parse_query_int(&params, "limit", 0);
            let offset = parse_query_int(&params, "offset", 0);
            match soundcloud_api_rs::port::get_sound_cloud_playlist(Value::String(id.to_string()))
                .await
            {
                Ok(data) => send_json_value(
                    StatusCode::OK,
                    normalized_paged_playlist_response(
                        "soundcloud",
                        id,
                        data.get("playlist"),
                        data.get("tracks"),
                        offset,
                        limit,
                    ),
                ),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "soundcloud", "error": err, "tracks": [] }),
                ),
            }
        }
        "/api/soundcloud/resolve" => {
            let target_url = params.get("url").map(String::as_str).unwrap_or("");
            if target_url.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "soundcloud", "error": "Thiếu liên kết SoundCloud." }),
                );
            }
            match soundcloud_api_rs::port::resolve_sound_cloud_url(Value::String(
                target_url.to_string(),
            ))
            .await
            {
                Ok(resolved) => send_json_value(
                    StatusCode::OK,
                    merge_provider_prefix("soundcloud", resolved),
                ),
                Err(err) => send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "soundcloud", "error": err, "message": err }),
                ),
            }
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
