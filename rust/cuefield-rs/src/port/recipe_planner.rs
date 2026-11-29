use crate::js;
use crate::port::cue_profile::round_f64;
use crate::port::helpers::{
    average, field, is_plain_object, is_present, js_is_truthy, js_to_number, make_obj,
    str_or_empty, to_number,
};
use crate::port::musical_profile::compare_musical_profiles;
use crate::port::planner_contracts::{LANDING_TOLERANCE_SEC, overlap_contract_for};
use indexmap::IndexMap;
use serde_json::Value;
use std::cmp::Ordering;

const INVALID_LANDING_ERROR: f64 = 9_007_199_254_740_991.0;

fn clamp(v: f64, min: f64, max: f64) -> f64 {
    let n = if v.is_finite() { v } else { 0.0 };
    n.clamp(min, max)
}

fn clamp01(v: f64) -> f64 {
    clamp(v, 0.0, 1.0)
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

fn curve_gain(progress: f64, curve: Option<&str>) -> f64 {
    let p = clamp01(progress);
    match curve {
        Some("equal-power-in") => (p * std::f64::consts::PI / 2.0).sin(),
        Some("equal-power-out") => 1.0 - (p * std::f64::consts::PI / 2.0).cos(),
        _ => p,
    }
}

#[derive(Clone, Debug)]
struct EnvSegment {
    start: f64,
    end: f64,
    gain_start: f64,
    gain_end: f64,
    curve: Option<String>,
}

fn gain_at_envelope(envelope: &[EnvSegment], time: f64) -> f64 {
    let Some(segment) = envelope.iter().rev().find(|s| s.start <= time) else {
        return 0.0;
    };
    if segment.end.partial_cmp(&segment.start) != Some(Ordering::Greater) || time >= segment.end {
        return clamp01(segment.gain_end);
    }
    let progress = (time - segment.start) / (segment.end - segment.start);
    clamp01(
        segment.gain_start
            + (segment.gain_end - segment.gain_start)
                * curve_gain(progress, segment.curve.as_deref()),
    )
}

fn build_gain_envelope(timeline: &[Value], deck: &str) -> Vec<EnvSegment> {
    let base_gain = if deck == "A" { 1.0 } else { 0.0 };
    let mut envelope = vec![EnvSegment {
        start: f64::NEG_INFINITY,
        end: f64::INFINITY,
        gain_start: base_gain,
        gain_end: base_gain,
        curve: None,
    }];
    let mut indexed: Vec<(usize, &Value)> = timeline
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            js_is_truthy(a)
                && str_or_empty(field(a, "deck")) == deck
                && matches!(str_or_empty(field(a, "op")).as_str(), "play" | "volume")
        })
        .collect();
    indexed.sort_by(|(ia, a), (ib, b)| {
        to_number(field(a, "t"), 0.0)
            .total_cmp(&to_number(field(b, "t"), 0.0))
            .then_with(|| ia.cmp(ib))
    });

    for (_, action) in indexed {
        let start = to_number(field(action, "t"), f64::NAN);
        if !start.is_finite() {
            continue;
        }
        let start_gain = gain_at_envelope(&envelope, start);
        envelope = envelope
            .into_iter()
            .filter(|s| s.start < start)
            .map(|mut s| {
                if s.end > start {
                    s.end = start;
                }
                s
            })
            .collect();
        if str_or_empty(field(action, "op")) == "play" {
            let gain = clamp01(to_number(field(action, "volume"), 0.0));
            envelope.push(EnvSegment {
                start,
                end: f64::INFINITY,
                gain_start: gain,
                gain_end: gain,
                curve: None,
            });
            continue;
        }
        let duration = (to_number(field(action, "duration"), 0.0) / 1000.0).max(0.0);
        let target = clamp01(to_number(field(action, "value"), 0.0));
        if duration > 0.0 {
            let end = start + duration;
            let curve = field(action, "curve").as_str().map(str::to_string);
            envelope.push(EnvSegment {
                start,
                end,
                gain_start: start_gain,
                gain_end: target,
                curve,
            });
            envelope.push(EnvSegment {
                start: end,
                end: f64::INFINITY,
                gain_start: target,
                gain_end: target,
                curve: None,
            });
        } else {
            envelope.push(EnvSegment {
                start,
                end: f64::INFINITY,
                gain_start: target,
                gain_end: target,
                curve: None,
            });
        }
    }
    envelope.sort_by(|a, b| a.start.total_cmp(&b.start));
    envelope
}

pub fn measure_timeline_window(timeline: &Value, threshold: Option<f64>) -> Value {
    let thresh = threshold.unwrap_or(0.08);
    let actions = timeline.as_array().map_or(&[][..], Vec::as_slice);
    let play = actions.iter().find(|a| {
        js_is_truthy(a)
            && str_or_empty(field(a, "deck")) == "B"
            && str_or_empty(field(a, "op")) == "play"
    });
    let handoff = actions
        .iter()
        .rfind(|a| js_is_truthy(a) && str_or_empty(field(a, "op")) == "handoff");
    let play_at = play.map_or(0.0, |p| to_number(field(p, "t"), 0.0));
    let handoff_at = handoff.map_or(play_at, |h| to_number(field(h, "t"), play_at));

    let mut starts = vec![play_at, handoff_at];
    let mut ends = vec![play_at, handoff_at];
    for action in actions {
        let start = to_number(field(action, "t"), f64::NAN);
        if !start.is_finite() {
            continue;
        }
        starts.push(start);
        let dur = (to_number(field(action, "duration"), 0.0) / 1000.0).max(0.0);
        if dur > 0.0 {
            ends.push(start + dur);
        }
    }
    let start_time = starts
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(f64::INFINITY, f64::min);
    let end_time = ends
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);

    let env_a = build_gain_envelope(actions, "A");
    let env_b = build_gain_envelope(actions, "B");
    let sample_step = 0.005;
    let mut intervals: Vec<(f64, f64)> = Vec::new();
    let mut active_start: Option<f64> = None;
    let mut time = start_time;
    while time < end_time {
        let start = round_f64(time, 3.0);
        let end = end_time.min(start + sample_step);
        let midpoint = start + (end - start) / 2.0;
        let audible = gain_at_envelope(&env_a, midpoint) >= thresh
            && gain_at_envelope(&env_b, midpoint) >= thresh;
        if audible && active_start.is_none() {
            active_start = Some(start);
        }
        if !audible && let Some(as_t) = active_start.take() {
            intervals.push((as_t, start));
        }
        time += sample_step;
    }
    if let Some(as_t) = active_start {
        intervals.push((as_t, end_time));
    }
    intervals.sort_by(|a, b| {
        (b.1 - b.0)
            .total_cmp(&(a.1 - a.0))
            .then_with(|| a.0.total_cmp(&b.0))
    });

    let (start, end) = match intervals.first() {
        Some(&(s, e)) => (s, e),
        None => (handoff_at, handoff_at),
    };
    let handoff_offset = match handoff {
        Some(h) => field(h, "t").clone(),
        None => Value::from(0),
    };

    make_obj(vec![
        (
            "preRollDuration",
            js::number(round_f64((start - play_at).max(0.0), 3.0)),
        ),
        (
            "audibleOverlap",
            js::number(round_f64((end - start).max(0.0), 3.0)),
        ),
        ("audibleStart", js::number(round_f64(start, 3.0))),
        ("audibleEnd", js::number(round_f64(end, 3.0))),
        ("handoffOffset", handoff_offset),
    ])
}

fn rate_for_play(actions: &[Value], play: Option<&Value>) -> f64 {
    let play_t = play.map_or(f64::NEG_INFINITY, |p| {
        to_number(field(p, "t"), f64::NEG_INFINITY)
    });
    let r = actions
        .iter()
        .filter(|a| {
            js_is_truthy(a)
                && str_or_empty(field(a, "deck")) == "B"
                && str_or_empty(field(a, "op")) == "rate"
                && to_number(field(a, "t"), f64::INFINITY) <= play_t
        })
        .map(|a| to_number(field(a, "value"), 1.0))
        .next_back()
        .unwrap_or(1.0);
    if r != 0.0 && r.is_finite() { r } else { 1.0 }
}

fn landing_diagnostics(timeline: &[Value], anchors: &Value) -> Value {
    let handoff = timeline
        .iter()
        .rfind(|a| js_is_truthy(a) && str_or_empty(field(a, "op")) == "handoff");
    let play = timeline.iter().rfind(|a| {
        js_is_truthy(a)
            && str_or_empty(field(a, "deck")) == "B"
            && str_or_empty(field(a, "op")) == "play"
            && handoff
                .is_none_or(|h| to_number(field(a, "t"), 0.0) <= to_number(field(h, "t"), 0.0))
    });
    let requested_landing = to_number(field(anchors, "bAnchor"), f64::NAN);
    let b_impact = field(anchors, "bImpactOffset");
    let b_impact_n = js_to_number(b_impact);
    let landing_offset =
        if b_impact_n.is_finite() && (b_impact.is_number() || js::as_number(b_impact).is_some()) {
            b_impact_n
        } else {
            handoff.map_or(f64::NAN, |h| to_number(field(h, "t"), f64::NAN))
        };
    let rate = rate_for_play(timeline, play);
    let actual_landing = if landing_offset.is_finite()
        && let Some(p) = play
    {
        to_number(field(p, "at"), f64::NAN)
            + (landing_offset - to_number(field(p, "t"), f64::NAN)) * rate
    } else if let (Some(p), Some(h)) = (play, handoff) {
        to_number(field(p, "at"), f64::NAN)
            + (to_number(field(h, "t"), f64::NAN) - to_number(field(p, "t"), f64::NAN))
    } else {
        f64::NAN
    };
    if !requested_landing.is_finite() || !actual_landing.is_finite() {
        return make_obj(vec![
            ("runwayAvailable", Value::Bool(false)),
            ("landingError", js::number(INVALID_LANDING_ERROR)),
        ]);
    }
    let landing_error = round_f64(actual_landing - requested_landing, 3.0);
    let play_at = play.map_or(f64::NAN, |p| to_number(field(p, "at"), f64::NAN));
    make_obj(vec![
        (
            "runwayAvailable",
            Value::Bool(play_at >= 0.0 && landing_error.abs() <= LANDING_TOLERANCE_SEC),
        ),
        ("landingError", js::number(landing_error)),
    ])
}

fn natural_entry_diagnostics(timeline: &[Value], metadata: &Value) -> Value {
    let audible_at = to_number(field(metadata, "naturalEntryAudibleAt"), f64::NAN);
    let requested = to_number(field(metadata, "naturalEntry"), f64::NAN);
    let play = timeline.iter().rfind(|a| {
        js_is_truthy(a)
            && str_or_empty(field(a, "deck")) == "B"
            && str_or_empty(field(a, "op")) == "play"
            && to_number(field(a, "t"), f64::INFINITY) <= audible_at
    });
    let rate = rate_for_play(timeline, play);
    let actual = if let Some(p) = play
        && audible_at.is_finite()
    {
        to_number(field(p, "at"), f64::NAN)
            + (audible_at - to_number(field(p, "t"), f64::NAN)) * rate
    } else {
        f64::NAN
    };
    if !requested.is_finite() || !actual.is_finite() {
        return make_obj(vec![
            ("runwayAvailable", Value::Bool(false)),
            ("landingError", js::number(INVALID_LANDING_ERROR)),
        ]);
    }
    let landing_error = round_f64(actual - requested, 3.0);
    let play_at = play.map_or(f64::NAN, |p| to_number(field(p, "at"), f64::NAN));
    make_obj(vec![
        (
            "runwayAvailable",
            Value::Bool(play_at >= 0.0 && landing_error.abs() <= LANDING_TOLERANCE_SEC),
        ),
        ("landingError", js::number(landing_error)),
    ])
}

fn density_at(windows: &Value, time: f64) -> f64 {
    let list = windows.as_array().map_or(&[][..], Vec::as_slice);
    if let Some(found) = list.iter().find(|w| {
        time >= to_number(field(w, "start"), 0.0) && time < to_number(field(w, "end"), 0.0)
    }) {
        return clamp01(to_number(field(found, "value"), 0.0));
    }
    let mut sorted: Vec<&Value> = list.iter().collect();
    sorted.sort_by(|a, b| {
        (to_number(field(a, "start"), 0.0) - time)
            .abs()
            .total_cmp(&(to_number(field(b, "start"), 0.0) - time).abs())
    });
    sorted
        .first()
        .map_or(0.0, |w| clamp01(to_number(field(w, "value"), 0.0)))
}

fn texture_at(profile: &Value, start: f64, end: f64) -> (f64, f64, f64, f64) {
    let bars: Vec<&Value> = field(profile, "bars")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|b| {
            to_number(field(b, "end"), 0.0) > start && to_number(field(b, "start"), 0.0) < end
        })
        .collect();
    let avg_field = |k: &str| {
        let vals: Vec<f64> = bars
            .iter()
            .map(|b| to_number(field(b, k), f64::NAN))
            .collect();
        clamp01(average(&vals))
    };
    (
        avg_field("energy"),
        avg_field("lowDensity"),
        avg_field("bodyDensity"),
        avg_field("snapDensity"),
    )
}

fn nearest_candidate<'a>(profile: &'a Value, role: &str, time: f64) -> Option<&'a Value> {
    let mut list: Vec<&Value> = field(profile, "candidates")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|c| {
            js_is_truthy(c)
                && str_or_empty(field(c, "role")) == role
                && to_number(field(c, "time"), f64::NAN).is_finite()
        })
        .collect();
    list.sort_by(|a, b| {
        (to_number(field(a, "time"), 0.0) - time)
            .abs()
            .total_cmp(&(to_number(field(b, "time"), 0.0) - time).abs())
    });
    list.first().copied()
}

fn first_candidate(profile: &Value, pred: impl Fn(&Value) -> bool) -> Option<&Value> {
    let mut list: Vec<&Value> = field(profile, "candidates")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|c| js_is_truthy(c) && to_number(field(c, "time"), f64::NAN).is_finite() && pred(c))
        .collect();
    list.sort_by(|a, b| {
        to_number(field(b, "confidence"), 0.0)
            .total_cmp(&to_number(field(a, "confidence"), 0.0))
            .then_with(|| {
                to_number(field(a, "time"), 0.0).total_cmp(&to_number(field(b, "time"), 0.0))
            })
    });
    list.first().copied()
}

fn nearest_downbeat_offset(profile: &Value, time: f64) -> f64 {
    let mut min_off = f64::INFINITY;
    let mut any = false;
    for db in field(profile, "downbeats")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
    {
        let v = if is_plain_object(db) {
            field(db, "time")
        } else {
            db
        };
        let n = js_to_number(v);
        if n.is_finite() {
            any = true;
            min_off = min_off.min((n - time).abs());
        }
    }
    if any {
        round_f64(min_off, 3.0)
    } else {
        f64::NAN
    }
}

fn bar_length(profile: &Value) -> f64 {
    let bars = field(profile, "bars")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if let Some(first) = bars
        .iter()
        .find(|b| to_number(field(b, "end"), 0.0) > to_number(field(b, "start"), 0.0))
    {
        return round_f64(
            js_to_number(field(first, "end")) - js_to_number(field(first, "start")),
            3.0,
        );
    }
    (to_number(field(profile, "gridStep"), 0.5) * 4.0).max(1.0)
}

struct Anchors {
    a_exit: f64,
    b_start: f64,
    b_anchor: f64,
    bar_length: f64,
    a_downbeat_offset: f64,
    b_downbeat_offset: f64,
    downbeat_offset: f64,
}

impl Anchors {
    fn to_value(&self) -> Value {
        make_obj(vec![
            ("aExit", js::number(self.a_exit)),
            ("bStart", js::number(self.b_start)),
            ("bAnchor", js::number(self.b_anchor)),
            ("barLength", js::number(self.bar_length)),
            ("aDownbeatOffset", js::number(self.a_downbeat_offset)),
            ("bDownbeatOffset", js::number(self.b_downbeat_offset)),
            ("downbeatOffset", js::number(self.downbeat_offset)),
        ])
    }
}

fn pick_anchors(from_profile: &Value, to_profile: &Value, opts: &Value) -> Anchors {
    let section_choice = field(opts, "sectionChoice");
    let from_cue = field(from_profile, "cuePoints");
    let to_cue = field(to_profile, "cuePoints");
    let hook = first_candidate(to_profile, |c| {
        let t = str_or_empty(field(c, "type"));
        str_or_empty(field(c, "role")) == "entry" && (t == "hook" || t == "chorus")
    });
    let intro = first_candidate(to_profile, |c| {
        str_or_empty(field(c, "role")) == "entry" && str_or_empty(field(c, "type")) == "intro"
    });
    let from_dur = to_number(field(from_profile, "duration"), 0.0);
    let a_exit = round_f64(
        to_number(
            field(field(section_choice, "exit"), "time"),
            to_number(field(from_cue, "outroStart"), (from_dur - 16.0).max(0.0)),
        ),
        3.0,
    );
    let b_intro = round_f64(
        to_number(
            intro.map_or(&Value::Null, |c| field(c, "time")),
            to_number(field(to_cue, "introStart"), 0.0),
        ),
        3.0,
    );
    let section_entry = field(section_choice, "entry");
    let b_anchor = round_f64(
        to_number(
            field(field(section_entry, "resolvesTo"), "time"),
            to_number(
                field(section_entry, "time"),
                to_number(
                    hook.map_or(&Value::Null, |c| field(c, "time")),
                    to_number(field(to_cue, "firstStrongDownbeat"), b_intro),
                ),
            ),
        ),
        3.0,
    );
    let b_start = round_f64(b_intro.min(b_anchor).max(0.0), 3.0);
    let bar = bar_length(from_profile);
    let a_db = nearest_downbeat_offset(from_profile, a_exit);
    let b_db = nearest_downbeat_offset(to_profile, b_anchor);
    let db_off = if a_db.is_finite() && b_db.is_finite() {
        a_db.max(b_db)
    } else {
        f64::NAN
    };
    Anchors {
        a_exit,
        b_start,
        b_anchor,
        bar_length: bar,
        a_downbeat_offset: a_db,
        b_downbeat_offset: b_db,
        downbeat_offset: db_off,
    }
}

struct TempoAssess {
    bpm_a: f64,
    bpm_b: f64,
    normalized_bpm_b: f64,
    tempo_scale: f64,
    tempo_family_delta: f64,
    passive_tempo_delta: f64,
    relative_tempo_delta: f64,
    target_playback_rate: f64,
    tempo_lock_available: bool,
}

fn tempo_family_assessment(first_bpm: f64, second_bpm: f64) -> TempoAssess {
    let bpm_a = first_bpm.max(0.0);
    let bpm_b = second_bpm.max(0.0);
    if bpm_a.partial_cmp(&0.0) != Some(Ordering::Greater)
        || bpm_b.partial_cmp(&0.0) != Some(Ordering::Greater)
    {
        return TempoAssess {
            bpm_a,
            bpm_b,
            normalized_bpm_b: bpm_b,
            tempo_scale: 1.0,
            tempo_family_delta: 1.0,
            passive_tempo_delta: 1.0,
            relative_tempo_delta: 1.0,
            target_playback_rate: 1.0,
            tempo_lock_available: false,
        };
    }
    let mut matches: Vec<(f64, f64, f64)> = [1.0, 0.5, 2.0]
        .iter()
        .map(|&scale| {
            let norm = bpm_b * scale;
            let delta = (bpm_a - norm).abs() / bpm_a.max(norm);
            (scale, norm, delta)
        })
        .collect();
    matches.sort_by(|a, b| {
        a.2.total_cmp(&b.2)
            .then_with(|| (1.0 - a.0).abs().total_cmp(&(1.0 - b.0).abs()))
    });
    let (scale, norm_bpm_b, family_delta) = matches[0];
    let requested_rate = bpm_a / norm_bpm_b.max(1.0);
    let tempo_lock_available = (0.94..=1.06).contains(&requested_rate);
    let target_playback_rate = if tempo_lock_available {
        round_f64(requested_rate, 3.0)
    } else {
        1.0
    };
    let direct_delta = (bpm_a - bpm_b).abs() / bpm_a.max(bpm_b);
    let passive_delta = if scale == 1.0 || (target_playback_rate - 1.0).abs() <= 0.001 {
        family_delta
    } else {
        direct_delta
    };
    let passive_r = round_f64(passive_delta, 3.0);
    TempoAssess {
        bpm_a,
        bpm_b,
        normalized_bpm_b: round_f64(norm_bpm_b, 3.0),
        tempo_scale: scale,
        tempo_family_delta: round_f64(family_delta, 3.0),
        passive_tempo_delta: passive_r,
        relative_tempo_delta: passive_r,
        target_playback_rate,
        tempo_lock_available,
    }
}

struct CommonScores {
    a_energy: f64,
    b_energy: f64,
    a_bass: f64,
    b_bass: f64,
    beat_score: f64,
    energy_score: f64,
    bass_score: f64,
    bpm_score: f64,
    outro_completeness: f64,
    b_intro_aggression: f64,
    style_texture_distance: f64,
}

fn common_scores(from_profile: &Value, to_profile: &Value, anchors: &Anchors) -> CommonScores {
    let from_win = field(from_profile, "windows");
    let to_win = field(to_profile, "windows");
    let a_energy = density_at(field(from_win, "energy"), anchors.a_exit);
    let b_energy = density_at(field(to_win, "energy"), anchors.b_anchor);
    let a_bass = density_at(field(from_win, "bass"), anchors.a_exit);
    let b_bass = density_at(field(to_win, "bass"), anchors.b_start);
    let tempo = tempo_family_assessment(
        to_number(field(from_profile, "bpm"), 0.0),
        to_number(field(to_profile, "bpm"), 0.0),
    );
    let bpm_diff = if tempo.passive_tempo_delta == tempo.tempo_family_delta {
        (tempo.bpm_a - tempo.normalized_bpm_b).abs()
    } else {
        (tempo.bpm_a - tempo.bpm_b).abs()
    };
    let beat_score = if anchors.downbeat_offset.is_finite() {
        1.0 - (anchors.downbeat_offset / (anchors.bar_length / 2.0).max(0.001)).min(1.0)
    } else {
        0.5
    };
    let energy_score = 1.0 - ((a_energy - b_energy).abs() / 0.65).min(1.0);
    let bass_score = 1.0 - ((a_bass + b_bass - 0.88).max(0.0) / 0.7).min(1.0);
    let bpm_score = 1.0 - (bpm_diff / 18.0).min(1.0);

    let from_dur = to_number(field(from_profile, "duration"), anchors.a_exit);
    let outro_tex = texture_at(from_profile, anchors.a_exit, from_dur + 0.001);
    let intro_tex = texture_at(to_profile, anchors.b_start, anchors.b_start + 12.0);
    let exit_cand = nearest_candidate(from_profile, "exit", anchors.a_exit);
    let outro_len_score =
        clamp01((to_number(field(from_profile, "duration"), 0.0) - anchors.a_exit) / 16.0);
    let outro_conf = clamp01(exit_cand.map_or(0.0, |c| to_number(field(c, "confidence"), 0.0)));
    let outro_completeness =
        clamp01(outro_len_score * 0.45 + outro_conf * 0.35 + (1.0 - outro_tex.0) * 0.2);
    let b_intro_aggression = clamp01(intro_tex.0 * 0.55 + intro_tex.1 * 0.25 + intro_tex.3 * 0.2);
    let style_tex_dist = clamp01(
        average(&[
            (outro_tex.0 - intro_tex.0).abs(),
            (outro_tex.1 - intro_tex.1).abs(),
            (outro_tex.2 - intro_tex.2).abs(),
            (outro_tex.3 - intro_tex.3).abs(),
        ]) / 0.7,
    );

    CommonScores {
        a_energy,
        b_energy,
        a_bass,
        b_bass,
        beat_score,
        energy_score,
        bass_score,
        bpm_score,
        outro_completeness,
        b_intro_aggression,
        style_texture_distance: style_tex_dist,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal candidate builder mirroring JS positional parameters"
)]
fn base_candidate(
    recipe: &str,
    score: f64,
    confidence: f64,
    reason: Value,
    risks: Vec<&str>,
    anchors: Value,
    timeline: Vec<Value>,
    window_meta: Vec<(&str, Value)>,
) -> Value {
    let landing = if window_meta
        .iter()
        .any(|(k, v)| *k == "landingMode" && v.as_str() == Some("natural-entry"))
    {
        let meta_obj = make_obj(window_meta.clone());
        natural_entry_diagnostics(&timeline, &meta_obj)
    } else {
        landing_diagnostics(&timeline, &anchors)
    };
    let tl_val = Value::Array(timeline.clone());
    let measured = measure_timeline_window(&tl_val, None);
    let mut win = merge_obj(
        measured,
        vec![(
            "overlapContract",
            overlap_contract_for(&Value::String(recipe.to_string())),
        )],
    );
    win = merge_obj(win, window_meta);
    if let Some(lobj) = landing.as_object() {
        let pairs: Vec<(&str, Value)> = lobj.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        win = merge_obj(win, pairs);
    }

    make_obj(vec![
        ("recipe", Value::String(recipe.to_string())),
        ("score", js::number(round_f64(score, 3.0))),
        ("confidence", js::number(round_f64(confidence, 3.0))),
        ("reason", reason),
        (
            "risks",
            Value::Array(
                risks
                    .into_iter()
                    .map(|s| Value::String(s.to_string()))
                    .collect(),
            ),
        ),
        ("anchors", anchors),
        ("timeline", tl_val),
        ("window", win),
    ])
}

fn aligned_b_start(b_anchor: f64, play_at: f64, handoff_at: f64) -> f64 {
    round_f64(b_anchor - (handoff_at - play_at), 3.0).max(0.0)
}

pub fn build_safety_timeline_for_anchors(arg0: &Value) -> Value {
    let b_landing_at = to_number(field(arg0, "bLandingAt"), 0.0);
    let overlap_class = str_or_empty(field(arg0, "overlapClass"));
    let default_dur = if overlap_class == "long" {
        10.5
    } else if overlap_class == "medium" {
        5.6
    } else {
        3.4
    };
    let duration = to_number(field(arg0, "overlapDuration"), default_dur);
    let handoff_at = if overlap_class == "long" { 1.0 } else { 0.6 };
    let play_at = round_f64(handoff_at - duration, 3.0);
    let b_start = round_f64(b_landing_at - duration, 3.0).max(0.0);
    let actual_landing = round_f64(b_start + (handoff_at - play_at), 3.0);
    let landing_error = round_f64(actual_landing - b_landing_at, 3.0);
    let runway_available = landing_error.abs() <= LANDING_TOLERANCE_SEC;
    let ms = |s: f64| js::number(js::math_round(s * 1000.0));

    let timeline = if overlap_class == "short" {
        vec![
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("play".into())),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.15)),
                ("duration", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(1)),
                ("duration", ms(duration)),
                ("curve", Value::String("equal-power-in".into())),
            ]),
            make_obj(vec![
                ("t", js::number(-1.6)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.5)),
                ("duration", Value::from(700)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(0)),
                ("duration", ms(duration)),
                ("curve", Value::String("equal-power-out".into())),
            ]),
            make_obj(vec![
                ("t", js::number(-0.8)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.85)),
                ("duration", Value::from(700)),
            ]),
            make_obj(vec![
                ("t", Value::from(0)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", Value::from(1)),
                ("duration", Value::from(300)),
            ]),
            make_obj(vec![
                ("t", js::number(handoff_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("handoff".into())),
            ]),
        ]
    } else if overlap_class == "medium" {
        vec![
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("play".into())),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.12)),
                ("duration", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("highpass".into())),
                ("value", Value::from(850)),
                ("duration", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at + 0.2)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(1)),
                ("duration", ms(duration - 0.2)),
                ("curve", Value::String("equal-power-in".into())),
            ]),
            make_obj(vec![
                ("t", js::number(-1.8)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.3)),
                ("duration", Value::from(1000)),
            ]),
            make_obj(vec![
                ("t", js::number(-1.2)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("none".into())),
                ("value", Value::from(0)),
                ("duration", Value::from(1000)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at + 0.2)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(0)),
                ("duration", ms(duration - 0.2)),
                ("curve", Value::String("equal-power-out".into())),
            ]),
            make_obj(vec![
                ("t", js::number(-0.8)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", Value::from(1)),
                ("duration", Value::from(900)),
            ]),
            make_obj(vec![
                ("t", js::number(handoff_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("handoff".into())),
            ]),
        ]
    } else {
        vec![
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("play".into())),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.08)),
                ("duration", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("highpass".into())),
                ("value", Value::from(1100)),
                ("duration", Value::from(0)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at + 1.0)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(1)),
                ("duration", ms(duration - 1.0)),
                ("curve", Value::String("equal-power-in".into())),
            ]),
            make_obj(vec![
                ("t", Value::from(-2)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("highpass".into())),
                ("value", Value::from(160)),
                ("duration", Value::from(1600)),
            ]),
            make_obj(vec![
                ("t", js::number(-1.8)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("bass".into())),
                ("value", js::number(0.24)),
                ("duration", Value::from(1200)),
            ]),
            make_obj(vec![
                ("t", js::number(-1.2)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("filter".into())),
                ("type", Value::String("none".into())),
                ("value", Value::from(0)),
                ("duration", Value::from(1100)),
            ]),
            make_obj(vec![
                ("t", js::number(play_at + 1.0)),
                ("deck", Value::String("A".into())),
                ("op", Value::String("volume".into())),
                ("value", Value::from(0)),
                ("duration", ms(duration - 1.0)),
                ("curve", Value::String("equal-power-out".into())),
            ]),
            make_obj(vec![
                ("t", js::number(-0.8)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("bass".into())),
                ("value", Value::from(1)),
                ("duration", Value::from(900)),
            ]),
            make_obj(vec![
                ("t", js::number(handoff_at)),
                ("deck", Value::String("B".into())),
                ("op", Value::String("handoff".into())),
            ]),
        ]
    };

    make_obj(vec![
        ("lead", js::number(round_f64(-play_at, 3.0))),
        ("bStart", js::number(b_start)),
        ("runwayAvailable", Value::Bool(runway_available)),
        ("landingError", js::number(landing_error)),
        ("timeline", Value::Array(timeline)),
    ])
}

struct SafetyAssess {
    entry_source: String,
    entry_confidence: f64,
    entry_trusted: bool,
    exit_type: String,
    exit_source: String,
    exit_confidence: f64,
    exit_trusted: bool,
    source_runway: f64,
    bpm_a: f64,
    bpm_b: f64,
    relative_tempo_delta: f64,
    normalized_bpm_b: f64,
    tempo_scale: f64,
    tempo_family_delta: f64,
    passive_tempo_delta: f64,
    target_playback_rate: f64,
    tempo_lock_available: bool,
    beat_grid_trusted: bool,
    overlap_class: String,
    overlap_duration: f64,
    musical_evidence: bool,
    musical_compatibility: f64,
    harmonic_similarity: f64,
    key_compatibility: f64,
    melody_similarity: f64,
    musical_risks: Vec<String>,
}

impl SafetyAssess {
    fn to_pairs(&self) -> Vec<(&'static str, Value)> {
        vec![
            ("entrySource", Value::String(self.entry_source.clone())),
            ("entryConfidence", js::number(self.entry_confidence)),
            ("entryTrusted", Value::Bool(self.entry_trusted)),
            ("exitType", Value::String(self.exit_type.clone())),
            ("exitSource", Value::String(self.exit_source.clone())),
            ("exitConfidence", js::number(self.exit_confidence)),
            ("exitTrusted", Value::Bool(self.exit_trusted)),
            ("sourceRunway", js::number(self.source_runway)),
            ("bpmA", js::number(self.bpm_a)),
            ("bpmB", js::number(self.bpm_b)),
            ("relativeTempoDelta", js::number(self.relative_tempo_delta)),
            ("normalizedBpmB", js::number(self.normalized_bpm_b)),
            ("tempoScale", js::number(self.tempo_scale)),
            ("tempoFamilyDelta", js::number(self.tempo_family_delta)),
            ("passiveTempoDelta", js::number(self.passive_tempo_delta)),
            ("targetPlaybackRate", js::number(self.target_playback_rate)),
            ("tempoLockAvailable", Value::Bool(self.tempo_lock_available)),
            ("beatGridTrusted", Value::Bool(self.beat_grid_trusted)),
            ("overlapClass", Value::String(self.overlap_class.clone())),
            ("overlapDuration", js::number(self.overlap_duration)),
            ("musicalEvidence", Value::Bool(self.musical_evidence)),
            (
                "musicalCompatibility",
                js::number(self.musical_compatibility),
            ),
            ("harmonicSimilarity", js::number(self.harmonic_similarity)),
            ("keyCompatibility", js::number(self.key_compatibility)),
            ("melodySimilarity", js::number(self.melody_similarity)),
            (
                "musicalRisks",
                Value::Array(
                    self.musical_risks
                        .iter()
                        .cloned()
                        .map(Value::String)
                        .collect(),
                ),
            ),
        ]
    }
}

fn safety_assessment(
    from_profile: &Value,
    to_profile: &Value,
    section_choice: &Value,
    route_policy: &Value,
) -> SafetyAssess {
    let entry = field(section_choice, "entry");
    let exit = field(section_choice, "exit");
    let exit_cand = nearest_candidate(from_profile, "exit", to_number(field(exit, "time"), 0.0));
    let entry_src_v = field(entry, "source");
    let entry_source = if is_present(entry_src_v) {
        str_or_empty(entry_src_v)
    } else {
        "fallback".to_string()
    };
    let entry_confidence = clamp01(to_number(field(entry, "confidence"), 0.0));
    let entry_trusted = entry_source != "fallback" && entry_confidence >= 0.6;
    let exit_type = if js_is_truthy(field(exit, "type")) {
        str_or_empty(field(exit, "type"))
    } else {
        exit_cand.map_or(String::new(), |c| str_or_empty(field(c, "type")))
    };
    let exit_source = if js_is_truthy(field(exit, "source")) {
        str_or_empty(field(exit, "source"))
    } else {
        exit_cand.map_or(String::new(), |c| str_or_empty(field(c, "source")))
    };
    let ec_v = field(exit, "confidence");
    let exit_confidence = clamp01(if is_present(ec_v) {
        to_number(ec_v, 0.0)
    } else {
        exit_cand.map_or(0.0, |c| to_number(field(c, "confidence"), 0.0))
    });
    let exit_trusted = exit_confidence >= 0.72;
    let source_duration = to_number(field(from_profile, "duration"), 0.0).max(0.0);
    let exit_t = to_number(
        field(exit, "time"),
        exit_cand.map_or(0.0, |c| to_number(field(c, "time"), 0.0)),
    );
    let source_runway = (source_duration - exit_t).max(0.0);
    let tempo = tempo_family_assessment(
        to_number(field(from_profile, "bpm"), 0.0),
        to_number(field(to_profile, "bpm"), 0.0),
    );

    let from_gq = field(from_profile, "gridQuality");
    let to_gq = field(to_profile, "gridQuality");
    let avg_field = |prof: &Value, list_k: &str, f_k: &str| -> f64 {
        let vals: Vec<f64> = field(prof, list_k)
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|b| to_number(field(b, f_k), f64::NAN))
            .collect();
        average(&vals)
    };
    let from_db_conf = to_number(
        field(from_gq, "downbeatConfidence"),
        avg_field(from_profile, "downbeats", "confidence"),
    );
    let to_db_conf = to_number(
        field(to_gq, "downbeatConfidence"),
        avg_field(to_profile, "downbeats", "confidence"),
    );
    let from_bar_stab = to_number(
        field(from_gq, "beatStability"),
        avg_field(from_profile, "bars", "beatStability"),
    );
    let to_bar_stab = to_number(
        field(to_gq, "beatStability"),
        avg_field(to_profile, "bars", "beatStability"),
    );
    let from_db_count = to_number(
        field(from_gq, "downbeatCount"),
        field(from_profile, "downbeats")
            .as_array()
            .map_or(0, Vec::len) as f64,
    );
    let to_db_count = to_number(
        field(to_gq, "downbeatCount"),
        field(to_profile, "downbeats")
            .as_array()
            .map_or(0, Vec::len) as f64,
    );
    let from_timing_stab = to_number(field(from_gq, "timingStability"), 1.0);
    let to_timing_stab = to_number(field(to_gq, "timingStability"), 1.0);

    let beat_grid_trusted = js_is_truthy(from_profile)
        && js_is_truthy(to_profile)
        && to_number(field(from_profile, "gridStep"), 0.0) > 0.0
        && to_number(field(to_profile, "gridStep"), 0.0) > 0.0
        && from_db_count >= 4.0
        && to_db_count >= 4.0
        && from_db_conf >= 0.65
        && to_db_conf >= 0.65
        && from_bar_stab >= 0.35
        && to_bar_stab >= 0.35
        && from_timing_stab >= 0.85
        && to_timing_stab >= 0.85;

    let mut overlap_class =
        if entry_trusted && beat_grid_trusted && tempo.relative_tempo_delta <= 0.08 {
            "long"
        } else if entry_trusted && tempo.relative_tempo_delta <= 0.15 {
            "medium"
        } else {
            "short"
        };
    let route = str_or_empty(field(route_policy, "route"));
    if route == "late-contrast-rise" || route == "terminal-rescue" {
        overlap_class = "short";
    } else if route == "late-contrast-release" && overlap_class == "long" {
        overlap_class = "medium";
    }
    let overlap_duration = match overlap_class {
        "long" => 10.5,
        "medium" => 5.6,
        _ => 3.4,
    };

    let first_mp = field(from_profile, "musicalProfile");
    let second_mp = field(to_profile, "musicalProfile");
    let musical_evidence = js_is_truthy(first_mp)
        && js_is_truthy(second_mp)
        && to_number(field(first_mp, "confidence"), 0.0) >= 0.55
        && to_number(field(second_mp, "confidence"), 0.0) >= 0.55
        && to_number(field(first_mp, "noteCount"), 0.0) >= 12.0
        && to_number(field(second_mp, "noteCount"), 0.0) >= 12.0;
    let comp = if musical_evidence {
        compare_musical_profiles(first_mp, second_mp)
    } else {
        Value::Null
    };

    SafetyAssess {
        entry_source,
        entry_confidence: round_f64(entry_confidence, 3.0),
        entry_trusted,
        exit_type,
        exit_source,
        exit_confidence: round_f64(exit_confidence, 3.0),
        exit_trusted,
        source_runway: round_f64(source_runway, 3.0),
        bpm_a: round_f64(tempo.bpm_a, 3.0),
        bpm_b: round_f64(tempo.bpm_b, 3.0),
        relative_tempo_delta: round_f64(tempo.relative_tempo_delta, 3.0),
        normalized_bpm_b: tempo.normalized_bpm_b,
        tempo_scale: tempo.tempo_scale,
        tempo_family_delta: tempo.tempo_family_delta,
        passive_tempo_delta: tempo.passive_tempo_delta,
        target_playback_rate: tempo.target_playback_rate,
        tempo_lock_available: tempo.tempo_lock_available,
        beat_grid_trusted,
        overlap_class: overlap_class.to_string(),
        overlap_duration,
        musical_evidence,
        musical_compatibility: if musical_evidence {
            to_number(field(&comp, "score"), 0.0)
        } else {
            0.0
        },
        harmonic_similarity: if musical_evidence {
            to_number(field(&comp, "harmonicSimilarity"), 0.0)
        } else {
            0.0
        },
        key_compatibility: if musical_evidence {
            to_number(field(&comp, "keyCompatibility"), 0.0)
        } else {
            0.0
        },
        melody_similarity: if musical_evidence {
            to_number(field(&comp, "melodySimilarity"), 0.0)
        } else {
            0.0
        },
        musical_risks: if musical_evidence {
            field(&comp, "risks")
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        } else {
            Vec::new()
        },
    }
}

fn safety_fallback_tl(b_anchor: f64) -> Vec<Value> {
    let arg = make_obj(vec![
        ("bLandingAt", js::number(b_anchor)),
        ("overlapClass", Value::String("short".into())),
        ("overlapDuration", js::number(3.4)),
    ]);
    build_safety_timeline_for_anchors(&arg)
        .get("timeline")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn act(pairs: Vec<(&str, Value)>) -> Value {
    make_obj(pairs)
}

fn s_val(s: &str) -> Value {
    Value::String(s.to_string())
}

fn make_clean_boundary_handoff(
    anchors: &Anchors,
    scores: &CommonScores,
    section_choice: &Value,
) -> Value {
    let entry = field(section_choice, "entry");
    let exit_type = str_or_empty(field(field(section_choice, "exit"), "type")).to_ascii_lowercase();
    let (variant, tail_sec, breath_sec) = match exit_type.as_str() {
        "natural-tail" => ("a-tail-release", 0.6, 0.0),
        "release" | "outro" => ("a-tail-release", 0.45, 0.0),
        "post-hook-boundary" => ("short-breath", 0.08, 0.18),
        _ => ("dry-downbeat", 0.08, 0.0),
    };
    let audible_at = round_f64(tail_sec + breath_sec, 3.0);
    let natural_entry = to_number(
        field(entry, "playFrom"),
        to_number(field(entry, "time"), 0.0),
    )
    .max(0.0);
    let pre_roll = 0.25_f64.min(audible_at).min(natural_entry);
    let play_at = round_f64(audible_at - pre_roll, 3.0);
    let source_at = round_f64(natural_entry - pre_roll, 3.0);
    let handoff_at = round_f64(audible_at + 0.12, 3.0);
    let timeline = vec![
        act(vec![
            ("t", js::number(play_at)),
            ("deck", s_val("B")),
            ("op", s_val("play")),
            ("at", js::number(source_at)),
            ("volume", Value::from(0)),
        ]),
        act(vec![
            ("t", Value::from(0)),
            ("deck", s_val("A")),
            ("op", s_val("volume")),
            ("value", Value::from(0)),
            ("duration", js::number(js::math_round(tail_sec * 1000.0))),
            ("curve", s_val("equal-power-out")),
        ]),
        act(vec![
            ("t", js::number(audible_at)),
            ("deck", s_val("B")),
            ("op", s_val("volume")),
            ("value", Value::from(1)),
            ("duration", Value::from(120)),
            ("curve", s_val("equal-power-in")),
        ]),
        act(vec![
            ("t", js::number(handoff_at)),
            ("deck", s_val("B")),
            ("op", s_val("handoff")),
        ]),
    ];
    let anch = merge_obj(
        anchors.to_value(),
        vec![
            ("bStart", js::number(source_at)),
            ("bAnchor", js::number(natural_entry)),
            ("lead", Value::from(0)),
        ],
    );
    let cand = base_candidate(
        "clean-boundary-handoff",
        0.68 + scores.beat_score * 0.12 + scores.energy_score * 0.08,
        0.88,
        s_val("A completes before B begins at its natural source boundary"),
        Vec::new(),
        anch,
        timeline,
        vec![
            ("transitionStart", Value::from(0)),
            ("landingMode", s_val("natural-entry")),
            ("naturalEntry", js::number(natural_entry)),
            ("naturalEntryAudibleAt", js::number(audible_at)),
            ("variant", s_val(variant)),
            ("aOnlyTailDuration", js::number(tail_sec)),
            ("breathDuration", js::number(breath_sec)),
            ("actualTwoDeckOverlap", Value::from(0)),
            ("preRollDuration", js::number(round_f64(pre_roll, 3.0))),
        ],
    );
    merge_obj(cand, vec![("variant", s_val(variant))])
}

fn make_long_blend(anchors: &Anchors, scores: &CommonScores) -> Value {
    let lead = 8.0;
    let handoff_at = 2.6;
    let b_start = aligned_b_start(anchors.b_anchor, -lead, handoff_at);
    let score = 0.28
        + scores.beat_score * 0.28
        + scores.energy_score * 0.18
        + scores.bass_score * 0.18
        + scores.bpm_score * 0.08;
    let risks = if scores.bass_score < 0.45 {
        vec!["bass overlap needs eq"]
    } else {
        vec![]
    };
    base_candidate(
        "intro-outro-long-blend",
        score,
        (score + 0.04).min(0.9),
        Value::Array(vec![
            s_val("A outro supports longer bed"),
            s_val("B intro can enter before anchor"),
        ]),
        risks,
        merge_obj(
            anchors.to_value(),
            vec![("bStart", js::number(b_start)), ("lead", js::number(lead))],
        ),
        vec![
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.58)),
                ("duration", Value::from(5200)),
            ]),
            act(vec![
                ("t", js::number(-4.5)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("highpass")),
                ("value", Value::from(650)),
                ("duration", Value::from(2600)),
            ]),
            act(vec![
                ("t", js::number(-2.4)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(4800)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", Value::from(-2)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.72)),
                ("duration", Value::from(3000)),
            ]),
            act(vec![
                ("t", js::number(-1.2)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.82)),
                ("duration", Value::from(1400)),
            ]),
            act(vec![
                ("t", Value::from(0)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("none")),
                ("value", Value::from(0)),
                ("duration", Value::from(900)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        Vec::new(),
    )
}

fn make_filtered_pickup(
    anchors: &Anchors,
    scores: &CommonScores,
    route: &str,
    assess: &SafetyAssess,
) -> Value {
    let short_route = route == "late-contrast-rise";
    let lead = if short_route { 2.8 } else { 4.0 };
    let handoff_at = if short_route { 0.6 } else { 2.2 };
    let b_start = aligned_b_start(anchors.b_anchor, -lead, handoff_at);
    let score = 0.34
        + scores.beat_score * 0.3
        + scores.energy_score * 0.18
        + scores.bass_score * 0.12
        + scores.bpm_score * 0.06;
    let risks = if scores.energy_score < 0.35 {
        vec!["noticeable energy change"]
    } else {
        vec![]
    };
    let tl = if short_route {
        vec![
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("highpass")),
                ("value", Value::from(900)),
                ("duration", Value::from(1300)),
            ]),
            act(vec![
                ("t", js::number(-2.6)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", Value::from(1)),
                ("duration", Value::from(2500)),
                ("curve", s_val("equal-power-in")),
            ]),
            act(vec![
                ("t", js::number(-1.7)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.35)),
                ("duration", Value::from(900)),
            ]),
            act(vec![
                ("t", js::number(-1.5)),
                ("deck", s_val("A")),
                ("op", s_val("duck")),
                ("bpm", js::number(assess.bpm_a)),
                ("depth", js::number(0.32)),
                ("pulses", Value::from(4)),
                ("beats", Value::from(1)),
                ("attack", Value::from(18)),
                ("hold", Value::from(65)),
                ("release", Value::from(130)),
            ]),
            act(vec![
                ("t", js::number(-0.7)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(1000)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", js::number(-0.6)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.8)),
                ("duration", Value::from(700)),
            ]),
            act(vec![
                ("t", js::number(-0.5)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("none")),
                ("value", Value::from(0)),
                ("duration", Value::from(800)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ]
    } else {
        vec![
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("highpass")),
                ("value", Value::from(900)),
                ("duration", Value::from(1800)),
            ]),
            act(vec![
                ("t", js::number(-3.6)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.72)),
                ("duration", Value::from(2600)),
            ]),
            act(vec![
                ("t", js::number(-2.2)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.35)),
                ("duration", Value::from(1300)),
            ]),
            act(vec![
                ("t", Value::from(-2)),
                ("deck", s_val("A")),
                ("op", s_val("duck")),
                ("bpm", js::number(assess.bpm_a)),
                ("depth", js::number(0.26)),
                ("pulses", Value::from(4)),
                ("beats", Value::from(1)),
                ("attack", Value::from(18)),
                ("hold", Value::from(65)),
                ("release", Value::from(140)),
            ]),
            act(vec![
                ("t", js::number(-0.4)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.8)),
                ("duration", Value::from(900)),
            ]),
            act(vec![
                ("t", Value::from(0)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("none")),
                ("value", Value::from(0)),
                ("duration", Value::from(900)),
            ]),
            act(vec![
                ("t", js::number(1.1)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(1000)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ]
    };
    base_candidate(
        "filtered-pickup",
        score,
        (score + 0.05).min(0.92),
        Value::Array(vec![
            s_val("B pickup is filtered before downbeat"),
            s_val("A low end clears before handoff"),
        ]),
        risks,
        merge_obj(
            anchors.to_value(),
            vec![("bStart", js::number(b_start)), ("lead", js::number(lead))],
        ),
        tl,
        Vec::new(),
    )
}

fn make_bass_handoff(anchors: &Anchors, scores: &CommonScores, assess: &SafetyAssess) -> Value {
    let lead = 5.2;
    let handoff_at = 1.8;
    let b_start = aligned_b_start(anchors.b_anchor, -lead, handoff_at);
    let score = 0.3
        + scores.beat_score * 0.28
        + scores.bass_score * 0.24
        + scores.energy_score * 0.12
        + scores.bpm_score * 0.06;
    let risks = if scores.a_bass > 0.65 && scores.b_bass > 0.55 {
        vec!["requires bass swap"]
    } else {
        vec![]
    };
    base_candidate(
        "bass-eq-handoff",
        score,
        (score + 0.03).min(0.88),
        Value::Array(vec![
            s_val("bass is exchanged instead of stacked"),
            s_val("handoff lands near downbeat"),
        ]),
        risks,
        merge_obj(
            anchors.to_value(),
            vec![("bStart", js::number(b_start)), ("lead", js::number(lead))],
        ),
        vec![
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.15)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-4.8)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.68)),
                ("duration", Value::from(2600)),
            ]),
            act(vec![
                ("t", js::number(-2.6)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.18)),
                ("duration", Value::from(1800)),
            ]),
            act(vec![
                ("t", js::number(-2.2)),
                ("deck", s_val("A")),
                ("op", s_val("duck")),
                ("bpm", js::number(assess.bpm_a)),
                ("depth", js::number(0.3)),
                ("pulses", Value::from(4)),
                ("beats", Value::from(1)),
                ("attack", Value::from(16)),
                ("hold", Value::from(70)),
                ("release", Value::from(145)),
            ]),
            act(vec![
                ("t", Value::from(-1)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.92)),
                ("duration", Value::from(1100)),
            ]),
            act(vec![
                ("t", js::number(0.3)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(1200)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        Vec::new(),
    )
}

fn make_spectral_emergence(
    anchors: &Anchors,
    scores: &CommonScores,
    assess: &SafetyAssess,
) -> Value {
    let play_at = -7.2;
    let handoff_at = 1.0;
    let rate = assess.target_playback_rate;
    let b_start = round_f64(anchors.b_anchor - (handoff_at - play_at) * rate, 3.0).max(0.0);
    let score = 0.44
        + scores.beat_score * 0.12
        + scores.energy_score * 0.08
        + scores.bass_score * 0.08
        + scores.outro_completeness * 0.08
        + assess.musical_compatibility * 0.14
        - scores.style_texture_distance * 0.05;
    let mut anch = merge_obj(anchors.to_value(), assess.to_pairs());
    anch = merge_obj(
        anch,
        vec![
            ("bStart", js::number(b_start)),
            ("lead", js::number(-play_at)),
        ],
    );
    let cand = base_candidate(
        "spectral-emergence",
        score,
        (score + 0.06).min(0.94),
        Value::Array(vec![
            s_val("B groove emerges before its melody"),
            s_val("three spectrum stages preserve body before the full reveal"),
        ]),
        Vec::new(),
        anch,
        vec![
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("rate")),
                ("value", js::number(rate)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("spectrum")),
                ("low", js::number(0.82)),
                ("mid", js::number(0.18)),
                ("high", js::number(0.12)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(play_at + 0.2)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.58)),
                ("duration", Value::from(2400)),
                ("curve", s_val("equal-power-in")),
            ]),
            act(vec![
                ("t", js::number(-4.8)),
                ("deck", s_val("B")),
                ("op", s_val("spectrum")),
                ("low", js::number(0.86)),
                ("mid", js::number(0.58)),
                ("high", js::number(0.42)),
                ("duration", Value::from(1900)),
            ]),
            act(vec![
                ("t", js::number(-3.2)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.82)),
                ("duration", Value::from(1800)),
                ("curve", s_val("equal-power-in")),
            ]),
            act(vec![
                ("t", js::number(-2.2)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.18)),
                ("duration", Value::from(1400)),
            ]),
            act(vec![
                ("t", Value::from(-2)),
                ("deck", s_val("A")),
                ("op", s_val("duck")),
                ("bpm", js::number(assess.bpm_a)),
                ("depth", js::number(0.26)),
                ("pulses", Value::from(4)),
                ("beats", Value::from(1)),
                ("attack", Value::from(18)),
                ("hold", Value::from(65)),
                ("release", Value::from(140)),
            ]),
            act(vec![
                ("t", js::number(-0.8)),
                ("deck", s_val("B")),
                ("op", s_val("spectrum")),
                ("low", Value::from(1)),
                ("mid", Value::from(1)),
                ("high", Value::from(1)),
                ("duration", Value::from(900)),
            ]),
            act(vec![
                ("t", js::number(-1.8)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(2800)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("rate")),
                ("value", Value::from(1)),
                ("duration", Value::from(2400)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        Vec::new(),
    );
    merge_obj(
        cand,
        vec![(
            "fallbackTimeline",
            Value::Array(safety_fallback_tl(anchors.b_anchor)),
        )],
    )
}

fn make_quick_fade(anchors: &Anchors, scores: &CommonScores) -> Value {
    let lead = 2.6;
    let handoff_at = 1.0;
    let b_start = aligned_b_start(anchors.b_anchor, -lead, handoff_at);
    let score =
        0.24 + scores.beat_score * 0.32 + scores.energy_score * 0.16 + scores.bpm_score * 0.1;
    base_candidate(
        "quick-safe-fade",
        score,
        score.min(0.78),
        Value::Array(vec![s_val("fallback when longer overlap is risky")]),
        vec!["short transition"],
        merge_obj(
            anchors.to_value(),
            vec![("bStart", js::number(b_start)), ("lead", js::number(lead))],
        ),
        vec![
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-lead)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.76)),
                ("duration", Value::from(1800)),
            ]),
            act(vec![
                ("t", js::number(-0.6)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", js::number(0.2)),
                ("duration", Value::from(800)),
            ]),
            act(vec![
                ("t", js::number(0.3)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(600)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        Vec::new(),
    )
}

fn make_echo_out(anchors: &Anchors, scores: &CommonScores, assess: &SafetyAssess) -> Value {
    let play_at = -2.8;
    let handoff_at = 1.8;
    let b_start = aligned_b_start(anchors.b_anchor, play_at, handoff_at);
    let score = 0.4
        + scores.beat_score * 0.16
        + scores.energy_score * 0.08
        + scores.outro_completeness * 0.12
        + (1.0 - scores.style_texture_distance) * 0.04;
    let mut anch = merge_obj(anchors.to_value(), assess.to_pairs());
    anch = merge_obj(
        anch,
        vec![("bStart", js::number(b_start)), ("lead", js::number(2.8))],
    );
    let cand = base_candidate(
        "echo-out",
        score,
        (score + 0.08).min(0.9),
        Value::Array(vec![
            s_val("A echo tail masks the dry cut"),
            s_val("B enters on a protected short runway"),
        ]),
        Vec::new(),
        anch,
        vec![
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.15)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-1.4)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", Value::from(1)),
                ("duration", Value::from(1600)),
                ("curve", s_val("equal-power-in")),
            ]),
            act(vec![
                ("t", Value::from(-2)),
                ("deck", s_val("A")),
                ("op", s_val("echo")),
                ("enabled", Value::Bool(true)),
                ("bpm", js::number(assess.bpm_a)),
                ("delayBeats", js::number(0.5)),
                ("feedback", js::number(0.56)),
                ("wet", js::number(0.34)),
                ("duration", Value::from(180)),
            ]),
            act(vec![
                ("t", js::number(-1.4)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.45)),
                ("duration", Value::from(600)),
            ]),
            act(vec![
                ("t", js::number(-1.2)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", js::number(0.32)),
                ("duration", Value::from(1400)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", js::number(-0.4)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", Value::from(1)),
                ("duration", Value::from(800)),
            ]),
            act(vec![
                ("t", js::number(0.2)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(1400)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", js::number(0.7)),
                ("deck", s_val("A")),
                ("op", s_val("echo")),
                ("enabled", Value::Bool(false)),
                ("bpm", js::number(assess.bpm_a)),
                ("delayBeats", js::number(0.5)),
                ("feedback", js::number(0.56)),
                ("wet", js::number(0.34)),
                ("duration", Value::from(160)),
                ("tailMs", Value::from(1200)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        Vec::new(),
    );
    merge_obj(
        cand,
        vec![(
            "fallbackTimeline",
            Value::Array(safety_fallback_tl(anchors.b_anchor)),
        )],
    )
}

fn make_source_loop_roll(anchors: &Anchors, scores: &CommonScores, assess: &SafetyAssess) -> Value {
    let play_at = -3.2;
    let handoff_at = 0.8;
    let b_start = aligned_b_start(anchors.b_anchor, play_at, handoff_at);
    let loop_start = round_f64(anchors.a_exit - 4.0, 3.0).max(0.0);
    let score =
        0.36 + scores.beat_score * 0.18 + scores.energy_score * 0.12 + scores.bpm_score * 0.08;
    let cand = base_candidate(
        "source-loop-roll",
        score,
        (score + 0.08).min(0.86),
        Value::Array(vec![
            s_val("A source phrase tightens over three stages"),
            s_val("slip release preserves the original song position"),
        ]),
        vec!["requires stable source looping"],
        merge_obj(
            anchors.to_value(),
            vec![("bStart", js::number(b_start)), ("lead", Value::from(4))],
        ),
        vec![
            act(vec![
                ("t", Value::from(-4)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(true)),
                ("startAt", js::number(loop_start)),
                ("bpm", js::number(assess.bpm_a)),
                ("loopBeats", Value::from(4)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.12)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(-3)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.72)),
                ("duration", Value::from(2400)),
                ("curve", s_val("equal-power-in")),
            ]),
            act(vec![
                ("t", js::number(-2.4)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(true)),
                ("startAt", js::number(loop_start)),
                ("bpm", js::number(assess.bpm_a)),
                ("loopBeats", Value::from(2)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", js::number(-1.2)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(true)),
                ("startAt", js::number(loop_start)),
                ("bpm", js::number(assess.bpm_a)),
                ("loopBeats", Value::from(1)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", Value::from(-1)),
                ("deck", s_val("A")),
                ("op", s_val("duck")),
                ("bpm", js::number(assess.bpm_a)),
                ("depth", js::number(0.36)),
                ("pulses", Value::from(4)),
                ("beats", js::number(0.5)),
                ("attack", Value::from(12)),
                ("hold", Value::from(55)),
                ("release", Value::from(100)),
            ]),
            act(vec![
                ("t", js::number(-0.6)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(false)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", js::number(-0.5)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(700)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", js::number(-0.4)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", Value::from(1)),
                ("duration", Value::from(700)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        vec![
            ("audibleStart", Value::from(-4)),
            ("preRollDuration", Value::from(0)),
        ],
    );
    merge_obj(
        cand,
        vec![(
            "fallbackTimeline",
            Value::Array(safety_fallback_tl(anchors.b_anchor)),
        )],
    )
}

fn make_hook_teaser(anchors: &Anchors, scores: &CommonScores, assess: &SafetyAssess) -> Value {
    let final_play_at = -3.2;
    let handoff_at = 0.8;
    let b_start = aligned_b_start(anchors.b_anchor, final_play_at, handoff_at);
    let teaser_at = round_f64(anchors.b_anchor, 3.0).max(0.0);
    let score = 0.38
        + scores.beat_score * 0.12
        + scores.energy_score * 0.08
        + assess.musical_compatibility * 0.14;
    let cand = base_candidate(
        "hook-teaser",
        score,
        (score + 0.08).min(0.88),
        Value::Array(vec![
            s_val("B hook is previewed before its phrase-aligned landing"),
            s_val("the teaser clears before the final entry"),
        ]),
        vec!["requires a trusted isolated hook"],
        merge_obj(
            anchors.to_value(),
            vec![("bStart", js::number(b_start)), ("lead", Value::from(7))],
        ),
        vec![
            act(vec![
                ("t", Value::from(-7)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(teaser_at)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-6.8)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("highpass")),
                ("value", Value::from(1200)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(-7)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.32)),
                ("duration", Value::from(260)),
            ]),
            act(vec![
                ("t", js::number(-5.8)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(320)),
            ]),
            act(vec![
                ("t", js::number(-5.4)),
                ("deck", s_val("B")),
                ("op", s_val("stop")),
            ]),
            act(vec![
                ("t", js::number(final_play_at)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(final_play_at)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.12)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(-3)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.78)),
                ("duration", Value::from(2400)),
                ("curve", s_val("equal-power-in")),
            ]),
            act(vec![
                ("t", js::number(-1.8)),
                ("deck", s_val("A")),
                ("op", s_val("duck")),
                ("bpm", js::number(assess.bpm_a)),
                ("depth", js::number(0.28)),
                ("pulses", Value::from(4)),
                ("beats", Value::from(1)),
                ("attack", Value::from(18)),
                ("hold", Value::from(60)),
                ("release", Value::from(130)),
            ]),
            act(vec![
                ("t", js::number(-0.7)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.2)),
                ("duration", Value::from(600)),
            ]),
            act(vec![
                ("t", js::number(-0.5)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("none")),
                ("value", Value::from(0)),
                ("duration", Value::from(600)),
            ]),
            act(vec![
                ("t", js::number(-0.4)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", Value::from(1)),
                ("duration", Value::from(700)),
            ]),
            act(vec![
                ("t", js::number(-0.3)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(700)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        vec![
            ("audibleStart", Value::from(-7)),
            ("preRollDuration", Value::from(0)),
        ],
    );
    merge_obj(
        cand,
        vec![(
            "fallbackTimeline",
            Value::Array(safety_fallback_tl(anchors.b_anchor)),
        )],
    )
}

fn make_harmonic_double_drop(
    anchors: &Anchors,
    scores: &CommonScores,
    assess: &SafetyAssess,
) -> Value {
    let play_at = -1.6;
    let handoff_at = 0.6;
    let b_start = aligned_b_start(anchors.b_anchor, play_at, handoff_at);
    let score = 0.42
        + scores.beat_score * 0.12
        + scores.energy_score * 0.1
        + assess.musical_compatibility * 0.18;
    let cand = base_candidate(
        "harmonic-double-drop",
        score,
        (score + 0.08).min(0.94),
        Value::Array(vec![
            s_val("A and B land together on a tightly matched hook"),
            s_val("kick ducking protects the double drop"),
        ]),
        vec!["high impact recipe"],
        merge_obj(
            anchors.to_value(),
            vec![("bStart", js::number(b_start)), ("lead", js::number(1.6))],
        ),
        vec![
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(play_at)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.08)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(-1.3)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.82)),
                ("duration", Value::from(900)),
                ("curve", s_val("equal-power-in")),
            ]),
            act(vec![
                ("t", js::number(-0.8)),
                ("deck", s_val("A")),
                ("op", s_val("duck")),
                ("bpm", js::number(assess.bpm_a)),
                ("depth", js::number(0.42)),
                ("pulses", Value::from(4)),
                ("beats", js::number(0.5)),
                ("attack", Value::from(10)),
                ("hold", Value::from(55)),
                ("release", Value::from(95)),
            ]),
            act(vec![
                ("t", js::number(-0.45)),
                ("deck", s_val("A")),
                ("op", s_val("bass")),
                ("value", js::number(0.18)),
                ("duration", Value::from(320)),
            ]),
            act(vec![
                ("t", js::number(-0.2)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", Value::from(1)),
                ("duration", Value::from(320)),
            ]),
            act(vec![
                ("t", Value::from(0)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(420)),
                ("curve", s_val("equal-power-out")),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        Vec::new(),
    );
    merge_obj(
        cand,
        vec![(
            "fallbackTimeline",
            Value::Array(safety_fallback_tl(anchors.b_anchor)),
        )],
    )
}

fn make_tease_roll_double_drop(
    anchors: &Anchors,
    scores: &CommonScores,
    assess: &SafetyAssess,
    bass_handoff: &Value,
) -> Value {
    let teaser_at = -7.2;
    let final_play_at = -1.6;
    let handoff_at = 0.6;
    let fake_out_ms = 140;
    let four_beat_dur = 240.0 / assess.bpm_a.max(1.0);
    let loop_start = round_f64(anchors.a_exit - four_beat_dur, 3.0).max(0.0);
    let b_start = round_f64(anchors.b_anchor - (0.0 - final_play_at), 3.0).max(0.0);
    let fallback_tl = field(bass_handoff, "timeline")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let score = 0.44
        + scores.beat_score * 0.14
        + scores.energy_score * 0.1
        + assess.musical_compatibility * 0.16;
    let anch = merge_obj(
        anchors.to_value(),
        vec![
            ("bStart", js::number(b_start)),
            ("lead", js::number(7.2)),
            ("fakeOutMs", Value::from(fake_out_ms)),
            ("teaserUsed", Value::Bool(true)),
            ("bImpactOffset", Value::from(0)),
        ],
    );
    let cand = base_candidate(
        "tease-roll-double-drop",
        score,
        (score + 0.08).min(0.96),
        Value::Array(vec![
            s_val("B hook teaser previews the impact"),
            s_val("A source roll tightens into a protected double drop"),
        ]),
        vec!["high impact recipe"],
        anch,
        vec![
            act(vec![
                ("t", js::number(teaser_at)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(anchors.b_anchor)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(teaser_at)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("highpass")),
                ("value", Value::from(1200)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(teaser_at)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.1)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(-7)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", js::number(0.32)),
                ("duration", Value::from(220)),
            ]),
            act(vec![
                ("t", js::number(-6.1)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(180)),
            ]),
            act(vec![
                ("t", js::number(-5.8)),
                ("deck", s_val("B")),
                ("op", s_val("stop")),
            ]),
            act(vec![
                ("t", Value::from(-4)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(true)),
                ("startAt", js::number(loop_start)),
                ("bpm", js::number(assess.bpm_a)),
                ("loopBeats", Value::from(4)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", Value::from(-2)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(true)),
                ("startAt", js::number(loop_start)),
                ("bpm", js::number(assess.bpm_a)),
                ("loopBeats", Value::from(2)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", js::number(final_play_at)),
                ("deck", s_val("B")),
                ("op", s_val("play")),
                ("at", js::number(b_start)),
                ("volume", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(final_play_at)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("none")),
                ("value", Value::from(0)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(final_play_at)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", js::number(0.08)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(-1)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(true)),
                ("startAt", js::number(loop_start)),
                ("bpm", js::number(assess.bpm_a)),
                ("loopBeats", Value::from(1)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", js::number(-0.5)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(true)),
                ("startAt", js::number(loop_start)),
                ("bpm", js::number(assess.bpm_a)),
                ("loopBeats", js::number(0.5)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", js::number(-0.14)),
                ("deck", s_val("A")),
                ("op", s_val("loop")),
                ("enabled", Value::Bool(false)),
                ("slip", Value::Bool(true)),
            ]),
            act(vec![
                ("t", js::number(-0.14)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", js::number(0.08)),
                ("duration", Value::from(0)),
                ("optionalWhenLate", Value::Bool(true)),
                ("maxLateMs", Value::from(60)),
            ]),
            act(vec![
                ("t", Value::from(0)),
                ("deck", s_val("A")),
                ("op", s_val("volume")),
                ("value", Value::from(0)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(0)),
                ("deck", s_val("B")),
                ("op", s_val("filter")),
                ("type", s_val("none")),
                ("value", Value::from(0)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(0)),
                ("deck", s_val("B")),
                ("op", s_val("volume")),
                ("value", Value::from(1)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", Value::from(0)),
                ("deck", s_val("B")),
                ("op", s_val("bass")),
                ("value", Value::from(1)),
                ("duration", Value::from(0)),
            ]),
            act(vec![
                ("t", js::number(handoff_at)),
                ("deck", s_val("B")),
                ("op", s_val("handoff")),
            ]),
        ],
        vec![
            ("audibleStart", js::number(teaser_at)),
            ("preRollDuration", Value::from(0)),
        ],
    );
    merge_obj(
        cand,
        vec![
            ("fallbackTimeline", Value::Array(fallback_tl)),
            ("fallbackRecipe", s_val("bass-eq-handoff")),
        ],
    )
}

fn make_safety_long_blend(
    anchors: &Anchors,
    scores: &CommonScores,
    section_choice: &Value,
    assess: &SafetyAssess,
) -> Value {
    let exec = build_safety_timeline_for_anchors(&make_obj(vec![
        ("bLandingAt", js::number(anchors.b_anchor)),
        ("overlapClass", s_val(&assess.overlap_class)),
        ("overlapDuration", js::number(assess.overlap_duration)),
    ]));
    let lead = js_to_number(field(&exec, "lead"));
    let b_start = js_to_number(field(&exec, "bStart"));
    let runway_ok = field(&exec, "runwayAvailable") == &Value::Bool(true);
    let landing_err = field(&exec, "landingError").clone();
    let score = 0.48
        + scores.bpm_score * 0.08
        + scores.beat_score * 0.05
        + scores.outro_completeness * 0.08
        - scores.b_intro_aggression * 0.04
        - scores.style_texture_distance * 0.03;
    let tier = str_or_empty(field(field(section_choice, "evaluation"), "tier"));
    let mut risks = vec!["safety fallback"];
    if tier == "reject" {
        risks.push("masked rejected pair");
    }
    if scores.bass_score < 0.5 {
        risks.push("bass protected");
    }
    if scores.b_intro_aggression > 0.68 {
        risks.push("intro aggression masked");
    }
    if scores.style_texture_distance > 0.45 {
        risks.push("texture distance masked");
    }
    if !runway_ok {
        risks.push("insufficient B runway");
    }
    let mut anch = merge_obj(anchors.to_value(), assess.to_pairs());
    anch = merge_obj(
        anch,
        vec![
            ("bStart", js::number(b_start)),
            ("lead", js::number(lead)),
            ("runwayAvailable", Value::Bool(runway_ok)),
            ("landingError", landing_err.clone()),
            ("safetyFallback", Value::Bool(true)),
        ],
    );
    let tl = field(&exec, "timeline")
        .as_array()
        .cloned()
        .unwrap_or_default();
    base_candidate(
        "safety-long-blend",
        score,
        0.72,
        Value::Array(vec![
            s_val("universal conservative blend for weak or rejected pairs"),
            s_val("B enters from intro or low-density start instead of hook"),
            s_val("low end is delayed to avoid bass collision"),
        ]),
        risks,
        anch,
        tl,
        vec![
            ("runwayAvailable", Value::Bool(runway_ok)),
            ("landingError", landing_err),
        ],
    )
}

struct EligibilityCtx<'a> {
    assess: &'a SafetyAssess,
    route: &'a str,
    scores: &'a CommonScores,
    severe_overlap_risk: bool,
    section_tier: &'a str,
    section_risks: &'a [String],
    entry_type: &'a str,
    recent_recipes: &'a [String],
    source_duration: f64,
}

fn recipe_eligibility(candidate: &Value, ctx: &EligibilityCtx<'_>) -> (bool, &'static str, f64) {
    let EligibilityCtx {
        assess,
        route,
        scores,
        severe_overlap_risk,
        section_tier,
        section_risks,
        entry_type,
        recent_recipes,
        source_duration,
    } = *ctx;
    if field(field(candidate, "window"), "runwayAvailable") != &Value::Bool(true) {
        return (false, "insufficient B runway", 0.0);
    }
    let recipe = str_or_empty(field(candidate, "recipe"));
    if route == "clean-boundary-handoff" && recipe != "clean-boundary-handoff" {
        return (false, "clean route forbids foreground overlap", 0.0);
    }
    match recipe.as_str() {
        "clean-boundary-handoff" => {
            if route != "clean-boundary-handoff" {
                return (false, "clean route is not selected", 0.0);
            }
            let clean_struct = assess.exit_source == "structure"
                && assess.exit_confidence >= 0.55
                && matches!(
                    assess.exit_type.to_ascii_lowercase().as_str(),
                    "cadence-boundary"
                        | "post-hook-boundary"
                        | "phrase-boundary"
                        | "vocal-end-boundary"
                        | "release"
                        | "outro"
                        | "natural-tail"
                );
            if !assess.entry_trusted || !(assess.exit_trusted || clean_struct) {
                return (false, "entry or exit evidence is not trusted", 0.0);
            }
            (true, "", 0.5)
        }
        "safety-long-blend" => (false, "fallback only", 0.0),
        "intro-outro-long-blend" => {
            if !route.is_empty() && route != "structure-mix" {
                return (false, "route requires shorter overlap", 0.0);
            }
            if !assess.entry_trusted {
                return (false, "entry evidence is not trusted", 0.0);
            }
            if !assess.beat_grid_trusted {
                return (false, "beat grid is not trusted", 0.0);
            }
            if assess.relative_tempo_delta > 0.08 {
                return (false, "tempo delta exceeds long blend limit", 0.0);
            }
            if assess.overlap_class != "long" {
                return (false, "long overlap is not available", 0.0);
            }
            (true, "", 0.12)
        }
        "bass-eq-handoff" => {
            if route == "late-contrast-rise" || route == "terminal-rescue" {
                return (false, "route requires a short protected handoff", 0.0);
            }
            if !assess.entry_trusted {
                return (false, "entry evidence is not trusted", 0.0);
            }
            if !assess.beat_grid_trusted {
                return (false, "beat grid is not trusted", 0.0);
            }
            if assess.relative_tempo_delta > 0.12 {
                return (false, "tempo delta exceeds bass handoff limit", 0.0);
            }
            if assess.overlap_class == "short" {
                return (false, "bass handoff needs medium runway", 0.0);
            }
            (
                true,
                "",
                if route == "late-contrast-release" {
                    0.28
                } else {
                    0.18
                },
            )
        }
        "spectral-emergence" => {
            if route != "structure-mix" {
                return (
                    false,
                    "route does not support a staged spectrum reveal",
                    0.0,
                );
            }
            if !assess.entry_trusted || !assess.exit_trusted {
                return (false, "entry or exit evidence is not trusted", 0.0);
            }
            if !matches!(
                assess.exit_type.as_str(),
                "release" | "phrase-boundary" | "outro" | "natural-tail"
            ) {
                return (false, "exit is not a spectrum-safe release", 0.0);
            }
            if !assess.beat_grid_trusted
                || assess.tempo_family_delta > 0.06
                || !assess.tempo_lock_available
            {
                return (false, "beat or tempo evidence is unsafe", 0.0);
            }
            if !assess.musical_evidence
                || assess.musical_compatibility < 0.68
                || assess.key_compatibility < 0.58
            {
                return (false, "musical commonality is not strong enough", 0.0);
            }
            if scores.a_bass > 0.5 || scores.b_bass < 0.25 {
                return (
                    false,
                    "low-first reveal would cause weak or stacked bass",
                    0.0,
                );
            }
            if severe_overlap_risk {
                return (false, "vocal or style overlap is unsafe", 0.0);
            }
            (true, "", 0.4)
        }
        "filtered-pickup" => {
            if !assess.entry_trusted {
                return (false, "entry evidence is not trusted", 0.0);
            }
            if route == "terminal-rescue" || route == "late-contrast-release" {
                return (false, "route does not support an energy pickup", 0.0);
            }
            if !assess.beat_grid_trusted {
                return (false, "beat grid is not trusted", 0.0);
            }
            if assess.relative_tempo_delta > 0.1 {
                return (false, "tempo delta exceeds filtered pickup limit", 0.0);
            }
            let rising = route == "late-contrast-rise"
                || scores.b_energy > scores.a_energy + 0.08
                || scores.b_intro_aggression >= 0.58;
            if !rising {
                return (false, "no controlled energy rise", 0.0);
            }
            (
                true,
                "",
                if route == "late-contrast-rise" {
                    0.35
                } else {
                    0.08
                },
            )
        }
        "echo-out" => {
            let late_route = matches!(
                route,
                "late-contrast-rise" | "late-contrast-release" | "terminal-rescue"
            );
            if !late_route && !severe_overlap_risk {
                return (false, "echo is reserved for difficult transitions", 0.0);
            }
            let pref = if severe_overlap_risk {
                0.7
            } else if route == "late-contrast-release" {
                0.22
            } else {
                0.08
            };
            (true, "", pref)
        }
        "source-loop-roll" => {
            if route != "structure-mix" && route != "late-contrast-release" {
                return (false, "route does not support a loop roll", 0.0);
            }
            if !assess.entry_trusted || !assess.exit_trusted {
                return (false, "entry or exit evidence is not trusted", 0.0);
            }
            if !matches!(
                assess.exit_type.as_str(),
                "release" | "phrase-boundary" | "outro" | "natural-tail"
            ) {
                return (false, "exit is not a loop-safe phrase", 0.0);
            }
            if !assess.beat_grid_trusted {
                return (false, "beat grid is not trusted", 0.0);
            }
            if assess.relative_tempo_delta > 0.08 {
                return (false, "tempo delta exceeds loop roll limit", 0.0);
            }
            if assess.source_runway < 2.0 {
                return (false, "source runway is too short for loop release", 0.0);
            }
            if severe_overlap_risk {
                return (false, "vocal or style overlap is unsafe", 0.0);
            }
            (true, "", 0.16)
        }
        "hook-teaser" => {
            if route != "structure-mix" {
                return (false, "route does not support a hook teaser", 0.0);
            }
            if !assess.entry_trusted || !matches!(entry_type, "hook" | "chorus" | "drop") {
                return (false, "landing is not a trusted climax", 0.0);
            }
            if !assess.musical_evidence
                || assess.musical_compatibility < 0.72
                || assess.melody_similarity < 0.55
            {
                return (false, "musical evidence is not compatible enough", 0.0);
            }
            if !assess.beat_grid_trusted || assess.relative_tempo_delta > 0.1 {
                return (false, "beat or tempo evidence is unsafe", 0.0);
            }
            if severe_overlap_risk {
                return (false, "vocal or style overlap is unsafe", 0.0);
            }
            (true, "", 0.18)
        }
        "harmonic-double-drop" => {
            if route != "structure-mix" || section_tier != "magic" {
                return (false, "double drop requires a magic structure route", 0.0);
            }
            if !assess.entry_trusted || !matches!(entry_type, "hook" | "chorus" | "drop") {
                return (false, "landing is not a trusted climax", 0.0);
            }
            if !assess.musical_evidence
                || assess.musical_compatibility < 0.78
                || assess.key_compatibility < 0.72
            {
                return (false, "harmonic match is not tight enough", 0.0);
            }
            if !assess.beat_grid_trusted
                || assess.relative_tempo_delta > 0.06
                || scores.energy_score < 0.7
            {
                return (false, "beat, tempo, or energy match is unsafe", 0.0);
            }
            if severe_overlap_risk {
                return (false, "vocal or style overlap is unsafe", 0.0);
            }
            (true, "", 0.42)
        }
        "tease-roll-double-drop" => {
            if recent_recipes.iter().any(|r| r == &recipe) {
                return (false, "impact recipe cooldown", 0.0);
            }
            if route != "structure-mix" {
                return (false, "route does not support the impact recipe", 0.0);
            }
            if section_risks.iter().any(|r| r == "directionality mismatch") {
                return (false, "outgoing phrase direction is not loop-safe", 0.0);
            }
            if assess.entry_source == "fallback"
                || assess.entry_confidence < 0.78
                || !matches!(entry_type, "hook" | "chorus" | "drop")
            {
                return (false, "landing is not a trusted climax", 0.0);
            }
            if !assess.exit_trusted {
                return (false, "entry or exit evidence is not trusted", 0.0);
            }
            if !matches!(
                assess.exit_type.as_str(),
                "release" | "phrase-boundary" | "outro" | "natural-tail"
            ) {
                return (false, "exit is not a loop-safe phrase", 0.0);
            }
            if !assess.beat_grid_trusted || assess.relative_tempo_delta > 0.06 {
                return (false, "beat or tempo evidence is unsafe", 0.0);
            }
            let musical_clash = assess
                .musical_risks
                .iter()
                .any(|r| r == "harmonic-clash" || r == "melody-contour-contrast");
            if !assess.musical_evidence || assess.musical_compatibility < 0.72 || musical_clash {
                return (false, "musical evidence is not compatible enough", 0.0);
            }
            let four_beat_dur = 240.0 / assess.bpm_a.max(1.0);
            let source_exit = to_number(field(field(candidate, "anchors"), "aExit"), f64::NAN);
            let source_start = source_exit - four_beat_dur;
            if !source_start.is_finite() || source_start < 0.0 || source_exit > source_duration {
                return (false, "source runway is too short for four beats", 0.0);
            }
            if severe_overlap_risk {
                return (false, "vocal or style overlap is unsafe", 0.0);
            }
            (true, "", 0.56)
        }
        "quick-safe-fade" => (true, "", 0.04),
        _ => (false, "unsupported recipe", 0.0),
    }
}

fn chosen_overlap_diagnostics(
    candidate: &Value,
    fallback_class: &str,
    fallback_dur: f64,
) -> (String, f64) {
    let tl = field(candidate, "timeline")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let handoff = tl
        .iter()
        .rfind(|a| js_is_truthy(a) && str_or_empty(field(a, "op")) == "handoff");
    let play = tl.iter().rfind(|a| {
        js_is_truthy(a)
            && str_or_empty(field(a, "deck")) == "B"
            && str_or_empty(field(a, "op")) == "play"
            && handoff
                .is_none_or(|h| to_number(field(a, "t"), 0.0) <= to_number(field(h, "t"), 0.0))
    });
    let duration = match (play, handoff) {
        (Some(p), Some(h)) => round_f64(
            to_number(field(h, "t"), 0.0) - to_number(field(p, "t"), 0.0),
            3.0,
        ),
        _ => 0.0,
    };
    if duration.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return (fallback_class.to_string(), fallback_dur);
    }
    let oc = if duration <= 4.0 {
        "short"
    } else if duration <= 7.0 {
        "medium"
    } else {
        "long"
    };
    (oc.to_string(), duration)
}

pub fn plan_recipe_candidates(from_profile: &Value, to_profile: &Value, opts: &Value) -> Value {
    let anchors = pick_anchors(from_profile, to_profile, opts);
    let scores = common_scores(from_profile, to_profile, &anchors);
    let section_choice = field(opts, "sectionChoice");
    let section_eval = field(section_choice, "evaluation");
    let section_tier = str_or_empty(field(section_eval, "tier"));
    let section_risks: Vec<String> = field(section_eval, "risks")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let needs_safety_fallback = section_tier == "weak"
        || section_tier == "reject"
        || section_risks
            .iter()
            .any(|r| r == "directionality mismatch" || r == "style bridge mismatch");
    let route_policy = field(opts, "routePolicy");
    let route = str_or_empty(field(route_policy, "route"));

    let assess = safety_assessment(from_profile, to_profile, section_choice, route_policy);
    let safety = make_safety_long_blend(&anchors, &scores, section_choice, &assess);
    let severe_overlap_risk = section_risks
        .iter()
        .any(|r| r == "style bridge mismatch" || r == "vocal collision" || r == "vocal overlap");

    let bass_handoff = make_bass_handoff(&anchors, &scores, &assess);
    let tease_roll = make_tease_roll_double_drop(&anchors, &scores, &assess, &bass_handoff);

    let mut raw_cands = vec![safety.clone()];
    if route == "clean-boundary-handoff" {
        raw_cands.push(make_clean_boundary_handoff(
            &anchors,
            &scores,
            section_choice,
        ));
    }
    raw_cands.push(make_long_blend(&anchors, &scores));
    raw_cands.push(make_filtered_pickup(&anchors, &scores, &route, &assess));
    raw_cands.push(bass_handoff);
    raw_cands.push(make_spectral_emergence(&anchors, &scores, &assess));
    raw_cands.push(make_quick_fade(&anchors, &scores));
    raw_cands.push(make_echo_out(&anchors, &scores, &assess));
    raw_cands.push(make_source_loop_roll(&anchors, &scores, &assess));
    raw_cands.push(make_hook_teaser(&anchors, &scores, &assess));
    raw_cands.push(make_harmonic_double_drop(&anchors, &scores, &assess));
    raw_cands.push(tease_roll);

    let assess_pairs = assess.to_pairs();
    let mut candidates: Vec<Value> = raw_cands
        .into_iter()
        .map(|c| {
            let anch = merge_obj(field(&c, "anchors").clone(), assess_pairs.clone());
            merge_obj(c, vec![("anchors", anch)])
        })
        .collect();
    candidates.sort_by(|a, b| {
        js_to_number(field(b, "score"))
            .total_cmp(&js_to_number(field(a, "score")))
            .then_with(|| {
                js_to_number(field(b, "confidence"))
                    .total_cmp(&js_to_number(field(a, "confidence")))
            })
    });

    let entry_type = str_or_empty(field(field(section_choice, "entry"), "type"));
    let recent_recipes: Vec<String> = field(opts, "recentRecipes")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let source_duration = to_number(field(from_profile, "duration"), 0.0).max(0.0);

    let cands_with_elig: Vec<Value> = candidates
        .into_iter()
        .map(|c| {
            let elig_ctx = EligibilityCtx {
                assess: &assess,
                route: &route,
                scores: &scores,
                severe_overlap_risk,
                section_tier: &section_tier,
                section_risks: &section_risks,
                entry_type: &entry_type,
                recent_recipes: &recent_recipes,
                source_duration,
            };
            let (elig, reason, pref) = recipe_eligibility(&c, &elig_ctx);
            let sel_score = round_f64(js_to_number(field(&c, "score")) + pref, 3.0);
            merge_obj(
                c,
                vec![
                    ("eligible", Value::Bool(elig)),
                    ("eligibilityReason", s_val(reason)),
                    ("selectionScore", js::number(sel_score)),
                ],
            )
        })
        .collect();

    let mut eligible: Vec<Value> = cands_with_elig
        .iter()
        .filter(|c| field(c, "eligible") == &Value::Bool(true))
        .cloned()
        .collect();
    eligible.sort_by(|a, b| {
        js_to_number(field(b, "selectionScore"))
            .total_cmp(&js_to_number(field(a, "selectionScore")))
            .then_with(|| {
                js_to_number(field(b, "confidence"))
                    .total_cmp(&js_to_number(field(a, "confidence")))
            })
    });

    let safety_cand = cands_with_elig
        .iter()
        .find(|c| str_or_empty(field(c, "recipe")) == "safety-long-blend")
        .cloned()
        .unwrap_or(safety);
    let preserve_unrouted_safety =
        route.is_empty() && (needs_safety_fallback || !assess.entry_trusted);
    let chosen = if preserve_unrouted_safety {
        safety_cand
    } else {
        eligible.first().cloned().unwrap_or(safety_cand)
    };
    let (chosen_oc, chosen_od) =
        chosen_overlap_diagnostics(&chosen, &assess.overlap_class, assess.overlap_duration);

    let opt_r = |v: f64| {
        if v.is_finite() {
            js::number(round_f64(v, 3.0))
        } else {
            Value::Null
        }
    };
    let chosen_win = field(&chosen, "window");
    let eligible_recipes: Vec<Value> = eligible
        .iter()
        .map(|c| field(c, "recipe").clone())
        .collect();
    let rejected_recipes: Vec<Value> = cands_with_elig
        .iter()
        .filter(|c| field(c, "eligible") != &Value::Bool(true))
        .map(|c| {
            make_obj(vec![
                ("recipe", field(c, "recipe").clone()),
                ("reason", field(c, "eligibilityReason").clone()),
            ])
        })
        .collect();

    let diagnostics = make_obj(vec![
        ("aEnergy", js::number(round_f64(scores.a_energy, 3.0))),
        ("bEnergy", js::number(round_f64(scores.b_energy, 3.0))),
        ("aBass", js::number(round_f64(scores.a_bass, 3.0))),
        ("bBass", js::number(round_f64(scores.b_bass, 3.0))),
        ("beatScore", js::number(round_f64(scores.beat_score, 3.0))),
        ("aDownbeatOffset", opt_r(anchors.a_downbeat_offset)),
        ("bDownbeatOffset", opt_r(anchors.b_downbeat_offset)),
        ("downbeatOffset", opt_r(anchors.downbeat_offset)),
        (
            "energyScore",
            js::number(round_f64(scores.energy_score, 3.0)),
        ),
        ("bassScore", js::number(round_f64(scores.bass_score, 3.0))),
        ("bpmScore", js::number(round_f64(scores.bpm_score, 3.0))),
        (
            "outroCompleteness",
            js::number(round_f64(scores.outro_completeness, 3.0)),
        ),
        (
            "bIntroAggression",
            js::number(round_f64(scores.b_intro_aggression, 3.0)),
        ),
        (
            "styleTextureDistance",
            js::number(round_f64(scores.style_texture_distance, 3.0)),
        ),
        ("entrySource", s_val(&assess.entry_source)),
        ("entryConfidence", js::number(assess.entry_confidence)),
        ("entryTrusted", Value::Bool(assess.entry_trusted)),
        ("exitType", s_val(&assess.exit_type)),
        ("exitConfidence", js::number(assess.exit_confidence)),
        ("exitTrusted", Value::Bool(assess.exit_trusted)),
        ("sourceRunway", js::number(assess.source_runway)),
        ("bpmA", js::number(assess.bpm_a)),
        ("bpmB", js::number(assess.bpm_b)),
        (
            "relativeTempoDelta",
            js::number(assess.relative_tempo_delta),
        ),
        ("normalizedBpmB", js::number(assess.normalized_bpm_b)),
        ("tempoScale", js::number(assess.tempo_scale)),
        ("tempoFamilyDelta", js::number(assess.tempo_family_delta)),
        ("passiveTempoDelta", js::number(assess.passive_tempo_delta)),
        (
            "targetPlaybackRate",
            js::number(assess.target_playback_rate),
        ),
        (
            "tempoLockAvailable",
            Value::Bool(assess.tempo_lock_available),
        ),
        ("beatGridTrusted", Value::Bool(assess.beat_grid_trusted)),
        ("musicalEvidence", Value::Bool(assess.musical_evidence)),
        (
            "musicalCompatibility",
            js::number(round_f64(assess.musical_compatibility, 3.0)),
        ),
        (
            "harmonicSimilarity",
            js::number(round_f64(assess.harmonic_similarity, 3.0)),
        ),
        (
            "keyCompatibility",
            js::number(round_f64(assess.key_compatibility, 3.0)),
        ),
        (
            "melodySimilarity",
            js::number(round_f64(assess.melody_similarity, 3.0)),
        ),
        ("overlapClass", s_val(&chosen_oc)),
        ("overlapDuration", js::number(chosen_od)),
        (
            "runwayAvailable",
            field(chosen_win, "runwayAvailable").clone(),
        ),
        ("landingError", field(chosen_win, "landingError").clone()),
        ("eligibleRecipes", Value::Array(eligible_recipes)),
        ("rejectedRecipes", Value::Array(rejected_recipes)),
    ]);

    make_obj(vec![
        ("chosen", chosen),
        ("candidates", Value::Array(cands_with_elig)),
        ("diagnostics", diagnostics),
    ])
}
