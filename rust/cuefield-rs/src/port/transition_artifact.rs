use crate::js;
use crate::port::feedback_log::compact_version;
use crate::port::helpers::{
    field, finite_or_null, is_plain_object, make_obj, str_or_empty, utf16_prefix,
};
use indexmap::IndexMap;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const ACTION_FIELDS: [&str; 29] = [
    "t",
    "deck",
    "op",
    "at",
    "volume",
    "value",
    "duration",
    "curve",
    "type",
    "bpm",
    "delayBeats",
    "feedback",
    "wet",
    "tailMs",
    "depth",
    "pulses",
    "beats",
    "attack",
    "hold",
    "release",
    "low",
    "mid",
    "high",
    "enabled",
    "startAt",
    "loopBeats",
    "slip",
    "optionalWhenLate",
    "maxLateMs",
];

const STRING_LIMIT: usize = 160;
const TIMELINE_LIMIT: usize = 128;
const FALLBACK_LIMIT: usize = 64;
const MAX_FALLBACK_DEPTH: usize = 2;

fn compact_str(value: &Value, max_length: usize) -> String {
    if let Some(s) = value.as_str() {
        return utf16_prefix(s, max_length);
    }
    if let Some(n) = value.as_f64()
        && n.is_finite()
    {
        return utf16_prefix(&js::number_to_string(n), max_length);
    }
    if let Some(b) = value.as_bool() {
        return utf16_prefix(if b { "true" } else { "false" }, max_length);
    }
    String::new()
}

fn compact_track_identity(value: &Value) -> Value {
    let source = if is_plain_object(value) {
        value
    } else {
        &Value::Null
    };
    let track_f = field(source, "track");
    let track = if is_plain_object(track_f) {
        track_f
    } else {
        source
    };
    let key_v = if !field(track, "key").is_null() && !js::is_undefined(field(track, "key")) {
        field(track, "key")
    } else if !field(track, "id").is_null() && !js::is_undefined(field(track, "id")) {
        field(track, "id")
    } else if !field(source, "key").is_null() && !js::is_undefined(field(source, "key")) {
        field(source, "key")
    } else {
        field(source, "id")
    };
    let dur = match finite_or_null(field(track, "duration")) {
        Some(n) => js::number(n),
        None => Value::Null,
    };
    make_obj(vec![
        ("key", Value::String(compact_str(key_v, 120))),
        (
            "title",
            Value::String(compact_str(field(track, "title"), STRING_LIMIT)),
        ),
        (
            "artist",
            Value::String(compact_str(field(track, "artist"), STRING_LIMIT)),
        ),
        ("duration", dur),
    ])
}

fn compact_policy(value: &Value) -> Value {
    let policy = if is_plain_object(value) {
        value
    } else {
        &Value::Null
    };
    let level_v = {
        let l = field(policy, "level");
        if crate::port::helpers::js_is_truthy(l) {
            l
        } else {
            field(policy, "compatibilityClass")
        }
    };
    let reasons: Vec<Value> = field(policy, "reasons")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|r| compact_str(r, 96))
        .filter(|s| !s.is_empty())
        .take(4)
        .map(Value::String)
        .collect();
    make_obj(vec![
        (
            "route",
            Value::String(compact_str(field(policy, "route"), 40)),
        ),
        ("level", Value::String(compact_str(level_v, 40))),
        ("reasons", Value::Array(reasons)),
    ])
}

fn opt_num(v: &Value) -> Value {
    match finite_or_null(v) {
        Some(n) => js::number(n),
        None => Value::Null,
    }
}

fn compact_clean_boundary(value: &Value) -> Value {
    let d = if is_plain_object(value) {
        value
    } else {
        &Value::Null
    };
    make_obj(vec![
        (
            "variant",
            Value::String(compact_str(field(d, "variant"), 32)),
        ),
        (
            "outgoingBoundaryType",
            Value::String(compact_str(field(d, "outgoingBoundaryType"), 32)),
        ),
        (
            "incomingBoundaryType",
            Value::String(compact_str(field(d, "incomingBoundaryType"), 32)),
        ),
        ("aDownbeatOffset", opt_num(field(d, "aDownbeatOffset"))),
        ("bDownbeatOffset", opt_num(field(d, "bDownbeatOffset"))),
        ("landingError", opt_num(field(d, "landingError"))),
        ("aOnlyTailDuration", opt_num(field(d, "aOnlyTailDuration"))),
        ("breathDuration", opt_num(field(d, "breathDuration"))),
        (
            "actualTwoDeckOverlap",
            opt_num(field(d, "actualTwoDeckOverlap")),
        ),
    ])
}

fn compact_cadence_fallback(value: &Value) -> Value {
    let d = if is_plain_object(value) {
        value
    } else {
        &Value::Null
    };
    let reasons: Vec<Value> = field(d, "reasons")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|r| compact_str(r, 96))
        .filter(|s| !s.is_empty())
        .take(4)
        .map(Value::String)
        .collect();
    make_obj(vec![
        ("mode", Value::String(compact_str(field(d, "mode"), 32))),
        ("confidence", opt_num(field(d, "confidence"))),
        ("reasons", Value::Array(reasons)),
        ("crossfadeDuration", opt_num(field(d, "crossfadeDuration"))),
        ("audibleEnd", opt_num(field(d, "audibleEnd"))),
        ("containerEnd", opt_num(field(d, "containerEnd"))),
        ("bSourceAt", opt_num(field(d, "bSourceAt"))),
        ("bPreRollDuration", opt_num(field(d, "bPreRollDuration"))),
    ])
}

fn compact_primitive(value: &Value) -> Option<Value> {
    if value.is_null() || value.is_boolean() {
        return Some(value.clone());
    }
    if let Some(n) = js::as_number(value) {
        return if n.is_finite() {
            Some(js::number(n))
        } else {
            None
        };
    }
    if let Some(s) = value.as_str() {
        return Some(Value::String(utf16_prefix(s, STRING_LIMIT)));
    }
    None
}

fn compact_action(value: &Value, depth: usize) -> Value {
    let action = if is_plain_object(value) {
        value
    } else {
        &Value::Null
    };
    let mut map = IndexMap::new();
    for key in ACTION_FIELDS {
        if key == "deck" {
            let dv = field(action, "deck").as_str();
            if dv == Some("A") || dv == Some("B") {
                map.insert(
                    "deck".to_string(),
                    Value::String(dv.unwrap_or("").to_string()),
                );
            }
            continue;
        }
        if let Some(c) = compact_primitive(field(action, key)) {
            map.insert(key.to_string(), c);
        }
    }
    if depth < MAX_FALLBACK_DEPTH
        && let Some(fb) = field(action, "fallbackTimeline").as_array()
    {
        let arr: Vec<Value> = fb
            .iter()
            .take(FALLBACK_LIMIT)
            .map(|a| compact_action(a, depth + 1))
            .collect();
        map.insert("fallbackTimeline".to_string(), Value::Array(arr));
    }
    serde_json::to_value(map).unwrap_or(Value::Null)
}

fn compact_timeline(value: &Value, limit: usize, depth: usize) -> Vec<Value> {
    let Some(arr) = value.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .take(limit)
        .map(|a| compact_action(a, depth))
        .collect()
}

fn first_finite(values: &[&Value]) -> Value {
    for v in values {
        if let Some(n) = finite_or_null(v) {
            return js::number(n);
        }
    }
    Value::Null
}

fn stable_json(value: &Value) -> Option<String> {
    if value.is_null() {
        return Some("null".to_string());
    }
    if js::is_undefined(value) {
        return None;
    }
    if let Some(n) = js::as_number(value) {
        if !n.is_finite() {
            return Some("null".to_string());
        }
        let norm = if n == 0.0 { 0.0 } else { n };
        return Some(js::number_to_string(norm));
    }
    if value.is_string() || value.is_boolean() {
        return serde_json::to_string(value).ok();
    }
    if let Some(arr) = value.as_array() {
        let items: Vec<String> = arr
            .iter()
            .map(|item| stable_json(item).unwrap_or_else(|| "null".to_string()))
            .collect();
        return Some(format!("[{}]", items.join(",")));
    }
    if let Some(obj) = value.as_object() {
        let mut sorted: BTreeMap<&str, String> = BTreeMap::new();
        for (k, v) in obj {
            if let Some(serialized) = stable_json(v) {
                sorted.insert(k.as_str(), serialized);
            }
        }
        let pairs: Vec<String> = sorted
            .into_iter()
            .map(|(k, v)| {
                let key_json = serde_json::to_string(k).unwrap_or_else(|_| "\"\"".to_string());
                format!("{key_json}:{v}")
            })
            .collect();
        return Some(format!("{{{}}}", pairs.join(",")));
    }
    None
}

pub fn compute_transition_artifact_id_str(artifact: &Value) -> String {
    let mut payload = IndexMap::new();
    if is_plain_object(artifact)
        && let Some(obj) = artifact.as_object()
    {
        for (k, v) in obj {
            if k != "artifactId" {
                payload.insert(k.clone(), v.clone());
            }
        }
    }
    let payload_val = serde_json::to_value(payload).unwrap_or(Value::Null);
    let canonical = stable_json(&payload_val).unwrap_or_else(|| "{}".to_string());
    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn compute_transition_artifact_id(artifact: &Value) -> Value {
    Value::String(compute_transition_artifact_id_str(artifact))
}

fn constant_time_eq_hex(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.as_bytes().iter().zip(b.as_bytes().iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn verify_transition_artifact(artifact: &Value) -> Result<Value, String> {
    if !is_plain_object(artifact) {
        return Err("TRANSITION_ARTIFACT_INTEGRITY_FAILED".to_string());
    }
    let actual = str_or_empty(field(artifact, "artifactId"));
    if actual.len() != 64
        || !actual
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("TRANSITION_ARTIFACT_INTEGRITY_FAILED".to_string());
    }
    let expected = compute_transition_artifact_id_str(artifact);
    if !constant_time_eq_hex(&actual, &expected) {
        return Err("TRANSITION_ARTIFACT_INTEGRITY_FAILED".to_string());
    }
    Ok(Value::Bool(true))
}

pub fn build_transition_artifact(arg0: &Value) -> Value {
    let selected = if is_plain_object(field(arg0, "chosen")) {
        field(arg0, "chosen")
    } else {
        &Value::Null
    };
    let recipe_v = if crate::port::helpers::js_is_truthy(field(selected, "transitionRecipe")) {
        field(selected, "transitionRecipe")
    } else {
        field(selected, "recipe")
    };
    let mut pairs = vec![
        (
            "schema",
            Value::String("cuefield-transition-artifact-v1".to_string()),
        ),
        ("from", compact_track_identity(field(arg0, "from"))),
        ("to", compact_track_identity(field(arg0, "to"))),
        ("recipe", Value::String(compact_str(recipe_v, 80))),
        ("policy", compact_policy(field(selected, "policy"))),
        ("protectedUntil", opt_num(field(selected, "protectedUntil"))),
        ("mixStart", opt_num(field(selected, "mixStart"))),
        ("handoffAt", opt_num(field(selected, "handoffAt"))),
        (
            "entryTime",
            first_finite(&[
                field(selected, "entryTime"),
                field(field(selected, "entry"), "time"),
            ]),
        ),
        (
            "timeline",
            Value::Array(compact_timeline(
                field(selected, "timeline"),
                TIMELINE_LIMIT,
                0,
            )),
        ),
        ("version", compact_version(field(arg0, "version"))),
    ];
    if crate::port::helpers::js_is_truthy(field(selected, "cleanBoundary")) {
        pairs.push((
            "cleanBoundary",
            compact_clean_boundary(field(selected, "cleanBoundary")),
        ));
    }
    if crate::port::helpers::js_is_truthy(field(selected, "cadenceFallback")) {
        pairs.push((
            "cadenceFallback",
            compact_cadence_fallback(field(selected, "cadenceFallback")),
        ));
    }
    let payload = make_obj(pairs.clone());
    let artifact_id = compute_transition_artifact_id_str(&payload);
    pairs.push(("artifactId", Value::String(artifact_id)));
    make_obj(pairs)
}
