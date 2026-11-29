use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use indexmap::IndexMap;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::{State, WebviewWindow};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::Mutex as AsyncMutex;

use crate::state::{DesktopState, atomic_write_bytes, now_millis, random_hex_token};

pub const LOCAL_MUSIC_SCHEME: &str = "mineradio-local";
pub const LOCAL_LIBRARY_VERSION: u32 = 1;
pub const LOCAL_LIBRARY_FILE: &str = "local-music-library.json";
pub const LOCAL_LIBRARY_DIRECTORY: &str = "local-music-library";
pub const LOCAL_COVER_DIRECTORY: &str = "covers";
pub const MAX_LIBRARY_INDEX_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_LYRIC_BYTES: usize = 512 * 1024;
pub const MAX_COVER_BYTES: usize = 6 * 1024 * 1024;
pub const MAX_UNKNOWN_DIMENSION_COVER_BYTES: usize = 1024 * 1024;
pub const MAX_COVER_DIMENSION: u32 = 4096;
pub const MAX_COVER_PIXELS: u64 = 12 * 1024 * 1024;
pub const MAX_IMPORT_FILES: usize = 50_000;

pub fn audio_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        ".mp3" | "mp3" => Some("audio/mpeg"),
        ".flac" | "flac" => Some("audio/flac"),
        ".wav" | "wav" => Some("audio/wav"),
        ".ogg" | "ogg" => Some("audio/ogg"),
        ".m4a" | "m4a" => Some("audio/mp4"),
        ".aac" | "aac" => Some("audio/aac"),
        ".opus" | "opus" => Some("audio/ogg"),
        _ => None,
    }
}

pub fn cover_extension_by_mime(mime: &str) -> Option<&'static str> {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => Some(".jpg"),
        "image/png" => Some(".png"),
        "image/webp" => Some(".webp"),
        "image/gif" => Some(".gif"),
        "image/bmp" => Some(".bmp"),
        _ => None,
    }
}

pub fn cover_mime_by_extension(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        ".jpg" | ".jpeg" | "jpg" | "jpeg" => Some("image/jpeg"),
        ".png" | "png" => Some("image/png"),
        ".webp" | "webp" => Some("image/webp"),
        ".gif" | "gif" => Some("image/gif"),
        ".bmp" | "bmp" => Some("image/bmp"),
        _ => None,
    }
}

pub fn is_unc_path(raw: &str) -> bool {
    raw.starts_with("\\\\") || raw.starts_with("//")
}

pub fn normalized_absolute_file_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || is_unc_path(trimmed) {
        return None;
    }
    let p = Path::new(trimmed);
    if !p.is_absolute() {
        return None;
    }
    Some(p.to_path_buf())
}

pub fn normalized_path_identity(path: &Path) -> String {
    let s = path.to_string_lossy();
    #[cfg(windows)]
    {
        s.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.into_owned()
    }
}

pub fn supported_audio_path(raw: &str) -> Option<PathBuf> {
    let p = normalized_absolute_file_path(raw)?;
    let ext = p.extension().and_then(|e| e.to_str())?;
    audio_mime_for_ext(ext)?;
    Some(p)
}

pub fn clean_text(raw: Option<&str>, fallback: &str, max_len: usize) -> String {
    let cleaned: String = raw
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

pub fn local_file_id(path: &Path) -> String {
    let identity = normalized_path_identity(path);
    let digest = Sha256::digest(identity.as_bytes());
    hex::encode(digest).chars().take(24).collect()
}

pub fn base36(mut n: u64) -> String {
    if n == 0 {
        return "0".to_string();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut chars = Vec::new();
    while n > 0 {
        chars.push(DIGITS[(n % 36) as usize] as char);
        n /= 36;
    }
    chars.into_iter().rev().collect()
}

pub fn audio_revision(mtime_ms: u64, size: u64) -> String {
    format!("{}-{}", base36(mtime_ms), base36(size))
}

pub fn local_media_url(kind: &str, id: &str, revision: &str, capability: &str) -> String {
    let mut params = Vec::new();
    if !revision.is_empty() {
        params.push(format!(
            "v={}",
            percent_encoding::utf8_percent_encode(revision, percent_encoding::NON_ALPHANUMERIC)
        ));
    }
    if !capability.is_empty() {
        params.push(format!(
            "cap={}",
            percent_encoding::utf8_percent_encode(capability, percent_encoding::NON_ALPHANUMERIC)
        ));
    }
    let query = if params.is_empty() {
        String::new()
    } else {
        format!("?{}", params.join("&"))
    };
    format!("{LOCAL_MUSIC_SCHEME}://{kind}/{id}{query}")
}

pub fn is_path_inside(root: &Path, candidate: &Path) -> bool {
    let Ok(rel) = candidate.strip_prefix(root) else {
        return false;
    };
    !rel.as_os_str().is_empty()
}

pub fn embedded_image_dimensions(data: &[u8], mime: &str) -> Option<(u32, u32)> {
    if data.len() < 10 {
        return None;
    }
    let lower = mime.to_ascii_lowercase();
    if lower == "image/png" && data.len() >= 24 && &data[1..4] == b"PNG" {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        return Some((w, h));
    }
    if lower == "image/gif" && data.len() >= 10 {
        let w = u32::from(u16::from_le_bytes([data[6], data[7]]));
        let h = u32::from(u16::from_le_bytes([data[8], data[9]]));
        return Some((w, h));
    }
    if lower == "image/bmp" && data.len() >= 26 {
        let w = i32::from_le_bytes([data[18], data[19], data[20], data[21]]).unsigned_abs();
        let h = i32::from_le_bytes([data[22], data[23], data[24], data[25]]).unsigned_abs();
        return Some((w, h));
    }
    if (lower == "image/jpeg" || lower == "image/jpg") && data[0] == 0xff && data[1] == 0xd8 {
        let mut offset = 2usize;
        while offset + 9 < data.len() {
            if data[offset] != 0xff {
                offset += 1;
                continue;
            }
            let marker = data[offset + 1];
            if marker == 0xd8 || marker == 0xd9 {
                offset += 2;
                continue;
            }
            let length = usize::from(u16::from_be_bytes([data[offset + 2], data[offset + 3]]));
            if length < 2 || offset + 2 + length > data.len() {
                break;
            }
            if matches!(
                marker,
                0xc0 | 0xc1
                    | 0xc2
                    | 0xc3
                    | 0xc5
                    | 0xc6
                    | 0xc7
                    | 0xc9
                    | 0xca
                    | 0xcb
                    | 0xcd
                    | 0xce
                    | 0xcf
            ) {
                let h = u32::from(u16::from_be_bytes([data[offset + 5], data[offset + 6]]));
                let w = u32::from(u16::from_be_bytes([data[offset + 7], data[offset + 8]]));
                return Some((w, h));
            }
            offset += 2 + length;
        }
    }
    if lower == "image/webp" && data.len() >= 30 && &data[0..4] == b"RIFF" {
        let kind = &data[12..16];
        if kind == b"VP8X" {
            let w = 1
                + (u32::from(data[24]) | (u32::from(data[25]) << 8) | (u32::from(data[26]) << 16));
            let h = 1
                + (u32::from(data[27]) | (u32::from(data[28]) << 8) | (u32::from(data[29]) << 16));
            return Some((w, h));
        }
        if kind == b"VP8L" && data[20] == 0x2f {
            let bits = u32::from_le_bytes([data[21], data[22], data[23], data[24]]);
            let w = (bits & 0x3fff) + 1;
            let h = ((bits >> 14) & 0x3fff) + 1;
            return Some((w, h));
        }
    }
    None
}

pub fn cover_within_budget(data: &[u8], mime: &str) -> bool {
    if data.is_empty() || data.len() > MAX_COVER_BYTES {
        return false;
    }
    let Some((w, h)) = embedded_image_dimensions(data, mime) else {
        return data.len() <= MAX_UNKNOWN_DIMENSION_COVER_BYTES;
    };
    w > 0
        && h > 0
        && w <= MAX_COVER_DIMENSION
        && h <= MAX_COVER_DIMENSION
        && u64::from(w) * u64::from(h) <= MAX_COVER_PIXELS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRangeResult {
    Valid { start: u64, end: u64 },
    Invalid,
}

pub fn parse_byte_range(value: &str, size: u64) -> Option<ByteRangeResult> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    let rest = text
        .strip_prefix("bytes=")
        .or_else(|| text.strip_prefix("BYTES="))
        .or_else(|| {
            if text.len() >= 6 && text[..6].eq_ignore_ascii_case("bytes=") {
                Some(&text[6..])
            } else {
                None
            }
        })?;
    let (lhs, rhs) = rest.split_once('-')?;
    if (lhs.is_empty() && rhs.is_empty()) || size == 0 {
        return Some(ByteRangeResult::Invalid);
    }
    if lhs.is_empty() {
        let Ok(suffix) = rhs.parse::<u64>() else {
            return Some(ByteRangeResult::Invalid);
        };
        if suffix == 0 {
            return Some(ByteRangeResult::Invalid);
        }
        let start = size.saturating_sub(suffix);
        let end = size - 1;
        return Some(ByteRangeResult::Valid { start, end });
    }
    let Ok(start) = lhs.parse::<u64>() else {
        return Some(ByteRangeResult::Invalid);
    };
    let end = if rhs.is_empty() {
        size - 1
    } else {
        let Ok(parsed_end) = rhs.parse::<u64>() else {
            return Some(ByteRangeResult::Invalid);
        };
        parsed_end.min(size - 1)
    };
    if start >= size || end < start {
        return Some(ByteRangeResult::Invalid);
    }
    Some(ByteRangeResult::Valid { start, end })
}

pub fn decode_lyric_buffer(buffer: &[u8]) -> String {
    if buffer.is_empty() {
        return String::new();
    }
    let clean = |s: String| -> String { s.replace('\0', "").trim().to_string() };
    if buffer.len() >= 3 && buffer[0] == 0xef && buffer[1] == 0xbb && buffer[2] == 0xbf {
        return clean(String::from_utf8_lossy(&buffer[3..]).into_owned());
    }
    if buffer.len() >= 2 && buffer[0] == 0xff && buffer[1] == 0xfe {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(&buffer[2..]);
        return clean(decoded.into_owned());
    }
    if buffer.len() >= 2 && buffer[0] == 0xfe && buffer[1] == 0xff {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(&buffer[2..]);
        return clean(decoded.into_owned());
    }
    if let Ok(utf8) = std::str::from_utf8(buffer) {
        return clean(utf8.to_string());
    }
    let (gb, _, _) = encoding_rs::GB18030.decode(buffer);
    clean(gb.into_owned())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTrackRecord {
    pub id: String,
    pub audio_path: String,
    pub relative_path: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub size: u64,
    pub mtime_ms: u64,
    pub revision: String,
    pub cover_path: String,
    pub cover_mime: String,
    pub lyric: String,
    pub lyric_source: String,
    pub imported_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalLibraryIndexDisk {
    version: u32,
    updated_at: u64,
    media_token: String,
    records: Vec<LocalTrackRecord>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalImportInput {
    pub path: String,
    #[serde(default)]
    pub relative_path: String,
}

#[derive(Debug, Clone)]
struct ImportCapability {
    window_label: String,
    files: Vec<LocalImportInput>,
    expires_at_ms: u64,
}

pub struct LocalMusicLibrary {
    pub user_data_dir: PathBuf,
    pub library_dir: PathBuf,
    pub cover_dir: PathBuf,
    pub index_path: PathBuf,
    records: Mutex<IndexMap<String, LocalTrackRecord>>,
    media_token: Mutex<String>,
    capabilities: Mutex<IndexMap<String, ImportCapability>>,
    mutation_lock: AsyncMutex<()>,
}

impl LocalMusicLibrary {
    pub fn new(user_data_dir: &Path) -> Self {
        let library_dir = user_data_dir.join(LOCAL_LIBRARY_DIRECTORY);
        let cover_dir = library_dir.join(LOCAL_COVER_DIRECTORY);
        let index_path = user_data_dir.join(LOCAL_LIBRARY_FILE);
        let lib = Self {
            user_data_dir: user_data_dir.to_path_buf(),
            library_dir,
            cover_dir,
            index_path,
            records: Mutex::new(IndexMap::new()),
            media_token: Mutex::new(random_hex_token(24)),
            capabilities: Mutex::new(IndexMap::new()),
            mutation_lock: AsyncMutex::new(()),
        };
        lib.load_index();
        lib
    }

    fn load_index(&self) {
        let Ok(meta) = std::fs::metadata(&self.index_path) else {
            return;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() as usize > MAX_LIBRARY_INDEX_BYTES {
            return;
        }
        let Ok(raw) = std::fs::read_to_string(&self.index_path) else {
            return;
        };
        let Ok(parsed) = serde_json::from_str::<LocalLibraryIndexDisk>(&raw) else {
            return;
        };
        if parsed.version != LOCAL_LIBRARY_VERSION {
            return;
        }
        if parsed.media_token.len() == 48
            && parsed.media_token.chars().all(|c| c.is_ascii_hexdigit())
            && let Ok(mut tok) = self.media_token.lock()
        {
            *tok = parsed.media_token.to_ascii_lowercase();
        }
        let mut next = IndexMap::new();
        for mut rec in parsed.records.into_iter().take(MAX_IMPORT_FILES) {
            let Some(audio_path) = supported_audio_path(&rec.audio_path) else {
                continue;
            };
            let id = rec.id.trim().to_ascii_lowercase();
            if id.len() != 24
                || !id.chars().all(|c| c.is_ascii_hexdigit())
                || id != local_file_id(&audio_path)
                || next.contains_key(&id)
            {
                continue;
            }
            rec.id = id.clone();
            rec.audio_path = audio_path.to_string_lossy().into_owned();
            if !rec.cover_path.is_empty() {
                let cp = Path::new(&rec.cover_path);
                if !cp.is_absolute() || !is_path_inside(&self.cover_dir, cp) {
                    rec.cover_path.clear();
                    rec.cover_mime.clear();
                }
            }
            next.insert(id, rec);
        }
        if let Ok(mut guard) = self.records.lock() {
            *guard = next;
        }
    }

    pub fn media_token(&self) -> String {
        self.media_token
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn serialize_record(&self, record: &LocalTrackRecord, token: &str) -> Value {
        let has_cover = !record.cover_path.is_empty();
        json!({
            "type": "local",
            "source": "local",
            "provider": "local",
            "id": format!("local:{}", record.id),
            "localFileId": record.id,
            "localKey": record.id,
            "localUrl": local_media_url("audio", &record.id, &record.revision, token),
            "localPath": if record.relative_path.is_empty() {
                Path::new(&record.audio_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("track")
                    .to_string()
            } else {
                record.relative_path.clone()
            },
            "localMissing": false,
            "name": record.name,
            "title": record.name,
            "artist": if record.artist.is_empty() { "Nhạc cục bộ".to_string() } else { record.artist.clone() },
            "album": record.album,
            "duration": record.duration.max(0.0),
            "cover": if has_cover {
                local_media_url("cover", &record.id, &record.revision, token)
            } else {
                String::new()
            },
            "hasLyric": !record.lyric.is_empty(),
            "lyricSource": record.lyric_source,
        })
    }

    pub fn list_tracks(&self) -> Value {
        let token = self.media_token();
        let guard = match self.records.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let tracks: Vec<Value> = guard
            .values()
            .map(|r| self.serialize_record(r, &token))
            .collect();
        json!({
            "ok": true,
            "version": LOCAL_LIBRARY_VERSION,
            "count": tracks.len(),
            "tracks": tracks,
        })
    }

    pub fn lyric_for_track(&self, raw_id: &str) -> Value {
        let id = raw_id
            .trim()
            .trim_start_matches("local:")
            .to_ascii_lowercase();
        if id.len() != 24 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return json!({
                "ok": false,
                "localFileId": "",
                "lyric": "",
                "lyricSource": "",
                "error": "LOCAL_TRACK_INVALID"
            });
        }
        let guard = match self.records.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let Some(rec) = guard.get(&id) else {
            return json!({
                "ok": false,
                "localFileId": id,
                "lyric": "",
                "lyricSource": "",
                "missing": true,
                "error": "LOCAL_TRACK_MISSING"
            });
        };
        json!({
            "ok": true,
            "localFileId": id,
            "lyric": rec.lyric,
            "lyricSource": rec.lyric_source,
        })
    }

    pub fn authorize_files(&self, window_label: &str, raw_files: &[Value]) -> Value {
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        for item in raw_files.iter().take(MAX_IMPORT_FILES) {
            let req_path = item
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if req_path.is_empty() || is_unc_path(req_path) {
                continue;
            }
            let Some(audio_path) = supported_audio_path(req_path) else {
                continue;
            };
            let Ok(canonical) = std::fs::canonicalize(&audio_path) else {
                continue;
            };
            let canon_str = canonical.to_string_lossy().into_owned();
            if is_unc_path(&canon_str) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&canonical) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let identity = normalized_path_identity(&canonical);
            if !seen.insert(identity) {
                continue;
            }
            let fallback_name = canonical
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("track");
            let rel = clean_text(
                item.get("relativePath").and_then(Value::as_str),
                fallback_name,
                2000,
            );
            files.push(LocalImportInput {
                path: canon_str,
                relative_path: rel,
            });
        }

        if files.is_empty() {
            return json!({ "ok": false, "count": 0, "error": "NO_AUTHORIZED_LOCAL_AUDIO" });
        }

        let token = random_hex_token(24);
        let now = now_millis();
        if let Ok(mut guard) = self.capabilities.lock() {
            guard.retain(|_, cap| cap.expires_at_ms > now);
            while guard.len() >= 8 {
                if let Some(first_key) = guard.keys().next().cloned() {
                    guard.shift_remove(&first_key);
                } else {
                    break;
                }
            }
            guard.insert(
                token.clone(),
                ImportCapability {
                    window_label: window_label.to_string(),
                    files: files.clone(),
                    expires_at_ms: now + 3 * 60 * 1000,
                },
            );
        }

        json!({
            "ok": true,
            "count": files.len(),
            "token": token,
        })
    }

    pub async fn import_with_token(&self, window_label: &str, token: &str) -> Value {
        let tok = token.trim().to_ascii_lowercase();
        let now = now_millis();
        let cap = if tok.len() == 48 && tok.chars().all(|c| c.is_ascii_hexdigit()) {
            let mut guard = match self.capabilities.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.retain(|_, c| c.expires_at_ms > now);
            let found = guard.get(&tok).cloned();
            if found
                .as_ref()
                .is_some_and(|c| c.window_label == window_label)
            {
                guard.shift_remove(&tok);
                found
            } else {
                None
            }
        } else {
            None
        };

        let Some(capability) = cap else {
            return json!({
                "ok": false,
                "count": 0,
                "tracks": [],
                "error": "LOCAL_IMPORT_CAPABILITY_INVALID"
            });
        };

        self.import_files(capability.files, false).await
    }

    pub async fn import_files(&self, inputs: Vec<LocalImportInput>, replace: bool) -> Value {
        let _guard = self.mutation_lock.lock().await;

        let mut normalized_inputs = Vec::new();
        let mut seen = HashSet::new();
        for item in inputs.into_iter().take(MAX_IMPORT_FILES) {
            let Some(audio_path) = supported_audio_path(&item.path) else {
                continue;
            };
            let identity = normalized_path_identity(&audio_path);
            if !seen.insert(identity) {
                continue;
            }
            let fallback_name = audio_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("track")
                .to_string();
            normalized_inputs.push(LocalImportInput {
                path: audio_path.to_string_lossy().into_owned(),
                relative_path: clean_text(Some(&item.relative_path), &fallback_name, 2000),
            });
        }

        if normalized_inputs.is_empty() {
            return json!({
                "ok": false,
                "count": 0,
                "tracks": [],
                "failures": [],
                "error": "NO_SUPPORTED_LOCAL_AUDIO"
            });
        }

        let existing = self.records.lock().map(|g| g.clone()).unwrap_or_default();
        let cover_dir = self.cover_dir.clone();

        let parsed = tokio::task::spawn_blocking(move || {
            parse_entries_blocking(normalized_inputs, &existing, &cover_dir)
        })
        .await;

        let parsed = match parsed {
            Ok(p) => p,
            Err(e) => {
                return json!({
                    "ok": false,
                    "count": 0,
                    "tracks": [],
                    "error": format!("LOCAL_LIBRARY_IMPORT_FAILED: {e}")
                });
            }
        };

        let mut next_records = if replace {
            IndexMap::new()
        } else {
            self.records.lock().map(|g| g.clone()).unwrap_or_default()
        };

        let mut failures = parsed.failures;
        let mut metadata_warnings = parsed.metadata_warnings;
        let mut old_covers_to_remove: HashSet<PathBuf> = HashSet::new();

        for rec in parsed.records {
            if let Some(prev) = next_records.get(&rec.id)
                && !prev.cover_path.is_empty()
                && prev.cover_path != rec.cover_path
            {
                old_covers_to_remove.insert(PathBuf::from(&prev.cover_path));
            }
            // Re-insert so newly imported items move to end of order matching JS.
            next_records.shift_remove(&rec.id);
            next_records.insert(rec.id.clone(), rec);
        }

        if next_records.is_empty() {
            return json!({
                "ok": false,
                "count": 0,
                "tracks": [],
                "failures": failures,
                "metadataWarnings": metadata_warnings,
                "error": "LOCAL_IMPORT_FAILED"
            });
        }

        let disk = LocalLibraryIndexDisk {
            version: LOCAL_LIBRARY_VERSION,
            updated_at: now_millis(),
            media_token: self.media_token(),
            records: next_records.values().cloned().collect(),
        };
        let json_bytes = match serde_json::to_vec(&disk) {
            Ok(b) => b,
            Err(e) => {
                return json!({
                    "ok": false,
                    "count": 0,
                    "tracks": [],
                    "error": format!("LOCAL_LIBRARY_SERIALIZE_FAILED: {e}")
                });
            }
        };
        if json_bytes.len() > MAX_LIBRARY_INDEX_BYTES {
            return json!({
                "ok": false,
                "count": 0,
                "tracks": [],
                "error": "LOCAL_LIBRARY_INDEX_TOO_LARGE"
            });
        }
        if let Err(e) = atomic_write_bytes(&self.index_path, &json_bytes) {
            return json!({
                "ok": false,
                "count": 0,
                "tracks": [],
                "error": e
            });
        }

        if let Ok(mut guard) = self.records.lock() {
            *guard = next_records;
        }
        for old_cover in old_covers_to_remove {
            let _ = std::fs::remove_file(old_cover);
        }

        let mut list = self.list_tracks();
        if let Some(obj) = list.as_object_mut() {
            obj.insert("failures".to_string(), json!(std::mem::take(&mut failures)));
            obj.insert(
                "metadataWarnings".to_string(),
                json!(std::mem::take(&mut metadata_warnings)),
            );
        }
        list
    }

    fn resolve_media_target(&self, kind: &str, id: &str, cap: &str) -> Option<(PathBuf, String)> {
        let token = self.media_token();
        if cap != token {
            return None;
        }
        let norm_id = id.trim_start_matches('/').to_ascii_lowercase();
        if norm_id.len() != 24 || !norm_id.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let guard = self.records.lock().ok()?;
        let rec = guard.get(&norm_id)?;
        match kind {
            "audio" => {
                let p = supported_audio_path(&rec.audio_path)?;
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                let mime = audio_mime_for_ext(ext)?.to_string();
                Some((p, mime))
            }
            "cover" => {
                if rec.cover_path.is_empty() {
                    return None;
                }
                let p = PathBuf::from(&rec.cover_path);
                if !is_path_inside(&self.cover_dir, &p) {
                    return None;
                }
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                let mime = if rec.cover_mime.is_empty() {
                    cover_mime_by_extension(ext)?.to_string()
                } else {
                    rec.cover_mime.clone()
                };
                Some((p, mime))
            }
            _ => None,
        }
    }

    pub async fn serve_http_media(
        &self,
        kind: &str,
        id: &str,
        cap: &str,
        is_head: bool,
        range_header: Option<&str>,
    ) -> Response {
        let Some((file_path, content_type)) = self.resolve_media_target(kind, id, cap) else {
            return simple_http_status(StatusCode::NOT_FOUND, "Not found");
        };
        serve_file_range_http(&file_path, &content_type, is_head, range_header).await
    }

    pub async fn serve_custom_scheme(
        &self,
        uri_str: &str,
        method: &str,
        range_header: Option<&str>,
    ) -> tauri::http::Response<Vec<u8>> {
        let upper = method.to_ascii_uppercase();
        if upper == "OPTIONS" {
            return tauri::http::Response::builder()
                .status(204)
                .header("Access-Control-Allow-Origin", "*")
                .header("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS")
                .header("Access-Control-Allow-Headers", "Range")
                .header("Cross-Origin-Resource-Policy", "cross-origin")
                .body(Vec::new())
                .unwrap_or_default();
        }
        if upper != "GET" && upper != "HEAD" {
            return tauri::http::Response::builder()
                .status(405)
                .header("Allow", "GET, HEAD")
                .header("X-Content-Type-Options", "nosniff")
                .body(b"Method not allowed".to_vec())
                .unwrap_or_default();
        }
        let Ok(parsed) = url::Url::parse(uri_str) else {
            return simple_scheme_status(404, b"Not found");
        };
        let kind = parsed.host_str().unwrap_or("");
        let id = percent_encoding::percent_decode_str(parsed.path().trim_start_matches('/'))
            .decode_utf8_lossy()
            .into_owned();
        let cap = parsed
            .query_pairs()
            .find(|(k, _)| k == "cap")
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default();
        let Some((file_path, content_type)) = self.resolve_media_target(kind, &id, &cap) else {
            return simple_scheme_status(404, b"Not found");
        };
        serve_file_range_scheme(&file_path, &content_type, upper == "HEAD", range_header).await
    }
}

struct ParsedBatch {
    records: Vec<LocalTrackRecord>,
    failures: Vec<Value>,
    metadata_warnings: Vec<Value>,
}

fn parse_entries_blocking(
    inputs: Vec<LocalImportInput>,
    existing: &IndexMap<String, LocalTrackRecord>,
    cover_dir: &Path,
) -> ParsedBatch {
    let mut dir_lrc_cache: HashMap<String, HashMap<String, PathBuf>> = HashMap::new();
    let mut records = Vec::new();
    let mut failures = Vec::new();
    let mut metadata_warnings = Vec::new();

    for entry in inputs {
        let audio_path = PathBuf::from(&entry.path);
        let file_name = audio_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("track")
            .to_string();
        let meta = match std::fs::metadata(&audio_path) {
            Ok(m) if m.is_file() => m,
            _ => {
                failures.push(json!({ "name": file_name, "error": "LOCAL_AUDIO_NOT_FILE" }));
                continue;
            }
        };
        let id = local_file_id(&audio_path);
        let previous = existing.get(&id);
        let size = meta.len();
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let revision = audio_revision(mtime_ms, size);
        let fallback_title = audio_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("track")
            .to_string();

        let mut title = String::new();
        let mut artist = String::new();
        let mut album = String::new();
        let mut duration = 0.0f64;
        let mut embedded_lyric = String::new();
        let mut cover_path = String::new();
        let mut cover_mime = String::new();
        let mut metadata_error = String::new();

        match Probe::open(&audio_path).and_then(|p| p.read()) {
            Ok(tagged) => {
                duration = tagged.properties().duration().as_secs_f64();
                if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                    if let Some(t) = tag.title() {
                        title = t.to_string();
                    }
                    if let Some(a) = tag.artist() {
                        artist = a.to_string();
                    }
                    if let Some(al) = tag.album() {
                        album = al.to_string();
                    }
                    if let Some(lyr) = tag.get_string(&ItemKey::Lyrics) {
                        embedded_lyric = clean_text(Some(lyr), "", MAX_LYRIC_BYTES);
                    }
                    if let Some(pic) = tag.pictures().first() {
                        let mime_str = pic
                            .mime_type()
                            .map(|m| m.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if let Some(ext) = cover_extension_by_mime(&mime_str) {
                            let data = pic.data();
                            if cover_within_budget(data, &mime_str) {
                                let digest: String =
                                    hex::encode(Sha256::digest(data)).chars().take(16).collect();
                                let target = cover_dir.join(format!("{id}-{digest}{ext}"));
                                if target.exists() || atomic_write_bytes(&target, data).is_ok() {
                                    cover_path = target.to_string_lossy().into_owned();
                                    cover_mime = mime_str;
                                }
                            } else {
                                if let Some(prev) = previous {
                                    cover_path = prev.cover_path.clone();
                                    cover_mime = prev.cover_mime.clone();
                                }
                                metadata_warnings.push(json!({
                                    "name": file_name,
                                    "error": "LOCAL_COVER_REJECTED_BY_BUDGET"
                                }));
                            }
                        }
                    }
                }
            }
            Err(e) => {
                metadata_error = format!("{e}").chars().take(500).collect();
                metadata_warnings.push(json!({ "name": file_name, "error": metadata_error }));
                if let Some(prev) = previous {
                    cover_path = prev.cover_path.clone();
                    cover_mime = prev.cover_mime.clone();
                    duration = prev.duration;
                }
            }
        }

        // Sidecar .lrc lookup
        let mut lyric = String::new();
        let mut lyric_source = String::new();
        if let Some(parent) = audio_path.parent() {
            let dir_key = normalized_path_identity(parent);
            let lrc_map = dir_lrc_cache.entry(dir_key).or_insert_with(|| {
                let mut map = HashMap::new();
                if let Ok(read_dir) = std::fs::read_dir(parent) {
                    for ent in read_dir.flatten() {
                        let p = ent.path();
                        if p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
                            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                        {
                            map.insert(stem.to_ascii_lowercase(), p);
                        }
                    }
                }
                map
            });
            if let Some(lrc_path) = lrc_map.get(&fallback_title.to_ascii_lowercase())
                && let Ok(lrc_meta) = std::fs::metadata(lrc_path)
                && lrc_meta.is_file()
                && lrc_meta.len() > 0
                && lrc_meta.len() as usize <= MAX_LYRIC_BYTES
                && let Ok(bytes) = std::fs::read(lrc_path)
            {
                let decoded = decode_lyric_buffer(&bytes);
                if !decoded.is_empty() {
                    lyric = decoded.chars().take(MAX_LYRIC_BYTES).collect();
                    lyric_source = "sidecar".to_string();
                }
            }
        }
        if lyric.is_empty() && !embedded_lyric.is_empty() {
            lyric = embedded_lyric;
            lyric_source = "embedded".to_string();
        }
        if lyric.is_empty()
            && !metadata_error.is_empty()
            && let Some(prev) = previous
            && !prev.lyric.is_empty()
        {
            lyric = prev.lyric.clone();
            lyric_source = prev.lyric_source.clone();
        }

        let fallback_album = Path::new(&entry.relative_path)
            .parent()
            .and_then(|p| p.to_str())
            .filter(|s| !s.is_empty() && *s != ".")
            .map(|s| s.replace(['/', '\\'], " / "))
            .unwrap_or_default();

        let prev_name = previous.map(|p| p.name.as_str()).unwrap_or(&fallback_title);
        let prev_artist = previous.map(|p| p.artist.as_str()).unwrap_or("Nhạc cục bộ");
        let prev_album = previous
            .map(|p| p.album.as_str())
            .unwrap_or(&fallback_album);

        records.push(LocalTrackRecord {
            id,
            audio_path: entry.path,
            relative_path: if entry.relative_path.is_empty() {
                file_name
            } else {
                entry.relative_path
            },
            name: clean_text(
                Some(&title),
                if metadata_error.is_empty() {
                    &fallback_title
                } else {
                    prev_name
                },
                1000,
            ),
            artist: clean_text(
                Some(&artist),
                if metadata_error.is_empty() {
                    "Nhạc cục bộ"
                } else {
                    prev_artist
                },
                1000,
            ),
            album: clean_text(
                Some(&album),
                if metadata_error.is_empty() {
                    &fallback_album
                } else {
                    prev_album
                },
                1000,
            ),
            duration: if duration.is_finite() && duration > 0.0 {
                duration
            } else {
                0.0
            },
            size,
            mtime_ms,
            revision,
            cover_path,
            cover_mime,
            lyric,
            lyric_source,
            imported_at: now_millis(),
        });
    }

    ParsedBatch {
        records,
        failures,
        metadata_warnings,
    }
}

fn simple_http_status(status: StatusCode, msg: &'static str) -> Response {
    let mut resp = Response::new(Body::from(msg));
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp
}

fn simple_scheme_status(status: u16, msg: &[u8]) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("X-Content-Type-Options", "nosniff")
        .header("Access-Control-Allow-Origin", "*")
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        .body(msg.to_vec())
        .unwrap_or_default()
}

pub async fn serve_file_range_http(
    file_path: &Path,
    content_type: &str,
    is_head: bool,
    range_header: Option<&str>,
) -> Response {
    let Ok(meta) = tokio::fs::metadata(file_path).await else {
        return simple_http_status(StatusCode::NOT_FOUND, "Not found");
    };
    if !meta.is_file() {
        return simple_http_status(StatusCode::NOT_FOUND, "Not found");
    }
    let size = meta.len();
    let range = range_header.and_then(|h| parse_byte_range(h, size));
    if matches!(range, Some(ByteRangeResult::Invalid)) {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
        if let Ok(val) = HeaderValue::from_str(&format!("bytes */{size}")) {
            resp.headers_mut().insert(header::CONTENT_RANGE, val);
        }
        resp.headers_mut().insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        return resp;
    }

    let (start, end, is_partial) = match range {
        Some(ByteRangeResult::Valid { start, end }) => (start, end, true),
        _ => (0, size.saturating_sub(1), false),
    };
    let len = if size == 0 { 0 } else { end - start + 1 };

    let body = if is_head || size == 0 {
        Body::empty()
    } else {
        let Ok(mut file) = tokio::fs::File::open(file_path).await else {
            return simple_http_status(StatusCode::NOT_FOUND, "Not found");
        };
        if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
            return simple_http_status(StatusCode::INTERNAL_SERVER_ERROR, "Read error");
        }
        let mut buf = vec![0u8; len as usize];
        if file.read_exact(&mut buf).await.is_err() {
            return simple_http_status(StatusCode::INTERNAL_SERVER_ERROR, "Read error");
        }
        Body::from(buf)
    };

    let mut resp = Response::new(body);
    *resp.status_mut() = if is_partial {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(content_type) {
        h.insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = HeaderValue::from_str(&len.to_string()) {
        h.insert(header::CONTENT_LENGTH, v);
    }
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    h.insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if is_partial && let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")) {
        h.insert(header::CONTENT_RANGE, v);
    }
    resp
}

pub async fn serve_file_range_scheme(
    file_path: &Path,
    content_type: &str,
    is_head: bool,
    range_header: Option<&str>,
) -> tauri::http::Response<Vec<u8>> {
    let Ok(meta) = tokio::fs::metadata(file_path).await else {
        return simple_scheme_status(404, b"Not found");
    };
    if !meta.is_file() {
        return simple_scheme_status(404, b"Not found");
    }
    let size = meta.len();
    let range = range_header.and_then(|h| parse_byte_range(h, size));
    if matches!(range, Some(ByteRangeResult::Invalid)) {
        return tauri::http::Response::builder()
            .status(416)
            .header("Content-Range", format!("bytes */{size}"))
            .header("X-Content-Type-Options", "nosniff")
            .header("Access-Control-Allow-Origin", "*")
            .body(Vec::new())
            .unwrap_or_default();
    }

    let (start, end, is_partial) = match range {
        Some(ByteRangeResult::Valid { start, end }) => (start, end, true),
        _ => (0, size.saturating_sub(1), false),
    };
    let len = if size == 0 { 0 } else { end - start + 1 };

    let bytes = if is_head || size == 0 {
        Vec::new()
    } else {
        let Ok(mut file) = tokio::fs::File::open(file_path).await else {
            return simple_scheme_status(404, b"Not found");
        };
        if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
            return simple_scheme_status(500, b"Read error");
        }
        let mut buf = vec![0u8; len as usize];
        if file.read_exact(&mut buf).await.is_err() {
            return simple_scheme_status(500, b"Read error");
        }
        buf
    };

    let mut builder = tauri::http::Response::builder()
        .status(if is_partial { 206 } else { 200 })
        .header("Content-Type", content_type)
        .header("Content-Length", len.to_string())
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "private, max-age=300")
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        .header("Access-Control-Allow-Origin", "*")
        .header("X-Content-Type-Options", "nosniff");
    if is_partial {
        builder = builder.header("Content-Range", format!("bytes {start}-{end}/{size}"));
    }
    builder.body(bytes).unwrap_or_default()
}

#[tauri::command]
pub fn mineradio_local_library_list(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "count": 0, "tracks": [], "error": "UNTRUSTED_SENDER" });
    }
    state.local_library.list_tracks()
}

#[tauri::command]
pub fn mineradio_local_library_lyric(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    local_file_id: String,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "lyric": "", "lyricSource": "", "error": "UNTRUSTED_SENDER" });
    }
    state.local_library.lyric_for_track(&local_file_id)
}

#[tauri::command]
pub fn mineradio_local_library_authorize(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Value {
    if !state.is_trusted_main_window(&window) {
        return json!({ "ok": false, "count": 0, "error": "UNTRUSTED_SENDER" });
    }
    let files = payload
        .as_ref()
        .and_then(|p| p.get("files"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    state.local_library.authorize_files(window.label(), &files)
}

#[tauri::command]
pub async fn mineradio_local_library_import(
    window: WebviewWindow,
    state: State<'_, Arc<DesktopState>>,
    payload: Option<Value>,
) -> Result<Value, String> {
    if !state.is_trusted_main_window(&window) {
        return Ok(json!({ "ok": false, "count": 0, "tracks": [], "error": "UNTRUSTED_SENDER" }));
    }
    let token = payload
        .as_ref()
        .and_then(|p| p.get("token"))
        .and_then(Value::as_str)
        .unwrap_or("");
    Ok(state
        .local_library
        .import_with_token(window.label(), token)
        .await)
}
