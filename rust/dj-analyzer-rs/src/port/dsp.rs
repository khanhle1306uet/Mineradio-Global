use crate::js;
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::BTreeMap;

/// Converts a JSON value to `f64` using JavaScript `Number(v)` semantics.
pub fn js_to_number(v: &Value) -> f64 {
    if let Some(n) = js::as_number(v) {
        return n;
    }
    match v {
        Value::Null => 0.0,
        Value::Bool(true) => 1.0,
        Value::Bool(false) => 0.0,
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                0.0
            } else if arr.len() == 1 {
                js_to_number(&arr[0])
            } else {
                f64::NAN
            }
        }
        Value::Object(map) => {
            if js::is_undefined(v) {
                f64::NAN
            } else if let Some(units) = js::string_units(v) {
                let _ = units;
                f64::NAN
            } else {
                let _ = map;
                f64::NAN
            }
        }
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
    }
}

/// Returns whether a JSON value is truthy in JavaScript.
pub fn js_is_truthy(v: &Value) -> bool {
    if js::is_undefined(v) {
        return false;
    }
    if let Some(n) = js::as_number(v) {
        return n != 0.0 && !n.is_nan();
    }
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Converts a JSON value to `f64` with JS `Number(v) || 0` semantics.
pub fn num_or_zero(v: &Value) -> f64 {
    let n = js_to_number(v);
    if n.is_nan() || n == 0.0 { 0.0 } else { n }
}

/// Clamps a value to `[0.0, 1.0]`.
pub fn clamp01(v: f64) -> f64 {
    let x = if v.is_nan() || v == 0.0 { 0.0 } else { v };
    x.clamp(0.0, 1.0)
}

/// Clamps a value to `[min, max]` matching JS `clampRange`.
pub fn clamp_range(v: f64, min: f64, max: f64) -> f64 {
    let x = if v.is_nan() || v == 0.0 { 0.0 } else { v };
    x.clamp(min, max)
}

/// Wraps a finite or non-finite f64 into a `serde_json::Value` using JS markers where needed.
pub fn f64_to_json(v: f64) -> Value {
    if v == 0.0 && v.is_sign_negative() {
        Value::from(0)
    } else {
        js::number(v)
    }
}

/// Computes the `p`th percentile over up to `max_samples` evenly spaced items.
pub fn percentile(arr: &[f64], p: f64, max_samples: usize) -> f64 {
    let len = arr.len();
    if len == 0 {
        return 0.001;
    }
    let max_samples = if max_samples == 0 { 16000 } else { max_samples };
    let mut sample: Vec<f64> = if len <= max_samples {
        arr.to_vec()
    } else {
        let mut out = Vec::with_capacity(max_samples);
        let step = (len - 1) as f64 / (max_samples - 1) as f64;
        for i in 0..max_samples {
            let idx = (len - 1).min((i as f64 * step).floor() as usize);
            let val = arr[idx];
            out.push(if val.is_nan() || val == 0.0 { 0.0 } else { val });
        }
        out
    };
    sample.sort_by(f64::total_cmp);
    let raw_idx = (sample.len() as f64 * p).floor() as isize;
    let idx = raw_idx.clamp(0, sample.len() as isize - 1) as usize;
    let v = sample[idx];
    if v == 0.0 || v.is_nan() { 0.001 } else { v }
}

/// Returns the upper median matching JS `median(vals)`.
pub fn median(vals: &[f64]) -> f64 {
    let mut finite: Vec<f64> = vals.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return 0.0;
    }
    finite.sort_by(f64::total_cmp);
    finite[finite.len() / 2]
}

#[derive(Clone, Copy)]
pub enum BiquadKind {
    Highpass,
    Lowpass,
}

/// Direct Form I RBJ Audio EQ biquad filter.
#[derive(Clone, Debug)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    /// Creates a highpass or lowpass biquad filter matching JS `makeBiquad`.
    pub fn new(kind: BiquadKind, freq: f64, q: f64, sr: f64) -> Self {
        let freq = freq.min(sr * 0.45).max(8.0);
        let w0 = 2.0 * std::f64::consts::PI * freq / sr;
        let cos = w0.cos();
        let sin = w0.sin();
        let q_eff = if q == 0.0 || q.is_nan() { 0.707 } else { q };
        let alpha = sin / (2.0 * q_eff);
        let (b0, b1, b2) = match kind {
            BiquadKind::Highpass => ((1.0 + cos) * 0.5, -(1.0 + cos), (1.0 + cos) * 0.5),
            BiquadKind::Lowpass => ((1.0 - cos) * 0.5, 1.0 - cos, (1.0 - cos) * 0.5),
        };
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos;
        let a2 = 1.0 - alpha;
        let inv = 1.0 / a0;
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    /// Processes a single sample through the Direct Form I biquad.
    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

fn empty_beat_map(duration: Value, analyzed_at: f64) -> Value {
    let mut map = IndexMap::new();
    map.insert("kicks".to_string(), Value::Array(Vec::new()));
    map.insert("beats".to_string(), Value::Array(Vec::new()));
    map.insert("pulseBeats".to_string(), Value::Array(Vec::new()));
    map.insert("cameraBeats".to_string(), Value::Array(Vec::new()));
    map.insert("duration".to_string(), duration);
    map.insert("visualBeatCount".to_string(), Value::from(0));
    map.insert(
        "tempoSource".to_string(),
        Value::String("podcast-dj-server-empty".to_string()),
    );
    map.insert("analyzedAt".to_string(), f64_to_json(analyzed_at));
    serde_json::to_value(map).unwrap_or(Value::Null)
}

#[derive(Clone, Debug)]
struct Candidate {
    time: f64,
    frame: usize,
    low_tone: f64,
    hit_tone: f64,
    power: f64,
}

fn estimate_step(list: &[&Candidate]) -> f64 {
    if list.len() < 3 {
        return 0.0;
    }
    let bin = 0.006_f64;
    let mut hist: BTreeMap<i64, f64> = BTreeMap::new();
    let mut med_gaps: Vec<f64> = Vec::new();
    for ai in 0..list.len() {
        let limit = list.len().min(ai + 10);
        for bi in (ai + 1)..limit {
            let raw_gap = list[bi].time - list[ai].time;
            if raw_gap < 0.24 {
                continue;
            }
            if raw_gap > 2.55 {
                break;
            }
            for div in 1..=6 {
                let g = raw_gap / (div as f64);
                if g < 0.31 {
                    break;
                }
                if g > 0.86 {
                    continue;
                }
                let weight = (list[ai].power * list[bi].power).max(0.001).sqrt()
                    / (((bi - ai) * div) as f64).sqrt();
                let key = js::math_round(g / bin) as i64;
                *hist.entry(key).or_insert(0.0) += weight;
                med_gaps.push(g);
            }
        }
    }
    let mut best_key: Option<i64> = None;
    let mut best_score = 0.0_f64;
    for (&key, &val) in &hist {
        let prev = hist.get(&(key - 1)).copied().unwrap_or(0.0);
        let next = hist.get(&(key + 1)).copied().unwrap_or(0.0);
        let score = val + prev * 0.72 + next * 0.72;
        if score > best_score {
            best_score = score;
            best_key = Some(key);
        }
    }
    if let Some(k) = best_key {
        return (k as f64) * bin;
    }
    median(&med_gaps)
}

fn band_at(arr: &[f64], idx: usize) -> f64 {
    let n = arr.len();
    if n == 0 {
        return 0.0;
    }
    let clamped = idx.min(n - 1);
    let a = arr[clamped.saturating_sub(1)];
    let b = arr[clamped];
    let c = arr[(clamped + 1).min(n - 1)];
    (a + b * 2.0 + c) * 0.25
}

fn nearest_candidate(
    candidates: &[Candidate],
    center: f64,
    window_sec: f64,
    start_idx: usize,
) -> Option<&Candidate> {
    let mut best: Option<&Candidate> = None;
    let mut best_score = f64::NEG_INFINITY;
    let mut j = start_idx;
    while j < candidates.len() && candidates[j].time < center - window_sec {
        j += 1;
    }
    let denom = window_sec.max(0.001);
    for cand in &candidates[j..] {
        if cand.time > center + window_sec {
            break;
        }
        let dist = (cand.time - center).abs();
        let score = cand.power * (1.0 - dist / denom * 0.42);
        if score > best_score {
            best_score = score;
            best = Some(cand);
        }
    }
    best
}

fn score_phase(
    candidates: &[Candidate],
    anchor_time: f64,
    step: f64,
    duration_cap: f64,
    p30: f64,
) -> f64 {
    let mut start = anchor_time;
    while start - step > 0.05 {
        start -= step;
    }
    let end = duration_cap.min(180.0);
    let win = (step * 0.18).clamp(0.055, 0.125);
    let mut score = 0.0_f64;
    let mut count = 0_usize;
    let mut cursor = 0_usize;
    let mut gt = start;
    while gt < end {
        while cursor < candidates.len() && candidates[cursor].time < gt - win {
            cursor += 1;
        }
        let mut best_score = 0.0_f64;
        for cand in &candidates[cursor..] {
            if cand.time > gt + win {
                break;
            }
            let dist = (cand.time - gt).abs();
            let s = cand.power * (1.0 - dist / win * 0.44);
            if s > best_score {
                best_score = s;
            }
        }
        score += if best_score != 0.0 {
            best_score
        } else {
            -p30 * 0.08
        };
        count += 1;
        gt += step;
    }
    if count > 0 {
        score / (count as f64)
    } else {
        f64::NEG_INFINITY
    }
}

/// Core typed beatmap builder operating on clean slices for pure-Rust callers.
pub fn build_beat_map_from_low_energy_slices(
    low_energy: &[f64],
    hit_energy: &[f64],
    hop_sec: f64,
    duration_sec: f64,
    analyzed_at_ms: f64,
) -> Value {
    let n_frames = low_energy.len().min(hit_energy.len());
    if n_frames < 20 {
        let dur = if duration_sec != 0.0 && !duration_sec.is_nan() {
            duration_sec
        } else {
            0.0
        };
        return empty_beat_map(f64_to_json(dur), analyzed_at_ms);
    }

    let low = &low_energy[..n_frames];
    let hit = &hit_energy[..n_frames];

    let low_floor = percentile(low, 0.22, 16000).max(0.0004);
    let low_mid = percentile(low, 0.58, 16000).max(low_floor + 0.0002);
    let low_ref = percentile(low, 0.86, 16000).max(low_mid + 0.0002);
    let low_ceil = percentile(low, 0.96, 16000).max(low_ref + 0.0004);
    let hit_ref = percentile(hit, 0.86, 16000).max(0.0004);

    let mut onset = vec![0.0_f32; n_frames];
    for i in 4..n_frames {
        let prev = low[i - 1] * 0.62 + low[i - 2] * 0.28 + low[i - 3] * 0.10;
        let low_rise = (low[i] - prev).max(0.0);
        let wide_rise = ((low[i] + low[i - 1]) * 0.5 - (low[i - 3] + low[i - 4]) * 0.5).max(0.0);
        let peak_rise = (hit[i] - hit[i - 2] * 0.84).max(0.0);
        onset[i] = (low_rise * 1.72 + wide_rise * 0.86 + peak_rise * 0.10) as f32;
    }

    let win_n = js::math_round(0.82 / hop_sec).max(52.0) as usize;
    let min_frame_gap = js::math_round(0.215 / hop_sec).max(18.0) as usize;
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut sum_o = 0.0_f64;
    let mut sq_o = 0.0_f64;
    for &val in onset.iter().take(win_n.min(n_frames)) {
        let o = f64::from(val);
        sum_o += o;
        sq_o += o * o;
    }

    let end_f = n_frames.saturating_sub(4);
    for f in (win_n + 4)..end_f {
        let mean = sum_o / (win_n as f64);
        let std = (sq_o / (win_n as f64) - mean * mean).max(0.0).sqrt();
        let th = mean + std * 1.66 + low_ref * 0.0038;
        let o = f64::from(onset[f]);
        if o > th && o >= f64::from(onset[f - 1]) && o > f64::from(onset[f + 1]) {
            let mut peak_f = f;
            let mut peak_score = o + low[f] * 0.10;
            let pf_end = (f + 3).min(n_frames - 1);
            for pf in (f.saturating_sub(2))..=pf_end {
                let ps = f64::from(onset[pf]) + low[pf] * 0.10;
                if ps > peak_score {
                    peak_score = ps;
                    peak_f = pf;
                }
            }
            let low_tone = (band_at(low, peak_f) / low_ref).min(2.6);
            let hit_tone = (band_at(hit, peak_f) / hit_ref).min(2.6);
            let low_rel =
                clamp01((band_at(low, peak_f) - low_floor) / (low_ceil - low_floor).max(0.0001));
            let score = (o - th) / (std + mean * 0.38 + low_ref * 0.012).max(0.0006);
            if score > 0.16 && (low_tone > 0.32 || low_rel > 0.22 || hit_tone > 0.52) {
                let power = score * 0.56
                    + clamp01((low_tone - 0.22) / 1.42).powf(0.82) * 0.34
                    + hit_tone.min(1.5) * 0.08
                    + low_rel * 0.10;
                let cand = Candidate {
                    frame: peak_f,
                    time: (peak_f as f64) * hop_sec,
                    low_tone,
                    hit_tone,
                    power,
                };
                if let Some(last) = candidates.last_mut() {
                    if cand.frame - last.frame < min_frame_gap {
                        if cand.power > last.power {
                            *last = cand;
                        }
                    } else {
                        candidates.push(cand);
                    }
                } else {
                    candidates.push(cand);
                }
            }
        }
        let old = f64::from(onset[f - win_n]);
        let next = f64::from(onset[f]);
        sum_o += next - old;
        sq_o += next * next - old * old;
    }

    let fallback_dur = if duration_sec != 0.0 && !duration_sec.is_nan() {
        duration_sec
    } else {
        (n_frames as f64) * hop_sec
    };
    if candidates.is_empty() {
        return empty_beat_map(f64_to_json(fallback_dur), analyzed_at_ms);
    }

    let powers: Vec<f64> = candidates.iter().map(|c| c.power).collect();
    let p30 = percentile(&powers, 0.30, 16000);
    let p50 = percentile(&powers, 0.50, 16000);
    let p90 = percentile(&powers, 0.90, 16000).max(p50 + 0.001);
    let p96 = percentile(&powers, 0.965, 16000).max(p90 + 0.001);

    let all_refs: Vec<&Candidate> = candidates.iter().collect();
    let mut strong_refs: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.power >= p50 && c.low_tone > 0.34)
        .collect();
    if strong_refs.len() < 16 {
        strong_refs = all_refs.clone();
    }

    let raw_step = estimate_step(&strong_refs);
    let mut global_step = if raw_step != 0.0 {
        raw_step
    } else {
        let cand_step = estimate_step(&all_refs);
        if cand_step != 0.0 { cand_step } else { 0.50 }
    };
    global_step = clamp_range(global_step, 0.32, 0.86);

    let duration_cap = if duration_sec != 0.0 && !duration_sec.is_nan() {
        duration_sec
    } else {
        (n_frames as f64) * hop_sec
    };
    let mut phase_source: Vec<&Candidate> = strong_refs
        .iter()
        .copied()
        .filter(|c| c.time < duration_cap.min(180.0))
        .take(72)
        .collect();
    if phase_source.is_empty() && !strong_refs.is_empty() {
        phase_source.push(strong_refs[0]);
    }
    let mut best_anchor = phase_source.first().map_or(0.0, |c| c.time);
    let mut best_anchor_score = f64::NEG_INFINITY;
    for cand in &phase_source {
        let s = score_phase(&candidates, cand.time, global_step, duration_cap, p30);
        if s > best_anchor_score {
            best_anchor_score = s;
            best_anchor = cand.time;
        }
    }
    let half_step = global_step * 0.5;
    if half_step >= 0.31 {
        let half_score = score_phase(&candidates, best_anchor, half_step, duration_cap, p30);
        if half_score > best_anchor_score * 1.04 {
            global_step = half_step;
        }
    }
    let mut anchor = best_anchor;
    while anchor - global_step > 0.05 {
        anchor -= global_step;
    }

    let duration = fallback_dur;
    let section_len = if duration > 3600.0 { 96.0 } else { 72.0 };
    let section_count = (duration / section_len).ceil().max(1.0) as usize;
    let mut section_steps: Vec<f64> = Vec::with_capacity(section_count);
    for si in 0..section_count {
        let t0 = (si as f64) * section_len;
        let t1 = duration.min(t0 + section_len);
        let seg: Vec<&Candidate> = strong_refs
            .iter()
            .copied()
            .filter(|c| c.time >= t0 && c.time < t1)
            .collect();
        let prev_step = section_steps.last().copied().unwrap_or(global_step);
        let est = estimate_step(&seg);
        let mut local_step = if est != 0.0 {
            est
        } else if prev_step != 0.0 {
            prev_step
        } else {
            global_step
        };
        if prev_step != 0.0 {
            local_step = clamp_range(local_step, prev_step * 0.94, prev_step * 1.06);
        }
        if global_step != 0.0 {
            local_step = clamp_range(local_step, global_step * 0.86, global_step * 1.14);
        }
        let smoothed = if prev_step != 0.0 {
            local_step * 0.30 + prev_step * 0.70
        } else {
            local_step
        };
        section_steps.push(smoothed);
    }

    let step_at = |time: f64| -> f64 {
        let idx = ((time / section_len).floor() as isize).clamp(0, section_steps.len() as isize - 1)
            as usize;
        let s = section_steps[idx];
        if s != 0.0 { s } else { global_step }
    };

    let mut kicks: Vec<Value> = Vec::new();
    let mut beats: Vec<Value> = Vec::new();
    let mut pulse_beats: Vec<Value> = Vec::new();
    let mut camera_beats: Vec<Value> = Vec::new();

    let mut grid_index = 0_usize;
    let mut cursor_idx = 0_usize;
    let mut grid_t = anchor;
    while grid_t < duration - 0.04 {
        let local_step = step_at(grid_t);
        let win_sec = (local_step * 0.20).clamp(0.060, 0.135);
        while cursor_idx < candidates.len() && candidates[cursor_idx].time < grid_t - win_sec {
            cursor_idx += 1;
        }
        let best_cand = nearest_candidate(&candidates, grid_t, win_sec, cursor_idx);
        let gf =
            (js::math_round(grid_t / hop_sec) as isize).clamp(0, n_frames as isize - 1) as usize;
        let grid_low = band_at(low, gf);
        let grid_hit = band_at(hit, gf);
        let grid_low_tone = (grid_low / low_ref).min(2.6);
        let grid_hit_tone = (grid_hit / hit_ref).min(2.6);
        let low_tone = best_cand.map_or(grid_low_tone, |c| (grid_low_tone * 0.62).max(c.low_tone));
        let hit_tone = best_cand.map_or(grid_hit_tone, |c| (grid_hit_tone * 0.62).max(c.hit_tone));
        let dist_penalty = best_cand.map_or(0.54, |c| {
            1.0 - ((c.time - grid_t).abs() / win_sec).min(1.0) * 0.26
        });
        let base_power = best_cand.map_or(grid_low_tone * 0.25 + grid_hit_tone * 0.06, |c| {
            c.power * dist_penalty
        });
        let power_rel = clamp01((base_power - p30 * 0.78) / (p96 - p30 * 0.78).max(0.001));
        let low_rel = clamp01((grid_low - low_floor) / (low_ceil - low_floor).max(0.0001));
        let kick_rel =
            clamp01(power_rel * 0.74 + low_rel * 0.22 + clamp01((hit_tone - 0.26) / 1.70) * 0.04);
        let soft_grid = (best_cand.is_none() && low_rel < 0.20) || kick_rel < 0.16;
        let slot = grid_index % 4;
        let mut combo = match slot {
            0 => "downbeat",
            1 => "push",
            2 => "drop",
            _ => "rebound",
        };
        if kick_rel > 0.84 && combo != "downbeat" {
            combo = "accent";
        }
        let visual_rel = if kick_rel > 0.76 {
            0.76 + (kick_rel - 0.76) * 0.52
        } else {
            kick_rel
        };
        let down_lift = if combo == "downbeat" {
            if visual_rel > 0.18 {
                0.016 + visual_rel * 0.036
            } else {
                visual_rel * 0.028
            }
        } else {
            0.0
        };
        let section_gate = clamp01((kick_rel - 0.10) / 0.58);
        let mut impact = (0.022 + visual_rel.powf(1.62) * 0.86 + down_lift).clamp(0.020, 0.88);
        let mut strength =
            (0.13 + visual_rel.powf(1.12) * 0.68 + down_lift * 0.70).clamp(0.12, 0.93);
        if soft_grid {
            let soft_mul = if combo == "downbeat" { 0.48 } else { 0.30 };
            impact *= soft_mul;
            strength *= 0.58 + section_gate * 0.22;
        }
        let timing_pull = if best_cand.is_some() {
            0.24 + clamp01((kick_rel - 0.25) / 0.65) * 0.46
        } else {
            0.0
        };
        let source_time = best_cand.map_or(grid_t, |c| {
            grid_t * (1.0 - timing_pull) + c.time * timing_pull
        });
        let camera_val = if impact >= 0.13 || (combo == "downbeat" && kick_rel >= 0.14) {
            Value::Bool(true)
        } else if best_cand.is_some() {
            Value::Bool(kick_rel >= 0.18)
        } else {
            Value::Null
        };
        let camera_active = camera_val != Value::Bool(false);
        let pulse_flag = impact > 0.16 || (combo == "downbeat" && kick_rel >= 0.18);
        let low_mix = (0.52 + visual_rel * 0.32 + low_tone * 0.035
            - if combo == "accent" { 0.10 } else { 0.0 })
        .clamp(0.42, 0.90);
        let body_mix = (0.060
            + visual_rel * 0.12
            + if combo == "push" { 0.18 } else { 0.0 }
            + if combo == "drop" { 0.24 } else { 0.0 })
        .clamp(0.035, 0.54);
        let snap_mix = (0.026
            + if combo == "accent" { 0.40 } else { 0.0 }
            + if combo == "rebound" { 0.08 } else { 0.0 }
            + visual_rel * 0.038)
            .clamp(0.015, 0.62);
        let confidence = (0.46 + kick_rel * 0.43 + if best_cand.is_some() { 0.08 } else { -0.03 })
            .clamp(0.44, 0.99);
        let mass = (low_mix * 0.72 + visual_rel.powf(1.22) * 0.24).clamp(0.36, 0.94);
        let sharpness = (snap_mix * 1.18).clamp(0.03, 0.28);

        let mut b = IndexMap::new();
        b.insert("time".to_string(), f64_to_json(source_time));
        b.insert("strength".to_string(), f64_to_json(strength));
        b.insert("confidence".to_string(), f64_to_json(confidence));
        b.insert("impact".to_string(), f64_to_json(impact));
        b.insert("primary".to_string(), camera_val.clone());
        b.insert("camera".to_string(), camera_val);
        b.insert("pulse".to_string(), Value::Bool(pulse_flag));
        b.insert(
            "tone".to_string(),
            Value::String("podcast-dj-server-low-grid".to_string()),
        );
        b.insert("low".to_string(), f64_to_json(low_mix));
        b.insert("body".to_string(), f64_to_json(body_mix));
        b.insert("snap".to_string(), f64_to_json(snap_mix));
        b.insert("mass".to_string(), f64_to_json(mass));
        b.insert("sharpness".to_string(), f64_to_json(sharpness));
        b.insert("combo".to_string(), Value::String(combo.to_string()));
        b.insert("step".to_string(), f64_to_json(local_step));
        b.insert("index".to_string(), Value::from(beats.len() as u64));
        b.insert("dj".to_string(), Value::Bool(true));
        b.insert("grid".to_string(), Value::Bool(true));
        b.insert("kickOnly".to_string(), Value::Bool(true));
        b.insert("server".to_string(), Value::Bool(true));
        let beat_val = serde_json::to_value(b).unwrap_or(Value::Null);

        kicks.push(f64_to_json(source_time));
        if camera_active {
            camera_beats.push(beat_val.clone());
        }
        if pulse_flag && (impact >= 0.16 || combo == "downbeat") {
            let mut pb = IndexMap::new();
            pb.insert("time".to_string(), f64_to_json(source_time));
            pb.insert("strength".to_string(), f64_to_json(strength));
            pb.insert("impact".to_string(), f64_to_json(impact));
            pb.insert("combo".to_string(), Value::String(combo.to_string()));
            pb.insert("low".to_string(), f64_to_json(low_mix));
            pb.insert("body".to_string(), f64_to_json(body_mix));
            pb.insert("snap".to_string(), f64_to_json(snap_mix));
            pb.insert("dj".to_string(), Value::Bool(true));
            pulse_beats.push(serde_json::to_value(pb).unwrap_or(Value::Null));
        }
        beats.push(beat_val);

        grid_index += 1;
        grid_t += local_step;
    }

    let mut debug = IndexMap::new();
    debug.insert(
        "candidates".to_string(),
        Value::from(candidates.len() as u64),
    );
    debug.insert("hopSec".to_string(), f64_to_json(hop_sec));
    debug.insert("lowRef".to_string(), f64_to_json(low_ref));
    debug.insert("step".to_string(), f64_to_json(global_step));

    let mut out = IndexMap::new();
    out.insert("kicks".to_string(), Value::Array(kicks));
    out.insert("beats".to_string(), Value::Array(beats));
    out.insert("pulseBeats".to_string(), Value::Array(pulse_beats));
    out.insert(
        "cameraBeats".to_string(),
        Value::Array(camera_beats.clone()),
    );
    out.insert("gridStep".to_string(), f64_to_json(global_step));
    out.insert(
        "sectionSteps".to_string(),
        Value::Array(section_steps.into_iter().map(f64_to_json).collect()),
    );
    out.insert(
        "tempoSource".to_string(),
        Value::String("podcast-dj-server-low-offline".to_string()),
    );
    out.insert("duration".to_string(), f64_to_json(duration));
    out.insert(
        "visualBeatCount".to_string(),
        Value::from(camera_beats.len() as u64),
    );
    out.insert("analyzedAt".to_string(), f64_to_json(analyzed_at_ms));
    out.insert(
        "debug".to_string(),
        serde_json::to_value(debug).unwrap_or(Value::Null),
    );
    serde_json::to_value(out).unwrap_or(Value::Null)
}

fn js_length_of(v: &Value) -> Result<Option<usize>, String> {
    if v.is_null() || js::is_undefined(v) {
        return Err("TypeError: Cannot read properties of null (reading 'length')".to_string());
    }
    if let Some(arr) = v.as_array() {
        return Ok(Some(arr.len()));
    }
    if let Some(units) = js::string_units(v) {
        return Ok(Some(units.len()));
    }
    Ok(None)
}

/// JS-semantic wrapper for `buildBeatMapFromLowEnergy`.
pub fn build_beat_map_from_low_energy_js(
    low_energy: &Value,
    hit_energy: &Value,
    hop_sec: &Value,
    duration_sec: &Value,
    analyzed_at_ms: f64,
) -> Result<Value, String> {
    let low_len = js_length_of(low_energy)?;
    let hit_len = js_length_of(hit_energy)?;
    let hop = js_to_number(hop_sec);

    let n_frames_f64 = match (low_len, hit_len) {
        (Some(a), Some(b)) => a.min(b) as f64,
        _ => f64::NAN,
    };

    if n_frames_f64 < 20.0 {
        let dur_val = if js_is_truthy(duration_sec) {
            duration_sec.clone()
        } else {
            Value::from(0)
        };
        return Ok(empty_beat_map(dur_val, analyzed_at_ms));
    }

    if n_frames_f64.is_nan() {
        let dur_val = if js_is_truthy(duration_sec) {
            duration_sec.clone()
        } else {
            f64_to_json(n_frames_f64 * hop)
        };
        return Ok(empty_beat_map(dur_val, analyzed_at_ms));
    }

    let n_frames = n_frames_f64 as usize;
    let extract = |v: &Value| -> Vec<f64> {
        let mut out = vec![0.0_f64; n_frames];
        if let Some(arr) = v.as_array() {
            for (i, item) in arr.iter().take(n_frames).enumerate() {
                let n = js_to_number(item);
                out[i] = if n.is_nan() || n == 0.0 { 0.0 } else { n };
            }
        }
        out
    };

    let low_vec = extract(low_energy);
    let hit_vec = extract(hit_energy);
    let dur_num = if js_is_truthy(duration_sec) {
        js_to_number(duration_sec)
    } else {
        (n_frames as f64) * hop
    };

    Ok(build_beat_map_from_low_energy_slices(
        &low_vec,
        &hit_vec,
        hop,
        dur_num,
        analyzed_at_ms,
    ))
}
