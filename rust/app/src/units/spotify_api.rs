//! Glue from the front door to `spotify-api-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use spotify_api_rs::port::SpotifyError;

use mineradio_app::http_util::{
    format_lyric_contract, js_number, query_map, query_non_empty, read_request_body_json,
    send_json, send_json_value, value_to_string,
};
use mineradio_app::server_routes::{parse_positive_clamped, resolve_spotify_playable_url};
use mineradio_app::state::global_state;

fn spotify_err_status(err: &SpotifyError) -> StatusCode {
    if err.status_code > 0 {
        StatusCode::from_u16(err.status_code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

fn spotify_err_code(err: &SpotifyError) -> String {
    if !err.code.is_empty() {
        err.code.clone()
    } else {
        err.message.clone()
    }
}

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    let params = query_map(req.uri());
    let state = match global_state() {
        Ok(s) => s,
        Err(e) => {
            return send_json_value(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "provider": "spotify", "error": e }),
            );
        }
    };

    match route {
        "/api/spotify/status" => match state.spotify.handle_status().await {
            Ok(data) => send_json_value(StatusCode::OK, data),
            Err(err) => send_json_value(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "provider": "spotify",
                    "configured": false,
                    "loggedIn": false,
                    "error": err.message,
                }),
            ),
        },
        "/api/spotify/setup/diagnostics" => match state.spotify.handle_setup_diagnostics().await {
            Ok(data) => send_json_value(StatusCode::OK, data),
            Err(err) => {
                let st = spotify_err_status(&err);
                let code = spotify_err_code(&err);
                let msg = if err.message.is_empty() {
                    "Kiểm tra kết nối Spotify thất bại.".to_string()
                } else {
                    err.message.clone()
                };
                send_json_value(
                    st,
                    json!({
                        "provider": "spotify",
                        "ok": false,
                        "ready": false,
                        "error": code,
                        "message": msg,
                        "checks": [],
                    }),
                )
            }
        },
        "/api/spotify/config" => {
            if req.method() != Method::POST {
                return send_json_value(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "provider": "spotify", "ok": false, "error": "METHOD_NOT_ALLOWED" }),
                );
            }
            let body = read_request_body_json(req).await;
            let saved = match state.spotify.save_config(body) {
                Ok(v) => v,
                Err(err_msg) => {
                    let configured = spotify_api_rs::port::get_spotify_config()
                        .ok()
                        .and_then(|c| c.get("configured").and_then(|v| v.as_bool()))
                        .unwrap_or(false);
                    let message = match err_msg.as_str() {
                        "SPOTIFY_CLIENT_ID_REQUIRED" => "Vui lòng dán Client ID Spotify trước.",
                        "SPOTIFY_CLIENT_ID_INVALID" => {
                            "Định dạng Client ID không hợp lệ, hãy sao chép đúng Client ID từ Spotify Dashboard."
                        }
                        "SPOTIFY_REDIRECT_URI_INVALID" => {
                            "Địa chỉ callback không hợp lệ, vui lòng dùng đúng địa chỉ 127.0.0.1 do Mineradio hiển thị."
                        }
                        _ => err_msg.as_str(),
                    };
                    let status = if err_msg.starts_with("SPOTIFY_CLIENT_ID_")
                        || err_msg.starts_with("SPOTIFY_REDIRECT_URI_")
                    {
                        StatusCode::BAD_REQUEST
                    } else {
                        StatusCode::INTERNAL_SERVER_ERROR
                    };
                    let missing: Vec<&str> = if err_msg == "SPOTIFY_CLIENT_ID_REQUIRED" {
                        vec!["SPOTIFY_CLIENT_ID"]
                    } else {
                        Vec::new()
                    };
                    return send_json_value(
                        status,
                        json!({
                            "provider": "spotify",
                            "ok": false,
                            "configured": configured,
                            "loggedIn": false,
                            "error": err_msg,
                            "message": message,
                            "missing": missing,
                        }),
                    );
                }
            };
            let status_val = match state.spotify.handle_status().await {
                Ok(v) => v,
                Err(err) => {
                    let configured = spotify_api_rs::port::get_spotify_config()
                        .ok()
                        .and_then(|c| c.get("configured").and_then(|v| v.as_bool()))
                        .unwrap_or(false);
                    return send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({
                            "provider": "spotify",
                            "ok": false,
                            "configured": configured,
                            "loggedIn": false,
                            "error": spotify_err_code(&err),
                            "message": err.message,
                            "missing": [],
                        }),
                    );
                }
            };
            let mut merged = status_val.as_object().cloned().unwrap_or_default();
            if let Some(saved_obj) = saved.as_object() {
                for (k, v) in saved_obj {
                    merged.insert(k.clone(), v.clone());
                }
            }
            let logged_in = merged
                .get("loggedIn")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let msg = if logged_in {
                merged
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                "Đã lưu Client ID Spotify, có thể mở ủy quyền OAuth chính thức.".to_string()
            };
            merged.insert("ok".into(), Value::Bool(true));
            merged.insert("configured".into(), Value::Bool(true));
            merged.insert("oauthConfigured".into(), Value::Bool(true));
            merged.insert("message".into(), Value::String(msg));
            send_json_value(StatusCode::OK, Value::Object(merged))
        }
        "/api/spotify/logout" => match spotify_api_rs::port::clear_spotify_token() {
            Ok(res) => send_json_value(StatusCode::OK, res),
            Err(err) => send_json_value(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "provider": "spotify", "ok": false, "error": err }),
            ),
        },
        "/api/spotify/user/playlists" => {
            let limit = parse_positive_clamped(&params, "limit", 300, 1, 500);
            let offset = mineradio_app::http_util::parse_query_int(&params, "offset", 0).max(0);
            match state
                .spotify
                .handle_user_playlists(&json!({ "limit": limit, "offset": offset }))
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "spotify", "loggedIn": false, "error": err.message, "playlists": [] }),
                ),
            }
        }
        "/api/spotify/song/like/check" => {
            let raw = query_non_empty(&params, &["ids", "id"]);
            let ids: Vec<Value> = raw
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.to_string()))
                .collect();
            match state
                .spotify
                .handle_library_check(&Value::String("track".into()), &Value::Array(ids))
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    spotify_err_status(&err),
                    json!({
                        "provider": "spotify",
                        "liked": {},
                        "error": spotify_err_code(&err),
                        "message": err.message,
                    }),
                ),
            }
        }
        "/api/spotify/song/like" => {
            let is_post = req.method() == Method::POST;
            let body = if is_post {
                read_request_body_json(req).await
            } else {
                json!({})
            };
            let song = if let Some(s) = body.get("song").filter(|v| !v.is_null()) {
                s.clone()
            } else {
                let id_v = {
                    let b = value_to_string(body.get("id"));
                    if !b.is_empty() {
                        b
                    } else {
                        params.get("id").cloned().unwrap_or_default()
                    }
                };
                let sp_id = {
                    let b = value_to_string(body.get("spotifyId"));
                    if !b.is_empty() {
                        b
                    } else {
                        params.get("spotifyId").cloned().unwrap_or_default()
                    }
                };
                let sp_uri = {
                    let b = value_to_string(body.get("spotifyUri").or_else(|| body.get("uri")));
                    if !b.is_empty() {
                        b
                    } else {
                        params.get("uri").cloned().unwrap_or_default()
                    }
                };
                json!({
                    "id": id_v,
                    "spotifyId": sp_id,
                    "spotifyUri": sp_uri,
                })
            };
            let liked = if let Some(v) = body.get("like").filter(|v| !v.is_null()) {
                value_to_string(Some(v)) != "false"
            } else {
                params.get("like").map(String::as_str).unwrap_or("true") != "false"
            };
            match state
                .spotify
                .handle_library_set(&Value::String("track".into()), &song, &Value::Bool(liked))
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => {
                    let code = spotify_err_code(&err);
                    let message = if code == "SPOTIFY_WRITE_SCOPE_REQUIRED" {
                        "Vui lòng kết nối lại Spotify trong bảng tài khoản để cấp quyền ghi thư viện."
                            .to_string()
                    } else {
                        err.message.clone()
                    };
                    send_json_value(
                        spotify_err_status(&err),
                        json!({
                            "provider": "spotify",
                            "success": false,
                            "error": code,
                            "message": message,
                            "missingScopes": err.missing_scopes,
                        }),
                    )
                }
            }
        }
        "/api/spotify/album/like/check" => {
            let raw = query_non_empty(&params, &["ids", "id"]);
            let ids: Vec<Value> = raw
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.to_string()))
                .collect();
            match state
                .spotify
                .handle_library_check(&Value::String("album".into()), &Value::Array(ids))
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    spotify_err_status(&err),
                    json!({
                        "provider": "spotify",
                        "liked": {},
                        "error": spotify_err_code(&err),
                        "message": err.message,
                    }),
                ),
            }
        }
        "/api/spotify/album/like" => {
            let is_post = req.method() == Method::POST;
            let body = if is_post {
                read_request_body_json(req).await
            } else {
                json!({})
            };
            let album = if let Some(a) = body.get("album").filter(|v| !v.is_null()) {
                a.clone()
            } else {
                let id_v = {
                    let b = value_to_string(body.get("id").or_else(|| body.get("albumId")));
                    if !b.is_empty() {
                        b
                    } else {
                        params.get("id").cloned().unwrap_or_default()
                    }
                };
                json!({
                    "id": id_v,
                    "albumId": value_to_string(body.get("albumId")),
                    "spotifyUri": value_to_string(body.get("spotifyUri").or_else(|| body.get("uri"))),
                })
            };
            let liked = if let Some(v) = body.get("like").filter(|v| !v.is_null()) {
                value_to_string(Some(v)) != "false"
            } else {
                params.get("like").map(String::as_str).unwrap_or("true") != "false"
            };
            match state
                .spotify
                .handle_library_set(&Value::String("album".into()), &album, &Value::Bool(liked))
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    spotify_err_status(&err),
                    json!({
                        "provider": "spotify",
                        "success": false,
                        "error": spotify_err_code(&err),
                        "message": err.message,
                        "missingScopes": err.missing_scopes,
                    }),
                ),
            }
        }
        "/api/spotify/playlist/add-song" => {
            if req.method() != Method::POST {
                return send_json_value(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "provider": "spotify", "success": false, "error": "METHOD_NOT_ALLOWED" }),
                );
            }
            let body = read_request_body_json(req).await;
            let pid = value_to_string(body.get("pid").or_else(|| body.get("playlistId")));
            let song = body.get("song").cloned().unwrap_or_else(|| body.clone());
            match state
                .spotify
                .handle_playlist_add_song(&Value::String(pid), &song)
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => {
                    let code = spotify_err_code(&err);
                    let message = if code == "SPOTIFY_WRITE_SCOPE_REQUIRED" {
                        "Vui lòng kết nối lại Spotify để cấp quyền chỉnh sửa playlist.".to_string()
                    } else {
                        err.message.clone()
                    };
                    send_json_value(
                        spotify_err_status(&err),
                        json!({
                            "provider": "spotify",
                            "success": false,
                            "error": code,
                            "message": message,
                            "missingScopes": err.missing_scopes,
                        }),
                    )
                }
            }
        }
        "/api/spotify/playlist/create" => {
            if req.method() != Method::POST {
                return send_json_value(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "provider": "spotify", "success": false, "error": "METHOD_NOT_ALLOWED" }),
                );
            }
            let body = read_request_body_json(req).await;
            let name = value_to_string(body.get("name"));
            let is_public = body.get("public").and_then(|v| v.as_bool()) == Some(true);
            let description = value_to_string(body.get("description"));
            match state
                .spotify
                .handle_create_playlist(
                    &Value::String(name),
                    &json!({ "public": is_public, "description": description }),
                )
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    spotify_err_status(&err),
                    json!({
                        "provider": "spotify",
                        "success": false,
                        "error": spotify_err_code(&err),
                        "message": err.message,
                        "missingScopes": err.missing_scopes,
                    }),
                ),
            }
        }
        "/api/spotify/playlist/collect" => {
            if req.method() != Method::POST {
                return send_json_value(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "provider": "spotify", "success": false, "error": "METHOD_NOT_ALLOWED" }),
                );
            }
            let body = read_request_body_json(req).await;
            let collected = if let Some(v) = body.get("collected").filter(|v| !v.is_null()) {
                value_to_string(Some(v)) != "false"
            } else {
                true
            };
            let target = json!({
                "id": value_to_string(body.get("id").or_else(|| body.get("playlistId"))),
                "spotifyUri": value_to_string(body.get("spotifyUri").or_else(|| body.get("uri"))),
            });
            match state
                .spotify
                .handle_library_set(
                    &Value::String("playlist".into()),
                    &target,
                    &Value::Bool(collected),
                )
                .await
            {
                Ok(result) => {
                    let mut out = result.as_object().cloned().unwrap_or_default();
                    out.insert("collected".into(), Value::Bool(collected));
                    out.insert("success".into(), Value::Bool(true));
                    send_json_value(StatusCode::OK, Value::Object(out))
                }
                Err(err) => send_json_value(
                    spotify_err_status(&err),
                    json!({
                        "provider": "spotify",
                        "success": false,
                        "error": spotify_err_code(&err),
                        "message": err.message,
                        "missingScopes": err.missing_scopes,
                    }),
                ),
            }
        }
        "/api/spotify/playlist/tracks" => {
            let id = query_non_empty(&params, &["id", "playlistId"]);
            let limit = parse_positive_clamped(&params, "limit", 48, 1, 100);
            let offset = mineradio_app::http_util::parse_query_int(&params, "offset", 0).max(0);
            let market = params.get("market").map(String::as_str).unwrap_or("");
            match state
                .spotify
                .handle_playlist_tracks(
                    &Value::String(id.to_string()),
                    &json!({ "limit": limit, "offset": offset, "market": market }),
                )
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "spotify", "error": err.message, "tracks": [] }),
                ),
            }
        }
        "/api/spotify/album/detail" => {
            let id = query_non_empty(&params, &["id", "albumId"]);
            let limit = parse_positive_clamped(&params, "limit", 80, 1, 100);
            let market = params.get("market").map(String::as_str).unwrap_or("");
            match state
                .spotify
                .handle_album_detail(
                    &Value::String(id.to_string()),
                    &json!({ "limit": limit, "market": market }),
                )
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "spotify", "error": err.message, "album": Value::Null, "songs": [] }),
                ),
            }
        }
        "/api/spotify/search" => {
            let kw = params.get("keywords").map(String::as_str).unwrap_or("");
            let limit = parse_positive_clamped(&params, "limit", 10, 4, 20);
            let offset = mineradio_app::http_util::parse_query_int(&params, "offset", 0).max(0);
            match state
                .spotify
                .handle_search(
                    &Value::String(kw.to_string()),
                    &json!(limit),
                    &json!(offset),
                )
                .await
            {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => {
                    let configured = spotify_api_rs::port::get_spotify_config()
                        .ok()
                        .and_then(|c| c.get("configured").and_then(|v| v.as_bool()))
                        .unwrap_or(false);
                    send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "provider": "spotify", "configured": configured, "error": err.message, "songs": [] }),
                    )
                }
            }
        }
        "/api/spotify/recommendations" => {
            let limit = parse_positive_clamped(&params, "limit", 10, 4, 10);
            match state.spotify.handle_recommendations(&json!(limit)).await {
                Ok(data) => send_json_value(StatusCode::OK, data),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "spotify", "error": err.message, "songs": [] }),
                ),
            }
        }
        "/api/spotify/song/url" => send_json_value(
            StatusCode::OK,
            resolve_spotify_playable_url(&state, &params).await,
        ),
        "/api/spotify/lyric" => {
            let song = json!({
                "provider": "spotify",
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
        _ => mineradio_app::static_files::not_found_response(),
    }
}
