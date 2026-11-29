use crate::js;
use crate::port::helpers::{clamp, field, finite_or_null, make_obj, str_or_empty};
use serde_json::Value;

fn first_finite(values: &[&Value]) -> Option<f64> {
    for v in values {
        if let Some(n) = finite_or_null(v) {
            return Some(n);
        }
    }
    None
}

fn bar_time(bar: &Value) -> Option<f64> {
    first_finite(&[field(bar, "start"), field(bar, "time")])
}

fn nearest_bar(profile: &Value, target: f64) -> Option<&Value> {
    let bars: Vec<&Value> = field(profile, "bars")
        .as_array()?
        .iter()
        .filter(|b| bar_time(b).is_some())
        .collect();
    let mut best: Option<&Value> = None;
    let mut best_dist = f64::INFINITY;
    for b in bars {
        let d = (bar_time(b).unwrap_or(0.0) - target).abs();
        if best.is_none() || d < best_dist {
            best = Some(b);
            best_dist = d;
        }
    }
    best
}

fn choose_exit(exits: &[Value]) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for exit in exits {
        if str_or_empty(field(exit, "source")) == "fallback" {
            continue;
        }
        let Some(time) = finite_or_null(field(exit, "time")) else {
            continue;
        };
        let t = str_or_empty(field(exit, "type")).to_ascii_lowercase();
        let conf = finite_or_null(field(exit, "confidence")).unwrap_or(0.0);
        let late = finite_or_null(field(exit, "latePenalty")).unwrap_or(0.0);
        let source_score = if str_or_empty(field(exit, "source")) == "fallback" {
            0.0
        } else {
            100.0
        };
        let score = source_score + if t == "release" { 10.0 } else { 0.0 } + conf - late;
        if best.is_none_or(|(_, bs)| score > bs) {
            best = Some((time, score));
        }
    }
    best.map(|(t, _)| t)
}

fn choose_entry(entries: &[Value]) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for entry in entries {
        if str_or_empty(field(entry, "source")) == "fallback" {
            continue;
        }
        let Some(time) = first_finite(&[field(entry, "landingAt"), field(entry, "time")]) else {
            continue;
        };
        let conf = finite_or_null(field(entry, "confidence")).unwrap_or(0.0);
        let source_score = if str_or_empty(field(entry, "source")) == "fallback" {
            0.0
        } else {
            100.0
        };
        let score = source_score + conf;
        if best.is_none_or(|(_, bs)| score > bs) {
            best = Some((time, score));
        }
    }
    best.map(|(t, _)| t)
}

fn preferred_exit_range(base_min: f64, base_max: f64, protected_ratio: f64) -> Value {
    let lower = base_min.max(protected_ratio);
    let upper = base_max.max(lower);
    Value::Array(vec![js::number(lower), js::number(upper)])
}

fn terminal_policy(protected_ratio: f64, reasons: Vec<String>, metrics: Value) -> Value {
    make_obj(vec![
        ("route", Value::String("terminal-rescue".to_string())),
        ("compatibilityClass", Value::String("uncertain".to_string())),
        ("contrastDirection", Value::String("unknown".to_string())),
        (
            "preferredExitRange",
            preferred_exit_range(0.88, 0.96, protected_ratio),
        ),
        (
            "entryPolicy",
            Value::String("start-or-downbeat".to_string()),
        ),
        ("overlapClass", Value::String("short".to_string())),
        ("recipe", Value::String("terminal-rescue".to_string())),
        (
            "reasons",
            Value::Array(reasons.into_iter().take(4).map(Value::String).collect()),
        ),
        ("metrics", metrics),
    ])
}

pub fn classify_transition_route(opts: &Value) -> Value {
    let from_profile = field(opts, "fromProfile");
    let to_profile = field(opts, "toProfile");
    let exits = field(opts, "exits")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let entries = field(opts, "entries")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let risks: Vec<String> = field(opts, "risks")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let directionality_mismatch = if risks.iter().any(|r| r == "directionality mismatch") {
        1
    } else {
        0
    };
    let style_bridge_mismatch = risks.iter().any(|r| r == "style bridge mismatch");
    let duration_a = finite_or_null(field(from_profile, "duration"));
    let duration_b = finite_or_null(field(to_profile, "duration"));
    let bpm_a = finite_or_null(field(from_profile, "bpm"));
    let bpm_b = finite_or_null(field(to_profile, "bpm"));
    let (tempo_known, tempo_delta) = match (bpm_a, bpm_b) {
        (Some(a), Some(b)) if a > 0.0 && b > 0.0 => (1, (a - b).abs() / a.max(b)),
        _ => (0, 1.0),
    };
    let protected_ratio = clamp(
        finite_or_null(field(opts, "protectedUntil")).unwrap_or(0.0)
            / duration_a.unwrap_or(0.0).max(1.0),
        0.0,
        1.0,
    );
    let base_metrics = make_obj(vec![
        ("fromSnap", Value::from(0)),
        ("toSnap", Value::from(0)),
        ("snapDelta", Value::from(0)),
        ("energyDelta", Value::from(0)),
        ("tempoDelta", js::number(tempo_delta)),
        ("tempoKnown", Value::from(tempo_known)),
        (
            "directionalityMismatch",
            Value::from(directionality_mismatch),
        ),
    ]);

    if duration_a.is_none_or(|d| d <= 0.0) || duration_b.is_none_or(|d| d <= 0.0) {
        return terminal_policy(
            protected_ratio,
            vec!["invalid-duration".to_string()],
            base_metrics,
        );
    }
    if tempo_known == 0 {
        return terminal_policy(
            protected_ratio,
            vec!["invalid-bpm".to_string()],
            base_metrics,
        );
    }
    let Some(exit_time) = choose_exit(exits) else {
        return terminal_policy(
            protected_ratio,
            vec!["missing-structure".to_string()],
            base_metrics,
        );
    };
    let Some(entry_time) = choose_entry(entries) else {
        return terminal_policy(
            protected_ratio,
            vec!["missing-structure".to_string()],
            base_metrics,
        );
    };

    let Some(from_bar) = nearest_bar(from_profile, exit_time) else {
        return terminal_policy(
            protected_ratio,
            vec!["missing-analysis".to_string()],
            base_metrics,
        );
    };
    let Some(to_bar) = nearest_bar(to_profile, entry_time) else {
        return terminal_policy(
            protected_ratio,
            vec!["missing-analysis".to_string()],
            base_metrics,
        );
    };
    let from_snap = first_finite(&[field(from_bar, "snapDensity"), field(from_bar, "snap")]);
    let to_snap = first_finite(&[field(to_bar, "snapDensity"), field(to_bar, "snap")]);
    let from_energy = finite_or_null(field(from_bar, "energy"));
    let to_energy = finite_or_null(field(to_bar, "energy"));
    let (Some(fs), Some(ts), Some(fe), Some(te)) = (from_snap, to_snap, from_energy, to_energy)
    else {
        return terminal_policy(
            protected_ratio,
            vec!["missing-analysis".to_string()],
            base_metrics,
        );
    };

    let snap_delta = ts - fs;
    let energy_delta = te - fe;
    let metrics = make_obj(vec![
        ("fromSnap", js::number(fs)),
        ("toSnap", js::number(ts)),
        ("snapDelta", js::number(snap_delta)),
        ("energyDelta", js::number(energy_delta)),
        ("tempoDelta", js::number(tempo_delta)),
        ("tempoKnown", Value::from(tempo_known)),
        (
            "directionalityMismatch",
            Value::from(directionality_mismatch),
        ),
    ]);
    let mut reasons = if directionality_mismatch == 1 {
        vec!["directionality-mismatch".to_string()]
    } else {
        Vec::new()
    };
    if style_bridge_mismatch && tempo_delta >= 0.18 {
        reasons.push("style-bridge-mismatch".to_string());
        return terminal_policy(protected_ratio, reasons, metrics);
    }

    let urgent_rise = ts >= 0.42 && snap_delta >= 0.18;
    let urgent_release = fs >= 0.42 && snap_delta <= -0.18;
    let secondary_rise = energy_delta >= 0.25
        && tempo_delta >= 0.08
        && (directionality_mismatch == 1 || snap_delta > 0.0);
    let secondary_release = energy_delta <= -0.25
        && tempo_delta >= 0.08
        && (directionality_mismatch == 1 || snap_delta < 0.0);

    if urgent_rise || secondary_rise {
        reasons.push(
            if urgent_rise {
                "snap-rise"
            } else {
                "energy-tempo-rise"
            }
            .to_string(),
        );
        return make_obj(vec![
            ("route", Value::String("late-contrast-rise".to_string())),
            ("compatibilityClass", Value::String("contrast".to_string())),
            ("contrastDirection", Value::String("rising".to_string())),
            (
                "preferredExitRange",
                preferred_exit_range(0.75, 0.9, protected_ratio),
            ),
            ("entryPolicy", Value::String("filtered-runway".to_string())),
            ("overlapClass", Value::String("short".to_string())),
            ("recipe", Value::String("late-contrast-rise".to_string())),
            (
                "reasons",
                Value::Array(reasons.into_iter().take(4).map(Value::String).collect()),
            ),
            ("metrics", metrics),
        ]);
    }

    if urgent_release || secondary_release {
        reasons.push(
            if urgent_release {
                "snap-release"
            } else {
                "energy-tempo-release"
            }
            .to_string(),
        );
        return make_obj(vec![
            ("route", Value::String("late-contrast-release".to_string())),
            ("compatibilityClass", Value::String("contrast".to_string())),
            ("contrastDirection", Value::String("falling".to_string())),
            (
                "preferredExitRange",
                preferred_exit_range(0.72, 0.9, protected_ratio),
            ),
            ("entryPolicy", Value::String("quiet-runway".to_string())),
            ("overlapClass", Value::String("short-or-medium".to_string())),
            ("recipe", Value::String("late-contrast-release".to_string())),
            (
                "reasons",
                Value::Array(reasons.into_iter().take(4).map(Value::String).collect()),
            ),
            ("metrics", metrics),
        ]);
    }

    if field(opts, "enableCleanBoundary") == &Value::Bool(true)
        && field(field(opts, "overlapEvidence"), "safe") != &Value::Bool(true)
    {
        reasons.push("overlap-evidence-absent".to_string());
        return make_obj(vec![
            ("route", Value::String("clean-boundary-handoff".to_string())),
            (
                "compatibilityClass",
                Value::String("conservative".to_string()),
            ),
            ("contrastDirection", Value::String("balanced".to_string())),
            (
                "preferredExitRange",
                preferred_exit_range(0.32, 0.78, protected_ratio),
            ),
            ("entryPolicy", Value::String("natural-boundary".to_string())),
            ("overlapClass", Value::String("none".to_string())),
            (
                "recipe",
                Value::String("clean-boundary-handoff".to_string()),
            ),
            (
                "reasons",
                Value::Array(reasons.into_iter().take(4).map(Value::String).collect()),
            ),
            ("metrics", metrics),
        ]);
    }

    make_obj(vec![
        ("route", Value::String("structure-mix".to_string())),
        (
            "compatibilityClass",
            Value::String("compatible".to_string()),
        ),
        ("contrastDirection", Value::String("balanced".to_string())),
        (
            "preferredExitRange",
            preferred_exit_range(0.32, 0.78, protected_ratio),
        ),
        ("entryPolicy", Value::String("best-supported".to_string())),
        ("overlapClass", Value::String("adaptive".to_string())),
        ("recipe", Value::String("structure-window".to_string())),
        (
            "reasons",
            Value::Array(reasons.into_iter().map(Value::String).collect()),
        ),
        ("metrics", metrics),
    ])
}
