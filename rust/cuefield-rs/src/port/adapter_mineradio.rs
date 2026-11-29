use crate::js;
use crate::port::helpers::{
    field, is_present, js_is_truthy, js_to_number, make_obj, median_even, str_or_empty, to_number,
};
use serde_json::Value;

const MINERADIO_BEAT_COMBOS: [&str; 6] = ["", "downbeat", "push", "drop", "rebound", "accent"];

fn clamp01(v: f64) -> f64 {
    to_number(&js::number(v), 0.0).clamp(0.0, 1.0)
}

fn clamp01_f64(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn normalize_beat_event(raw: &Value, index: usize, grid_step: f64) -> Value {
    if let Some(arr) = raw.as_array() {
        let get = |i: usize| arr.get(i).unwrap_or(&Value::Null);
        let time = to_number(get(0), 0.0);
        let flags = js::math_round(to_number(get(8), 0.0)).max(0.0) as u64;
        let combo_idx = js::math_round(to_number(get(7), 0.0)).max(0.0) as usize;
        let combo = MINERADIO_BEAT_COMBOS.get(combo_idx).copied().unwrap_or("");
        let strength = to_number(get(1), 0.5);
        let mass = to_number(get(9), 0.0);
        let sharpness = to_number(get(10), 0.0);
        return make_obj(vec![
            ("time", js::number(time)),
            ("index", Value::from(index as u64)),
            ("strength", js::number(strength)),
            ("confidence", js::number(to_number(get(2), 0.5))),
            (
                "impact",
                js::number(to_number(get(3), to_number(get(1), 0.25))),
            ),
            ("low", js::number(to_number(get(4), mass))),
            ("body", js::number(to_number(get(5), 0.0))),
            ("snap", js::number(to_number(get(6), sharpness))),
            ("combo", Value::String(combo.to_string())),
            ("downbeat", Value::Bool(combo == "downbeat")),
            ("primary", Value::Bool((flags & 1) != 0)),
            ("camera", Value::Bool((flags & 2) != 0)),
            ("pulse", Value::Bool((flags & 4) != 0)),
            ("dj", Value::Bool((flags & 8) != 0)),
            ("grid", Value::Bool((flags & 16) != 0)),
            ("kickOnly", Value::Bool((flags & 32) != 0)),
            ("mass", js::number(mass)),
            ("sharpness", js::number(sharpness)),
            (
                "step",
                js::number(to_number(
                    get(11),
                    if grid_step != 0.0 { grid_step } else { 0.0 },
                )),
            ),
        ]);
    }

    let time = if raw.is_number() || js::as_number(raw).is_some() {
        js_to_number(raw)
    } else {
        to_number(field(raw, "time"), 0.0)
    };
    let combo = str_or_empty(field(raw, "combo"));
    let downbeat = js_is_truthy(field(raw, "downbeat")) || combo == "downbeat";
    let primary_val = if !raw.is_null() && !js::is_undefined(raw) {
        field(raw, "primary") != &Value::Bool(false)
    } else {
        true
    };
    let camera = if !raw.is_null() && !js::is_undefined(raw) {
        field(raw, "camera") != &Value::Bool(false)
    } else {
        true
    };
    let pulse = if !raw.is_null() && !js::is_undefined(raw) {
        field(raw, "pulse") != &Value::Bool(false)
    } else {
        true
    };

    make_obj(vec![
        ("time", js::number(time)),
        ("index", Value::from(index as u64)),
        (
            "strength",
            js::number(to_number(field(raw, "strength"), 0.5)),
        ),
        (
            "confidence",
            js::number(to_number(field(raw, "confidence"), 0.5)),
        ),
        ("impact", js::number(to_number(field(raw, "impact"), 0.25))),
        ("low", js::number(to_number(field(raw, "low"), 0.0))),
        ("body", js::number(to_number(field(raw, "body"), 0.0))),
        ("snap", js::number(to_number(field(raw, "snap"), 0.0))),
        ("combo", Value::String(combo)),
        ("downbeat", Value::Bool(downbeat)),
        ("phrase", Value::Bool(js_is_truthy(field(raw, "phrase")))),
        ("primary", Value::Bool(primary_val)),
        ("camera", Value::Bool(camera)),
        ("pulse", Value::Bool(pulse)),
        ("dj", Value::Bool(js_is_truthy(field(raw, "dj")))),
        ("grid", Value::Bool(js_is_truthy(field(raw, "grid")))),
        (
            "kickOnly",
            Value::Bool(js_is_truthy(field(raw, "kickOnly"))),
        ),
        ("mass", js::number(to_number(field(raw, "mass"), 0.0))),
        (
            "sharpness",
            js::number(to_number(field(raw, "sharpness"), 0.0)),
        ),
        (
            "step",
            js::number(to_number(
                field(raw, "step"),
                if grid_step != 0.0 { grid_step } else { 0.0 },
            )),
        ),
    ])
}

fn beat_grid_quality(
    beats: &[Value],
    grid_step: f64,
    downbeats: &[Value],
    map: &Value,
) -> (f64, f64, f64, f64, f64) {
    let mut intervals = Vec::new();
    for i in 1..beats.len() {
        let delta =
            js_to_number(field(&beats[i], "time")) - js_to_number(field(&beats[i - 1], "time"));
        if delta > 0.18 && delta < 1.8 {
            intervals.push(delta);
        }
    }
    let step = if grid_step > 0.0 {
        grid_step
    } else {
        median_even(&intervals).unwrap_or(0.0)
    };
    let deviations: Vec<f64> = intervals.iter().map(|v| (v - step).abs()).collect();
    let relative_mad = if step > 0.0 {
        median_even(&deviations).unwrap_or(0.0) / step
    } else {
        1.0
    };
    let tempo_stability = clamp01_f64(1.0 - relative_mad / 0.12);
    let confidence = clamp01_f64(if beats.is_empty() {
        0.0
    } else {
        beats
            .iter()
            .map(|b| clamp01(js_to_number(field(b, "confidence"))))
            .sum::<f64>()
            / (beats.len() as f64)
    });
    let mut downbeat_intervals = Vec::new();
    for i in 1..downbeats.len() {
        let delta = js_to_number(field(&downbeats[i], "time"))
            - js_to_number(field(&downbeats[i - 1], "time"));
        if delta > 0.0 {
            downbeat_intervals.push(delta);
        }
    }
    let expected_bar = if step > 0.0 { step * 4.0 } else { 0.0 };
    let downbeat_error = if expected_bar != 0.0 && !downbeat_intervals.is_empty() {
        let errs: Vec<f64> = downbeat_intervals
            .iter()
            .map(|v| (v - expected_bar).abs() / expected_bar)
            .collect();
        median_even(&errs).unwrap_or(0.0)
    } else {
        1.0
    };
    let downbeat_stability = clamp01_f64(1.0 - downbeat_error / 0.18);
    let enough_beats = clamp01_f64((beats.len() as f64) / 48.0);
    let range_valid = if (0.3..=1.0).contains(&step) {
        1.0
    } else {
        0.0
    };
    let partial_penalty = if js_is_truthy(field(map, "partial")) {
        0.72
    } else {
        1.0
    };
    let data_confidence = clamp01_f64(
        (tempo_stability * 0.36
            + confidence * 0.22
            + downbeat_stability * 0.24
            + enough_beats * 0.18)
            * range_valid
            * partial_penalty,
    );
    (
        step,
        tempo_stability,
        confidence,
        downbeat_stability,
        data_confidence,
    )
}

fn normalize_windows(windows: &Value) -> Vec<Value> {
    let Some(arr) = windows.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<(f64, f64)> = arr
        .iter()
        .map(|w| {
            let s = to_number(field(w, "start"), 0.0).max(0.0);
            let e = to_number(field(w, "end"), 0.0).max(0.0);
            (s, e)
        })
        .filter(|(s, e)| e > s)
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter()
        .map(|(s, e)| make_obj(vec![("start", js::number(s)), ("end", js::number(e))]))
        .collect()
}

fn first_truthy_array<'a>(map: &'a Value, keys: &[&str]) -> &'a [Value] {
    for &k in keys {
        let v = field(map, k);
        if js_is_truthy(v)
            && let Some(arr) = v.as_array()
        {
            return arr.as_slice();
        }
    }
    &[]
}

pub fn normalize_mineradio_beat_map(track: &Value, map: &Value, extra: &Value) -> Value {
    let grid_step = to_number(field(map, "gridStep"), 0.0);
    let raw_beats = first_truthy_array(map, &["cameraBeats", "beats", "kicks"]);
    let raw_grid_beats = first_truthy_array(map, &["pulseBeats", "beats", "cameraBeats", "kicks"]);

    let mut beats: Vec<Value> = raw_beats
        .iter()
        .enumerate()
        .map(|(i, b)| normalize_beat_event(b, i, grid_step))
        .filter(|b| js_to_number(field(b, "time")).is_finite())
        .collect();
    beats.sort_by(|a, b| js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time"))));

    let mut grid_beats: Vec<Value> = raw_grid_beats
        .iter()
        .enumerate()
        .map(|(i, b)| normalize_beat_event(b, i, grid_step))
        .filter(|b| js_to_number(field(b, "time")).is_finite())
        .collect();
    grid_beats
        .sort_by(|a, b| js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time"))));

    let last_beat_time = beats.last().map_or(0.0, |b| js_to_number(field(b, "time")));
    let duration = to_number(
        field(track, "duration"),
        to_number(field(map, "duration"), last_beat_time),
    );

    let has_explicit_meter = beats.iter().any(|b| {
        js_is_truthy(field(b, "downbeat"))
            || js_is_truthy(field(b, "phrase"))
            || !str_or_empty(field(b, "combo")).is_empty()
    });
    let downbeats: Vec<Value> = beats
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            js_is_truthy(field(b, "downbeat"))
                || js_is_truthy(field(b, "phrase"))
                || str_or_empty(field(b, "combo")) == "downbeat"
                || (!has_explicit_meter && grid_step > 0.0 && i % 4 == 0)
        })
        .map(|(_, b)| b.clone())
        .collect();

    let grid_has_explicit_meter = grid_beats.iter().any(|b| {
        js_is_truthy(field(b, "downbeat"))
            || js_is_truthy(field(b, "phrase"))
            || !str_or_empty(field(b, "combo")).is_empty()
    });
    let grid_downbeats: Vec<Value> = grid_beats
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            js_is_truthy(field(b, "downbeat"))
                || js_is_truthy(field(b, "phrase"))
                || str_or_empty(field(b, "combo")) == "downbeat"
                || (!grid_has_explicit_meter && grid_step > 0.0 && i % 4 == 0)
        })
        .map(|(_, b)| b.clone())
        .collect();

    let (q_step, tempo_stability, beat_confidence, downbeat_stability, data_confidence) =
        beat_grid_quality(&beats, grid_step, &downbeats, map);

    let phrase_boundaries: Vec<Value> = downbeats
        .iter()
        .map(|b| {
            let conf = js_to_number(field(b, "confidence")).max(js_to_number(field(b, "strength")));
            make_obj(vec![
                ("time", field(b, "time").clone()),
                ("confidence", js::number(conf)),
            ])
        })
        .collect();

    let camelot = field(extra, "camelot");
    let key = field(extra, "key");
    let has_key_data = js_is_truthy(camelot) || js_is_truthy(key);
    let has_vocal_data = field(extra, "vocalWindows").is_array();
    let step_out = if q_step != 0.0 { q_step } else { grid_step };
    let bpm = if step_out > 0.0 { 60.0 / step_out } else { 0.0 };

    let energy_curve: Vec<Value> = beats
        .iter()
        .map(|b| {
            let imp = js_to_number(field(b, "impact"));
            let str_v = js_to_number(field(b, "strength"));
            let raw_v = if imp != 0.0 && !imp.is_nan() {
                imp
            } else if str_v != 0.0 && !str_v.is_nan() {
                str_v
            } else {
                0.0
            };
            make_obj(vec![
                ("time", field(b, "time").clone()),
                ("value", js::number(raw_v.clamp(0.0, 1.0))),
            ])
        })
        .collect();
    let band_curve = |k: &str| -> Vec<Value> {
        beats
            .iter()
            .map(|b| {
                make_obj(vec![
                    ("time", field(b, "time").clone()),
                    ("value", field(b, k).clone()),
                ])
            })
            .collect()
    };

    let track_id = if js_is_truthy(field(track, "id")) {
        field(track, "id").clone()
    } else {
        Value::String(String::new())
    };
    let track_title = if js_is_truthy(field(track, "title")) {
        field(track, "title").clone()
    } else if js_is_truthy(field(track, "name")) {
        field(track, "name").clone()
    } else {
        Value::String(String::new())
    };
    let track_artist = if js_is_truthy(field(track, "artist")) {
        field(track, "artist").clone()
    } else {
        Value::String(String::new())
    };
    let musical_profile = if js_is_truthy(field(map, "musicalProfile")) {
        field(map, "musicalProfile").clone()
    } else if js_is_truthy(field(extra, "musicalProfile")) {
        field(extra, "musicalProfile").clone()
    } else {
        Value::Null
    };
    let audio_metrics = if js_is_truthy(field(map, "audioMetrics")) {
        field(map, "audioMetrics").clone()
    } else if js_is_truthy(field(extra, "audioMetrics")) {
        field(extra, "audioMetrics").clone()
    } else {
        Value::Null
    };

    let _ = is_present(key);
    make_obj(vec![
        (
            "track",
            make_obj(vec![
                ("id", track_id),
                ("title", track_title),
                ("artist", track_artist),
                ("duration", js::number(duration)),
            ]),
        ),
        (
            "analysis",
            make_obj(vec![
                ("source", Value::String("mineradio".to_string())),
                ("beats", Value::Array(beats.clone())),
                ("downbeats", Value::Array(downbeats)),
                ("gridBeats", Value::Array(grid_beats)),
                ("gridDownbeats", Value::Array(grid_downbeats)),
                ("phraseBoundaries", Value::Array(phrase_boundaries)),
                ("energyCurve", Value::Array(energy_curve)),
                ("lowBand", Value::Array(band_curve("low"))),
                ("bodyBand", Value::Array(band_curve("body"))),
                ("snapBand", Value::Array(band_curve("snap"))),
                ("sections", Value::Array(Vec::new())),
                ("gridStep", js::number(step_out)),
                ("bpm", js::number(bpm)),
                (
                    "camelot",
                    if js_is_truthy(camelot) {
                        camelot.clone()
                    } else {
                        Value::String(String::new())
                    },
                ),
                (
                    "key",
                    if js_is_truthy(key) {
                        key.clone()
                    } else {
                        Value::String(String::new())
                    },
                ),
                (
                    "vocalWindows",
                    Value::Array(normalize_windows(field(extra, "vocalWindows"))),
                ),
                ("hasKeyData", Value::Bool(has_key_data)),
                ("hasVocalData", Value::Bool(has_vocal_data)),
                ("tempoStability", js::number(tempo_stability)),
                ("beatConfidence", js::number(beat_confidence)),
                ("downbeatStability", js::number(downbeat_stability)),
                ("dataConfidence", js::number(data_confidence)),
                ("musicalProfile", musical_profile),
                ("audioMetrics", audio_metrics),
            ]),
        ),
    ])
}
