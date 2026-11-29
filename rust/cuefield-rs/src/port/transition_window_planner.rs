use crate::js;
use crate::port::boundary_evidence::{choose_end_crossfade_duration, evaluate_cadence_boundary};
use crate::port::cue_profile::round_f64;
use crate::port::helpers::{
    field, is_present, js_is_truthy, js_to_number, make_obj, str_or_empty, to_number, utf16_prefix,
};
use crate::port::musical_profile::{compare_local_musical_windows, compare_musical_profiles};
use crate::port::planner_contracts::{LANDING_TOLERANCE_SEC, score_overlap_contract_num};
use crate::port::recipe_planner::plan_recipe_candidates;
use crate::port::section_candidates::score_candidate_pair_fn;
use crate::port::transition_router::classify_transition_route;
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;
use std::cmp::Ordering;

const MINIMUM_TERMINAL_OVERLAP: f64 = 2.2;

fn clamp01(v: f64) -> f64 {
    let n = if v.is_finite() { v } else { 0.0 };
    n.clamp(0.0, 1.0)
}

fn ceil_ms(v: f64) -> f64 {
    (to_number(&js::number(v), 0.0) * 1000.0 - 0.000001).ceil() / 1000.0
}

fn floor_ms(v: f64) -> f64 {
    (to_number(&js::number(v), 0.0) * 1000.0 + 0.000001).floor() / 1000.0
}

fn normalize_penalty(v: &Value) -> f64 {
    let n = js_to_number(v);
    if n == f64::INFINITY {
        1.0
    } else if !n.is_finite() || n <= 0.0 {
        0.0
    } else {
        n.min(1.0)
    }
}

fn normalize_recent_recipes(v: &Value) -> Vec<String> {
    let Some(arr) = v.as_array() else {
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

fn profile_of(analysis: &Value) -> &Value {
    let cp = field(analysis, "cueProfile");
    if js_is_truthy(cp) { cp } else { analysis }
}

fn musical_evidence_for(from_analysis: &Value, to_analysis: &Value) -> Value {
    let first = field(from_analysis, "musicalProfile");
    let second = field(to_analysis, "musicalProfile");
    let reliable = |p: &Value| {
        js_is_truthy(p)
            && to_number(field(p, "confidence"), 0.0) >= 0.55
            && to_number(field(p, "noteCount"), 0.0) >= 12.0
    };
    if reliable(first) && reliable(second) {
        compare_musical_profiles(first, second)
    } else {
        Value::Null
    }
}

fn local_musical_evidence_for(
    from_analysis: &Value,
    to_analysis: &Value,
    exit: &Value,
    entry: &Value,
) -> Value {
    if !js_is_truthy(exit) || !js_is_truthy(entry) {
        return Value::Null;
    }
    let t1 = to_number(field(exit, "time"), f64::NAN);
    let t2 = to_number(
        field(entry, "playFrom"),
        to_number(field(entry, "landingAt"), f64::NAN),
    );
    compare_local_musical_windows(
        field(from_analysis, "musicalProfile"),
        field(to_analysis, "musicalProfile"),
        &js::number(t1),
        &js::number(t2),
    )
}

fn has_reliable_local_musical_clash(ev: &Value) -> bool {
    js_is_truthy(ev)
        && to_number(field(ev, "confidence"), 0.0) >= 0.55
        && (to_number(field(ev, "score"), 0.5) < 0.42
            || to_number(field(ev, "harmonicSimilarity"), 0.5) < 0.4)
}

fn landing_kind(entry: &Value) -> String {
    let explicit = str_or_empty(field(entry, "landingType")).to_ascii_lowercase();
    if !explicit.is_empty() {
        return explicit;
    }
    let t_v = field(entry, "type");
    let t = if is_present(t_v) {
        str_or_empty(t_v).to_ascii_lowercase()
    } else {
        "start".to_string()
    };
    match t.as_str() {
        "pre-hook" | "hook" | "chorus" => "hook".to_string(),
        "low-density-start" => "start".to_string(),
        "intro" | "drop" | "start" => t,
        _ => {
            if str_or_empty(field(entry, "source")) == "fallback" {
                "start".to_string()
            } else {
                t
            }
        }
    }
}

fn normalize_entry(cand: &Value) -> Value {
    let lt = landing_kind(cand);
    let landing_at = to_number(
        field(cand, "landingAt"),
        to_number(
            field(field(cand, "resolvesTo"), "time"),
            to_number(field(cand, "time"), 0.0),
        ),
    );
    let play_from = to_number(
        field(cand, "playFrom"),
        to_number(field(cand, "time"), landing_at),
    );
    merge_obj(
        cand.clone(),
        vec![
            (
                "time",
                js::number(to_number(field(cand, "time"), landing_at)),
            ),
            ("playFrom", js::number(play_from)),
            ("landingAt", js::number(landing_at)),
            ("landingType", Value::String(lt)),
        ],
    )
}

fn credible_hook_evidence(cand: &Value) -> bool {
    let ev = if js_is_truthy(field(cand, "evidence")) {
        field(cand, "evidence")
    } else {
        cand
    };
    to_number(field(ev, "repeatedLineCount"), 0.0) >= 2.0
        && to_number(field(ev, "repeatedBlockCount"), 0.0) >= 2.0
        && field(ev, "sustainedEnergy") == &Value::Bool(true)
}

fn landing_time(cand: &Value) -> Option<f64> {
    for v in [
        field(cand, "landingAt"),
        field(field(cand, "resolvesTo"), "time"),
        field(cand, "time"),
        field(cand, "start"),
    ] {
        if !v.is_null() && !js::is_undefined(v) {
            let n = js_to_number(v);
            if n.is_finite() {
                return Some(n);
            }
        }
    }
    None
}

fn same_landing(a: &Value, b: &Value) -> bool {
    match (landing_time(a), landing_time(b)) {
        (Some(x), Some(y)) => (x - y).abs() < 1.5,
        _ => false,
    }
}

fn trusted_structure_hook_entries(structure: &Value) -> Vec<Value> {
    if str_or_empty(field(structure, "structureSource")) != "lyric+beat" {
        return Vec::new();
    }
    let sections: Vec<&Value> = field(structure, "sections")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|s| {
            js_is_truthy(s)
                && matches!(
                    str_or_empty(field(s, "type")).to_ascii_lowercase().as_str(),
                    "hook" | "chorus"
                )
                && to_number(field(s, "confidence"), 0.0) >= 0.65
                && credible_hook_evidence(s)
        })
        .collect();
    let entries: Vec<&Value> = field(structure, "entryCandidates")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|c| js_is_truthy(c) && str_or_empty(field(c, "role")) == "entry")
        .collect();
    let direct_hooks: Vec<Value> = entries
        .iter()
        .copied()
        .filter(|c| {
            matches!(
                str_or_empty(field(c, "type")).to_ascii_lowercase().as_str(),
                "hook" | "chorus"
            ) && landing_kind(c) == "hook"
                && to_number(field(c, "confidence"), 0.0) >= 0.65
                && credible_hook_evidence(c)
                && sections.iter().any(|s| same_landing(c, s))
        })
        .cloned()
        .collect();
    let pre_hooks: Vec<Value> = entries
        .into_iter()
        .filter(|c| {
            str_or_empty(field(c, "type")).eq_ignore_ascii_case("pre-hook")
                && landing_kind(c) == "hook"
                && to_number(field(c, "confidence"), 0.0) >= 0.65
                && js_is_truthy(field(c, "resolvesTo"))
                && matches!(
                    str_or_empty(field(field(c, "resolvesTo"), "type"))
                        .to_ascii_lowercase()
                        .as_str(),
                    "hook" | "chorus"
                )
                && direct_hooks
                    .iter()
                    .any(|h| same_landing(field(c, "resolvesTo"), h) && same_landing(c, h))
        })
        .cloned()
        .collect();
    direct_hooks.into_iter().chain(pre_hooks).collect()
}

fn natural_landing(cand: &Value) -> bool {
    if !js_is_truthy(cand)
        || str_or_empty(field(cand, "role")) != "entry"
        || str_or_empty(field(cand, "source")).eq_ignore_ascii_case("lyric")
    {
        return false;
    }
    let t = str_or_empty(field(cand, "type")).to_ascii_lowercase();
    if matches!(t.as_str(), "hook" | "chorus" | "pre-hook" | "pre-section") {
        return false;
    }
    matches!(landing_kind(cand).as_str(), "start" | "intro" | "drop")
}

fn source_landings(analysis: &Value) -> Vec<Value> {
    let structure = field(analysis, "structureMap");
    let mut out: Vec<Value> = field(structure, "entryCandidates")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|c| natural_landing(c))
        .cloned()
        .collect();
    out.extend(trusted_structure_hook_entries(structure));
    out.extend(
        field(analysis, "candidates")
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter(|c| natural_landing(c))
            .cloned(),
    );
    out
}

fn landing_options(analysis: &Value) -> Vec<Value> {
    let mut cands: Vec<Value> = source_landings(analysis)
        .into_iter()
        .map(|c| normalize_entry(&c))
        .collect();
    cands.sort_by(|a, b| {
        to_number(field(b, "confidence"), 0.0)
            .total_cmp(&to_number(field(a, "confidence"), 0.0))
            .then_with(|| {
                to_number(field(a, "time"), 0.0).total_cmp(&to_number(field(b, "time"), 0.0))
            })
    });
    let mut unique: Vec<Value> = Vec::new();
    for c in cands {
        let lt = str_or_empty(field(&c, "landingType"));
        let la = to_number(field(&c, "landingAt"), 0.0);
        if !unique.iter().any(|u| {
            str_or_empty(field(u, "landingType")) == lt
                && (to_number(field(u, "landingAt"), 0.0) - la).abs() < 1.5
        }) {
            unique.push(c);
            if unique.len() >= 6 {
                break;
            }
        }
    }
    unique
}

fn exit_source_candidates(analysis: &Value) -> Vec<Value> {
    let structure = field(analysis, "structureMap");
    let source = if field(structure, "exitCandidates")
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        field(structure, "exitCandidates")
            .as_array()
            .cloned()
            .unwrap_or_default()
    } else {
        field(analysis, "candidates")
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter(|c| js_is_truthy(c) && str_or_empty(field(c, "role")) == "exit")
            .cloned()
            .collect()
    };
    source
        .into_iter()
        .filter(|c| js_is_truthy(c) && str_or_empty(field(c, "role")) == "exit")
        .collect()
}

fn source_exits(analysis: &Value, protected_until: f64) -> Vec<Value> {
    exit_source_candidates(analysis)
        .into_iter()
        .filter(|c| to_number(field(c, "time"), 0.0) >= protected_until)
        .collect()
}

fn score_window_exit(cand: &Value) -> f64 {
    let mut score = clamp01(to_number(field(cand, "confidence"), 0.0));
    if str_or_empty(field(cand, "type")) == "release" {
        score += 0.18;
    }
    if to_number(field(cand, "energyAfter"), 0.0) < to_number(field(cand, "energyBefore"), 0.0) {
        score += 0.08;
    }
    clamp01(score - normalize_penalty(field(cand, "latePenalty")))
}

fn active_vocal_window(windows: &Value, time: f64) -> Option<&Value> {
    windows.as_array()?.iter().find(|w| {
        to_number(field(w, "start"), 0.0) + LANDING_TOLERANCE_SEC < time
            && to_number(field(w, "end"), 0.0) > time
    })
}

fn complete_clean_exit(cand: Value, vocal_windows: &Value, duration: f64) -> Value {
    let time = to_number(field(&cand, "time"), 0.0);
    let Some(active) = active_vocal_window(vocal_windows, time) else {
        return cand;
    };
    let completed_at = round_f64(to_number(field(active, "end"), 0.0), 3.0);
    let exit_ratio = if duration > 0.0 {
        round_f64(completed_at / duration, 3.0)
    } else {
        0.0
    };
    merge_obj(
        cand,
        vec![
            ("type", Value::String("vocal-end-boundary".into())),
            ("time", js::number(completed_at)),
            ("exitRatio", js::number(exit_ratio)),
        ],
    )
}

fn restore_clean_entry(cand: Value, vocal_windows: &Value) -> Value {
    let play_from = to_number(
        field(&cand, "playFrom"),
        to_number(field(&cand, "time"), 0.0),
    );
    let Some(active) = active_vocal_window(vocal_windows, play_from) else {
        return cand;
    };
    merge_obj(
        cand,
        vec![(
            "playFrom",
            js::number(round_f64(to_number(field(active, "start"), 0.0), 3.0)),
        )],
    )
}

fn exits_for_policy(exits: Vec<Value>, duration: f64, policy: &Value) -> Vec<Value> {
    let range = field(policy, "preferredExitRange")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let min_ratio = range.first().map_or(f64::NAN, |v| to_number(v, f64::NAN));
    let max_ratio = range.get(1).map_or(f64::NAN, |v| to_number(v, f64::NAN));
    if !min_ratio.is_finite() || !max_ratio.is_finite() {
        return exits;
    }
    let denom = duration.max(1.0);
    let in_range: Vec<Value> = exits
        .iter()
        .filter(|c| {
            let ratio = to_number(field(c, "time"), 0.0) / denom;
            ratio >= min_ratio && ratio <= max_ratio
        })
        .cloned()
        .collect();
    if !in_range.is_empty() {
        in_range
    } else if str_or_empty(field(policy, "route")) == "structure-mix" {
        exits
    } else {
        Vec::new()
    }
}

fn exit_options(analysis: &Value, protected_until: f64, policy: &Value) -> Vec<Value> {
    let duration = to_number(field(profile_of(analysis), "duration"), 0.0);
    let vocal_windows = field(field(analysis, "structureMap"), "vocalWindows");
    let exits = exits_for_policy(source_exits(analysis, protected_until), duration, policy);
    let mut completed: Vec<Value> =
        if str_or_empty(field(policy, "route")) == "clean-boundary-handoff" {
            exits
                .into_iter()
                .map(|c| complete_clean_exit(c, vocal_windows, duration))
                .collect()
        } else {
            exits
        };
    completed.sort_by(|a, b| {
        score_window_exit(b)
            .total_cmp(&score_window_exit(a))
            .then_with(|| {
                to_number(field(a, "time"), 0.0).total_cmp(&to_number(field(b, "time"), 0.0))
            })
    });
    completed.truncate(8);
    completed
}

fn trusted_grid(from: &Value, to: &Value, diagnostics: Option<&Value>) -> bool {
    if let Some(diag) = diagnostics
        && let Some(b) = field(diag, "beatGridTrusted").as_bool()
    {
        return b;
    }
    js_is_truthy(from)
        && js_is_truthy(to)
        && to_number(field(from, "gridStep"), 0.0) > 0.0
        && to_number(field(to, "gridStep"), 0.0) > 0.0
        && field(from, "downbeats")
            .as_array()
            .is_some_and(|a| a.len() >= 4)
        && field(to, "downbeats")
            .as_array()
            .is_some_and(|a| a.len() >= 4)
}

fn nearby_bar(profile: &Value, time: f64) -> Value {
    let mut bars: Vec<&Value> = field(profile, "bars")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .collect();
    bars.sort_by(|a, b| {
        (to_number(field(a, "start"), 0.0) - time)
            .abs()
            .total_cmp(&(to_number(field(b, "start"), 0.0) - time).abs())
    });
    bars.first()
        .map_or_else(|| make_obj(vec![]), |&v| v.clone())
}

fn groove_continuity(
    from: &Value,
    to: &Value,
    exit: &Value,
    entry: &Value,
    diagnostics: &Value,
) -> f64 {
    if !trusted_grid(from, to, Some(diagnostics)) {
        return 0.35;
    }
    let a = nearby_bar(from, to_number(field(exit, "time"), 0.0));
    let b = nearby_bar(to, to_number(field(entry, "landingAt"), 0.0));
    let diffs = [
        (to_number(field(&a, "beatStability"), 0.0) - to_number(field(&b, "beatStability"), 0.0))
            .abs(),
        (to_number(field(&a, "snapDensity"), 0.0) - to_number(field(&b, "snapDensity"), 0.0)).abs(),
        (to_number(field(&a, "bodyDensity"), 0.0) - to_number(field(&b, "bodyDensity"), 0.0)).abs(),
    ];
    round_f64(clamp01(1.0 - diffs.iter().sum::<f64>() / 3.0), 3.0)
}

fn recipe_section_entry(entry: &Value) -> Value {
    let landing_at = field(entry, "landingAt").clone();
    let resolves_to = if str_or_empty(field(entry, "landingType")) == "hook"
        && js_to_number(field(entry, "playFrom")) < js_to_number(&landing_at)
    {
        make_obj(vec![
            ("type", Value::String("hook".into())),
            ("time", landing_at.clone()),
        ])
    } else {
        field(entry, "resolvesTo").clone()
    };
    merge_obj(
        entry.clone(),
        vec![("time", landing_at), ("resolvesTo", resolves_to)],
    )
}

pub fn is_anchored_landing_diagnostic_valid(entry: &Value, window: &Value) -> Value {
    let lt = landing_kind(entry);
    if !matches!(lt.as_str(), "hook" | "intro" | "drop") {
        return Value::Bool(true);
    }
    let err_v = field(window, "landingError");
    if err_v.is_null()
        || js::is_undefined(err_v)
        || !err_v.is_number() && js::as_number(err_v).is_none()
    {
        return Value::Bool(false);
    }
    let err = js_to_number(err_v);
    Value::Bool(err.is_finite() && err.abs() <= LANDING_TOLERANCE_SEC)
}

fn transition_start_offset(window: &Value) -> f64 {
    let exp = to_number(field(window, "transitionStart"), f64::NAN);
    if exp.is_finite() {
        exp
    } else {
        to_number(field(window, "audibleStart"), 0.0)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal window planner helper mirroring JS parameters"
)]
fn rejection_reasons(
    protected_until: f64,
    source_duration: f64,
    exit: &Value,
    entry: &Value,
    recipe_cand: &Value,
    diagnostics: &Value,
    vocal_windows: &Value,
    incoming_vocal_windows: &Value,
    musical_ev: &Value,
    local_musical_ev: &Value,
) -> Vec<String> {
    let mut reasons = Vec::new();
    let window = field(recipe_cand, "window");
    let recipe = str_or_empty(field(recipe_cand, "recipe"));
    let exit_time = to_number(field(exit, "time"), 0.0);
    let mix_start = exit_time + transition_start_offset(window);
    let handoff_at = exit_time + to_number(field(window, "handoffOffset"), 0.0);
    let clean_tail = to_number(field(window, "aOnlyTailDuration"), f64::NAN);
    let outgoing_audible_end = if recipe == "clean-boundary-handoff" && clean_tail.is_finite() {
        mix_start + clean_tail
    } else {
        handoff_at
    };
    let anchored = matches!(landing_kind(entry).as_str(), "hook" | "intro" | "drop");

    if mix_start < protected_until {
        reasons.push("mix start precedes protected section".into());
    }
    if vocal_windows.as_array().is_some_and(|ws| {
        ws.iter().any(|v| {
            to_number(field(v, "end"), 0.0) > mix_start
                && to_number(field(v, "start"), 0.0) < outgoing_audible_end
        })
    }) {
        reasons.push("outgoing vocal phrase incomplete".into());
    }
    if recipe == "clean-boundary-handoff" {
        let entry_start = to_number(
            field(entry, "playFrom"),
            to_number(field(entry, "time"), 0.0),
        );
        if incoming_vocal_windows.as_array().is_some_and(|ws| {
            ws.iter().any(|v| {
                to_number(field(v, "start"), 0.0) + LANDING_TOLERANCE_SEC < entry_start
                    && to_number(field(v, "end"), 0.0) > entry_start
            })
        }) {
            reasons.push("incoming vocal phrase already active".into());
        }
    }
    if js_is_truthy(musical_ev) && to_number(field(musical_ev, "score"), 0.0) < 0.45 {
        let et = str_or_empty(field(exit, "type")).to_ascii_lowercase();
        if !matches!(et.as_str(), "release" | "outro" | "natural-tail") {
            reasons.push("musical mismatch needs release exit".into());
        } else if exit_time / source_duration.max(1.0) < 0.72 {
            reasons.push("musical mismatch needs late release".into());
        } else if to_number(field(window, "audibleOverlap"), 0.0) > 3.5 {
            reasons.push("musical mismatch needs short overlap".into());
        }
    }
    if has_reliable_local_musical_clash(local_musical_ev) {
        if recipe == "harmonic-double-drop" {
            reasons.push("local musical clash forbids harmonic double drop".into());
        } else if to_number(field(window, "audibleOverlap"), 0.0) > 3.5 {
            reasons.push("local musical clash needs short overlap".into());
        }
    }
    if anchored && field(window, "runwayAvailable") == &Value::Bool(false) {
        reasons.push("landing has no runway".into());
    }
    let err_v = field(window, "landingError");
    let err_finite =
        (err_v.is_number() || js::as_number(err_v).is_some()) && js_to_number(err_v).is_finite();
    if anchored && !err_finite {
        reasons.push("landing diagnostic unavailable".into());
    } else if anchored && is_anchored_landing_diagnostic_valid(entry, window) != Value::Bool(true) {
        reasons.push("landing error exceeds .05".into());
    }
    if landing_kind(entry) == "hook"
        && field(entry, "playFrom") == field(entry, "landingAt")
        && to_number(field(diagnostics, "relativeTempoDelta"), 0.0) > 0.15
    {
        reasons.push("direct hook has no compatible runway".into());
    }
    if handoff_at > source_duration + 0.000001 {
        reasons.push("handoff exceeds source duration".into());
    }
    if field(recipe_cand, "timeline")
        .as_array()
        .is_none_or(Vec::is_empty)
    {
        reasons.push("missing executable timeline".into());
    }
    reasons
}

fn range_distance_penalty(exit_ratio: f64, policy: &Value) -> f64 {
    let range = field(policy, "preferredExitRange")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let min_r = range.first().map_or(f64::NAN, |v| to_number(v, f64::NAN));
    let max_r = range.get(1).map_or(f64::NAN, |v| to_number(v, f64::NAN));
    if !min_r.is_finite() || !max_r.is_finite() || min_r > max_r {
        return 0.0;
    }
    let dist = if exit_ratio < min_r {
        min_r - exit_ratio
    } else if exit_ratio > max_r {
        exit_ratio - max_r
    } else {
        0.0
    };
    clamp01(dist / (max_r - min_r).max(0.04))
}

fn entry_policy_penalty(entry: &Value, policy: &Value) -> f64 {
    if str_or_empty(field(policy, "route")) != "late-contrast-rise" {
        return 0.0;
    }
    let t = str_or_empty(field(entry, "type")).to_ascii_lowercase();
    if landing_kind(entry) == "hook" && t != "pre-hook" {
        0.18
    } else {
        0.0
    }
}

fn recipe_candidate_allowed_by_route(cand: &Value, policy: &Value) -> bool {
    if field(cand, "eligible") == &Value::Bool(false) {
        return false;
    }
    let route = str_or_empty(field(policy, "route"));
    let overlap = to_number(field(field(cand, "window"), "audibleOverlap"), 0.0);
    let recipe = str_or_empty(field(cand, "recipe"));
    if route == "clean-boundary-handoff" {
        return recipe == "clean-boundary-handoff";
    }
    if route == "late-contrast-rise" {
        return matches!(
            recipe.as_str(),
            "filtered-pickup" | "echo-out" | "quick-safe-fade" | "safety-long-blend"
        ) && overlap <= 3.5;
    }
    if route == "late-contrast-release" {
        return overlap <= 6.0;
    }
    true
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal window planner helper mirroring JS parameters"
)]
fn rank_window(
    exit: Value,
    entry: Value,
    section_choice: Value,
    recipe_cand: Value,
    diagnostics: &Value,
    from_profile: &Value,
    to_profile: &Value,
    policy: &Value,
    musical_ev: &Value,
    local_musical_ev: Value,
) -> Value {
    let energy_cont = clamp01(to_number(field(diagnostics, "energyScore"), 0.0));
    let tempo_compat = clamp01(to_number(field(diagnostics, "bpmScore"), 0.0));
    let groove = groove_continuity(from_profile, to_profile, &exit, &entry, diagnostics);
    let continuity = clamp01(
        (energy_cont
            + groove
            + tempo_compat
            + clamp01(to_number(field(diagnostics, "bassScore"), 0.0)))
            / 4.0,
    );
    let supplied_er = clamp01(to_number(field(&exit, "exitRatio"), 0.0));
    let exit_ratio = if supplied_er != 0.0 {
        supplied_er
    } else {
        clamp01(
            to_number(field(&exit, "time"), 0.0)
                / to_number(field(from_profile, "duration"), 0.0).max(1.0),
        )
    };
    let late_pen = normalize_penalty(field(&exit, "latePenalty")).max(
        if str_or_empty(field(policy, "route")) == "structure-mix" && exit_ratio > 0.78 {
            0.45
        } else {
            0.0
        },
    );
    let route_pen =
        range_distance_penalty(exit_ratio, policy) + entry_policy_penalty(&entry, policy);
    let musical_adj = if js_is_truthy(musical_ev) {
        (to_number(field(musical_ev, "score"), 0.5) - 0.5) * 0.12
    } else {
        0.0
    };
    let local_adj = if js_is_truthy(&local_musical_ev) {
        ((to_number(field(&local_musical_ev, "score"), 0.5) - 0.5) * 0.16).clamp(-0.08, 0.08)
    } else {
        0.0
    };
    let raw_sel_v = field(&recipe_cand, "selectionScore");
    let raw_sel = to_number(
        if raw_sel_v.is_null() || js::is_undefined(raw_sel_v) {
            field(&recipe_cand, "score")
        } else {
            raw_sel_v
        },
        0.0,
    );
    let cap = if str_or_empty(field(&recipe_cand, "recipe")) == "tease-roll-double-drop" {
        1.7
    } else {
        1.0
    };
    let recipe_sel = raw_sel.clamp(0.0, cap);
    let win = field(&recipe_cand, "window");
    let overlap_fit = score_overlap_contract_num(
        js_to_number(field(win, "audibleOverlap")),
        js_to_number(field(field(win, "overlapContract"), "min")),
        js_to_number(field(field(win, "overlapContract"), "max")),
    );
    let score = clamp01(
        clamp01(to_number(field(&section_choice, "score"), 0.0)) * 0.34
            + recipe_sel * 0.2
            + ((clamp01(to_number(field(&exit, "confidence"), 0.0))
                + clamp01(to_number(field(&entry, "confidence"), 0.0)))
                / 2.0)
                * 0.16
            + overlap_fit * 0.12
            + continuity * 0.18
            - late_pen
            - route_pen
            + musical_adj
            + local_adj,
    );
    let exit_t = to_number(field(&exit, "time"), 0.0);
    let mix_start = round_f64(exit_t + transition_start_offset(win), 3.0);
    let handoff_at = round_f64(exit_t + to_number(field(win, "handoffOffset"), 0.0), 3.0);
    let tl = field(&recipe_cand, "timeline").clone();
    let ao = to_number(field(win, "audibleOverlap"), 0.0);
    let pr = to_number(field(win, "preRollDuration"), 0.0);

    make_obj(vec![
        ("exit", exit),
        ("entry", entry),
        ("sectionChoice", section_choice),
        ("recipeCandidate", recipe_cand),
        ("timeline", tl),
        ("mixStart", js::number(mix_start)),
        ("handoffAt", js::number(handoff_at)),
        ("audibleOverlap", js::number(ao)),
        ("preRollDuration", js::number(pr)),
        ("exitRatio", js::number(round_f64(clamp01(exit_ratio), 3.0))),
        ("energyContinuity", js::number(round_f64(energy_cont, 3.0))),
        ("grooveContinuity", js::number(groove)),
        (
            "tempoCompatibility",
            js::number(round_f64(tempo_compat, 3.0)),
        ),
        ("overlapFit", js::number(round_f64(overlap_fit, 3.0))),
        ("localMusicalEvidence", local_musical_ev),
        ("score", js::number(round_f64(score, 3.0))),
        ("rejectionReasons", Value::Array(Vec::new())),
    ])
}

fn compact_local_musical_ev(ev: &Value) -> Value {
    if !js_is_truthy(ev) {
        return Value::Null;
    }
    let scalar = |k: &str| -> Value {
        let n = to_number(field(ev, k), f64::NAN);
        if n.is_finite() {
            js::number(n)
        } else {
            Value::Null
        }
    };
    let risks: Vec<Value> = field(ev, "risks")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|r| r.is_string())
        .take(4)
        .cloned()
        .collect();
    make_obj(vec![
        ("score", scalar("score")),
        ("harmonicSimilarity", scalar("harmonicSimilarity")),
        ("keyCompatibility", scalar("keyCompatibility")),
        ("melodySimilarity", scalar("melodySimilarity")),
        ("confidence", scalar("confidence")),
        ("aWindowStart", scalar("aWindowStart")),
        ("bWindowStart", scalar("bWindowStart")),
        ("aDistance", scalar("aDistance")),
        ("bDistance", scalar("bDistance")),
        ("risks", Value::Array(risks)),
    ])
}

fn compact_window(w: &Value) -> Value {
    let exit = field(w, "exit");
    let entry = field(w, "entry");
    let rc = field(w, "recipeCandidate");
    make_obj(vec![
        (
            "exit",
            make_obj(vec![
                ("type", field(exit, "type").clone()),
                ("time", field(exit, "time").clone()),
                ("exitRatio", field(w, "exitRatio").clone()),
            ]),
        ),
        (
            "entry",
            make_obj(vec![
                ("type", field(entry, "type").clone()),
                ("source", field(entry, "source").clone()),
                ("landingType", field(entry, "landingType").clone()),
                ("landingAt", field(entry, "landingAt").clone()),
            ]),
        ),
        ("recipe", field(rc, "recipe").clone()),
        (
            "score",
            js::number(clamp01(to_number(field(w, "score"), 0.0))),
        ),
        (
            "audibleOverlap",
            js::number(to_number(field(w, "audibleOverlap"), 0.0)),
        ),
        ("mixStart", field(w, "mixStart").clone()),
        ("handoffAt", field(w, "handoffAt").clone()),
        (
            "localMusicalEvidence",
            compact_local_musical_ev(field(w, "localMusicalEvidence")),
        ),
        (
            "rejectionReasons",
            Value::Array(
                field(w, "rejectionReasons")
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            ),
        ),
    ])
}

fn terminal_rescue_policy(policy: &Value, from_profile: &Value, protected_until: f64) -> Value {
    let duration = to_number(field(from_profile, "duration"), 0.0).max(1.0);
    let pr = clamp01(protected_until / duration);
    let mut reasons: Vec<Value> = field(policy, "reasons")
        .as_array()
        .cloned()
        .unwrap_or_default();
    reasons.push(Value::String("no-valid-window".into()));
    reasons.truncate(4);
    merge_obj(
        policy.clone(),
        vec![
            ("route", Value::String("terminal-rescue".into())),
            ("compatibilityClass", Value::String("uncertain".into())),
            ("contrastDirection", Value::String("unknown".into())),
            (
                "preferredExitRange",
                Value::Array(vec![
                    js::number(0.88_f64.max(pr)),
                    js::number(0.96_f64.max(pr)),
                ]),
            ),
            ("entryPolicy", Value::String("start-or-downbeat".into())),
            ("overlapClass", Value::String("short".into())),
            ("recipe", Value::String("terminal-rescue".into())),
            ("reasons", Value::Array(reasons)),
        ],
    )
}

fn technical_failure(error_code: &str, rejected: &[Value]) -> Value {
    let entry = make_obj(vec![
        ("type", Value::String("start".into())),
        ("role", Value::String("entry".into())),
        ("source", Value::String("fallback".into())),
        ("time", Value::from(0)),
        ("playFrom", Value::from(0)),
        ("landingAt", Value::from(0)),
        ("landingType", Value::String("start".into())),
        ("confidence", js::number(0.35)),
    ]);
    let mut rej = vec![Value::String("no valid complete transition window".into())];
    if !rejected.is_empty() {
        rej.push(Value::String("structural windows rejected".into()));
    }
    make_obj(vec![
        ("exit", Value::Null),
        ("entry", entry),
        ("sectionChoice", Value::Null),
        (
            "recipeCandidate",
            make_obj(vec![
                ("recipe", Value::String("technical-failure".into())),
                ("score", Value::from(0)),
                ("timeline", Value::Array(Vec::new())),
                (
                    "window",
                    make_obj(vec![
                        ("audibleStart", Value::Null),
                        ("audibleEnd", Value::Null),
                        ("audibleOverlap", Value::Null),
                        ("preRollDuration", Value::Null),
                        ("handoffOffset", Value::Null),
                        ("runwayAvailable", Value::Bool(false)),
                        ("landingError", Value::Null),
                    ]),
                ),
            ]),
        ),
        ("timeline", Value::Array(Vec::new())),
        ("mixStart", Value::Null),
        ("handoffAt", Value::Null),
        ("audibleOverlap", Value::Null),
        ("preRollDuration", Value::Null),
        ("exitRatio", Value::Null),
        ("energyContinuity", Value::Null),
        ("grooveContinuity", Value::Null),
        ("tempoCompatibility", Value::Null),
        ("localMusicalEvidence", Value::Null),
        ("score", Value::from(0)),
        ("rejectionReasons", Value::Array(rej)),
        ("errorCode", Value::String(error_code.to_string())),
        ("technicalFailure", Value::Bool(true)),
        ("routeFallbackUsed", Value::Bool(false)),
    ])
}

fn terminal_start_after_vocal(windows: &Value, requested: f64, duration: f64) -> f64 {
    let mut candidate = requested;
    let mut list: Vec<&Value> = windows
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .collect();
    list.sort_by(|a, b| {
        to_number(field(a, "start"), 0.0).total_cmp(&to_number(field(b, "start"), 0.0))
    });
    for w in list {
        let start = to_number(field(w, "start"), f64::NAN);
        let end = to_number(field(w, "end"), f64::NAN);
        if start.is_finite() && end.is_finite() && end > candidate && start < candidate + 0.6 {
            candidate = end + 0.12;
        }
    }
    if duration - candidate >= MINIMUM_TERMINAL_OVERLAP {
        ceil_ms(candidate)
    } else {
        ceil_ms(requested)
    }
}

fn effective_source_end(profile: &Value) -> f64 {
    let duration = to_number(field(profile, "duration"), 0.0).max(0.0);
    let mut energy: Vec<(f64, f64, f64)> = field(field(profile, "windows"), "energy")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|w| {
            let s = to_number(field(w, "start"), f64::NAN);
            let e = to_number(field(w, "end"), f64::NAN);
            let v = to_number(field(w, "value"), f64::NAN);
            if s.is_finite() && e.is_finite() && v.is_finite() && e > s {
                Some((s, e, v))
            } else {
                None
            }
        })
        .collect();
    energy.sort_by(|a, b| a.0.total_cmp(&b.0));
    if energy.is_empty() || energy.last().is_none_or(|w| w.1 < duration - 0.25) {
        return duration;
    }
    let mut last_aud = energy.len() as isize - 1;
    while last_aud >= 0 && energy[last_aud as usize].2 <= 0.001 {
        last_aud -= 1;
    }
    if last_aud < 0 || last_aud as usize == energy.len() - 1 {
        return duration;
    }
    let trailing_start = energy[last_aud as usize + 1].0;
    if duration - trailing_start >= MINIMUM_TERMINAL_OVERLAP {
        floor_ms(trailing_start)
    } else {
        duration
    }
}

fn class_c_intro_trim(to_analysis: &Value, to_profile: &Value, overlap_duration: f64) -> f64 {
    let mut bars: Vec<&Value> = field(to_profile, "bars")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|b| {
            let s = field(b, "start");
            let e = field(b, "end");
            !s.is_null()
                && !e.is_null()
                && js_to_number(s).is_finite()
                && js_to_number(e).is_finite()
        })
        .collect();
    bars.sort_by(|a, b| {
        to_number(field(a, "start"), 0.0).total_cmp(&to_number(field(b, "start"), 0.0))
    });
    let current = bars.iter().find(|b| {
        to_number(field(b, "start"), 0.0) <= overlap_duration
            && to_number(field(b, "end"), 0.0) > overlap_duration
    });
    let next = bars.iter().find(|b| {
        to_number(field(b, "start"), 0.0) > overlap_duration
            && to_number(field(b, "start"), 0.0) <= overlap_duration + 1.5
    });
    let (Some(curr), Some(nxt)) = (current, next) else {
        return 0.0;
    };
    let vocals = field(field(to_analysis, "structureMap"), "vocalWindows");
    let mut vstarts: Vec<f64> = vocals
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|w| to_number(field(w, "start"), f64::NAN))
        .filter(|v| v.is_finite())
        .collect();
    vstarts.sort_by(f64::total_cmp);
    let Some(&first_vocal) = vstarts.first() else {
        return 0.0;
    };
    let next_start = to_number(field(nxt, "start"), 0.0);
    if first_vocal < next_start + 0.5 {
        return 0.0;
    }
    let energy_safe =
        to_number(field(nxt, "energy"), 0.0) >= to_number(field(curr, "energy"), 0.0) * 0.98;
    let c_body = to_number(field(curr, "bodyDensity"), 0.0);
    let c_snap = to_number(field(curr, "snapDensity"), 0.0);
    let body_lift = to_number(field(nxt, "bodyDensity"), 0.0) >= (c_body + 0.04).max(c_body * 1.5);
    let snap_lift = to_number(field(nxt, "snapDensity"), 0.0) >= (c_snap + 0.02).max(c_snap * 1.5);
    if energy_safe && (body_lift || snap_lift) {
        round_f64(next_start - overlap_duration, 3.0)
    } else {
        0.0
    }
}

fn terminal_rescue_mode(
    windows: &Value,
    mix_start: f64,
    overlap_dur: f64,
    policy: &Value,
) -> (&'static str, &'static str, &'static str) {
    let vocal_conflict = windows.as_array().is_some_and(|ws| {
        ws.iter().any(|w| {
            let s = to_number(field(w, "start"), f64::NAN);
            let e = to_number(field(w, "end"), f64::NAN);
            s.is_finite() && e.is_finite() && e > mix_start + 0.05 && s < mix_start + overlap_dur
        })
    });
    if vocal_conflict {
        return ("A", "vocal-release", "outgoing-vocal-conflict");
    }
    let has_contrast = field(policy, "reasons").as_array().is_some_and(|rs| {
        rs.iter().any(|r| {
            matches!(
                r.as_str(),
                Some(
                    "snap-rise"
                        | "snap-release"
                        | "energy-tempo-rise"
                        | "energy-tempo-release"
                        | "style-bridge-mismatch"
                )
            )
        })
    });
    if has_contrast {
        ("B", "staged-energy-bridge", "energy-contrast")
    } else {
        ("C", "limited-window-crossfade", "limited-transition-window")
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal window planner helper mirroring JS parameters"
)]
fn terminal_rescue(
    from_analysis: &Value,
    to_analysis: &Value,
    from_profile: &Value,
    to_profile: &Value,
    protected_until: f64,
    policy: &Value,
    rejected: &[Value],
    entries: &[Value],
) -> Value {
    let duration = to_number(field(from_profile, "duration"), 0.0).max(0.0);
    let source_end = effective_source_end(from_profile);
    let target_duration = to_number(field(to_profile, "duration"), 0.0).max(0.0);
    if duration.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return technical_failure("TERMINAL_RESCUE_INVALID_DURATION", rejected);
    }
    if target_duration.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return technical_failure("TERMINAL_RESCUE_INVALID_TARGET_DURATION", rejected);
    }
    if target_duration < MINIMUM_TERMINAL_OVERLAP - 0.000001 {
        return technical_failure("TERMINAL_RESCUE_INSUFFICIENT_TARGET_RUNWAY", rejected);
    }
    if source_end - protected_until < MINIMUM_TERMINAL_OVERLAP - 0.000001 {
        return technical_failure(
            "TERMINAL_RESCUE_INSUFFICIENT_POST_PROTECTION_RUNWAY",
            rejected,
        );
    }

    let range = field(policy, "preferredExitRange")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let min_r = range.first().map_or(f64::NAN, js_to_number);
    let max_r = range.get(1).map_or(f64::NAN, js_to_number);
    let mut range_exits: Vec<Value> = source_exits(from_analysis, protected_until)
        .into_iter()
        .filter(|c| {
            let t = to_number(field(c, "time"), f64::NAN);
            let ratio = t / duration.max(1.0);
            t.is_finite()
                && ratio >= min_r
                && ratio <= max_r
                && source_end - t >= MINIMUM_TERMINAL_OVERLAP - 0.000001
        })
        .collect();
    range_exits.sort_by(|a, b| {
        to_number(field(b, "time"), 0.0).total_cmp(&to_number(field(a, "time"), 0.0))
    });
    let selected_exit = range_exits.into_iter().next();

    let preferred_start = match &selected_exit {
        Some(se) => to_number(field(se, "time"), 0.0),
        None => protected_until.max((source_end - 3.6).min(duration * 0.92)),
    };
    let req_mix_start = match &selected_exit {
        Some(se) => ceil_ms(protected_until.max(to_number(field(se, "time"), 0.0))),
        None => ceil_ms(
            protected_until.max((source_end - MINIMUM_TERMINAL_OVERLAP).min(preferred_start)),
        ),
    };
    let vocal_windows = field(field(from_analysis, "structureMap"), "vocalWindows");
    let safe_mix_start = terminal_start_after_vocal(vocal_windows, req_mix_start, duration);
    let safe_overlap_dur = floor_ms(
        (source_end - safe_mix_start)
            .min(target_duration)
            .clamp(0.0, 3.4),
    );
    let (rescue_class, variant, rescue_reason) =
        terminal_rescue_mode(vocal_windows, safe_mix_start, safe_overlap_dur, policy);

    let vocal_bed_lead = round_f64((safe_mix_start - req_mix_start).max(0.0), 3.0);
    let use_vocal_bed = rescue_class == "C"
        && vocal_bed_lead >= 0.5
        && source_end - req_mix_start >= 4.6
        && target_duration >= 4.6;
    let mix_start = if use_vocal_bed {
        req_mix_start
    } else {
        safe_mix_start
    };
    let overlap_dur = floor_ms(
        (source_end - mix_start)
            .min(target_duration)
            .min(if use_vocal_bed { 5.8 } else { 3.4 })
            .max(0.0),
    );
    let a_fade_at = if use_vocal_bed { vocal_bed_lead } else { 0.0 };
    let landing_offset = round_f64((overlap_dur * 0.72).min(overlap_dur - 0.35).max(1.65), 3.0);
    let fallback_intro_trim = if rescue_class == "C" && !use_vocal_bed {
        class_c_intro_trim(to_analysis, to_profile, overlap_dur)
    } else {
        0.0
    };
    let trusted_entry = entries.iter().find(|c| {
        matches!(landing_kind(c).as_str(), "hook" | "drop")
            && to_number(field(c, "confidence"), 0.0) >= 0.6
            && to_number(field(c, "landingAt"), 0.0) >= landing_offset
            && to_number(field(c, "landingAt"), 0.0) + overlap_dur - landing_offset
                <= target_duration
    });
    let req_landing = trusted_entry.map_or(landing_offset + fallback_intro_trim, |c| {
        to_number(field(c, "landingAt"), 0.0)
    });
    let b_start = round_f64((req_landing - landing_offset).max(0.0), 3.0);
    let actual_landing = round_f64(b_start + landing_offset, 3.0);
    let entry = match trusted_entry {
        Some(te) => merge_obj(
            te.clone(),
            vec![
                ("playFrom", js::number(b_start)),
                ("landingAt", js::number(req_landing)),
            ],
        ),
        None => make_obj(vec![
            ("type", Value::String("start".into())),
            ("role", Value::String("entry".into())),
            ("source", Value::String("fallback".into())),
            ("time", Value::from(0)),
            ("playFrom", js::number(b_start)),
            ("landingAt", js::number(actual_landing)),
            ("landingType", Value::String("start".into())),
            ("confidence", js::number(0.35)),
        ]),
    };

    let play = make_obj(vec![
        ("t", Value::from(0)),
        ("deck", Value::String("B".into())),
        ("op", Value::String("play".into())),
        ("at", js::number(b_start)),
        ("volume", Value::from(0)),
    ]);
    let handoff = make_obj(vec![
        ("t", js::number(overlap_dur)),
        ("deck", Value::String("B".into())),
        ("op", Value::String("handoff".into())),
    ]);
    let (a_fade_dur, b_rise_at, b_rise_dur, timeline) = if rescue_class == "A" {
        let brd = js::math_round(landing_offset.max(0.8) * 1000.0);
        let tl = vec![
            play.clone(),
            make_obj(vec![
                ("t", js::number(a_fade_at)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(0)),
                ("duration", js::number(brd)),
                ("curve", Value::String("equal-power-out".into())),
            ]),
            make_obj(vec![
                ("t", Value::from(0)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(1)),
                ("duration", js::number(brd)),
                ("curve", Value::String("equal-power-in".into())),
            ]),
            handoff.clone(),
        ];
        (brd, 0.0, brd, tl)
    } else if rescue_class == "B" {
        let afd = js::math_round(overlap_dur * 1000.0);
        let bra = round_f64((landing_offset * 0.14).min(0.35), 3.0);
        let brd = js::math_round((landing_offset - bra).max(0.8) * 1000.0);
        let stage_at = round_f64((landing_offset * 0.16).min(0.35), 3.0);
        let final_at = round_f64((stage_at + 0.9).max(overlap_dur * 0.5), 3.0);
        let stage_dur = js::math_round((final_at - stage_at).max(0.2) * 1000.0);
        let final_dur = js::math_round((overlap_dur - final_at).max(0.2) * 1000.0);
        let tl = vec![
            play.clone(),
            make_obj(vec![
                ("t", Value::from(0)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.25)),
                ("duration", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", Value::from(0)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("highpass".into())),
                ("value", Value::from(900)),
                ("duration", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", Value::from(0)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.82)),
                ("duration", js::number(js::math_round(overlap_dur * 1000.0))),
            ]),
            make_obj(vec![
                ("t", js::number(a_fade_at)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(0)),
                ("duration", js::number(afd)),
                ("curve", Value::String("equal-power-out".into())),
            ]),
            make_obj(vec![
                ("t", js::number(bra)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(1)),
                ("duration", js::number(brd)),
                ("curve", Value::String("equal-power-in".into())),
            ]),
            make_obj(vec![
                ("t", js::number(stage_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("highpass".into())),
                ("value", Value::from(450)),
                ("duration", js::number(stage_dur)),
            ]),
            make_obj(vec![
                ("t", js::number(stage_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.55)),
                ("duration", js::number(stage_dur)),
            ]),
            make_obj(vec![
                ("t", js::number(final_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("none".into())),
                ("value", Value::from(0)),
                ("duration", js::number(final_dur)),
            ]),
            make_obj(vec![
                ("t", js::number(final_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", Value::from(1)),
                ("duration", js::number(final_dur)),
            ]),
            handoff.clone(),
        ];
        (afd, bra, brd, tl)
    } else {
        let afd = js::math_round((overlap_dur - a_fade_at).max(0.2) * 1000.0);
        let brd = js::math_round(landing_offset * 1000.0);
        let tl = vec![
            play.clone(),
            make_obj(vec![
                ("t", js::number(a_fade_at)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(0)),
                ("duration", js::number(afd)),
                ("curve", Value::String("equal-power-out".into())),
            ]),
            make_obj(vec![
                ("t", Value::from(0)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(1)),
                ("duration", js::number(brd)),
                ("curve", Value::String("equal-power-in".into())),
            ]),
            handoff.clone(),
        ];
        (afd, 0.0, brd, tl)
    };

    let fallback_tl = vec![
        play,
        make_obj(vec![
            ("t", js::number(a_fade_at)),
            ("deck", Value::String("A".into())),
            ("op", Value::String("volume".into())),
            ("value", Value::from(0)),
            ("duration", js::number(a_fade_dur)),
            ("curve", Value::String("equal-power-out".into())),
        ]),
        make_obj(vec![
            ("t", js::number(b_rise_at)),
            ("deck", Value::String("B".into())),
            ("op", Value::String("volume".into())),
            ("value", Value::from(1)),
            ("duration", js::number(b_rise_dur)),
            ("curve", Value::String("equal-power-in".into())),
        ]),
        handoff,
    ];
    let audible_start =
        b_rise_at + (b_rise_dur / 1000.0) * (0.08_f64.asin() / (std::f64::consts::PI / 2.0));
    let audible_end =
        a_fade_at + (a_fade_dur / 1000.0) * (0.08_f64.acos() / (std::f64::consts::PI / 2.0));
    let audible_overlap = round_f64((audible_end - audible_start).max(0.0), 3.0);
    let exit = match selected_exit {
        Some(se) => merge_obj(se, vec![("time", js::number(mix_start))]),
        None => make_obj(vec![
            ("type", Value::String("terminal-boundary".into())),
            ("role", Value::String("exit".into())),
            ("source", Value::String("fallback".into())),
            ("time", js::number(mix_start)),
        ]),
    };
    let mut rej = vec![Value::String("no valid complete transition window".into())];
    if !rejected.is_empty() {
        rej.push(Value::String("structural windows rejected".into()));
    }
    let local_mus = local_musical_evidence_for(from_analysis, to_analysis, &exit, &entry);
    make_obj(vec![
        ("exit", exit),
        ("entry", entry),
        ("sectionChoice", Value::Null),
        (
            "recipeCandidate",
            make_obj(vec![
                ("recipe", Value::String("terminal-rescue".into())),
                ("variant", Value::String(variant.into())),
                ("rescueClass", Value::String(rescue_class.into())),
                ("rescueReason", Value::String(rescue_reason.into())),
                ("score", Value::from(0)),
                ("timeline", Value::Array(timeline.clone())),
                ("fallbackTimeline", Value::Array(fallback_tl)),
                (
                    "window",
                    make_obj(vec![
                        ("audibleStart", Value::from(0)),
                        ("audibleEnd", js::number(round_f64(audible_end, 3.0))),
                        ("audibleOverlap", js::number(audible_overlap)),
                        ("preRollDuration", js::number(round_f64(audible_start, 3.0))),
                        ("handoffOffset", js::number(overlap_dur)),
                        ("runwayAvailable", Value::Bool(true)),
                        (
                            "landingError",
                            js::number(round_f64(actual_landing - req_landing, 3.0)),
                        ),
                    ]),
                ),
            ]),
        ),
        ("timeline", Value::Array(timeline)),
        ("rescueClass", Value::String(rescue_class.into())),
        ("rescueReason", Value::String(rescue_reason.into())),
        ("effectiveSourceEnd", js::number(source_end)),
        ("mixStart", js::number(mix_start)),
        (
            "handoffAt",
            js::number(round_f64(mix_start + overlap_dur, 3.0)),
        ),
        ("audibleOverlap", js::number(audible_overlap)),
        ("preRollDuration", js::number(round_f64(audible_start, 3.0))),
        (
            "exitRatio",
            js::number(round_f64(mix_start / duration.max(1.0), 3.0)),
        ),
        ("energyContinuity", js::number(0.35)),
        ("grooveContinuity", js::number(0.35)),
        ("tempoCompatibility", Value::from(0)),
        ("localMusicalEvidence", local_mus),
        ("score", Value::from(0)),
        ("rejectionReasons", Value::Array(rej)),
        ("routeFallbackUsed", Value::Bool(true)),
    ])
}

fn evidence_for_time(records: &Value, time: f64) -> Option<&Value> {
    records.as_array()?.iter().find(|r| {
        let rt = field(r, "time");
        !rt.is_null()
            && !js::is_undefined(rt)
            && js_to_number(rt).is_finite()
            && (js_to_number(rt) - time).abs() <= LANDING_TOLERANCE_SEC
    })
}

fn overlaps_window(windows: &Value, start: f64, end: f64) -> bool {
    windows.as_array().is_some_and(|ws| {
        ws.iter().any(|w| {
            let ws_t = to_number(field(w, "start"), f64::NAN);
            let we_t = to_number(field(w, "end"), f64::NAN);
            we_t > start && ws_t < end
        })
    })
}

fn cadence_policy(protected_until: f64, duration: f64) -> Value {
    make_obj(vec![
        ("route", Value::String("clean-boundary-handoff".into())),
        ("compatibilityClass", Value::String("conservative".into())),
        ("contrastDirection", Value::String("unknown".into())),
        (
            "preferredExitRange",
            Value::Array(vec![
                js::number(clamp01(protected_until / duration.max(1.0))),
                Value::from(1),
            ]),
        ),
        ("entryPolicy", Value::String("natural-entry".into())),
        ("overlapClass", Value::String("none".into())),
        ("recipe", Value::String("clean-boundary-handoff".into())),
        (
            "reasons",
            Value::Array(vec![Value::String("cadence-evidence-verified".into())]),
        ),
    ])
}

fn strict_fallback_policy(reasons: &[String]) -> Value {
    let mut set = IndexSet::new();
    for r in reasons {
        set.insert(r.clone());
        if set.len() >= 4 {
            break;
        }
    }
    make_obj(vec![
        ("route", Value::String("cadence-fallback".into())),
        ("compatibilityClass", Value::String("conservative".into())),
        ("contrastDirection", Value::String("unknown".into())),
        (
            "preferredExitRange",
            Value::Array(vec![js::number(0.8), Value::from(1)]),
        ),
        ("entryPolicy", Value::String("source-zero".into())),
        ("overlapClass", Value::String("short".into())),
        ("recipe", Value::String("end-of-track-crossfade".into())),
        (
            "reasons",
            Value::Array(set.into_iter().map(Value::String).collect()),
        ),
    ])
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal window planner helper mirroring JS parameters"
)]
fn cadence_complete_result(
    from_analysis: &Value,
    to_analysis: &Value,
    from_profile: &Value,
    to_profile: &Value,
    protected_until: f64,
    exits: &[Value],
    entries: &[Value],
    decisions: &[(Value, Value)],
    recent_recipes: &[String],
) -> Option<(Value, Value)> {
    let mut accepted: Vec<&(Value, Value)> = decisions
        .iter()
        .filter(|(_, res)| field(res, "eligible") == &Value::Bool(true))
        .collect();
    accepted.sort_by(|a, b| {
        to_number(field(&a.0, "time"), 0.0).total_cmp(&to_number(field(&b.0, "time"), 0.0))
    });
    let entry = entries.iter().find(|c| {
        matches!(landing_kind(c).as_str(), "start" | "intro" | "drop")
            && to_number(field(c, "confidence"), 0.0) >= 0.65
    })?;
    let recent_val = Value::Array(recent_recipes.iter().cloned().map(Value::String).collect());

    for (exit_base, res) in accepted {
        let conf = to_number(field(exit_base, "confidence"), 1.0)
            .min(to_number(field(res, "confidence"), 0.0));
        let exit = merge_obj(
            exit_base.clone(),
            vec![
                ("type", Value::String("cadence-boundary".into())),
                ("originalType", field(exit_base, "type").clone()),
                ("confidence", js::number(conf)),
            ],
        );
        let from_dur = to_number(field(from_profile, "duration"), 0.0);
        let policy = cadence_policy(protected_until, from_dur);
        let scored = score_candidate_pair_fn(
            &exit,
            entry,
            from_analysis,
            to_analysis,
            &score_window_exit,
            exits,
        );
        let section_choice = merge_obj(
            scored.clone(),
            vec![
                (
                    "score",
                    js::number(clamp01(to_number(field(&scored, "score"), 0.0))),
                ),
                ("entry", recipe_section_entry(entry)),
            ],
        );
        let recipe_plan = plan_recipe_candidates(
            from_profile,
            to_profile,
            &make_obj(vec![
                ("sectionChoice", section_choice.clone()),
                ("routePolicy", policy.clone()),
                ("recentRecipes", recent_val.clone()),
            ]),
        );
        let recipe_cand = field(&recipe_plan, "candidates")
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|c| {
                        str_or_empty(field(c, "recipe")) == "clean-boundary-handoff"
                            && field(c, "eligible") != &Value::Bool(false)
                    })
                    .cloned()
            });
        let Some(rc) = recipe_cand else {
            continue;
        };
        let local_mus = local_musical_evidence_for(from_analysis, to_analysis, &exit, entry);
        let mut chosen = rank_window(
            exit,
            entry.clone(),
            section_choice,
            rc,
            field(&recipe_plan, "diagnostics"),
            from_profile,
            to_profile,
            &policy,
            &musical_evidence_for(from_analysis, to_analysis),
            local_mus,
        );
        let cf = make_obj(vec![
            ("mode", Value::String("cadence-complete".into())),
            ("confidence", field(res, "confidence").clone()),
            ("reasons", Value::Array(Vec::new())),
            ("crossfadeDuration", Value::from(0)),
            ("audibleEnd", Value::Null),
            ("containerEnd", js::number(from_dur)),
            (
                "bSourceAt",
                js::number(to_number(
                    field(entry, "playFrom"),
                    to_number(field(entry, "time"), 0.0),
                )),
            ),
        ]);
        chosen = merge_obj(
            chosen,
            vec![
                ("cadenceFallback", cf),
                ("routeFallbackUsed", Value::Bool(false)),
                ("policy", policy.clone()),
            ],
        );
        return Some((chosen, policy));
    }
    None
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal window planner helper mirroring JS parameters"
)]
fn trusted_full_outro_intro(
    from_analysis: &Value,
    to_analysis: &Value,
    from_profile: &Value,
    to_profile: &Value,
    protected_until: f64,
    exits: &[Value],
    entries: &[Value],
    cadence_reasons: &[String],
    tail_evidence: &Value,
) -> Option<(Value, Value)> {
    let source_dur = to_number(field(from_profile, "duration"), 0.0).max(0.0);
    let target_dur = to_number(field(to_profile, "duration"), 0.0).max(0.0);
    let measured_end = to_number(field(tail_evidence, "audibleEnd"), f64::NAN);
    let audible_end = if measured_end.is_finite() {
        measured_end.min(source_dur).max(0.0)
    } else {
        source_dur
    };
    let mut out_cands: Vec<&Value> = exits
        .iter()
        .filter(|c| {
            matches!(
                str_or_empty(field(c, "type")).to_ascii_lowercase().as_str(),
                "outro" | "natural-tail"
            ) && to_number(field(c, "confidence"), 0.0) >= 0.65
                && to_number(field(c, "time"), 0.0) >= protected_until
        })
        .collect();
    out_cands.sort_by(|a, b| {
        to_number(field(a, "time"), 0.0).total_cmp(&to_number(field(b, "time"), 0.0))
    });
    let outgoing = out_cands.first().copied()?;
    let incoming = entries.iter().find(|c| {
        let pf = to_number(field(c, "playFrom"), to_number(field(c, "time"), 0.0));
        let la = to_number(field(c, "landingAt"), to_number(field(c, "time"), 0.0));
        str_or_empty(field(c, "type")).eq_ignore_ascii_case("intro")
            && to_number(field(c, "confidence"), 0.0) >= 0.65
            && pf.abs() <= 0.001
            && (0.8..=6.0).contains(&la)
            && la <= target_dur
    })?;

    let intro_dur = to_number(
        field(incoming, "landingAt"),
        to_number(field(incoming, "time"), 0.0),
    );
    let mix_start = round_f64(audible_end - intro_dur, 3.0);
    if mix_start < to_number(field(outgoing, "time"), 0.0) || mix_start < protected_until {
        return None;
    }
    let out_vocals = field(field(from_analysis, "structureMap"), "vocalWindows");
    let in_vocals = field(field(to_analysis, "structureMap"), "vocalWindows");
    if overlaps_window(out_vocals, mix_start, audible_end)
        || overlaps_window(in_vocals, 0.0, intro_dur)
    {
        return None;
    }

    let fade_ms = js::math_round(intro_dur * 1000.0);
    let timeline = vec![
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("B".into())),
            ("op", Value::String("play".into())),
            ("at", Value::from(0)),
            ("volume", Value::from(0)),
        ]),
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("A".into())),
            ("op", Value::String("volume".into())),
            ("value", Value::from(0)),
            ("duration", js::number(fade_ms)),
            ("curve", Value::String("equal-power-out".into())),
        ]),
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("B".into())),
            ("op", Value::String("volume".into())),
            ("value", Value::from(1)),
            ("duration", js::number(fade_ms)),
            ("curve", Value::String("equal-power-in".into())),
        ]),
        make_obj(vec![
            ("t", js::number(intro_dur)),
            ("deck", Value::String("B".into())),
            ("op", Value::String("handoff".into())),
        ]),
    ];
    let policy = merge_obj(
        strict_fallback_policy(cadence_reasons),
        vec![
            ("entryPolicy", Value::String("full-intro".into())),
            ("overlapClass", Value::String("medium".into())),
            ("recipe", Value::String("intro-outro-long-blend".into())),
        ],
    );
    let entry = merge_obj(incoming.clone(), vec![("playFrom", Value::from(0))]);
    let reasons_arr: Vec<Value> = cadence_reasons
        .iter()
        .take(4)
        .cloned()
        .map(Value::String)
        .collect();
    let chosen = make_obj(vec![
        (
            "exit",
            merge_obj(outgoing.clone(), vec![("time", js::number(mix_start))]),
        ),
        ("entry", entry),
        ("sectionChoice", Value::Null),
        (
            "recipeCandidate",
            make_obj(vec![
                ("recipe", Value::String("intro-outro-long-blend".into())),
                ("score", Value::from(0)),
                ("timeline", Value::Array(timeline.clone())),
                (
                    "window",
                    make_obj(vec![
                        ("audibleStart", Value::from(0)),
                        ("audibleEnd", js::number(intro_dur)),
                        ("audibleOverlap", js::number(intro_dur)),
                        ("preRollDuration", Value::from(0)),
                        ("handoffOffset", js::number(intro_dur)),
                        ("runwayAvailable", Value::Bool(true)),
                        ("landingError", Value::from(0)),
                        (
                            "overlapContract",
                            make_obj(vec![("min", Value::from(5)), ("max", Value::from(9))]),
                        ),
                    ]),
                ),
            ]),
        ),
        ("timeline", Value::Array(timeline)),
        ("effectiveSourceEnd", js::number(audible_end)),
        ("mixStart", js::number(mix_start)),
        ("handoffAt", js::number(audible_end)),
        ("audibleOverlap", js::number(intro_dur)),
        ("preRollDuration", Value::from(0)),
        (
            "exitRatio",
            js::number(round_f64(mix_start / source_dur.max(1.0), 3.0)),
        ),
        ("energyContinuity", js::number(0.5)),
        ("grooveContinuity", js::number(0.5)),
        ("tempoCompatibility", js::number(0.5)),
        ("score", Value::from(0)),
        ("rejectionReasons", Value::Array(reasons_arr.clone())),
        ("routeFallbackUsed", Value::Bool(true)),
        (
            "cadenceFallback",
            make_obj(vec![
                ("mode", Value::String("full-outro-intro".into())),
                (
                    "confidence",
                    js::number(
                        to_number(field(outgoing, "confidence"), 0.0)
                            .min(to_number(field(incoming, "confidence"), 0.0)),
                    ),
                ),
                ("reasons", Value::Array(reasons_arr)),
                ("crossfadeDuration", js::number(intro_dur)),
                ("audibleEnd", js::number(audible_end)),
                ("containerEnd", js::number(source_dur)),
                ("bSourceAt", Value::from(0)),
            ]),
        ),
        ("policy", policy.clone()),
    ]);
    Some((chosen, policy))
}

fn end_of_track_crossfade(
    from_profile: &Value,
    to_profile: &Value,
    cadence_reasons: &[String],
    tail_evidence: &Value,
) -> (Value, Value) {
    let source_dur = to_number(field(from_profile, "duration"), 0.0).max(0.0);
    let target_dur = to_number(field(to_profile, "duration"), 0.0).max(0.0);
    let measured_end = to_number(field(tail_evidence, "audibleEnd"), f64::NAN);
    let audible_end = if measured_end.is_finite() {
        measured_end.min(source_dur).max(0.0)
    } else {
        source_dur
    };
    let fade_sec = js_to_number(&choose_end_crossfade_duration(&make_obj(vec![
        ("fromAvailable", js::number(audible_end)),
        ("toDuration", js::number(target_dur)),
        (
            "requestedDuration",
            field(tail_evidence, "requestedDuration").clone(),
        ),
        (
            "fromVocalState",
            field(tail_evidence, "fromVocalState").clone(),
        ),
        ("toVocalState", field(tail_evidence, "toVocalState").clone()),
    ])));
    let b_pre_roll = round_f64(
        to_number(field(tail_evidence, "toAudibleStart"), 0.0)
            .min(target_dur)
            .clamp(0.0, 5.0),
        3.0,
    );
    let mix_start = round_f64((audible_end - fade_sec).max(0.0), 3.0);
    let fade_ms = js::math_round(fade_sec * 1000.0);
    let b_play_at = if b_pre_roll > 0.0 { -b_pre_roll } else { 0.0 };
    let timeline = vec![
        make_obj(vec![
            ("t", js::number(b_play_at)),
            ("deck", Value::String("B".into())),
            ("op", Value::String("play".into())),
            ("at", Value::from(0)),
            ("volume", Value::from(0)),
        ]),
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("A".into())),
            ("op", Value::String("volume".into())),
            ("value", Value::from(0)),
            ("duration", js::number(fade_ms)),
            ("curve", Value::String("equal-power-out".into())),
        ]),
        make_obj(vec![
            ("t", Value::from(0)),
            ("deck", Value::String("B".into())),
            ("op", Value::String("volume".into())),
            ("value", Value::from(1)),
            ("duration", js::number(fade_ms)),
            ("curve", Value::String("equal-power-in".into())),
        ]),
        make_obj(vec![
            ("t", js::number(fade_sec)),
            ("deck", Value::String("B".into())),
            ("op", Value::String("handoff".into())),
        ]),
    ];
    let mut reason_set = IndexSet::new();
    for r in cadence_reasons {
        reason_set.insert(r.clone());
    }
    reason_set.insert("outro-or-intro-untrusted".into());
    let reasons: Vec<String> = reason_set.into_iter().take(4).collect();
    let policy = strict_fallback_policy(&reasons);
    let reasons_val: Vec<Value> = reasons.into_iter().map(Value::String).collect();
    let exit = make_obj(vec![
        ("type", Value::String("terminal-boundary".into())),
        ("role", Value::String("exit".into())),
        ("source", Value::String("fallback".into())),
        ("time", js::number(mix_start)),
        ("confidence", Value::from(1)),
    ]);
    let entry = make_obj(vec![
        ("type", Value::String("start".into())),
        ("role", Value::String("entry".into())),
        ("source", Value::String("fallback".into())),
        ("time", Value::from(0)),
        ("playFrom", Value::from(0)),
        ("landingAt", Value::from(0)),
        ("landingType", Value::String("start".into())),
        ("confidence", Value::from(1)),
    ]);
    let chosen = make_obj(vec![
        ("exit", exit),
        ("entry", entry),
        ("sectionChoice", Value::Null),
        (
            "recipeCandidate",
            make_obj(vec![
                ("recipe", Value::String("end-of-track-crossfade".into())),
                ("score", Value::from(0)),
                ("timeline", Value::Array(timeline.clone())),
                (
                    "window",
                    make_obj(vec![
                        ("audibleStart", Value::from(0)),
                        ("audibleEnd", js::number(fade_sec)),
                        ("audibleOverlap", js::number(fade_sec)),
                        ("preRollDuration", js::number(b_pre_roll)),
                        ("handoffOffset", js::number(fade_sec)),
                        ("runwayAvailable", Value::Bool(fade_sec > 0.0)),
                        ("landingError", Value::from(0)),
                        (
                            "overlapContract",
                            make_obj(vec![("min", js::number(0.1)), ("max", Value::from(3))]),
                        ),
                    ]),
                ),
            ]),
        ),
        ("timeline", Value::Array(timeline)),
        ("effectiveSourceEnd", js::number(audible_end)),
        ("mixStart", js::number(mix_start)),
        ("handoffAt", js::number(audible_end)),
        ("audibleOverlap", js::number(fade_sec)),
        ("preRollDuration", js::number(b_pre_roll)),
        (
            "exitRatio",
            js::number(round_f64(mix_start / source_dur.max(1.0), 3.0)),
        ),
        ("energyContinuity", js::number(0.5)),
        ("grooveContinuity", js::number(0.5)),
        ("tempoCompatibility", js::number(0.5)),
        ("score", Value::from(0)),
        ("rejectionReasons", Value::Array(reasons_val.clone())),
        ("routeFallbackUsed", Value::Bool(true)),
        (
            "cadenceFallback",
            make_obj(vec![
                ("mode", Value::String("end-of-track-crossfade".into())),
                ("confidence", Value::from(1)),
                ("reasons", Value::Array(reasons_val)),
                ("crossfadeDuration", js::number(fade_sec)),
                ("audibleEnd", js::number(audible_end)),
                ("containerEnd", js::number(source_dur)),
                ("bSourceAt", Value::from(0)),
                ("bPreRollDuration", js::number(b_pre_roll)),
            ]),
        ),
        ("policy", policy.clone()),
    ]);
    (chosen, policy)
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal window planner helper mirroring JS parameters"
)]
fn choose_cadence_fallback_window(
    from_analysis: &Value,
    to_analysis: &Value,
    opts: &Value,
    from_profile: &Value,
    to_profile: &Value,
    protected_until: f64,
    source_exits_vec: &[Value],
    entries: &[Value],
    recent_recipes: &[String],
) -> Value {
    let boundary_ev = field(opts, "boundaryEvidence");
    let vocal_wins = field(field(from_analysis, "structureMap"), "vocalWindows");
    let decisions: Vec<(Value, Value)> = source_exits_vec
        .iter()
        .map(|exit| {
            let et = to_number(field(exit, "time"), 0.0);
            let ev = evidence_for_time(boundary_ev, et)
                .cloned()
                .unwrap_or_else(|| make_obj(vec![]));
            let timed_vocal = overlaps_window(
                vocal_wins,
                et - LANDING_TOLERANCE_SEC,
                et + LANDING_TOLERANCE_SEC,
            );
            let res = evaluate_cadence_boundary(
                &ev,
                &make_obj(vec![("timedVocalSection", Value::Bool(timed_vocal))]),
            );
            (exit.clone(), res)
        })
        .collect();
    let cadence_rejected: Vec<Value> = decisions
        .iter()
        .filter(|(_, res)| field(res, "eligible") != &Value::Bool(true))
        .map(|(ex, res)| {
            let rs: Vec<Value> = field(res, "reasons")
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .take(4)
                .cloned()
                .collect();
            make_obj(vec![
                ("time", js::number(to_number(field(ex, "time"), 0.0))),
                ("reasons", Value::Array(rs)),
            ])
        })
        .collect();
    let mut reason_set = IndexSet::new();
    for item in &cadence_rejected {
        for r in field(item, "reasons")
            .as_array()
            .map_or(&[][..], Vec::as_slice)
        {
            if let Some(s) = r.as_str() {
                reason_set.insert(s.to_string());
                if reason_set.len() >= 4 {
                    break;
                }
            }
        }
        if reason_set.len() >= 4 {
            break;
        }
    }
    let cadence_reasons: Vec<String> = reason_set.into_iter().collect();
    let tail_ev = field(opts, "tailEvidence");
    let (chosen, policy) = cadence_complete_result(
        from_analysis,
        to_analysis,
        from_profile,
        to_profile,
        protected_until,
        source_exits_vec,
        entries,
        &decisions,
        recent_recipes,
    )
    .or_else(|| {
        trusted_full_outro_intro(
            from_analysis,
            to_analysis,
            from_profile,
            to_profile,
            protected_until,
            source_exits_vec,
            entries,
            &cadence_reasons,
            tail_ev,
        )
    })
    .unwrap_or_else(|| end_of_track_crossfade(from_profile, to_profile, &cadence_reasons, tail_ev));

    let mode = field(field(&chosen, "cadenceFallback"), "mode").clone();
    make_obj(vec![
        ("chosen", chosen),
        ("candidates", Value::Array(Vec::new())),
        ("rejected", Value::Array(Vec::new())),
        (
            "diagnostics",
            make_obj(vec![
                ("protectedUntil", js::number(protected_until)),
                (
                    "sourceExitCount",
                    Value::from(exit_source_candidates(from_analysis).len() as u64),
                ),
                (
                    "sourceLandingCount",
                    Value::from(source_landings(to_analysis).len() as u64),
                ),
                (
                    "consideredExitCount",
                    Value::from(source_exits_vec.len() as u64),
                ),
                ("consideredLandingCount", Value::from(entries.len() as u64)),
                ("cadenceRejected", Value::Array(cadence_rejected)),
                ("cadenceFallbackMode", mode),
            ]),
        ),
        ("policy", policy),
    ])
}

fn representative_relationship_risks(
    from_analysis: &Value,
    to_analysis: &Value,
    exits: &[Value],
    entries: &[Value],
) -> Vec<String> {
    let mut sorted_exits: Vec<&Value> = exits.iter().collect();
    sorted_exits.sort_by(|a, b| {
        score_window_exit(b)
            .total_cmp(&score_window_exit(a))
            .then_with(|| {
                to_number(field(a, "time"), 0.0).total_cmp(&to_number(field(b, "time"), 0.0))
            })
    });
    let (Some(&exit), Some(entry)) = (sorted_exits.first(), entries.first()) else {
        return Vec::new();
    };
    let scored = score_candidate_pair_fn(
        exit,
        entry,
        from_analysis,
        to_analysis,
        &score_window_exit,
        exits,
    );
    let mut set = IndexSet::new();
    for r in field(field(&scored, "evaluation"), "risks")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
    {
        if let Some(s) = r.as_str()
            && !s.is_empty()
        {
            set.insert(s.to_string());
            if set.len() >= 4 {
                break;
            }
        }
    }
    set.into_iter().collect()
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal window planner helper mirroring JS parameters"
)]
fn positive_overlap_evidence(
    from_profile: &Value,
    to_analysis: &Value,
    to_profile: &Value,
    protected_until: f64,
    exits: &[Value],
    entries: &[Value],
    risks: &[String],
    musical_ev: &Value,
) -> Value {
    let mut reasons = Vec::new();
    if !js_is_truthy(musical_ev) || to_number(field(musical_ev, "score"), 0.0) < 0.72 {
        reasons.push("musical-evidence");
    }
    if js_is_truthy(musical_ev)
        && field(musical_ev, "risks")
            .as_array()
            .is_some_and(|a| !a.is_empty())
    {
        reasons.push("musical-risk");
    }
    if risks.iter().any(|r| {
        matches!(
            r.as_str(),
            "vocal collision" | "vocal overlap" | "style bridge mismatch"
        )
    }) {
        reasons.push("relationship-risk");
    }
    if !trusted_grid(from_profile, to_profile, None) {
        reasons.push("beat-grid");
    }
    let trusted_exit = exits.iter().any(|ex| {
        js_is_truthy(ex)
            && str_or_empty(field(ex, "source")) != "fallback"
            && to_number(field(ex, "confidence"), 0.0) >= 0.6
            && to_number(field(ex, "time"), 0.0) >= protected_until
    });
    if !trusted_exit {
        reasons.push("outgoing-boundary");
    }
    let to_struct = field(to_analysis, "structureMap");
    let vocal_windows = field(to_struct, "vocalWindows")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let vocal_avail = str_or_empty(field(to_struct, "structureSource")) == "lyric+beat"
        && !vocal_windows.is_empty();
    let inst_runway = vocal_avail
        && entries.iter().any(|entry| {
            let t = str_or_empty(field(entry, "type")).to_ascii_lowercase();
            let pf = to_number(field(entry, "playFrom"), f64::NAN);
            let la = to_number(field(entry, "landingAt"), f64::NAN);
            if !js_is_truthy(entry)
                || str_or_empty(field(entry, "source")) == "fallback"
                || to_number(field(entry, "confidence"), 0.0) < 0.72
            {
                return false;
            }
            if !matches!(t.as_str(), "intro" | "pre-hook")
                || pf.partial_cmp(&la) != Some(Ordering::Less)
            {
                return false;
            }
            !vocal_windows.iter().any(|w| {
                to_number(field(w, "end"), 0.0) > pf && to_number(field(w, "start"), 0.0) < la
            })
        });
    if !inst_runway {
        reasons.push("instrumental-runway");
    }
    let safe = reasons.is_empty();
    make_obj(vec![
        ("safe", Value::Bool(safe)),
        (
            "reasons",
            Value::Array(
                reasons
                    .into_iter()
                    .take(4)
                    .map(|s| Value::String(s.into()))
                    .collect(),
            ),
        ),
    ])
}

pub fn choose_transition_window(from_analysis: &Value, to_analysis: &Value, opts: &Value) -> Value {
    let from_profile = profile_of(from_analysis);
    let to_profile = profile_of(to_analysis);
    let recent_recipes = normalize_recent_recipes(field(opts, "recentRecipes"));
    let protected_until = to_number(
        field(field(from_analysis, "structureMap"), "protectedUntil"),
        0.0,
    );
    let source_exits_vec = source_exits(from_analysis, protected_until);
    let entries = landing_options(to_analysis);

    if field(opts, "enableCadenceFallback") == &Value::Bool(true) {
        return choose_cadence_fallback_window(
            from_analysis,
            to_analysis,
            opts,
            from_profile,
            to_profile,
            protected_until,
            &source_exits_vec,
            &entries,
            &recent_recipes,
        );
    }

    let musical_ev = musical_evidence_for(from_analysis, to_analysis);
    let risks =
        representative_relationship_risks(from_analysis, to_analysis, &source_exits_vec, &entries);
    let overlap_ev = positive_overlap_evidence(
        from_profile,
        to_analysis,
        to_profile,
        protected_until,
        &source_exits_vec,
        &entries,
        &risks,
        &musical_ev,
    );
    let policy = classify_transition_route(&make_obj(vec![
        ("fromProfile", from_profile.clone()),
        ("toProfile", to_profile.clone()),
        ("protectedUntil", js::number(protected_until)),
        ("exits", Value::Array(source_exits_vec.clone())),
        ("entries", Value::Array(entries.clone())),
        (
            "risks",
            Value::Array(risks.into_iter().map(Value::String).collect()),
        ),
        (
            "enableCleanBoundary",
            Value::Bool(field(opts, "enableCleanBoundary") == &Value::Bool(true)),
        ),
        ("overlapEvidence", overlap_ev.clone()),
    ]));
    let exits = exit_options(from_analysis, protected_until, &policy);
    let planned_entries: Vec<Value> =
        if str_or_empty(field(&policy, "route")) == "clean-boundary-handoff" {
            let vw = field(field(to_analysis, "structureMap"), "vocalWindows");
            entries
                .into_iter()
                .map(|c| restore_clean_entry(c, vw))
                .collect()
        } else {
            entries
        };

    let mut recipe_cands_considered = 0_u64;
    let opt_f = |k: &str| {
        if js_is_truthy(&musical_ev) {
            field(&musical_ev, k).clone()
        } else {
            Value::Null
        }
    };
    let mus_risks = if js_is_truthy(&musical_ev) {
        field(&musical_ev, "risks").clone()
    } else {
        Value::Array(Vec::new())
    };

    if str_or_empty(field(&policy, "route")) == "terminal-rescue" {
        let mut chosen = terminal_rescue(
            from_analysis,
            to_analysis,
            from_profile,
            to_profile,
            protected_until,
            &policy,
            &[],
            &planned_entries,
        );
        chosen = merge_obj(chosen, vec![("policy", policy.clone())]);
        let diag = make_obj(vec![
            ("protectedUntil", js::number(protected_until)),
            (
                "sourceExitCount",
                Value::from(exit_source_candidates(from_analysis).len() as u64),
            ),
            (
                "sourceLandingCount",
                Value::from(source_landings(to_analysis).len() as u64),
            ),
            ("consideredExitCount", Value::from(exits.len() as u64)),
            (
                "consideredLandingCount",
                Value::from(planned_entries.len() as u64),
            ),
            ("exitCount", Value::from(exits.len() as u64)),
            ("landingCount", Value::from(planned_entries.len() as u64)),
            ("recipeCandidatesConsidered", Value::from(0)),
            ("musicalEvidence", Value::Bool(js_is_truthy(&musical_ev))),
            ("musicalCompatibility", opt_f("score")),
            ("harmonicSimilarity", opt_f("harmonicSimilarity")),
            ("keyCompatibility", opt_f("keyCompatibility")),
            ("melodySimilarity", opt_f("melodySimilarity")),
            ("musicalRisks", mus_risks),
            ("overlapEvidence", field(&overlap_ev, "safe").clone()),
            (
                "overlapEvidenceReasons",
                field(&overlap_ev, "reasons").clone(),
            ),
        ]);
        return make_obj(vec![
            ("chosen", chosen),
            ("candidates", Value::Array(Vec::new())),
            ("rejected", Value::Array(Vec::new())),
            ("diagnostics", diag),
            ("policy", policy),
        ]);
    }

    let mut candidate_windows: Vec<Value> = Vec::new();
    let mut rejected: Vec<Value> = Vec::new();
    let recent_val = Value::Array(recent_recipes.into_iter().map(Value::String).collect());
    let from_vw = field(field(from_analysis, "structureMap"), "vocalWindows");
    let to_vw = field(field(to_analysis, "structureMap"), "vocalWindows");
    let src_dur = to_number(field(from_profile, "duration"), 0.0);

    for exit in &exits {
        for entry in &planned_entries {
            let scored_pair = score_candidate_pair_fn(
                exit,
                entry,
                from_analysis,
                to_analysis,
                &score_window_exit,
                &exits,
            );
            let section_choice = merge_obj(
                scored_pair.clone(),
                vec![(
                    "score",
                    js::number(clamp01(to_number(field(&scored_pair, "score"), 0.0))),
                )],
            );
            let local_mus = local_musical_evidence_for(from_analysis, to_analysis, exit, entry);
            let recipe_plan = plan_recipe_candidates(
                from_profile,
                to_profile,
                &make_obj(vec![
                    (
                        "sectionChoice",
                        merge_obj(
                            section_choice.clone(),
                            vec![("entry", recipe_section_entry(entry))],
                        ),
                    ),
                    ("routePolicy", policy.clone()),
                    ("recentRecipes", recent_val.clone()),
                ]),
            );
            let plan_diag = field(&recipe_plan, "diagnostics");
            for cand in field(&recipe_plan, "candidates")
                .as_array()
                .map_or(&[][..], Vec::as_slice)
            {
                if !recipe_candidate_allowed_by_route(cand, &policy) {
                    continue;
                }
                let recipe_cand = merge_obj(
                    cand.clone(),
                    vec![(
                        "score",
                        js::number(clamp01(to_number(field(cand, "score"), 0.0))),
                    )],
                );
                recipe_cands_considered += 1;
                let reasons = rejection_reasons(
                    protected_until,
                    src_dur,
                    exit,
                    entry,
                    &recipe_cand,
                    plan_diag,
                    from_vw,
                    to_vw,
                    &musical_ev,
                    &local_mus,
                );
                let win = rank_window(
                    exit.clone(),
                    entry.clone(),
                    section_choice.clone(),
                    recipe_cand,
                    plan_diag,
                    from_profile,
                    to_profile,
                    &policy,
                    &musical_ev,
                    local_mus.clone(),
                );
                if !reasons.is_empty() {
                    let rw = merge_obj(
                        win,
                        vec![(
                            "rejectionReasons",
                            Value::Array(reasons.into_iter().map(Value::String).collect()),
                        )],
                    );
                    rejected.push(rw);
                } else {
                    candidate_windows.push(win);
                }
            }
        }
    }

    candidate_windows.sort_by(|a, b| {
        let imp = |w: &Value| {
            let rc = field(w, "recipeCandidate");
            if str_or_empty(field(rc, "recipe")) == "tease-roll-double-drop" {
                to_number(field(rc, "selectionScore"), 0.0)
            } else {
                0.0
            }
        };
        js_to_number(field(b, "score"))
            .total_cmp(&js_to_number(field(a, "score")))
            .then_with(|| imp(b).total_cmp(&imp(a)))
            .then_with(|| {
                js_to_number(field(field(a, "exit"), "time"))
                    .total_cmp(&js_to_number(field(field(b, "exit"), "time")))
            })
            .then_with(|| {
                js_to_number(field(field(a, "entry"), "landingAt"))
                    .total_cmp(&js_to_number(field(field(b, "entry"), "landingAt")))
            })
    });

    let selected_policy = if !candidate_windows.is_empty() {
        policy
    } else {
        terminal_rescue_policy(&policy, from_profile, protected_until)
    };
    let mut chosen = if !candidate_windows.is_empty() {
        candidate_windows[0].clone()
    } else {
        terminal_rescue(
            from_analysis,
            to_analysis,
            from_profile,
            to_profile,
            protected_until,
            &selected_policy,
            &rejected,
            &planned_entries,
        )
    };
    let rfu = js_is_truthy(field(&chosen, "routeFallbackUsed"));
    chosen = merge_obj(
        chosen,
        vec![
            ("policy", selected_policy.clone()),
            ("routeFallbackUsed", Value::Bool(rfu)),
        ],
    );

    let cands_out: Vec<Value> = candidate_windows
        .iter()
        .skip(1)
        .map(compact_window)
        .collect();
    let rej_out: Vec<Value> = rejected.iter().map(compact_window).collect();
    let diag = make_obj(vec![
        ("protectedUntil", js::number(protected_until)),
        (
            "sourceExitCount",
            Value::from(exit_source_candidates(from_analysis).len() as u64),
        ),
        (
            "sourceLandingCount",
            Value::from(source_landings(to_analysis).len() as u64),
        ),
        ("consideredExitCount", Value::from(exits.len() as u64)),
        (
            "consideredLandingCount",
            Value::from(planned_entries.len() as u64),
        ),
        ("exitCount", Value::from(exits.len() as u64)),
        ("landingCount", Value::from(planned_entries.len() as u64)),
        (
            "recipeCandidatesConsidered",
            Value::from(recipe_cands_considered),
        ),
        ("musicalEvidence", Value::Bool(js_is_truthy(&musical_ev))),
        ("musicalCompatibility", opt_f("score")),
        ("harmonicSimilarity", opt_f("harmonicSimilarity")),
        ("keyCompatibility", opt_f("keyCompatibility")),
        ("melodySimilarity", opt_f("melodySimilarity")),
        ("musicalRisks", mus_risks),
        ("overlapEvidence", field(&overlap_ev, "safe").clone()),
        (
            "overlapEvidenceReasons",
            field(&overlap_ev, "reasons").clone(),
        ),
    ]);

    make_obj(vec![
        ("chosen", chosen),
        ("candidates", Value::Array(cands_out)),
        ("rejected", Value::Array(rej_out)),
        ("diagnostics", diag),
        ("policy", selected_policy),
    ])
}
