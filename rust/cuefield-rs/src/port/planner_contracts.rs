use crate::port::helpers::{clamp, field, make_obj, round_eps, str_or_empty, to_number};
use serde_json::Value;

pub const LANDING_TOLERANCE_SEC: f64 = 0.05;

pub fn overlap_contract_tuple(recipe: &str) -> (f64, f64) {
    match recipe {
        "clean-boundary-handoff" => (0.0, 0.0),
        "end-of-track-crossfade" => (0.1, 3.0),
        "quick-safe-fade" => (1.2, 2.6),
        "safety-long-blend" => (3.0, 8.0),
        "filtered-pickup" => (2.5, 4.5),
        "bass-eq-handoff" => (2.5, 4.5),
        "intro-outro-long-blend" => (5.0, 9.0),
        "echo-out" => (1.5, 3.5),
        "spectral-emergence" => (5.0, 7.5),
        "harmonic-double-drop" => (1.0, 2.5),
        "tease-roll-double-drop" => (0.8, 1.6),
        "source-loop-roll" => (1.5, 3.5),
        "hook-teaser" => (2.0, 4.0),
        _ => (0.0, 0.0),
    }
}

pub fn fallback_listen_floor_num(duration_sec: f64) -> f64 {
    let duration = if duration_sec.is_finite() {
        duration_sec.max(0.0)
    } else {
        0.0
    };
    if duration <= 0.0 {
        return 0.0;
    }
    let val = (duration - 12.0)
        .min((duration * 0.35).clamp(24.0, 72.0))
        .max(0.0);
    round_eps(val, 3)
}

pub fn fallback_listen_floor(duration_sec: &Value) -> Value {
    let d = to_number(duration_sec, 0.0).max(0.0);
    crate::js::number(fallback_listen_floor_num(d))
}

pub fn resolve_listening_floor_num(structure_map: &Value, duration_sec: f64) -> f64 {
    let duration = if duration_sec.is_finite() {
        duration_sec.max(0.0)
    } else {
        0.0
    };
    let protected_until =
        crate::port::helpers::js_to_number(field(structure_map, "protectedUntil"));
    let conf_val = {
        let sc = field(structure_map, "structureConfidence");
        if !sc.is_null() && !crate::js::is_undefined(sc) {
            sc
        } else {
            field(structure_map, "confidence")
        }
    };
    let confidence = crate::port::helpers::js_to_number(conf_val);
    let source = str_or_empty(field(structure_map, "structureSource"));
    let trusted_source = source == "lyric+beat" || source == "beat-only";
    let trusted = trusted_source
        && confidence >= 0.6
        && protected_until.is_finite()
        && protected_until >= 0.0
        && protected_until <= duration;
    if trusted {
        round_eps(protected_until, 3)
    } else {
        fallback_listen_floor_num(duration)
    }
}

pub fn resolve_listening_floor(structure_map: &Value, duration_sec: &Value) -> Value {
    let d = to_number(duration_sec, 0.0).max(0.0);
    crate::js::number(resolve_listening_floor_num(structure_map, d))
}

pub fn overlap_contract_for(recipe: &Value) -> Value {
    let r = str_or_empty(recipe);
    let (min, max) = overlap_contract_tuple(&r);
    make_obj(vec![
        ("min", crate::js::number(min)),
        ("max", crate::js::number(max)),
    ])
}

pub fn score_overlap_contract_num(overlap_sec: f64, min: f64, max: f64) -> f64 {
    if !overlap_sec.is_finite() || !min.is_finite() || !max.is_finite() || min < 0.0 || max < min {
        return 0.0;
    }
    if overlap_sec >= min && overlap_sec <= max {
        return 1.0;
    }
    let distance = if overlap_sec < min {
        min - overlap_sec
    } else {
        overlap_sec - max
    };
    let scale = (max - min).max(0.5);
    round_eps(clamp(1.0 - distance / scale, 0.0, 1.0), 3)
}

pub fn score_overlap_contract(overlap_sec: &Value, contract: &Value) -> Value {
    let overlap = crate::port::helpers::js_to_number(overlap_sec);
    let min_v = if crate::port::helpers::js_is_truthy(contract) {
        field(contract, "min")
    } else {
        contract
    };
    let max_v = if crate::port::helpers::js_is_truthy(contract) {
        field(contract, "max")
    } else {
        contract
    };
    let min = crate::port::helpers::js_to_number(min_v);
    let max = crate::port::helpers::js_to_number(max_v);
    crate::js::number(score_overlap_contract_num(overlap, min, max))
}
