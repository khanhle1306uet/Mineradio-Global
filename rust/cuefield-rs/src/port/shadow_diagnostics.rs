use crate::js;
use crate::port::helpers::{average, field, finite_or_null, make_obj, median_even, round_eps};
use serde_json::Value;

const PHRASE_BAR_COUNTS: [usize; 4] = [4, 8, 16, 32];

fn finite_or(v: &Value, fallback: f64) -> f64 {
    finite_or_null(v).unwrap_or(fallback)
}

fn clamp01(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn round_sd(value: f64, digits: i32) -> f64 {
    let number = if value.is_finite() { value } else { 0.0 };
    round_eps(number, digits)
}

struct BarNorm {
    start: f64,
    energy: f64,
    body_density: f64,
    snap_density: f64,
    beat_stability: f64,
}

fn normalized_bars(profile: &Value) -> Vec<BarNorm> {
    let Some(arr) = field(profile, "bars").as_array() else {
        return Vec::new();
    };
    let mut bars: Vec<BarNorm> = arr
        .iter()
        .filter_map(|bar| {
            let start = finite_or_null(field(bar, "start"))?;
            let end = finite_or_null(field(bar, "end"))?;
            if end <= start {
                return None;
            }
            Some(BarNorm {
                start,
                energy: finite_or(field(bar, "energy"), 0.0),
                body_density: finite_or(field(bar, "bodyDensity"), 0.0),
                snap_density: finite_or(field(bar, "snapDensity"), 0.0),
                beat_stability: clamp01(finite_or(field(bar, "beatStability"), 0.0)),
            })
        })
        .collect();
    bars.sort_by(|a, b| a.start.total_cmp(&b.start));
    bars
}

fn boundary_lift(prev: &BarNorm, curr: &BarNorm) -> f64 {
    let energy = (curr.energy - prev.energy).max(0.0) * 1.6;
    let body = (curr.body_density - prev.body_density).max(0.0) * 0.9;
    let snap = (curr.snap_density - prev.snap_density).max(0.0) * 0.9;
    clamp01(energy + body + snap)
}

struct PhraseCand {
    bar_count: usize,
    offset_bars: usize,
    boundaries: usize,
    stability: f64,
    score: f64,
}

fn phrase_shadow(profile: &Value) -> Value {
    let bars = normalized_bars(profile);
    let mut candidates: Vec<PhraseCand> = Vec::new();
    for &bar_count in &PHRASE_BAR_COUNTS {
        if bars.len() < bar_count * 2 {
            continue;
        }
        let max_offset = (bar_count - 1).min(bars.len() - bar_count * 2);
        for offset_bars in 0..=max_offset {
            let mut boundaries = Vec::new();
            let mut idx = offset_bars + bar_count;
            while idx < bars.len() {
                boundaries.push(boundary_lift(&bars[idx - 1], &bars[idx]));
                idx += bar_count;
            }
            if boundaries.is_empty() {
                continue;
            }
            let complete_groups = (bars.len() - offset_bars) / bar_count;
            let coverage = clamp01(((complete_groups * bar_count) as f64) / (bars.len() as f64));
            let stabs: Vec<f64> = bars[offset_bars..offset_bars + complete_groups * bar_count]
                .iter()
                .map(|b| b.beat_stability)
                .collect();
            let stability = average(&stabs);
            let evidence = clamp01((boundaries.len() as f64) / 3.0);
            let novelty = average(&boundaries);
            let score = clamp01(
                (stability * 0.35 + novelty * 0.45 + coverage * 0.2) * (0.55 + evidence * 0.45),
            );
            candidates.push(PhraseCand {
                bar_count,
                offset_bars,
                boundaries: boundaries.len(),
                stability,
                score,
            });
        }
    }
    candidates.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.boundaries.cmp(&a.boundaries))
            .then_with(|| a.bar_count.cmp(&b.bar_count))
            .then_with(|| a.offset_bars.cmp(&b.offset_bars))
    });
    match candidates.first() {
        None => make_obj(vec![
            ("selectedBars", Value::from(8)),
            ("offsetBars", Value::from(0)),
            ("confidence", Value::from(0)),
            ("candidateCount", Value::from(0)),
            ("stable", Value::Bool(false)),
        ]),
        Some(sel) => {
            let confidence = round_sd(sel.score, 3);
            make_obj(vec![
                ("selectedBars", Value::from(sel.bar_count as u64)),
                ("offsetBars", Value::from(sel.offset_bars as u64)),
                ("confidence", js::number(confidence)),
                ("candidateCount", Value::from(candidates.len() as u64)),
                (
                    "stable",
                    Value::Bool(sel.boundaries >= 2 && sel.stability >= 0.7 && confidence >= 0.65),
                ),
            ])
        }
    }
}

fn tempo_shadow(profile: &Value) -> (Option<f64>, bool, Value) {
    let mut times: Vec<f64> = field(profile, "beats")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|b| finite_or_null(field(b, "time")))
        .collect();
    times.sort_by(f64::total_cmp);
    let mut intervals = Vec::new();
    for i in 1..times.len() {
        let interval = times[i] - times[i - 1];
        if (0.15..=2.0).contains(&interval) {
            intervals.push(interval);
        }
    }
    let Some(median_step) = median_even(&intervals) else {
        return (
            None,
            false,
            make_obj(vec![
                ("medianStep", Value::Null),
                ("localBpm", Value::Null),
                ("driftRatio", Value::Null),
                ("confidence", Value::from(0)),
                ("stable", Value::Bool(false)),
            ]),
        );
    };
    let devs: Vec<f64> = intervals
        .iter()
        .map(|&iv| (iv - median_step).abs())
        .collect();
    let deviation = median_even(&devs).unwrap_or(0.0);
    let drift_ratio = deviation / median_step;
    let confidence =
        clamp01(((intervals.len() as f64) / 32.0) * (1.0 - clamp01(drift_ratio * 4.0)));
    let stable = intervals.len() >= 16 && drift_ratio <= 0.025 && confidence >= 0.65;
    let obj = make_obj(vec![
        ("medianStep", js::number(round_sd(median_step, 6))),
        ("localBpm", js::number(round_sd(60.0 / median_step, 2))),
        ("driftRatio", js::number(round_sd(drift_ratio, 6))),
        ("confidence", js::number(round_sd(confidence, 3))),
        ("stable", Value::Bool(stable)),
    ]);
    (Some(median_step), stable, obj)
}

fn downbeat_shadow(profile: &Value, median_step: Option<f64>, tempo_stable: bool) -> Value {
    let mut downbeats: Vec<(f64, f64)> = field(profile, "downbeats")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|b| {
            let t = finite_or_null(field(b, "time"))?;
            let c = clamp01(finite_or(field(b, "confidence"), 0.0));
            Some((t, c))
        })
        .collect();
    downbeats.sort_by(|a, b| a.0.total_cmp(&b.0));

    let Some(step) = median_step else {
        return make_obj(vec![
            ("confidence", Value::from(0)),
            ("phaseErrorMs", Value::Null),
            ("stable", Value::Bool(false)),
        ]);
    };
    if downbeats.len() < 2 {
        return make_obj(vec![
            ("confidence", Value::from(0)),
            ("phaseErrorMs", Value::Null),
            ("stable", Value::Bool(false)),
        ]);
    }
    let expected_bar = step * 4.0;
    let mut errors = Vec::new();
    for i in 1..downbeats.len() {
        let interval = downbeats[i].0 - downbeats[i - 1].0;
        let bars = js::math_round(interval / expected_bar).max(1.0);
        errors.push((interval - expected_bar * bars).abs());
    }
    let phase_error_ms = median_even(&errors).unwrap_or(0.0) * 1000.0;
    let confs: Vec<f64> = downbeats.iter().map(|d| d.1).collect();
    let confidence = clamp01(
        average(&confs)
            * clamp01(((downbeats.len() - 1) as f64) / 8.0)
            * (1.0 - clamp01(phase_error_ms / 120.0)),
    );
    make_obj(vec![
        ("confidence", js::number(round_sd(confidence, 3))),
        ("phaseErrorMs", js::number(round_sd(phase_error_ms, 3))),
        (
            "stable",
            Value::Bool(
                tempo_stable
                    && downbeats.len() >= 4
                    && phase_error_ms <= 40.0
                    && confidence >= 0.65,
            ),
        ),
    ])
}

fn loudness_shadow(profile: &Value) -> Value {
    let metrics = field(profile, "audioMetrics");
    let short_term = finite_or_null(field(metrics, "shortTermLufs"));
    let true_peak = finite_or_null(field(metrics, "truePeakDbtp"));
    match (short_term, true_peak) {
        (Some(lufs), Some(peak))
            if (-80.0..=6.0).contains(&lufs) && (-80.0..=6.0).contains(&peak) =>
        {
            make_obj(vec![
                ("available", Value::Bool(true)),
                ("shortTermLufs", js::number(round_sd(lufs, 3))),
                ("truePeakDbtp", js::number(round_sd(peak, 3))),
                ("reason", Value::String(String::new())),
            ])
        }
        _ => make_obj(vec![
            ("available", Value::Bool(false)),
            ("shortTermLufs", Value::Null),
            ("truePeakDbtp", Value::Null),
            (
                "reason",
                Value::String("measurement-unavailable".to_string()),
            ),
        ]),
    }
}

pub fn build_shadow_diagnostics(profile: &Value) -> Value {
    let (median_step, tempo_stable, tempo) = tempo_shadow(profile);
    make_obj(vec![
        ("schema", Value::String("cuefield-shadow-v1".to_string())),
        ("phrase", phrase_shadow(profile)),
        ("tempo", tempo),
        (
            "downbeat",
            downbeat_shadow(profile, median_step, tempo_stable),
        ),
        ("loudness", loudness_shadow(profile)),
    ])
}
