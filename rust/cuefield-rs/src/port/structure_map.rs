use crate::js;
use crate::port::cue_profile::round_f64;
use crate::port::helpers::{
    average, field, js_is_truthy, js_to_number, make_obj, str_or_empty, to_number,
};
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;

fn repeated_lyric_times(lines: &[Value]) -> Vec<f64> {
    let mut groups: IndexMap<String, Vec<f64>> = IndexMap::new();
    for line in lines {
        let key = str_or_empty(field(line, "normalized")).trim().to_string();
        if key.encode_utf16().count() < 4 {
            continue;
        }
        groups
            .entry(key)
            .or_default()
            .push(to_number(field(line, "time"), 0.0));
    }
    let mut out: Vec<f64> = groups
        .into_values()
        .filter(|times| times.len() >= 2)
        .flatten()
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

#[derive(Clone)]
struct LyricBlock {
    lines: Vec<(String, f64)>,
    occurrences: usize,
    first_time: f64,
}

fn repeated_lyric_blocks(lines: &[Value]) -> Vec<LyricBlock> {
    let mut unique: IndexMap<String, (String, f64)> = IndexMap::new();
    for line in lines {
        let norm = str_or_empty(field(line, "normalized")).trim().to_string();
        let time = to_number(field(line, "time"), f64::NAN);
        if norm.encode_utf16().count() < 4 || !time.is_finite() {
            continue;
        }
        let key = format!("{norm}\0{}", js::number_to_string(time));
        unique.entry(key).or_insert((norm, time));
    }
    let mut sorted: Vec<(String, f64)> = unique.into_values().collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));

    let mut pairs: IndexMap<String, Vec<usize>> = IndexMap::new();
    for index in 0..sorted.len().saturating_sub(1) {
        let first = &sorted[index].0;
        let second = &sorted[index + 1].0;
        if first.encode_utf16().count() < 4 || second.encode_utf16().count() < 4 || first == second
        {
            continue;
        }
        let key = format!("{first}\0{second}");
        pairs.entry(key).or_default().push(index);
    }

    let mut out = Vec::new();
    for indexes in pairs.into_values().filter(|idxs| idxs.len() >= 2) {
        let occ = indexes.len();
        for first_idx in indexes {
            out.push(LyricBlock {
                lines: sorted[first_idx..first_idx + 2].to_vec(),
                occurrences: occ,
                first_time: sorted[first_idx].1,
            });
        }
    }
    out.sort_by(|a, b| a.first_time.total_cmp(&b.first_time));
    out
}

fn phrase_for_time(phrases: &[Value], time: f64) -> Option<(usize, &Value)> {
    phrases.iter().enumerate().find(|(_, p)| {
        time >= to_number(field(p, "start"), 0.0) && time < to_number(field(p, "end"), 0.0)
    })
}

struct Signature {
    phrase_idx: Option<usize>,
    end: Option<f64>,
    source: &'static str,
    ctype: Option<&'static str>,
    confidence: f64,
    repeated_line_count: Option<usize>,
    repeated_block_count: Option<usize>,
    energy_lift: Option<f64>,
    sustained_energy: Option<bool>,
}

fn signature_phrase(profile: &Value, lrc_lines: &[Value]) -> Signature {
    let phrases = field(profile, "phrases")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let energies: Vec<f64> = phrases
        .iter()
        .map(|p| to_number(field(p, "energy"), f64::NAN))
        .collect();
    let mean = average(&energies);

    for block in repeated_lyric_blocks(lrc_lines) {
        let block_phrases: Vec<(usize, &Value)> = block
            .lines
            .iter()
            .filter_map(|(_, t)| phrase_for_time(phrases, *t))
            .collect();
        if block_phrases.len() == block.lines.len()
            && let (Some(&(first_idx, _)), Some(&(_, last_p))) =
                (block_phrases.first(), block_phrases.last())
            && block_phrases
                .iter()
                .all(|(_, p)| to_number(field(p, "energy"), 0.0) >= mean * 0.95)
        {
            let bp_energies: Vec<f64> = block_phrases
                .iter()
                .map(|(_, p)| to_number(field(p, "energy"), 0.0))
                .collect();
            let energy_lift = average(&bp_energies) - mean;
            return Signature {
                phrase_idx: Some(first_idx),
                end: Some(js_to_number(field(last_p, "end"))),
                source: "lyric+beat",
                ctype: None,
                confidence: 0.88,
                repeated_line_count: Some(block.lines.len()),
                repeated_block_count: Some(block.occurrences),
                energy_lift: Some(energy_lift),
                sustained_energy: Some(true),
            };
        }
    }

    for t in repeated_lyric_times(lrc_lines) {
        if let Some((idx, p)) = phrase_for_time(phrases, t)
            && to_number(field(p, "energy"), 0.0) >= mean * 0.95
        {
            return Signature {
                phrase_idx: Some(idx),
                end: None,
                source: "lyric+beat",
                ctype: Some("hook-candidate"),
                confidence: 0.5,
                repeated_line_count: None,
                repeated_block_count: None,
                energy_lift: None,
                sustained_energy: None,
            };
        }
    }

    let sustained_idx = phrases.iter().enumerate().skip(1).find_map(|(i, p)| {
        let next = phrases.get(i + 1)?;
        if to_number(field(p, "energy"), 0.0) >= mean * 1.05
            && to_number(field(next, "energy"), 0.0) >= mean * 0.95
        {
            Some(i)
        } else {
            None
        }
    });

    let fallback_idx = sustained_idx.or_else(|| {
        if phrases.len() > 1 {
            let mut rest: Vec<(usize, f64)> = phrases
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, p)| (i, to_number(field(p, "energy"), 0.0)))
                .collect();
            rest.sort_by(|a, b| b.1.total_cmp(&a.1));
            rest.first().map(|&(i, _)| i)
        } else if !phrases.is_empty() {
            Some(0)
        } else {
            None
        }
    });

    Signature {
        phrase_idx: fallback_idx,
        end: None,
        source: "beat-only",
        ctype: Some("drop"),
        confidence: if sustained_idx.is_some() { 0.62 } else { 0.42 },
        repeated_line_count: None,
        repeated_block_count: None,
        energy_lift: None,
        sustained_energy: None,
    }
}

fn late_penalty(exit_ratio: f64) -> f64 {
    if exit_ratio <= 0.65 {
        0.0
    } else if exit_ratio <= 0.78 {
        round_f64((exit_ratio - 0.65) / 0.13 * 0.25, 3.0)
    } else {
        round_f64(0.45 + ((exit_ratio - 0.78) * 0.5).min(0.2), 3.0)
    }
}

fn build_vocal_windows(lines: &[Value], duration: f64) -> Vec<Value> {
    let mut times: Vec<f64> = lines
        .iter()
        .filter(|line| {
            let s = if js_is_truthy(field(line, "normalized")) {
                str_or_empty(field(line, "normalized"))
            } else {
                str_or_empty(field(line, "text"))
            };
            !s.trim().is_empty()
        })
        .filter_map(|line| {
            let n = to_number(field(line, "time"), f64::NAN);
            if n.is_finite() { Some(n) } else { None }
        })
        .collect();
    times.sort_by(f64::total_cmp);

    let mut seen: IndexSet<u64> = IndexSet::new();
    let mut timed = Vec::new();
    for t in times {
        let key = round_f64(t, 3.0);
        let kbits = if key == 0.0 { 0.0_f64 } else { key }.to_bits();
        if seen.insert(kbits) {
            timed.push(t);
        }
    }

    let mut windows = Vec::new();
    for (idx, &start) in timed.iter().enumerate() {
        let est_end = match timed.get(idx + 1) {
            Some(&next) => (start + 6.5).min((start + 0.8).max(next - 0.18)),
            None => start + 4.5,
        };
        let dur_cap = to_number(
            &if duration.is_finite() {
                js::number(duration)
            } else {
                Value::Null
            },
            est_end,
        );
        let s_r = round_f64(start, 3.0);
        let e_r = round_f64(dur_cap.max(start).min(est_end), 3.0);
        if e_r > s_r {
            windows.push(make_obj(vec![
                ("start", js::number(s_r)),
                ("end", js::number(e_r)),
            ]));
        }
    }
    windows
}

fn build_exit_candidates(profile: &Value, protected_until: f64) -> Vec<Value> {
    let phrases = field(profile, "phrases")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let duration = to_number(field(profile, "duration"), 0.0);
    let search_start = protected_until;
    let search_end = search_start.max(duration - 8.0);
    let mut candidates = Vec::new();

    for (index, phrase) in phrases.iter().enumerate() {
        let time = to_number(field(phrase, "end"), 0.0);
        if time < search_start || time > search_end {
            continue;
        }
        let next = phrases.get(index + 1);
        let before = to_number(field(phrase, "energy"), 0.0);
        let after = next.map_or(before, |n| to_number(field(n, "energy"), 0.0));
        let delta = after - before;
        let exit_ratio = if duration > 0.0 {
            round_f64(time / duration, 3.0)
        } else {
            0.0
        };
        let etype = if time == protected_until {
            "post-hook-boundary"
        } else if delta <= -0.08 {
            "release"
        } else {
            "phrase-boundary"
        };
        candidates.push(make_obj(vec![
            ("type", Value::String(etype.to_string())),
            ("role", Value::String("exit".to_string())),
            ("source", Value::String("structure".to_string())),
            ("time", js::number(round_f64(time, 3.0))),
            (
                "confidence",
                js::number(round_f64((0.58 - delta * 0.5).clamp(0.35, 0.9), 3.0)),
            ),
            ("energyBefore", js::number(round_f64(before, 3.0))),
            ("energyAfter", js::number(round_f64(after, 3.0))),
            ("beatStability", Value::from(0)),
            ("lowDensity", Value::from(0)),
            ("vocalDensity", Value::from(0)),
            ("exitRatio", js::number(exit_ratio)),
            ("latePenalty", js::number(late_penalty(exit_ratio))),
        ]));
    }

    if candidates.is_empty() && duration > protected_until {
        let t = protected_until.max(duration - 2.0);
        let exit_ratio = if duration > 0.0 {
            round_f64(t / duration, 3.0)
        } else {
            0.0
        };
        candidates.push(make_obj(vec![
            ("type", Value::String("natural-tail".to_string())),
            ("role", Value::String("exit".to_string())),
            ("source", Value::String("structure".to_string())),
            ("time", js::number(round_f64(t, 3.0))),
            ("confidence", js::number(0.35)),
            ("energyBefore", Value::from(0)),
            ("energyAfter", Value::from(0)),
            ("beatStability", Value::from(0)),
            ("lowDensity", Value::from(0)),
            ("vocalDensity", Value::from(0)),
            ("exitRatio", js::number(exit_ratio)),
            (
                "latePenalty",
                js::number(if duration > 0.0 {
                    late_penalty(t / duration)
                } else {
                    0.0
                }),
            ),
        ]));
    }
    candidates
}

fn evidence_fields(sig: &Signature) -> Vec<(&'static str, Value)> {
    let (Some(rlc), Some(rbc), Some(el), Some(se)) = (
        sig.repeated_line_count,
        sig.repeated_block_count,
        sig.energy_lift,
        sig.sustained_energy,
    ) else {
        return Vec::new();
    };
    let el_r = js::number(round_f64(el, 3.0));
    let ev = make_obj(vec![
        ("repeatedLineCount", Value::from(rlc as u64)),
        ("repeatedBlockCount", Value::from(rbc as u64)),
        ("energyLift", el_r.clone()),
        ("sustainedEnergy", Value::Bool(se)),
    ]);
    vec![
        ("repeatedLineCount", Value::from(rlc as u64)),
        ("repeatedBlockCount", Value::from(rbc as u64)),
        ("energyLift", el_r),
        ("sustainedEnergy", Value::Bool(se)),
        ("evidence", ev),
    ]
}

pub fn build_structure_map(opts: &Value) -> Value {
    let profile = field(opts, "profile");
    let phrases = field(profile, "phrases")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let lrc_lines = field(opts, "lrcLines")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let sig = signature_phrase(profile, lrc_lines);
    let sig_phrase = sig.phrase_idx.and_then(|i| phrases.get(i));

    let duration = to_number(field(profile, "duration"), 0.0);
    let protected_until = round_f64(
        match sig_phrase {
            Some(p) => sig.end.unwrap_or_else(|| to_number(field(p, "end"), 0.0)),
            None => duration.min(32.0),
        },
        3.0,
    );

    let fallback_entry = make_obj(vec![
        ("type", Value::String("start".to_string())),
        ("role", Value::String("entry".to_string())),
        ("source", Value::String("fallback".to_string())),
        ("time", Value::from(0)),
        ("confidence", js::number(0.35)),
        ("energyBefore", Value::from(0)),
        ("energyAfter", Value::from(0)),
        ("vocalDensity", Value::from(0)),
        ("lowDensity", Value::from(0)),
        ("beatStability", Value::from(0)),
        ("playFrom", Value::from(0)),
        ("landingAt", Value::from(0)),
        ("landingType", Value::String("start".to_string())),
    ]);

    let sig_type = if sig.source == "lyric+beat" {
        sig.ctype.unwrap_or("hook")
    } else {
        sig.ctype.unwrap_or("drop")
    };

    let sig_entry = if let Some(p) = sig_phrase
        && sig.confidence >= 0.6
    {
        let start_r = js::number(round_f64(to_number(field(p, "start"), 0.0), 3.0));
        let mut pairs = vec![
            ("type", Value::String(sig_type.to_string())),
            ("role", Value::String("entry".to_string())),
            ("source", Value::String(sig.source.to_string())),
            ("time", start_r.clone()),
            ("confidence", js::number(sig.confidence)),
            ("energyBefore", Value::from(0)),
            (
                "energyAfter",
                js::number(round_f64(to_number(field(p, "energy"), 0.0), 3.0)),
            ),
            (
                "vocalDensity",
                if sig.source == "lyric+beat" {
                    js::number(0.7)
                } else {
                    Value::from(0)
                },
            ),
            ("lowDensity", Value::from(0)),
            ("beatStability", Value::from(0)),
            ("playFrom", start_r.clone()),
            ("landingAt", start_r),
            ("landingType", Value::String(sig_type.to_string())),
        ];
        pairs.extend(evidence_fields(&sig));
        Some(make_obj(pairs))
    } else {
        None
    };

    let prior_phrase = sig
        .phrase_idx
        .filter(|&i| i > 0)
        .and_then(|i| phrases.get(i - 1));
    let pre_hook_entry =
        if let (Some(se), Some(pp), Some(sp)) = (&sig_entry, prior_phrase, sig_phrase) {
            let pp_start = js::number(round_f64(to_number(field(pp, "start"), 0.0), 3.0));
            Some(make_obj(vec![
                ("type", Value::String("pre-hook".to_string())),
                ("role", Value::String("entry".to_string())),
                ("source", Value::String(sig.source.to_string())),
                ("time", pp_start.clone()),
                (
                    "confidence",
                    js::number(round_f64((sig.confidence - 0.08).max(0.35), 3.0)),
                ),
                (
                    "resolvesTo",
                    make_obj(vec![
                        ("type", field(se, "type").clone()),
                        ("time", field(se, "time").clone()),
                    ]),
                ),
                (
                    "energyBefore",
                    js::number(round_f64(to_number(field(pp, "energy"), 0.0), 3.0)),
                ),
                (
                    "energyAfter",
                    js::number(round_f64(to_number(field(sp, "energy"), 0.0), 3.0)),
                ),
                ("vocalDensity", Value::from(0)),
                ("lowDensity", Value::from(0)),
                ("beatStability", Value::from(0)),
                ("playFrom", pp_start),
                ("landingAt", field(se, "landingAt").clone()),
                ("landingType", field(se, "landingType").clone()),
            ]))
        } else {
            None
        };

    let mut sections = Vec::new();
    if let (Some(pp), Some(phe)) = (prior_phrase, &pre_hook_entry) {
        let mut m = IndexMap::new();
        if let Some(obj) = pp.as_object() {
            for (k, v) in obj {
                m.insert(k.clone(), v.clone());
            }
        }
        m.insert("type".to_string(), Value::String("pre-hook".to_string()));
        m.insert("confidence".to_string(), field(phe, "confidence").clone());
        m.insert("source".to_string(), Value::String(sig.source.to_string()));
        for (k, v) in evidence_fields(&sig) {
            m.insert(k.to_string(), v);
        }
        sections.push(serde_json::to_value(m).unwrap_or(Value::Null));
    }
    if let Some(sp) = sig_phrase {
        let mut m = IndexMap::new();
        if let Some(obj) = sp.as_object() {
            for (k, v) in obj {
                m.insert(k.clone(), v.clone());
            }
        }
        if let Some(end_val) = sig.end {
            m.insert("end".to_string(), js::number(end_val));
        }
        m.insert("type".to_string(), Value::String(sig_type.to_string()));
        m.insert("confidence".to_string(), js::number(sig.confidence));
        m.insert("source".to_string(), Value::String(sig.source.to_string()));
        for (k, v) in evidence_fields(&sig) {
            m.insert(k.to_string(), v);
        }
        sections.push(serde_json::to_value(m).unwrap_or(Value::Null));
    }

    let mut entry_candidates = vec![fallback_entry];
    if let Some(phe) = pre_hook_entry {
        entry_candidates.push(phe);
    }
    if let Some(se) = sig_entry {
        entry_candidates.push(se);
    }

    make_obj(vec![
        ("duration", js::number(round_f64(duration, 3.0))),
        ("structureSource", Value::String(sig.source.to_string())),
        ("structureConfidence", js::number(sig.confidence)),
        ("protectedUntil", js::number(protected_until)),
        ("sections", Value::Array(sections)),
        (
            "vocalWindows",
            Value::Array(build_vocal_windows(lrc_lines, duration)),
        ),
        (
            "exitCandidates",
            Value::Array(build_exit_candidates(profile, protected_until)),
        ),
        ("entryCandidates", Value::Array(entry_candidates)),
    ])
}
