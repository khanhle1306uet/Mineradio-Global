//! Glue from the front door to `nct-api-rs`.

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
        "/api/nct/search" => {
            let kw = query_non_empty(&params, &["keywords", "q"]);
            let limit = parse_positive_clamped(&params, "limit", 20, 1, 50);
            let offset = parse_query_int(&params, "offset", 0).max(0);
            match nct_api_rs::port::search_nct(
                Value::String(kw.to_string()),
                Some(limit as f64),
                Some(offset as f64),
            )
            .await
            {
                Ok(res_data) => {
                    let songs: Vec<Value> = res_data
                        .get("songs")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| normalize_track_with_provider(t, "nct"))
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
                            "provider": "nct",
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
                    json!({ "provider": "nct", "error": err, "songs": [] }),
                ),
            }
        }
        "/api/nct/song/url" => {
            let id = query_non_empty(&params, &["id", "key"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "nct", "url": "", "error": "Thiếu mã bài hát NhacCuaTui." }),
                );
            }
            let quality = params
                .get("quality")
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or("exhigh");
            match nct_api_rs::port::get_nct_song_url(
                Value::String(id.to_string()),
                Some(json!({ "quality": quality })),
            )
            .await
            {
                Ok(data) => {
                    let playable = data
                        .get("url")
                        .and_then(|v| v.as_str())
                        .is_some_and(|u| !u.is_empty())
                        && !data.get("vipOnly").is_some_and(js_truthy);
                    let mut out = data.as_object().cloned().unwrap_or_default();
                    out.insert("provider".into(), Value::String("nct".into()));
                    out.insert("id".into(), Value::String(id.to_string()));
                    out.insert("playable".into(), Value::Bool(playable));
                    send_json_value(StatusCode::OK, Value::Object(out))
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "nct", "url": "", "playable": false, "error": err }),
                ),
            }
        }
        "/api/nct/lyric" => {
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
                "provider": "nct",
                "id": query_non_empty(&params, &["id", "key"]),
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
        "/api/nct/charts" => {
            let chart_key = query_non_empty(&params, &["id", "key"]);
            if !chart_key.is_empty() {
                return match nct_api_rs::port::get_nct_chart_detail(Value::String(
                    chart_key.to_string(),
                ))
                .await
                {
                    Ok(detail) => {
                        send_json_value(StatusCode::OK, merge_provider_prefix("nct", detail))
                    }
                    Err(err) => send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "provider": "nct", "error": err, "charts": [], "top100": [] }),
                    ),
                };
            }
            let (charts_res, top_res) = tokio::join!(
                nct_api_rs::port::get_nct_charts(),
                nct_api_rs::port::get_nct_top100(),
            );
            send_json_value(
                StatusCode::OK,
                json!({
                    "provider": "nct",
                    "charts": charts_res.unwrap_or_else(|_| json!([])),
                    "top100": top_res.unwrap_or_else(|_| json!([])),
                }),
            )
        }
        "/api/nct/playlist/tracks" => {
            let id = query_non_empty(&params, &["id", "url"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "nct", "error": "Thiếu mã hoặc liên kết playlist NhacCuaTui.", "tracks": [] }),
                );
            }
            let limit = parse_query_int(&params, "limit", 0);
            let offset = parse_query_int(&params, "offset", 0);
            let mut data = nct_api_rs::port::get_nct_playlist(Value::String(id.to_string()))
                .await
                .ok();
            let has_tracks = data
                .as_ref()
                .and_then(|d| d.get("tracks"))
                .and_then(|t| t.as_array())
                .is_some_and(|a| !a.is_empty());
            let is_http = id.to_lowercase().starts_with("http://")
                || id.to_lowercase().starts_with("https://");
            if !has_tracks
                && !is_http
                && let Ok(chart) =
                    nct_api_rs::port::get_nct_chart_detail(Value::String(id.to_string())).await
                && let Some(tracks) = chart.get("tracks").and_then(|v| v.as_array())
                && !tracks.is_empty()
            {
                let c = chart.get("chart").cloned().unwrap_or_else(|| json!({}));
                let cid = c
                    .get("id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(id);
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
                data = Some(json!({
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
            let d = data.unwrap_or_else(|| json!({}));
            send_json_value(
                StatusCode::OK,
                normalized_paged_playlist_response(
                    "nct",
                    id,
                    d.get("playlist"),
                    d.get("tracks"),
                    offset,
                    limit,
                ),
            )
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
