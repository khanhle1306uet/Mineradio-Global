//! Glue from the front door to `cuefield-rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use cuefield_rs::port::{
    append_cuefield_feedback, plan_cuefield_transition_with_cache, read_cuefield_feedback_stats,
};
use serde_json::{Value, json};

use mineradio_app::beatmap_cache::{beat_cache_root_info, read_beatmap_cache, write_beatmap_cache};
use mineradio_app::http_util::{query_map, read_request_body_json, send_json_value};
use mineradio_app::state::global_state;

pub async fn handle(route: &str, _params: HashMap<String, String>, req: Request) -> Response {
    if let Some(resp) = mineradio_app::http_util::preflight_if_options(&req) {
        return resp;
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

    match route {
        "/api/beatmap/cache/status" => {
            let info = beat_cache_root_info(&state.config.beatmap_cache_dir);
            let enabled = info.allowed && info.available;
            let reason = if !info.allowed {
                "C_DRIVE_DISABLED"
            } else if !info.available {
                "TARGET_DRIVE_UNAVAILABLE"
            } else {
                ""
            };
            let mode = if enabled { "disk" } else { "memory-only" };
            send_json_value(
                StatusCode::OK,
                json!({
                    "enabled": enabled,
                    "dir": info.dir,
                    "drive": info.drive,
                    "reason": reason,
                    "mode": mode,
                }),
            )
        }
        "/api/cuefield/transition" => {
            if req.method() != Method::POST {
                return send_json_value(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "ok": false, "error": "METHOD_NOT_ALLOWED" }),
                );
            }
            let body = read_request_body_json(req).await;
            let max_entry_time = body
                .get("maxEntryTime")
                .and_then(|v| v.as_f64())
                .filter(|x| x.is_finite() && *x != 0.0)
                .unwrap_or(32.0)
                .clamp(8.0, 32.0);
            let recent_recipes: Vec<Value> = body
                .get("recentRecipes")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    let start = arr.len().saturating_sub(2);
                    arr[start..].to_vec()
                })
                .unwrap_or_default();
            let exit_bias = body
                .get("exitBias")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("late");

            let opts = json!({
                "fromKey": body.get("fromKey").cloned().unwrap_or(Value::Null),
                "toKey": body.get("toKey").cloned().unwrap_or(Value::Null),
                "fromLrc": body.get("fromLrc").cloned().unwrap_or(Value::Null),
                "toLrc": body.get("toLrc").cloned().unwrap_or(Value::Null),
                "exitBias": exit_bias,
                "maxEntryTime": max_entry_time,
                "recentRecipes": recent_recipes,
                "minimumListenUntil": body.get("minimumListenUntil").cloned().unwrap_or(Value::Null),
                "enableLiveEndCrossfadeFallback": body.get("enableLiveEndCrossfadeFallback").and_then(|v| v.as_bool()) == Some(true),
                "enableCadenceFallback": body.get("enableCadenceFallback").and_then(|v| v.as_bool()) == Some(true),
                "boundaryEvidence": body.get("boundaryEvidence").cloned().unwrap_or(Value::Null),
                "tailEvidence": body.get("tailEvidence").cloned().unwrap_or(Value::Null),
            });

            let cache_dir = state.config.beatmap_cache_dir.clone();
            match plan_cuefield_transition_with_cache(&opts, |key| {
                read_beatmap_cache(&cache_dir, key).ok().flatten()
            }) {
                Ok(plan) => send_json_value(StatusCode::OK, plan),
                Err(err) => {
                    let msg = if err.is_empty() {
                        "CUEFIELD_TRANSITION_FAILED".to_string()
                    } else if err.starts_with("BEATMAP_CACHE_MISS:") {
                        "BEATMAP_CACHE_MISS".to_string()
                    } else {
                        err
                    };
                    send_json_value(
                        StatusCode::BAD_REQUEST,
                        json!({ "ok": false, "error": msg }),
                    )
                }
            }
        }
        "/api/cuefield/feedback" => {
            let file_val = Value::String(
                state
                    .config
                    .cuefield_feedback_file
                    .to_string_lossy()
                    .into_owned(),
            );
            if req.method() == Method::GET {
                return match read_cuefield_feedback_stats(file_val) {
                    Ok(stats) => {
                        send_json_value(StatusCode::OK, json!({ "ok": true, "stats": stats }))
                    }
                    Err(err) => send_json_value(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({
                            "ok": false,
                            "error": if err.is_empty() { "CUEFIELD_FEEDBACK_READ_FAILED" } else { err.as_str() }
                        }),
                    ),
                };
            }
            if req.method() == Method::POST {
                let body = read_request_body_json(req).await;
                return match append_cuefield_feedback(file_val, Some(body), None) {
                    Ok(record) => {
                        send_json_value(StatusCode::OK, json!({ "ok": true, "record": record }))
                    }
                    Err(err) => send_json_value(
                        StatusCode::BAD_REQUEST,
                        json!({
                            "ok": false,
                            "error": if err.is_empty() { "CUEFIELD_FEEDBACK_SAVE_FAILED" } else { err.as_str() }
                        }),
                    ),
                };
            }
            send_json_value(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "ok": false, "error": "METHOD_NOT_ALLOWED" }),
            )
        }
        "/api/beatmap/cache" => {
            if req.method() == Method::GET {
                let params = query_map(req.uri());
                let key = params.get("key").cloned().unwrap_or_default();
                return match read_beatmap_cache(&state.config.beatmap_cache_dir, &key) {
                    Ok(Some(entry)) => {
                        let resolved_key = entry
                            .get("key")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&key)
                            .to_string();
                        send_json_value(
                            StatusCode::OK,
                            json!({
                                "ok": true,
                                "hit": true,
                                "key": resolved_key,
                                "map": entry.get("map").cloned().unwrap_or(Value::Null),
                                "meta": entry.get("meta").cloned().unwrap_or_else(|| json!({})),
                                "savedAt": entry.get("savedAt").cloned().unwrap_or_else(|| json!(0)),
                            }),
                        )
                    }
                    Ok(None) => send_json_value(
                        StatusCode::OK,
                        json!({ "ok": true, "hit": false, "key": key }),
                    ),
                    Err(err) => send_json_value(
                        StatusCode::OK,
                        json!({
                            "ok": false,
                            "hit": false,
                            "enabled": false,
                            "mode": "memory-only",
                            "key": key,
                            "reason": err.code,
                            "dir": err.info.dir,
                        }),
                    ),
                };
            }
            if req.method() == Method::POST {
                let body = read_request_body_json(req).await;
                return match write_beatmap_cache(&state.config.beatmap_cache_dir, &body) {
                    Ok(res) => send_json_value(StatusCode::OK, res),
                    Err(err) => send_json_value(
                        StatusCode::OK,
                        json!({
                            "ok": false,
                            "enabled": false,
                            "mode": "memory-only",
                            "reason": err.code,
                            "dir": err.info.dir,
                        }),
                    ),
                };
            }
            send_json_value(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "ok": false, "error": "METHOD_NOT_ALLOWED" }),
            )
        }
        _ => mineradio_app::static_files::not_found_response(),
    }
}
