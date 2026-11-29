//! Integration tests for `ytmusic-api-rs` matching `tests/ytmusic-api.test.js` scenarios.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use ytmusic_api_rs::port::{
    HttpTransport, ProbeResult, ProcessRunner, ReqwestTransport, TokioProcessRunner, YtMusicClient,
    YtMusicConfig, YtMusicError,
};

type PostFn = Box<dyn Fn(&str, &Value) -> Result<(u16, Value), YtMusicError> + Send + Sync>;
type ProbeFn = Box<dyn Fn(&str, &str) -> Result<ProbeResult, YtMusicError> + Send + Sync>;
type BytesFn = Box<dyn Fn(&str) -> Result<(u16, Vec<u8>), YtMusicError> + Send + Sync>;
type TextFn = Box<dyn Fn(&str) -> Result<(u16, String), YtMusicError> + Send + Sync>;
type ExecFn = Box<dyn Fn(&str, &[String]) -> Result<String, YtMusicError> + Send + Sync>;

struct MockHttp {
    post: PostFn,
    probe: ProbeFn,
    bytes: BytesFn,
    text: TextFn,
}

impl MockHttp {
    fn new() -> Self {
        Self {
            post: Box::new(|_, _| Ok((200, serde_json::json!({})))),
            probe: Box::new(|_, _| {
                Ok(ProbeResult {
                    ok: true,
                    status: 206,
                    bytes_read: 4,
                })
            }),
            bytes: Box::new(|_| Ok((404, Vec::new()))),
            text: Box::new(|_| Ok((404, String::new()))),
        }
    }
}

#[async_trait]
impl HttpTransport for MockHttp {
    async fn post_json(
        &self,
        url: &str,
        _headers: &[(String, String)],
        body: &Value,
    ) -> Result<(u16, Value), YtMusicError> {
        (self.post)(url, body)
    }
    async fn probe_range_zero(
        &self,
        url: &str,
        user_agent: &str,
    ) -> Result<ProbeResult, YtMusicError> {
        (self.probe)(url, user_agent)
    }
    async fn fetch_bytes(
        &self,
        url: &str,
        _timeout_ms: u64,
    ) -> Result<(u16, Vec<u8>), YtMusicError> {
        (self.bytes)(url)
    }
    async fn fetch_text(&self, url: &str, _timeout_ms: u64) -> Result<(u16, String), YtMusicError> {
        (self.text)(url)
    }
}

struct MockExec {
    exec_fn: ExecFn,
}

#[async_trait]
impl ProcessRunner for MockExec {
    async fn exec(
        &self,
        bin: &str,
        args: &[String],
        _timeout_ms: u64,
    ) -> Result<String, YtMusicError> {
        (self.exec_fn)(bin, args)
    }
}

fn temp_dir_for(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mineradio-ytmusic-rs-{label}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[tokio::test]
async fn stream_cache_and_ytdlp_fallback_to_youtubei() {
    let tmp = temp_dir_for("stream-cache");
    let fake_bin = tmp.join("yt-dlp.exe");
    let _ = std::fs::write(&fake_bin, b"MZ");

    let exec_calls = Arc::new(AtomicUsize::new(0));
    let probe_calls = Arc::new(AtomicUsize::new(0));
    let ec = Arc::clone(&exec_calls);
    let pc = Arc::clone(&probe_calls);

    let mut http = MockHttp::new();
    http.probe = Box::new(move |url, _ua| {
        pc.fetch_add(1, Ordering::SeqCst);
        if url.contains("ytdlp-403") {
            Ok(ProbeResult {
                ok: false,
                status: 403,
                bytes_read: 0,
            })
        } else {
            Ok(ProbeResult {
                ok: true,
                status: 206,
                bytes_read: 4,
            })
        }
    });
    http.post = Box::new(|url, _| {
        if url.contains("/player") {
            return Ok((
                200,
                serde_json::json!({
                    "videoDetails": { "lengthSeconds": "200" },
                    "streamingData": {
                        "adaptiveFormats": [{
                            "itag": 140,
                            "url": "https://cdn.example.com/youtubei-ok.m4a",
                            "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                            "bitrate": 129000,
                            "audioQuality": "AUDIO_QUALITY_MEDIUM"
                        }]
                    }
                }),
            ));
        }
        Ok((200, serde_json::json!({})))
    });

    let runner = MockExec {
        exec_fn: Box::new(move |_bin, args| {
            ec.fetch_add(1, Ordering::SeqCst);
            assert!(args.iter().any(|a| a == "--no-playlist"));
            assert!(args.iter().any(|a| a == "--no-cache-dir"));
            assert!(args.iter().any(|a| a == "-g"));
            if args.iter().any(|a| a.contains("dQw4w9WgXcQ")) {
                Ok("https://cdn.example.com/ytdlp-403.m4a\n".into())
            } else {
                Ok("https://rr1.googlevideo.com/videoplayback?mime=audio%2Fwebm&itag=251\n".into())
            }
        }),
    };

    let cfg = YtMusicConfig {
        ytdlp_bin_path: Some(fake_bin),
        ..YtMusicConfig::default()
    };
    let client = YtMusicClient::with_transport(cfg, Arc::new(http), Arc::new(runner));

    // Case A: yt-dlp succeeds -> probe 206 -> cache hit on 2nd call
    let first = client
        .get_yt_music_song_url(&serde_json::json!("qHpE45b4INk"), None)
        .await;
    assert_eq!(
        first.as_ref().ok().and_then(|v| v["engine"].as_str()),
        Some("yt-dlp")
    );
    assert_eq!(
        first.as_ref().ok().and_then(|v| v["mimeType"].as_str()),
        Some("audio/webm")
    );
    assert_eq!(exec_calls.load(Ordering::SeqCst), 1);
    assert_eq!(probe_calls.load(Ordering::SeqCst), 1);

    let second = client
        .get_yt_music_song_url(
            &serde_json::json!("https://music.youtube.com/watch?v=qHpE45b4INk"),
            None,
        )
        .await;
    assert_eq!(
        second
            .ok()
            .and_then(|v| v["url"].as_str().map(str::to_string)),
        Some("https://rr1.googlevideo.com/videoplayback?mime=audio%2Fwebm&itag=251".into())
    );
    assert_eq!(exec_calls.load(Ordering::SeqCst), 1);
    assert_eq!(probe_calls.load(Ordering::SeqCst), 1);

    // Case B: yt-dlp returns 403 -> automatic fallback to youtubei
    let fb = client
        .get_yt_music_song_url(&serde_json::json!("dQw4w9WgXcQ"), None)
        .await;
    assert_eq!(
        fb.as_ref().ok().and_then(|v| v["engine"].as_str()),
        Some("youtubei")
    );
    assert_eq!(
        fb.as_ref().ok().and_then(|v| v["url"].as_str()),
        Some("https://cdn.example.com/youtubei-ok.m4a")
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn home_and_podcasts_fallback_chains() {
    let mut http = MockHttp::new();
    http.post = Box::new(|url, body| {
        if url.contains("/browse") {
            let bid = body["browseId"].as_str().unwrap_or("");
            if bid == "FEmusic_home" {
                return Ok((
                    200,
                    serde_json::json!({
                        "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "selected": true, "content": { "sectionListRenderer": { "contents": [{
                            "musicCarouselShelfRenderer": {
                                "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Thịnh hành" }] } } },
                                "contents": [{ "musicTwoRowItemRenderer": {
                                    "navigationEndpoint": { "watchEndpoint": { "videoId": "qHpE45b4INk" } },
                                    "title": { "runs": [{ "text": "Chart Song" }] },
                                    "subtitle": { "runs": [{ "text": "Artist Chart" }] }
                                } }]
                            }
                        }] } } } }] } }
                    }),
                ));
            }
            return Ok((200, serde_json::json!({})));
        }
        if url.contains("/search") {
            let params = body.get("params").and_then(|v| v.as_str()).unwrap_or("");
            if params == "EgOKAQA%3D" {
                return Ok((200, serde_json::json!({})));
            }
            if params == "EgWKAQIoAQ%3D%3D" {
                return Ok((
                    200,
                    serde_json::json!({
                        "contents": { "tabbedSearchResultsRenderer": { "tabs": [{ "tabRenderer": { "selected": true, "content": { "sectionListRenderer": { "contents": [{
                            "musicShelfRenderer": {
                                "contents": [{ "musicResponsiveListItemRenderer": {
                                    "navigationEndpoint": { "browseEndpoint": { "browseId": "VLPL1234567890" } },
                                    "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Top Playlist" }] } } }]
                                } }]
                            }
                        }] } } } }] } }
                    }),
                ));
            }
            return Ok((
                200,
                serde_json::json!({
                    "contents": { "tabbedSearchResultsRenderer": { "tabs": [{ "tabRenderer": { "selected": true, "content": { "sectionListRenderer": { "contents": [{
                        "musicShelfRenderer": {
                            "contents": [{ "musicResponsiveListItemRenderer": {
                                "playlistItemData": { "videoId": "dQw4w9WgXcQ" },
                                "flexColumns": [
                                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Fallback Track" }] } } },
                                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Fallback Artist" }] } } }
                                ]
                            } }]
                        }
                    }] } } } }] } }
                }),
            ));
        }
        Ok((200, serde_json::json!({})))
    });

    let runner = MockExec {
        exec_fn: Box::new(|_, _| Err(YtMusicError::ApiError("unused".into()))),
    };
    let client =
        YtMusicClient::with_transport(YtMusicConfig::default(), Arc::new(http), Arc::new(runner));

    let home = client.get_yt_music_home(None).await;
    assert_eq!(
        home.as_ref()
            .ok()
            .and_then(|v| v["dailySongs"][0]["id"].as_str()),
        Some("dQw4w9WgXcQ")
    );
    assert_eq!(
        home.as_ref()
            .ok()
            .and_then(|v| v["playlists"][0]["id"].as_str()),
        Some("VLPL1234567890")
    );
    assert_eq!(
        home.as_ref()
            .ok()
            .and_then(|v| v["charts"][0]["id"].as_str()),
        Some("qHpE45b4INk")
    );

    let pods = client
        .search_yt_music_podcasts(&serde_json::json!(""), Some(5.0))
        .await;
    assert_eq!(
        pods.as_ref()
            .ok()
            .and_then(|v| v["items"][0]["id"].as_str()),
        Some("dQw4w9WgXcQ")
    );

    let hot = client.get_yt_music_hot_podcasts(Some(5.0)).await;
    assert_eq!(
        hot.as_ref()
            .ok()
            .and_then(|v| v["items"].as_array().map(|a| a.len())),
        Some(1)
    );
}

#[tokio::test]
async fn ensure_ytdlp_binary_hardening_codes() {
    let tmp = temp_dir_for("ytdlp-hardening");
    let exe_name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };

    let mut valid_payload = vec![0x90u8; 1024 * 1024 + 16];
    if cfg!(windows) {
        valid_payload[0] = 0x4d;
        valid_payload[1] = 0x5a;
    } else {
        valid_payload[..4].copy_from_slice(&[0x7f, 0x45, 0x4c, 0x46]);
    }
    let valid_sha = {
        let digest = Sha256::digest(&valid_payload);
        let mut s = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut s, "{b:02x}");
        }
        s
    };

    let mode = Arc::new(AtomicUsize::new(0));
    let dl_count = Arc::new(AtomicUsize::new(0));
    let mode_c = Arc::clone(&mode);
    let dl_c = Arc::clone(&dl_count);
    let payload_c = valid_payload.clone();
    let sha_c = valid_sha.clone();

    let mut http = MockHttp::new();
    http.bytes = Box::new(move |_| {
        dl_c.fetch_add(1, Ordering::SeqCst);
        match mode_c.load(Ordering::SeqCst) {
            0 => Ok((200, b"MZtiny".to_vec())),
            1 => Ok((200, vec![0x41u8; 1024 * 1024 + 32])),
            _ => Ok((200, payload_c.clone())),
        }
    });
    let mode_t = Arc::clone(&mode);
    http.text = Box::new(move |url| {
        if !url.ends_with("SHA2-256SUMS") {
            return Ok((404, String::new()));
        }
        match mode_t.load(Ordering::SeqCst) {
            2 => Ok((503, String::new())),
            3 => Ok((200, format!("{}  {exe_name}\n", "0".repeat(64)))),
            _ => Ok((200, format!("{sha_c}  {exe_name}\n"))),
        }
    });

    let cfg = YtMusicConfig {
        ytdlp_cache_dir: Some(tmp.clone()),
        ..YtMusicConfig::default()
    };
    let client = YtMusicClient::with_transport(
        cfg,
        Arc::new(http),
        Arc::new(MockExec {
            exec_fn: Box::new(|_, _| Err(YtMusicError::ApiError("unused".into()))),
        }),
    );

    mode.store(0, Ordering::SeqCst);
    assert_eq!(
        client
            .ensure_yt_dlp_binary()
            .await
            .err()
            .map(|e| e.code().to_string()),
        Some("YTDLP_DOWNLOAD_FAILED".into())
    );
    mode.store(1, Ordering::SeqCst);
    assert_eq!(
        client
            .ensure_yt_dlp_binary()
            .await
            .err()
            .map(|e| e.code().to_string()),
        Some("YTDLP_DOWNLOAD_FAILED".into())
    );
    mode.store(2, Ordering::SeqCst);
    assert_eq!(
        client
            .ensure_yt_dlp_binary()
            .await
            .err()
            .map(|e| e.code().to_string()),
        Some("YTDLP_CHECKSUM_UNAVAILABLE".into())
    );
    mode.store(3, Ordering::SeqCst);
    assert_eq!(
        client
            .ensure_yt_dlp_binary()
            .await
            .err()
            .map(|e| e.code().to_string()),
        Some("YTDLP_CHECKSUM_MISMATCH".into())
    );

    // Corrupt existing file gets replaced cleanly and sidecar is written
    let target = tmp.join(exe_name);
    let _ = std::fs::write(&target, b"corrupt");
    dl_count.store(0, Ordering::SeqCst);
    mode.store(4, Ordering::SeqCst);
    let ok_path = client.ensure_yt_dlp_binary().await;
    assert_eq!(ok_path.ok(), Some(target.to_string_lossy().into_owned()));
    assert_eq!(dl_count.load(Ordering::SeqCst), 1);
    assert!(PathBuf::from(format!("{}.sha256", target.display())).exists());

    // Second call hits cache without downloading
    let reused = client.ensure_yt_dlp_binary().await;
    assert_eq!(reused.ok(), Some(target.to_string_lossy().into_owned()));
    assert_eq!(dl_count.load(Ordering::SeqCst), 1);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn reqwest_transport_end_to_end_local_http() {
    let listener_res = TcpListener::bind("127.0.0.1:0").await;
    assert!(listener_res.is_ok(), "bind failed");
    let Ok(listener) = listener_res else {
        return;
    };
    let addr_res = listener.local_addr();
    assert!(addr_res.is_ok(), "local_addr failed");
    let Ok(addr) = addr_res else {
        return;
    };

    tokio::spawn(async move {
        for _ in 0..3 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let resp = if req_str.starts_with("GET /sw.js_data") {
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 33\r\nConnection: close\r\n\r\n)]}'\n[[null,null,[[[0,0,0,0,0,0,0,0,0,0,0,0,0,\"VISITOR123\"]]]]]"
                } else if req_str.starts_with("GET /audio") {
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\nConnection: close\r\n\r\nABCD"
                } else {
                    let body = r#"{"contents":{"tabbedSearchResultsRenderer":{"tabs":[{"tabRenderer":{"selected":true,"content":{"sectionListRenderer":{"contents":[{"musicShelfRenderer":{"contents":[{"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"qHpE45b4INk"},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Local Song"}]}}}]}}]}}]}}}}]}}}"#;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    return;
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let transport_res = ReqwestTransport::new();
    assert!(transport_res.is_ok(), "ReqwestTransport::new failed");
    let Ok(transport) = transport_res else {
        return;
    };
    let cfg = YtMusicConfig {
        innertube_base_url: format!("http://{addr}/youtubei/v1"),
        sw_js_data_url: format!("http://{addr}/sw.js_data"),
        ..YtMusicConfig::default()
    };
    let client =
        YtMusicClient::with_transport(cfg, Arc::new(transport), Arc::new(TokioProcessRunner));

    let sr = client
        .search_yt_music(&serde_json::json!("test"), None)
        .await;
    assert_eq!(
        sr.ok()
            .and_then(|v| v["songs"][0]["id"].as_str().map(str::to_string)),
        Some("qHpE45b4INk".into())
    );
    let probe = client
        .probe_stream_url(&format!("http://{addr}/audio"))
        .await;
    assert_eq!(
        probe.ok(),
        Some(ProbeResult {
            ok: true,
            status: 206,
            bytes_read: 4
        })
    );
}
