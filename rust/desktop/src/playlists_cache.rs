use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex as AsyncMutex;

use crate::state::{
    CacheSettings, DesktopState, LYRIC_CACHE_ENTRY_MAX_BYTES, LYRIC_CACHE_MAX_BYTES,
    LYRIC_CACHE_VERSION, atomic_write_bytes, ensure_cache_directories, now_millis,
    random_hex_token, write_cache_settings, write_current_fx_autosave_file,
};

pub const BUILT_IN_PLAYLIST_VERSION: u32 = 1;
pub const BUILT_IN_PLAYLIST_FILE: &str = "built-in-playlists.json";
pub const MAX_PLAYLISTS: usize = 100;
pub const MAX_TRACKS_PER_PLAYLIST: usize = 5000;
pub const MAX_INDEX_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_TRACK_BYTES: usize = 48 * 1024;

const ALLOWED_PROVIDERS: [&str; 10] = [
    "ytmusic",
    "soundcloud",
    "nct",
    "spotify",
    "local",
    "audius",
    "deezer",
    "jiosaavn",
    "radio",
    "radiobrowser",
];

const TRACK_FIELDS: [&str; 50] = [
    "provider",
    "source",
    "type",
    "id",
    "providerSongId",
    "provider_song_id",
    "trackId",
    "track_id",
    "url",
    "permalink",
    "videoId",
    "nctKey",
    "spotifyId",
    "spotifyUri",
    "spotifyUrl",
    "uri",
    "albumUri",
    "previewUrl",
    "popularity",
    "explicit",
    "spotifyRank",
    "spotifyQuery",
    "albumId",
    "album_id",
    "name",
    "title",
    "artist",
    "artists",
    "album",
    "cover",
    "picUrl",
    "duration",
    "durationMs",
    "dt",
    "fee",
    "Fee",
    "playable",
    "previewOnly",
    "playbackMode",
    "recommendationSource",
    "localKey",
    "localFileId",
    "localUrl",
    "streamUrl",
    "stationuuid",
    "homepage",
    "country",
    "tags",
    "bitrate",
    "codec",
];

const EXTRA_LOCAL_FIELDS: [&str; 4] = ["localPath", "localMissing", "hasLyric", "lyricSource"];

fn clean_text(value: Option<&str>, fallback: &str, max_len: usize) -> String {
    let cleaned: String = value
        .unwrap_or("")
        .chars()
        .filter(|&c| c != '\0')
        .collect::<String>()
        .trim()
        .to_string();
    let src = if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    };
    src.chars().take(max_len).collect()
}

fn value_as_non_empty_str(v: Option<&Value>) -> Option<String> {
    let val = v?;
    match val {
        Value::String(s) => {
            let t = clean_text(Some(s), "", 4096);
            if t.is_empty() { None } else { Some(t) }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn normalize_provider(song: &Map<String, Value>) -> &'static str {
    let source = value_as_non_empty_str(
        song.get("provider")
            .or_else(|| song.get("source"))
            .or_else(|| song.get("type")),
    )
    .unwrap_or_default()
    .to_ascii_lowercase();

    if source == "local"
        || song
            .get("localFileId")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
        || song
            .get("localKey")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
        || song
            .get("localUrl")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
    {
        return "local";
    }
    if source == "spotify"
        || song
            .get("spotifyId")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
        || song
            .get("spotifyUri")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
    {
        return "spotify";
    }
    if source == "ytmusic"
        || source == "youtube"
        || source == "yt"
        || song
            .get("videoId")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
    {
        return "ytmusic";
    }
    let permalink_or_url = format!(
        "{} {}",
        song.get("permalink").and_then(Value::as_str).unwrap_or(""),
        song.get("url").and_then(Value::as_str).unwrap_or("")
    )
    .to_ascii_lowercase();
    if source == "soundcloud" || permalink_or_url.contains("soundcloud.com") {
        return "soundcloud";
    }
    if source == "nct"
        || source == "nhaccuatui"
        || song
            .get("nctKey")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
        || permalink_or_url.contains("nhaccuatui.com")
    {
        return "nct";
    }
    if source == "radio-browser" || source == "radiobrowser" {
        return "radiobrowser";
    }
    if source == "radio" {
        return "radio";
    }
    for allowed in ALLOWED_PROVIDERS {
        if source == allowed {
            return allowed;
        }
    }
    "unsupported"
}

fn clean_value(value: &Value, depth: usize) -> Option<Value> {
    match value {
        Value::Null | Value::Bool(_) => Some(value.clone()),
        Value::Number(n) => {
            if n.as_f64().is_some_and(f64::is_finite) {
                Some(Value::Number(n.clone()))
            } else {
                Some(json!(0))
            }
        }
        Value::String(s) => Some(Value::String(clean_text(Some(s), "", 4096))),
        Value::Array(arr) => {
            if depth >= 2 {
                return None;
            }
            let out: Vec<Value> = arr
                .iter()
                .take(20)
                .filter_map(|e| clean_value(e, depth + 1))
                .collect();
            Some(Value::Array(out))
        }
        Value::Object(obj) => {
            if depth >= 2 {
                return None;
            }
            let mut out = Map::new();
            for (k, v) in obj.iter().take(24) {
                if k == "__proto__" || k == "prototype" || k == "constructor" {
                    continue;
                }
                if let Some(cleaned) = clean_value(v, depth + 1) {
                    out.insert(k.clone(), cleaned);
                }
            }
            Some(Value::Object(out))
        }
    }
}

pub fn track_identity(track: &Map<String, Value>) -> String {
    let provider = normalize_provider(track);
    if !ALLOWED_PROVIDERS.contains(&provider) {
        return String::new();
    }
    let raw = match provider {
        "local" => value_as_non_empty_str(track.get("localFileId"))
            .or_else(|| value_as_non_empty_str(track.get("localKey")))
            .or_else(|| {
                value_as_non_empty_str(track.get("id"))
                    .map(|s| s.trim_start_matches("local:").to_string())
            }),
        "spotify" => value_as_non_empty_str(track.get("spotifyId"))
            .or_else(|| value_as_non_empty_str(track.get("providerSongId")))
            .or_else(|| value_as_non_empty_str(track.get("id")))
            .or_else(|| value_as_non_empty_str(track.get("spotifyUri")))
            .or_else(|| value_as_non_empty_str(track.get("uri"))),
        "ytmusic" => value_as_non_empty_str(track.get("videoId"))
            .or_else(|| value_as_non_empty_str(track.get("providerSongId")))
            .or_else(|| value_as_non_empty_str(track.get("id"))),
        "nct" => value_as_non_empty_str(track.get("nctKey"))
            .or_else(|| value_as_non_empty_str(track.get("providerSongId")))
            .or_else(|| value_as_non_empty_str(track.get("id"))),
        "soundcloud" => value_as_non_empty_str(track.get("id"))
            .or_else(|| value_as_non_empty_str(track.get("providerSongId")))
            .or_else(|| value_as_non_empty_str(track.get("permalink")))
            .or_else(|| value_as_non_empty_str(track.get("url"))),
        _ => value_as_non_empty_str(track.get("id"))
            .or_else(|| value_as_non_empty_str(track.get("providerSongId"))),
    };
    let val = clean_text(raw.as_deref(), "", 512);
    if val.is_empty() {
        String::new()
    } else {
        format!("{provider}:{val}")
    }
}

pub fn sanitize_track(source: &Value) -> Option<Map<String, Value>> {
    let obj = source.as_object()?;
    let provider = normalize_provider(obj);
    if !ALLOWED_PROVIDERS.contains(&provider) {
        return None;
    }
    let mut track = Map::new();
    for key in TRACK_FIELDS.iter().chain(EXTRA_LOCAL_FIELDS.iter()) {
        let Some(val) = obj.get(*key) else {
            continue;
        };
        if val.is_null() || val.as_str() == Some("") {
            continue;
        }
        if let Some(cleaned) = clean_value(val, 0)
            && cleaned.as_str() != Some("")
        {
            track.insert((*key).to_string(), cleaned);
        }
    }
    track.insert("provider".to_string(), Value::String(provider.to_string()));
    track.insert("source".to_string(), Value::String(provider.to_string()));
    if !track.contains_key("type") {
        let default_type = match provider {
            "local" => "local",
            "spotify" => "spotify",
            _ => "song",
        };
        track.insert("type".to_string(), Value::String(default_type.to_string()));
    }
    let name_src = value_as_non_empty_str(track.get("name"))
        .or_else(|| value_as_non_empty_str(track.get("title")));
    let name = clean_text(name_src.as_deref(), "Bài hát chưa rõ", 1000);
    let title_src = value_as_non_empty_str(track.get("title"));
    let title = clean_text(title_src.as_deref(), &name, 1000);
    let artist_fallback = if provider == "local" {
        "Tệp cục bộ"
    } else {
        "Nghệ sĩ chưa rõ"
    };
    let artist_src = value_as_non_empty_str(track.get("artist"));
    let artist = clean_text(artist_src.as_deref(), artist_fallback, 1000);
    track.insert("name".to_string(), Value::String(name));
    track.insert("title".to_string(), Value::String(title));
    track.insert("artist".to_string(), Value::String(artist));

    let identity = track_identity(&track);
    if identity.is_empty() {
        return None;
    }
    track.insert("builtInIdentity".to_string(), Value::String(identity));
    let serialized = serde_json::to_vec(&track).ok()?;
    if serialized.len() > MAX_TRACK_BYTES {
        return None;
    }
    Some(track)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltInPlaylist {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub tracks: Vec<Map<String, Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuiltInPlaylistIndexDisk {
    version: u32,
    updated_at: u64,
    playlists: Vec<BuiltInPlaylist>,
}

fn sanitize_playlist(source: &Value) -> Option<BuiltInPlaylist> {
    let obj = source.as_object()?;
    let id = clean_text(obj.get("id").and_then(Value::as_str), "", 64).to_ascii_lowercase();
    if id.len() != 24 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = obj.get("tracks").and_then(Value::as_array) {
        for item in arr.iter().take(MAX_TRACKS_PER_PLAYLIST) {
            let Some(track) = sanitize_track(item) else {
                continue;
            };
            let ident = track
                .get("builtInIdentity")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if ident.is_empty() || !seen.insert(ident) {
                continue;
            }
            tracks.push(track);
        }
    }
    let now = now_millis();
    Some(BuiltInPlaylist {
        id,
        name: clean_text(
            obj.get("name").and_then(Value::as_str),
            "Playlist chưa đặt tên",
            80,
        ),
        created_at: obj.get("createdAt").and_then(Value::as_u64).unwrap_or(now),
        updated_at: obj.get("updatedAt").and_then(Value::as_u64).unwrap_or(now),
        tracks,
    })
}

pub struct BuiltInPlaylistLibrary {
    pub index_path: PathBuf,
    playlists: Mutex<Vec<BuiltInPlaylist>>,
    mutation_lock: AsyncMutex<()>,
}

impl BuiltInPlaylistLibrary {
    pub fn new(user_data_dir: &Path) -> Self {
        let index_path = user_data_dir.join(BUILT_IN_PLAYLIST_FILE);
        let lib = Self {
            index_path,
            playlists: Mutex::new(Vec::new()),
            mutation_lock: AsyncMutex::new(()),
        };
        lib.load_index();
        lib
    }

    fn load_index(&self) {
        let Ok(meta) = std::fs::metadata(&self.index_path) else {
            return;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() as usize > MAX_INDEX_BYTES {
            return;
        }
        let Ok(raw) = std::fs::read_to_string(&self.index_path) else {
            return;
        };
        let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
            return;
        };
        if parsed.get("version").and_then(Value::as_u64)
            != Some(u64::from(BUILT_IN_PLAYLIST_VERSION))
        {
            return;
        }
        let Some(arr) = parsed.get("playlists").and_then(Value::as_array) else {
            return;
        };
        let mut seen = HashSet::new();
        let mut loaded = Vec::new();
        for item in arr.iter().take(MAX_PLAYLISTS) {
            if let Some(pl) = sanitize_playlist(item)
                && seen.insert(pl.id.clone())
            {
                loaded.push(pl);
            }
        }
        if let Ok(mut guard) = self.playlists.lock() {
            *guard = loaded;
        }
    }

    fn summary(playlist: &BuiltInPlaylist) -> Value {
        let cover = playlist
            .tracks
            .first()
            .and_then(|t| value_as_non_empty_str(t.get("cover")))
            .map(|s| clean_text(Some(&s), "", 4096))
            .unwrap_or_default();
        json!({
            "id": playlist.id,
            "provider": "mineradio",
            "source": "mineradio",
            "builtin": true,
            "name": playlist.name,
            "creator": "Mineradio",
            "trackCount": playlist.tracks.len(),
            "cover": cover,
            "createdAt": playlist.created_at,
            "updatedAt": playlist.updated_at,
            "shelfPane": "mine",
            "subscribed": false,
        })
    }

    fn list_value(playlists: &[BuiltInPlaylist]) -> Value {
        let summaries: Vec<Value> = playlists.iter().map(Self::summary).collect();
        json!({
            "ok": true,
            "version": BUILT_IN_PLAYLIST_VERSION,
            "count": summaries.len(),
            "playlists": summaries,
        })
    }

    pub fn list_sync(&self) -> Value {
        let guard = match self.playlists.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        Self::list_value(&guard)
    }

    pub fn page(&self, id: &str, offset: usize, limit: usize) -> Value {
        let norm_id = clean_text(Some(id), "", 64).to_ascii_lowercase();
        let guard = match self.playlists.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let Some(pl) = guard.iter().find(|p| p.id == norm_id) else {
            return json!({
                "ok": false,
                "error": "BUILT_IN_PLAYLIST_NOT_FOUND",
                "playlist": Value::Null,
                "tracks": [],
                "total": 0,
                "nextOffset": 0,
                "hasMore": false,
            });
        };
        let clamped_limit = limit.clamp(1, 500);
        let total = pl.tracks.len();
        let slice_start = offset.min(total);
        let slice_end = (slice_start + clamped_limit).min(total);
        let tracks: Vec<Value> = pl.tracks[slice_start..slice_end]
            .iter()
            .map(|t| Value::Object(t.clone()))
            .collect();
        let next_offset = slice_start + tracks.len();
        json!({
            "ok": true,
            "playlist": Self::summary(pl),
            "tracks": tracks,
            "total": total,
            "nextOffset": next_offset,
            "hasMore": next_offset < total,
        })
    }

    fn persist_playlists(&self, playlists: &[BuiltInPlaylist]) -> Result<(), String> {
        let disk = BuiltInPlaylistIndexDisk {
            version: BUILT_IN_PLAYLIST_VERSION,
            updated_at: now_millis(),
            playlists: playlists.to_vec(),
        };
        let bytes = serde_json::to_vec(&disk)
            .map_err(|e| format!("BUILT_IN_PLAYLIST_SERIALIZE_FAILED: {e}"))?;
        if bytes.len() > MAX_INDEX_BYTES {
            return Err("BUILT_IN_PLAYLIST_INDEX_TOO_LARGE".to_string());
        }
        atomic_write_bytes(&self.index_path, &bytes)
    }

    async fn mutate<F>(&self, worker: F) -> Value
    where
        F: FnOnce(&mut Vec<BuiltInPlaylist>) -> Result<Map<String, Value>, &'static str>,
    {
        let _guard = self.mutation_lock.lock().await;
        let mut next = self.playlists.lock().map(|g| g.clone()).unwrap_or_default();
        let extra = match worker(&mut next) {
            Ok(m) => m,
            Err(code) => return json!({ "ok": false, "error": code }),
        };
        if let Err(e) = self.persist_playlists(&next) {
            return json!({ "ok": false, "error": e });
        }
        let mut response = Self::list_value(&next);
        if let Ok(mut guard) = self.playlists.lock() {
            *guard = next;
        }
        if let Some(obj) = response.as_object_mut() {
            for (k, v) in extra {
                obj.insert(k, v);
            }
        }
        response
    }

    pub async fn create(&self, name: &str) -> Value {
        let clean_name = clean_text(Some(name), "Playlist của tôi", 80);
        self.mutate(|next| {
            if next.len() >= MAX_PLAYLISTS {
                return Err("BUILT_IN_PLAYLIST_LIMIT_REACHED");
            }
            let now = now_millis();
            let pl = BuiltInPlaylist {
                id: random_hex_token(12),
                name: clean_name,
                created_at: now,
                updated_at: now,
                tracks: Vec::new(),
            };
            let summary = Self::summary(&pl);
            next.insert(0, pl);
            let mut extra = Map::new();
            extra.insert("playlist".to_string(), summary);
            Ok(extra)
        })
        .await
    }

    pub async fn rename(&self, id: &str, name: &str) -> Value {
        let norm_id = clean_text(Some(id), "", 64).to_ascii_lowercase();
        let next_name_input = name.to_string();
        self.mutate(|next| {
            let Some(pl) = next.iter_mut().find(|p| p.id == norm_id) else {
                return Err("BUILT_IN_PLAYLIST_NOT_FOUND");
            };
            pl.name = clean_text(Some(&next_name_input), &pl.name, 80);
            pl.updated_at = now_millis();
            let mut extra = Map::new();
            extra.insert("playlist".to_string(), Self::summary(pl));
            Ok(extra)
        })
        .await
    }

    pub async fn delete(&self, id: &str) -> Value {
        let norm_id = clean_text(Some(id), "", 64).to_ascii_lowercase();
        self.mutate(|next| {
            let Some(pos) = next.iter().position(|p| p.id == norm_id) else {
                return Err("BUILT_IN_PLAYLIST_NOT_FOUND");
            };
            let removed = next.remove(pos);
            let mut extra = Map::new();
            extra.insert("removedId".to_string(), Value::String(removed.id));
            Ok(extra)
        })
        .await
    }

    pub async fn add_track(&self, id: &str, source: &Value) -> Value {
        let Some(track) = sanitize_track(source) else {
            return json!({ "ok": false, "error": "BUILT_IN_PLAYLIST_TRACK_INVALID" });
        };
        let norm_id = clean_text(Some(id), "", 64).to_ascii_lowercase();
        let ident = track
            .get("builtInIdentity")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.mutate(|next| {
            let Some(pl) = next.iter_mut().find(|p| p.id == norm_id) else {
                return Err("BUILT_IN_PLAYLIST_NOT_FOUND");
            };
            if pl
                .tracks
                .iter()
                .any(|t| t.get("builtInIdentity").and_then(Value::as_str) == Some(&ident))
            {
                let mut extra = Map::new();
                extra.insert("playlist".to_string(), Self::summary(pl));
                extra.insert("duplicate".to_string(), Value::Bool(true));
                return Ok(extra);
            }
            if pl.tracks.len() >= MAX_TRACKS_PER_PLAYLIST {
                return Err("BUILT_IN_PLAYLIST_TRACK_LIMIT_REACHED");
            }
            pl.tracks.push(track);
            pl.updated_at = now_millis();
            let mut extra = Map::new();
            extra.insert("playlist".to_string(), Self::summary(pl));
            extra.insert("added".to_string(), Value::Bool(true));
            Ok(extra)
        })
        .await
    }

    pub async fn remove_track(&self, id: &str, index: f64) -> Value {
        let norm_id = clean_text(Some(id), "", 64).to_ascii_lowercase();
        if !index.is_finite() || index < 0.0 {
            return json!({ "ok": false, "error": "BUILT_IN_PLAYLIST_TRACK_NOT_FOUND" });
        }
        let target = index.floor() as usize;
        self.mutate(|next| {
            let Some(pl) = next.iter_mut().find(|p| p.id == norm_id) else {
                return Err("BUILT_IN_PLAYLIST_NOT_FOUND");
            };
            if target >= pl.tracks.len() {
                return Err("BUILT_IN_PLAYLIST_TRACK_NOT_FOUND");
            }
            pl.tracks.remove(target);
            pl.updated_at = now_millis();
            let mut extra = Map::new();
            extra.insert("playlist".to_string(), Self::summary(pl));
            extra.insert("removedIndex".to_string(), json!(target));
            Ok(extra)
        })
        .await
    }

    pub async fn reorder_track(&self, id: &str, from_index: f64, to_index: f64) -> Value {
        let norm_id = clean_text(Some(id), "", 64).to_ascii_lowercase();
        if !from_index.is_finite() || !to_index.is_finite() || from_index < 0.0 || to_index < 0.0 {
            return json!({ "ok": false, "error": "BUILT_IN_PLAYLIST_TRACK_NOT_FOUND" });
        }
        let from = from_index.floor() as usize;
        let to = to_index.floor() as usize;
        self.mutate(|next| {
            let Some(pl) = next.iter_mut().find(|p| p.id == norm_id) else {
                return Err("BUILT_IN_PLAYLIST_NOT_FOUND");
            };
            if from >= pl.tracks.len() || to >= pl.tracks.len() {
                return Err("BUILT_IN_PLAYLIST_TRACK_NOT_FOUND");
            }
            let track = pl.tracks.remove(from);
            pl.tracks.insert(to, track);
            pl.updated_at = now_millis();
            let mut extra = Map::new();
            extra.insert("playlist".to_string(), Self::summary(pl));
            Ok(extra)
        })
        .await
    }
}

fn lyric_cache_file_path(lyrics_dir: &str, key: &str) -> PathBuf {
    let digest = hex::encode(Sha256::digest(key.as_bytes()));
    Path::new(lyrics_dir).join(format!("{digest}.json"))
}

async fn directory_usage_bytes(dir: PathBuf) -> u64 {
    tokio::task::spawn_blocking(move || walk_dir_bytes(&dir))
        .await
        .unwrap_or(0)
}

fn walk_dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                total = total.saturating_add(walk_dir_bytes(&p));
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

async fn prune_lyric_cache(lyrics_dir: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || {
        let Ok(entries) = std::fs::read_dir(&lyrics_dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.len() != 69 || !name_str.ends_with(".json") {
                continue;
            }
            if !name_str[..64].chars().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                files.push((entry.path(), meta.len(), modified));
            }
        }
        let mut total: u64 = files.iter().map(|(_, s, _)| *s).sum();
        files.sort_by_key(|(_, _, t)| *t);
        for (path, size, _) in files {
            if total <= LYRIC_CACHE_MAX_BYTES {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    })
    .await;
}

async fn build_cache_settings_snapshot(state: &DesktopState) -> Value {
    let settings: CacheSettings = state
        .cache_settings
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|p| p.into_inner().clone());
    let active_chromium = state.active_chromium_path.clone();
    let active_beatmaps = PathBuf::from(&state.active_beatmaps_path);
    let active_native = PathBuf::from(&state.active_native_path);
    let wallpaper_engine_path =
        Path::new(&settings.native_path).join("wallpaper-engine-muted-package-cache");
    let active_we_path = active_native.join("wallpaper-engine-muted-package-cache");

    let (lyrics_bytes, chromium_bytes, beatmaps_bytes, we_bytes, user_data_bytes) = tokio::join!(
        directory_usage_bytes(PathBuf::from(&settings.lyrics_path)),
        directory_usage_bytes(active_chromium.clone()),
        directory_usage_bytes(active_beatmaps.clone()),
        directory_usage_bytes(active_we_path.clone()),
        directory_usage_bytes(state.paths.user_data_dir.clone()),
    );

    let restart_required = Path::new(&settings.beatmaps_path) != active_beatmaps.as_path()
        || Path::new(&settings.native_path) != active_native.as_path();

    json!({
        "ok": true,
        "settings": {
            "rootPath": settings.root_path,
            "lyricsPath": settings.lyrics_path,
            "chromiumPath": active_chromium.to_string_lossy(),
            "activeChromiumPath": active_chromium.to_string_lossy(),
            "beatmapsPath": settings.beatmaps_path,
            "activeBeatmapsPath": active_beatmaps.to_string_lossy(),
            "nativePath": settings.native_path,
            "activeNativePath": active_native.to_string_lossy(),
            "wallpaperEnginePath": wallpaper_engine_path.to_string_lossy(),
            "activeWallpaperEnginePath": active_we_path.to_string_lossy(),
            "userDataPath": state.paths.user_data_dir.to_string_lossy(),
            "restartRequired": restart_required,
        },
        "usage": {
            "lyricsBytes": lyrics_bytes,
            "chromiumBytes": chromium_bytes,
            "beatmapsBytes": beatmaps_bytes,
            "wallpaperEngineBytes": we_bytes,
            "userDataBytes": user_data_bytes,
            "totalManagedBytes": lyrics_bytes + chromium_bytes + beatmaps_bytes + we_bytes,
        }
    })
}

#[tauri::command]
pub async fn mineradio_cache_get_settings(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    Ok(build_cache_settings_snapshot(&state).await)
}

#[tauri::command]
pub async fn mineradio_cache_choose_directory(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let default_root = state
        .cache_settings
        .lock()
        .map(|g| g.root_path.clone())
        .unwrap_or_default();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Chọn thư mục bộ nhớ đệm Mineradio")
        .set_parent(&window);
    if !default_root.is_empty() {
        dialog = dialog.set_directory(Path::new(&default_root));
    }
    dialog.pick_folder(move |picked| {
        let _ = tx.send(picked);
    });
    let Ok(Some(folder)) = rx.await else {
        return Ok(json!({ "ok": true, "canceled": true }));
    };
    let Ok(path) = folder.into_path() else {
        return Ok(json!({ "ok": true, "canceled": true }));
    };
    Ok(json!({
        "ok": true,
        "canceled": false,
        "rootPath": path.to_string_lossy(),
    }))
}

#[tauri::command]
pub async fn mineradio_cache_set_settings(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let root_path = payload
        .as_ref()
        .and_then(|p| p.get("rootPath"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if root_path.is_empty() {
        return Ok(json!({ "ok": false, "error": "INVALID_CACHE_ROOT" }));
    }
    let next_root = Path::new(root_path);
    if let Err(e) = std::fs::create_dir_all(next_root) {
        return Ok(json!({ "ok": false, "error": format!("CACHE_DIR_CREATE_FAILED: {e}") }));
    }
    // Verify directory is writable.
    let probe = next_root.join(format!(".mineradio-write-probe-{}", std::process::id()));
    if let Err(e) = std::fs::write(&probe, b"ok") {
        return Ok(json!({ "ok": false, "error": format!("CACHE_DIR_NOT_WRITABLE: {e}") }));
    }
    let _ = std::fs::remove_file(&probe);

    let saved = match write_cache_settings(&state.paths.user_data_dir, root_path) {
        Ok(s) => ensure_cache_directories(&s, &state.paths.user_data_dir),
        Err(e) => return Ok(json!({ "ok": false, "error": e })),
    };
    if let Ok(mut guard) = state.cache_settings.lock() {
        *guard = saved;
    }
    let mut snapshot = build_cache_settings_snapshot(&state).await;
    let restart_req = snapshot
        .get("settings")
        .and_then(|s| s.get("restartRequired"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(obj) = snapshot.as_object_mut() {
        obj.insert("restartRequired".to_string(), Value::Bool(restart_req));
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn mineradio_cache_read_lyric(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    key: String,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "hit": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let lyrics_dir = state
        .cache_settings
        .lock()
        .map(|g| g.lyrics_path.clone())
        .unwrap_or_default();
    let file = lyric_cache_file_path(&lyrics_dir, &key);
    let Ok(meta) = tokio::fs::metadata(&file).await else {
        return Ok(json!({ "ok": true, "hit": false }));
    };
    if !meta.is_file() || meta.len() == 0 || meta.len() as usize > LYRIC_CACHE_ENTRY_MAX_BYTES {
        return Ok(json!({ "ok": true, "hit": false }));
    }
    let Ok(raw) = tokio::fs::read_to_string(&file).await else {
        return Ok(json!({ "ok": true, "hit": false }));
    };
    let Ok(record) = serde_json::from_str::<Value>(&raw) else {
        return Ok(json!({ "ok": true, "hit": false }));
    };
    if record.get("version").and_then(Value::as_u64) != Some(u64::from(LYRIC_CACHE_VERSION)) {
        return Ok(json!({ "ok": true, "hit": false }));
    }
    let Some(payload) = record.get("payload").filter(|p| p.is_object()) else {
        return Ok(json!({ "ok": true, "hit": false }));
    };
    let cached_at = record.get("cachedAt").and_then(Value::as_u64).unwrap_or(0);
    Ok(json!({
        "ok": true,
        "hit": true,
        "payload": payload,
        "cachedAt": cached_at,
    }))
}

#[tauri::command]
pub async fn mineradio_cache_write_lyric(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    key: String,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let Some(payload_val) = payload.filter(|p| p.is_object()) else {
        return Ok(json!({ "ok": false, "error": "INVALID_LYRIC_CACHE_PAYLOAD" }));
    };
    if key.is_empty() {
        return Ok(json!({ "ok": false, "error": "INVALID_LYRIC_CACHE_PAYLOAD" }));
    }
    let record = json!({
        "version": LYRIC_CACHE_VERSION,
        "cachedAt": now_millis(),
        "payload": payload_val,
    });
    let text = match serde_json::to_string(&record) {
        Ok(t) => t,
        Err(e) => return Ok(json!({ "ok": false, "error": e.to_string() })),
    };
    if text.len() > LYRIC_CACHE_ENTRY_MAX_BYTES {
        return Ok(json!({ "ok": false, "error": "LYRIC_CACHE_ENTRY_TOO_LARGE" }));
    }
    let lyrics_dir = state
        .cache_settings
        .lock()
        .map(|g| g.lyrics_path.clone())
        .unwrap_or_default();
    let file = lyric_cache_file_path(&lyrics_dir, &key);
    if let Err(e) = atomic_write_bytes(&file, text.as_bytes()) {
        return Ok(json!({ "ok": false, "error": e }));
    }
    tokio::spawn(prune_lyric_cache(PathBuf::from(lyrics_dir)));
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn mineradio_built_in_playlists_list(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "count": 0, "playlists": [], "error": "UNTRUSTED_SENDER" });
    }
    state.playlist_library.list_sync()
}

#[tauri::command]
pub fn mineradio_built_in_playlist_page(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    id: String,
    options: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "playlist": Value::Null, "tracks": [], "error": "UNTRUSTED_SENDER" });
    }
    let opts = options.unwrap_or_else(|| json!({}));
    let offset = opts.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = opts.get("limit").and_then(Value::as_u64).unwrap_or(96) as usize;
    state.playlist_library.page(&id, offset, limit)
}

#[tauri::command]
pub async fn mineradio_built_in_playlist_create(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    name: String,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_SENDER" }));
    }
    Ok(state.playlist_library.create(&name).await)
}

#[tauri::command]
pub async fn mineradio_built_in_playlist_rename(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    id: String,
    name: String,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_SENDER" }));
    }
    Ok(state.playlist_library.rename(&id, &name).await)
}

#[tauri::command]
pub async fn mineradio_built_in_playlist_delete(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    id: String,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_SENDER" }));
    }
    Ok(state.playlist_library.delete(&id).await)
}

#[tauri::command]
pub async fn mineradio_built_in_playlist_add_track(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    id: String,
    track: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_SENDER" }));
    }
    let t = track.unwrap_or_else(|| json!({}));
    Ok(state.playlist_library.add_track(&id, &t).await)
}

#[tauri::command]
pub async fn mineradio_built_in_playlist_remove_track(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    id: String,
    index: f64,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_SENDER" }));
    }
    Ok(state.playlist_library.remove_track(&id, index).await)
}

#[tauri::command]
pub async fn mineradio_built_in_playlist_reorder_track(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    id: String,
    from_index: f64,
    to_index: f64,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_SENDER" }));
    }
    Ok(state
        .playlist_library
        .reorder_track(&id, from_index, to_index)
        .await)
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect()
}

#[tauri::command]
pub async fn mineradio_export_json_file(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let p = payload.unwrap_or_else(|| json!({}));
    let raw_name = p
        .get("defaultName")
        .and_then(Value::as_str)
        .unwrap_or("mineradio-export.json");
    let safe = sanitize_filename(raw_name);
    let file_name = if safe.to_ascii_lowercase().ends_with(".json") {
        safe
    } else {
        format!("{safe}.json")
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Xuất bản sao lưu Mineradio")
        .set_file_name(&file_name)
        .add_filter("JSON", &["json"])
        .set_parent(&window)
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Ok(Some(dest)) = rx.await else {
        return Ok(json!({ "ok": false, "canceled": true }));
    };
    let Ok(path) = dest.into_path() else {
        return Ok(json!({ "ok": false, "canceled": true }));
    };
    let text = if let Some(t) = p.get("text").and_then(Value::as_str) {
        t.to_string()
    } else {
        let data = p.get("data").cloned().unwrap_or_else(|| json!({}));
        serde_json::to_string_pretty(&data).unwrap_or_else(|_| "{}".to_string())
    };
    if let Err(e) = tokio::fs::write(&path, text.as_bytes()).await {
        return Ok(json!({ "ok": false, "error": e.to_string() }));
    }
    Ok(json!({ "ok": true, "filePath": path.to_string_lossy() }))
}

#[tauri::command]
pub async fn mineradio_import_json_file(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" }));
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Nhập bản sao lưu Mineradio")
        .add_filter("JSON", &["json"])
        .set_parent(&window)
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Ok(Some(src)) = rx.await else {
        return Ok(json!({ "ok": false, "canceled": true }));
    };
    let Ok(path) = src.into_path() else {
        return Ok(json!({ "ok": false, "canceled": true }));
    };
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => Ok(json!({
            "ok": true,
            "filePath": path.to_string_lossy(),
            "text": text,
        })),
        Err(e) => Ok(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[tauri::command]
pub fn mineradio_export_login_cookie(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    provider: String,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let key = provider.trim().to_ascii_lowercase();
    if key != "spotify" {
        return json!({
            "ok": false,
            "error": "UNKNOWN_PROVIDER",
            "message": "Nền tảng không hợp lệ, không thể xuất thông tin đăng nhập"
        });
    }
    let mut candidates = Vec::new();
    if let Ok(env_file) = std::env::var("SPOTIFY_TOKEN_FILE")
        && !env_file.trim().is_empty()
    {
        candidates.push(PathBuf::from(env_file));
    }
    candidates.push(state.paths.user_data_dir.join(".spotify-token.json"));

    let found_text = candidates.into_iter().find_map(|p| {
        std::fs::read_to_string(&p)
            .ok()
            .filter(|s| !s.trim().is_empty())
    });
    let Some(text) = found_text else {
        return json!({
            "ok": false,
            "error": "COOKIE_NOT_FOUND",
            "message": "Spotify hiện chưa có thông tin đăng nhập để xuất"
        });
    };
    let safe_name = sanitize_filename("Spotify_dang-nhap.txt");
    let dest = state.paths.desktop_dir.join(safe_name);
    if let Err(e) = std::fs::write(&dest, text.as_bytes()) {
        return json!({ "ok": false, "error": e.to_string() });
    }
    json!({ "ok": true, "filePath": dest.to_string_lossy() })
}

#[tauri::command]
pub fn mineradio_current_fx_autosave_save(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "error": "UNTRUSTED_IPC_SENDER" });
    }
    let val = payload.unwrap_or_else(|| json!({}));
    write_current_fx_autosave_file(&state.paths.user_data_dir, &val)
}
