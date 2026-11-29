//! Glue from the front door to `ytmusic-api-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use mineradio_app::http_util::{
    format_lyric_contract, js_number, js_truthy, normalize_track_with_provider, parse_query_int,
    query_map, query_non_empty, send_json, send_json_value, slice_items,
};
use mineradio_app::server_routes::{
    merge_provider_prefix, normalized_paged_playlist_response, parse_positive_clamped,
};
use mineradio_app::state::global_state;

fn map_podcast_items(items: Option<&Value>) -> Vec<Value> {
    items
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|item| {
                    let mut obj = item.as_object().cloned().unwrap_or_default();
                    let dj_name = obj
                        .get("artist")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("YouTube Music Podcast")
                        .to_string();
                    obj.insert("provider".into(), Value::String("ytmusic".into()));
                    obj.insert("source".into(), Value::String("ytmusic".into()));
                    obj.insert("type".into(), Value::String("podcast".into()));
                    obj.insert("djName".into(), Value::String(dj_name));
                    Value::Object(obj)
                })
                .collect()
        })
        .unwrap_or_default()
}

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    let params = query_map(req.uri());
    match route {
        "/api/ytmusic/search" => {
            let kw = query_non_empty(&params, &["keywords", "q"]);
            let search_type = params
                .get("type")
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or("song");
            let limit = parse_positive_clamped(&params, "limit", 20, 1, 50);
            let offset = parse_query_int(&params, "offset", 0).max(0);
            match ytmusic_api_rs::port::search_yt_music(
                Value::String(kw.to_string()),
                json!({ "type": search_type, "limit": limit, "offset": offset }),
            )
            .await
            {
                Ok(res_data) => {
                    let songs: Vec<Value> = res_data
                        .get("songs")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| normalize_track_with_provider(t, "ytmusic"))
                                .collect()
                        })
                        .unwrap_or_default();
                    let playlists = res_data
                        .get("playlists")
                        .cloned()
                        .unwrap_or_else(|| json!([]));
                    let next_offset = offset + songs.len() as i64;
                    let has_more = res_data.get("hasMore").is_some_and(js_truthy);
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "ytmusic",
                            "songs": songs,
                            "playlists": playlists,
                            "offset": offset,
                            "limit": limit,
                            "nextOffset": next_offset,
                            "hasMore": has_more,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "ytmusic", "error": err, "songs": [] }),
                ),
            }
        }
        "/api/ytmusic/song/url" => {
            let id = query_non_empty(&params, &["id", "url"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "ytmusic", "url": "", "error": "Thiếu ID hoặc URL video YouTube Music." }),
                );
            }
            let quality = params
                .get("quality")
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or("exhigh");
            let force_refresh = params.get("forceRefresh").map(String::as_str) == Some("1");
            match ytmusic_api_rs::port::get_yt_music_song_url(
                Value::String(id.to_string()),
                json!({ "quality": quality, "forceRefresh": force_refresh }),
            )
            .await
            {
                Ok(data) => {
                    let playable = data
                        .get("url")
                        .and_then(|v| v.as_str())
                        .is_some_and(|u| !u.is_empty());
                    let mut out = data.as_object().cloned().unwrap_or_default();
                    out.insert("provider".into(), Value::String("ytmusic".into()));
                    out.insert("id".into(), Value::String(id.to_string()));
                    out.insert("playable".into(), Value::Bool(playable));
                    send_json_value(StatusCode::OK, Value::Object(out))
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "ytmusic", "url": "", "playable": false, "error": err, "message": err }),
                ),
            }
        }
        "/api/ytmusic/lyric" => {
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
                "provider": "ytmusic",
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
        "/api/ytmusic/home" => {
            let limit = parse_positive_clamped(&params, "limit", 20, 1, 50);
            match ytmusic_api_rs::port::get_yt_music_home(json!({ "limit": limit })).await {
                Ok(data) => send_json_value(StatusCode::OK, merge_provider_prefix("ytmusic", data)),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "ytmusic", "error": err, "dailySongs": [], "playlists": [], "charts": [] }),
                ),
            }
        }
        "/api/ytmusic/playlist/tracks" => {
            let id = query_non_empty(&params, &["id", "url"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "ytmusic", "error": "Thiếu ID playlist YouTube Music.", "tracks": [] }),
                );
            }
            let limit = parse_query_int(&params, "limit", 0);
            let offset = parse_query_int(&params, "offset", 0);
            let fetch_limit = (limit + offset).max(100);
            match ytmusic_api_rs::port::get_yt_music_playlist(
                Value::String(id.to_string()),
                json!({ "limit": fetch_limit }),
            )
            .await
            {
                Ok(data) => send_json_value(
                    StatusCode::OK,
                    normalized_paged_playlist_response(
                        "ytmusic",
                        id,
                        data.get("playlist"),
                        data.get("tracks"),
                        offset,
                        limit,
                    ),
                ),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "ytmusic", "error": err, "tracks": [] }),
                ),
            }
        }
        "/api/podcast/my/items" => send_json_value(
            StatusCode::OK,
            json!({ "ok": true, "items": [], "itemType": "radio" }),
        ),
        "/api/podcast/search" => {
            let kw = query_non_empty(&params, &["keywords", "q"]).trim();
            let limit = parse_positive_clamped(&params, "limit", 18, 6, 30);
            if kw.is_empty() {
                return send_json_value(StatusCode::OK, json!({ "podcasts": [], "total": 0 }));
            }
            match ytmusic_api_rs::port::search_yt_music_podcasts(
                Value::String(kw.to_string()),
                Some(limit as f64),
            )
            .await
            {
                Ok(res_data) => {
                    let podcasts = map_podcast_items(res_data.get("items"));
                    let total = podcasts.len();
                    send_json_value(
                        StatusCode::OK,
                        json!({ "podcasts": podcasts, "total": total }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": err, "podcasts": [] }),
                ),
            }
        }
        "/api/podcast/hot" => {
            let limit = parse_positive_clamped(&params, "limit", 18, 6, 30);
            match ytmusic_api_rs::port::get_yt_music_hot_podcasts(Some(limit as f64)).await {
                Ok(res_data) => {
                    let podcasts = map_podcast_items(res_data.get("items"));
                    send_json_value(
                        StatusCode::OK,
                        json!({ "podcasts": podcasts, "more": false }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": err, "podcasts": [] }),
                ),
            }
        }
        "/api/podcast/detail" => {
            let rid = query_non_empty(&params, &["id", "rid"]).trim();
            if rid.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "Thiếu ID podcast." }),
                );
            }
            if ytmusic_api_rs::port::extract_video_id(Value::String(rid.to_string()))
                .ok()
                .as_ref()
                .is_some_and(js_truthy)
            {
                return send_json_value(
                    StatusCode::OK,
                    json!({
                        "podcast": {
                            "id": rid,
                            "provider": "ytmusic",
                            "type": "podcast",
                            "name": "YouTube Music Podcast",
                            "programCount": 1,
                        }
                    }),
                );
            }
            match ytmusic_api_rs::port::get_yt_music_playlist(
                Value::String(rid.to_string()),
                json!({ "limit": 30 }),
            )
            .await
            {
                Ok(pl) => {
                    let prog_count = pl
                        .get("tracks")
                        .and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let mut podcast = pl
                        .get("playlist")
                        .and_then(|v| v.as_object())
                        .cloned()
                        .unwrap_or_default();
                    podcast.insert("programCount".into(), json!(prog_count));
                    send_json_value(StatusCode::OK, json!({ "podcast": Value::Object(podcast) }))
                }
                Err(err) => {
                    send_json_value(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": err }))
                }
            }
        }
        "/api/podcast/programs" => {
            let rid = query_non_empty(&params, &["id", "rid"]).trim();
            if rid.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "Thiếu ID podcast.", "programs": [] }),
                );
            }
            let limit = parse_positive_clamped(&params, "limit", 30, 10, 60);
            let offset = parse_query_int(&params, "offset", 0).max(0);
            if ytmusic_api_rs::port::extract_video_id(Value::String(rid.to_string()))
                .ok()
                .as_ref()
                .is_some_and(js_truthy)
            {
                let name = params
                    .get("title")
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| "YouTube Music Podcast".to_string());
                let artist = params
                    .get("artist")
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| "Podcast".to_string());
                let cover = params.get("cover").cloned().unwrap_or_default();
                let duration = params
                    .get("duration")
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|x| x.is_finite())
                    .unwrap_or(0.0);
                let single = json!({
                    "id": rid,
                    "provider": "ytmusic",
                    "source": "ytmusic",
                    "type": "podcast",
                    "name": name,
                    "artist": artist,
                    "cover": cover,
                    "duration": duration,
                });
                return send_json_value(
                    StatusCode::OK,
                    json!({
                        "radio": { "id": rid, "name": name },
                        "programs": [single],
                        "more": false,
                        "total": 1,
                    }),
                );
            }
            match ytmusic_api_rs::port::get_yt_music_playlist(
                Value::String(rid.to_string()),
                json!({ "limit": limit + offset }),
            )
            .await
            {
                Ok(data) => {
                    let mapped: Vec<Value> = data
                        .get("tracks")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|t| {
                                    let mut n = normalize_track_with_provider(t, "ytmusic")?;
                                    if let Some(obj) = n.as_object_mut() {
                                        obj.insert("type".into(), Value::String("podcast".into()));
                                    }
                                    Some(n)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let paged = slice_items(mapped, offset, limit);
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "radio": data.get("playlist").cloned().unwrap_or(Value::Null),
                            "programs": paged.items,
                            "more": paged.has_more,
                            "total": paged.total,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": err, "programs": [] }),
                ),
            }
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
