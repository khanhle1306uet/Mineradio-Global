use crate::js;
use crate::port::helpers::{field, finite_or_null, make_obj, round_eps, str_or_empty};
use serde_json::Value;

fn source_family(value: &Value) -> &'static str {
    let s = str_or_empty(value).trim().to_ascii_lowercase();
    match s.as_str() {
        "lyric" | "lyrics" | "lrc" => "lyric",
        "audio-envelope" | "rms" | "level" => "audio-envelope",
        "spectral-change" | "spectrum" => "spectral-change",
        "beat-grid" | "bar" | "downbeat" => "beat-grid",
        "section" | "structure" => "section",
        "stem" | "vocal-stem" | "accompaniment-stem" => "stem",
        _ => "",
    }
}

fn evidence_families(value: &Value) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    if let Some(arr) = value.as_array() {
        for item in arr {
            let fam = source_family(item);
            if !fam.is_empty() && !out.contains(&fam) {
                out.push(fam);
            }
        }
    }
    out
}

fn normalized_vocal_state(value: &Value) -> String {
    let s = str_or_empty(value).trim().to_ascii_lowercase();
    match s.as_str() {
        "ended" | "active" | "unknown" | "inactive" => s,
        _ => "unknown".to_string(),
    }
}

fn push_unique_capped(reasons: &mut Vec<String>, reason: &str) {
    if !reasons.iter().any(|r| r == reason) && reasons.len() < 8 {
        reasons.push(reason.to_string());
    }
}

pub fn evaluate_cadence_boundary(evidence: &Value, context: &Value) -> Value {
    let mut reasons: Vec<String> = Vec::new();
    let confidence = finite_or_null(field(evidence, "confidence"));
    let audio_distance = finite_or_null(field(evidence, "audioBoundaryDistance"));
    let bar_distance = finite_or_null(field(evidence, "barBoundaryDistance"));
    let before = finite_or_null(field(evidence, "levelBeforeDb"));
    let after = finite_or_null(field(evidence, "levelAfterDb"));
    let spectral_change = finite_or_null(field(evidence, "spectralChange"));
    let silence_after_ms = finite_or_null(field(evidence, "silenceAfterMs"));
    let silence_after_db = finite_or_null(field(evidence, "silenceAfterDb"));
    let vocal_state = normalized_vocal_state(field(evidence, "vocalState"));
    let families = evidence_families(field(evidence, "sources"));
    let support_count = families.iter().filter(|&&f| f != "lyric").count();
    let has_audio = families
        .iter()
        .any(|&f| f == "audio-envelope" || f == "spectral-change" || f == "stem");
    let has_bar = families.contains(&"beat-grid");

    if !has_audio || audio_distance.is_none_or(|d| d > 0.1) {
        push_unique_capped(&mut reasons, "audio-boundary-missing");
    }
    if !has_bar || bar_distance.is_none_or(|d| d > 0.1) {
        push_unique_capped(&mut reasons, "bar-boundary-missing");
    }
    if support_count < 2 {
        push_unique_capped(&mut reasons, "evidence-consensus-missing");
    }
    if confidence.is_none_or(|c| c < 0.72) {
        push_unique_capped(&mut reasons, "boundary-confidence-low");
    }
    if vocal_state == "active" {
        push_unique_capped(&mut reasons, "vocal-active");
    }
    if vocal_state == "unknown" && field(context, "timedVocalSection") == &Value::Bool(true) {
        let measured_silence = silence_after_ms.is_some_and(|ms| ms >= 120.0)
            && silence_after_db.is_some_and(|db| db <= -45.0);
        if !measured_silence {
            push_unique_capped(&mut reasons, "vocal-state-unknown");
        }
    }

    let level_drop = match (before, after) {
        (Some(b), Some(a)) => Some(b - a),
        _ => None,
    };
    let strong_section_change =
        spectral_change.is_some_and(|s| s >= 0.65) && families.contains(&"section");
    if level_drop.is_none_or(|drop| drop < 3.0 && !strong_section_change) {
        push_unique_capped(&mut reasons, "post-boundary-energy-continues");
    }

    let conf_out = match confidence {
        None => 0.0,
        Some(c) => round_eps(c.clamp(0.0, 1.0), 3),
    };
    make_obj(vec![
        ("eligible", Value::Bool(reasons.is_empty())),
        ("confidence", js::number(conf_out)),
        (
            "reasons",
            Value::Array(reasons.into_iter().map(Value::String).collect()),
        ),
    ])
}

pub fn choose_end_crossfade_duration(options: &Value) -> Value {
    let from_available = finite_or_null(field(options, "fromAvailable"))
        .unwrap_or(0.0)
        .max(0.0);
    let to_duration = finite_or_null(field(options, "toDuration"))
        .unwrap_or(0.0)
        .max(0.0);
    let from_vocal_state = normalized_vocal_state(field(options, "fromVocalState"));
    let to_vocal_state = normalized_vocal_state(field(options, "toVocalState"));
    let foreground_safe = from_vocal_state == "inactive" && to_vocal_state == "inactive";
    let requested = finite_or_null(field(options, "requestedDuration"));
    let target = if foreground_safe {
        requested.unwrap_or(2.0).clamp(0.8, 3.0)
    } else {
        requested.unwrap_or(0.8).clamp(0.8, 1.6)
    };
    js::number(round_eps(target.min(from_available).min(to_duration), 3))
}
