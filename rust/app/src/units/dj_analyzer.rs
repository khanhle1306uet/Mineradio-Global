//! Glue from the front door to `dj-analyzer-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use dj_analyzer_rs::port::{
    AnalyzeOpts, analyze_podcast_dj_intro_pure, analyze_podcast_dj_stream_pure,
};
use serde_json::json;

use mineradio_app::http_util::{query_map, send_json_value};
use mineradio_app::ssrf::is_safe_public_host_and_url;
use mineradio_app::state::USER_AGENT;

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
    }
    if route != "/api/podcast/dj-beatmap" {
        return mineradio_app::static_files::not_found_response();
    }
    let params = query_map(req.uri());
    let audio_url = params.get("url").map(String::as_str).unwrap_or("");
    let duration_sec = params
        .get("duration")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(0.0)
        .max(0.0);

    if !is_safe_public_host_and_url(audio_url).await {
        return send_json_value(
            StatusCode::FORBIDDEN,
            json!({ "error": "URL âm thanh không hợp lệ hoặc không an toàn." }),
        );
    }

    let intro_sec = params
        .get("intro")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(0.0)
        .max(0.0);

    let opts = AnalyzeOpts {
        duration_sec,
        intro_sec,
        user_agent: Some(USER_AGENT.to_string()),
        prefer_quality_full_stream: false,
    };

    let result = if intro_sec > 0.0 {
        analyze_podcast_dj_intro_pure(audio_url, opts).await
    } else {
        analyze_podcast_dj_stream_pure(audio_url, opts).await
    };

    match result {
        Ok(map) => send_json_value(StatusCode::OK, json!({ "ok": true, "map": map })),
        Err(err) => {
            let status = if err.contains("SSRF_BLOCKED") || err.contains("BLOCKED_UNSAFE") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            send_json_value(status, json!({ "ok": false, "error": err }))
        }
    }
}
