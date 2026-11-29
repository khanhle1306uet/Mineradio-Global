//! Local listening session journal (`/api/listen/report`, `/api/listen/total`).

use std::path::Path;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value};

use crate::http_util::{js_math_round, js_number, js_truthy, now_millis, utf16_slice_prefix};
use crate::state::{AppState, ListenSyncEntry};

const LISTEN_SYNC_JOURNAL_LIMIT: usize = 600;
const MAX_MS: f64 = (12 * 60 * 60 * 1000) as f64;

pub fn normalize_listen_report_provider(value: &str) -> &'static str {
    match value.trim().to_lowercase().as_str() {
        "ytmusic" => "ytmusic",
        "soundcloud" => "soundcloud",
        "nct" => "nct",
        "spotify" => "spotify",
        "local" => "local",
        _ => "",
    }
}

fn listen_report_song_id(provider: &str, song: &Map<String, Value>) -> String {
    static SPOTIFY_PREFIX_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re =
        SPOTIFY_PREFIX_RE.get_or_init(|| Regex::new(r"(?i)^spotify:track:").expect("valid regex"));

    if provider == "spotify" {
        let raw = first_str(song, &["spotifyId", "providerSongId", "id"]);
        return re.replace(&raw, "").to_string();
    }
    first_str(song, &["id", "providerSongId", "key"])
}

fn first_str(map: &Map<String, Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = map.get(*k) {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    return s.to_string();
                }
            } else if !v.is_null() {
                let s = v.to_string();
                if !s.is_empty() {
                    return s;
                }
            }
        }
    }
    String::new()
}

fn first_str_opt(map: &Map<String, Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = map.get(*k) {
            let s = match v {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => String::new(),
            };
            if !s.is_empty() {
                return s;
            }
        }
    }
    String::new()
}

struct ValidatedReport {
    provider: String,
    song_id: String,
    session_id: String,
    listen_ms: u64,
    duration_ms: u64,
    required_ms: u64,
    eligible: bool,
}

fn validate_listen_report(body: &Value) -> ValidatedReport {
    let empty_map = Map::new();
    let body_obj = body.as_object().unwrap_or(&empty_map);
    let song_obj = body_obj
        .get("song")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_map);

    let raw_prov = {
        let p = first_str_opt(body_obj, &["provider"]);
        if !p.is_empty() {
            p
        } else {
            first_str_opt(
                song_obj,
                &[
                    "provider",
                    "source",
                    "sourceKey",
                    "type",
                    "resolvedPlaybackProvider",
                ],
            )
        }
    };
    let normalized = normalize_listen_report_provider(&raw_prov);
    let provider = if normalized.is_empty() {
        "local".to_string()
    } else {
        normalized.to_string()
    };

    let song_id = listen_report_song_id(&provider, song_obj);
    let raw_session = body_obj
        .get("sessionId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let session_id = utf16_slice_prefix(raw_session, 160);

    let listen_num = body_obj.get("listenMs").map(js_number).unwrap_or(0.0);
    let listen_rounded = if listen_num.is_finite() {
        js_math_round(listen_num)
    } else {
        0.0
    };
    let listen_ms = listen_rounded.clamp(0.0, MAX_MS) as u64;

    let dur_num = body_obj.get("durationMs").map(js_number).unwrap_or(0.0);
    let dur_rounded = if dur_num.is_finite() {
        js_math_round(dur_num)
    } else {
        0.0
    };
    let duration_ms = dur_rounded.clamp(0.0, MAX_MS) as u64;

    let capped_listen_ms = if duration_ms > 0 {
        listen_ms.min(duration_ms.saturating_add(2500))
    } else {
        listen_ms
    };

    let required_f64 = if duration_ms > 0 {
        if duration_ms <= 30_000 {
            (duration_ms as f64) * 0.8
        } else {
            30_000.0_f64.min((duration_ms as f64) * 0.5)
        }
    } else {
        30_000.0
    };

    let song_type = song_obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let song_source = song_obj
        .get("source")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let trial = song_obj.get("trial").is_some_and(js_truthy);

    let min_required = 5000.0_f64.max(required_f64);
    let eligible = !provider.is_empty()
        && !song_id.is_empty()
        && session_id.encode_utf16().count() >= 8
        && (capped_listen_ms as f64) >= min_required
        && song_type != "local"
        && song_type != "podcast"
        && song_source != "podcast"
        && !trial;

    ValidatedReport {
        provider,
        song_id,
        session_id,
        listen_ms: capped_listen_ms,
        duration_ms,
        required_ms: required_f64.ceil() as u64,
        eligible,
    }
}

fn persist_journal(
    path: &Path,
    journal: &mut crate::state::ListenSyncJournal,
) -> Result<(), String> {
    let mut items: Vec<(String, ListenSyncEntry)> = journal.entries.drain(..).collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.1.submitted_at));
    items.truncate(LISTEN_SYNC_JOURNAL_LIMIT);
    journal.entries = items.into_iter().collect();

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp_name = format!(
        "{}.tmp-{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("journal"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    let serialized = serde_json::to_string_pretty(journal).map_err(|e| e.to_string())?;
    std::fs::write(&tmp_path, serialized).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp_path, path).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn handle_platform_listen_report(state: &AppState, body: &Value) -> Value {
    let report = validate_listen_report(body);
    let mut base = IndexMap::new();
    base.insert(
        "provider".to_string(),
        Value::String(report.provider.clone()),
    );
    base.insert("songId".to_string(), Value::String(report.song_id.clone()));
    base.insert(
        "sessionId".to_string(),
        Value::String(report.session_id.clone()),
    );
    base.insert(
        "listenMs".to_string(),
        Value::Number(report.listen_ms.into()),
    );
    base.insert(
        "durationMs".to_string(),
        Value::Number(report.duration_ms.into()),
    );
    base.insert("eligible".to_string(), Value::Bool(report.eligible));
    base.insert("localRecorded".to_string(), Value::Bool(true));
    base.insert("platformSubmitted".to_string(), Value::Bool(false));
    base.insert("historySynced".to_string(), Value::Bool(true));
    base.insert(
        "accountDurationSync".to_string(),
        Value::String("local-only".to_string()),
    );

    if !report.eligible {
        base.insert("accepted".to_string(), Value::Bool(false));
        base.insert("localRecorded".to_string(), Value::Bool(false));
        base.insert("historySynced".to_string(), Value::Bool(false));
        base.insert(
            "reason".to_string(),
            Value::String("LISTEN_REPORT_NOT_ELIGIBLE".to_string()),
        );
        base.insert(
            "requiredMs".to_string(),
            Value::Number(report.required_ms.into()),
        );
        return serde_json::to_value(base).unwrap_or(Value::Null);
    }

    let journal_key = format!("{}:local:{}", report.provider, report.session_id);
    if let Ok(mut journal) = state.listen_journal.lock() {
        if let Some(prev) = journal.entries.get(&journal_key).cloned() {
            base.insert("provider".to_string(), Value::String(prev.provider));
            base.insert("songId".to_string(), Value::String(prev.song_id));
            base.insert("listenMs".to_string(), Value::Number(prev.listen_ms.into()));
            base.insert(
                "durationMs".to_string(),
                Value::Number(prev.duration_ms.into()),
            );
            base.insert(
                "submittedAt".to_string(),
                Value::Number(prev.submitted_at.into()),
            );
            base.insert(
                "accountDurationSync".to_string(),
                Value::String(prev.account_duration_sync),
            );
            base.insert(
                "historySynced".to_string(),
                Value::Bool(prev.history_synced),
            );
            base.insert("accepted".to_string(), Value::Bool(true));
            base.insert("duplicate".to_string(), Value::Bool(true));
            base.insert("localRecorded".to_string(), Value::Bool(true));
            base.insert("platformSubmitted".to_string(), Value::Bool(false));
            return serde_json::to_value(base).unwrap_or(Value::Null);
        }

        let entry = ListenSyncEntry {
            provider: report.provider,
            song_id: report.song_id,
            listen_ms: report.listen_ms,
            duration_ms: report.duration_ms,
            submitted_at: now_millis(),
            account_duration_sync: "local-only".to_string(),
            history_synced: true,
        };
        journal.entries.insert(journal_key, entry);
        let _ = persist_journal(&state.config.listen_sync_file, &mut journal);
    }

    base.insert("accepted".to_string(), Value::Bool(true));
    serde_json::to_value(base).unwrap_or(Value::Null)
}

pub fn handle_listen_total(state: &AppState, raw_provider: &str) -> Value {
    let input = if raw_provider.is_empty() {
        "local"
    } else {
        raw_provider
    };
    let norm = normalize_listen_report_provider(input);
    let provider = if norm.is_empty() { "all" } else { norm };

    let (total_entries, total_listen_ms) = if let Ok(journal) = state.listen_journal.lock() {
        let mut count = 0usize;
        let mut sum = 0u64;
        for entry in journal.entries.values() {
            if provider == "all" || entry.provider == provider {
                count += 1;
                sum = sum.saturating_add(entry.listen_ms);
            }
        }
        (count, sum)
    } else {
        (0, 0)
    };

    let mut out = IndexMap::new();
    out.insert("provider".to_string(), Value::String(provider.to_string()));
    out.insert("supported".to_string(), Value::Bool(true));
    out.insert("localOnly".to_string(), Value::Bool(true));
    out.insert("readOnly".to_string(), Value::Bool(true));
    out.insert(
        "totalEntries".to_string(),
        Value::Number(total_entries.into()),
    );
    out.insert(
        "totalListenMs".to_string(),
        Value::Number(total_listen_ms.into()),
    );
    serde_json::to_value(out).unwrap_or(Value::Null)
}
