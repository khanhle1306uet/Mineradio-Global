//! Comprehensive unit tests for `rust/app` backend modules.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::beatmap_cache::{beat_cache_root_info, read_beatmap_cache, write_beatmap_cache};
use crate::bundle::get_index_module_bundle;
use crate::hls::{
    build_hls_ffmpeg_args, get_cached_hls_audio, is_hls_stream_request,
    rewrite_hls_manifest_for_proxy, rewrite_hls_manifest_for_session, send_audio_buffer,
    set_cached_hls_audio,
};
use crate::http_util::{
    format_lyric_contract, interleave_unique_tracks, js_math_round, parse_provider_prefixed_id,
    slice_items, utf16_slice_prefix,
};
use crate::listen_sync::{
    handle_listen_total, handle_platform_listen_report, normalize_listen_report_provider,
};
use crate::ssrf::{
    audio_content_type_for_url, audio_proxy_headers_for, cover_proxy_headers_for,
    is_private_ipv4_octets, is_private_or_local_ip, is_safe_public_http_url,
};
use crate::state::{AppState, HlsProxySession, ServerConfig};
use crate::static_files::{mime_type_for_path, serve_static_request};
use crate::weather::{
    WeatherParams, build_weather_mood, diversify_weather_songs, fallback_weather_for_radio,
    is_low_signal_weather_song, open_meteo_weather_label, weather_radio_seed_queries,
};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn under_manifest_target(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("{prefix}-{}-{nanos}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn test_config_with_temp(temp: &Path) -> ServerConfig {
    let mut cfg = ServerConfig::from_env();
    cfg.beatmap_cache_dir = temp.join("beatmaps");
    cfg.cuefield_feedback_file = temp.join("cuefield-feedback.jsonl");
    cfg.listen_sync_file = temp.join("listen-sync-journal.json");
    cfg
}

#[test]
fn ssrf_blocks_private_and_local_targets() {
    assert!(is_private_ipv4_octets(127, 0));
    assert!(is_private_ipv4_octets(10, 1));
    assert!(is_private_ipv4_octets(169, 254));
    assert!(is_private_ipv4_octets(172, 16));
    assert!(is_private_ipv4_octets(192, 168));
    assert!(is_private_ipv4_octets(100, 64));
    assert!(!is_private_ipv4_octets(8, 8));

    assert!(is_private_or_local_ip(IpAddr::V4(Ipv4Addr::new(
        127, 0, 0, 1
    ))));
    assert!(!is_private_or_local_ip(IpAddr::V4(Ipv4Addr::new(
        1, 1, 1, 1
    ))));
    assert!(is_private_or_local_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    assert!(is_private_or_local_ip(IpAddr::V6(
        "::ffff:127.0.0.1".parse().expect("valid ipv6")
    )));
    assert!(is_private_or_local_ip(IpAddr::V6(
        "fc00::1".parse().expect("valid ipv6")
    )));
    assert!(is_private_or_local_ip(IpAddr::V6(
        "fe80::1".parse().expect("valid ipv6")
    )));

    assert!(!is_safe_public_http_url(""));
    assert!(!is_safe_public_http_url("file:///etc/passwd"));
    assert!(!is_safe_public_http_url(
        "http://user:pass@example.com/a.mp3"
    ));
    assert!(!is_safe_public_http_url("http://localhost:3000/test"));
    assert!(!is_safe_public_http_url("http://box.local/test"));
    assert!(!is_safe_public_http_url("http://127.0.0.1/test.png"));
    assert!(!is_safe_public_http_url("http://169.254.169.254/latest"));
    assert!(!is_safe_public_http_url("http://[::1]/test"));
    assert!(!is_safe_public_http_url("http://[::ffff:10.0.0.1]/test"));
    assert!(is_safe_public_http_url("https://cdn.example.com/track.mp3"));
}

#[test]
fn ssrf_headers_and_content_types_match_contract() {
    let nct_hdrs = cover_proxy_headers_for("https://avatar.nhaccuatui.com/cover.jpg");
    assert_eq!(
        nct_hdrs
            .get(reqwest::header::REFERER)
            .and_then(|v| v.to_str().ok()),
        Some("https://www.nhaccuatui.com/")
    );
    let sc_hdrs =
        audio_proxy_headers_for("https://cf-hls-media.sndcdn.com/seg.mp3", "bytes=0-1023");
    assert_eq!(
        sc_hdrs
            .get(reqwest::header::REFERER)
            .and_then(|v| v.to_str().ok()),
        Some("https://soundcloud.com/")
    );
    assert_eq!(
        sc_hdrs
            .get(reqwest::header::RANGE)
            .and_then(|v| v.to_str().ok()),
        Some("bytes=0-1023")
    );
    assert_eq!(
        audio_content_type_for_url("https://cdn.example.com/a.flac", "application/octet-stream"),
        "audio/flac"
    );
    assert_eq!(
        audio_content_type_for_url("https://cdn.example.com/stream", ""),
        "audio/mpeg"
    );
}

#[test]
fn http_util_parity_helpers() {
    assert_eq!(js_math_round(2.5), 3.0);
    assert_eq!(js_math_round(-2.5), -2.0);
    assert_eq!(js_math_round(-0.5), 0.0);

    // Surrogate-pair emoji consumes 2 UTF-16 code units; max_units=2 stops right after "ab" or 1 emoji.
    assert_eq!(utf16_slice_prefix("a🎵b", 2), "a");
    assert_eq!(utf16_slice_prefix("a🎵b", 3), "a🎵");

    assert_eq!(
        parse_provider_prefixed_id("ytmusic:abc123", ""),
        ("ytmusic".to_string(), "abc123".to_string())
    );
    assert_eq!(
        parse_provider_prefixed_id("raw_id", "deezer"),
        ("deezer".to_string(), "raw_id".to_string())
    );

    let lyric = format_lyric_contract(&json!({
        "lrc": "[00:01.00] hello",
        "plainLyrics": "hello",
        "synced": true,
        "source": "lrclib"
    }));
    assert_eq!(
        lyric.get("lyric").and_then(|v| v.as_str()),
        Some("[00:01.00] hello")
    );
    assert_eq!(lyric.get("klyric").and_then(|v| v.as_str()), Some(""));
    assert_eq!(lyric.get("synced").and_then(|v| v.as_bool()), Some(true));

    let paged = slice_items(vec![json!(1), json!(2), json!(3)], 1, 1);
    assert_eq!(paged.total, 3);
    assert_eq!(paged.items, vec![json!(2)]);
    assert!(paged.has_more);

    let interleaved = interleave_unique_tracks(
        vec![
            vec![
                json!({ "id": "1", "provider": "ytmusic" }),
                json!({ "id": "2", "provider": "ytmusic" }),
            ],
            vec![
                json!({ "id": "1", "provider": "ytmusic" }),
                json!({ "id": "3", "provider": "nct" }),
            ],
        ],
        5,
    );
    assert_eq!(interleaved.len(), 3);
}

#[test]
fn listen_sync_report_validation_dedup_and_total() {
    assert_eq!(normalize_listen_report_provider(" YTMUSIC "), "ytmusic");
    assert_eq!(normalize_listen_report_provider("unknown"), "");

    let tmp = TempDirGuard::under_manifest_target("test-listen");
    let state = AppState::build(test_config_with_temp(&tmp.0)).expect("AppState");

    let short = handle_platform_listen_report(
        &state,
        &json!({
            "provider": "ytmusic",
            "sessionId": "sess-short",
            "listenMs": 10000,
            "durationMs": 200000,
            "song": { "id": "vid1" }
        }),
    );
    assert_eq!(short.get("accepted").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(
        short.get("reason").and_then(|v| v.as_str()),
        Some("LISTEN_REPORT_NOT_ELIGIBLE")
    );

    let ok_res = handle_platform_listen_report(
        &state,
        &json!({
            "provider": "ytmusic",
            "sessionId": "session-001",
            "listenMs": 60000,
            "durationMs": 180000,
            "song": { "id": "vid1" }
        }),
    );
    assert_eq!(ok_res.get("accepted").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        ok_res.get("localRecorded").and_then(|v| v.as_bool()),
        Some(true)
    );

    let dup_res = handle_platform_listen_report(
        &state,
        &json!({
            "provider": "ytmusic",
            "sessionId": "session-001",
            "listenMs": 70000,
            "durationMs": 180000,
            "song": { "id": "vid1" }
        }),
    );
    assert_eq!(
        dup_res.get("duplicate").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        dup_res.get("listenMs").and_then(|v| v.as_u64()),
        Some(60000)
    );

    let totals = handle_listen_total(&state, "ytmusic");
    assert_eq!(totals.get("totalEntries").and_then(|v| v.as_u64()), Some(1));
    assert_eq!(
        totals.get("totalListenMs").and_then(|v| v.as_u64()),
        Some(60000)
    );
    assert!(tmp.0.join("listen-sync-journal.json").exists());
}

#[test]
fn beatmap_cache_policy_and_roundtrip() {
    let tmp = TempDirGuard::under_manifest_target("test-beatmap");
    let info = beat_cache_root_info(&tmp.0);
    assert!(info.allowed);
    assert!(info.available);
    let cache_dir = tmp.0.join("beatmaps");

    let wrote = write_beatmap_cache(
        &cache_dir,
        &json!({
            "key": "song-key-1",
            "provider": "ytmusic",
            "title": "Demo",
            "artist": "Artist",
            "map": { "bpm": 124, "beats": [0.5, 1.0] }
        }),
    )
    .expect("write beatmap cache");
    assert_eq!(wrote.get("ok").and_then(|v| v.as_bool()), Some(true));

    let hit = read_beatmap_cache(&cache_dir, "song-key-1")
        .expect("read ok")
        .expect("cache hit");
    assert_eq!(hit.get("key").and_then(|v| v.as_str()), Some("song-key-1"));
    assert!(
        read_beatmap_cache(&cache_dir, "missing-key")
            .expect("ok")
            .is_none()
    );
}

#[tokio::test]
async fn static_files_and_bundle_serving() {
    let tmp = TempDirGuard::under_manifest_target("test-static");
    let pub_dir = tmp.0.join("public");
    let js_dir = pub_dir.join("js");
    std::fs::create_dir_all(&js_dir).expect("create test js dir");
    std::fs::write(pub_dir.join("index.html"), "<!doctype html><html></html>")
        .expect("write index.html");
    std::fs::write(
        js_dir.join("index-loader.js"),
        "const modulePaths = ['js/app.js'];",
    )
    .expect("write index-loader.js");
    std::fs::write(js_dir.join("app.js"), "console.log('mineradio');").expect("write app.js");
    std::fs::write(tmp.0.join("package.json"), r#"{"name":"mineradio"}"#).expect("write pkg");

    let mut cfg = test_config_with_temp(&tmp.0);
    cfg.root_dir = tmp.0.clone();
    cfg.public_dir = pub_dir;
    let state = AppState::build(cfg).expect("AppState");

    assert_eq!(
        mime_type_for_path(Path::new("a.css")),
        "text/css; charset=utf-8"
    );
    assert_eq!(mime_type_for_path(Path::new("a.ico")), "image/x-icon");

    let index_resp = serve_static_request(&state, "/").await;
    assert_eq!(index_resp.status(), StatusCode::OK);

    let traversal_resp = serve_static_request(&state, "/../package.json").await;
    assert_eq!(traversal_resp.status(), StatusCode::FORBIDDEN);

    let missing_resp = serve_static_request(&state, "/api/nonexistent-route").await;
    assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

    let bundle_1 = get_index_module_bundle(&state).await.expect("bundle 1");
    assert!(!bundle_1.bytes.is_empty());
    assert!(bundle_1.etag.starts_with('"') && bundle_1.etag.ends_with('"'));
    let bundle_2 = get_index_module_bundle(&state).await.expect("bundle 2");
    assert_eq!(bundle_1.etag, bundle_2.etag);
}

#[tokio::test]
async fn hls_manifest_rewrite_range_and_lru_cache() {
    assert!(is_hls_stream_request(
        "https://cdn.example.com/live/index.m3u8?t=1",
        ""
    ));
    assert!(is_hls_stream_request(
        "https://cdn.example.com/audio",
        "hls"
    ));
    assert!(!is_hls_stream_request(
        "https://cdn.example.com/audio.mp3",
        ""
    ));

    let args = build_hls_ffmpeg_args("http://127.0.0.1:9999/hls/t/0.m3u8");
    assert!(args.contains(&"libmp3lame".to_string()));
    assert!(args.contains(&"pipe:1".to_string()));
    assert!(args.contains(&"-allowed_extensions".to_string()));
    assert!(args.contains(&"ALL".to_string()));
    assert!(args.contains(&"http,tcp,crypto,data".to_string()));

    let manifest = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\nseg0.ts\n";
    let rewritten = rewrite_hls_manifest_for_proxy(
        manifest,
        "https://cdn.example.com/hls/master.m3u8",
        "http://127.0.0.1:5000",
        "tok",
    )
    .expect("rewrite valid manifest");
    assert!(rewritten.contains("http://127.0.0.1:5000/hls?token=tok&u="));

    let sc_session = Arc::new(std::sync::Mutex::new(HlsProxySession::default()));
    let sc_manifest = "#EXTM3U\n#EXT-X-MAP:URI=\"https://playback.media-streaming.soundcloud.cloud/abc/init.mp4?expires=999&Key-Pair-Id=K1\"\nhttps://playback.media-streaming.soundcloud.cloud/abc/data000.m4s?expires=999&Key-Pair-Id=K1\n";
    let sc_rewritten = rewrite_hls_manifest_for_session(
        sc_manifest,
        "https://playback.media-streaming.soundcloud.cloud/abc/playlist.m3u8",
        "http://127.0.0.1:5000",
        "tok",
        &sc_session,
    )
    .expect("rewrite SoundCloud fMP4 manifest");
    assert!(sc_rewritten.contains("URI=\"http://127.0.0.1:5000/hls/tok/0.mp4\""));
    assert!(sc_rewritten.contains("http://127.0.0.1:5000/hls/tok/1.m4s"));
    assert!(!sc_rewritten.contains("Key-Pair-Id"));
    {
        let guard = sc_session.lock().expect("lock session");
        assert_eq!(
            guard.url_map.get("0.mp4").map(String::as_str),
            Some(
                "https://playback.media-streaming.soundcloud.cloud/abc/init.mp4?expires=999&Key-Pair-Id=K1"
            )
        );
        assert_eq!(
            guard.url_map.get("1.m4s").map(String::as_str),
            Some(
                "https://playback.media-streaming.soundcloud.cloud/abc/data000.m4s?expires=999&Key-Pair-Id=K1"
            )
        );
    }

    let unsafe_manifest = "#EXTM3U\nhttp://127.0.0.1/secret.ts\n";
    let err = rewrite_hls_manifest_for_proxy(
        unsafe_manifest,
        "https://cdn.example.com/hls/master.m3u8",
        "http://127.0.0.1:5000",
        "tok",
    )
    .expect_err("must block loopback segment");
    assert_eq!(err.code, "SSRF_BLOCKED");

    let err_sess = rewrite_hls_manifest_for_session(
        unsafe_manifest,
        "https://cdn.example.com/hls/master.m3u8",
        "http://127.0.0.1:5000",
        "tok",
        &sc_session,
    )
    .expect_err("must block loopback segment in session");
    assert_eq!(err_sess.code, "SSRF_BLOCKED");

    let payload = bytes::Bytes::from_static(b"0123456789");
    let full = send_audio_buffer(payload.clone(), "audio/mpeg", None);
    assert_eq!(full.status(), StatusCode::OK);
    let partial = send_audio_buffer(payload.clone(), "audio/mpeg", Some("bytes=2-4"));
    assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
    let suffix = send_audio_buffer(payload.clone(), "audio/mpeg", Some("bytes=-3"));
    assert_eq!(suffix.status(), StatusCode::PARTIAL_CONTENT);
    let oob = send_audio_buffer(payload, "audio/mpeg", Some("bytes=50-60"));
    assert_eq!(oob.status(), StatusCode::RANGE_NOT_SATISFIABLE);

    let tmp = TempDirGuard::under_manifest_target("test-hls-cache");
    let state = AppState::build(test_config_with_temp(&tmp.0)).expect("AppState");
    for idx in 1..=5 {
        set_cached_hls_audio(
            &state,
            &format!("k{idx}"),
            bytes::Bytes::from(vec![idx as u8; 16]),
        );
    }
    assert!(get_cached_hls_audio(&state, "k1").is_none());
    assert!(get_cached_hls_audio(&state, "k3").is_none());
    assert_eq!(
        get_cached_hls_audio(&state, "k5").map(|v| v.len()),
        Some(16)
    );
    let freed = crate::state::trim_runtime_caches(&state);
    assert!(freed >= 32);
    assert!(get_cached_hls_audio(&state, "k5").is_none());
}

#[test]
fn weather_mood_and_diversification() {
    assert_eq!(open_meteo_weather_label(0.0), "Trời quang");
    assert_eq!(open_meteo_weather_label(95.0), "Giông bão");

    let rain_night = build_weather_mood(
        &json!({ "weatherCode": 63, "temperature": 22, "isDay": 0, "precipitation": 2.0 }),
        Some(22),
    );
    assert_eq!(
        rain_night.get("key").and_then(|v| v.as_str()),
        Some("rain-night")
    );
    assert!(!weather_radio_seed_queries(&rain_night).is_empty());

    let fb = fallback_weather_for_radio(
        &WeatherParams {
            city: "Đà Nẵng".into(),
            ..Default::default()
        },
        "timeout",
    );
    assert_eq!(fb["location"]["name"], Value::String("Đà Nẵng".into()));

    assert!(is_low_signal_weather_song(
        &json!({ "name": "Song (Karaoke)", "artist": "A" })
    ));
    assert!(!is_low_signal_weather_song(
        &json!({ "name": "Nàng Thơ", "artist": "Hoàng Dũng" })
    ));

    let songs = vec![
        json!({ "name": "1", "artist": "Artist A" }),
        json!({ "name": "2", "artist": "Artist A" }),
        json!({ "name": "3", "artist": "Artist A" }),
        json!({ "name": "4", "artist": "Artist B" }),
    ];
    let diversified = diversify_weather_songs(songs, 2);
    assert_eq!(diversified.len(), 4);
}

static EMBEDDED_SERVER_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn embedded_server_binds_ephemeral_port_and_serves_routes() {
    let _guard = EMBEDDED_SERVER_LOCK.lock().await;
    let tmp = TempDirGuard::under_manifest_target("test-embedded");
    let pub_dir = tmp.0.join("public");
    std::fs::create_dir_all(&pub_dir).expect("create public dir");
    std::fs::write(pub_dir.join("index.html"), "<html>ok</html>").expect("write index");
    std::fs::write(
        tmp.0.join("package.json"),
        r#"{"name":"mineradio","productName":"Mineradio","version":"2.2.0"}"#,
    )
    .expect("write pkg");

    let mut cfg = test_config_with_temp(&tmp.0);
    cfg.host = "127.0.0.1".to_string();
    cfg.port = 0;
    cfg.root_dir = tmp.0.clone();
    cfg.public_dir = pub_dir;

    let server = crate::start_embedded_server(cfg)
        .await
        .expect("start embedded server");
    assert_ne!(server.port(), 0);
    let base = server.base_url().to_string();

    let client = crate::reqwest::Client::new();
    let ver_resp = client
        .get(format!("{base}/api/app/version"))
        .send()
        .await
        .expect("GET /api/app/version");
    assert_eq!(ver_resp.status().as_u16(), 200);
    let ver_json: Value = ver_resp.json().await.expect("version json");
    assert_eq!(ver_json["productName"], Value::String("Mineradio".into()));

    let idx_resp = client.get(format!("{base}/")).send().await.expect("GET /");
    assert_eq!(idx_resp.status().as_u16(), 200);
    let idx_text = idx_resp.text().await.expect("index text");
    assert!(idx_text.contains("<html>ok</html>"));

    server.shutdown().await;
}

#[tokio::test]
async fn embedded_server_on_listener_preserves_bound_port() {
    let _guard = EMBEDDED_SERVER_LOCK.lock().await;
    let tmp = TempDirGuard::under_manifest_target("test-embedded-listener");
    let pub_dir = tmp.0.join("public");
    std::fs::create_dir_all(&pub_dir).expect("create public dir");
    std::fs::write(pub_dir.join("index.html"), "<html>ok</html>").expect("write index");
    std::fs::write(
        tmp.0.join("package.json"),
        r#"{"name":"mineradio","productName":"Mineradio","version":"2.2.0"}"#,
    )
    .expect("write pkg");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind pre-bound listener");
    let expected_port = listener.local_addr().expect("local addr").port();

    let mut cfg = test_config_with_temp(&tmp.0);
    cfg.host = "127.0.0.1".to_string();
    cfg.port = 0;
    cfg.root_dir = tmp.0.clone();
    cfg.public_dir = pub_dir;

    let server = crate::start_embedded_server_on_listener(cfg, listener)
        .await
        .expect("start embedded server on listener");
    assert_eq!(server.port(), expected_port);
    assert_eq!(
        server.base_url(),
        format!("http://127.0.0.1:{expected_port}")
    );

    let client = crate::reqwest::Client::new();
    let ver_resp = client
        .get(format!("{}/api/app/version", server.base_url()))
        .send()
        .await
        .expect("GET /api/app/version");
    assert_eq!(ver_resp.status().as_u16(), 200);

    server.shutdown().await;
}
