//! The Rust port of `dj-analyzer.js`.

#![forbid(unsafe_code)]

pub mod decode;
pub mod dsp;
pub mod pinned;
pub mod ssrf;

use crate::js;
use dsp::{
    build_beat_map_from_low_energy_js, build_beat_map_from_low_energy_slices, clamp_range, clamp01,
    f64_to_json, js_to_number, median, percentile,
};
use indexmap::IndexMap;
use reqwest::Method;
use serde_json::Value;
use ssrf::{
    FETCH_CONNECT_TIMEOUT_MS, build_http_client, fetch_safe_redirect_url,
    is_safe_public_host_and_url, is_safe_public_host_and_url_value,
};

const FULL_STREAM_QUALITY_LIMIT_SEC: f64 = 7200.0;

#[derive(Clone, Debug, Default)]
pub struct AnalyzeOpts {
    pub duration_sec: f64,
    pub intro_sec: f64,
    pub user_agent: Option<String>,
    pub prefer_quality_full_stream: bool,
}

impl AnalyzeOpts {
    fn from_value(opts: &Value) -> Self {
        let Some(obj) = opts.as_object() else {
            return Self::default();
        };
        let duration_sec = obj.get("durationSec").map(js_to_number).unwrap_or(0.0);
        let duration_sec = if duration_sec.is_finite() {
            duration_sec.max(0.0)
        } else {
            0.0
        };
        let intro_sec = obj.get("introSec").map(js_to_number).unwrap_or(0.0);
        let intro_sec = if intro_sec.is_finite() {
            intro_sec
        } else {
            0.0
        };
        let user_agent = obj
            .get("userAgent")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let prefer_quality_full_stream = obj
            .get("preferQualityFullStream")
            .is_some_and(dsp::js_is_truthy);
        Self {
            duration_sec,
            intro_sec,
            user_agent,
            prefer_quality_full_stream,
        }
    }
}

fn merge_json_object(target: &mut Value, entries: Vec<(&str, Value)>) {
    if let Some(obj) = target.as_object_mut() {
        for (k, v) in entries {
            obj.insert(k.to_string(), v);
        }
    }
}

fn assign_object_fields(base: Value, extra: Vec<(&str, Value)>) -> Value {
    let mut map = IndexMap::new();
    if let Some(obj) = base.as_object() {
        for (k, v) in obj {
            map.insert(k.clone(), v.clone());
        }
    }
    for (k, v) in extra {
        map.insert(k.to_string(), v);
    }
    serde_json::to_value(map).unwrap_or(Value::Null)
}

async fn analyze_podcast_dj_stream_full_inner(
    audio_url: &str,
    opts: &AnalyzeOpts,
) -> Result<Value, String> {
    let client = build_http_client(FETCH_CONNECT_TIMEOUT_MS)?;
    let decoded = decode::decode_podcast_dj_energy_range(
        &client,
        audio_url,
        decode::DecodeRangeOpts {
            duration_sec: opts.duration_sec,
            user_agent: opts.user_agent.as_deref(),
            range: None,
            limit_sec: 0.0,
            allow_206: false,
            hop_threshold_sec: 9000.0,
        },
    )
    .await?;

    let effective_duration = decoded.duration;
    let duration = if effective_duration != 0.0 {
        effective_duration
    } else {
        opts.duration_sec
    };
    let mut map = build_beat_map_from_low_energy_slices(
        &decoded.low_energy,
        &decoded.hit_energy,
        decoded.hop_sec,
        duration,
        pinned::now_ms(),
    );

    let mut decode_meta = IndexMap::new();
    decode_meta.insert("chunks".to_string(), Value::from(decoded.chunks as u64));
    decode_meta.insert(
        "decodedSamples".to_string(),
        Value::from(decoded.decoded_samples as u64),
    );
    decode_meta.insert(
        "sampleRate".to_string(),
        Value::from(u64::from(decoded.sample_rate)),
    );
    decode_meta.insert(
        "effectiveSampleRate".to_string(),
        f64_to_json(decoded.effective_sample_rate),
    );
    decode_meta.insert(
        "frames".to_string(),
        Value::from(decoded.low_energy.len() as u64),
    );
    decode_meta.insert(
        "requestedDurationSec".to_string(),
        f64_to_json(opts.duration_sec),
    );
    decode_meta.insert(
        "effectiveDurationSec".to_string(),
        f64_to_json(effective_duration),
    );
    decode_meta.insert(
        "fullStreamQuality".to_string(),
        Value::Bool(opts.prefer_quality_full_stream),
    );

    merge_json_object(
        &mut map,
        vec![(
            "decode",
            serde_json::to_value(decode_meta).unwrap_or(Value::Null),
        )],
    );
    Ok(map)
}

/// Pure-Rust library entrypoint for analyzing an intro window of a podcast stream.
pub async fn analyze_podcast_dj_intro_pure(
    audio_url: &str,
    opts: AnalyzeOpts,
) -> Result<Value, String> {
    if !is_safe_public_host_and_url(audio_url).await {
        return Err("BLOCKED_UNSAFE_AUDIO_URL".to_string());
    }
    let requested_duration = opts.duration_sec.max(0.0);
    let intro_sec = clamp_range(
        if opts.intro_sec != 0.0 {
            opts.intro_sec
        } else {
            180.0
        },
        90.0,
        240.0,
    );
    let client = build_http_client(FETCH_CONNECT_TIMEOUT_MS)?;
    let decoded = decode::decode_podcast_dj_energy_range(
        &client,
        audio_url,
        decode::DecodeRangeOpts {
            duration_sec: intro_sec,
            user_agent: opts.user_agent.as_deref(),
            range: None,
            limit_sec: intro_sec + 8.0,
            allow_206: true,
            hop_threshold_sec: 4200.0,
        },
    )
    .await?;

    let hop_sec = if decoded.hop_sec != 0.0 {
        decoded.hop_sec
    } else {
        0.010
    };
    let frame_limit = (((intro_sec + 2.0) / hop_sec.max(0.001)).ceil() as usize)
        .min(decoded.low_energy.len())
        .max(1)
        .min(decoded.low_energy.len());
    let low = &decoded.low_energy[..frame_limit];
    let hit = &decoded.hit_energy[..frame_limit.min(decoded.hit_energy.len())];
    let map_duration = intro_sec.min((low.len() as f64) * decoded.hop_sec);

    let mut map = build_beat_map_from_low_energy_slices(
        low,
        hit,
        decoded.hop_sec,
        map_duration,
        pinned::now_ms(),
    );

    let mut decode_meta = IndexMap::new();
    decode_meta.insert("chunks".to_string(), Value::from(decoded.chunks as u64));
    decode_meta.insert(
        "decodedSamples".to_string(),
        Value::from(decoded.decoded_samples as u64),
    );
    decode_meta.insert(
        "sampleRate".to_string(),
        Value::from(u64::from(decoded.sample_rate)),
    );
    decode_meta.insert(
        "effectiveSampleRate".to_string(),
        f64_to_json(decoded.effective_sample_rate),
    );
    decode_meta.insert(
        "frames".to_string(),
        Value::from(decoded.low_energy.len() as u64),
    );
    decode_meta.insert("intro".to_string(), Value::Bool(true));
    decode_meta.insert(
        "requestedDurationSec".to_string(),
        f64_to_json(requested_duration),
    );
    decode_meta.insert(
        "effectiveDurationSec".to_string(),
        f64_to_json(decoded.duration),
    );
    decode_meta.insert("partialUntilSec".to_string(), f64_to_json(map_duration));

    let debug_base = map.get("debug").cloned().unwrap_or(Value::Null);
    let debug_merged = assign_object_fields(
        debug_base,
        vec![
            ("intro", Value::Bool(true)),
            ("partialUntilSec", f64_to_json(map_duration)),
        ],
    );

    merge_json_object(
        &mut map,
        vec![
            ("partial", Value::Bool(true)),
            ("partialUntilSec", f64_to_json(map_duration)),
            ("fullDuration", f64_to_json(requested_duration)),
            (
                "tempoSource",
                Value::String("podcast-dj-server-intro-offline".to_string()),
            ),
            (
                "decode",
                serde_json::to_value(decode_meta).unwrap_or(Value::Null),
            ),
            ("debug", debug_merged),
        ],
    );
    Ok(map)
}

#[derive(Clone, Debug)]
struct RangeProfile {
    time: f64,
    avg: f64,
    hi: f64,
    activity: f64,
    step: f64,
    anchor: f64,
}

fn phase_from_map(map: &Value, base_step: f64) -> (f64, f64) {
    let map_step = map.get("gridStep").map(js_to_number).unwrap_or(0.0);
    let step_raw = if base_step != 0.0 {
        base_step
    } else if map_step != 0.0 {
        map_step
    } else {
        0.50
    };
    let step = clamp_range(step_raw, 0.32, 0.86);

    let cam = map.get("cameraBeats").and_then(|v| v.as_array());
    let all = map.get("beats").and_then(|v| v.as_array());
    let source = match cam {
        Some(c) if !c.is_empty() => c.as_slice(),
        _ => all.map_or(&[][..], Vec::as_slice),
    };
    let beats: Vec<(f64, f64)> = source
        .iter()
        .filter_map(|b| {
            let t = b.get("time").map(js_to_number)?;
            if !t.is_finite() || t <= 0.35 {
                return None;
            }
            let impact = match b.get("impact") {
                Some(v) if !v.is_null() && !js::is_undefined(v) => js_to_number(v),
                _ => b.get("strength").map(js_to_number).unwrap_or(0.3),
            };
            let impact = if impact.is_finite() { impact } else { 0.3 };
            Some((t, impact))
        })
        .collect();

    if beats.is_empty() {
        return (0.0, step);
    }

    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut total = 0.0_f64;
    for &(time, impact) in &beats {
        let w = 0.20 + impact.max(0.0).powf(1.45);
        let phase = ((time % step) + step) % step;
        let angle = phase / step * std::f64::consts::PI * 2.0;
        sx += angle.cos() * w;
        sy += angle.sin() * w;
        total += w;
    }
    if total <= 0.0 {
        return (((beats[0].0 % step) + step) % step, step);
    }
    let mut angle = (sy / total).atan2(sx / total);
    if angle < 0.0 {
        angle += std::f64::consts::PI * 2.0;
    }
    (angle / (std::f64::consts::PI * 2.0) * step, step)
}

/// Pure-Rust library entrypoint for sampled range analysis of long podcasts.
pub async fn analyze_podcast_dj_range_samples_pure(
    audio_url: &str,
    opts: AnalyzeOpts,
) -> Result<Value, String> {
    let duration = opts.duration_sec.max(0.0);
    if duration == 0.0 {
        return Err("Long podcast analysis needs duration".to_string());
    }
    let client = build_http_client(FETCH_CONNECT_TIMEOUT_MS)?;
    let content_length: u64 = match fetch_safe_redirect_url(
        &client,
        audio_url,
        opts.user_agent.as_deref(),
        None,
        FETCH_CONNECT_TIMEOUT_MS,
        5,
        Method::HEAD,
    )
    .await
    {
        Ok((head, _)) => head
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0),
        Err(err) if err == "BLOCKED_UNSAFE_REDIRECT_URL" || err == "BLOCKED_UNSAFE_AUDIO_URL" => {
            return Err(err);
        }
        Err(_) => 0,
    };

    if content_length == 0 {
        return analyze_podcast_dj_stream_full_inner(audio_url, &opts).await;
    }

    let sample_count = if duration > 14400.0 {
        12_usize
    } else if duration > 9000.0 {
        10_usize
    } else {
        8_usize
    };
    let sample_window = if duration > 14400.0 {
        82.0
    } else if duration > 9000.0 {
        88.0
    } else {
        96.0
    };
    let mut sample_starts = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let pos = if sample_count == 1 {
            0.0
        } else {
            (i as f64) / ((sample_count - 1) as f64)
        };
        let shaped = if i == 0 {
            0.0
        } else if i == sample_count - 1 {
            0.88
        } else {
            0.08 + pos * 0.80
        };
        sample_starts.push(duration * shaped);
    }

    let mut sample_maps: Vec<(f64, Value)> = Vec::new();
    let mut total_chunks = 0_usize;
    let mut total_decoded = 0_usize;
    let content_len_f = content_length as f64;

    for (i, &start_t) in sample_starts.iter().enumerate() {
        let target_time = start_t.min(duration - sample_window).max(0.0);
        let byte_per_sec = content_len_f / duration.max(1.0);
        let preroll_bytes = if i == 0 {
            0_u64
        } else {
            (byte_per_sec * 4.0).floor().min((384 * 1024) as f64) as u64
        };
        let start_byte =
            ((target_time * byte_per_sec).floor() as u64).saturating_sub(preroll_bytes);
        let window_bytes =
            ((sample_window * byte_per_sec).floor() as u64 + preroll_bytes + 128 * 1024)
                .max(768 * 1024);
        let end_byte = (content_length - 1).min(start_byte.saturating_add(window_bytes));
        let approx_offset = (start_byte as f64) / content_len_f * duration;
        let range_hdr = format!("bytes={start_byte}-{end_byte}");

        let decoded = decode::decode_podcast_dj_energy_range(
            &client,
            audio_url,
            decode::DecodeRangeOpts {
                duration_sec: sample_window,
                user_agent: opts.user_agent.as_deref(),
                range: Some(&range_hdr),
                limit_sec: 0.0,
                allow_206: true,
                hop_threshold_sec: 4200.0,
            },
        )
        .await?;
        total_chunks += decoded.chunks;
        total_decoded += decoded.decoded_samples;

        let dur_arg = if decoded.duration != 0.0 {
            decoded.duration
        } else {
            sample_window
        };
        let map = build_beat_map_from_low_energy_slices(
            &decoded.low_energy,
            &decoded.hit_energy,
            decoded.hop_sec,
            dur_arg,
            pinned::now_ms(),
        );
        let visual_count = map
            .get("visualBeatCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let grid_step = map.get("gridStep").map(js_to_number).unwrap_or(0.0);
        if visual_count >= 8 && grid_step != 0.0 {
            sample_maps.push((approx_offset, map));
        }
    }

    if sample_maps.is_empty() {
        let mut out = IndexMap::new();
        out.insert("kicks".to_string(), Value::Array(Vec::new()));
        out.insert("beats".to_string(), Value::Array(Vec::new()));
        out.insert("pulseBeats".to_string(), Value::Array(Vec::new()));
        out.insert("cameraBeats".to_string(), Value::Array(Vec::new()));
        out.insert("duration".to_string(), f64_to_json(duration));
        out.insert("visualBeatCount".to_string(), Value::from(0));
        out.insert(
            "tempoSource".to_string(),
            Value::String("podcast-dj-server-range-empty".to_string()),
        );
        out.insert("analyzedAt".to_string(), f64_to_json(pinned::now_ms()));
        return Ok(serde_json::to_value(out).unwrap_or(Value::Null));
    }

    let mut step_votes: Vec<f64> = Vec::new();
    for (_, map) in &sample_maps {
        let vc = map
            .get("visualBeatCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as f64;
        let w = (js::math_round(vc / 16.0) as isize).clamp(1, 16) as usize;
        let gs = map.get("gridStep").map(js_to_number).unwrap_or(0.0);
        for _ in 0..w {
            step_votes.push(gs);
        }
    }
    let vote_med = median(&step_votes);
    let first_gs = sample_maps[0]
        .1
        .get("gridStep")
        .map(js_to_number)
        .unwrap_or(0.0);
    let global_step = clamp_range(
        if vote_med != 0.0 {
            vote_med
        } else if first_gs != 0.0 {
            first_gs
        } else {
            0.50
        },
        0.32,
        0.86,
    );

    let first_map = &sample_maps[0].1;
    let first_beats = first_map
        .get("cameraBeats")
        .and_then(|v| v.as_array())
        .or_else(|| first_map.get("beats").and_then(|v| v.as_array()));
    let mut anchor = first_beats
        .and_then(|arr| arr.first())
        .and_then(|b| b.get("time"))
        .map(js_to_number)
        .filter(|t| t.is_finite() && *t != 0.0)
        .unwrap_or(0.0);
    while anchor - global_step > 0.05 {
        anchor -= global_step;
    }

    let mut profiles: Vec<RangeProfile> = sample_maps
        .iter()
        .map(|(offset, map)| {
            let beats = map
                .get("cameraBeats")
                .and_then(|v| v.as_array())
                .or_else(|| map.get("beats").and_then(|v| v.as_array()))
                .map_or(&[][..], Vec::as_slice);
            let impacts: Vec<f64> = beats
                .iter()
                .filter_map(|b| {
                    let val = match b.get("impact") {
                        Some(v) if !v.is_null() && !js::is_undefined(v) => js_to_number(v),
                        _ => b.get("strength").map(js_to_number).unwrap_or(f64::NAN),
                    };
                    if val.is_finite() { Some(val) } else { None }
                })
                .collect();
            let active_impacts: Vec<f64> = impacts.iter().copied().filter(|&v| v >= 0.10).collect();
            let avg_impact = if !active_impacts.is_empty() {
                active_impacts.iter().sum::<f64>() / (active_impacts.len() as f64)
            } else {
                0.16
            };
            let hi_impact = if !impacts.is_empty() {
                percentile(&impacts, 0.90, 4000)
            } else {
                avg_impact.max(0.55)
            };
            let map_dur = map.get("duration").map(js_to_number).unwrap_or(20.0);
            let activity =
                (beats.len() as f64) / (if map_dur != 0.0 { map_dur } else { 20.0 }).max(20.0);
            let (phase, _) = phase_from_map(map, global_step);
            RangeProfile {
                time: *offset,
                avg: clamp_range(
                    avg_impact * clamp_range(activity / 1.65, 0.38, 1.05),
                    0.08,
                    0.72,
                ),
                hi: clamp_range(hi_impact, 0.18, 0.96),
                activity: clamp_range(activity / 1.65, 0.18, 1.12),
                step: global_step,
                anchor: *offset + phase,
            }
        })
        .collect();
    profiles.sort_by(|a, b| a.time.total_cmp(&b.time));

    let profile_at = |time: f64| -> RangeProfile {
        if profiles.len() == 1 {
            return profiles[0].clone();
        }
        let mut prev = &profiles[0];
        let mut next = &profiles[profiles.len() - 1];
        for p in &profiles {
            if p.time <= time {
                prev = p;
            }
            if p.time >= time {
                next = p;
                break;
            }
        }
        if (prev.time - next.time).abs() < f64::EPSILON
            && (prev.avg - next.avg).abs() < f64::EPSILON
        {
            return prev.clone();
        }
        let mix = clamp01((time - prev.time) / (next.time - prev.time).max(1.0));
        RangeProfile {
            time,
            avg: prev.avg + (next.avg - prev.avg) * mix,
            hi: prev.hi + (next.hi - prev.hi) * mix,
            activity: prev.activity + (next.activity - prev.activity) * mix,
            step: prev.step + (next.step - prev.step) * mix,
            anchor: prev.anchor,
        }
    };

    let mut kicks: Vec<Value> = Vec::new();
    let mut beats: Vec<Value> = Vec::new();
    let mut pulse_beats: Vec<Value> = Vec::new();
    let mut camera_beats: Vec<Value> = Vec::new();
    let mut grid_index = 0_usize;

    for (si, p_item) in profiles.iter().enumerate() {
        let start = if si == 0 {
            0.0
        } else {
            (profiles[si - 1].time + p_item.time) * 0.5
        };
        let end = if si == profiles.len() - 1 {
            duration
        } else {
            (p_item.time + profiles[si + 1].time) * 0.5
        };
        let local_step = global_step;
        let mut t = if p_item.anchor.is_finite() {
            p_item.anchor
        } else {
            anchor
        };
        while t - local_step > start {
            t -= local_step;
        }
        while t < start {
            t += local_step;
        }
        while t < end - 0.04 {
            let p = profile_at(t);
            let slot = grid_index % 4;
            let mut combo = match slot {
                0 => "downbeat",
                1 => "push",
                2 => "drop",
                _ => "rebound",
            };
            let section_energy =
                clamp01((p.avg - 0.055) / 0.54) * clamp_range(p.activity, 0.30, 1.10);
            let gi_f = grid_index as f64;
            let motion = ((gi_f * 1.618 + p.avg * 9.7).sin() * 0.5 + (gi_f * 0.317).sin() * 0.28)
                * (0.08 + section_energy * 0.17);
            let rel = clamp01(
                0.12 + section_energy * 0.70
                    + motion
                    + if combo == "downbeat" { 0.060 } else { 0.0 },
            );
            if rel > 0.82 && combo != "downbeat" {
                combo = "accent";
            }
            let visual_rel = if rel > 0.78 {
                0.78 + (rel - 0.78) * 0.50
            } else {
                rel
            };
            let combo_lift = match combo {
                "downbeat" => 0.10 * section_energy,
                "drop" => 0.050 * section_energy,
                "accent" => 0.075 * section_energy,
                _ => 0.0,
            };
            let impact = clamp_range(
                0.026 + visual_rel.powf(1.48) * (0.42 + p.hi * 0.34) + combo_lift,
                0.020,
                0.90,
            );
            let strength = clamp_range(
                0.15 + visual_rel.powf(1.02) * 0.66 + combo_lift * 0.68,
                0.12,
                0.93,
            );
            let camera_active = impact >= 0.105 || (combo == "downbeat" && section_energy >= 0.16);
            let pulse_flag = impact > 0.16 || (combo == "downbeat" && section_energy >= 0.24);
            let low = clamp_range(
                0.50 + visual_rel * 0.32
                    + if combo == "downbeat" {
                        0.050 * section_energy
                    } else {
                        0.0
                    }
                    - if combo == "accent" { 0.12 } else { 0.0 },
                0.42,
                0.90,
            );
            let body = clamp_range(
                0.06 + visual_rel * 0.15
                    + if combo == "push" {
                        0.22 * section_energy
                    } else {
                        0.0
                    }
                    + if combo == "drop" {
                        0.30 * section_energy
                    } else {
                        0.0
                    },
                0.045,
                0.56,
            );
            let snap = clamp_range(
                0.025
                    + visual_rel * 0.035
                    + if combo == "accent" {
                        0.40 * section_energy
                    } else {
                        0.0
                    }
                    + if combo == "rebound" {
                        0.12 * section_energy
                    } else {
                        0.0
                    },
                0.02,
                0.62,
            );
            let confidence = 0.68 + visual_rel * 0.22;
            let mass = clamp_range(low * 0.72 + visual_rel.powf(1.22) * 0.24, 0.36, 0.94);
            let sharpness = if combo == "accent" { 0.20 } else { 0.08 };

            let mut b = IndexMap::new();
            b.insert("time".to_string(), f64_to_json(t));
            b.insert("strength".to_string(), f64_to_json(strength));
            b.insert("confidence".to_string(), f64_to_json(confidence));
            b.insert("impact".to_string(), f64_to_json(impact));
            b.insert("primary".to_string(), Value::Bool(camera_active));
            b.insert("camera".to_string(), Value::Bool(camera_active));
            b.insert("pulse".to_string(), Value::Bool(pulse_flag));
            b.insert(
                "tone".to_string(),
                Value::String("podcast-dj-server-range-grid".to_string()),
            );
            b.insert("low".to_string(), f64_to_json(low));
            b.insert("body".to_string(), f64_to_json(body));
            b.insert("snap".to_string(), f64_to_json(snap));
            b.insert("mass".to_string(), f64_to_json(mass));
            b.insert("sharpness".to_string(), f64_to_json(sharpness));
            b.insert("combo".to_string(), Value::String(combo.to_string()));
            b.insert("step".to_string(), f64_to_json(local_step));
            b.insert("index".to_string(), Value::from(beats.len() as u64));
            b.insert("dj".to_string(), Value::Bool(true));
            b.insert("grid".to_string(), Value::Bool(true));
            b.insert("kickOnly".to_string(), Value::Bool(true));
            b.insert("server".to_string(), Value::Bool(true));
            b.insert("sampled".to_string(), Value::Bool(true));
            let beat_val = serde_json::to_value(b).unwrap_or(Value::Null);

            kicks.push(f64_to_json(t));
            if camera_active {
                camera_beats.push(beat_val.clone());
            }
            if pulse_flag && (impact >= 0.16 || combo == "downbeat") {
                let mut pb = IndexMap::new();
                pb.insert("time".to_string(), f64_to_json(t));
                pb.insert("strength".to_string(), f64_to_json(strength));
                pb.insert("impact".to_string(), f64_to_json(impact));
                pb.insert("combo".to_string(), Value::String(combo.to_string()));
                pb.insert("low".to_string(), f64_to_json(low));
                pb.insert("body".to_string(), f64_to_json(body));
                pb.insert("snap".to_string(), f64_to_json(snap));
                pb.insert("dj".to_string(), Value::Bool(true));
                pulse_beats.push(serde_json::to_value(pb).unwrap_or(Value::Null));
            }
            beats.push(beat_val);
            grid_index += 1;
            t += local_step;
        }
    }

    let prof_json: Vec<Value> = profiles
        .iter()
        .map(|p| {
            let mut m = IndexMap::new();
            m.insert("time".to_string(), f64_to_json(p.time));
            m.insert("avg".to_string(), f64_to_json(p.avg));
            m.insert("hi".to_string(), f64_to_json(p.hi));
            m.insert("activity".to_string(), f64_to_json(p.activity));
            m.insert("step".to_string(), f64_to_json(p.step));
            m.insert("anchor".to_string(), f64_to_json(p.anchor));
            serde_json::to_value(m).unwrap_or(Value::Null)
        })
        .collect();

    let mut dec_debug = IndexMap::new();
    dec_debug.insert("chunks".to_string(), Value::from(total_chunks as u64));
    dec_debug.insert(
        "decodedSamples".to_string(),
        Value::from(total_decoded as u64),
    );

    let mut debug = IndexMap::new();
    debug.insert("rangeSampled".to_string(), Value::Bool(true));
    debug.insert("samples".to_string(), Value::from(sample_maps.len() as u64));
    debug.insert("profiles".to_string(), Value::Array(prof_json));
    debug.insert("contentLength".to_string(), Value::from(content_length));
    debug.insert(
        "decode".to_string(),
        serde_json::to_value(dec_debug).unwrap_or(Value::Null),
    );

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
        Value::Array(profiles.iter().map(|p| f64_to_json(p.step)).collect()),
    );
    out.insert(
        "tempoSource".to_string(),
        Value::String("podcast-dj-server-range-offline".to_string()),
    );
    out.insert("duration".to_string(), f64_to_json(duration));
    out.insert(
        "visualBeatCount".to_string(),
        Value::from(camera_beats.len() as u64),
    );
    out.insert("analyzedAt".to_string(), f64_to_json(pinned::now_ms()));
    out.insert(
        "debug".to_string(),
        serde_json::to_value(debug).unwrap_or(Value::Null),
    );
    Ok(serde_json::to_value(out).unwrap_or(Value::Null))
}

/// Pure-Rust library entrypoint for full podcast stream beatmap analysis.
pub async fn analyze_podcast_dj_stream_pure(
    audio_url: &str,
    opts: AnalyzeOpts,
) -> Result<Value, String> {
    if !is_safe_public_host_and_url(audio_url).await {
        return Err("BLOCKED_UNSAFE_AUDIO_URL".to_string());
    }
    let duration_sec = opts.duration_sec.max(0.0);
    if duration_sec > 3300.0 && duration_sec <= FULL_STREAM_QUALITY_LIMIT_SEC {
        let mut quality_opts = opts.clone();
        quality_opts.prefer_quality_full_stream = true;
        if let Ok(mut map) = analyze_podcast_dj_stream_full_inner(audio_url, &quality_opts).await {
            let debug_base = map.get("debug").cloned().unwrap_or(Value::Null);
            let debug_merged = assign_object_fields(
                debug_base,
                vec![
                    ("fullStreamQuality", Value::Bool(true)),
                    ("requestedDurationSec", f64_to_json(duration_sec)),
                ],
            );
            merge_json_object(&mut map, vec![("debug", debug_merged)]);
            return Ok(map);
        }
        return analyze_podcast_dj_range_samples_pure(audio_url, opts).await;
    }
    if duration_sec > FULL_STREAM_QUALITY_LIMIT_SEC {
        return analyze_podcast_dj_range_samples_pure(audio_url, opts).await;
    }
    analyze_podcast_dj_stream_full_inner(audio_url, &opts).await
}

/// Port of `analyzePodcastDjStream` (`dj-analyzer.js:924`).
pub async fn analyze_podcast_dj_stream(audio_url: Value, opts: Value) -> Result<Value, String> {
    if !is_safe_public_host_and_url_value(&audio_url).await {
        return Err("BLOCKED_UNSAFE_AUDIO_URL".to_string());
    }
    let url_str = audio_url
        .as_str()
        .ok_or_else(|| "BLOCKED_UNSAFE_AUDIO_URL".to_string())?;
    analyze_podcast_dj_stream_pure(url_str, AnalyzeOpts::from_value(&opts)).await
}

/// Port of `analyzePodcastDjIntro` (`dj-analyzer.js:666`).
pub async fn analyze_podcast_dj_intro(audio_url: Value, opts: Value) -> Result<Value, String> {
    if !is_safe_public_host_and_url_value(&audio_url).await {
        return Err("BLOCKED_UNSAFE_AUDIO_URL".to_string());
    }
    let url_str = audio_url
        .as_str()
        .ok_or_else(|| "BLOCKED_UNSAFE_AUDIO_URL".to_string())?;
    analyze_podcast_dj_intro_pure(url_str, AnalyzeOpts::from_value(&opts)).await
}

/// Port of `analyzePodcastDjRangeSamples` (`dj-analyzer.js:703`).
pub async fn analyze_podcast_dj_range_samples(
    audio_url: Value,
    opts: Value,
) -> Result<Value, String> {
    let parsed_opts = AnalyzeOpts::from_value(&opts);
    if parsed_opts.duration_sec == 0.0 {
        return Err("Long podcast analysis needs duration".to_string());
    }
    let url_str = audio_url.as_str().unwrap_or("");
    analyze_podcast_dj_range_samples_pure(url_str, parsed_opts).await
}

/// Port of `buildBeatMapFromLowEnergy` (`dj-analyzer.js:245`).
pub fn build_beat_map_from_low_energy(
    low_energy: Value,
    hit_energy: Value,
    hop_sec: Value,
    duration_sec: Value,
) -> Result<Value, String> {
    build_beat_map_from_low_energy_js(
        &low_energy,
        &hit_energy,
        &hop_sec,
        &duration_sec,
        pinned::now_ms(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dsp::{Biquad, BiquadKind};
    use ssrf::{audio_fetch_headers_for, is_private_or_local_ip, is_safe_public_http_url};

    #[test]
    fn ssrf_blocks_private_and_local_hosts() {
        assert!(!is_safe_public_http_url(""));
        assert!(!is_safe_public_http_url("ftp://example.com/a.mp3"));
        assert!(!is_safe_public_http_url(
            "http://user:pass@example.com/a.mp3"
        ));
        assert!(!is_safe_public_http_url("http://localhost/a.mp3"));
        assert!(!is_safe_public_http_url("http://sub.localhost/a.mp3"));
        assert!(!is_safe_public_http_url("http://device.local/a.mp3"));
        assert!(!is_safe_public_http_url("http://127.0.0.1/a.mp3"));
        assert!(!is_safe_public_http_url("http://10.0.0.1/a.mp3"));
        assert!(!is_safe_public_http_url("http://169.254.169.254/latest"));
        assert!(!is_safe_public_http_url("http://172.16.0.1/a.mp3"));
        assert!(!is_safe_public_http_url("http://192.168.1.1/a.mp3"));
        assert!(!is_safe_public_http_url("http://100.64.0.1/a.mp3"));
        assert!(!is_safe_public_http_url("http://[::1]/a.mp3"));
        assert!(!is_safe_public_http_url("http://[::ffff:127.0.0.1]/a.mp3"));
        assert!(is_safe_public_http_url(
            "https://cdn.example.com/podcast.mp3"
        ));
        assert!(is_private_or_local_ip("fc00::1"));
        assert!(is_private_or_local_ip("fe80::1"));
        assert!(is_private_or_local_ip("ff02::1"));
        assert!(!is_private_or_local_ip("8.8.8.8"));
    }

    #[test]
    fn headers_set_referer_for_known_hosts() {
        let nct =
            audio_fetch_headers_for("https://stream.nct.vn/song.mp3", None, Some("bytes=0-100"));
        assert_eq!(
            nct.get("Referer").map(String::as_str),
            Some("https://www.nhaccuatui.com/")
        );
        assert_eq!(nct.get("Range").map(String::as_str), Some("bytes=0-100"));

        let sc = audio_fetch_headers_for(
            "https://cf-media.sndcdn.com/track.mp3",
            Some("CustomUA"),
            None,
        );
        assert_eq!(
            sc.get("Referer").map(String::as_str),
            Some("https://soundcloud.com/")
        );
        assert_eq!(sc.get("User-Agent").map(String::as_str), Some("CustomUA"));
    }

    #[test]
    fn biquad_and_beatmap_detect_120_bpm_pulses() {
        let mut hp = Biquad::new(BiquadKind::Highpass, 32.0, 0.72, 11025.0);
        let mut lp = Biquad::new(BiquadKind::Lowpass, 178.0, 0.82, 11025.0);
        let y = lp.run(hp.run(1.0));
        assert!(y.is_finite());

        let mut low = Vec::with_capacity(2000);
        let mut hit = Vec::with_capacity(2000);
        for i in 0..2000 {
            let phase = i % 50;
            if phase == 0 {
                low.push(0.45);
                hit.push(0.65);
            } else if phase == 1 {
                low.push(0.28);
                hit.push(0.40);
            } else {
                low.push(0.02);
                hit.push(0.03);
            }
        }
        let map = build_beat_map_from_low_energy_slices(&low, &hit, 0.01, 20.0, 1700000000000.0);
        assert_eq!(
            map.get("tempoSource").and_then(Value::as_str),
            Some("podcast-dj-server-low-offline")
        );
        let grid_step = map.get("gridStep").and_then(Value::as_f64).unwrap_or(0.0);
        assert!(
            (grid_step - 0.5).abs() < 0.02,
            "expected ~0.5s gridStep, got {grid_step}"
        );
        assert!(
            map.get("visualBeatCount")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                >= 30
        );
    }
}
