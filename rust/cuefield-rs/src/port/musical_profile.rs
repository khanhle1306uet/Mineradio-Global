use crate::js;
use crate::port::cue_profile::round_f64;
use crate::port::helpers::{field, is_present, js_is_truthy, js_to_number, make_obj, to_number};
use serde_json::Value;

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const MAJOR_TEMPLATE: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR_TEMPLATE: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.6, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

fn clamp01_num(v: f64) -> f64 {
    let n = if v.is_finite() { v } else { 0.0 };
    n.clamp(0.0, 1.0)
}

fn clamp_range(v: f64, min: f64, max: f64) -> f64 {
    let n = if v.is_finite() { v } else { 0.0 };
    n.clamp(min, max)
}

fn normalize_vec(values: &[f64]) -> Vec<f64> {
    let total: f64 = values.iter().map(|&v| v.max(0.0)).sum();
    if total > 0.0 {
        values
            .iter()
            .map(|&v| round_f64(v.max(0.0) / total, 6.0))
            .collect()
    } else {
        vec![0.0; values.len()]
    }
}

fn cosine(first: &[f64], second: &[f64]) -> f64 {
    let len = first.len().min(second.len());
    let mut dot = 0.0_f64;
    let mut a = 0.0_f64;
    let mut b = 0.0_f64;
    for i in 0..len {
        let x = first[i];
        let y = second[i];
        dot += x * y;
        a += x * x;
        b += y * y;
    }
    if a > 0.0 && b > 0.0 {
        clamp01_num(dot / (a * b).sqrt())
    } else {
        0.0
    }
}

fn f64_slice(v: &Value) -> Vec<f64> {
    v.as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|item| to_number(item, 0.0))
        .collect()
}

#[derive(Clone, Debug)]
struct NoteEvent {
    pitch: i64,
    start: f64,
    duration: f64,
    amplitude: f64,
}

fn normalize_note(note: &Value) -> Option<NoteEvent> {
    let pm = field(note, "pitchMidi");
    let pitch_v = if is_present(pm) {
        pm
    } else {
        field(note, "pitch_midi")
    };
    let start_v = if !field(note, "startTimeSeconds").is_null()
        && !js::is_undefined(field(note, "startTimeSeconds"))
    {
        field(note, "startTimeSeconds")
    } else if !field(note, "start_time").is_null() && !js::is_undefined(field(note, "start_time")) {
        field(note, "start_time")
    } else {
        field(note, "start")
    };
    let dur_v = if !field(note, "durationSeconds").is_null()
        && !js::is_undefined(field(note, "durationSeconds"))
    {
        field(note, "durationSeconds")
    } else {
        field(note, "duration")
    };
    let amp_v = if !field(note, "amplitude").is_null()
        && !js::is_undefined(field(note, "amplitude"))
    {
        field(note, "amplitude")
    } else if !field(note, "confidence").is_null() && !js::is_undefined(field(note, "confidence")) {
        field(note, "confidence")
    } else {
        field(note, "velocity")
    };

    let pitch = to_number(pitch_v, f64::NAN);
    let start = to_number(start_v, f64::NAN);
    let duration = to_number(dur_v, f64::NAN);
    let amplitude = clamp_range(to_number(amp_v, 0.0), 0.0, 1.0);
    if !pitch.is_finite() || !start.is_finite() || !duration.is_finite() {
        return None;
    }
    Some(NoteEvent {
        pitch: js::math_round(pitch) as i64,
        start,
        duration,
        amplitude,
    })
}

pub fn estimate_key_vec(profile: &[f64]) -> Value {
    #[derive(Clone, Copy)]
    struct Cand {
        root: usize,
        mode: &'static str,
        score: f64,
    }
    let mut candidates = Vec::with_capacity(24);
    for (mode, template) in [("major", &MAJOR_TEMPLATE), ("minor", &MINOR_TEMPLATE)] {
        for root in 0..12 {
            let rotated: Vec<f64> = (0..profile.len())
                .map(|pc| template[(pc + 12 - (root % 12)) % 12])
                .collect();
            candidates.push(Cand {
                root,
                mode,
                score: cosine(profile, &rotated),
            });
        }
    }
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let best = candidates.first().copied().unwrap_or(Cand {
        root: 0,
        mode: "major",
        score: 0.0,
    });
    let second_score = candidates.get(1).map_or(0.0, |c| c.score);
    make_obj(vec![
        ("root", Value::from(best.root as u64)),
        ("mode", Value::String(best.mode.to_string())),
        (
            "name",
            Value::String(format!("{} {}", NOTE_NAMES[best.root], best.mode)),
        ),
        (
            "confidence",
            js::number(round_f64(
                clamp01_num((best.score - second_score) * 4.0),
                3.0,
            )),
        ),
    ])
}

pub fn estimate_key(profile: &Value) -> Result<Value, String> {
    if profile.is_null() || js::is_undefined(profile) {
        return Err("TypeError: Cannot read properties of null (reading 'map')".to_string());
    }
    let Some(arr) = profile.as_array() else {
        return Err("TypeError: profile.map is not a function".to_string());
    };
    let slice: Vec<f64> = arr.iter().map(|item| to_number(item, 0.0)).collect();
    Ok(estimate_key_vec(&slice))
}

fn melody_contour(notes: &[NoteEvent], frame_size: f64) -> (Vec<f64>, Vec<i64>, i64) {
    if notes.is_empty() {
        return (vec![0.0; 25], Vec::new(), 0);
    }
    let end = notes
        .iter()
        .map(|n| n.start + n.duration)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut contour: Vec<i64> = Vec::new();
    let mut time = 0.0_f64;
    while time <= end && frame_size > 0.0 {
        let mut active: Vec<&NoteEvent> = notes
            .iter()
            .filter(|n| n.start <= time && n.start + n.duration > time)
            .collect();
        if !active.is_empty() {
            active.sort_by(|a, b| {
                (b.amplitude * b.duration.sqrt())
                    .total_cmp(&(a.amplitude * a.duration.sqrt()))
                    .then_with(|| b.pitch.cmp(&a.pitch))
            });
            let pitch = active[0].pitch;
            if contour.last().copied() != Some(pitch) {
                contour.push(pitch);
            }
        }
        time += frame_size;
    }
    let mut intervals = vec![0.0_f64; 25];
    for i in 1..contour.len() {
        let interval = (contour[i] - contour[i - 1]).clamp(-12, 12);
        intervals[(interval + 12) as usize] += 1.0;
    }
    let pitch_range = if contour.is_empty() {
        0
    } else {
        let max_p = contour.iter().copied().max().unwrap_or(0);
        let min_p = contour.iter().copied().min().unwrap_or(0);
        max_p - min_p
    };
    (
        normalize_vec(&intervals),
        contour.into_iter().take(64).collect(),
        pitch_range,
    )
}

pub fn build_musical_profile(note_events: &Value, options: &Value) -> Value {
    let min_dur = to_number(field(options, "minimumDuration"), 0.08);
    let min_amp = to_number(field(options, "minimumAmplitude"), 0.25);
    let min_pitch = to_number(field(options, "minimumPitch"), 36.0);
    let max_pitch = to_number(field(options, "maximumPitch"), 96.0);
    let mut notes: Vec<NoteEvent> = note_events
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(normalize_note)
        .filter(|n| {
            n.duration >= min_dur
                && n.amplitude >= min_amp
                && (n.pitch as f64) >= min_pitch
                && (n.pitch as f64) <= max_pitch
        })
        .collect();
    notes.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| b.amplitude.total_cmp(&a.amplitude))
    });

    let mut pitch_classes = vec![0.0_f64; 12];
    for n in &notes {
        let idx = ((n.pitch % 12) + 12) % 12;
        pitch_classes[idx as usize] += n.duration * n.amplitude;
    }
    let pitch_class_profile = normalize_vec(&pitch_classes);
    let (interval_profile, contour, pitch_range) =
        melody_contour(&notes, to_number(field(options, "frameSize"), 0.25));
    let duration = notes
        .iter()
        .map(|n| n.start + n.duration)
        .fold(0.0_f64, f64::max);
    let density = if duration > 0.0 {
        (notes.len() as f64) / duration
    } else {
        0.0
    };

    make_obj(vec![
        ("source", Value::String("basic-pitch".to_string())),
        ("noteCount", Value::from(notes.len() as u64)),
        ("noteDensity", js::number(round_f64(density, 3.0))),
        (
            "pitchClassProfile",
            Value::Array(pitch_class_profile.iter().map(|&v| js::number(v)).collect()),
        ),
        ("key", estimate_key_vec(&pitch_class_profile)),
        (
            "intervalProfile",
            Value::Array(interval_profile.into_iter().map(js::number).collect()),
        ),
        (
            "melodyContour",
            Value::Array(contour.into_iter().map(Value::from).collect()),
        ),
        ("pitchRange", Value::from(pitch_range)),
        (
            "confidence",
            js::number(round_f64(clamp01_num((notes.len() as f64) / 24.0), 3.0)),
        ),
    ])
}

pub fn key_compatibility_num(first: &Value, second: &Value) -> f64 {
    if !js_is_truthy(first) || !js_is_truthy(second) {
        return 0.5;
    }
    let r1 = js_to_number(field(first, "root"));
    let r2 = js_to_number(field(second, "root"));
    if !r1.is_finite() || !r2.is_finite() {
        return 0.5;
    }
    let r1_i = (r1 as i64).rem_euclid(12);
    let r2_i = (r2 as i64).rem_euclid(12);
    let m1 = field(first, "mode").as_str().unwrap_or("");
    let m2 = field(second, "mode").as_str().unwrap_or("");
    let distance = (r1_i - r2_i)
        .rem_euclid(12)
        .min((r2_i - r1_i).rem_euclid(12));
    if r1_i == r2_i && m1 == m2 {
        return 1.0;
    }
    let relative = (m1 == "major" && m2 == "minor" && r2_i == (r1_i + 9) % 12)
        || (m1 == "minor" && m2 == "major" && r2_i == (r1_i + 3) % 12);
    if relative {
        return 0.94;
    }
    if r1_i == r2_i {
        return 0.78;
    }
    if distance == 5 {
        return if m1 == m2 { 0.86 } else { 0.72 };
    }
    if distance == 2 {
        return if m1 == m2 { 0.68 } else { 0.58 };
    }
    if distance == 1 {
        return 0.42;
    }
    if distance == 6 {
        return 0.18;
    }
    0.5
}

pub fn key_compatibility(first: &Value, second: &Value) -> Value {
    js::number(key_compatibility_num(first, second))
}

pub fn compare_musical_profiles(first: &Value, second: &Value) -> Value {
    let harmonic_sim = cosine(
        &f64_slice(field(first, "pitchClassProfile")),
        &f64_slice(field(second, "pitchClassProfile")),
    );
    let key_score = key_compatibility_num(field(first, "key"), field(second, "key"));
    let melody_sim = cosine(
        &f64_slice(field(first, "intervalProfile")),
        &f64_slice(field(second, "intervalProfile")),
    );
    let score = clamp01_num(harmonic_sim * 0.45 + key_score * 0.35 + melody_sim * 0.2);
    let mut risks = Vec::new();
    if harmonic_sim < 0.62 && key_score < 0.5 {
        risks.push(Value::String("harmonic-clash".to_string()));
    }
    if melody_sim < 0.28 {
        risks.push(Value::String("melody-contour-contrast".to_string()));
    }
    make_obj(vec![
        ("score", js::number(round_f64(score, 3.0))),
        (
            "harmonicSimilarity",
            js::number(round_f64(harmonic_sim, 3.0)),
        ),
        ("keyCompatibility", js::number(round_f64(key_score, 3.0))),
        ("melodySimilarity", js::number(round_f64(melody_sim, 3.0))),
        ("risks", Value::Array(risks)),
    ])
}

pub fn distance_to_window_num(time: f64, window: &Value) -> f64 {
    let start_v = if js_is_truthy(window) {
        field(window, "start")
    } else {
        window
    };
    let dur_v = if js_is_truthy(window) {
        field(window, "duration")
    } else {
        window
    };
    let start = to_number(start_v, f64::NAN);
    let duration = to_number(dur_v, f64::NAN);
    if !time.is_finite() || !start.is_finite() || !duration.is_finite() || duration < 0.0 {
        return f64::INFINITY;
    }
    let end = start + duration;
    if time < start {
        start - time
    } else if time > end {
        time - end
    } else {
        0.0
    }
}

pub fn distance_to_window(time: &Value, window: &Value) -> Value {
    let t = js::as_number(time).unwrap_or(f64::NAN);
    js::number(distance_to_window_num(t, window))
}

pub fn nearest_reliable_window(profile: &Value, time: &Value) -> Value {
    let time_f = js_to_number(time);
    let Some(windows) = field(profile, "windows").as_array() else {
        return Value::Null;
    };
    let mut matches: Vec<(&Value, f64)> = windows
        .iter()
        .filter(|w| {
            to_number(field(w, "confidence"), 0.0) >= 0.55
                && to_number(field(w, "noteCount"), 0.0) >= 12.0
        })
        .map(|w| (w, distance_to_window_num(time_f, w)))
        .filter(|(w, d)| {
            *d <= to_number(field(w, "duration"), 0.0)
                .max(0.0)
                .mul_add(1.5, 0.0)
                .max(2.0)
        })
        .collect();
    matches.sort_by(|a, b| {
        a.1.total_cmp(&b.1).then_with(|| {
            to_number(field(b.0, "confidence"), 0.0)
                .total_cmp(&to_number(field(a.0, "confidence"), 0.0))
        })
    });
    match matches.first() {
        Some((w, d)) => make_obj(vec![("window", (*w).clone()), ("distance", js::number(*d))]),
        None => Value::Null,
    }
}

pub fn compare_local_musical_windows(
    first: &Value,
    second: &Value,
    first_time: &Value,
    second_time: &Value,
) -> Value {
    let a = nearest_reliable_window(first, first_time);
    let b = nearest_reliable_window(second, second_time);
    if a.is_null() || b.is_null() {
        return Value::Null;
    }
    let wa = field(&a, "window");
    let wb = field(&b, "window");
    let comp = compare_musical_profiles(wa, wb);
    let conf = round_f64(
        to_number(field(wa, "confidence"), 0.0).min(to_number(field(wb, "confidence"), 0.0)),
        3.0,
    );
    make_obj(vec![
        ("score", field(&comp, "score").clone()),
        (
            "harmonicSimilarity",
            field(&comp, "harmonicSimilarity").clone(),
        ),
        ("keyCompatibility", field(&comp, "keyCompatibility").clone()),
        ("melodySimilarity", field(&comp, "melodySimilarity").clone()),
        ("risks", field(&comp, "risks").clone()),
        ("confidence", js::number(conf)),
        (
            "aWindowStart",
            js::number(round_f64(to_number(field(wa, "start"), 0.0), 3.0)),
        ),
        (
            "bWindowStart",
            js::number(round_f64(to_number(field(wb, "start"), 0.0), 3.0)),
        ),
        (
            "aDistance",
            js::number(round_f64(js_to_number(field(&a, "distance")), 3.0)),
        ),
        (
            "bDistance",
            js::number(round_f64(js_to_number(field(&b, "distance")), 3.0)),
        ),
    ])
}
