use crate::js;
use crate::port::cue_profile::round_f64;
use crate::port::helpers::{
    average, field, is_plain_object, js_is_truthy, js_to_number, make_obj, str_or_empty, to_number,
};
use crate::port::lrc_anchors::LrcLine;
use crate::port::transition_evaluator::{
    evaluate_transition_pair, infer_style_compatibility, is_closed_outgoing_phrase_str,
};
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;

fn beat_energy(beat: &Value) -> f64 {
    if !js_is_truthy(beat) {
        return 0.0;
    }
    to_number(field(beat, "low"), 0.0)
        .max(to_number(field(beat, "body"), 0.0))
        .max(to_number(field(beat, "snap"), 0.0))
        .max(to_number(field(beat, "impact"), 0.0))
        .max(to_number(field(beat, "strength"), 0.0))
}

fn window_stats(beats: &[Value], start: f64, duration: f64) -> (f64, f64, f64) {
    let win: Vec<&Value> = beats
        .iter()
        .filter(|b| {
            let t = js_to_number(field(b, "time"));
            t >= start && t < start + duration
        })
        .collect();
    if win.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let energies: Vec<f64> = win.iter().map(|b| beat_energy(b)).collect();
    let lows: Vec<f64> = win
        .iter()
        .map(|b| to_number(field(b, "low"), 0.0))
        .collect();
    let stable_cnt = win
        .iter()
        .filter(|b| to_number(field(b, "confidence"), 0.8) >= 0.75)
        .count();
    (
        round_f64(average(&energies), 3.0),
        round_f64(average(&lows), 3.0),
        round_f64((stable_cnt as f64) / (win.len() as f64), 3.0),
    )
}

fn candidate_metric_fields(beats: &[Value], time: f64) -> Vec<(&'static str, Value)> {
    let (before_e, _, _) = window_stats(beats, (time - 8.0).max(0.0), 8.0);
    let (after_e, after_low, after_stab) = window_stats(beats, time, 8.0);
    vec![
        ("energyBefore", js::number(before_e)),
        ("energyAfter", js::number(after_e)),
        ("vocalDensity", Value::from(0)),
        ("lowDensity", js::number(after_low)),
        ("beatStability", js::number(after_stab)),
    ]
}

fn role_order(role: &str) -> u8 {
    match role {
        "exit" => 0,
        "entry" => 1,
        "avoid-exit" => 2,
        _ => 5,
    }
}

fn unique_candidates(candidates: Vec<Value>) -> Vec<Value> {
    let mut filtered: Vec<Value> = candidates
        .into_iter()
        .filter(|c| js_to_number(field(c, "time")).is_finite())
        .collect();
    filtered.sort_by(|a, b| {
        role_order(&str_or_empty(field(a, "role")))
            .cmp(&role_order(&str_or_empty(field(b, "role"))))
            .then_with(|| {
                js_to_number(field(b, "confidence"))
                    .total_cmp(&js_to_number(field(a, "confidence")))
            })
            .then_with(|| js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time"))))
    });
    let mut out: Vec<Value> = Vec::new();
    for cand in filtered {
        let ct = str_or_empty(field(&cand, "type"));
        let ctime = js_to_number(field(&cand, "time"));
        let dup = out.iter().any(|item| {
            str_or_empty(field(item, "type")) == ct
                && (js_to_number(field(item, "time")) - ctime).abs() < 1.5
        });
        if !dup {
            out.push(cand);
        }
    }
    out
}

fn add_lyric_candidates(candidates: &mut Vec<Value>, lines: &[LrcLine], beats: &[Value]) {
    let mut groups: IndexMap<&str, Vec<&LrcLine>> = IndexMap::new();
    for line in lines {
        if line.normalized.encode_utf16().count() < 4 {
            continue;
        }
        groups
            .entry(line.normalized.as_str())
            .or_default()
            .push(line);
    }
    for group in groups.into_values().filter(|g| g.len() >= 2) {
        let repeats = group.len();
        for line in &group {
            let metrics = candidate_metric_fields(beats, line.time);
            let e_before = js_to_number(&metrics[0].1);
            let e_after = js_to_number(&metrics[1].1);
            let ctype = if e_after >= e_before {
                "chorus"
            } else {
                "hook"
            };
            let conf = round_f64(
                (0.56 + (repeats as f64) * 0.08 + (e_after - e_before).max(0.0) * 0.5).min(0.95),
                3.0,
            );
            let mut pairs = vec![
                ("type", Value::String(ctype.to_string())),
                ("role", Value::String("entry".to_string())),
                ("source", Value::String("lyric".to_string())),
                ("time", js::number(round_f64(line.time, 3.0))),
                ("confidence", js::number(conf)),
                ("text", Value::String(line.text.clone())),
                ("repeats", Value::from(repeats as u64)),
            ];
            pairs.extend(metrics);
            candidates.push(make_obj(pairs));

            let before = lines
                .iter()
                .rfind(|item| item.time < line.time && item.time >= line.time - 10.0);
            if let Some(bf) = before {
                let bconf = round_f64((0.5 + (repeats as f64) * 0.07).min(0.9), 3.0);
                let resolves_to = make_obj(vec![
                    ("type", Value::String(ctype.to_string())),
                    ("time", js::number(round_f64(line.time, 3.0))),
                    ("text", Value::String(line.text.clone())),
                ]);
                let mut bpairs = vec![
                    ("type", Value::String("pre-section".to_string())),
                    ("role", Value::String("entry".to_string())),
                    ("source", Value::String("lyric".to_string())),
                    ("time", js::number(round_f64(bf.time, 3.0))),
                    ("confidence", js::number(bconf)),
                    ("text", Value::String(bf.text.clone())),
                    ("resolvesTo", resolves_to),
                ];
                bpairs.extend(candidate_metric_fields(beats, bf.time));
                candidates.push(make_obj(bpairs));
            }
        }
    }

    if let Some(last_lyric) = lines.last() {
        let mut pairs = vec![
            ("type", Value::String("outro".to_string())),
            ("role", Value::String("exit".to_string())),
            ("time", js::number(round_f64(last_lyric.time, 3.0))),
            ("confidence", js::number(0.62)),
            ("text", Value::String(last_lyric.text.clone())),
        ];
        pairs.extend(candidate_metric_fields(beats, last_lyric.time));
        candidates.push(make_obj(pairs));
    }
}

fn add_energy_candidates(candidates: &mut Vec<Value>, beats: &[Value], duration: f64) {
    if beats.is_empty() {
        return;
    }
    let step = to_number(field(&beats[0], "step"), 0.0).max(0.5);
    let scan_step = (step * 8.0).max(4.0);
    let mut windows: Vec<(f64, f64)> = Vec::new();
    let mut time = 0.0;
    while time < duration - 8.0 {
        let (e, _, _) = window_stats(beats, time, 8.0);
        windows.push((round_f64(time, 3.0), e));
        time += scan_step;
    }
    if windows.is_empty() {
        return;
    }

    let early: Vec<(f64, f64)> = windows
        .iter()
        .copied()
        .filter(|(t, _)| *t <= 24.0_f64.min(duration - 8.0))
        .collect();
    let mut rise: Option<(f64, f64)> = None;
    for (idx, &(wt, we)) in early.iter().enumerate().skip(1) {
        let prior = early[..idx].iter().min_by(|a, b| a.1.total_cmp(&b.1));
        let (_, _, stab) = window_stats(beats, wt, 8.0);
        let next = early.get(idx + 1).copied();
        if let Some(&(_, pe)) = prior
            && we - pe >= 0.12
            && stab >= 0.35
            && next.is_none_or(|(_, ne)| ne >= we - 0.04)
        {
            rise = Some((wt, we));
            break;
        }
    }
    if let Some((rt, re)) = rise
        && let Some(&(lt, le)) = early
            .iter()
            .filter(|(t, _)| *t < rt)
            .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.total_cmp(&b.0)))
    {
        let contrast = re - le;
        let resolves = make_obj(vec![
            ("type", Value::String("strong-entry".to_string())),
            ("time", js::number(round_f64(rt + 4.0, 3.0))),
        ]);
        let mut pairs = vec![
            ("type", Value::String("intro".to_string())),
            ("role", Value::String("entry".to_string())),
            ("source", Value::String("energy".to_string())),
            ("time", js::number(lt)),
            (
                "confidence",
                js::number(round_f64((0.58 + contrast * 0.4).min(0.9), 3.0)),
            ),
            ("resolvesTo", resolves),
        ];
        pairs.extend(candidate_metric_fields(beats, lt));
        candidates.push(make_obj(pairs));
    }

    let mut sorted = windows.clone();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (pt, pe) = sorted[0];
    let mut peak_pairs = vec![
        ("type", Value::String("peak".to_string())),
        ("role", Value::String("avoid-exit".to_string())),
        ("time", js::number(pt)),
        (
            "confidence",
            js::number(round_f64((0.55 + pe * 0.4).min(0.95), 3.0)),
        ),
    ];
    peak_pairs.extend(candidate_metric_fields(beats, pt));
    candidates.push(make_obj(peak_pairs));

    if let Some(&(rel_t, rel_e)) = windows
        .iter()
        .filter(|(t, e)| *t > pt + 8.0 && *e <= pe * 0.82)
        .min_by(|a, b| a.0.total_cmp(&b.0))
    {
        let mut rel_pairs = vec![
            ("type", Value::String("release".to_string())),
            ("role", Value::String("exit".to_string())),
            ("time", js::number(rel_t)),
            (
                "confidence",
                js::number(round_f64(
                    (0.5 + (pe - rel_e).max(0.0) * 0.6).min(0.92),
                    3.0,
                )),
            ),
        ];
        rel_pairs.extend(candidate_metric_fields(beats, rel_t));
        candidates.push(make_obj(rel_pairs));
    }

    let tail_start = (duration - 16.0).max(0.0);
    let mut tail_pairs = vec![
        ("type", Value::String("outro".to_string())),
        ("role", Value::String("exit".to_string())),
        ("time", js::number(round_f64(tail_start, 3.0))),
        ("confidence", js::number(0.58)),
    ];
    tail_pairs.extend(candidate_metric_fields(beats, tail_start));
    candidates.push(make_obj(tail_pairs));
}

pub fn analyze_section_candidates(opts: &Value) -> Value {
    let fixture = field(opts, "fixture");
    let map = field(fixture, "map");
    let mut beats: Vec<Value> = field(map, "beats").as_array().cloned().unwrap_or_default();
    beats.sort_by(|a, b| js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time"))));
    let last_t = beats.last().map_or(0.0, |b| js_to_number(field(b, "time")));
    let duration = to_number(field(field(fixture, "track"), "duration"), 0.0)
        .max(to_number(field(map, "duration"), 0.0))
        .max(last_t);

    let mut candidates = Vec::new();
    add_energy_candidates(&mut candidates, &beats, duration);
    let lrc_lines: Vec<LrcLine> = field(opts, "lrcLines")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(LrcLine::from_value)
        .collect();
    add_lyric_candidates(&mut candidates, &lrc_lines, &beats);

    let track = if js_is_truthy(field(fixture, "track")) {
        field(fixture, "track").clone()
    } else {
        make_obj(vec![])
    };
    make_obj(vec![
        ("track", track),
        ("duration", js::number(round_f64(duration, 3.0))),
        ("candidates", Value::Array(unique_candidates(candidates))),
    ])
}

pub fn score_exit_num(candidate: &Value) -> f64 {
    if !js_is_truthy(candidate) || str_or_empty(field(candidate, "role")) != "exit" {
        return 0.0;
    }
    let conf = js_to_number(field(candidate, "confidence"));
    let mut score = if conf != 0.0 && conf.is_finite() {
        conf
    } else {
        0.0
    };
    let t = str_or_empty(field(candidate, "type"));
    if t == "release" {
        score += 0.18;
    }
    if t == "outro" {
        score += 0.12;
    }
    if js_to_number(field(candidate, "energyAfter"))
        < js_to_number(field(candidate, "energyBefore"))
    {
        score += 0.08;
    }
    score
}

pub fn score_exit(candidate: &Value) -> Value {
    js::number(score_exit_num(candidate))
}

pub fn score_late_exit_num(candidate: &Value, duration: f64) -> f64 {
    if !js_is_truthy(candidate) || str_or_empty(field(candidate, "role")) != "exit" {
        return 0.0;
    }
    let late_ratio = if duration > 0.0 {
        (js_to_number(field(candidate, "time")) / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut score = score_exit_num(candidate) + late_ratio * 0.42;
    if str_or_empty(field(candidate, "type")) == "outro" {
        score += 0.26;
    }
    score
}

pub fn score_entry_num(candidate: &Value) -> f64 {
    if !js_is_truthy(candidate) || str_or_empty(field(candidate, "role")) != "entry" {
        return 0.0;
    }
    let conf = js_to_number(field(candidate, "confidence"));
    let mut score = if conf != 0.0 && conf.is_finite() {
        conf
    } else {
        0.0
    };
    let t = str_or_empty(field(candidate, "type"));
    if t == "pre-section" {
        score += 0.2;
    }
    if t == "chorus" || t == "hook" {
        score += 0.1;
    }
    let rt = str_or_empty(field(field(candidate, "resolvesTo"), "type"));
    if rt == "chorus" || rt == "hook" {
        score += 0.08;
    }
    score
}

pub fn score_entry(candidate: &Value) -> Value {
    js::number(score_entry_num(candidate))
}

fn has_nearby_closed_outgoing_phrase(exit: &Value, exits: &[Value]) -> bool {
    if !js_is_truthy(exit) || js_is_truthy(field(exit, "text")) {
        return false;
    }
    let et = to_number(field(exit, "time"), 0.0);
    exits.iter().any(|c| {
        js_is_truthy(c)
            && js_is_truthy(field(c, "text"))
            && (to_number(field(c, "time"), 0.0) - et).abs() <= 8.0
            && is_closed_outgoing_phrase_str(&str_or_empty(field(c, "text")))
    })
}

pub fn score_candidate_pair_fn(
    exit: &Value,
    entry: &Value,
    from_analysis: &Value,
    to_analysis: &Value,
    exit_score_fn: &dyn Fn(&Value) -> f64,
    exits: &[Value],
) -> Value {
    let base_score = (exit_score_fn(exit) * 0.5) + (score_entry_num(entry) * 0.5);
    let eval_opts = make_obj(vec![
        ("exit", exit.clone()),
        ("entry", entry.clone()),
        (
            "fromDuration",
            js::number(to_number(field(from_analysis, "duration"), 0.0)),
        ),
        (
            "toDuration",
            js::number(to_number(field(to_analysis, "duration"), 0.0)),
        ),
        (
            "styleCompatibility",
            infer_style_compatibility(from_analysis, to_analysis),
        ),
    ]);
    let mut evaluation = evaluate_transition_pair(&eval_opts);
    let near_closed = has_nearby_closed_outgoing_phrase(exit, exits);
    let eval_score = js_to_number(field(&evaluation, "score"));
    let eval_recipe = str_or_empty(field(&evaluation, "recipe"));

    let mut pair_score = (base_score * 0.7) + (eval_score * 0.3);
    if eval_recipe == "lyric-handoff" {
        pair_score += 0.22;
    } else if eval_recipe == "instrumental-outro-to-vocal-hook" {
        pair_score += 0.07;
    }

    let mut risks_set: IndexSet<String> = field(&evaluation, "risks")
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    if risks_set.contains("closed outgoing phrase") {
        pair_score = pair_score.min(0.74);
    }
    if near_closed {
        pair_score = pair_score.min(0.74);
        risks_set.insert("near closed outgoing phrase".to_string());
        if is_plain_object(&evaluation)
            && let Some(obj) = evaluation.as_object_mut()
        {
            obj.insert(
                "risks".to_string(),
                Value::Array(risks_set.into_iter().map(Value::String).collect()),
            );
        }
    }

    let recipe = if !eval_recipe.is_empty() {
        eval_recipe
    } else if str_or_empty(field(entry, "type")) == "pre-section" {
        "outro-to-chorus".to_string()
    } else {
        "section-jump".to_string()
    };

    make_obj(vec![
        ("exit", exit.clone()),
        ("entry", entry.clone()),
        ("recipe", Value::String(recipe)),
        ("score", js::number(round_f64(pair_score.min(0.99), 3.0))),
        ("evaluation", evaluation),
        ("baseScore", js::number(base_score)),
    ])
}

pub fn score_candidate_pair_js(
    exit: &Value,
    entry: &Value,
    from_analysis: &Value,
    to_analysis: &Value,
    exits: &Value,
) -> Value {
    let exits_slice = exits.as_array().map_or(&[][..], Vec::as_slice);
    score_candidate_pair_fn(
        exit,
        entry,
        from_analysis,
        to_analysis,
        &score_exit_num,
        exits_slice,
    )
}

pub fn choose_transition_candidates(
    from_analysis: &Value,
    to_analysis: &Value,
    opts: &Value,
) -> Value {
    let late_bias = str_or_empty(field(opts, "exitBias")) == "late";
    let from_dur = to_number(field(from_analysis, "duration"), 0.0);
    let exit_score_fn = |c: &Value| -> f64 {
        if late_bias {
            score_late_exit_num(c, from_dur)
        } else {
            score_exit_num(c)
        }
    };
    let from_structure = field(from_analysis, "structureMap");
    let to_structure = field(to_analysis, "structureMap");
    let protected_until = to_number(field(from_structure, "protectedUntil"), 0.0);

    let source_exits: Vec<Value> = if field(from_structure, "exitCandidates")
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        field(from_structure, "exitCandidates")
            .as_array()
            .cloned()
            .unwrap_or_default()
    } else {
        field(from_analysis, "candidates")
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter(|c| str_or_empty(field(c, "role")) == "exit")
            .cloned()
            .collect()
    };

    let source_entries: Vec<Value> = if field(to_structure, "entryCandidates")
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        field(to_structure, "entryCandidates")
            .as_array()
            .cloned()
            .unwrap_or_default()
    } else {
        field(to_analysis, "candidates")
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter(|c| str_or_empty(field(c, "role")) == "entry")
            .cloned()
            .collect()
    };

    let mut exits: Vec<Value> = source_exits
        .into_iter()
        .filter(|c| {
            str_or_empty(field(c, "role")) == "exit"
                && to_number(field(c, "time"), 0.0) >= protected_until
        })
        .collect();
    exits.sort_by(|a, b| {
        exit_score_fn(b).total_cmp(&exit_score_fn(a)).then_with(|| {
            if late_bias {
                js_to_number(field(b, "time")).total_cmp(&js_to_number(field(a, "time")))
            } else {
                js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time")))
            }
        })
    });

    let mut entries: Vec<Value> = source_entries
        .into_iter()
        .filter(|c| str_or_empty(field(c, "role")) == "entry")
        .collect();
    entries.sort_by(|a, b| {
        score_entry_num(b)
            .total_cmp(&score_entry_num(a))
            .then_with(|| js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time"))))
    });

    let mut pairs = Vec::new();
    for exit in exits.iter().take(6) {
        for entry in entries.iter().take(6) {
            pairs.push(score_candidate_pair_fn(
                exit,
                entry,
                from_analysis,
                to_analysis,
                &exit_score_fn,
                &exits,
            ));
        }
    }
    pairs.sort_by(|a, b| {
        js_to_number(field(b, "score"))
            .total_cmp(&js_to_number(field(a, "score")))
            .then_with(|| {
                let bh = js_to_number(field(
                    field(field(b, "evaluation"), "dimensions"),
                    "lyricHandoff",
                ));
                let ah = js_to_number(field(
                    field(field(a, "evaluation"), "dimensions"),
                    "lyricHandoff",
                ));
                bh.total_cmp(&ah)
            })
            .then_with(|| {
                exit_score_fn(field(b, "exit")).total_cmp(&exit_score_fn(field(a, "exit")))
            })
            .then_with(|| {
                score_entry_num(field(b, "entry")).total_cmp(&score_entry_num(field(a, "entry")))
            })
    });

    let chosen = pairs.into_iter().next().unwrap_or_else(|| {
        score_candidate_pair_fn(
            exits.first().unwrap_or(&Value::Null),
            entries.first().unwrap_or(&Value::Null),
            from_analysis,
            to_analysis,
            &exit_score_fn,
            &exits,
        )
    });

    make_obj(vec![
        ("recipe", field(&chosen, "recipe").clone()),
        ("exit", field(&chosen, "exit").clone()),
        ("entry", field(&chosen, "entry").clone()),
        ("score", field(&chosen, "score").clone()),
        ("evaluation", field(&chosen, "evaluation").clone()),
        ("protectedUntil", js::number(protected_until)),
        ("exitCandidateCount", Value::from(exits.len() as u64)),
        ("entryCandidateCount", Value::from(entries.len() as u64)),
    ])
}
