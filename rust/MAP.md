# Migration Map — Mineradio Whole-App Pure Rust Port (`v4.0.0`)

## Goal
Port the Mineradio Global Node.js backend (`server.js` + 12 supporting modules) and Electron desktop shell (`desktop/`) into a standalone pure-Rust backend (`rust/app`) and cross-platform Tauri v2 desktop application (`rust/desktop`) targeting Windows, Linux, and macOS (`v4.0.0`), while keeping original JS/Electron files at the repo root as reference for `rust-anything` differential checks and existing `tests/`.

## Architecture & Rules Index
- Decisions: [DECISIONS.md](DECISIONS.md) (`ADR-001` through `ADR-006`)
- Domain Glossary: [GLOSSARY.md](GLOSSARY.md)
- Port Rules: [RULES.md](RULES.md)

## Backend Port Units (13 Units)

| Wave | Unit | JS Source | Rust Target | Status | Notes |
| --- | --- | --- | --- | --- | --- |
| Wave 0 | `deezer-api` | `deezer-api.js` | `rust/deezer-api-rs` | `done` | diff 26/26, gate pass, cargo test 6/6 (`rustls-tls`) |
| Wave 0 | `radiobrowser-api` | `radiobrowser-api.js` | `rust/radiobrowser-api-rs` | `done` | diff 20/20, gate pass, cargo test 5/5 (`rustls-tls`) |
| Wave 0 | `lrclib-api` | `lrclib-api.js` | `rust/lrclib-api-rs` | `done` | diff 36/36, gate pass, cargo test 4/4 (`rustls-tls`) |
| Wave 0 | `nct-api` | `nct-api.js` | `rust/nct-api-rs` | `done` | diff 39/39, gate pass, cargo test 6/6 (`rustls-tls`) |
| Wave 0 | `audius-api` | `audius-api.js` | `rust/audius-api-rs` | `done` | diff 16/16, gate pass, cargo test 5/5 (`rustls-tls`) |
| Wave 0 | `soundcloud-api` | `soundcloud-api.js` | `rust/soundcloud-api-rs` | `done` | diff 28/28, gate pass, cargo test 5/5 (`rustls-tls`) |
| Wave 0 | `jiosaavn-api` | `jiosaavn-api.js` | `rust/jiosaavn-api-rs` | `done` | diff 38/38, gate pass, cargo test 7/7 (`rustls-tls`) |
| Wave 0 | `spotify-api` | `spotify-api.js` | `rust/spotify-api-rs` | `done` | diff 34/34, gate pass, cargo test 5/5 (`rustls-tls`) |
| Wave 0 | `ytmusic-api` | `ytmusic-api.js` | `rust/ytmusic-api-rs` | `done` | diff 931/931, gate pass, cargo test 12/12 (pure-Rust InnerTube + `rustls-tls`) |
| Wave 0 | `dj-analyzer` | `dj-analyzer.js` | `rust/dj-analyzer-rs` | `done` | diff 203/203, gate pass, cargo test 6/6 (`symphonia` + `rustls-tls`, `--float-tolerance 1e-6`) |
| Wave 0 | `cuefield` | `cuefield/` | `rust/cuefield-rs` | `done` | diff 1684/1684, gate pass, cargo test 6/6 (`--float-tolerance 1e-6`) |
| Wave 1 | `providers-registry` | `providers-registry.js` | `rust/providers-registry-rs` | `done` | diff 74/74, gate pass, cargo test 7/7 (`ProviderRegistry` static `ProviderId` dispatch + `rustls-tls`) |
| Wave 2 | `server` + `rust/app` | `server.js` | `rust/app` | `done` | `app_lift` passed (`lifted: true`, 392/392 replay, 0.0% fallback, `cargo test` 9/9, `clippy -D warnings` + `fmt` clean, `start_embedded_server` in `src/lib.rs`) |

## Desktop Shell & Release Deliverables

| Track | Component | Reference Source | Rust / Workflow Target | Status | Notes |
| --- | --- | --- | --- | --- | --- |
| Desktop | `rust/desktop` (Tauri v2) | `desktop/main.js`, `desktop/preload.js`, `desktop/*.js` | `rust/desktop` | `done` | `cargo fmt --check`, `clippy -D warnings` (0 warnings), `cargo test` 6/6, release `mineradio-desktop.exe` (28.77 MB), 6 valid icons, `rustls-tls` (zero OpenSSL), `#[cfg(windows)]` isolated |
| CI / CD | Cross-Platform CI & Release `v4.0.0` | `.github/workflows/ci.yml`, `.github/workflows/release.yml` | `.github/workflows/ci.yml`, `.github/workflows/release.yml` | `done` | 3-OS `CI` run `46283156950` (`4/4` jobs green on `windows-latest`, `ubuntu-latest`, `macos-latest`, commit `deaea8c`) and `Release` run `46283878751` (`5/5` jobs green: Windows x64 `.exe`/`.msi`, Linux x64 `.AppImage`/`.deb`, macOS `aarch64` & `x86_64` `.dmg`/`.app.tar.gz`, 4 `mineradio-server-*` binaries, `SHA256SUMS.txt`) passed; publishing `v4.0.0` on `khanhle1306uet/Mineradio-Global` |

## Out of Scope (Kept Outside Rust)
- `public/` frontend web assets (HTML, CSS, vanilla JS, Three.js WebGL visualizers, `desktop-lyrics.html`) remain in place and are served by `rust/app` and `rust/desktop`.
- Root JS/Electron files remain as reference only for `rust-anything app drift` and existing `tests/`.
- Unrelated local untracked files in the workspace (`uet-contest-extension/`, `chunk_*.js`, `contest_slug.js`, `parse_webpack.js`, `read_*.js`, `webpack.js`, `KNOWLEDGE_BASE.md`) are never staged or modified (ADR-004).

## Open Questions
- None blocking kickoff; unit-specific edge cases will be captured in `rust/research/*.md` and `rust/RULES.md` as waves progress.
