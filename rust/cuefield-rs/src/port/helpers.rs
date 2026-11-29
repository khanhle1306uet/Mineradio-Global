use crate::{js, port::utf16};
use indexmap::IndexMap;
use serde_json::Value;
use std::sync::LazyLock;

static UNDEFINED: LazyLock<Value> = LazyLock::new(js::undefined);

/// Converts a JSON value to `f64` using JS `Number(value)` coercion semantics.
pub fn js_to_number(v: &Value) -> f64 {
    if let Some(n) = js::as_number(v) {
        return n;
    }
    match v {
        Value::Null => 0.0,
        Value::Bool(true) => 1.0,
        Value::Bool(false) => 0.0,
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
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
        Value::Object(_) => f64::NAN,
    }
}

/// Converts a JSON value to a finite `f64` or returns `fallback`.
pub fn to_number(v: &Value, fallback: f64) -> f64 {
    let n = js_to_number(v);
    if n.is_finite() { n } else { fallback }
}

/// Converts a JSON value to `Option<f64>`, rejecting `null`, `undefined`, and `""`.
pub fn finite_or_null(v: &Value) -> Option<f64> {
    if v.is_null() || js::is_undefined(v) {
        return None;
    }
    if let Some(s) = v.as_str()
        && s.is_empty()
    {
        return None;
    }
    let n = js_to_number(v);
    if n.is_finite() { Some(n) } else { None }
}

/// Returns JS truthiness of a JSON value.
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

/// Converts a JSON value to a JS-equivalent string (`String(value)`).
pub fn js_string(v: &Value) -> String {
    if js::is_undefined(v) {
        return "undefined".to_string();
    }
    if let Some(n) = js::as_number(v) {
        return js::number_to_string(n);
    }
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Number(n) => js::number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .map(|item| {
                if item.is_null() || js::is_undefined(item) {
                    String::new()
                } else {
                    js_string(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => {
            if let Some(units) = js::string_units(v) {
                String::from_utf16_lossy(&units)
            } else {
                "[object Object]".to_string()
            }
        }
    }
}

/// Converts a nullable/optional value to string like `String(v == null ? "" : v)`.
pub fn str_or_empty(v: &Value) -> String {
    if v.is_null() || js::is_undefined(v) {
        String::new()
    } else {
        js_string(v)
    }
}

/// Slices a string by UTF-16 code units matching JS `.slice(0, max_len)`.
pub fn utf16_prefix(s: &str, max_len: usize) -> String {
    let units = utf16::units(s);
    if units.len() <= max_len {
        s.to_string()
    } else {
        utf16::slice(&units, 0, max_len)
    }
}

/// Rounds `value` to `digits` decimal places using JS `Math.round`.
pub fn round_digits(value: f64, digits: f64) -> f64 {
    let factor = 10.0_f64.powf(digits);
    js::math_round(value * factor) / factor
}

/// Rounds `value + f64::EPSILON` to `digits` decimal places using JS `Math.round`.
pub fn round_eps(value: f64, digits: i32) -> f64 {
    let factor = 10.0_f64.powi(digits);
    let r = js::math_round((value + f64::EPSILON) * factor) / factor;
    if r == 0.0 { 0.0 } else { r }
}

/// Clamps `v` into `[min, max]`, converting NaN to `min` (if `0.0` clamped) like `Math.max(min, Math.min(max, v))`.
pub fn clamp(v: f64, min: f64, max: f64) -> f64 {
    if v.is_nan() {
        f64::NAN
    } else {
        v.max(min).min(max)
    }
}

/// Returns `true` if `v` is a plain JSON object (not null, not undefined, not array, not `$num`/`$utf16`).
pub fn is_plain_object(v: &Value) -> bool {
    v.is_object()
        && !js::is_undefined(v)
        && js::as_number(v).is_none()
        && js::string_units(v).is_none()
}

/// Gets a field from an object or returns JS `undefined`.
pub fn field<'a>(v: &'a Value, key: &str) -> &'a Value {
    if is_plain_object(v) {
        v.get(key).unwrap_or(&UNDEFINED)
    } else {
        &UNDEFINED
    }
}

/// Returns whether a field is present and not `null`/`undefined`.
pub fn is_present(v: &Value) -> bool {
    !v.is_null() && !js::is_undefined(v)
}

/// Returns average of finite numbers, or `0.0`.
pub fn average(values: &[f64]) -> f64 {
    let mut sum = 0.0_f64;
    let mut count = 0_usize;
    for &v in values {
        if v.is_finite() {
            sum += v;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / (count as f64)
    }
}

/// Returns median of finite numbers (even length averages middle two), or `None` if empty.
pub fn median_even(values: &[f64]) -> Option<f64> {
    let mut valid: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if valid.is_empty() {
        return None;
    }
    valid.sort_by(f64::total_cmp);
    let mid = valid.len() / 2;
    if valid.len() % 2 == 1 {
        Some(valid[mid])
    } else {
        Some((valid[mid - 1] + valid[mid]) * 0.5)
    }
}

/// Builds a `serde_json::Value` from an `IndexMap<String, Value>`.
pub fn obj(map: IndexMap<String, Value>) -> Value {
    serde_json::to_value(map).unwrap_or(Value::Null)
}

/// Convenience helper for inserting into an `IndexMap<String, Value>`.
pub fn make_obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut m = IndexMap::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    obj(m)
}

/// Formats UTC epoch milliseconds as ISO-8601 `YYYY-MM-DDTHH:MM:SS.mmmZ`.
pub fn format_iso_utc(ms_f64: f64) -> String {
    let ms = ms_f64.floor() as i64;
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let hour = tod / 3600;
    let min = (tod % 3600) / 60;
    let sec = tod % 60;

    // Howard Hinnant's civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}
