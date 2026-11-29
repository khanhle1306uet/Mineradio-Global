use crate::js;
use crate::port::helpers::{field, js_to_number, make_obj, round_digits, str_or_empty, to_number};
use indexmap::IndexSet;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static RE_CLEAN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[^a-z0-9_\u00c0-\u024f\u1e00-\u1eff\u3400-\u9fff\u3040-\u30ff\uac00-\ud7af]+")
        .expect("valid clean regex")
});
static RE_WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid ws regex"));
static RE_LATIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[a-z0-9\u00c0-\u024f\u1e00-\u1eff]+").expect("valid latin regex")
});
static RE_CJK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\u3400-\u9fff\u3040-\u30ff\uac00-\ud7af]").expect("valid cjk regex")
});

fn clamp01(v: f64) -> f64 {
    let n = if v.is_nan() || v == 0.0 { 0.0 } else { v };
    n.clamp(0.0, 1.0)
}

fn round_link(v: f64) -> f64 {
    round_digits(clamp01(v), 3.0)
}

fn normalize_link(text: &str) -> String {
    let lower = text.to_lowercase();
    let replaced = RE_CLEAN.replace_all(&lower, " ");
    RE_WS.replace_all(&replaced, " ").trim().to_string()
}

fn units(text: &str) -> Vec<String> {
    let norm = normalize_link(text);
    let mut set: IndexSet<String> = IndexSet::new();
    for m in RE_LATIN.find_iter(&norm) {
        set.insert(m.as_str().to_string());
    }
    for m in RE_CJK.find_iter(&norm) {
        set.insert(m.as_str().to_string());
    }
    set.into_iter().collect()
}

fn line_text(line: &Value) -> String {
    let norm = field(line, "normalized");
    if !norm.is_null() && !js::is_undefined(norm) && crate::port::helpers::js_is_truthy(norm) {
        str_or_empty(norm)
    } else {
        str_or_empty(field(line, "text"))
    }
}

fn last_line_before(lines: &Value, before: f64) -> Option<Value> {
    let arr = lines.as_array()?;
    let mut filtered: Vec<&Value> = arr
        .iter()
        .filter(|line| {
            let t = js_to_number(field(line, "time"));
            t <= before && !normalize_link(&line_text(line)).is_empty()
        })
        .collect();
    filtered
        .sort_by(|a, b| js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time"))));
    filtered.last().map(|&v| v.clone())
}

fn lines_at_climax(lines: &Value, time: f64) -> Vec<Value> {
    let Some(arr) = lines.as_array() else {
        return Vec::new();
    };
    let mut sorted: Vec<&Value> = arr
        .iter()
        .filter(|line| !normalize_link(&line_text(line)).is_empty())
        .collect();
    sorted
        .sort_by(|a, b| js_to_number(field(a, "time")).total_cmp(&js_to_number(field(b, "time"))));
    let near: Vec<Value> = sorted
        .iter()
        .copied()
        .filter(|line| {
            let t = js_to_number(field(line, "time"));
            t >= time - 0.75 && t <= time + 12.0
        })
        .take(2)
        .cloned()
        .collect();
    if !near.is_empty() {
        return near;
    }
    sorted
        .into_iter()
        .filter(|line| js_to_number(field(line, "time")) >= time)
        .take(2)
        .cloned()
        .collect()
}

fn contains_pronoun(text: &str, values: &[&str]) -> bool {
    let normalized = format!(" {} ", normalize_link(text));
    values.iter().any(|&v| {
        if v.chars().count() == 1 {
            normalized.contains(v)
        } else {
            normalized.contains(&format!(" {v} "))
        }
    })
}

fn is_call_response(from_text: &str, to_text: &str) -> bool {
    let first_pron = ["tôi", "mình", "ta", "i", "me", "we", "us"];
    let second_pron = ["bạn", "người", "you"];
    let from_first = contains_pronoun(from_text, &first_pron);
    let from_second = contains_pronoun(from_text, &second_pron);
    let to_first = contains_pronoun(to_text, &first_pron);
    let to_second = contains_pronoun(to_text, &second_pron);
    (from_first && to_second) || (from_second && to_first)
}

fn final_unit(value: &str) -> String {
    let normalized = normalize_link(value);
    normalized
        .split(' ')
        .rfind(|s| !s.is_empty())
        .map_or(normalized.clone(), str::to_string)
}

fn suffix_linked(from_text: &str, to_text: &str) -> bool {
    let from: Vec<char> = final_unit(from_text).chars().collect();
    let to: Vec<char> = final_unit(to_text).chars().collect();
    if from.is_empty() || to.is_empty() || from == to {
        return false;
    }
    let max = 4.min(from.len()).min(to.len());
    for length in (2..=max).rev() {
        if from[from.len() - length..] == to[to.len() - length..] {
            return true;
        }
    }
    false
}

pub fn score_lyric_link(opts: &Value) -> Value {
    let exit_val = field(opts, "exitTime");
    let exit_time = if opts.get("exitTime").is_none() || js::is_undefined(exit_val) {
        f64::INFINITY
    } else {
        let n = js_to_number(exit_val);
        if n.is_finite() { n } else { f64::INFINITY }
    };
    let climax_time = to_number(field(opts, "climaxTime"), 0.0);
    let outgoing = last_line_before(field(opts, "fromLines"), exit_time);
    let incoming_lines = lines_at_climax(field(opts, "toLines"), climax_time);
    let (Some(out_line), false) = (outgoing, incoming_lines.is_empty()) else {
        return make_obj(vec![
            ("score", Value::from(0)),
            (
                "reasons",
                Value::Array(vec![Value::String("missing-lines".to_string())]),
            ),
        ]);
    };

    let from_text = line_text(&out_line);
    let to_text = incoming_lines
        .iter()
        .map(line_text)
        .collect::<Vec<_>>()
        .join(" ");
    let from_units = units(&from_text);
    let to_units = units(&to_text);
    let to_set: IndexSet<&str> = to_units.iter().map(String::as_str).collect();
    let overlap = from_units
        .iter()
        .filter(|u| to_set.contains(u.as_str()))
        .count();
    let denom = from_units.len().min(to_units.len()).max(1);
    let overlap_ratio = (overlap as f64) / (denom as f64);

    let mut reasons: Vec<String> = Vec::new();
    let mut score = overlap_ratio * 0.65;
    if overlap_ratio >= 0.2 {
        reasons.push("token-overlap".to_string());
    }
    if is_call_response(&from_text, &to_text) {
        score += 0.18;
        reasons.push("call-response".to_string());
    }
    if suffix_linked(&from_text, &to_text) {
        score += 0.17;
        reasons.push("suffix-link".to_string());
    }
    if js_to_number(field(opts, "vocalOverlapSec")) > 1.5 {
        score -= 0.25;
        reasons.push("vocal-collision".to_string());
    }
    if reasons.is_empty() {
        reasons.push("no-link".to_string());
    }

    make_obj(vec![
        ("score", js::number(round_link(score))),
        (
            "reasons",
            Value::Array(reasons.into_iter().map(Value::String).collect()),
        ),
    ])
}
