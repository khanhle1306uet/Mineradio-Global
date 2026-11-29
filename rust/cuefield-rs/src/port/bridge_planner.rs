use crate::js;
use crate::port::cue_profile::round_f64;
use crate::port::helpers::{
    field, is_present, js_is_truthy, js_to_number, make_obj, str_or_empty, to_number,
};
use indexmap::IndexMap;
use serde_json::Value;

fn clamp01(v: f64) -> f64 {
    let n = if v.is_finite() { v } else { 0.0 };
    n.clamp(0.0, 1.0)
}

fn usable_grid(analysis: &Value) -> bool {
    let profile = field(analysis, "cueProfile");
    let bpm = to_number(field(profile, "bpm"), 0.0);
    (40.0..=240.0).contains(&bpm)
        && to_number(field(profile, "gridStep"), 0.0) > 0.0
        && field(profile, "downbeats")
            .as_array()
            .is_some_and(|a| a.len() >= 4)
}

fn climax_time(candidate: &Value) -> f64 {
    let s = field(candidate, "start");
    let v = if !s.is_null() && !js::is_undefined(s) {
        s
    } else {
        field(candidate, "time")
    };
    to_number(v, f64::NAN)
}

pub fn trusted_climax(analysis: &Value) -> Value {
    let structure = field(analysis, "structureMap");
    let mut candidates = field(structure, "sections")
        .as_array()
        .cloned()
        .unwrap_or_default();
    if let Some(entries) = field(structure, "entryCandidates").as_array() {
        candidates.extend(entries.iter().cloned());
    }
    let mut filtered: Vec<Value> = candidates
        .into_iter()
        .filter(|c| {
            if !js_is_truthy(c) {
                return false;
            }
            let lt = if js_is_truthy(field(c, "type")) {
                str_or_empty(field(c, "type"))
            } else {
                str_or_empty(field(c, "landingType"))
            }
            .to_ascii_lowercase();
            (lt == "hook" || lt == "drop")
                && to_number(field(c, "confidence"), 0.0) >= 0.72
                && climax_time(c).is_finite()
        })
        .collect();
    filtered.sort_by(|a, b| {
        let ta = if str_or_empty(field(a, "type")).eq_ignore_ascii_case("hook") {
            0
        } else {
            1
        };
        let tb = if str_or_empty(field(b, "type")).eq_ignore_ascii_case("hook") {
            0
        } else {
            1
        };
        ta.cmp(&tb)
            .then_with(|| {
                to_number(field(b, "confidence"), 0.0)
                    .total_cmp(&to_number(field(a, "confidence"), 0.0))
            })
            .then_with(|| climax_time(a).total_cmp(&climax_time(b)))
    });
    filtered.into_iter().next().unwrap_or(Value::Null)
}

fn total_duration_for_bars(bars: usize, bpm_from: f64, bpm_to: f64) -> f64 {
    let avg_bpm = ((bpm_from + bpm_to) / 2.0).max(40.0);
    round_f64((bars as f64) * 4.0 * 60.0 / avg_bpm, 3.0)
}

fn choose_bars(
    route: &str,
    compatibility: &str,
    available: f64,
    bpm_from: f64,
    bpm_to: f64,
) -> usize {
    let d4 = total_duration_for_bars(4, bpm_from, bpm_to);
    let d8 = total_duration_for_bars(8, bpm_from, bpm_to);
    let d16 = total_duration_for_bars(16, bpm_from, bpm_to);
    if available < d4 {
        0
    } else if route == "terminal-rescue" {
        4
    } else if compatibility == "contrast" && available >= d16 {
        16
    } else if available >= d8 {
        8
    } else {
        4
    }
}

fn template_for(direct_plan: &Value, lyric_link: &Value) -> &'static str {
    let policy = field(direct_plan, "policy");
    let route = str_or_empty(field(policy, "route"));
    let direction = str_or_empty(field(policy, "contrastDirection"));
    if route == "terminal-rescue" {
        "echo-break"
    } else if to_number(field(lyric_link, "score"), 0.0) >= 0.65 {
        "loop-rise"
    } else if direction == "rising" || route.contains("rise") {
        "drum-build"
    } else {
        "impact-drop"
    }
}

fn choose_exit(from_analysis: &Value, direct_plan: &Value, stage1_duration: f64) -> Option<Value> {
    let structure = field(from_analysis, "structureMap");
    let protected_until = to_number(field(structure, "protectedUntil"), 0.0);
    let profile_dur = to_number(field(field(from_analysis, "cueProfile"), "duration"), 0.0);
    let duration = to_number(field(structure, "duration"), profile_dur);
    let valid = |c: &Value| -> bool {
        let t = to_number(field(c, "time"), f64::NAN);
        t.is_finite() && t >= protected_until && duration - t >= 1.5_f64.min(stage1_duration * 0.6)
    };
    let direct_exit = field(direct_plan, "exit");
    if valid(direct_exit) {
        return Some(direct_exit.clone());
    }
    let mut cands: Vec<&Value> = field(structure, "exitCandidates")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|c| valid(c))
        .collect();
    cands.sort_by(|a, b| {
        to_number(field(a, "time"), 0.0).total_cmp(&to_number(field(b, "time"), 0.0))
    });
    cands.first().map(|&v| v.clone())
}

struct BridgeTimelineSpec<'a> {
    template: &'a str,
    bars: usize,
    bpm_from: f64,
    bpm_to: f64,
    stage_durations: [f64; 3],
    total: f64,
    climax_at: f64,
    fallback_timeline: &'a [Value],
}

fn build_timeline(spec: &BridgeTimelineSpec<'_>) -> Vec<Value> {
    let template = spec.template;
    let bars = spec.bars;
    let bpm_from = spec.bpm_from;
    let bpm_to = spec.bpm_to;
    let stage_durations = spec.stage_durations;
    let total = spec.total;
    let climax_at = spec.climax_at;
    let fallback_timeline = spec.fallback_timeline;
    let [stage1, stage2, stage3] = stage_durations;
    let b_start_t = round_f64(stage1 + stage2, 3.0);
    let b_play_at = round_f64((climax_at - stage3).max(0.0), 3.0);
    let bridge_payload = make_obj(vec![
        ("template", Value::String(template.to_string())),
        ("bars", Value::from(bars as u64)),
        ("bpmFrom", js::number(bpm_from)),
        ("bpmTo", js::number(bpm_to)),
        (
            "stageDurations",
            Value::Array(stage_durations.iter().map(|&d| js::number(d)).collect()),
        ),
    ]);
    let ms = |sec: f64| js::number(js::math_round(sec));
    vec![
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("A".to_string())),
            ("op", Value::String("bridge".to_string())),
            ("duration", ms(total * 1000.0)),
            ("bridge", bridge_payload),
            ("fallbackTimeline", Value::Array(fallback_timeline.to_vec())),
        ]),
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("A".to_string())),
            ("op", Value::String("bass".to_string())),
            ("value", js::number(0.18)),
            ("duration", ms(stage1 * 800.0)),
        ]),
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("A".to_string())),
            ("op", Value::String("filter".to_string())),
            ("type", Value::String("highpass".to_string())),
            ("value", Value::from(1100)),
            ("duration", ms(stage1 * 900.0)),
        ]),
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("A".to_string())),
            ("op", Value::String("volume".to_string())),
            ("value", Value::from(0)),
            ("duration", ms(stage1 * 1000.0)),
            ("curve", Value::String("equal-power-out".to_string())),
        ]),
        make_obj(vec![
            ("t", js::number(b_start_t)),
            ("deck", Value::String("B".to_string())),
            ("op", Value::String("play".to_string())),
            ("at", js::number(b_play_at)),
            ("volume", Value::from(0)),
        ]),
        make_obj(vec![
            ("t", js::number(b_start_t)),
            ("deck", Value::String("B".to_string())),
            ("op", Value::String("filter".to_string())),
            ("type", Value::String("highpass".to_string())),
            ("value", Value::from(1200)),
            ("duration", Value::from(0)),
        ]),
        make_obj(vec![
            ("t", js::number(b_start_t)),
            ("deck", Value::String("B".to_string())),
            ("op", Value::String("bass".to_string())),
            ("value", js::number(0.2)),
            ("duration", Value::from(0)),
        ]),
        make_obj(vec![
            ("t", js::number(b_start_t)),
            ("deck", Value::String("B".to_string())),
            ("op", Value::String("volume".to_string())),
            ("value", Value::from(1)),
            ("duration", ms(stage3 * 1000.0)),
            ("curve", Value::String("equal-power-in".to_string())),
        ]),
        make_obj(vec![
            ("t", js::number(b_start_t)),
            ("deck", Value::String("B".to_string())),
            ("op", Value::String("filter".to_string())),
            ("type", Value::String("none".to_string())),
            ("value", Value::from(0)),
            ("duration", ms(stage3 * 1000.0)),
        ]),
        make_obj(vec![
            ("t", js::number(b_start_t)),
            ("deck", Value::String("B".to_string())),
            ("op", Value::String("bass".to_string())),
            ("value", Value::from(1)),
            ("duration", ms(stage3 * 1000.0)),
        ]),
        make_obj(vec![
            ("t", js::number(total)),
            ("deck", Value::String("B".to_string())),
            ("op", Value::String("handoff".to_string())),
        ]),
    ]
}

pub fn plan_bridge(opts: &Value) -> Value {
    let from_analysis = field(opts, "fromAnalysis");
    let to_analysis = field(opts, "toAnalysis");
    let direct_plan = field(opts, "directPlan");
    if !usable_grid(from_analysis) || !usable_grid(to_analysis) {
        return Value::Null;
    }
    let climax = trusted_climax(to_analysis);
    if climax.is_null() {
        return Value::Null;
    }
    let from_profile = field(from_analysis, "cueProfile");
    let to_profile = field(to_analysis, "cueProfile");
    let bpm_from = to_number(field(from_profile, "bpm"), 0.0);
    let bpm_to = to_number(field(to_profile, "bpm"), 0.0);
    let from_structure = field(from_analysis, "structureMap");
    let from_duration = to_number(
        field(from_structure, "duration"),
        to_number(field(from_profile, "duration"), 0.0),
    );
    let protected_until = to_number(field(from_structure, "protectedUntil"), 0.0);
    let climax_at = climax_time(&climax);
    let available = (from_duration - protected_until).max(0.0) + climax_at.max(0.0);
    let policy = field(direct_plan, "policy");
    let route = str_or_empty(field(policy, "route"));
    let compatibility = str_or_empty(field(policy, "compatibilityClass"));
    let bars = choose_bars(&route, &compatibility, available, bpm_from, bpm_to);
    if bars == 0 {
        return Value::Null;
    }
    let total_duration = total_duration_for_bars(bars, bpm_from, bpm_to);
    let mut stage_durations = [
        round_f64(total_duration * 0.25, 3.0),
        round_f64(total_duration * 0.5, 3.0),
        0.0,
    ];
    stage_durations[2] = round_f64(
        total_duration - stage_durations[0] - stage_durations[1],
        3.0,
    );
    if climax_at < stage_durations[2] {
        return Value::Null;
    }
    let Some(exit) = choose_exit(from_analysis, direct_plan, stage_durations[0]) else {
        return Value::Null;
    };
    let lyric_link = field(opts, "lyricLink");
    let contrast = if compatibility == "contrast" {
        0.12
    } else {
        0.0
    };
    let score = round_f64(
        clamp01(
            0.52 + to_number(field(&climax, "confidence"), 0.0) * 0.18
                + clamp01(to_number(field(lyric_link, "score"), 0.0)) * 0.15
                + contrast
                + 0.05,
        ),
        3.0,
    );
    let eval_score_v = field(field(direct_plan, "evaluation"), "score");
    let direct_score_raw = js_to_number(if is_present(eval_score_v) {
        eval_score_v
    } else {
        field(direct_plan, "score")
    });
    let direct_score = if direct_score_raw.is_finite() {
        clamp01(direct_score_raw)
    } else {
        0.0
    };
    let improvement = round_f64(score - direct_score, 3.0);
    let strong_lyric = to_number(field(lyric_link, "score"), 0.0) >= 0.65;
    let contrast_route =
        compatibility == "contrast" || route == "terminal-rescue" || route.contains("contrast");
    if improvement < 0.12 && !contrast_route && !strong_lyric {
        return Value::Null;
    }

    let fallback_timeline = field(direct_plan, "timeline")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let template = template_for(direct_plan, lyric_link);
    let bpm_from_r = round_f64(bpm_from, 2.0);
    let bpm_to_r = round_f64(bpm_to, 2.0);
    let climax_type = if js_is_truthy(field(&climax, "type")) {
        str_or_empty(field(&climax, "type"))
    } else {
        str_or_empty(field(&climax, "landingType"))
    }
    .to_ascii_lowercase();
    let mut reasons = vec![
        Value::String(
            if contrast_route {
                "contrast-route"
            } else {
                "score-improvement"
            }
            .to_string(),
        ),
        Value::String(format!("trusted-{climax_type}")),
    ];
    if strong_lyric {
        reasons.push(Value::String("lyric-link".to_string()));
    }
    let exit_time = to_number(field(&exit, "time"), 0.0);
    let timeline = build_timeline(&BridgeTimelineSpec {
        template,
        bars,
        bpm_from: bpm_from_r,
        bpm_to: bpm_to_r,
        stage_durations,
        total: total_duration,
        climax_at,
        fallback_timeline: &fallback_timeline,
    });
    let mut map = IndexMap::new();
    map.insert("template".to_string(), Value::String(template.to_string()));
    map.insert("bars".to_string(), Value::from(bars as u64));
    map.insert("bpmFrom".to_string(), js::number(bpm_from_r));
    map.insert("bpmTo".to_string(), js::number(bpm_to_r));
    map.insert(
        "climax".to_string(),
        make_obj(vec![
            ("time", js::number(round_f64(climax_at, 3.0))),
            ("type", Value::String(climax_type)),
            (
                "confidence",
                js::number(round_f64(to_number(field(&climax, "confidence"), 0.0), 3.0)),
            ),
        ]),
    );
    map.insert(
        "stageDurations".to_string(),
        Value::Array(stage_durations.iter().map(|&d| js::number(d)).collect()),
    );
    map.insert("totalDuration".to_string(), js::number(total_duration));
    map.insert(
        "mixStart".to_string(),
        js::number(round_f64(exit_time, 3.0)),
    );
    map.insert(
        "handoffAt".to_string(),
        js::number(round_f64(exit_time + total_duration, 3.0)),
    );
    map.insert("predictedScore".to_string(), js::number(score));
    map.insert("improvement".to_string(), js::number(improvement));
    map.insert(
        "lyricLinkScore".to_string(),
        js::number(round_f64(to_number(field(lyric_link, "score"), 0.0), 3.0)),
    );
    map.insert("reasons".to_string(), Value::Array(reasons));
    map.insert(
        "fallbackTimeline".to_string(),
        Value::Array(fallback_timeline),
    );
    map.insert("timeline".to_string(), Value::Array(timeline));
    serde_json::to_value(map).unwrap_or(Value::Null)
}
