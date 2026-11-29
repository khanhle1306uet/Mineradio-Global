use crate::js;
use crate::port::helpers::{field, js_is_truthy, js_to_number, make_obj, str_or_empty};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static RE_MULTI_WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid ws regex"));
static RE_NON_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("valid unicode word regex"));
static RE_LRC_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]\s*(.*)$").expect("valid lrc regex")
});

fn clean_text(text: &str) -> String {
    RE_MULTI_WS.replace_all(text, " ").trim().to_string()
}

pub fn normalize_text_str(text: &str) -> String {
    let lower = clean_text(text).to_lowercase();
    let replaced = RE_NON_WORD.replace_all(&lower, " ");
    RE_MULTI_WS.replace_all(&replaced, " ").trim().to_string()
}

pub fn normalize_text(text: &Value) -> Value {
    if !js_is_truthy(text) {
        return Value::String(String::new());
    }
    Value::String(normalize_text_str(&str_or_empty(text)))
}

#[derive(Clone, Debug)]
pub struct LrcLine {
    pub time: f64,
    pub text: String,
    pub normalized: String,
}

impl LrcLine {
    pub fn from_value(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let time = obj.get("time").map(js_to_number).unwrap_or(f64::NAN);
        let text = obj.get("text").map(str_or_empty).unwrap_or_default();
        let normalized = obj
            .get("normalized")
            .map(str_or_empty)
            .unwrap_or_else(|| normalize_text_str(&text));
        Some(Self {
            time,
            text,
            normalized,
        })
    }

    pub fn to_value(&self) -> Value {
        make_obj(vec![
            ("time", js::number(self.time)),
            ("text", Value::String(self.text.clone())),
            ("normalized", Value::String(self.normalized.clone())),
        ])
    }
}

pub fn parse_lrc_str(text: &str) -> Vec<LrcLine> {
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        // Strip trailing \r so regex `$` matches end of line like JS regex without /m when split on \n
        let raw_trimmed_cr = raw.strip_suffix('\r').unwrap_or(raw);
        let Some(caps) = RE_LRC_LINE.captures(raw_trimmed_cr) else {
            continue;
        };
        let lyric = clean_text(caps.get(4).map_or("", |m| m.as_str()));
        if lyric.is_empty() {
            continue;
        }
        let mm: f64 = caps
            .get(1)
            .map_or("0", |m| m.as_str())
            .parse()
            .unwrap_or(0.0);
        let ss: f64 = caps
            .get(2)
            .map_or("0", |m| m.as_str())
            .parse()
            .unwrap_or(0.0);
        let frac_str = caps.get(3).map_or("0", |m| m.as_str());
        let frac: f64 = format!("0.{frac_str}").parse().unwrap_or(0.0);
        lines.push(LrcLine {
            time: mm * 60.0 + ss + frac,
            normalized: normalize_text_str(&lyric),
            text: lyric,
        });
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    lines
}

pub fn parse_lrc(text: &Value) -> Value {
    let lines = parse_lrc_str(&str_or_empty(text));
    Value::Array(lines.iter().map(LrcLine::to_value).collect())
}

fn repeated_groups(lines: &[LrcLine]) -> Vec<Vec<&LrcLine>> {
    let mut groups: IndexMap<&str, Vec<&LrcLine>> = IndexMap::new();
    for line in lines {
        if line.normalized.chars().count() < 4 {
            // Wait: JS checks `line.normalized.length < 4` (UTF-16 units)
            if line.normalized.encode_utf16().count() < 4 {
                continue;
            }
        }
        groups
            .entry(line.normalized.as_str())
            .or_default()
            .push(line);
    }
    groups.into_values().filter(|g| g.len() >= 2).collect()
}

pub fn find_section_entries_vec(lines: &[LrcLine], prefer_after: f64) -> Vec<Value> {
    let groups = repeated_groups(lines);
    let mut repeated: Vec<(f64, f64, Value, usize)> = Vec::new();
    for group in &groups {
        let repeats = group.len();
        for line in group {
            if line.time >= prefer_after {
                let words = line.normalized.split(' ').count().min(4);
                let score = (repeats as f64) * 10.0
                    + if line.time >= prefer_after { 3.0 } else { 0.0 }
                    + (words as f64);
                let val = make_obj(vec![
                    ("kind", Value::String("section-entry".to_string())),
                    ("sectionType", Value::String("repeated-vocal".to_string())),
                    ("time", js::number(line.time)),
                    ("text", Value::String(line.text.clone())),
                    ("repeats", Value::from(repeats as u64)),
                    ("score", js::number(score)),
                ]);
                repeated.push((score, line.time, val, repeats));
            }
        }
    }

    let mut pre_sections: Vec<(f64, f64, Value)> = Vec::new();
    for (score, cand_time, cand_val, repeats) in &repeated {
        let anchor = lines
            .iter()
            .rfind(|line| line.time < *cand_time && line.time >= *cand_time - 16.0);
        if let Some(anc) = anchor {
            let resolves = make_obj(vec![
                ("time", js::number(*cand_time)),
                ("text", cand_val.get("text").cloned().unwrap_or(Value::Null)),
                ("sectionType", Value::String("repeated-vocal".to_string())),
            ]);
            let pre_score = score - 1.0;
            let val = make_obj(vec![
                ("kind", Value::String("section-entry".to_string())),
                ("sectionType", Value::String("pre-section".to_string())),
                ("time", js::number(anc.time)),
                ("text", Value::String(anc.text.clone())),
                ("repeats", Value::from(*repeats as u64)),
                ("score", js::number(pre_score)),
                ("resolvesTo", resolves),
            ]);
            pre_sections.push((pre_score, anc.time, val));
        }
    }

    let mut candidates: Vec<(f64, f64, Value)> = repeated
        .into_iter()
        .map(|(s, t, v, _)| (s, t, v))
        .chain(pre_sections)
        .collect();

    if !candidates.is_empty() {
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.total_cmp(&b.1)));
        return candidates.into_iter().map(|(_, _, v)| v).collect();
    }

    let fallback = lines
        .iter()
        .find(|line| line.time >= prefer_after)
        .or_else(|| lines.first());
    match fallback {
        Some(fb) => vec![make_obj(vec![
            ("kind", Value::String("section-candidate".to_string())),
            ("sectionType", Value::String("timed-entry".to_string())),
            ("time", js::number(fb.time)),
            ("text", Value::String(fb.text.clone())),
            ("repeats", Value::from(1)),
            ("score", Value::from(0)),
        ])],
        None => Vec::new(),
    }
}

fn parse_lines_arg(lines: &Value) -> Result<Vec<LrcLine>, String> {
    let Some(arr) = lines.as_array() else {
        return Err("TypeError: lines.filter is not a function".to_string());
    };
    Ok(arr.iter().filter_map(LrcLine::from_value).collect())
}

pub fn find_section_entries(lines: &Value, opts: &Value) -> Result<Value, String> {
    if opts.is_null() {
        return Err(
            "TypeError: Cannot read properties of null (reading 'preferAfter')".to_string(),
        );
    }
    if lines.is_null() || js::is_undefined(lines) {
        return Err("TypeError: Cannot read properties of null (reading 'forEach')".to_string());
    }
    let Some(raw_arr) = lines.as_array() else {
        return Err("TypeError: lines.forEach is not a function".to_string());
    };
    let pref_val = field(opts, "preferAfter");
    let prefer_after =
        if crate::js::is_undefined(pref_val) || !crate::port::helpers::is_plain_object(opts) {
            30.0
        } else {
            let n = js_to_number(pref_val);
            if n.is_finite() { n } else { 30.0 }
        };
    let parsed: Vec<LrcLine> = raw_arr.iter().filter_map(LrcLine::from_value).collect();
    let res = find_section_entries_vec(&parsed, prefer_after);
    if !res.is_empty() {
        return Ok(Value::Array(res));
    }
    // Check raw fallback matching JS `lines.find((line) => line.time >= preferAfter) || lines[0]`
    for item in raw_arr {
        if item.is_null() || js::is_undefined(item) {
            return Err("TypeError: Cannot read properties of null (reading 'time')".to_string());
        }
    }
    let fb = raw_arr
        .iter()
        .find(|item| {
            let t = js_to_number(field(item, "time"));
            t.is_finite() && t >= prefer_after
        })
        .or_else(|| raw_arr.first());
    match fb {
        Some(item) if js_is_truthy(item) => Ok(Value::Array(vec![make_obj(vec![
            ("kind", Value::String("section-candidate".to_string())),
            ("sectionType", Value::String("timed-entry".to_string())),
            ("time", field(item, "time").clone()),
            ("text", field(item, "text").clone()),
            ("repeats", Value::from(1)),
            ("score", Value::from(0)),
        ])])),
        _ => Ok(Value::Array(Vec::new())),
    }
}

pub fn find_section_entry(lines: &Value, opts: &Value) -> Result<Value, String> {
    let entries = find_section_entries(lines, opts)?;
    Ok(entries
        .as_array()
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null))
}

pub fn find_hook_entry(lines: &Value, opts: &Value) -> Result<Value, String> {
    let entry = find_section_entry(lines, opts)?;
    if entry.is_null() {
        return Ok(Value::Null);
    }
    let mut map = IndexMap::new();
    if let Some(obj) = entry.as_object() {
        for (k, v) in obj {
            map.insert(k.clone(), v.clone());
        }
    }
    let kind = if entry.get("kind").and_then(|v| v.as_str()) == Some("section-entry") {
        "hook"
    } else {
        "hook-candidate"
    };
    map.insert("kind".to_string(), Value::String(kind.to_string()));
    Ok(serde_json::to_value(map).unwrap_or(Value::Null))
}

pub fn find_outgoing_phrase(lines: &Value, opts: &Value) -> Result<Value, String> {
    let parsed = parse_lines_arg(lines)?;
    let before_val = field(opts, "before");
    let before = if opts.get("before").is_none() || js::is_undefined(before_val) {
        f64::INFINITY
    } else {
        let n = js_to_number(before_val);
        if n.is_finite() { n } else { f64::INFINITY }
    };
    let lookback_val = field(opts, "maxLookback");
    let max_lookback = if opts.get("maxLookback").is_none() || js::is_undefined(lookback_val) {
        24.0
    } else {
        let n = js_to_number(lookback_val);
        if n.is_finite() { n } else { 24.0 }
    };

    let chosen = parsed
        .iter()
        .rfind(|line| line.time <= before && line.time >= before - max_lookback)
        .or_else(|| parsed.iter().rfind(|line| line.time <= before));

    match chosen {
        Some(c) => Ok(make_obj(vec![
            ("kind", Value::String("outgoing-phrase".to_string())),
            ("time", js::number(c.time)),
            ("text", Value::String(c.text.clone())),
        ])),
        None => Ok(Value::Null),
    }
}
