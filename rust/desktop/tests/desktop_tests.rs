use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use mineradio_desktop::hotkeys_oauth::{collect_memory_snapshot, normalize_accelerator};
use mineradio_desktop::local_music::{
    ByteRangeResult, LocalImportInput, LocalMusicLibrary, cover_within_budget, decode_lyric_buffer,
    embedded_image_dimensions, local_file_id, parse_byte_range,
};
use mineradio_desktop::playlists_cache::{BuiltInPlaylistLibrary, sanitize_track};
use mineradio_desktop::state::{
    atomic_write_bytes, normalize_cache_settings, read_current_fx_autosave_file,
    write_cache_settings, write_current_fx_autosave_file,
};
use mineradio_desktop::wallpaper::{
    WallpaperEngineLibrary, analyze_scene_properties, opaque_id, validate_scene_package_file,
};
use mineradio_desktop::window_manager::build_bridge_script;

fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("mineradio-desktop-test-{prefix}-{nanos}"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[tokio::test]
async fn built_in_playlist_crud_pagination_and_reorder() {
    let dir = temp_dir("playlists");
    let lib = BuiltInPlaylistLibrary::new(&dir);

    let created = lib.create("Chill Mix").await;
    assert_eq!(created.get("ok").and_then(Value::as_bool), Some(true));
    assert_eq!(created.get("count").and_then(Value::as_u64), Some(1));
    let id = created
        .get("playlist")
        .and_then(|p| p.get("id"))
        .and_then(Value::as_str)
        .expect("playlist id")
        .to_string();

    let t1 = json!({
        "provider": "ytmusic",
        "videoId": "abc123",
        "name": "Track One",
        "artist": "Artist A"
    });
    let t2 = json!({
        "provider": "soundcloud",
        "id": "sc999",
        "permalink": "https://soundcloud.com/a/b",
        "name": "Track Two",
        "artist": "Artist B"
    });
    let add1 = lib.add_track(&id, &t1).await;
    assert_eq!(add1.get("added").and_then(Value::as_bool), Some(true));

    let dup = lib.add_track(&id, &t1).await;
    assert_eq!(dup.get("duplicate").and_then(Value::as_bool), Some(true));

    let add2 = lib.add_track(&id, &t2).await;
    assert_eq!(add2.get("added").and_then(Value::as_bool), Some(true));

    let page = lib.page(&id, 0, 1);
    assert_eq!(page.get("total").and_then(Value::as_u64), Some(2));
    assert_eq!(page.get("hasMore").and_then(Value::as_bool), Some(true));

    let reordered = lib.reorder_track(&id, 1.0, 0.0).await;
    assert_eq!(reordered.get("ok").and_then(Value::as_bool), Some(true));
    let page2 = lib.page(&id, 0, 10);
    let first_name = page2["tracks"][0]["name"].as_str().unwrap_or("");
    assert_eq!(first_name, "Track Two");

    let renamed = lib.rename(&id, "Renamed Mix").await;
    assert_eq!(renamed["playlist"]["name"].as_str(), Some("Renamed Mix"));

    let removed = lib.remove_track(&id, 0.0).await;
    assert_eq!(removed.get("removedIndex").and_then(Value::as_u64), Some(0));

    let deleted = lib.delete(&id).await;
    assert_eq!(deleted["removedId"].as_str(), Some(id.as_str()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sanitize_track_rejects_unsupported_provider_and_proto_keys() {
    assert!(sanitize_track(&json!({ "provider": "unknown", "id": "1" })).is_none());
    let valid = sanitize_track(&json!({
        "provider": "spotify",
        "spotifyId": "sp123",
        "name": "Song",
        "__proto__": { "polluted": true }
    }))
    .expect("valid track");
    assert_eq!(
        valid.get("builtInIdentity").and_then(Value::as_str),
        Some("spotify:sp123")
    );
    assert!(!valid.contains_key("__proto__"));
}

#[test]
fn fx_autosave_and_cache_settings_roundtrip() {
    let dir = temp_dir("fx-cache");
    assert!(read_current_fx_autosave_file(&dir).is_none());
    let err = write_current_fx_autosave_file(&dir, &json!([1, 2, 3]));
    assert_eq!(err.get("ok").and_then(Value::as_bool), Some(false));

    let ok = write_current_fx_autosave_file(&dir, &json!({ "preset": "neon", "gain": 1.25 }));
    assert_eq!(ok.get("ok").and_then(Value::as_bool), Some(true));
    let loaded = read_current_fx_autosave_file(&dir).expect("fx autosave present");
    assert_eq!(loaded.get("preset").and_then(Value::as_str), Some("neon"));

    let cache_dir = dir.join("custom-cache");
    let saved = write_cache_settings(&dir, &cache_dir.to_string_lossy()).expect("save cache");
    assert!(saved.lyrics_path.ends_with("lyrics"));
    let normalized = normalize_cache_settings(None, &dir);
    assert!(!normalized.root_path.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn local_music_library_import_sidecar_and_range() {
    let dir = temp_dir("local-music");
    let audio_dir = dir.join("audio");
    std::fs::create_dir_all(&audio_dir).expect("audio dir");
    let mp3_path = audio_dir.join("hello-world.mp3");
    std::fs::write(
        &mp3_path,
        b"ID3\x03\x00\x00\x00\x00\x00\x00dummy-audio-bytes",
    )
    .expect("mp3");
    let lrc_path = audio_dir.join("hello-world.lrc");
    let mut lrc_bytes = vec![0xefu8, 0xbb, 0xbf];
    lrc_bytes.extend_from_slice(b"[00:01.00]Hello Mineradio");
    std::fs::write(&lrc_path, &lrc_bytes).expect("lrc");

    let lib = LocalMusicLibrary::new(&dir);
    let res = lib
        .import_files(
            vec![LocalImportInput {
                path: mp3_path.to_string_lossy().into_owned(),
                relative_path: "album/hello-world.mp3".to_string(),
            }],
            false,
        )
        .await;
    assert_eq!(res.get("ok").and_then(Value::as_bool), Some(true));
    assert_eq!(res.get("count").and_then(Value::as_u64), Some(1));
    let track_id = res["tracks"][0]["localFileId"]
        .as_str()
        .expect("localFileId")
        .to_string();
    assert_eq!(track_id, local_file_id(&mp3_path));

    let lyric = lib.lyric_for_track(&track_id);
    assert_eq!(lyric.get("ok").and_then(Value::as_bool), Some(true));
    assert_eq!(
        lyric.get("lyricSource").and_then(Value::as_str),
        Some("sidecar")
    );
    assert!(
        lyric
            .get("lyric")
            .and_then(Value::as_str)
            .unwrap_or("")
            .contains("Hello Mineradio")
    );

    assert_eq!(
        parse_byte_range("bytes=0-4", 100),
        Some(ByteRangeResult::Valid { start: 0, end: 4 })
    );
    assert_eq!(
        parse_byte_range("bytes=-10", 100),
        Some(ByteRangeResult::Valid { start: 90, end: 99 })
    );
    assert_eq!(
        parse_byte_range("bytes=200-300", 100),
        Some(ByteRangeResult::Invalid)
    );

    let png_header = [
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0,
        0, 64, 0, 0, 0, 64,
    ];
    assert_eq!(
        embedded_image_dimensions(&png_header, "image/png"),
        Some((64, 64))
    );
    assert!(cover_within_budget(&png_header, "image/png"));
    assert_eq!(decode_lyric_buffer(&lrc_bytes), "[00:01.00]Hello Mineradio");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wallpaper_engine_scanner_and_scene_analysis() {
    let dir = temp_dir("we-scan");
    let proj_video = dir.join("my_video_wall");
    std::fs::create_dir_all(&proj_video).expect("proj_video");
    std::fs::write(
        proj_video.join("project.json"),
        r#"{"title":"Neon City","type":"video","file":"loop.mp4","preview":"preview.png","workshopid":"123456789"}"#,
    )
    .expect("project.json");
    std::fs::write(proj_video.join("loop.mp4"), b"ftypmp42").expect("mp4");
    std::fs::write(proj_video.join("preview.png"), b"\x89PNG\r\n\x1a\n").expect("png");

    let proj_scene = dir.join("my_scene_wall");
    std::fs::create_dir_all(&proj_scene).expect("proj_scene");
    std::fs::write(
        proj_scene.join("project.json"),
        r#"{"title":"Audio Scene","type":"scene","file":"scene.pkg","general":{"properties":{"music_volume":{"type":"slider","text":"Music Volume","value":80,"min":0,"max":100},"visualizer_bars":{"type":"bool","text":"Visualizer Bars","value":true}}}}"#,
    )
    .expect("scene project.json");
    std::fs::write(proj_scene.join("scene.pkg"), b"PKGV0018xxxx").expect("scene.pkg");

    assert!(validate_scene_package_file(&proj_scene.join("scene.pkg")));

    let lib = WallpaperEngineLibrary::with_options(&dir, false);
    let snap = lib.add_manual_root(&dir).await.expect("add manual root");
    assert_eq!(snap.get("ok").and_then(Value::as_bool), Some(true));
    assert_eq!(snap.get("count").and_then(Value::as_u64), Some(2));
    assert_eq!(snap.get("dynamicCount").and_then(Value::as_u64), Some(1));
    assert_eq!(
        snap.get("enginePlayableCount").and_then(Value::as_u64),
        Some(1)
    );

    let scene_id = opaque_id(&proj_scene);
    let details = lib
        .get_project_details(&scene_id)
        .await
        .expect("project details");
    assert_eq!(
        details.get("audioPropertyCount").and_then(Value::as_u64),
        Some(1)
    );
    assert_eq!(
        details
            .get("mutedAudioPropertyCount")
            .and_then(Value::as_u64),
        Some(1)
    );

    let analysis = analyze_scene_properties(&json!({
        "general": {
            "properties": {
                "dbvolume": { "type": "slider", "text": "dB Volume", "value": -12, "min": -60, "max": 0 },
                "muteaudio": { "type": "bool", "text": "Mute Audio", "value": false }
            }
        }
    }));
    assert_eq!(
        analysis.mute_properties.get("dbvolume"),
        Some(&json!(-60.0))
    );
    assert_eq!(
        analysis.mute_properties.get("muteaudio"),
        Some(&json!(true))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn capabilities_config_and_bridge_parity() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cap_raw = std::fs::read_to_string(manifest_dir.join("capabilities").join("default.json"))
        .expect("capabilities/default.json");
    let cap: Value = serde_json::from_str(&cap_raw).expect("valid capabilities json");
    let urls = cap["remote"]["urls"].as_array().expect("remote urls");
    assert!(
        urls.iter()
            .any(|u| u.as_str() == Some("http://127.0.0.1:*/*"))
    );

    let conf_raw =
        std::fs::read_to_string(manifest_dir.join("tauri.conf.json")).expect("tauri.conf.json");
    let conf: Value = serde_json::from_str(&conf_raw).expect("valid tauri.conf.json");
    assert_eq!(conf["version"].as_str(), Some("4.0.0"));
    assert_eq!(
        conf["identifier"].as_str(),
        Some("com.khanhle1306uet.mineradio.global")
    );

    for icon_name in [
        "32x32.png",
        "128x128.png",
        "128x128@2x.png",
        "icon.png",
        "icon.ico",
        "icon.icns",
    ] {
        let p = manifest_dir.join("icons").join(icon_name);
        let meta = std::fs::metadata(&p).expect("icon exists");
        assert!(meta.len() > 0, "icon {icon_name} is empty");
    }

    let bridge_main = build_bridge_script(12345, 54321, "tok", "main", Some(&json!({ "a": 1 })));
    for member in [
        "isDesktop: true",
        "readCurrentFxAutosaveSync",
        "saveCurrentFxAutosaveSync",
        "importLocalMusicFiles",
        "listBuiltInPlaylists",
        "openSpotifyMusicLogin",
        "configureGlobalHotkeys",
        "setDesktopLyricsEnabled",
        "setWallpaperMode",
        "listWallpaperEngineProjects",
        "getMemorySnapshot",
    ] {
        assert!(bridge_main.contains(member), "main bridge missing {member}");
    }

    let bridge_overlay = build_bridge_script(12345, 54321, "tok", "desktop-lyrics", None);
    for member in [
        "onLyricsState",
        "onWallpaperState",
        "setLyricsDrag",
        "setLyricsPointerCapture",
        "setLyricsHotBounds",
        "setLyricsLockState",
        "moveLyricsBy",
        "closeLyrics",
    ] {
        assert!(
            bridge_overlay.contains(member),
            "overlay bridge missing {member}"
        );
    }

    assert_eq!(
        normalize_accelerator("CommandOrControl+Shift+Plus"),
        "CmdOrCtrl+Shift+Equal"
    );
    let mem = collect_memory_snapshot();
    assert!(mem.get("totalBytes").and_then(Value::as_u64).unwrap_or(0) > 0);

    let tmp_atomic = temp_dir("atomic");
    let target = tmp_atomic.join("sample.txt");
    atomic_write_bytes(&target, b"hello").expect("atomic write");
    assert_eq!(std::fs::read(&target).expect("read"), b"hello");
    let _ = std::fs::remove_dir_all(&tmp_atomic);
}
