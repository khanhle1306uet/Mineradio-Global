//! Glue from the front door to `providers-registry-rs` and fallback `server.js` routes.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use regex::Regex;
use serde_json::{Value, json};

use mineradio_app::http_util::{
    format_lyric_contract, js_number, js_truthy, normalize_track_with_provider,
    parse_provider_prefixed_id, parse_query_int, query_map, query_non_empty,
    read_request_body_json, send_json, send_json_value, slice_items, value_to_string,
};
use mineradio_app::server_routes::{
    build_album_not_found_payload, extract_playlist_id_digits, handle_discover_home,
    handle_fallback, handle_unified_search, parse_positive_clamped, resolve_unified_song_url,
};
use mineradio_app::state::global_state;
use mineradio_app::weather::{WeatherParams, build_weather_radio, fetch_ip_weather_location};

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    if route == "*" {
        return handle_fallback(req).await;
    }

    let state = match global_state() {
        Ok(s) => s,
        Err(e) => {
            return send_json_value(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "ok": false, "error": e }),
            );
        }
    };
    let params = query_map(req.uri());

    match route {
        "/api/discover/home" => send_json_value(StatusCode::OK, handle_discover_home(&state).await),
        "/api/weather/radio" => {
            let weather_params = WeatherParams {
                city: query_non_empty(&params, &["city", "q"]).to_string(),
                lat: params.get("lat").cloned().unwrap_or_default(),
                lon: params.get("lon").cloned().unwrap_or_default(),
                timezone: params.get("timezone").cloned().unwrap_or_default(),
                name: params.get("name").cloned().unwrap_or_default(),
            };
            send_json_value(
                StatusCode::OK,
                build_weather_radio(&state, &weather_params).await,
            )
        }
        "/api/weather/ip-location" => match fetch_ip_weather_location(&state).await {
            Ok(loc) => send_json_value(StatusCode::OK, json!({ "ok": true, "location": loc })),
            Err(err) => send_json_value(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "ok": false, "error": err, "location": Value::Null }),
            ),
        },
        "/api/search" => {
            let kw = query_non_empty(&params, &["keywords", "q"]);
            let provider = params
                .get("provider")
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or("all");
            let limit = parse_positive_clamped(&params, "limit", 20, 1, 50);
            let offset = parse_query_int(&params, "offset", 0).max(0);
            match handle_unified_search(&state, kw, provider, limit, offset).await {
                Ok(res) => send_json_value(StatusCode::OK, res),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": err, "songs": [] }),
                ),
            }
        }
        "/api/song/url" => {
            let mut resolve_params = params;
            if !resolve_params.contains_key("provider")
                && let Some(src) = resolve_params.get("source").cloned()
            {
                resolve_params.insert("provider".to_string(), src);
            }
            send_json_value(
                StatusCode::OK,
                resolve_unified_song_url(&state, &resolve_params).await,
            )
        }
        "/api/lyric" => {
            let raw_id = params.get("id").map(String::as_str).unwrap_or("");
            let explicit_prov = query_non_empty(&params, &["provider", "source"]);
            let (parsed_prov, parsed_id) = parse_provider_prefixed_id(raw_id, explicit_prov);
            let name = params.get("name").map(String::as_str).unwrap_or("");
            let artist = params.get("artist").map(String::as_str).unwrap_or("");
            if parsed_id.is_empty() && name.is_empty() {
                let mut map = format_lyric_contract(&json!({}));
                let mut out = indexmap::IndexMap::new();
                out.insert(
                    "error".to_string(),
                    Value::String("Thiếu ID hoặc tên bài hát.".to_string()),
                );
                for (k, v) in map.drain(..) {
                    out.insert(k, v);
                }
                return send_json(StatusCode::BAD_REQUEST, &out);
            }
            let duration = params
                .get("duration")
                .map(|s| js_number(&Value::String(s.clone())))
                .filter(|x| x.is_finite())
                .unwrap_or(0.0);
            let song = json!({
                "provider": parsed_prov,
                "id": parsed_id,
                "name": name,
                "artist": artist,
                "album": params.get("album").map(String::as_str).unwrap_or(""),
                "duration": duration,
            });
            match state.registry.resolve_unified_lyrics(&song, None).await {
                Ok(result) => send_json(StatusCode::OK, &format_lyric_contract(&result)),
                Err(err) => {
                    let mut map = format_lyric_contract(&json!({}));
                    let mut out = indexmap::IndexMap::new();
                    out.insert("error".to_string(), Value::String(err));
                    for (k, v) in map.drain(..) {
                        out.insert(k, v);
                    }
                    send_json(StatusCode::INTERNAL_SERVER_ERROR, &out)
                }
            }
        }
        "/api/playlist/tracks" => {
            let raw_id = params.get("id").map(|s| s.trim()).unwrap_or("");
            if raw_id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "Thiếu ID playlist.", "tracks": [] }),
                );
            }
            let explicit_prov = query_non_empty(&params, &["provider", "source"]);
            let (mut provider, mut clean_id) = parse_provider_prefixed_id(raw_id, explicit_prov);
            if provider.is_empty()
                && let Ok(detected) = providers_registry_rs::port::detect_playlist_provider(
                    Value::String(clean_id.clone()),
                )
                && !detected.is_null()
                && let Some(det_prov) = detected
                    .get("provider")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
            {
                provider = det_prov.to_string();
                let next_id = detected
                    .get("listId")
                    .or_else(|| detected.get("url"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&clean_id)
                    .to_string();
                clean_id = next_id;
            }
            if provider.is_empty() {
                let yt_re = Regex::new(r"^(?:PL|VL|RD|OLAK|UU|FL)[A-Za-z0-9_-]{6,}$")
                    .expect("valid yt playlist regex");
                let digits_re = Regex::new(r"^\d{4,}$").expect("valid digits regex");
                if yt_re.is_match(&clean_id) {
                    provider = "ytmusic".to_string();
                } else if digits_re.is_match(&clean_id) {
                    provider = "soundcloud".to_string();
                } else {
                    provider = "nct".to_string();
                }
            }

            let limit = parse_query_int(&params, "limit", 0);
            let offset = parse_query_int(&params, "offset", 0);

            if provider == "spotify" {
                let market = params.get("market").map(String::as_str).unwrap_or("");
                let eff_limit = if limit > 0 { limit } else { 48 };
                return match state
                    .spotify
                    .handle_playlist_tracks(
                        &Value::String(clean_id),
                        &json!({ "limit": eff_limit, "offset": offset, "market": market }),
                    )
                    .await
                {
                    Ok(data) => send_json_value(StatusCode::OK, data),
                    Err(err) => send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "error": err.message, "tracks": [] }),
                    ),
                };
            }

            let playlist_data: Option<Value> = match provider.as_str() {
                "ytmusic" => ytmusic_api_rs::port::get_yt_music_playlist(
                    Value::String(clean_id.clone()),
                    json!({ "limit": (limit + offset).max(100) }),
                )
                .await
                .ok(),
                "soundcloud" => soundcloud_api_rs::port::get_sound_cloud_playlist(Value::String(
                    clean_id.clone(),
                ))
                .await
                .ok(),
                "audius" => {
                    let is_http = clean_id.to_lowercase().starts_with("http://")
                        || clean_id.to_lowercase().starts_with("https://");
                    if is_http {
                        state
                            .registry
                            .import_public_playlist_url(&Value::String(clean_id.clone()), None)
                            .await
                            .ok()
                            .filter(|v| v.get("ok").is_some_and(js_truthy))
                    } else {
                        audius_api_rs::port::get_audius_playlist(Value::String(clean_id.clone()))
                            .await
                            .ok()
                    }
                }
                "deezer" => {
                    let dz_id = extract_playlist_id_digits(&clean_id);
                    deezer_api_rs::port::get_deezer_playlist(Value::String(dz_id))
                        .await
                        .ok()
                }
                "jiosaavn" => {
                    jiosaavn_api_rs::port::get_jio_saavn_playlist(Value::String(clean_id.clone()))
                        .await
                        .ok()
                }
                "nct" => {
                    let mut pd =
                        nct_api_rs::port::get_nct_playlist(Value::String(clean_id.clone()))
                            .await
                            .ok();
                    let has_tracks = pd
                        .as_ref()
                        .and_then(|d| d.get("tracks"))
                        .and_then(|t| t.as_array())
                        .is_some_and(|a| !a.is_empty());
                    let is_http = clean_id.to_lowercase().starts_with("http://")
                        || clean_id.to_lowercase().starts_with("https://");
                    if !has_tracks
                        && !is_http
                        && let Ok(chart) =
                            nct_api_rs::port::get_nct_chart_detail(Value::String(clean_id.clone()))
                                .await
                        && let Some(tracks) = chart.get("tracks").and_then(|v| v.as_array())
                        && !tracks.is_empty()
                    {
                        let c = chart.get("chart").cloned().unwrap_or_else(|| json!({}));
                        let cid = c
                            .get("id")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&clean_id);
                        let cname = c
                            .get("title")
                            .or_else(|| c.get("name"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let ccover = c
                            .get("cover")
                            .or_else(|| c.get("image"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        pd = Some(json!({
                            "playlist": {
                                "id": cid,
                                "provider": "nct",
                                "name": cname,
                                "cover": ccover,
                                "trackCount": tracks.len(),
                                "creator": "NhacCuaTui",
                            },
                            "tracks": tracks,
                        }));
                    }
                    pd
                }
                _ => None,
            };

            let pd = playlist_data.unwrap_or_else(|| json!({}));
            send_json_value(
                StatusCode::OK,
                mineradio_app::server_routes::normalized_paged_playlist_response(
                    &provider,
                    &clean_id,
                    pd.get("playlist"),
                    pd.get("tracks"),
                    offset,
                    limit,
                ),
            )
        }
        "/api/playlist/import" => {
            let is_post = req.method() == Method::POST;
            let body = if is_post {
                read_request_body_json(req).await
            } else {
                json!({})
            };
            let target_url = {
                let from_body = value_to_string(body.get("url"));
                let trimmed = from_body.trim().to_string();
                if !trimmed.is_empty() {
                    trimmed
                } else {
                    params
                        .get("url")
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default()
                }
            };
            if target_url.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "Vui lòng cung cấp URL playlist công khai." }),
                );
            }
            match state
                .registry
                .import_public_playlist_url(&Value::String(target_url), None)
                .await
            {
                Ok(imported) => {
                    let ok = imported.get("ok").is_some_and(js_truthy);
                    send_json_value(
                        if ok {
                            StatusCode::OK
                        } else {
                            StatusCode::BAD_REQUEST
                        },
                        imported,
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "ok": false, "error": err }),
                ),
            }
        }
        "/api/song/comments" => {
            if req.method() == Method::POST {
                return send_json_value(
                    StatusCode::OK,
                    json!({
                        "created": false,
                        "supported": false,
                        "message": "Tính năng gửi bình luận không khả dụng trên nguồn phát hiện tại.",
                    }),
                );
            }
            let id = params.get("id").map(String::as_str).unwrap_or("");
            send_json_value(
                StatusCode::OK,
                json!({
                    "id": id,
                    "total": 0,
                    "comments": [],
                    "hot": false,
                }),
            )
        }
        "/api/album/detail" => {
            let id = query_non_empty(&params, &["id", "albumId"]).trim();
            let provider = params
                .get("provider")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            let limit = parse_positive_clamped(&params, "limit", 80, 10, 120);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::OK,
                    build_album_not_found_payload(&provider, id),
                );
            }
            match provider.as_str() {
                "spotify" => match state
                    .spotify
                    .handle_album_detail(&Value::String(id.to_string()), &json!({ "limit": limit }))
                    .await
                {
                    Ok(data) => send_json_value(StatusCode::OK, data),
                    Err(err) => send_json_value(
                        StatusCode::OK,
                        json!({ "provider": "unknown", "album": Value::Null, "songs": [], "total": 0, "error": err.message }),
                    ),
                },
                "nct" => {
                    match nct_api_rs::port::get_nct_playlist(Value::String(id.to_string())).await {
                        Ok(data) => {
                            let songs: Vec<Value> = data
                                .get("tracks")
                                .and_then(|v| v.as_array())
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|t| normalize_track_with_provider(t, "nct"))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let total = songs.len();
                            send_json_value(
                                StatusCode::OK,
                                json!({
                                    "provider": "nct",
                                    "album": data.get("playlist").cloned().unwrap_or(Value::Null),
                                    "songs": songs,
                                    "total": total,
                                }),
                            )
                        }
                        Err(err) => send_json_value(
                            StatusCode::OK,
                            json!({ "provider": "unknown", "album": Value::Null, "songs": [], "total": 0, "error": err }),
                        ),
                    }
                }
                "deezer" => {
                    match deezer_api_rs::port::get_deezer_album(Value::String(id.to_string())).await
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
                            StatusCode::OK,
                            json!({ "provider": "unknown", "album": Value::Null, "songs": [], "total": 0, "error": err }),
                        ),
                    }
                }
                "jiosaavn" => {
                    match jiosaavn_api_rs::port::get_jio_saavn_album(Value::String(id.to_string()))
                        .await
                    {
                        Ok(data) => {
                            let songs: Vec<Value> = data
                                .get("songs")
                                .or_else(|| data.get("tracks"))
                                .and_then(|v| v.as_array())
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|t| {
                                            normalize_track_with_provider(t, "jiosaavn")
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            let total = songs.len();
                            send_json_value(
                                StatusCode::OK,
                                json!({
                                    "provider": "jiosaavn",
                                    "album": data.get("album").cloned().unwrap_or(Value::Null),
                                    "songs": songs,
                                    "total": total,
                                }),
                            )
                        }
                        Err(err) => send_json_value(
                            StatusCode::OK,
                            json!({ "provider": "unknown", "album": Value::Null, "songs": [], "total": 0, "error": err }),
                        ),
                    }
                }
                "ytmusic" => match ytmusic_api_rs::port::get_yt_music_album(
                    Value::String(id.to_string()),
                    json!({ "limit": limit }),
                )
                .await
                {
                    Ok(data) => {
                        let songs: Vec<Value> = data
                            .get("songs")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|t| normalize_track_with_provider(t, "ytmusic"))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let total = songs.len();
                        send_json_value(
                            StatusCode::OK,
                            json!({
                                "provider": "ytmusic",
                                "album": data.get("album").cloned().unwrap_or(Value::Null),
                                "songs": songs,
                                "total": total,
                            }),
                        )
                    }
                    Err(err) => send_json_value(
                        StatusCode::OK,
                        json!({ "provider": "unknown", "album": Value::Null, "songs": [], "total": 0, "error": err }),
                    ),
                },
                _ => send_json_value(StatusCode::OK, build_album_not_found_payload(&provider, id)),
            }
        }
        "/api/artist/detail" => {
            let id = params.get("id").map(|s| s.trim()).unwrap_or("");
            let name = params.get("name").map(|s| s.trim()).unwrap_or("");
            let limit = parse_positive_clamped(&params, "limit", 20, 5, 50);
            let prov = params
                .get("provider")
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or("all");
            let songs = if !name.is_empty() {
                match handle_unified_search(&state, name, prov, limit, 0).await {
                    Ok(res_data) => res_data
                        .get("songs")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default(),
                    Err(err) => {
                        return send_json_value(
                            StatusCode::OK,
                            json!({
                                "id": "",
                                "artist": { "id": "", "name": "", "avatar": "", "brief": "" },
                                "songs": [],
                                "error": err,
                            }),
                        );
                    }
                }
            } else {
                Vec::new()
            };
            let _ = slice_items(Vec::new(), 0, 0);
            send_json_value(
                StatusCode::OK,
                json!({
                    "id": id,
                    "artist": {
                        "id": id,
                        "name": name,
                        "avatar": "",
                        "brief": "",
                        "musicSize": songs.len(),
                        "albumSize": 0,
                    },
                    "songs": songs,
                }),
            )
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
