use crate::js;
use crate::port::adapter_mineradio::normalize_mineradio_beat_map;
use crate::port::bridge_planner::{plan_bridge, trusted_climax};
use crate::port::cue_profile::build_cue_profile;
use crate::port::helpers::{
    field, finite_or_null, is_plain_object, is_present, js_is_truthy, js_to_number, make_obj,
    round_digits, str_or_empty, to_number, utf16_prefix,
};
use crate::port::lrc_anchors::parse_lrc;
use crate::port::lyric_link::score_lyric_link;
use crate::port::planner_contracts::resolve_listening_floor_num;
use crate::port::section_candidates::analyze_section_candidates;
use crate::port::structure_map::build_structure_map;
use crate::port::transition_artifact::build_transition_artifact;
use crate::port::transition_window_planner::choose_transition_window;
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;

fn merge_obj(base: Value, extra: Vec<(&str, Value)>) -> Value {
    let mut m = IndexMap::new();
    if let Some(obj) = base.as_object() {
        for (k, v) in obj {
            m.insert(k.clone(), v.clone());
        }
    }
    for (k, v) in extra {
        m.insert(k.to_string(), v);
    }
    serde_json::to_value(m).unwrap_or(Value::Null)
}

fn opt_num(v: &Value) -> Value {
    match finite_or_null(v) {
        Some(n) => js::number(n),
        None => Value::Null,
    }
}

fn compact_str_bridge(value: &Value, max_length: usize) -> String {
    let text = str_or_empty(value).trim().to_string();
    utf16_prefix(&text, max_length)
}

fn compact_count(value: usize) -> u64 {
    (value as u64).min(24)
}

fn normalize_recent_recipes(value: &Value) -> Vec<String> {
    let Some(arr) = value.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<String> = arr
        .iter()
        .filter_map(|r| r.as_str())
        .map(|s| utf16_prefix(s.trim(), 80))
        .filter(|s| !s.is_empty())
        .collect();
    if out.len() > 2 {
        out = out.split_off(out.len() - 2);
    }
    out
}

fn to_track(entry: &Value, fallback_key: &str) -> Value {
    let meta = field(entry, "meta");
    let id_v = field(entry, "key");
    let id = if js_is_truthy(id_v) {
        id_v.clone()
    } else {
        Value::String(fallback_key.to_string())
    };
    let title = if js_is_truthy(field(meta, "title")) {
        field(meta, "title").clone()
    } else if js_is_truthy(field(entry, "title")) {
        field(entry, "title").clone()
    } else {
        Value::String(fallback_key.to_string())
    };
    let artist = if js_is_truthy(field(meta, "artist")) {
        field(meta, "artist").clone()
    } else if js_is_truthy(field(entry, "artist")) {
        field(entry, "artist").clone()
    } else {
        Value::String(String::new())
    };
    let dur_v = field(field(entry, "map"), "duration");
    let duration = if js_is_truthy(dur_v) {
        dur_v.clone()
    } else {
        Value::from(0)
    };
    make_obj(vec![
        ("id", id),
        ("title", title),
        ("artist", artist),
        ("duration", duration),
    ])
}

fn parse_maybe_lrc(value: &Value) -> Value {
    if js_is_truthy(value) {
        parse_lrc(&Value::String(str_or_empty(value)))
    } else {
        Value::Array(Vec::new())
    }
}

fn normalized_fixture(entry: &Value, key: &str) -> Value {
    let track = to_track(entry, key);
    let raw_map = field(entry, "map");
    let analysis = normalize_mineradio_beat_map(&track, raw_map, &Value::Null);
    let an = field(&analysis, "analysis");
    let map = merge_obj(
        raw_map.clone(),
        vec![
            (
                "duration",
                field(field(&analysis, "track"), "duration").clone(),
            ),
            ("gridStep", field(an, "gridStep").clone()),
            ("beats", field(an, "beats").clone()),
            ("gridBeats", field(an, "gridBeats").clone()),
        ],
    );
    make_obj(vec![("track", track), ("map", map)])
}

fn analyze_cache_entry(entry: &Value, key: &str, lrc_text: &Value) -> Value {
    let fixture = normalized_fixture(entry, key);
    let lrc_lines = parse_maybe_lrc(lrc_text);
    let analysis = analyze_section_candidates(&make_obj(vec![
        ("fixture", fixture.clone()),
        ("lrcLines", lrc_lines.clone()),
    ]));
    let base_profile = build_cue_profile(&make_obj(vec![
        ("track", field(&analysis, "track").clone()),
        ("map", field(&fixture, "map").clone()),
        ("candidates", field(&analysis, "candidates").clone()),
    ]));
    let structure_map = build_structure_map(&make_obj(vec![
        ("profile", base_profile),
        ("lrcLines", lrc_lines),
    ]));
    let mut cands = field(&analysis, "candidates")
        .as_array()
        .cloned()
        .unwrap_or_default();
    if let Some(ex) = field(&structure_map, "exitCandidates").as_array() {
        cands.extend(ex.iter().cloned());
    }
    if let Some(en) = field(&structure_map, "entryCandidates").as_array() {
        cands.extend(en.iter().cloned());
    }
    let cands_val = Value::Array(cands);
    let cue_profile = build_cue_profile(&make_obj(vec![
        ("track", field(&analysis, "track").clone()),
        ("map", field(&fixture, "map").clone()),
        ("candidates", cands_val.clone()),
    ]));
    let mp = field(field(&fixture, "map"), "musicalProfile");
    let mus_prof = if js_is_truthy(mp) {
        mp.clone()
    } else {
        Value::Null
    };
    merge_obj(
        analysis,
        vec![
            ("candidates", cands_val),
            ("structureMap", structure_map),
            ("musicalProfile", mus_prof),
            ("cueProfile", cue_profile),
        ],
    )
}

fn cached_edge_evidence(entry: &Value) -> Option<(f64, f64, f64, f64)> {
    let map = field(entry, "map");
    let source = field(map, "edgeEvidence");
    if !is_plain_object(source) {
        return None;
    }
    let duration = finite_or_null(field(map, "duration"))?;
    let audible_start = finite_or_null(field(source, "audibleStart"))?;
    let audible_end = finite_or_null(field(source, "audibleEnd"))?;
    let container_end = finite_or_null(field(source, "containerEnd"))?;
    let confidence = finite_or_null(field(source, "confidence"))?;
    if duration <= 0.0
        || audible_start < 0.0
        || audible_start > 5.05
        || audible_end < audible_start
        || container_end <= 0.0
        || audible_end > container_end + 0.05
        || (container_end - duration).abs() > 0.5
        || !(0.5..=1.0).contains(&confidence)
    {
        return None;
    }
    Some((
        audible_start,
        audible_end.min(container_end).min(duration),
        container_end.min(duration),
        confidence,
    ))
}

pub fn build_live_tail_evidence(from_entry: &Value, to_entry: &Value) -> Value {
    let Some(from) = cached_edge_evidence(from_entry) else {
        return Value::Null;
    };
    let Some(to) = cached_edge_evidence(to_entry) else {
        return Value::Null;
    };
    let conf = round_digits(from.3.min(to.3), 3.0);
    make_obj(vec![
        ("audibleEnd", js::number(from.1)),
        ("containerEnd", js::number(from.2)),
        ("toAudibleStart", js::number(to.0)),
        ("requestedDuration", js::number(1.6)),
        ("fromVocalState", Value::String("unknown".into())),
        ("toVocalState", Value::String("unknown".into())),
        ("confidence", js::number(conf)),
    ])
}

fn trusted_executable_window_plan(wp: &Value) -> bool {
    let chosen = field(wp, "chosen");
    let recipe = str_or_empty(field(field(chosen, "recipeCandidate"), "recipe"));
    let tier = str_or_empty(field(
        field(field(chosen, "sectionChoice"), "evaluation"),
        "tier",
    ));
    let trusted_tier = matches!(tier.as_str(), "magic" | "usable" | "usable_but_not_magic");
    let has_handoff = field(chosen, "timeline")
        .as_array()
        .is_some_and(|tl| tl.iter().any(|a| str_or_empty(field(a, "op")) == "handoff"));
    field(chosen, "technicalFailure") != &Value::Bool(true)
        && !recipe.is_empty()
        && recipe != "technical-failure"
        && recipe != "honest-start-fallback"
        && trusted_tier
        && has_handoff
}

fn valid_live_end_crossfade_window(wp: &Value) -> bool {
    let chosen = field(wp, "chosen");
    let tl = field(chosen, "timeline")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let plays: Vec<&Value> = tl
        .iter()
        .filter(|a| str_or_empty(field(a, "deck")) == "B" && str_or_empty(field(a, "op")) == "play")
        .collect();
    let dur = finite_or_null(field(field(chosen, "cadenceFallback"), "crossfadeDuration"));
    let mix_start = finite_or_null(field(chosen, "mixStart"));
    let handoff_at = finite_or_null(field(chosen, "handoffAt"));
    field(chosen, "technicalFailure") != &Value::Bool(true)
        && str_or_empty(field(field(chosen, "recipeCandidate"), "recipe"))
            == "end-of-track-crossfade"
        && plays.len() == 1
        && finite_or_null(field(plays[0], "at")) == Some(0.0)
        && dur.is_some_and(|d| d > 0.0)
        && matches!((mix_start, handoff_at), (Some(ms), Some(ha)) if ha > ms)
}

fn normalize_boundary_evidence(value: &Value) -> Value {
    let Some(arr) = value.as_array() else {
        return Value::Array(Vec::new());
    };
    let numeric_fields = [
        "time",
        "audioBoundaryDistance",
        "barBoundaryDistance",
        "levelBeforeDb",
        "levelAfterDb",
        "levelDropDb",
        "spectralChange",
        "sustainRatio",
        "silenceAfterMs",
        "silenceAfterDb",
        "confidence",
    ];
    let mut out = Vec::new();
    for item in arr.iter().filter(|i| is_plain_object(i)).take(16) {
        let mut pairs = Vec::new();
        for f in numeric_fields {
            if let Some(n) = finite_or_null(field(item, f)) {
                pairs.push((f, js::number(n)));
            }
        }
        let vs = str_or_empty(field(item, "vocalState"));
        let vs_norm = if matches!(vs.as_str(), "ended" | "active" | "unknown" | "inactive") {
            vs
        } else {
            "unknown".into()
        };
        pairs.push(("vocalState", Value::String(vs_norm)));
        let mut src_set = IndexSet::new();
        for s in field(item, "sources")
            .as_array()
            .map_or(&[][..], Vec::as_slice)
        {
            let norm = str_or_empty(s).trim().to_ascii_lowercase();
            if matches!(
                norm.as_str(),
                "audio-envelope" | "spectral-change" | "beat-grid" | "lyric" | "section" | "stem"
            ) {
                src_set.insert(norm);
                if src_set.len() >= 5 {
                    break;
                }
            }
        }
        pairs.push((
            "sources",
            Value::Array(src_set.into_iter().map(Value::String).collect()),
        ));
        out.push(make_obj(pairs));
    }
    Value::Array(out)
}

fn normalize_tail_evidence(value: &Value) -> Value {
    let source = if is_plain_object(value) {
        value
    } else {
        &Value::Null
    };
    let mut pairs = Vec::new();
    for f in [
        "audibleEnd",
        "containerEnd",
        "toAudibleStart",
        "requestedDuration",
        "confidence",
    ] {
        if let Some(n) = finite_or_null(field(source, f)) {
            pairs.push((f, js::number(n)));
        }
    }
    let norm_vs = |k: &str| {
        let s = str_or_empty(field(source, k));
        if matches!(s.as_str(), "ended" | "active" | "unknown" | "inactive") {
            s
        } else {
            "unknown".into()
        }
    };
    pairs.push(("fromVocalState", Value::String(norm_vs("fromVocalState"))));
    pairs.push(("toVocalState", Value::String(norm_vs("toVocalState"))));
    make_obj(pairs)
}

fn compact_cadence_fallback(value: &Value) -> Value {
    if !is_plain_object(value) {
        return Value::Null;
    }
    let reasons: Vec<Value> = field(value, "reasons")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|r| compact_str_bridge(r, 96))
        .filter(|s| !s.is_empty())
        .take(4)
        .map(Value::String)
        .collect();
    make_obj(vec![
        (
            "mode",
            Value::String(compact_str_bridge(field(value, "mode"), 32)),
        ),
        ("confidence", opt_num(field(value, "confidence"))),
        ("reasons", Value::Array(reasons)),
        (
            "crossfadeDuration",
            opt_num(field(value, "crossfadeDuration")),
        ),
        ("audibleEnd", opt_num(field(value, "audibleEnd"))),
        ("containerEnd", opt_num(field(value, "containerEnd"))),
        ("bSourceAt", opt_num(field(value, "bSourceAt"))),
        (
            "bPreRollDuration",
            opt_num(field(value, "bPreRollDuration")),
        ),
    ])
}

fn compact_transition_point(point: &Value) -> Value {
    if !js_is_truthy(point) {
        return Value::Null;
    }
    make_obj(vec![
        (
            "type",
            Value::String(compact_str_bridge(field(point, "type"), 32)),
        ),
        (
            "role",
            Value::String(compact_str_bridge(field(point, "role"), 16)),
        ),
        (
            "source",
            Value::String(compact_str_bridge(field(point, "source"), 24)),
        ),
        ("time", opt_num(field(point, "time"))),
        ("confidence", opt_num(field(point, "confidence"))),
        ("playFrom", opt_num(field(point, "playFrom"))),
        ("landingAt", opt_num(field(point, "landingAt"))),
        (
            "landingType",
            Value::String(compact_str_bridge(field(point, "landingType"), 32)),
        ),
    ])
}

fn compact_transition_cands(cands: &Value, limit: usize) -> Vec<Value> {
    cands
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .take(limit)
        .map(compact_transition_point)
        .filter(|v| !v.is_null())
        .collect()
}

fn compact_analysis_summary(analysis: &Value) -> Value {
    let track = field(analysis, "track");
    let sm = field(analysis, "structureMap");
    let exits = field(sm, "exitCandidates");
    let entries = field(sm, "entryCandidates");
    let exit_len = exits.as_array().map_or(0, Vec::len);
    let entry_len = entries.as_array().map_or(0, Vec::len);
    make_obj(vec![
        (
            "track",
            make_obj(vec![
                (
                    "id",
                    Value::String(compact_str_bridge(field(track, "id"), 120)),
                ),
                (
                    "title",
                    Value::String(compact_str_bridge(field(track, "title"), 160)),
                ),
                (
                    "artist",
                    Value::String(compact_str_bridge(field(track, "artist"), 160)),
                ),
                ("duration", opt_num(field(track, "duration"))),
            ]),
        ),
        (
            "structureMap",
            make_obj(vec![
                (
                    "structureSource",
                    Value::String(compact_str_bridge(field(sm, "structureSource"), 24)),
                ),
                (
                    "structureConfidence",
                    opt_num(field(sm, "structureConfidence")),
                ),
                ("protectedUntil", opt_num(field(sm, "protectedUntil"))),
                ("exitCandidateCount", Value::from(compact_count(exit_len))),
                ("entryCandidateCount", Value::from(compact_count(entry_len))),
                (
                    "exitCandidates",
                    Value::Array(compact_transition_cands(exits, 8)),
                ),
                (
                    "entryCandidates",
                    Value::Array(compact_transition_cands(entries, 6)),
                ),
            ]),
        ),
    ])
}

fn compact_clean_boundary_diag(selected: &Value, recipe_cand: &Value) -> Value {
    if !js_is_truthy(recipe_cand)
        || str_or_empty(field(recipe_cand, "recipe")) != "clean-boundary-handoff"
    {
        return Value::Null;
    }
    let anch = field(recipe_cand, "anchors");
    let win = field(recipe_cand, "window");
    let exit = field(selected, "exit");
    let entry = field(selected, "entry");
    let var_v = if js_is_truthy(field(recipe_cand, "variant")) {
        field(recipe_cand, "variant")
    } else {
        field(win, "variant")
    };
    let in_type = if js_is_truthy(field(entry, "landingType")) {
        field(entry, "landingType")
    } else {
        field(entry, "type")
    };
    make_obj(vec![
        ("variant", Value::String(compact_str_bridge(var_v, 32))),
        (
            "outgoingBoundaryType",
            Value::String(compact_str_bridge(field(exit, "type"), 32)),
        ),
        (
            "incomingBoundaryType",
            Value::String(compact_str_bridge(in_type, 32)),
        ),
        ("aDownbeatOffset", opt_num(field(anch, "aDownbeatOffset"))),
        ("bDownbeatOffset", opt_num(field(anch, "bDownbeatOffset"))),
        ("landingError", opt_num(field(win, "landingError"))),
        (
            "aOnlyTailDuration",
            opt_num(field(win, "aOnlyTailDuration")),
        ),
        ("breathDuration", opt_num(field(win, "breathDuration"))),
        (
            "actualTwoDeckOverlap",
            opt_num(field(win, "actualTwoDeckOverlap")),
        ),
    ])
}

fn compact_bridge_plan(plan: &Value) -> Value {
    if !js_is_truthy(plan) {
        return Value::Null;
    }
    let cl = field(plan, "climax");
    let climax = if js_is_truthy(cl) {
        make_obj(vec![
            ("time", opt_num(field(cl, "time"))),
            (
                "type",
                Value::String(compact_str_bridge(field(cl, "type"), 16)),
            ),
            ("confidence", opt_num(field(cl, "confidence"))),
        ])
    } else {
        Value::Null
    };
    let stages = field(plan, "stageDurations")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .take(3)
        .map(opt_num)
        .collect();
    let reasons = field(plan, "reasons")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .take(4)
        .map(|r| Value::String(compact_str_bridge(r, 40)))
        .collect();
    make_obj(vec![
        (
            "template",
            Value::String(compact_str_bridge(field(plan, "template"), 32)),
        ),
        ("bars", opt_num(field(plan, "bars"))),
        ("bpmFrom", opt_num(field(plan, "bpmFrom"))),
        ("bpmTo", opt_num(field(plan, "bpmTo"))),
        ("climax", climax),
        ("stageDurations", Value::Array(stages)),
        ("totalDuration", opt_num(field(plan, "totalDuration"))),
        ("predictedScore", opt_num(field(plan, "predictedScore"))),
        ("improvement", opt_num(field(plan, "improvement"))),
        ("lyricLinkScore", opt_num(field(plan, "lyricLinkScore"))),
        ("reasons", Value::Array(reasons)),
    ])
}

fn compact_shadow_side(profile: &Value) -> Value {
    let shadow = field(profile, "shadow");
    let phrase = field(shadow, "phrase");
    let tempo = field(shadow, "tempo");
    let downbeat = field(shadow, "downbeat");
    let loudness = field(shadow, "loudness");
    let sb_n = js_to_number(field(phrase, "selectedBars"));
    let selected_bars = if [4.0, 8.0, 16.0, 32.0].contains(&sb_n) {
        sb_n as u64
    } else {
        8
    };
    let bounded = |v: &Value, min: f64, max: f64| match finite_or_null(v) {
        Some(n) => n.clamp(min, max),
        None => 0.0,
    };
    make_obj(vec![
        (
            "phrase",
            make_obj(vec![
                ("selectedBars", Value::from(selected_bars)),
                (
                    "offsetBars",
                    js::number(js::math_round(bounded(
                        field(phrase, "offsetBars"),
                        0.0,
                        31.0,
                    ))),
                ),
                (
                    "confidence",
                    js::number(bounded(field(phrase, "confidence"), 0.0, 1.0)),
                ),
                (
                    "candidateCount",
                    js::number(js::math_round(bounded(
                        field(phrase, "candidateCount"),
                        0.0,
                        128.0,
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
                ("medianStep", opt_num(field(tempo, "medianStep"))),
                ("localBpm", opt_num(field(tempo, "localBpm"))),
                ("driftRatio", opt_num(field(tempo, "driftRatio"))),
                (
                    "confidence",
                    js::number(bounded(field(tempo, "confidence"), 0.0, 1.0)),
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
                    js::number(bounded(field(downbeat, "confidence"), 0.0, 1.0)),
                ),
                ("phaseErrorMs", opt_num(field(downbeat, "phaseErrorMs"))),
                (
                    "stable",
                    Value::Bool(field(downbeat, "stable") == &Value::Bool(true)),
                ),
            ]),
        ),
        (
            "loudness",
            make_obj(vec![
                (
                    "available",
                    Value::Bool(field(loudness, "available") == &Value::Bool(true)),
                ),
                ("shortTermLufs", opt_num(field(loudness, "shortTermLufs"))),
                ("truePeakDbtp", opt_num(field(loudness, "truePeakDbtp"))),
                (
                    "reason",
                    Value::String(compact_str_bridge(field(loudness, "reason"), 40)),
                ),
            ]),
        ),
    ])
}

fn credible_first_hook(structure_map: &Value) -> Option<Value> {
    if str_or_empty(field(structure_map, "structureSource")) != "lyric+beat" {
        return None;
    }
    field(structure_map, "sections")
        .as_array()?
        .iter()
        .find(|s| {
            js_is_truthy(s)
                && str_or_empty(field(s, "type")).eq_ignore_ascii_case("hook")
                && to_number(field(s, "confidence"), 0.0) >= 0.65
        })
        .cloned()
}

fn transition_diagnostics(
    from: &Value,
    to: &Value,
    window_plan: &Value,
    chosen: &Value,
    structure_source: &str,
) -> Value {
    let from_struct = field(from, "structureMap");
    let to_struct = field(to, "structureMap");
    let from_hook = credible_first_hook(from_struct);
    let recipe_diag = field(window_plan, "diagnostics");
    let policy = if js_is_truthy(field(chosen, "policy")) {
        field(chosen, "policy")
    } else {
        field(window_plan, "policy")
    };
    let entry = field(chosen, "entry");
    let local_mus = field(chosen, "localMusicalEvidence");
    let raw_lt = if js_is_truthy(field(entry, "landingType")) {
        str_or_empty(field(entry, "landingType"))
    } else if js_is_truthy(field(entry, "type")) {
        str_or_empty(field(entry, "type"))
    } else {
        "start".into()
    }
    .to_ascii_lowercase();
    let landing_type =
        if str_or_empty(field(to_struct, "structureSource")) != "lyric+beat" && raw_lt == "hook" {
            if str_or_empty(field(entry, "source")) == "fallback" {
                "start"
            } else {
                "drop"
            }
            .to_string()
        } else {
            raw_lt
        };

    let min_conf = [
        finite_or_null(field(from_struct, "structureConfidence")),
        finite_or_null(field(to_struct, "structureConfidence")),
    ]
    .into_iter()
    .flatten()
    .reduce(f64::min);

    let mut pairs = vec![
        (
            "structureSource",
            Value::String(structure_source.to_string()),
        ),
        (
            "shadow",
            make_obj(vec![
                ("schema", Value::String("cuefield-shadow-v1".into())),
                ("from", compact_shadow_side(field(from, "cueProfile"))),
                ("to", compact_shadow_side(field(to, "cueProfile"))),
            ]),
        ),
        (
            "structureConfidence",
            min_conf.map_or(Value::Null, js::number),
        ),
        ("protectedUntil", opt_num(field(chosen, "protectedUntil"))),
        ("firstHookStart", Value::Null),
        ("firstHookEnd", Value::Null),
        ("hookConfidence", Value::Null),
        ("hookEvidence", Value::Array(Vec::new())),
    ];
    if let Some(fh) = from_hook {
        pairs.push(("firstHookStart", opt_num(field(&fh, "start"))));
        pairs.push(("firstHookEnd", opt_num(field(&fh, "end"))));
        pairs.push(("hookConfidence", opt_num(field(&fh, "confidence"))));
        if js_is_truthy(field(&fh, "evidence")) {
            pairs.push(("hookEvidence", field(&fh, "evidence").clone()));
        }
    }
    let pref_range: Vec<Value> = field(policy, "preferredExitRange")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .take(2)
        .cloned()
        .collect();
    let route_reasons: Vec<Value> = field(policy, "reasons")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .take(4)
        .cloned()
        .collect();
    let local_risks: Vec<Value> = field(local_mus, "risks")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|r| r.is_string())
        .take(3)
        .cloned()
        .collect();
    let mus_risks: Vec<Value> = field(recipe_diag, "musicalRisks")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .take(3)
        .cloned()
        .collect();
    let clean_b = if js_is_truthy(field(chosen, "cleanBoundary")) {
        field(chosen, "cleanBoundary").clone()
    } else {
        Value::Null
    };

    pairs.extend(vec![
        (
            "exitType",
            Value::String(str_or_empty(field(field(chosen, "exit"), "type"))),
        ),
        (
            "exitConfidence",
            opt_num(field(field(chosen, "exit"), "confidence")),
        ),
        ("exitRatio", opt_num(field(chosen, "exitRatio"))),
        ("entryType", Value::String(landing_type)),
        (
            "entrySource",
            Value::String(str_or_empty(field(entry, "source"))),
        ),
        ("entryConfidence", opt_num(field(entry, "confidence"))),
        ("landingAt", opt_num(field(entry, "landingAt"))),
        (
            "effectiveSourceEnd",
            opt_num(field(chosen, "effectiveSourceEnd")),
        ),
        ("mixStart", opt_num(field(chosen, "mixStart"))),
        ("handoffAt", opt_num(field(chosen, "handoffAt"))),
        ("audibleOverlap", opt_num(field(chosen, "audibleOverlap"))),
        ("preRollDuration", opt_num(field(chosen, "preRollDuration"))),
        (
            "energyContinuity",
            opt_num(field(chosen, "energyContinuity")),
        ),
        (
            "grooveContinuity",
            opt_num(field(chosen, "grooveContinuity")),
        ),
        (
            "tempoCompatibility",
            opt_num(field(chosen, "tempoCompatibility")),
        ),
        ("localMusicalEvidence", Value::Bool(js_is_truthy(local_mus))),
        (
            "localMusicalCompatibility",
            opt_num(field(local_mus, "score")),
        ),
        (
            "localHarmonicSimilarity",
            opt_num(field(local_mus, "harmonicSimilarity")),
        ),
        (
            "localKeyCompatibility",
            opt_num(field(local_mus, "keyCompatibility")),
        ),
        (
            "localMelodySimilarity",
            opt_num(field(local_mus, "melodySimilarity")),
        ),
        (
            "localMusicalConfidence",
            opt_num(field(local_mus, "confidence")),
        ),
        (
            "localAWindowStart",
            opt_num(field(local_mus, "aWindowStart")),
        ),
        (
            "localBWindowStart",
            opt_num(field(local_mus, "bWindowStart")),
        ),
        (
            "localAWindowDistance",
            opt_num(field(local_mus, "aDistance")),
        ),
        (
            "localBWindowDistance",
            opt_num(field(local_mus, "bDistance")),
        ),
        ("localMusicalRisks", Value::Array(local_risks)),
        (
            "musicalEvidence",
            Value::Bool(field(recipe_diag, "musicalEvidence") == &Value::Bool(true)),
        ),
        (
            "musicalCompatibility",
            opt_num(field(recipe_diag, "musicalCompatibility")),
        ),
        (
            "harmonicSimilarity",
            opt_num(field(recipe_diag, "harmonicSimilarity")),
        ),
        (
            "keyCompatibility",
            opt_num(field(recipe_diag, "keyCompatibility")),
        ),
        (
            "melodySimilarity",
            opt_num(field(recipe_diag, "melodySimilarity")),
        ),
        ("musicalRisks", Value::Array(mus_risks)),
        ("bpmA", opt_num(field(field(from, "cueProfile"), "bpm"))),
        ("bpmB", opt_num(field(field(to, "cueProfile"), "bpm"))),
        (
            "windowRejectionReasons",
            Value::Array(
                field(chosen, "rejectionReasons")
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            ),
        ),
        ("route", Value::String(str_or_empty(field(policy, "route")))),
        (
            "compatibilityClass",
            Value::String(str_or_empty(field(policy, "compatibilityClass"))),
        ),
        (
            "contrastDirection",
            Value::String(str_or_empty(field(policy, "contrastDirection"))),
        ),
        ("preferredExitRange", Value::Array(pref_range)),
        ("routeReasons", Value::Array(route_reasons)),
        (
            "routeFallbackUsed",
            Value::Bool(field(chosen, "routeFallbackUsed") == &Value::Bool(true)),
        ),
        (
            "terminalRescueClass",
            Value::String(compact_str_bridge(field(chosen, "rescueClass"), 1)),
        ),
        (
            "terminalRescueReason",
            Value::String(compact_str_bridge(field(chosen, "rescueReason"), 40)),
        ),
        (
            "technicalFailure",
            Value::Bool(field(chosen, "technicalFailure") == &Value::Bool(true)),
        ),
        (
            "errorCode",
            Value::String(compact_str_bridge(field(chosen, "errorCode"), 80)),
        ),
        (
            "sourceExitCount",
            opt_num(field(recipe_diag, "sourceExitCount")),
        ),
        (
            "sourceLandingCount",
            opt_num(field(recipe_diag, "sourceLandingCount")),
        ),
        (
            "consideredExitCount",
            opt_num(field(recipe_diag, "consideredExitCount")),
        ),
        (
            "consideredLandingCount",
            opt_num(field(recipe_diag, "consideredLandingCount")),
        ),
        (
            "exitCandidateCount",
            opt_num(&Value::from(
                field(from_struct, "exitCandidates")
                    .as_array()
                    .map_or(0, Vec::len) as u64,
            )),
        ),
        (
            "entryCandidateCount",
            opt_num(&Value::from(
                field(to_struct, "entryCandidates")
                    .as_array()
                    .map_or(0, Vec::len) as u64,
            )),
        ),
        ("cleanBoundary", clean_b),
    ]);
    merge_obj(recipe_diag.clone(), pairs)
}

/// Pure-Rust library entrypoint for `rust/app`: plans a transition using an injected beatmap cache callback.
pub fn plan_cuefield_transition_with_cache<F>(
    opts: &Value,
    mut read_beat_map_cache: F,
) -> Result<Value, String>
where
    F: FnMut(&str) -> Option<Value>,
{
    let from_key = str_or_empty(field(opts, "fromKey")).trim().to_string();
    let to_key = str_or_empty(field(opts, "toKey")).trim().to_string();
    if from_key.is_empty() || to_key.is_empty() {
        return Err("CUEFIELD_CACHE_KEYS_REQUIRED".to_string());
    }
    let from_entry = read_beat_map_cache(&from_key)
        .filter(|e| js_is_truthy(field(e, "map")))
        .ok_or_else(|| format!("BEATMAP_CACHE_MISS:{from_key}"))?;
    let to_entry = read_beat_map_cache(&to_key)
        .filter(|e| js_is_truthy(field(e, "map")))
        .ok_or_else(|| format!("BEATMAP_CACHE_MISS:{to_key}"))?;

    let from = analyze_cache_entry(&from_entry, &from_key, field(opts, "fromLrc"));
    let to = analyze_cache_entry(&to_entry, &to_key, field(opts, "toLrc"));
    let duration = to_number(field(field(&from, "cueProfile"), "duration"), 0.0).max(0.0);
    let structural_floor = resolve_listening_floor_num(field(&from, "structureMap"), duration);
    let listen_floor = match finite_or_null(field(opts, "minimumListenUntil")) {
        None => structural_floor,
        Some(req) => structural_floor.max(req.clamp(0.0, duration)),
    };
    let mut from_mut = from.clone();
    if let Some(sm) = from_mut
        .get_mut("structureMap")
        .and_then(|v| v.as_object_mut())
    {
        sm.insert("protectedUntil".to_string(), js::number(listen_floor));
    }

    let recent_recipes: Vec<Value> = normalize_recent_recipes(field(opts, "recentRecipes"))
        .into_iter()
        .map(Value::String)
        .collect();
    let cadence_enabled = field(opts, "enableCadenceFallback") == &Value::Bool(true);
    let mut base_win_pairs = vec![
        ("recentRecipes", Value::Array(recent_recipes.clone())),
        (
            "enableCleanBoundary",
            Value::Bool(field(opts, "enableCleanBoundary") == &Value::Bool(true)),
        ),
        ("enableCadenceFallback", Value::Bool(cadence_enabled)),
    ];
    if cadence_enabled {
        base_win_pairs.push((
            "boundaryEvidence",
            normalize_boundary_evidence(field(opts, "boundaryEvidence")),
        ));
        base_win_pairs.push((
            "tailEvidence",
            normalize_tail_evidence(field(opts, "tailEvidence")),
        ));
    }
    let mut window_plan = choose_transition_window(&from_mut, &to, &make_obj(base_win_pairs));
    let mut live_end_diag: Option<Value> = None;

    if field(opts, "enableLiveEndCrossfadeFallback") == &Value::Bool(true) && !cadence_enabled {
        if trusted_executable_window_plan(&window_plan) {
            live_end_diag = Some(make_obj(vec![
                ("mode", Value::String("preserved-current-plan".into())),
                ("duration", Value::Null),
                ("preRollDuration", Value::Null),
                ("evidenceConfidence", Value::Null),
                ("failureCode", Value::String(String::new())),
            ]));
        } else {
            let tail_ev = build_live_tail_evidence(&from_entry, &to_entry);
            if tail_ev.is_null() {
                live_end_diag = Some(make_obj(vec![
                    ("mode", Value::String(String::new())),
                    ("duration", Value::Null),
                    ("preRollDuration", Value::Null),
                    ("evidenceConfidence", Value::Null),
                    (
                        "failureCode",
                        Value::String("EDGE_EVIDENCE_UNAVAILABLE".into()),
                    ),
                ]));
            } else {
                let fallback_plan = choose_transition_window(
                    &from_mut,
                    &to,
                    &make_obj(vec![
                        ("recentRecipes", Value::Array(recent_recipes)),
                        ("enableCadenceFallback", Value::Bool(true)),
                        ("boundaryEvidence", Value::Array(Vec::new())),
                        ("tailEvidence", tail_ev.clone()),
                    ]),
                );
                if valid_live_end_crossfade_window(&fallback_plan) {
                    let fb_chosen = field(&fallback_plan, "chosen");
                    live_end_diag = Some(make_obj(vec![
                        ("mode", Value::String("end-of-track-crossfade".into())),
                        (
                            "duration",
                            opt_num(field(
                                field(fb_chosen, "cadenceFallback"),
                                "crossfadeDuration",
                            )),
                        ),
                        (
                            "preRollDuration",
                            opt_num(field(fb_chosen, "preRollDuration")),
                        ),
                        ("evidenceConfidence", field(&tail_ev, "confidence").clone()),
                        ("failureCode", Value::String(String::new())),
                    ]));
                    window_plan = fallback_plan;
                } else {
                    live_end_diag = Some(make_obj(vec![
                        ("mode", Value::String(String::new())),
                        ("duration", Value::Null),
                        ("preRollDuration", Value::Null),
                        ("evidenceConfidence", field(&tail_ev, "confidence").clone()),
                        (
                            "failureCode",
                            Value::String("UNEXPECTED_FALLBACK_RECIPE".into()),
                        ),
                    ]));
                }
            }
        }
    }

    let selected = field(&window_plan, "chosen");
    let section_choice = field(selected, "sectionChoice");
    let recipe_cand = field(selected, "recipeCandidate");
    let policy = if js_is_truthy(field(&window_plan, "policy")) {
        field(&window_plan, "policy")
    } else {
        field(selected, "policy")
    };
    let chosen_score = if is_present(field(section_choice, "score")) {
        field(section_choice, "score").clone()
    } else if is_present(field(selected, "score")) {
        field(selected, "score").clone()
    } else if is_present(field(recipe_cand, "score")) {
        field(recipe_cand, "score").clone()
    } else {
        Value::from(0)
    };
    let clean_boundary = compact_clean_boundary_diag(selected, recipe_cand);
    let cadence_fb = compact_cadence_fallback(field(selected, "cadenceFallback"));

    let mut chosen = merge_obj(
        if is_plain_object(section_choice) {
            section_choice.clone()
        } else {
            make_obj(vec![])
        },
        vec![
            (
                "recipe",
                if js_is_truthy(field(section_choice, "recipe")) {
                    field(section_choice, "recipe").clone()
                } else if js_is_truthy(field(recipe_cand, "recipe")) {
                    field(recipe_cand, "recipe").clone()
                } else {
                    Value::String("honest-start-fallback".into())
                },
            ),
            ("score", chosen_score.clone()),
            (
                "evaluation",
                if js_is_truthy(field(section_choice, "evaluation")) {
                    field(section_choice, "evaluation").clone()
                } else {
                    make_obj(vec![
                        ("score", chosen_score),
                        ("tier", Value::String("weak".into())),
                        (
                            "risks",
                            if js_is_truthy(field(selected, "rejectionReasons")) {
                                field(selected, "rejectionReasons").clone()
                            } else {
                                Value::Array(Vec::new())
                            },
                        ),
                    ])
                },
            ),
            ("exit", compact_transition_point(field(selected, "exit"))),
            ("entry", compact_transition_point(field(selected, "entry"))),
            (
                "protectedUntil",
                field(field(&from_mut, "structureMap"), "protectedUntil").clone(),
            ),
            ("transitionRecipe", field(recipe_cand, "recipe").clone()),
            ("timeline", field(selected, "timeline").clone()),
            ("recipeCandidate", recipe_cand.clone()),
            (
                "effectiveSourceEnd",
                field(selected, "effectiveSourceEnd").clone(),
            ),
            ("mixStart", field(selected, "mixStart").clone()),
            ("handoffAt", field(selected, "handoffAt").clone()),
            ("audibleOverlap", field(selected, "audibleOverlap").clone()),
            (
                "preRollDuration",
                field(selected, "preRollDuration").clone(),
            ),
            ("exitRatio", field(selected, "exitRatio").clone()),
            (
                "energyContinuity",
                field(selected, "energyContinuity").clone(),
            ),
            (
                "grooveContinuity",
                field(selected, "grooveContinuity").clone(),
            ),
            (
                "tempoCompatibility",
                field(selected, "tempoCompatibility").clone(),
            ),
            (
                "localMusicalEvidence",
                if js_is_truthy(field(selected, "localMusicalEvidence")) {
                    field(selected, "localMusicalEvidence").clone()
                } else {
                    Value::Null
                },
            ),
            (
                "rejectionReasons",
                if js_is_truthy(field(selected, "rejectionReasons")) {
                    field(selected, "rejectionReasons").clone()
                } else {
                    Value::Array(Vec::new())
                },
            ),
            (
                "policy",
                merge_obj(
                    if is_plain_object(policy) {
                        policy.clone()
                    } else {
                        make_obj(vec![])
                    },
                    vec![
                        (
                            "preferredExitRange",
                            Value::Array(
                                field(policy, "preferredExitRange")
                                    .as_array()
                                    .map_or(&[][..], Vec::as_slice)
                                    .iter()
                                    .take(2)
                                    .cloned()
                                    .collect(),
                            ),
                        ),
                        (
                            "reasons",
                            Value::Array(
                                field(policy, "reasons")
                                    .as_array()
                                    .map_or(&[][..], Vec::as_slice)
                                    .iter()
                                    .take(4)
                                    .cloned()
                                    .collect(),
                            ),
                        ),
                        (
                            "metrics",
                            if is_plain_object(field(policy, "metrics")) {
                                field(policy, "metrics").clone()
                            } else {
                                make_obj(vec![])
                            },
                        ),
                    ],
                ),
            ),
            (
                "rescueClass",
                Value::String(compact_str_bridge(field(selected, "rescueClass"), 1)),
            ),
            (
                "rescueReason",
                Value::String(compact_str_bridge(field(selected, "rescueReason"), 40)),
            ),
            (
                "routeFallbackUsed",
                Value::Bool(field(selected, "routeFallbackUsed") == &Value::Bool(true)),
            ),
            (
                "technicalFailure",
                Value::Bool(field(selected, "technicalFailure") == &Value::Bool(true)),
            ),
            (
                "errorCode",
                Value::String(compact_str_bridge(field(selected, "errorCode"), 80)),
            ),
        ],
    );
    if !clean_boundary.is_null() {
        chosen = merge_obj(chosen, vec![("cleanBoundary", clean_boundary)]);
    }
    if !cadence_fb.is_null() {
        chosen = merge_obj(chosen, vec![("cadenceFallback", cadence_fb.clone())]);
    }

    let from_lrc_lines = parse_maybe_lrc(field(opts, "fromLrc"));
    let to_lrc_lines = parse_maybe_lrc(field(opts, "toLrc"));
    let climax = trusted_climax(&to);
    let climax_t = if !climax.is_null() {
        if is_present(field(&climax, "start")) {
            field(&climax, "start").clone()
        } else {
            field(&climax, "time").clone()
        }
    } else {
        Value::Null
    };
    let lyric_link = score_lyric_link(&make_obj(vec![
        ("fromLines", from_lrc_lines),
        ("toLines", to_lrc_lines),
        ("exitTime", field(field(&chosen, "exit"), "time").clone()),
        ("climaxTime", climax_t),
        ("vocalOverlapSec", Value::from(0)),
    ]));

    let synthetic_bridge_enabled =
        field(opts, "syntheticBridgeEnabled") == &Value::Bool(true) && !cadence_enabled;
    let bridge =
        if !synthetic_bridge_enabled || field(&chosen, "technicalFailure") == &Value::Bool(true) {
            Value::Null
        } else {
            plan_bridge(&make_obj(vec![
                ("fromAnalysis", from_mut.clone()),
                ("toAnalysis", to.clone()),
                ("directPlan", chosen.clone()),
                ("lyricLink", lyric_link.clone()),
            ]))
        };

    if !bridge.is_null() {
        let direct_chosen = chosen.clone();
        let stage3 = to_number(
            field(&bridge, "stageDurations")
                .as_array()
                .and_then(|a| a.get(2))
                .unwrap_or(&Value::Null),
            0.0,
        );
        let entry_time = to_number(field(field(&bridge, "climax"), "time"), 0.0);
        let pred_score = to_number(field(&bridge, "predictedScore"), 0.0);
        let direct_score = opt_num(
            if is_present(field(field(&direct_chosen, "evaluation"), "score")) {
                field(field(&direct_chosen, "evaluation"), "score")
            } else {
                field(&direct_chosen, "score")
            },
        );
        let from_dur = to_number(field(field(&from_mut, "cueProfile"), "duration"), 0.0);
        let mix_start = to_number(field(&bridge, "mixStart"), 0.0);
        let exit_merged = merge_obj(
            if is_plain_object(field(&direct_chosen, "exit")) {
                field(&direct_chosen, "exit").clone()
            } else {
                make_obj(vec![])
            },
            vec![
                ("role", Value::String("exit".into())),
                ("source", Value::String("structure".into())),
                ("time", field(&bridge, "mixStart").clone()),
            ],
        );
        let climax_type = field(field(&bridge, "climax"), "type").clone();
        let entry_obj = make_obj(vec![
            ("type", climax_type.clone()),
            ("role", Value::String("entry".into())),
            ("source", Value::String("bridge".into())),
            ("time", js::number(entry_time)),
            (
                "confidence",
                field(field(&bridge, "climax"), "confidence").clone(),
            ),
            ("playFrom", js::number((entry_time - stage3).max(0.0))),
            ("landingAt", js::number(entry_time)),
            ("landingType", climax_type),
        ]);
        let direct_recipe = if js_is_truthy(field(&direct_chosen, "transitionRecipe")) {
            field(&direct_chosen, "transitionRecipe").clone()
        } else {
            field(&direct_chosen, "recipe").clone()
        };
        chosen = merge_obj(
            direct_chosen,
            vec![
                ("recipe", Value::String("synthetic-bridge".into())),
                ("transitionRecipe", Value::String("synthetic-bridge".into())),
                (
                    "recipeCandidate",
                    make_obj(vec![
                        ("recipe", Value::String("synthetic-bridge".into())),
                        (
                            "fallbackTimeline",
                            field(&bridge, "fallbackTimeline").clone(),
                        ),
                    ]),
                ),
                ("score", js::number(pred_score)),
                (
                    "evaluation",
                    make_obj(vec![
                        ("score", js::number(pred_score)),
                        (
                            "tier",
                            Value::String(
                                if pred_score >= 0.84 {
                                    "magic"
                                } else {
                                    "usable"
                                }
                                .into(),
                            ),
                        ),
                        ("risks", Value::Array(Vec::new())),
                    ]),
                ),
                ("exit", exit_merged),
                ("entry", entry_obj),
                ("timeline", field(&bridge, "timeline").clone()),
                ("mixStart", field(&bridge, "mixStart").clone()),
                ("handoffAt", field(&bridge, "handoffAt").clone()),
                ("audibleOverlap", Value::from(0)),
                ("preRollDuration", js::number(stage3)),
                (
                    "exitRatio",
                    js::number(if from_dur > 0.0 {
                        mix_start / from_dur
                    } else {
                        0.0
                    }),
                ),
                ("bridgePlan", compact_bridge_plan(&bridge)),
                (
                    "directTransition",
                    make_obj(vec![("recipe", direct_recipe), ("score", direct_score)]),
                ),
            ],
        );
        if let Some(obj) = chosen.as_object_mut() {
            obj.shift_remove("cleanBoundary");
        }
    }

    let structure_source =
        if str_or_empty(field(field(&from_mut, "structureMap"), "structureSource")) == "lyric+beat"
            && str_or_empty(field(field(&to, "structureMap"), "structureSource")) == "lyric+beat"
        {
            "lyric+beat"
        } else {
            "beat-only"
        };
    let technical_failure = field(&chosen, "technicalFailure") == &Value::Bool(true);
    let mut diag_pairs = vec![
        ("lyricLinkScore", opt_num(field(&lyric_link, "score"))),
        (
            "lyricLinkReasons",
            Value::Array(
                field(&lyric_link, "reasons")
                    .as_array()
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .take(4)
                    .cloned()
                    .collect(),
            ),
        ),
        ("bridgeSelected", Value::Bool(!bridge.is_null())),
        (
            "syntheticBridgeEnabled",
            Value::Bool(synthetic_bridge_enabled),
        ),
        (
            "bridgeTemplate",
            if !bridge.is_null() {
                field(&bridge, "template").clone()
            } else {
                Value::String(String::new())
            },
        ),
        (
            "bridgeBars",
            if !bridge.is_null() {
                field(&bridge, "bars").clone()
            } else {
                Value::Null
            },
        ),
        ("cadenceFallback", cadence_fb),
    ];
    if let Some(led) = live_end_diag {
        diag_pairs.push(("liveEndCrossfade", led));
    }
    let diagnostics = merge_obj(
        transition_diagnostics(&from_mut, &to, &window_plan, &chosen, structure_source),
        diag_pairs,
    );

    let artifact = build_transition_artifact(&make_obj(vec![
        ("from", from_mut.clone()),
        ("to", to.clone()),
        ("chosen", chosen.clone()),
        ("version", field(opts, "version").clone()),
    ]));

    let mut result_pairs = vec![("ok", Value::Bool(!technical_failure))];
    if technical_failure {
        let ec = str_or_empty(field(&chosen, "errorCode"));
        result_pairs.push((
            "error",
            Value::String(if ec.is_empty() {
                "CUEFIELD_TECHNICAL_FAILURE".into()
            } else {
                ec
            }),
        ));
    }
    result_pairs.extend(vec![
        ("from", compact_analysis_summary(&from_mut)),
        ("to", compact_analysis_summary(&to)),
        ("chosen", chosen),
        ("artifact", artifact),
        ("candidates", field(&window_plan, "candidates").clone()),
        ("rejected", field(&window_plan, "rejected").clone()),
        ("diagnostics", diagnostics),
    ]);
    Ok(make_obj(result_pairs))
}

pub fn plan_cuefield_transition_from_cache(_opts: &Value) -> Result<Value, String> {
    // JSON values across the napi-rs boundary cannot carry JS functions (`typeof readBeatMapCache !== 'function'`).
    Err("READ_BEATMAP_CACHE_REQUIRED".to_string())
}
