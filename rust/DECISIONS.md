# Architecture Decisions — Mineradio Pure Rust Port (`v4.0.0`)

This file is the source of truth for architectural and semantic decisions across the `rust/` workspace. ADRs are numbered sequentially and never renumbered; changes add a new superseding ADR.

## ADR-001: Whole-App Pure Rust Backend (`rust/app`) and Tauri v2 Desktop Shell (`rust/desktop`)
Status: accepted (2026-11-29)
Context: Mineradio Global (`v3.0.0`) currently runs a Node.js HTTP/streaming server (`server.js` + 11 backend API/DSP/Cuefield modules + `providers-registry.js`) inside an Electron (`^42.4.1`) desktop wrapper (`desktop/`). Shipping Node.js + Electron adds heavy binary weight, native addon fragility (`mpg123-decoder`, `ffmpeg-static`), and Windows-centric desktop assumptions.
Decision:
1. Build a standalone pure-Rust HTTP & audio-streaming backend in `rust/app` using `axum` + `tokio`, following the `rust-anything` whole-app pipeline: `app_record` -> `app_front_door` -> wave-by-wave `bridge` / `record` / `build` / `diff` / `gate` -> `app_wire` -> `app_lift`.
2. Build a pure-Rust Tauri v2 desktop shell in `rust/desktop` that embeds `rust/app` in-process (on `127.0.0.1:0` or configured port), serves `public/` assets directly, and injects a synchronous/async JS `initialization_script` bridge implementing `window.desktopWindow` and `window.desktopOverlay` (replacing `desktop/preload.js`).
3. Keep `public/` frontend assets unchanged in vanilla JS/HTML/CSS/Three.js; zero Node.js or Electron runtime ships in the final `v4.0.0` desktop or server artifacts.
Consequences:
- Both a headless pure-Rust server binary (`mineradio-server`) and a pure-Rust desktop binary (`rust/desktop`) exist from one shared backend.
- Every unit is proven against recorded JS ground truth before wiring and lifting the fallback proxy.

## ADR-002: Cross-Platform Desktop Parity (Windows, Linux, macOS)
Status: accepted (2026-11-29)
Context: `desktop/preload.js` and `desktop/main.js` expose desktop capabilities across window management, system tray, hotkeys, lyrics overlay, local music, playlists, cache, OAuth, memory diagnostics, and Wallpaper Engine integration. Some features (Win32 `WorkerW` desktop attachment, DWM surface sharing, desktop icon shields, full desktop mode) rely exclusively on Windows Win32/DWM APIs.
Decision:
1. Implement full cross-platform parity on Windows, Linux, and macOS for:
   - In-process embedded `rust/app` server and asset serving (`public/`).
   - Window controls (`minimize`, `restore`, `toggleMaximize`, `toggleFullscreen`, `exitFullscreenWindowed`, `getState`, `close`, close behavior).
   - System tray and global hotkeys (`configureGlobalHotkeys`, `onGlobalHotkey`).
   - Translucent Desktop Lyrics overlay window (`public/desktop-lyrics.html`, `setDesktopLyricsEnabled`, `updateDesktopLyrics`, lock/enabled state events).
   - Local Music Library (`lofty` metadata + `.lrc` sidecar/embedded lyrics + byte-range local audio streaming).
   - Built-in playlists CRUD/pagination, lyric cache, FX autosave, JSON import/export, clipboard (`copyText`/`readText`), Spotify PKCE OAuth flow, system memory snapshot (`sysinfo`), and Wallpaper Engine library scanning (`project.json` + local video/media serving).
2. Gate Windows-only Win32 features (`WorkerW` attach, DWM surface activation, Full Desktop Mode, desktop icon shields, Win32 working-set purge) behind `#[cfg(windows)]`.
3. On Linux and macOS (`#[cfg(not(windows))]`), Windows-only capability/action calls return `{ "supported": false, "reason": "WINDOWS_ONLY" }` cleanly without erroring or crashing the renderer.
Consequences:
- Core player, local library, lyrics overlay, playlists, and Wallpaper Engine project browsing work identically on Windows, Linux, and macOS.
- Windows keeps full `WorkerW` / Full Desktop Mode support without forcing Win32 dependencies into Linux/macOS builds.

## ADR-003: Crate Choices and Equivalence Bar
Status: accepted (2026-11-29)
Context: Several Node.js dependencies (`youtubei.js`, `mpg123-decoder`, `music-metadata`, `ffmpeg-static`, Windows memory WMI/FFI helpers) have `none` or partial 1:1 crate mappings or introduce native build hazards (OpenSSL, bundled binaries).
Decision:
1. Standardize on the following Rust crates:
   - HTTP server & async runtime: `axum` + `tokio`
   - HTTP client: `reqwest` with `default-features = false` and `rustls-tls` (NO native OpenSSL dependency, ensuring clean cross-platform builds across Windows, Linux, and macOS)
   - Serialization: `serde` + `serde_json` (+ `indexmap` where key order matters)
   - Audio decoding for DSP (`dj-analyzer`): `symphonia` (replaces `mpg123-decoder`)
   - Audio metadata & embedded cover/lyrics (`local-music-library`): `lofty` (replaces `music-metadata`)
   - System memory diagnostics: `sysinfo` (replaces `desktop/system-memory.js` / `desktop/app-memory.js`)
   - HLS / remux / fallback transcode: external `ffmpeg` subprocess resolved via `FFMPEG_PATH` or `PATH` (replaces `ffmpeg-static`)
   - YouTube Music client: pure-Rust YouTube InnerTube HTTP client (`reqwest` + `serde_json`, replacing `youtubei.js`)
2. Equivalence bar:
   - Normalized JSON structure parity (`rust-anything` normalization for timestamps/UUIDs where explicitly non-deterministic).
   - Exact HTTP routes, HTTP status codes, and SSRF validation behavior (`/api/cover`, `/api/audio`, etc.).
   - Exact environment variables: `PORT`, `HOST`, `MINERADIO_*` (e.g., `MINERADIO_VERSION`, `MINERADIO_BEAT_CACHE_DIR`, `MINERADIO_LISTEN_SYNC_FILE`), and `CUEFIELD_*` (e.g., `CUEFIELD_FEEDBACK_FILE`).
   - Exact on-disk formats: `listen-sync-journal.json` and `cuefield-feedback.jsonl`.
   - DSP float tolerance `--float-tolerance 1e-6` for `dj-analyzer` and `cuefield` outputs.
Consequences:
- Zero C/OpenSSL toolchain friction in CI or contributor environments.
- External `ffmpeg` is optional at compile time and resolved cleanly at runtime for HLS streams.

## ADR-004: Repository Layout and Cutover on `main`
Status: accepted (2026-11-29)
Context: The repository (`khanhle1306uet/Mineradio-Global`) contains the original JS/Electron sources at the root alongside existing `tests/` and unrelated local untracked workspace files.
Decision:
1. Work and push directly to `main` on `khanhle1306uet/Mineradio-Global`.
2. Keep the original JS/Electron files at the repository root as reference so `rust-anything app drift` and existing `tests/` continue to run.
3. Place all Rust code, crates, research notes, recorded cases, and tracking docs under `rust/` (`rust/app`, `rust/desktop`, unit crates `rust/*-rs`, `rust/app-cases/`, `rust/research/`, `rust/DECISIONS.md`, `rust/GLOSSARY.md`, `rust/MAP.md`, `rust/RULES.md`).
4. Enforce strict Git hygiene: NEVER run `git add -A` or `git add .` because unrelated untracked files exist in the workspace (`uet-contest-extension/`, `chunk_*.js`, `contest_slug.js`, `parse_webpack.js`, `read_*.js`, `webpack.js`, `KNOWLEDGE_BASE.md`). Always stage explicit paths.
Consequences:
- Continuous equivalence verification against JS originals remains possible throughout the migration without polluting `main` with unrelated files.

## ADR-005: Cross-Platform CI and Release `v4.0.0`
Status: accepted (2026-11-29)
Context: Existing workflows target Windows Electron builds. Release `v4.0.0` must validate and ship pure-Rust server and Tauri v2 desktop artifacts across Windows, Linux, and macOS.
Decision:
1. Update `.github/workflows/ci.yml` to run a 3-OS matrix (`windows-latest`, `ubuntu-latest`, `macos-latest`) executing:
   - `cargo fmt --check`
   - `cargo clippy -- -D warnings`
   - `cargo test`
   - `rust/app` and `rust/desktop` builds
   - Existing Node reference checks where applicable.
2. Update `.github/workflows/release.yml` (triggered on tag `v4.0.0`) to produce and upload:
   - Windows x64: `.exe` (NSIS) / `.msi` desktop installers + `mineradio-server-windows-x86_64.exe`
   - Linux x64: `.AppImage` / `.deb` desktop packages + `mineradio-server-linux-x86_64`
   - macOS arm64 & x64: `.dmg` / `.app` bundles + `mineradio-server-macos-aarch64` and `mineradio-server-macos-x86_64`
   - Combined `SHA256SUMS.txt` checksum manifest.
Consequences:
- Every PR/commit on `main` is verified across all three OSes with strict lint and test gates before `v4.0.0` tagging.

## ADR-006: JS-to-Rust Semantic Rules
Status: accepted (2026-11-29)
Context: Automated `rust-anything` recording and differential testing catch subtle divergences between V8 JavaScript semantics and Rust standard library defaults.
Decision:
1. **Key insertion order**: Use `indexmap::IndexMap` (never `HashMap` or `BTreeMap`) wherever object key insertion order affects serialized JSON or formatted output.
2. **`Math.round` parity**: Implement JS `Math.round(x)` semantics (`(x + 0.5).floor()` for finite values with `-0.5 <= x < -0.0` handled properly, so `Math.round(-2.5) == -2`), never Rust's `f64::round()` (half away from zero).
3. **UTF-16 string offsets**: Match JavaScript UTF-16 code-unit lengths and slice indices (`encode_utf16`) whenever string positions, offsets, or truncations affect logic or output.
4. **Regex compatibility**: Use `(?i-u)` / explicit ASCII classes (`[A-Za-z0-9_]`) for JS regexes without the `u` flag, and `fancy-regex` for any pattern using lookarounds or backreferences.
5. **Fallible error handling**: Return `Err(...)` (or structured HTTP error responses) instead of `.unwrap()`, `.expect()`, or `panic!` in all fallible code paths.
Consequences:
- Recorded edge-case inputs (non-ASCII strings, negative halves, lookaround regexes, malformed inputs) pass `diff` and `gate` cleanly without runtime panics.
