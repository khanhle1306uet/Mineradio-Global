use crate::js;
use crate::port::helpers::{
    field, js_is_truthy, js_to_number, make_obj, round_digits, str_or_empty, to_number,
};
use indexmap::IndexSet;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static RE_NORM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}'\s]+").expect("valid norm regex"));
static RE_WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid ws regex"));

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "i", "i'm", "in", "is", "it", "me", "my", "of", "on", "the", "to",
    "we", "you",
];

fn round3(v: f64) -> f64 {
    round_digits(if v.is_finite() { v } else { 0.0 }, 3.0)
}

fn clamp01(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn text_of(candidate: &Value) -> String {
    str_or_empty(field(candidate, "text")).trim().to_string()
}

fn normalized_text(value: &str) -> String {
    let lower = value.to_lowercase();
    let replaced = RE_NORM.replace_all(&lower, " ");
    RE_WS.replace_all(&replaced, " ").trim().to_string()
}

fn content_tokens(value: &str) -> Vec<String> {
    normalized_text(value)
        .split_whitespace()
        .filter(|t| t.encode_utf16().count() > 2 && !STOPWORDS.contains(t))
        .map(str::to_string)
        .collect()
}

fn includes_any(value: &str, patterns: &[&str]) -> bool {
    let text = normalized_text(value);
    patterns.iter().any(|p| text.contains(p))
}

pub fn is_closed_outgoing_phrase_str(value: &str) -> bool {
    let text = normalized_text(value);
    if text.is_empty() {
        return false;
    }
    includes_any(
        &text,
        &[
            "what's going on",
            "whats going on",
            "what is going on",
            "boss bitch",
        ],
    )
}

pub fn is_closed_outgoing_phrase(value: &Value) -> Value {
    Value::Bool(is_closed_outgoing_phrase_str(&str_or_empty(value)))
}

fn score_exit_suitability(exit: &Value) -> f64 {
    if !js_is_truthy(exit) {
        return 0.0;
    }
    let text = text_of(exit);
    let t = str_or_empty(field(exit, "type"));
    let mut score: f64 = if t == "outro" { 0.74 } else { 0.64 };
    if t == "release" {
        score += 0.08;
    }
    if text.is_empty() {
        score += 0.04;
    }
    if to_number(field(exit, "energyAfter"), 0.0) < to_number(field(exit, "energyBefore"), 0.0) {
        score += 0.07;
    }
    if is_closed_outgoing_phrase_str(&text) {
        score = score.min(0.36);
    }
    round3(clamp01(score))
}

fn score_entry_promise(entry: &Value) -> f64 {
    if !js_is_truthy(entry) {
        return 0.0;
    }
    let conf = js_to_number(field(entry, "confidence"));
    let mut score = if conf != 0.0 && conf.is_finite() {
        conf
    } else {
        0.5
    };
    let t = str_or_empty(field(entry, "type"));
    if t == "pre-section" {
        score += 0.16;
    }
    if t == "chorus" || t == "hook" {
        score += 0.12;
    }
    let rt = str_or_empty(field(field(entry, "resolvesTo"), "type"));
    if rt == "chorus" || rt == "hook" {
        score += 0.12;
    }
    if !text_of(entry).is_empty() {
        score += 0.04;
    }
    round3(clamp01(score))
}

fn score_pair_compatibility(exit: &Value, entry: &Value) -> f64 {
    if !js_is_truthy(exit) || !js_is_truthy(entry) {
        return 0.35;
    }
    let exit_energy = to_number(field(exit, "energyAfter"), f64::NAN);
    let entry_energy = to_number(field(entry, "energyAfter"), f64::NAN);
    let exit_low = to_number(field(exit, "lowDensity"), exit_energy);
    let entry_low = to_number(field(entry, "lowDensity"), entry_energy);
    let low_diff = if exit_low.is_finite() && entry_low.is_finite() {
        (exit_low - entry_low).abs()
    } else {
        0.18
    };
    let energy_diff = if exit_energy.is_finite() && entry_energy.is_finite() {
        (exit_energy - entry_energy).abs()
    } else {
        low_diff
    };
    round3(clamp01(1.0 - (low_diff * 1.4) - (energy_diff * 0.8)))
}

fn score_lyric_handoff(exit: &Value, entry: &Value) -> f64 {
    let exit_text = text_of(exit);
    let entry_text = text_of(entry);
    if exit_text.is_empty() || entry_text.is_empty() {
        return 0.0;
    }
    let exit_content: IndexSet<String> = content_tokens(&exit_text).into_iter().collect();
    let entry_content: IndexSet<String> = content_tokens(&entry_text).into_iter().collect();
    let shared = exit_content
        .iter()
        .filter(|t| entry_content.contains(*t))
        .count();
    let mut score = if shared > 0 {
        (0.48 + (shared as f64) * 0.16).min(0.78)
    } else {
        0.0
    };
    let directional_exit = includes_any(
        &exit_text,
        &[
            "break through",
            "through",
            "help me",
            "rise",
            "above",
            "away",
            "out",
        ],
    );
    let pickup_entry = includes_any(
        &entry_text,
        &[
            "take me to",
            "take me",
            "to the",
            "into",
            "come with",
            "go to",
        ],
    );
    if directional_exit && pickup_entry {
        score = score.max(0.84);
    }
    round3(clamp01(score))
}

fn score_directionality(exit: &Value, entry: &Value) -> f64 {
    if !js_is_truthy(exit) || !js_is_truthy(entry) {
        return 0.5;
    }
    let delta =
        to_number(field(entry, "energyAfter"), 0.0) - to_number(field(exit, "energyAfter"), 0.0);
    if delta > 0.18 {
        0.46
    } else if delta > 0.04 {
        0.72
    } else if delta < -0.16 {
        0.42
    } else {
        0.68
    }
}

struct StyleProfile {
    patterns: &'static [&'static str],
    families: &'static [&'static str],
    moods: &'static [&'static str],
}

const STYLE_PROFILES: &[StyleProfile] = &[
    StyleProfile {
        patterns: &["avicii"],
        families: &["electronic", "dance"],
        moods: &["uplifting", "anthemic"],
    },
    StyleProfile {
        patterns: &["bingo players"],
        families: &["electronic", "dance"],
        moods: &["uplifting"],
    },
    StyleProfile {
        patterns: &["odesza"],
        families: &["electronic", "cinematic"],
        moods: &["uplifting", "warm"],
    },
    StyleProfile {
        patterns: &["apashe"],
        families: &["electronic", "cinematic"],
        moods: &["dark", "theatrical"],
    },
    StyleProfile {
        patterns: &["acdc", "highway to hell"],
        families: &["rock"],
        moods: &["raw", "anthemic"],
    },
    StyleProfile {
        patterns: &["nirvana"],
        families: &["rock"],
        moods: &["grunge", "dark"],
    },
    StyleProfile {
        patterns: &["marilyn manson", "sweet dreams"],
        families: &["rock"],
        moods: &["gothic", "dark"],
    },
    StyleProfile {
        patterns: &["glass animals", "heat waves"],
        families: &["alt-pop", "electronic"],
        moods: &["warm", "melodic"],
    },
    StyleProfile {
        patterns: &["flume", "never be like you"],
        families: &["electronic", "alt-pop"],
        moods: &["warm", "future"],
    },
    StyleProfile {
        patterns: &["lorde"],
        families: &["alt-pop"],
        moods: &["melancholic"],
    },
    StyleProfile {
        patterns: &["snakehips"],
        families: &["electronic", "pop"],
        moods: &["warm"],
    },
    StyleProfile {
        patterns: &["2hollis"],
        families: &["electronic", "hyperpop"],
        moods: &["bright"],
    },
    StyleProfile {
        patterns: &[
            "doja",
            "cardi",
            "lizzo",
            "lil wayne",
            "drake",
            "kanye",
            "connor price",
        ],
        families: &["rap"],
        moods: &["rhythmic"],
    },
];

fn profile_for_title(title: &str) -> Option<&'static StyleProfile> {
    let text = normalized_text(title);
    STYLE_PROFILES
        .iter()
        .find(|p| p.patterns.iter().any(|pat| text.contains(pat)))
}

fn has_tag(p: &StyleProfile, tag: &str) -> bool {
    p.families.contains(&tag) || p.moods.contains(&tag)
}

fn title_of_analysis(analysis: &Value) -> String {
    let track = field(analysis, "track");
    let mut parts = Vec::new();
    let artist = field(track, "artist");
    if js_is_truthy(artist) {
        parts.push(str_or_empty(artist));
    }
    let title = field(track, "title");
    if js_is_truthy(title) {
        parts.push(str_or_empty(title));
    }
    parts.join(" ")
}

pub fn infer_style_compatibility(from_analysis: &Value, to_analysis: &Value) -> Value {
    let Some(from) = profile_for_title(&title_of_analysis(from_analysis)) else {
        return Value::Null;
    };
    let Some(to) = profile_for_title(&title_of_analysis(to_analysis)) else {
        return Value::Null;
    };
    let family_overlap = from
        .families
        .iter()
        .filter(|f| to.families.contains(f))
        .count();
    let mood_overlap = from.moods.iter().filter(|m| to.moods.contains(m)).count();
    let mut score = 0.5_f64;
    score += if family_overlap > 0 {
        ((family_overlap as f64) * 0.16).min(0.3)
    } else {
        -0.04
    };
    if mood_overlap > 0 {
        score += ((mood_overlap as f64) * 0.12).min(0.18);
    }
    let uplifting_into_dark =
        has_tag(from, "uplifting") && (has_tag(to, "dark") || has_tag(to, "gothic"));
    let raw_rock_jump = has_tag(from, "electronic") && has_tag(to, "rock") && family_overlap == 0;
    let gothic_jump = has_tag(to, "gothic") && mood_overlap == 0;
    if uplifting_into_dark {
        score -= 0.18;
    }
    if raw_rock_jump {
        score -= 0.08;
    }
    if gothic_jump {
        score -= 0.06;
    }
    js::number(round3(clamp01(score)))
}

pub fn evaluate_transition_pair(opts: &Value) -> Value {
    let exit_v = field(opts, "exit");
    let exit = if js_is_truthy(exit_v) {
        exit_v
    } else {
        &Value::Null
    };
    let entry_v = field(opts, "entry");
    let entry = if js_is_truthy(entry_v) {
        entry_v
    } else {
        &Value::Null
    };
    let from_duration = to_number(field(opts, "fromDuration"), 0.0);

    let pair_compat = score_pair_compatibility(exit, entry);
    let exit_suit = score_exit_suitability(exit);
    let entry_prom = score_entry_promise(entry);
    let lyric_handoff = score_lyric_handoff(exit, entry);
    let directionality = score_directionality(exit, entry);

    let sc_raw = field(opts, "styleCompatibility");
    let style_compat = if sc_raw.is_null() || js::is_undefined(sc_raw) {
        None
    } else {
        Some(round3(clamp01(to_number(sc_raw, 0.0))))
    };

    let mut dims = vec![
        ("pairCompatibility", js::number(pair_compat)),
        ("exitSuitability", js::number(exit_suit)),
        ("entryPromise", js::number(entry_prom)),
        ("lyricHandoff", js::number(lyric_handoff)),
        ("directionality", js::number(directionality)),
    ];
    if let Some(sc) = style_compat {
        dims.push(("styleCompatibility", js::number(sc)));
    }

    let has_exit_text = !text_of(exit).is_empty();
    let has_entry_text = !text_of(entry).is_empty();
    let exit_type = str_or_empty(field(exit, "type"));
    let exit_is_outro = js_is_truthy(exit) && (exit_type == "outro" || exit_type == "release");
    let exit_late_enough = from_duration == 0.0
        || (js_is_truthy(exit) && to_number(field(exit, "time"), 0.0) / from_duration >= 0.89);

    let recipe = if lyric_handoff >= 0.75 {
        "lyric-handoff"
    } else if !has_exit_text
        && has_entry_text
        && exit_is_outro
        && exit_late_enough
        && entry_prom >= 0.75
    {
        "instrumental-outro-to-vocal-hook"
    } else if str_or_empty(field(entry, "type")) == "pre-section" {
        "outro-to-chorus"
    } else {
        "section-jump"
    };

    let mut reasons = Vec::new();
    let mut risks = Vec::new();
    if lyric_handoff >= 0.75 {
        reasons.push(Value::String("lyric handoff".to_string()));
    }
    if recipe == "instrumental-outro-to-vocal-hook" {
        reasons.push(Value::String(
            "instrumental outro to vocal hook".to_string(),
        ));
    }
    if pair_compat >= 0.8 {
        reasons.push(Value::String("stable energy handoff".to_string()));
    }
    if is_closed_outgoing_phrase_str(&text_of(exit)) {
        risks.push("closed outgoing phrase");
    }
    if directionality < 0.5 {
        risks.push("directionality mismatch");
    }
    if style_compat.is_some_and(|sc| sc < 0.62) {
        risks.push("style bridge mismatch");
    }

    let recipe_bonus = match recipe {
        "lyric-handoff" => 0.1,
        "instrumental-outro-to-vocal-hook" => 0.18,
        _ => 0.0,
    };
    let score = round3(clamp01(
        exit_suit * 0.25
            + entry_prom * 0.25
            + pair_compat * 0.2
            + lyric_handoff * 0.2
            + directionality * 0.1
            + recipe_bonus,
    ));

    let tier = if risks.contains(&"closed outgoing phrase") || score < 0.55 {
        "reject"
    } else if score < 0.7 {
        "weak"
    } else if risks.contains(&"style bridge mismatch") {
        "usable_but_not_magic"
    } else if (recipe == "lyric-handoff" || recipe == "instrumental-outro-to-vocal-hook")
        && pair_compat >= 0.8
        && entry_prom >= 0.75
        && directionality >= 0.6
    {
        "magic"
    } else if score < 0.84 {
        "usable_but_not_magic"
    } else {
        "usable"
    };

    make_obj(vec![
        ("recipe", Value::String(recipe.to_string())),
        ("score", js::number(score)),
        ("tier", Value::String(tier.to_string())),
        ("dimensions", make_obj(dims)),
        ("reasons", Value::Array(reasons)),
        (
            "risks",
            Value::Array(
                risks
                    .into_iter()
                    .map(|s| Value::String(s.to_string()))
                    .collect(),
            ),
        ),
    ])
}
