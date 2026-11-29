//! Glue from the front door to `radiobrowser-api-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use mineradio_app::http_util::{
    normalize_track_with_provider, parse_query_int, query_map, query_non_empty, send_json_value,
};
use mineradio_app::server_routes::resolve_unified_song_url;
use mineradio_app::state::global_state;

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    let params = query_map(req.uri());
    match route {
        "/api/radio/search" => {
            let q = query_non_empty(&params, &["keywords", "q"]);
            let limit = parse_query_int(&params, "limit", 20);
            let country_code = query_non_empty(&params, &["countryCode", "country"]);
            let tag = params.get("tag").map(String::as_str).unwrap_or("");
            match radiobrowser_api_rs::port::search_radio_stations(
                Value::String(q.to_string()),
                Some(json!({ "limit": limit, "countryCode": country_code, "tag": tag })),
            )
            .await
            {
                Ok(data) => {
                    let stations: Vec<Value> = data
                        .get("stations")
                        .or_else(|| data.get("songs"))
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|s| normalize_track_with_provider(s, "radio"))
                                .collect()
                        })
                        .unwrap_or_default();
                    let total = data
                        .get("total")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(stations.len() as i64);
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "radio",
                            "stations": stations,
                            "songs": stations,
                            "total": total,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "radio", "error": err, "stations": [], "songs": [] }),
                ),
            }
        }
        "/api/radio/top" => {
            let limit = parse_query_int(&params, "limit", 24);
            let country_code = query_non_empty(&params, &["countryCode", "country"]);
            let tag = params.get("tag").map(String::as_str).unwrap_or("");
            match radiobrowser_api_rs::port::get_top_radio_stations(Some(json!({
                "limit": limit,
                "countryCode": country_code,
                "tag": tag,
            })))
            .await
            {
                Ok(data) => {
                    let stations: Vec<Value> = data
                        .get("stations")
                        .or_else(|| data.get("songs"))
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|s| normalize_track_with_provider(s, "radio"))
                                .collect()
                        })
                        .unwrap_or_default();
                    let total = data
                        .get("total")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(stations.len() as i64);
                    send_json_value(
                        StatusCode::OK,
                        json!({
                            "provider": "radio",
                            "stations": stations,
                            "songs": stations,
                            "total": total,
                        }),
                    )
                }
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "radio", "error": err, "stations": [], "songs": [] }),
                ),
            }
        }
        "/api/radio/countries" => {
            let limit = parse_query_int(&params, "limit", 30);
            match radiobrowser_api_rs::port::get_radio_countries(Some(limit as f64)).await {
                Ok(countries) => send_json_value(
                    StatusCode::OK,
                    json!({
                        "provider": "radio",
                        "countries": if countries.is_array() { countries } else { json!([]) },
                    }),
                ),
                Err(err) => send_json_value(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "provider": "radio", "error": err, "countries": [] }),
                ),
            }
        }
        "/api/radio/song/url" => {
            let id = query_non_empty(&params, &["id", "stationuuid"]);
            if id.is_empty() {
                return send_json_value(
                    StatusCode::BAD_REQUEST,
                    json!({ "provider": "radio", "error": "Thiếu mã đài phát thanh." }),
                );
            }
            let state = match global_state() {
                Ok(s) => s,
                Err(e) => {
                    return send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "provider": "radio", "playable": false, "isLiveStream": true, "url": "", "error": e }),
                    );
                }
            };
            let mut resolve_params = HashMap::new();
            resolve_params.insert("id".to_string(), id.to_string());
            resolve_params.insert("provider".to_string(), "radio".to_string());
            send_json_value(
                StatusCode::OK,
                resolve_unified_song_url(&state, &resolve_params).await,
            )
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
