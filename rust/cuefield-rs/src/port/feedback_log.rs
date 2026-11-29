use crate::js;
use crate::port::helpers::{
    field, format_iso_utc, is_plain_object, js_is_truthy, js_to_number, make_obj, round_digits,
    str_or_empty, utf16_prefix,
};
use crate::port::pinned;
use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::LazyLock;

static RE_VERSION_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").expect("valid version id regex"));

fn round_num(value: &Value, digits: f64) -> Value {
    if value.is_null() || js::is_undefined(value) || value.as_str() == Some("") {
        return Value::Null;
    }
    let n = js_to_number(value);
    if !n.is_finite() {
        return Value::Null;
    }
    js::number(round_digits(n, digits))
}

pub fn compact_string_str(value: &Value, max_length: usize) -> String {
    let text = str_or_empty(value).trim().to_string();
    utf16_prefix(&text, max_length)
}

pub fn compact_string(value: &Value, max_length: Option<f64>) -> Value {
    let text = str_or_empty(value).trim().to_string();
    let max_len = max_length.unwrap_or(160.0);
    if max_len.is_nan() {
        return Value::String(text);
    }
    let units = crate::port::utf16::units(&text);
    if (units.len() as f64) > max_len {
        let end = if max_len >= 0.0 {
            max_len.trunc() as usize
        } else {
            let neg_end = (units.len() as f64) + max_len.trunc();
            if neg_end <= 0.0 { 0 } else { neg_end as usize }
        };
        Value::String(crate::port::utf16::slice(&units, 0, end.min(units.len())))
    } else {
        Value::String(text)
    }
}

pub fn compact_version(version: &Value) -> Value {
    let source = if is_plain_object(version) {
        version
    } else {
        &Value::Null
    };
    let non_empty = |k: &str, max_len: usize, fallback: &str| -> Value {
        let s = compact_string_str(field(source, k), max_len);
        Value::String(if s.is_empty() {
            fallback.to_string()
        } else {
            s
        })
    };
    make_obj(vec![
        ("buildSha", non_empty("buildSha", 40, "dev")),
        (
            "plannerVersion",
            non_empty("plannerVersion", 48, "legacy-planner"),
        ),
        (
            "runtimeVersion",
            non_empty("runtimeVersion", 48, "legacy-runtime"),
        ),
        (
            "capabilityLevel",
            non_empty("capabilityLevel", 40, "whole-track-baseline"),
        ),
        (
            "stemAnalyzer",
            Value::String(compact_string_str(field(source, "stemAnalyzer"), 40)),
        ),
        (
            "stemModelVersion",
            Value::String(compact_string_str(field(source, "stemModelVersion"), 64)),
        ),
        ("auditionCohort", non_empty("auditionCohort", 48, "live")),
        ("variantId", non_empty("variantId", 48, "current")),
    ])
}

fn compact_list(value: &Value, max_items: usize) -> Value {
    let Some(arr) = value.as_array() else {
        return Value::Array(Vec::new());
    };
    Value::Array(
        arr.iter()
            .take(max_items)
            .map(|item| compact_string_str(item, 80))
            .filter(|s| !s.is_empty())
            .map(Value::String)
            .collect(),
    )
}

fn present_value(value: &Value) -> bool {
    if value.is_null() || js::is_undefined(value) || value.as_str() == Some("") {
        return false;
    }
    if let Some(arr) = value.as_array() {
        return !arr.is_empty();
    }
    if value.is_number() || js::as_number(value).is_some() {
        return js_to_number(value).is_finite();
    }
    true
}

fn first_present<'a>(values: &[&'a Value]) -> &'a Value {
    static UNDEF: LazyLock<Value> = LazyLock::new(js::undefined);
    for &v in values {
        if present_value(v) {
            return v;
        }
    }
    &UNDEF
}

fn normalize_hook_count(value: &Value) -> Value {
    if value.is_null() || js::is_undefined(value) {
        return Value::Null;
    }
    let n = js_to_number(value);
    if n.is_finite() {
        js::number(js::math_round(n).max(0.0))
    } else {
        Value::Null
    }
}

fn normalize_sustained_energy(value: &Value) -> Value {
    if value.is_boolean() {
        value.clone()
    } else if value.is_number() || js::as_number(value).is_some() {
        round_num(value, 3.0)
    } else {
        Value::Null
    }
}

fn compact_unique_reasons(value: &Value, cap: usize) -> Value {
    let Some(arr) = value.as_array() else {
        return Value::Array(Vec::new());
    };
    let mut seen = IndexSet::new();
    for item in arr {
        let s = compact_string_str(item, 96);
        if !s.is_empty() {
            seen.insert(s);
            if seen.len() >= cap {
                break;
            }
        }
    }
    Value::Array(seen.into_iter().map(Value::String).collect())
}

fn compact_terminal_rescue_class(value: &Value) -> String {
    let norm = compact_string_str(value, 1).to_ascii_uppercase();
    if matches!(norm.as_str(), "A" | "B" | "C") {
        norm
    } else {
        String::new()
    }
}

fn compact_preferred_exit_range(value: &Value) -> Value {
    let Some(arr) = value.as_array() else {
        return Value::Array(Vec::new());
    };
    if arr.len() != 2 {
        return Value::Array(Vec::new());
    }
    let n0 = js_to_number(&arr[0]);
    let n1 = js_to_number(&arr[1]);
    if !n0.is_finite() || !n1.is_finite() {
        return Value::Array(Vec::new());
    }
    let b0 = round_digits(n0.clamp(0.0, 1.0), 3.0);
    let b1 = round_digits(n1.clamp(0.0, 1.0), 3.0);
    Value::Array(vec![js::number(b0.min(b1)), js::number(b0.max(b1))])
}

fn compact_fake_out_ms(value: &Value) -> Value {
    if value.is_null() || js::is_undefined(value) || value.as_str() == Some("") {
        return Value::Null;
    }
    let n = js_to_number(value);
    if n.is_finite() {
        js::number(js::math_round(n.clamp(0.0, 200.0)))
    } else {
        Value::Null
    }
}

fn compact_window(window: &Value) -> Value {
    let he = field(window, "hookEvidence");
    let rej_raw = {
        let r = field(window, "rejectionReasons");
        if !r.is_null() && !js::is_undefined(r) {
            r
        } else {
            field(window, "windowRejectionReasons")
        }
    };
    make_obj(vec![
        (
            "firstHookStart",
            round_num(field(window, "firstHookStart"), 3.0),
        ),
        (
            "firstHookEnd",
            round_num(field(window, "firstHookEnd"), 3.0),
        ),
        (
            "hookConfidence",
            round_num(field(window, "hookConfidence"), 3.0),
        ),
        (
            "hookEvidence",
            make_obj(vec![
                (
                    "repeatedLineCount",
                    normalize_hook_count(field(he, "repeatedLineCount")),
                ),
                (
                    "repeatedBlockCount",
                    normalize_hook_count(field(he, "repeatedBlockCount")),
                ),
                ("energyLift", round_num(field(he, "energyLift"), 3.0)),
                (
                    "sustainedEnergy",
                    normalize_sustained_energy(field(he, "sustainedEnergy")),
                ),
            ]),
        ),
        ("exitRatio", round_num(field(window, "exitRatio"), 3.0)),
        (
            "effectiveSourceEnd",
            round_num(field(window, "effectiveSourceEnd"), 3.0),
        ),
        ("mixStart", round_num(field(window, "mixStart"), 3.0)),
        ("handoffAt", round_num(field(window, "handoffAt"), 3.0)),
        ("landingAt", round_num(field(window, "landingAt"), 3.0)),
        (
            "audibleOverlap",
            round_num(field(window, "audibleOverlap"), 3.0),
        ),
        (
            "preRollDuration",
            round_num(field(window, "preRollDuration"), 3.0),
        ),
        (
            "energyContinuity",
            round_num(field(window, "energyContinuity"), 3.0),
        ),
        (
            "grooveContinuity",
            round_num(field(window, "grooveContinuity"), 3.0),
        ),
        (
            "tempoCompatibility",
            round_num(field(window, "tempoCompatibility"), 3.0),
        ),
        ("rejectionReasons", compact_unique_reasons(rej_raw, 8)),
    ])
}

fn normalize_rating(value: &Value) -> Result<i64, String> {
    let r = js_to_number(value);
    if r == 1.0 {
        Ok(1)
    } else if r == 2.0 {
        Ok(2)
    } else if r == 3.0 {
        Ok(3)
    } else {
        Err("RATING_MUST_BE_1_2_OR_3".to_string())
    }
}

pub fn compact_pair(pair: &Value) -> Value {
    make_obj(vec![
        (
            "fromKey",
            Value::String(compact_string_str(field(pair, "fromKey"), 120)),
        ),
        (
            "toKey",
            Value::String(compact_string_str(field(pair, "toKey"), 120)),
        ),
        (
            "fromTitle",
            Value::String(compact_string_str(field(pair, "fromTitle"), 160)),
        ),
        (
            "fromArtist",
            Value::String(compact_string_str(field(pair, "fromArtist"), 160)),
        ),
        (
            "toTitle",
            Value::String(compact_string_str(field(pair, "toTitle"), 160)),
        ),
        (
            "toArtist",
            Value::String(compact_string_str(field(pair, "toArtist"), 160)),
        ),
    ])
}

fn bounded_rounded_number(value: &Value, min: f64, max: f64, fallback: Option<f64>) -> Option<f64> {
    let r = round_num(value, 3.0);
    let n = r.as_f64().or_else(|| js::as_number(&r))?;
    Some(n.clamp(min, max)).or(fallback)
}

fn bounded_or(value: &Value, min: f64, max: f64, fallback: f64) -> f64 {
    bounded_rounded_number(value, min, max, Some(fallback)).unwrap_or(fallback)
}

fn validated_rounded_number(value: &Value, min: f64, max: f64) -> Value {
    if value.is_null() || js::is_undefined(value) || value.as_str() == Some("") {
        return Value::Null;
    }
    let n = js_to_number(value);
    if !n.is_finite() || n < min || n > max {
        return Value::Null;
    }
    round_num(value, 3.0)
}

fn sanitize_shadow_side(value: &Value) -> Value {
    let source = if is_plain_object(value) {
        value
    } else {
        &Value::Null
    };
    let phrase = if is_plain_object(field(source, "phrase")) {
        field(source, "phrase")
    } else {
        &Value::Null
    };
    let tempo = if is_plain_object(field(source, "tempo")) {
        field(source, "tempo")
    } else {
        &Value::Null
    };
    let downbeat = if is_plain_object(field(source, "downbeat")) {
        field(source, "downbeat")
    } else {
        &Value::Null
    };
    let loudness = if is_plain_object(field(source, "loudness")) {
        field(source, "loudness")
    } else {
        &Value::Null
    };

    let sb_num = js_to_number(field(phrase, "selectedBars"));
    let selected_bars = if [4.0, 8.0, 16.0, 32.0].contains(&sb_num) {
        sb_num as u64
    } else {
        8
    };
    let short_term_lufs = validated_rounded_number(field(loudness, "shortTermLufs"), -80.0, 6.0);
    let true_peak_dbtp = validated_rounded_number(field(loudness, "truePeakDbtp"), -80.0, 6.0);
    let loudness_available = field(loudness, "available") == &Value::Bool(true)
        && !short_term_lufs.is_null()
        && !true_peak_dbtp.is_null();

    make_obj(vec![
        (
            "phrase",
            make_obj(vec![
                ("selectedBars", Value::from(selected_bars)),
                (
                    "offsetBars",
                    js::number(js::math_round(bounded_or(
                        field(phrase, "offsetBars"),
                        0.0,
                        31.0,
                        0.0,
                    ))),
                ),
                (
                    "confidence",
                    js::number(bounded_or(field(phrase, "confidence"), 0.0, 1.0, 0.0)),
                ),
                (
                    "candidateCount",
                    js::number(js::math_round(bounded_or(
                        field(phrase, "candidateCount"),
                        0.0,
                        128.0,
                        0.0,
                    ))),
                ),
                (
                    "stable",
                    Value::Bool(field(phrase, "stable") == &Value::Bool(true)),
                ),
            ]),
        ),
        (
            "tempo",
            make_obj(vec![
                (
                    "medianStep",
                    validated_rounded_number(field(tempo, "medianStep"), 0.1, 4.0),
                ),
                (
                    "localBpm",
                    validated_rounded_number(field(tempo, "localBpm"), 20.0, 400.0),
                ),
                (
                    "driftRatio",
                    validated_rounded_number(field(tempo, "driftRatio"), 0.0, 1.0),
                ),
                (
                    "confidence",
                    js::number(bounded_or(field(tempo, "confidence"), 0.0, 1.0, 0.0)),
                ),
                (
                    "stable",
                    Value::Bool(field(tempo, "stable") == &Value::Bool(true)),
                ),
            ]),
        ),
        (
            "downbeat",
            make_obj(vec![
                (
                    "confidence",
                    js::number(bounded_or(field(downbeat, "confidence"), 0.0, 1.0, 0.0)),
                ),
                (
                    "phaseErrorMs",
                    validated_rounded_number(field(downbeat, "phaseErrorMs"), 0.0, 5000.0),
                ),
                (
                    "stable",
                    Value::Bool(field(downbeat, "stable") == &Value::Bool(true)),
                ),
            ]),
        ),
        (
            "loudness",
            make_obj(vec![
                ("available", Value::Bool(loudness_available)),
                (
                    "shortTermLufs",
                    if loudness_available {
                        short_term_lufs
                    } else {
                        Value::Null
                    },
                ),
                (
                    "truePeakDbtp",
                    if loudness_available {
                        true_peak_dbtp
                    } else {
                        Value::Null
                    },
                ),
                (
                    "reason",
                    Value::String(compact_string_str(field(loudness, "reason"), 40)),
                ),
            ]),
        ),
    ])
}

pub fn sanitize_shadow_diagnostics(value: &Value) -> Value {
    if !is_plain_object(value)
        || field(value, "schema").as_str() != Some("cuefield-shadow-v1")
        || !is_plain_object(field(value, "from"))
        || !is_plain_object(field(value, "to"))
    {
        return Value::Null;
    }
    make_obj(vec![
        ("schema", Value::String("cuefield-shadow-v1".to_string())),
        ("from", sanitize_shadow_side(field(value, "from"))),
        ("to", sanitize_shadow_side(field(value, "to"))),
    ])
}

fn compact_diagnostics(diagnostics: &Value) -> Value {
    let source = if is_plain_object(diagnostics) {
        diagnostics
    } else {
        &Value::Null
    };
    let mut pairs = vec![
        (
            "outroCompleteness",
            round_num(field(source, "outroCompleteness"), 3.0),
        ),
        (
            "bIntroAggression",
            round_num(field(source, "bIntroAggression"), 3.0),
        ),
        (
            "styleTextureDistance",
            round_num(field(source, "styleTextureDistance"), 3.0),
        ),
    ];
    let shadow = sanitize_shadow_diagnostics(field(source, "shadow"));
    if !shadow.is_null() {
        pairs.push(("shadow", shadow));
    }
    make_obj(pairs)
}

fn compact_bridge(transition: &Value) -> Value {
    let bars_n = js_to_number(field(transition, "bridgeBars"));
    let bars = if [4.0, 8.0, 16.0].contains(&bars_n) {
        js::number(bars_n)
    } else {
        Value::Null
    };
    make_obj(vec![
        (
            "selected",
            Value::Bool(field(transition, "bridgeSelected") == &Value::Bool(true)),
        ),
        (
            "template",
            Value::String(compact_string_str(field(transition, "bridgeTemplate"), 32)),
        ),
        ("bars", bars),
        (
            "climaxType",
            Value::String(compact_string_str(
                field(transition, "bridgeClimaxType"),
                16,
            )),
        ),
        (
            "climaxTime",
            round_num(field(transition, "bridgeClimaxTime"), 3.0),
        ),
        (
            "climaxConfidence",
            round_num(field(transition, "bridgeClimaxConfidence"), 3.0),
        ),
        (
            "lyricLinkScore",
            round_num(field(transition, "lyricLinkScore"), 3.0),
        ),
        (
            "lyricLinkReasons",
            compact_list(field(transition, "lyricLinkReasons"), 4),
        ),
    ])
}

fn compact_musical(transition: &Value) -> Value {
    make_obj(vec![
        (
            "evidence",
            Value::Bool(field(transition, "musicalEvidence") == &Value::Bool(true)),
        ),
        (
            "compatibility",
            round_num(field(transition, "musicalCompatibility"), 3.0),
        ),
        (
            "harmonicSimilarity",
            round_num(field(transition, "harmonicSimilarity"), 3.0),
        ),
        (
            "keyCompatibility",
            round_num(field(transition, "keyCompatibility"), 3.0),
        ),
        (
            "melodySimilarity",
            round_num(field(transition, "melodySimilarity"), 3.0),
        ),
        ("risks", compact_list(field(transition, "musicalRisks"), 3)),
    ])
}

pub fn compact_local_musical(transition: &Value) -> Value {
    let local = field(transition, "localMusical");
    let val = |flat: &str, nested: &[&str]| -> Value {
        let mut refs: Vec<&Value> = nested.iter().map(|k| field(local, k)).collect();
        refs.push(field(transition, flat));
        round_num(first_present(&refs), 3.0)
    };
    let evidence = first_present(&[
        field(local, "evidence"),
        field(transition, "localMusicalEvidence"),
    ]);
    let risks = first_present(&[
        field(local, "risks"),
        field(transition, "localMusicalRisks"),
    ]);
    make_obj(vec![
        ("evidence", Value::Bool(evidence == &Value::Bool(true))),
        (
            "compatibility",
            val("localMusicalCompatibility", &["compatibility"]),
        ),
        (
            "harmonicSimilarity",
            val("localHarmonicSimilarity", &["harmonicSimilarity"]),
        ),
        (
            "keyCompatibility",
            val("localKeyCompatibility", &["keyCompatibility"]),
        ),
        (
            "melodySimilarity",
            val("localMelodySimilarity", &["melodySimilarity"]),
        ),
        ("confidence", val("localMusicalConfidence", &["confidence"])),
        ("aWindowStart", val("localAWindowStart", &["aWindowStart"])),
        ("bWindowStart", val("localBWindowStart", &["bWindowStart"])),
        (
            "aDistance",
            val("localAWindowDistance", &["aDistance", "aWindowDistance"]),
        ),
        (
            "bDistance",
            val("localBWindowDistance", &["bDistance", "bWindowDistance"]),
        ),
        ("risks", compact_list(risks, 3)),
    ])
}

fn compact_structure(transition: &Value) -> Value {
    let src_v = if js_is_truthy(field(transition, "structureSource")) {
        field(transition, "structureSource")
    } else {
        field(transition, "source")
    };
    let conf_v = {
        let sc = field(transition, "structureConfidence");
        if sc.is_null() || js::is_undefined(sc) {
            field(transition, "confidence")
        } else {
            sc
        }
    };
    let clamp_count = |k: &str| -> Value {
        let n = js_to_number(field(transition, k));
        let v = if n.is_finite() && n != 0.0 { n } else { 0.0 };
        js::number(v.clamp(0.0, 12.0))
    };
    make_obj(vec![
        ("source", Value::String(compact_string_str(src_v, 24))),
        ("confidence", round_num(conf_v, 3.0)),
        (
            "protectedUntil",
            round_num(field(transition, "protectedUntil"), 3.0),
        ),
        (
            "exitType",
            Value::String(compact_string_str(field(transition, "exitType"), 32)),
        ),
        (
            "exitConfidence",
            round_num(field(transition, "exitConfidence"), 3.0),
        ),
        (
            "entryType",
            Value::String(compact_string_str(field(transition, "entryType"), 32)),
        ),
        (
            "entryConfidence",
            round_num(field(transition, "entryConfidence"), 3.0),
        ),
        ("exitCandidateCount", clamp_count("exitCandidateCount")),
        ("entryCandidateCount", clamp_count("entryCandidateCount")),
    ])
}

pub fn compact_transition(transition: &Value) -> Value {
    let structure = {
        let s = field(transition, "structure");
        if js_is_truthy(s) { s } else { transition }
    };
    let window = {
        let w = field(transition, "window");
        if js_is_truthy(w) { w } else { transition }
    };
    let set_mode = match field(transition, "setMode").as_str() {
        Some("sequential") => "sequential",
        Some("smart") => "smart",
        _ => "",
    };
    make_obj(vec![
        (
            "recipe",
            Value::String(compact_string_str(field(transition, "recipe"), 80)),
        ),
        (
            "transitionRecipe",
            Value::String(compact_string_str(
                field(transition, "transitionRecipe"),
                80,
            )),
        ),
        (
            "executionMode",
            Value::String(compact_string_str(field(transition, "executionMode"), 80)),
        ),
        (
            "tier",
            Value::String(compact_string_str(field(transition, "tier"), 60)),
        ),
        ("score", round_num(field(transition, "score"), 3.0)),
        ("evalScore", round_num(field(transition, "evalScore"), 3.0)),
        ("exitTime", round_num(field(transition, "exitTime"), 3.0)),
        ("entryTime", round_num(field(transition, "entryTime"), 3.0)),
        (
            "overlapClass",
            Value::String(compact_string_str(field(transition, "overlapClass"), 24)),
        ),
        (
            "overlapDuration",
            round_num(field(transition, "overlapDuration"), 3.0),
        ),
        (
            "entrySource",
            Value::String(compact_string_str(field(transition, "entrySource"), 24)),
        ),
        (
            "entryConfidence",
            round_num(field(transition, "entryConfidence"), 3.0),
        ),
        ("bpmA", round_num(field(transition, "bpmA"), 3.0)),
        ("bpmB", round_num(field(transition, "bpmB"), 3.0)),
        (
            "relativeTempoDelta",
            round_num(field(transition, "relativeTempoDelta"), 3.0),
        ),
        (
            "beatGridTrusted",
            Value::Bool(field(transition, "beatGridTrusted") == &Value::Bool(true)),
        ),
        (
            "impactEligible",
            Value::Bool(field(transition, "impactEligible") == &Value::Bool(true)),
        ),
        (
            "teaserUsed",
            Value::Bool(field(transition, "teaserUsed") == &Value::Bool(true)),
        ),
        (
            "fakeOutMs",
            compact_fake_out_ms(field(transition, "fakeOutMs")),
        ),
        (
            "impactFallbackRecipe",
            Value::String(compact_string_str(
                field(transition, "impactFallbackRecipe"),
                80,
            )),
        ),
        (
            "runtimeDowngrade",
            Value::String(compact_string_str(
                field(transition, "runtimeDowngrade"),
                40,
            )),
        ),
        ("setMode", Value::String(set_mode.to_string())),
        (
            "minimumListenUntil",
            round_num(field(transition, "minimumListenUntil"), 3.0),
        ),
        ("musical", compact_musical(transition)),
        ("localMusical", compact_local_musical(transition)),
        ("bridge", compact_bridge(transition)),
        (
            "route",
            Value::String(compact_string_str(field(transition, "route"), 40)),
        ),
        (
            "compatibilityClass",
            Value::String(compact_string_str(
                field(transition, "compatibilityClass"),
                40,
            )),
        ),
        (
            "contrastDirection",
            Value::String(compact_string_str(
                field(transition, "contrastDirection"),
                40,
            )),
        ),
        (
            "preferredExitRange",
            compact_preferred_exit_range(field(transition, "preferredExitRange")),
        ),
        (
            "routeReasons",
            compact_unique_reasons(field(transition, "routeReasons"), 4),
        ),
        (
            "routeFallbackUsed",
            Value::Bool(field(transition, "routeFallbackUsed") == &Value::Bool(true)),
        ),
        (
            "terminalRescueClass",
            Value::String(compact_terminal_rescue_class(field(
                transition,
                "terminalRescueClass",
            ))),
        ),
        (
            "terminalRescueReason",
            Value::String(compact_string_str(
                field(transition, "terminalRescueReason"),
                40,
            )),
        ),
        (
            "diagnostics",
            compact_diagnostics(field(transition, "diagnostics")),
        ),
        ("structure", compact_structure(structure)),
        ("risks", compact_list(field(transition, "risks"), 8)),
        ("window", compact_window(window)),
    ])
}

pub fn feedback_cohort_str(record: &Value) -> String {
    let version = field(record, "version");
    if !js_is_truthy(record)
        || field(record, "schema").as_str() != Some("cuefield-feedback-v2")
        || !is_plain_object(version)
        || field(version, "buildSha")
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        || field(version, "auditionCohort")
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
    {
        return "legacy-unversioned".to_string();
    }
    let compacted = compact_version(version);
    let bs = compacted
        .get("buildSha")
        .and_then(Value::as_str)
        .unwrap_or("");
    let ac = compacted
        .get("auditionCohort")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !RE_VERSION_ID.is_match(bs) || !RE_VERSION_ID.is_match(ac) {
        return "legacy-unversioned".to_string();
    }
    format!("{ac}@{bs}")
}

pub fn feedback_cohort(record: &Value) -> Value {
    Value::String(feedback_cohort_str(record))
}

pub fn build_cuefield_feedback_record(input: &Value, now: Option<&Value>) -> Result<Value, String> {
    let created_at = match now {
        None => format_iso_utc(pinned::now_ms()),
        Some(v) if js::is_undefined(v) => format_iso_utc(pinned::now_ms()),
        Some(_) => return Err("TypeError: now.toISOString is not a function".to_string()),
    };
    let rating = normalize_rating(field(input, "rating"))?;
    Ok(make_obj(vec![
        ("schema", Value::String("cuefield-feedback-v2".to_string())),
        ("version", compact_version(field(input, "version"))),
        ("createdAt", Value::String(created_at)),
        ("rating", Value::from(rating)),
        (
            "note",
            Value::String(compact_string_str(field(input, "note"), 240)),
        ),
        ("pair", compact_pair(field(input, "pair"))),
        ("transition", compact_transition(field(input, "transition"))),
    ]))
}

pub fn append_cuefield_feedback(
    file_path: &Value,
    input: &Value,
    now: Option<&Value>,
) -> Result<Value, String> {
    let record = build_cuefield_feedback_record(input, now)?;
    let Some(path_str) = file_path.as_str() else {
        return Err("TypeError: The \"path\" argument must be of type string".to_string());
    };
    let path = Path::new(path_str);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create feedback directory: {e}"))?;
    }
    let line = format!(
        "{}\n",
        serde_json::to_string(&record).map_err(|e| e.to_string())?
    );
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("Failed to open feedback log: {e}"))?;
    file.write_all(line.as_bytes())
        .map_err(|e| format!("Failed to write feedback log: {e}"))?;
    Ok(record)
}

#[derive(Clone, Debug)]
struct Bucket {
    key: String,
    total: u64,
    passed: u64,
    failed: u64,
    pending: u64,
}

fn add_to_bucket(map: &mut IndexMap<String, Bucket>, key: &str, rating: i64) {
    let k_raw = compact_string_str(
        &Value::String(if key.is_empty() { "unknown" } else { key }.to_string()),
        120,
    );
    let bucket_key = if k_raw.is_empty() {
        "unknown".to_string()
    } else {
        k_raw
    };
    let entry = map.entry(bucket_key.clone()).or_insert(Bucket {
        key: bucket_key,
        total: 0,
        passed: 0,
        failed: 0,
        pending: 0,
    });
    entry.total += 1;
    if rating == 1 {
        entry.passed += 1;
    } else if rating == 2 {
        entry.failed += 1;
    } else if rating == 3 {
        entry.pending += 1;
    }
}

fn finalize_buckets(map: IndexMap<String, Bucket>) -> Vec<Value> {
    let mut items: Vec<(Bucket, f64)> = map
        .into_values()
        .map(|b| {
            let pr = if b.total > 0 {
                round_digits((b.passed as f64) / (b.total as f64), 3.0)
            } else {
                0.0
            };
            (b, pr)
        })
        .collect();
    items.sort_by(|a, b| {
        b.0.total
            .cmp(&a.0.total)
            .then_with(|| b.0.failed.cmp(&a.0.failed))
            .then_with(|| a.0.key.cmp(&b.0.key))
    });
    items
        .into_iter()
        .map(|(b, pr)| {
            make_obj(vec![
                ("key", Value::String(b.key)),
                ("total", Value::from(b.total)),
                ("passed", Value::from(b.passed)),
                ("failed", Value::from(b.failed)),
                ("pending", Value::from(b.pending)),
                ("passRate", js::number(pr)),
            ])
        })
        .collect()
}

pub fn read_cuefield_feedback_stats(file_path: &Value) -> Result<Value, String> {
    let raw = match file_path.as_str() {
        Some(p) if Path::new(p).is_file() => fs::read_to_string(p).unwrap_or_default(),
        _ => String::new(),
    };

    let mut by_cohort: IndexMap<String, Bucket> = IndexMap::new();
    let mut by_recipe: IndexMap<String, Bucket> = IndexMap::new();
    let mut by_tier: IndexMap<String, Bucket> = IndexMap::new();
    let mut by_overlap_class: IndexMap<String, Bucket> = IndexMap::new();
    let mut by_risk: IndexMap<String, Bucket> = IndexMap::new();
    let mut by_pair: IndexMap<String, Bucket> = IndexMap::new();
    let mut r1 = 0_u64;
    let mut r2 = 0_u64;
    let mut r3 = 0_u64;
    let mut failed_samples: Vec<(i64, String, Value)> = Vec::new();

    for line in raw.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let rating_f = js_to_number(field(&record, "rating"));
        let rating = if rating_f == 1.0 {
            1
        } else if rating_f == 2.0 {
            2
        } else if rating_f == 3.0 {
            3
        } else {
            continue;
        };
        let pair = field(&record, "pair");
        let transition = field(&record, "transition");
        let recipe = {
            let a = field(transition, "transitionRecipe");
            let b = field(transition, "recipe");
            let c = field(transition, "executionMode");
            if js_is_truthy(a) {
                str_or_empty(a)
            } else if js_is_truthy(b) {
                str_or_empty(b)
            } else if js_is_truthy(c) {
                str_or_empty(c)
            } else {
                "unknown".to_string()
            }
        };
        let tier = {
            let t = field(transition, "tier");
            if js_is_truthy(t) {
                str_or_empty(t)
            } else {
                "unknown".to_string()
            }
        };
        let from_part = if js_is_truthy(field(pair, "fromTitle")) {
            str_or_empty(field(pair, "fromTitle"))
        } else if js_is_truthy(field(pair, "fromKey")) {
            str_or_empty(field(pair, "fromKey"))
        } else {
            "A".to_string()
        };
        let to_part = if js_is_truthy(field(pair, "toTitle")) {
            str_or_empty(field(pair, "toTitle"))
        } else if js_is_truthy(field(pair, "toKey")) {
            str_or_empty(field(pair, "toKey"))
        } else {
            "B".to_string()
        };
        let pair_key = format!("{from_part} -> {to_part}");

        if rating == 1 {
            r1 += 1;
        } else if rating == 2 {
            r2 += 1;
        } else {
            r3 += 1;
        }
        add_to_bucket(&mut by_cohort, &feedback_cohort_str(&record), rating);
        add_to_bucket(&mut by_recipe, &recipe, rating);
        add_to_bucket(&mut by_tier, &tier, rating);
        let oc = field(transition, "overlapClass");
        let oc_str = if js_is_truthy(oc) {
            str_or_empty(oc)
        } else {
            "unknown".to_string()
        };
        add_to_bucket(&mut by_overlap_class, &oc_str, rating);
        add_to_bucket(&mut by_pair, &pair_key, rating);

        let risks_arr = field(transition, "risks")
            .as_array()
            .filter(|a| !a.is_empty());
        match risks_arr {
            Some(arr) => {
                for r in arr {
                    add_to_bucket(&mut by_risk, &str_or_empty(r), rating);
                }
            }
            None => add_to_bucket(&mut by_risk, "none", rating),
        }

        if rating != 1 {
            let created_at = compact_string_str(field(&record, "createdAt"), 40);
            let sample = make_obj(vec![
                ("createdAt", Value::String(created_at.clone())),
                ("rating", Value::from(rating)),
                (
                    "note",
                    Value::String(compact_string_str(field(&record, "note"), 180)),
                ),
                ("pair", compact_pair(pair)),
                ("transition", compact_transition(transition)),
            ]);
            failed_samples.push((rating, created_at, sample));
        }
    }

    let total = r1 + r2 + r3;
    let pass_rate = if total > 0 {
        round_digits((r1 as f64) / (total as f64), 3.0)
    } else {
        0.0
    };
    failed_samples.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));

    let mut rating_counts = IndexMap::new();
    rating_counts.insert("1".to_string(), Value::from(r1));
    rating_counts.insert("2".to_string(), Value::from(r2));
    rating_counts.insert("3".to_string(), Value::from(r3));

    Ok(make_obj(vec![
        ("total", Value::from(total)),
        ("allVersions", Value::Bool(true)),
        (
            "ratingCounts",
            serde_json::to_value(rating_counts).unwrap_or(Value::Null),
        ),
        ("passRate", js::number(pass_rate)),
        ("byCohort", Value::Array(finalize_buckets(by_cohort))),
        ("byRecipe", Value::Array(finalize_buckets(by_recipe))),
        ("byTier", Value::Array(finalize_buckets(by_tier))),
        (
            "byOverlapClass",
            Value::Array(finalize_buckets(by_overlap_class)),
        ),
        ("byRisk", Value::Array(finalize_buckets(by_risk))),
        (
            "byPair",
            Value::Array(finalize_buckets(by_pair).into_iter().take(20).collect()),
        ),
        (
            "failedSamples",
            Value::Array(
                failed_samples
                    .into_iter()
                    .take(20)
                    .map(|(_, _, s)| s)
                    .collect(),
            ),
        ),
    ]))
}
