use crate::js;
use crate::port::helpers::{
    average, field, is_plain_object, js_is_truthy, js_to_number, make_obj, round_digits,
    str_or_empty, to_number,
};
use crate::port::shadow_diagnostics::build_shadow_diagnostics;
use indexmap::IndexMap;
use serde_json::Value;

pub fn round_cue(value: &Value, digits: Option<f64>) -> Value {
    let d = digits.unwrap_or(3.0);
    let n = to_number(value, 0.0);
    js::number(round_digits(n, d))
}

pub fn round_f64(value: f64, digits: f64) -> f64 {
    round_digits(if value.is_finite() { value } else { 0.0 }, digits)
}

fn beat_energy(beat: &Value) -> f64 {
    if !js_is_truthy(beat) {
        return 0.0;
    }
    to_number(field(beat, "impact"), 0.0)
        .max(to_number(field(beat, "strength"), 0.0))
        .max(to_number(field(beat, "body"), 0.0))
        .max(to_number(field(beat, "snap"), 0.0))
        .max(to_number(field(beat, "low"), 0.0))
}

fn normalize_beats(beats: &Value) -> Vec<Value> {
    let Some(arr) = beats.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<(f64, Value)> = arr
        .iter()
        .enumerate()
        .filter_map(|(index, beat)| {
            let mut m = IndexMap::new();
            if is_plain_object(beat)
                && let Some(obj) = beat.as_object()
            {
                for (k, v) in obj {
                    m.insert(k.clone(), v.clone());
                }
            }
            let time = round_f64(to_number(field(beat, "time"), 0.0), 3.0);
            if !time.is_finite() {
                return None;
            }
            m.insert("index".to_string(), Value::from(index as u64));
            m.insert("time".to_string(), js::number(time));
            m.insert(
                "low".to_string(),
                js::number(to_number(field(beat, "low"), 0.0)),
            );
            m.insert(
                "body".to_string(),
                js::number(to_number(field(beat, "body"), 0.0)),
            );
            m.insert(
                "snap".to_string(),
                js::number(to_number(field(beat, "snap"), 0.0)),
            );
            let imp_fb = to_number(field(beat, "strength"), 0.0);
            m.insert(
                "impact".to_string(),
                js::number(to_number(field(beat, "impact"), imp_fb)),
            );
            m.insert(
                "confidence".to_string(),
                js::number(to_number(field(beat, "confidence"), 0.5)),
            );
            Some((time, serde_json::to_value(m).unwrap_or(Value::Null)))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, v)| v).collect()
}

fn infer_grid_step(map: &Value, beats: &[Value]) -> f64 {
    let explicit = to_number(field(map, "gridStep"), 0.0);
    if explicit > 0.0 {
        return explicit;
    }
    let mut deltas = Vec::new();
    for i in 1..beats.len() {
        let delta =
            js_to_number(field(&beats[i], "time")) - js_to_number(field(&beats[i - 1], "time"));
        if delta > 0.0 && delta < 4.0 {
            deltas.push(delta);
        }
    }
    let r = round_f64(average(&deltas), 3.0);
    if r != 0.0 { r } else { 0.5 }
}

fn is_downbeat(beat: &Value, index: usize) -> bool {
    if !js_is_truthy(beat) {
        return false;
    }
    if field(beat, "downbeat") == &Value::Bool(true) || field(beat, "phrase") == &Value::Bool(true)
    {
        return true;
    }
    if str_or_empty(field(beat, "combo")).eq_ignore_ascii_case("downbeat") {
        return true;
    }
    index.is_multiple_of(4)
}

fn beats_in_range(beats: &[Value], start: f64, end: f64) -> Vec<&Value> {
    beats
        .iter()
        .filter(|b| {
            let t = js_to_number(field(b, "time"));
            t >= start && t < end
        })
        .collect()
}

fn build_bars(
    beats: &[Value],
    downbeats: &[Value],
    grid_step: f64,
    duration: f64,
    stable_confidence: f64,
) -> Vec<Value> {
    downbeats
        .iter()
        .enumerate()
        .map(|(index, db)| {
            let start = js_to_number(field(db, "time"));
            let next_t = downbeats
                .get(index + 1)
                .map(|n| js_to_number(field(n, "time")));
            let raw_end = duration.min(next_t.unwrap_or(start + grid_step * 4.0));
            let win_end = if raw_end > start {
                raw_end
            } else {
                start + grid_step * 4.0
            };
            let win = beats_in_range(beats, start, win_end);
            let energies: Vec<f64> = win.iter().map(|b| beat_energy(b)).collect();
            let lows: Vec<f64> = win.iter().map(|b| js_to_number(field(b, "low"))).collect();
            let bodies: Vec<f64> = win.iter().map(|b| js_to_number(field(b, "body"))).collect();
            let snaps: Vec<f64> = win.iter().map(|b| js_to_number(field(b, "snap"))).collect();
            let stab = if win.is_empty() {
                0.0
            } else {
                let cnt = win
                    .iter()
                    .filter(|b| js_to_number(field(b, "confidence")) >= stable_confidence)
                    .count();
                (cnt as f64) / (win.len() as f64)
            };
            make_obj(vec![
                ("index", Value::from(index as u64)),
                ("start", js::number(round_f64(start, 3.0))),
                ("end", js::number(round_f64(win_end, 3.0))),
                ("energy", js::number(round_f64(average(&energies), 3.0))),
                ("lowDensity", js::number(round_f64(average(&lows), 3.0))),
                ("bodyDensity", js::number(round_f64(average(&bodies), 3.0))),
                ("snapDensity", js::number(round_f64(average(&snaps), 3.0))),
                ("beatStability", js::number(round_f64(stab, 3.0))),
            ])
        })
        .collect()
}

fn grid_timing_stability(beats: &[Value], grid_step: f64) -> f64 {
    if grid_step <= 0.0 || beats.len() < 2 {
        return 0.0;
    }
    let mut stable = 0_usize;
    for i in 1..beats.len() {
        let delta_in_beats = (js_to_number(field(&beats[i], "time"))
            - js_to_number(field(&beats[i - 1], "time")))
            / grid_step;
        let nearest = js::math_round(delta_in_beats);
        if nearest >= 1.0 && (delta_in_beats - nearest).abs() <= 0.18 {
            stable += 1;
        }
    }
    round_f64((stable as f64) / ((beats.len() - 1) as f64), 3.0)
}

fn build_phrases(bars: &[Value], duration: f64) -> Vec<Value> {
    let mut phrases = Vec::new();
    let mut i = 0;
    while i < bars.len() {
        let start = &bars[i];
        let end_idx = (i + 8).min(bars.len()) - 1;
        let end = &bars[end_idx];
        let energies: Vec<f64> = bars[i..(i + 8).min(bars.len())]
            .iter()
            .map(|b| js_to_number(field(b, "energy")))
            .collect();
        let bar_cnt = js_to_number(field(end, "index")) - js_to_number(field(start, "index")) + 1.0;
        let _ = duration;
        phrases.push(make_obj(vec![
            ("index", Value::from(phrases.len() as u64)),
            ("start", field(start, "start").clone()),
            ("end", field(end, "end").clone()),
            ("bars", js::number(bar_cnt)),
            ("energy", js::number(round_f64(average(&energies), 3.0))),
        ]));
        i += 8;
    }
    phrases
}

fn build_windows(beats: &[Value], duration: f64, size: f64) -> Value {
    let mut energy = Vec::new();
    let mut bass = Vec::new();
    let mut vocal = Vec::new();
    let mut start = 0.0;
    while start < duration {
        let end = duration.min(start + size);
        let win = beats_in_range(beats, start, end);
        let energies: Vec<f64> = win.iter().map(|b| beat_energy(b)).collect();
        let lows: Vec<f64> = win.iter().map(|b| js_to_number(field(b, "low"))).collect();
        let s_r = js::number(round_f64(start, 3.0));
        let e_r = js::number(round_f64(end, 3.0));
        energy.push(make_obj(vec![
            ("start", s_r.clone()),
            ("end", e_r.clone()),
            ("value", js::number(round_f64(average(&energies), 3.0))),
        ]));
        bass.push(make_obj(vec![
            ("start", s_r.clone()),
            ("end", e_r.clone()),
            ("value", js::number(round_f64(average(&lows), 3.0))),
        ]));
        vocal.push(make_obj(vec![
            ("start", s_r),
            ("end", e_r),
            ("value", Value::from(0)),
        ]));
        start += size;
    }
    make_obj(vec![
        ("energy", Value::Array(energy)),
        ("bass", Value::Array(bass)),
        ("vocal", Value::Array(vocal)),
    ])
}

fn best_candidate(candidates: &[Value], pred: impl Fn(&Value) -> bool) -> Option<&Value> {
    let mut list: Vec<&Value> = candidates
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

fn build_cue_points(
    candidates: &[Value],
    downbeats: &[Value],
    bars: &[Value],
    duration: f64,
) -> Value {
    let intro = best_candidate(candidates, |c| {
        str_or_empty(field(c, "role")) == "entry"
            && (str_or_empty(field(c, "type")) == "intro" || js_to_number(field(c, "time")) <= 24.0)
    })
    .or_else(|| best_candidate(candidates, |c| str_or_empty(field(c, "role")) == "entry"));

    let outro = best_candidate(candidates, |c| {
        let t = str_or_empty(field(c, "type"));
        str_or_empty(field(c, "role")) == "exit" && (t == "outro" || t == "release")
    })
    .or_else(|| best_candidate(candidates, |c| str_or_empty(field(c, "role")) == "exit"));

    let bar_energies: Vec<f64> = bars
        .iter()
        .map(|b| js_to_number(field(b, "energy")))
        .collect();
    let avg_energy = average(&bar_energies);
    let first_strong = bars
        .iter()
        .find(|b| js_to_number(field(b, "energy")) >= avg_energy * 0.95)
        .or_else(|| bars.first());
    let mut exits: Vec<&Value> = candidates
        .iter()
        .filter(|c| js_is_truthy(c) && str_or_empty(field(c, "role")) == "exit")
        .collect();
    exits.sort_by(|a, b| {
        to_number(field(b, "time"), 0.0).total_cmp(&to_number(field(a, "time"), 0.0))
    });
    let last_exit = exits.first().copied();

    let db0 = downbeats
        .first()
        .map_or(0.0, |d| js_to_number(field(d, "time")));
    let intro_t = intro.map_or(db0, |i| js_to_number(field(i, "time")));
    let intro_end = match first_strong {
        Some(fs) => js_to_number(field(fs, "start"))
            .max(intro.map_or(0.0, |i| js_to_number(field(i, "time")))),
        None => 16.0_f64.min(duration),
    };
    let first_strong_db = first_strong.map_or(db0, |fs| js_to_number(field(fs, "start")));
    let outro_start = outro.map_or((duration - 16.0).max(0.0), |o| {
        js_to_number(field(o, "time"))
    });
    let last_safe = last_exit.map_or((duration - 8.0).max(0.0), |le| {
        js_to_number(field(le, "time"))
    });

    make_obj(vec![
        ("introStart", js::number(round_f64(intro_t, 3.0))),
        ("introEnd", js::number(round_f64(intro_end, 3.0))),
        (
            "firstStrongDownbeat",
            js::number(round_f64(first_strong_db, 3.0)),
        ),
        ("outroStart", js::number(round_f64(outro_start, 3.0))),
        ("outroEnd", js::number(round_f64(duration, 3.0))),
        ("lastSafePhraseEnd", js::number(round_f64(last_safe, 3.0))),
    ])
}

fn normalize_audio_metrics(value: &Value) -> Value {
    let metric = |k: &str| -> Value {
        let n = to_number(field(value, k), f64::NAN);
        if n.is_finite() && (-80.0..=6.0).contains(&n) {
            js::number(round_f64(n, 3.0))
        } else {
            Value::Null
        }
    };
    make_obj(vec![
        ("shortTermLufs", metric("shortTermLufs")),
        ("truePeakDbtp", metric("truePeakDbtp")),
    ])
}

pub fn build_cue_profile(input: &Value) -> Value {
    let map = field(input, "map");
    let track = if js_is_truthy(field(input, "track")) {
        field(input, "track").clone()
    } else {
        make_obj(vec![])
    };
    let raw_beats = if js_is_truthy(field(map, "beats")) {
        field(map, "beats")
    } else {
        field(map, "cameraBeats")
    };
    let beats = normalize_beats(raw_beats);
    let grid_step = infer_grid_step(map, &beats);
    let last_end = beats
        .last()
        .map_or(0.0, |b| js_to_number(field(b, "time")) + grid_step);
    let duration = round_f64(
        to_number(field(&track, "duration"), 0.0)
            .max(to_number(field(map, "duration"), 0.0))
            .max(last_end),
        3.0,
    );

    let downbeats: Vec<Value> = beats
        .iter()
        .enumerate()
        .filter(|(i, b)| is_downbeat(b, *i))
        .map(|(_, b)| {
            make_obj(vec![
                ("time", field(b, "time").clone()),
                ("confidence", field(b, "confidence").clone()),
                ("energy", js::number(round_f64(beat_energy(b), 3.0))),
            ])
        })
        .collect();
    let bars = build_bars(&beats, &downbeats, grid_step, duration, 0.75);

    let grid_beats_raw = if field(map, "gridBeats")
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        normalize_beats(field(map, "gridBeats"))
    } else {
        beats.clone()
    };
    let grid_downbeats: Vec<Value> = grid_beats_raw
        .iter()
        .enumerate()
        .filter(|(i, b)| is_downbeat(b, *i))
        .map(|(_, b)| {
            make_obj(vec![
                ("time", field(b, "time").clone()),
                ("confidence", field(b, "confidence").clone()),
                ("energy", js::number(round_f64(beat_energy(b), 3.0))),
            ])
        })
        .collect();
    let grid_bars = build_bars(&grid_beats_raw, &grid_downbeats, grid_step, duration, 0.7);

    let db_confs: Vec<f64> = grid_downbeats
        .iter()
        .map(|b| js_to_number(field(b, "confidence")))
        .collect();
    let bar_stabs: Vec<f64> = grid_bars
        .iter()
        .map(|b| js_to_number(field(b, "beatStability")))
        .collect();
    let cands = field(input, "candidates")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let musical_prof = if js_is_truthy(field(map, "musicalProfile")) {
        field(map, "musicalProfile").clone()
    } else {
        Value::Null
    };

    let mut pairs = vec![
        ("track", track),
        ("duration", js::number(duration)),
        (
            "bpm",
            js::number(if grid_step > 0.0 {
                round_f64(60.0 / grid_step, 2.0)
            } else {
                0.0
            }),
        ),
        ("gridStep", js::number(grid_step)),
        ("beats", Value::Array(beats.clone())),
        ("downbeats", Value::Array(downbeats.clone())),
        ("bars", Value::Array(bars.clone())),
        (
            "gridQuality",
            make_obj(vec![
                ("downbeatCount", Value::from(grid_downbeats.len() as u64)),
                (
                    "downbeatConfidence",
                    js::number(round_f64(average(&db_confs), 3.0)),
                ),
                (
                    "beatStability",
                    js::number(round_f64(average(&bar_stabs), 3.0)),
                ),
                (
                    "timingStability",
                    js::number(grid_timing_stability(&grid_beats_raw, grid_step)),
                ),
            ]),
        ),
        ("phrases", Value::Array(build_phrases(&bars, duration))),
        (
            "cuePoints",
            build_cue_points(&cands, &downbeats, &bars, duration),
        ),
        ("windows", build_windows(&beats, duration, 8.0)),
        ("candidates", Value::Array(cands)),
        ("musicalProfile", musical_prof),
        (
            "audioMetrics",
            normalize_audio_metrics(field(map, "audioMetrics")),
        ),
    ];
    let profile_pre = make_obj(pairs.clone());
    let shadow = build_shadow_diagnostics(&profile_pre);
    pairs.push(("shadow", shadow));
    make_obj(pairs)
}
