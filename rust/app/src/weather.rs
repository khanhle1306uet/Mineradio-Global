//! Open-Meteo weather lookup, IP geolocation, mood calculation, and Weather Radio assembly.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::Timelike;
use indexmap::IndexMap;
use regex::Regex;
use reqwest::header::{HeaderValue, USER_AGENT as HDR_UA};
use serde_json::{Map, Value, json};
use url::Url;

use crate::http_util::{
    interleave_unique_tracks, js_number, normalize_track_with_provider, now_millis,
};
use crate::state::{AppState, USER_AGENT};

pub const OPEN_METEO_FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";
pub const OPEN_METEO_GEOCODE_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
pub const WEATHER_IP_LOCATION_URL: &str = "http://ip-api.com/json/";

#[derive(Debug, Clone)]
pub struct WeatherLocation {
    pub name: String,
    pub country: String,
    pub admin1: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
    pub fallback: bool,
}

impl Default for WeatherLocation {
    fn default() -> Self {
        Self {
            name: "Hà Nội".to_string(),
            country: "Vietnam".to_string(),
            admin1: String::new(),
            latitude: 21.0285,
            longitude: 105.8542,
            timezone: "Asia/Ho_Chi_Minh".to_string(),
            fallback: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WeatherParams {
    pub city: String,
    pub lat: String,
    pub lon: String,
    pub timezone: String,
    pub name: String,
}

async fn request_json(state: &AppState, target_url: &str) -> Result<Value, String> {
    let resp = state
        .http_default
        .get(target_url)
        .header(HDR_UA, HeaderValue::from_static(USER_AGENT))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    serde_json::from_str(&text).map_err(|_| format!("Invalid JSON from {target_url}"))
}

fn clamp_opt_number(raw: &str, min: f64, max: f64) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let n = trimmed.parse::<f64>().ok()?;
    if !n.is_finite() {
        return None;
    }
    Some(n.clamp(min, max))
}

pub fn open_meteo_weather_label(code: f64) -> &'static str {
    if code == 0.0 {
        return "Trời quang";
    }
    if code == 1.0 || code == 2.0 {
        return "Ít mây";
    }
    if code == 3.0 {
        return "Nhiều mây";
    }
    if code == 45.0 || code == 48.0 {
        return "Sương mù";
    }
    if code == 51.0 || code == 53.0 || code == 55.0 {
        return "Mưa phùn";
    }
    if code == 56.0 || code == 57.0 {
        return "Mưa đóng băng";
    }
    if code == 61.0 || code == 63.0 || code == 65.0 {
        return "Mưa nhẹ";
    }
    if code == 66.0 || code == 67.0 {
        return "Mưa lạnh";
    }
    if code == 71.0 || code == 73.0 || code == 75.0 || code == 77.0 {
        return "Tuyết rơi";
    }
    if code == 80.0 || code == 81.0 || code == 82.0 {
        return "Mưa rào";
    }
    if code == 85.0 || code == 86.0 {
        return "Mưa tuyết";
    }
    if code == 95.0 || code == 96.0 || code == 99.0 {
        return "Giông bão";
    }
    "Thời tiết"
}

fn dedupe_keywords(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
            if out.len() >= 7 {
                break;
            }
        }
    }
    out
}

pub fn build_weather_mood(weather: &Value, hour_override: Option<u32>) -> Value {
    let hour = hour_override.unwrap_or_else(|| chrono::Local::now().hour());
    let code = weather
        .get("weatherCode")
        .map(js_number)
        .unwrap_or(f64::NAN);
    let temp = weather
        .get("temperature")
        .map(js_number)
        .unwrap_or(f64::NAN);
    let apparent = weather
        .get("apparentTemperature")
        .map(js_number)
        .unwrap_or(f64::NAN);
    let rain = {
        let v = weather.get("precipitation").map(js_number).unwrap_or(0.0);
        if v.is_finite() { v } else { 0.0 }
    };
    let humidity = {
        let v = weather.get("humidity").map(js_number).unwrap_or(0.0);
        if v.is_finite() { v } else { 0.0 }
    };
    let wind = {
        let v = weather.get("windSpeed").map(js_number).unwrap_or(0.0);
        if v.is_finite() { v } else { 0.0 }
    };
    let is_day = weather.get("isDay").and_then(|v| v.as_f64());
    let is_night = is_day == Some(0.0) || !(6..20).contains(&hour);
    let is_morning = (5..11).contains(&hour);
    let is_dusk = (17..20).contains(&hour);
    let code_int = if code.is_finite() { code as i64 } else { -1 };
    let is_rain = rain > 0.0
        || matches!(
            code_int,
            51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 | 95 | 96 | 99
        );
    let is_snow = matches!(code_int, 71 | 73 | 75 | 77 | 85 | 86);
    let is_cloud = matches!(code_int, 2 | 3 | 45 | 48);
    let is_storm = matches!(code_int, 95 | 96 | 99);
    let feels = if apparent.is_finite() { apparent } else { temp };

    let (
        mut key,
        mut title,
        mut tagline,
        mut energy,
        warmth,
        mut focus,
        mut melancholy,
        mut keywords,
    ) = if is_storm {
        (
            "storm".to_string(),
            "Radio Giông Bão".to_string(),
            "Âm trầm dày hơn, hợp để lắng nghe trong không gian yên tĩnh".to_string(),
            0.46_f64,
            0.34_f64,
            0.66_f64,
            0.62_f64,
            vec![
                "dark R&B",
                "trip hop",
                "ambient rock",
                "late night electronic",
                "ballad buồn",
            ],
        )
    } else if is_rain {
        (
            "rain".to_string(),
            "Radio Ngày Mưa".to_string(),
            "Dành chút khoảng lặng cho những giai điệu dịu êm bên tiếng mưa".to_string(),
            0.38,
            0.42,
            0.64,
            0.66,
            vec![
                "nhạc mưa buồn",
                "lofi rainy",
                "acoustic Việt",
                "dream pop",
                "R&B nhẹ nhàng",
            ],
        )
    } else if is_snow || (feels.is_finite() && feels <= 14.0) {
        (
            "snow".to_string(),
            "Radio Trời Lạnh".to_string(),
            "Trong trẻo, chậm rãi và ấm áp cho ngày se lạnh".to_string(),
            0.34,
            0.28,
            0.72,
            0.54,
            vec![
                "nhạc acoustic mùa đông",
                "ambient piano",
                "indie folk",
                "nhạc nhẹ thư giãn",
                "ballad ấm áp",
            ],
        )
    } else if (feels.is_finite() && feels >= 31.0) || humidity >= 78.0 {
        (
            "humid".to_string(),
            "Radio Ngày Nắng Ấm".to_string(),
            "Giảm bớt nhịp nặng, giữ không khí thoáng đãng và dễ chịu".to_string(),
            0.48,
            0.76,
            0.46,
            0.30,
            vec![
                "summer chill",
                "bossa nova",
                "city pop",
                "indie Việt",
                "nhạc biển",
            ],
        )
    } else if is_cloud {
        (
            "cloudy".to_string(),
            "Radio Nhiều Mây".to_string(),
            "Không vội vàng, để thanh âm trở nên mềm mại hơn".to_string(),
            0.40,
            0.46,
            0.58,
            0.52,
            vec![
                "nhạc indie Việt",
                "indie rock mellow",
                "neo soul",
                "chillhop",
                "acoustic ballad",
            ],
        )
    } else {
        (
            "clear".to_string(),
            "Radio Trời Quang".to_string(),
            "Nhịp điệu tươi sáng như nắng sớm bên khung cửa".to_string(),
            0.62,
            0.58,
            0.48,
            0.24,
            vec![
                "nhạc V-Pop nhẹ nhàng",
                "city pop",
                "indie pop",
                "chill pop",
                "summer hits",
            ],
        )
    };

    let mut kw: Vec<String> = keywords.drain(..).map(str::to_string).collect();
    if is_night {
        key.push_str("-night");
        title = if key.starts_with("clear") {
            "Radio Đêm Khuya".to_string()
        } else {
            format!("{title} Đêm")
        };
        tagline = "Hạ nhẹ âm lượng để màn đêm hòa cùng bản phối".to_string();
        energy = energy.min(0.42);
        focus = focus.max(0.68);
        melancholy = melancholy.max(0.52);
        let mut next = vec![
            "late night R&B".to_string(),
            "late night jazz".to_string(),
            "ambient".to_string(),
            "lofi sleep".to_string(),
        ];
        next.extend(kw.into_iter().take(3));
        kw = next;
    } else if is_morning {
        title = if key.starts_with("rain") {
            "Radio Sáng Mưa".to_string()
        } else {
            "Radio Buổi Sáng".to_string()
        };
        energy = energy.max(0.52);
        let mut next = vec![
            "morning acoustic".to_string(),
            "nhạc buổi sáng tích cực".to_string(),
            "indie nhẹ nhàng".to_string(),
        ];
        next.extend(kw.into_iter().take(3));
        kw = next;
    } else if is_dusk {
        title = if key.starts_with("rain") {
            "Radio Chiều Mưa".to_string()
        } else {
            "Radio Hoàng Hôn".to_string()
        };
        melancholy = melancholy.max(0.48);
        let mut next = vec![
            "sunset city pop".to_string(),
            "hoàng hôn chill".to_string(),
            "soul pop".to_string(),
            "indie ballad".to_string(),
        ];
        next.extend(kw.into_iter().take(3));
        kw = next;
    }

    if wind >= 28.0 {
        energy = energy.max(0.56);
        let mut next = vec!["indie rock".to_string(), "windy day playlist".to_string()];
        next.extend(kw.into_iter().take(4));
        kw = next;
    }

    let mut out = IndexMap::new();
    out.insert("key".to_string(), Value::String(key));
    out.insert("title".to_string(), Value::String(title));
    out.insert("tagline".to_string(), Value::String(tagline));
    out.insert("energy".to_string(), json!(energy));
    out.insert("warmth".to_string(), json!(warmth));
    out.insert("focus".to_string(), json!(focus));
    out.insert("melancholy".to_string(), json!(melancholy));
    out.insert(
        "keywords".to_string(),
        Value::Array(dedupe_keywords(kw).into_iter().map(Value::String).collect()),
    );
    Value::Object(out.into_iter().collect::<Map<String, Value>>())
}

async fn resolve_open_meteo_location(
    state: &AppState,
    query: &str,
) -> Result<WeatherLocation, String> {
    let raw = query.trim();
    if raw.is_empty() {
        return Ok(WeatherLocation::default());
    }
    let mut u = Url::parse(OPEN_METEO_GEOCODE_URL).map_err(|e| e.to_string())?;
    u.query_pairs_mut()
        .append_pair("name", raw)
        .append_pair("count", "1")
        .append_pair("language", "vi")
        .append_pair("format", "json");
    let body = request_json(state, u.as_str()).await?;
    let first = body
        .get("results")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first());
    let Some(first) = first else {
        return Ok(WeatherLocation {
            fallback: true,
            ..WeatherLocation::default()
        });
    };
    Ok(WeatherLocation {
        name: first
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(raw)
            .to_string(),
        country: first
            .get("country")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        admin1: first
            .get("admin1")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        latitude: first
            .get("latitude")
            .and_then(|v| v.as_f64())
            .unwrap_or(21.0285),
        longitude: first
            .get("longitude")
            .and_then(|v| v.as_f64())
            .unwrap_or(105.8542),
        timezone: first
            .get("timezone")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("auto")
            .to_string(),
        fallback: false,
    })
}

pub async fn fetch_open_meteo_weather(
    state: &AppState,
    params: &WeatherParams,
) -> Result<Value, String> {
    let location = if let (Some(lat), Some(lon)) = (
        clamp_opt_number(&params.lat, -90.0, 90.0),
        clamp_opt_number(&params.lon, -180.0, 180.0),
    ) {
        let name = if !params.city.trim().is_empty() {
            params.city.trim().to_string()
        } else if !params.name.trim().is_empty() {
            params.name.trim().to_string()
        } else {
            "Vị trí hiện tại".to_string()
        };
        WeatherLocation {
            name,
            country: String::new(),
            admin1: String::new(),
            latitude: lat,
            longitude: lon,
            timezone: if params.timezone.is_empty() {
                "auto".to_string()
            } else {
                params.timezone.clone()
            },
            fallback: false,
        }
    } else {
        resolve_open_meteo_location(state, &params.city).await?
    };

    let mut u = Url::parse(OPEN_METEO_FORECAST_URL).map_err(|e| e.to_string())?;
    u.query_pairs_mut()
        .append_pair("latitude", &location.latitude.to_string())
        .append_pair("longitude", &location.longitude.to_string())
        .append_pair(
            "current",
            "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,rain,showers,snowfall,weather_code,cloud_cover,wind_speed_10m,wind_gusts_10m",
        )
        .append_pair("hourly", "precipitation_probability,weather_code,temperature_2m")
        .append_pair("forecast_days", "1")
        .append_pair(
            "timezone",
            if location.timezone.is_empty() {
                "auto"
            } else {
                &location.timezone
            },
        );
    let body = request_json(state, u.as_str()).await?;
    let cur = body.get("current").cloned().unwrap_or_else(|| json!({}));
    let weather_code = cur.get("weather_code").map(js_number).unwrap_or(f64::NAN);
    let precipitation = [
        cur.get("precipitation"),
        cur.get("rain"),
        cur.get("showers"),
        cur.get("snowfall"),
    ]
    .into_iter()
    .flatten()
    .map(js_number)
    .find(|x| x.is_finite() && *x != 0.0)
    .unwrap_or(0.0);

    let mut weather = json!({
        "provider": "open-meteo",
        "location": {
            "name": location.name,
            "country": location.country,
            "admin1": location.admin1,
            "latitude": location.latitude,
            "longitude": location.longitude,
            "timezone": body.get("timezone").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&location.timezone),
            "fallback": location.fallback,
        },
        "label": open_meteo_weather_label(weather_code),
        "weatherCode": weather_code,
        "temperature": cur.get("temperature_2m").and_then(|v| v.as_f64()),
        "apparentTemperature": cur.get("apparent_temperature").and_then(|v| v.as_f64()),
        "humidity": cur.get("relative_humidity_2m").and_then(|v| v.as_f64()),
        "precipitation": precipitation,
        "cloudCover": cur.get("cloud_cover").and_then(|v| v.as_f64()),
        "windSpeed": cur.get("wind_speed_10m").and_then(|v| v.as_f64()),
        "windGusts": cur.get("wind_gusts_10m").and_then(|v| v.as_f64()),
        "isDay": cur.get("is_day").and_then(|v| v.as_f64()),
        "time": cur.get("time").and_then(|v| v.as_str()).unwrap_or(""),
        "updatedAt": now_millis(),
    });
    let mood = build_weather_mood(&weather, None);
    if let Some(obj) = weather.as_object_mut() {
        obj.insert("mood".to_string(), mood);
    }
    Ok(weather)
}

pub async fn fetch_ip_weather_location(state: &AppState) -> Result<Value, String> {
    let mut u = Url::parse(WEATHER_IP_LOCATION_URL).map_err(|e| e.to_string())?;
    u.query_pairs_mut().append_pair(
        "fields",
        "status,message,country,regionName,city,lat,lon,timezone,query",
    );
    let body = request_json(state, u.as_str()).await?;
    let ok = body.get("status").and_then(|v| v.as_str()) == Some("success");
    let lat = body.get("lat").map(js_number).unwrap_or(f64::NAN);
    let lon = body.get("lon").map(js_number).unwrap_or(f64::NAN);
    if !ok || !lat.is_finite() || !lon.is_finite() {
        let msg = body
            .get("message")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("IP_LOCATION_FAILED");
        return Err(msg.to_string());
    }
    let def = WeatherLocation::default();
    Ok(json!({
        "provider": "ip-api",
        "city": body.get("city").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&def.name),
        "region": body.get("regionName").and_then(|v| v.as_str()).unwrap_or(""),
        "country": body.get("country").and_then(|v| v.as_str()).unwrap_or(""),
        "latitude": lat,
        "longitude": lon,
        "timezone": body.get("timezone").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&def.timezone),
        "ip": body.get("query").and_then(|v| v.as_str()).unwrap_or(""),
    }))
}

pub fn weather_radio_seed_queries(mood: &Value) -> Vec<&'static str> {
    let key = mood.get("key").and_then(|v| v.as_str()).unwrap_or("");
    if key.contains("rain") || key.contains("storm") {
        return vec![
            "Hoàng Dũng Nàng Thơ",
            "Vũ. Lạ Lùng",
            "Hà Anh Tuấn Tháng Tư Là Lời Nói Dối Của Em",
            "The Weeknd Die For You",
        ];
    }
    if key.contains("snow") || key.contains("cloudy") {
        return vec![
            "Ngọt Cho Tôi Đi Theo",
            "Chillies Mascara",
            "Mỹ Tâm Hẹn Ước Từ Hư Vô",
            "Billie Eilish Birds of a Feather",
        ];
    }
    if key.contains("humid") {
        return vec![
            "Sơn Tùng M-TP Hãy Trao Cho Anh",
            "tlinh Nếu Lúc Đó",
            "MONO Waiting For You",
            "Dua Lipa Levitating",
        ];
    }
    if key.contains("night") {
        return vec![
            "Đen Vâu Lối Nhỏ",
            "Wren Evans Thích Em Hơi Nhiều",
            "Frank Ocean Pink + White",
            "Joji Glimpse of Us",
        ];
    }
    vec![
        "Sơn Tùng M-TP Chúng Ta Của Hiện Tại",
        "Hoàng Dũng",
        "Vũ.",
        "Ed Sheeran Shape of You",
    ]
}

pub fn fallback_weather_for_radio(params: &WeatherParams, err_msg: &str) -> Value {
    let def = WeatherLocation::default();
    let name = if !params.city.trim().is_empty() {
        params.city.trim().to_string()
    } else {
        def.name.clone()
    };
    let tz = if !params.timezone.trim().is_empty() {
        params.timezone.clone()
    } else {
        def.timezone
    };
    json!({
        "provider": "open-meteo",
        "location": {
            "name": name,
            "country": def.country,
            "admin1": "",
            "latitude": def.latitude,
            "longitude": def.longitude,
            "timezone": tz,
            "fallback": true,
        },
        "label": "Tạm chưa có dữ liệu thời tiết",
        "weatherCode": Value::Null,
        "temperature": Value::Null,
        "apparentTemperature": Value::Null,
        "humidity": Value::Null,
        "precipitation": Value::Null,
        "cloudCover": Value::Null,
        "windSpeed": Value::Null,
        "windGusts": Value::Null,
        "isDay": Value::Null,
        "time": "",
        "updatedAt": now_millis(),
        "error": err_msg,
        "mood": {
            "key": "fallback",
            "title": "Radio Dự Phòng",
            "tagline": "Không lấy được dữ liệu thời tiết, hãy thưởng thức danh sách nhạc tuyển chọn",
            "energy": 0.54,
            "warmth": 0.55,
            "focus": 0.55,
            "melancholy": 0.35,
            "keywords": ["V-Pop thịnh hành", "indie pop", "city pop", "acoustic chill"],
        },
    })
}

pub fn is_low_signal_weather_song(song: &Value) -> bool {
    let parts: Vec<&str> = ["name", "artist", "album"]
        .into_iter()
        .filter_map(|k| {
            song.get(k)
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        })
        .collect();
    if parts.is_empty() {
        return true;
    }
    let text = parts.join(" ").to_lowercase();
    let re1 = Regex::new(r"(?i)\b(?:karaoke|instrumental|nightcore|sped up|8d audio)\b")
        .expect("valid weather noise regex 1");
    let re2 = Regex::new(r"(?i)nhạc không lời|tiếng mưa|white noise|asmr|sleep sounds")
        .expect("valid weather noise regex 2");
    re1.is_match(&text) || re2.is_match(&text)
}

pub fn diversify_weather_songs(songs: Vec<Value>, artist_limit: usize) -> Vec<Value> {
    let split_re = Regex::new(r"\s*[,/&]\s*").expect("valid artist split regex");
    let mut primary = Vec::new();
    let mut deferred = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for song in songs {
        let base_artist = song
            .get("artist")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| song.get("name").and_then(|v| v.as_str()))
            .unwrap_or("");
        let first_part = split_re
            .split(base_artist)
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let artist_key = if first_part.is_empty() {
            "unknown".to_string()
        } else {
            first_part
        };
        let count = counts.get(&artist_key).copied().unwrap_or(0);
        if count < artist_limit {
            counts.insert(artist_key, count + 1);
            primary.push(song);
        } else {
            deferred.push(song);
        }
    }
    if primary.len() >= 8 {
        primary
    } else {
        let needed = 8usize.saturating_sub(primary.len());
        primary.extend(deferred.into_iter().take(needed));
        primary
    }
}

pub async fn build_weather_radio(state: &AppState, params: &WeatherParams) -> Value {
    let weather = match fetch_open_meteo_weather(state, params).await {
        Ok(w) => w,
        Err(err_msg) => fallback_weather_for_radio(params, &err_msg),
    };
    let mood = weather.get("mood").cloned().unwrap_or_else(|| json!({}));
    let queries = weather_radio_seed_queries(&mood);
    let seed_queries: Vec<&str> = queries.iter().copied().take(3).collect();

    let mut handles = Vec::new();
    for q in &seed_queries {
        let q_yt = (*q).to_string();
        handles.push(tokio::spawn(async move {
            let fut = ytmusic_api_rs::port::search_yt_music(
                Value::String(q_yt),
                json!({ "type": "song", "limit": 6 }),
            );
            let Ok(Ok(res)) = tokio::time::timeout(Duration::from_millis(7000), fut).await else {
                return Vec::new();
            };
            res.get("songs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "ytmusic"))
                        .collect()
                })
                .unwrap_or_default()
        }));

        let q_nct = (*q).to_string();
        handles.push(tokio::spawn(async move {
            let fut = nct_api_rs::port::search_nct(Value::String(q_nct), Some(6.0), Some(0.0));
            let Ok(Ok(res)) = tokio::time::timeout(Duration::from_millis(7000), fut).await else {
                return Vec::new();
            };
            res.get("songs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| normalize_track_with_provider(t, "nct"))
                        .collect()
                })
                .unwrap_or_default()
        }));
    }

    let mut lists = Vec::new();
    for h in handles {
        lists.push(h.await.unwrap_or_default());
    }
    let combined: Vec<Value> = interleave_unique_tracks(lists, 30)
        .into_iter()
        .filter(|s| !is_low_signal_weather_song(s))
        .collect();
    let songs: Vec<Value> = diversify_weather_songs(combined, 2)
        .into_iter()
        .take(18)
        .collect();

    let title = mood
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Radio Thời Tiết")
        .to_string();
    let subtitle = mood
        .get("tagline")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    json!({
        "ok": true,
        "weather": weather,
        "radio": {
            "title": title,
            "subtitle": subtitle,
            "seedQueries": seed_queries,
            "songs": songs,
            "updatedAt": now_millis(),
        }
    })
}
