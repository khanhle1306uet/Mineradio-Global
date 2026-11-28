# Changelog

All notable changes to **Mineradio Global** are documented in this file.

## v3.0.0 — Global Edition

**Mineradio Global** marks a major international evolution of Mineradio by **Khanh Le (@khanhle1306uet)**, expanding platform reach, 6-language live localization, GPU performance, and defense-in-depth security while preserving upstream GPL-3.0 heritage from [XxHuberrr/Mineradio-paused](https://github.com/XxHuberrr/Mineradio-paused).

### New Global Music & Radio Providers (Zero-Auth)
- Added **Audius** (`audius-api.js`) for global indie & electronic streaming with automatic healthy discovery node selection.
- Added **Deezer** (`deezer-api.js`) for global/EU/LATAM catalog search, charts, albums, playlists, and preview/fallback playback.
- Added **JioSaavn** (`jiosaavn-api.js`) for South Asian & global catalogs with HTML entity decoding and DES-ECB / stream URL resolution.
- Added **Radio Browser** (`radiobrowser-api.js`) unlocking **30,000+ live FM & internet radio stations** worldwide with multi-mirror resilience, country/tag filtering, and live stream metadata.
- Unified **8+ Providers** alongside YouTube Music, SoundCloud, NhacCuaTui, LRCLIB synced lyrics, optional Spotify, and persistent Local FLAC/audio libraries.

### 6-Language Live Localization Engine
- Added runtime i18n engine (`public/js/modules/00-state/00a-i18n.js`) supporting **English (`en`)**, **Vietnamese (`vi`)**, **Japanese (`ja`)**, **Korean (`ko`)**, **Chinese (`zh`)**, and **Spanish (`es`)**.
- Automatic OS `navigator.language` detection (defaulting to English for international locales) with lossless live UI switching across DOM, placeholders, tooltips, and Desktop Lyrics without interrupting playback.

### Performance & Smart GPU Tiering
- Verified **Intel Core i5-1334U / Intel UHD Graphics** benchmarks:
  - **Home Idle**: `34.9 FPS -> 120.3 FPS` (`-100%` hidden idle blurs).
  - **Active 3D + Lyrics Playback**: `18.9 FPS -> 49.8 FPS` while preserving 100% of original frosted-glass aesthetics and visual effects.
  - **Ultra-Lite 2D Mode**: **`120.4 FPS`** zero-WebGL fallback for ultra-low power consumption.

### Security Hardening
- Added SSRF DNS-rebinding guards (`dns.lookup` IP validation) and hardened HLS loopback proxy routing in `server.js`.
- Added fail-closed `yt-dlp` SHA-256 digest & executable magic-byte verification in `ytmusic-api.js`.
- Reinforced Electron `contextIsolation`, IPC trust checks, and DOM XSS hygiene.

### Repository, Documentation & CI/CD
- Added custom SVG hero banner (`docs/assets/banner.svg`), flagship English `README.md`, and complete translations in `docs/i18n/README.{vi,ja,ko,zh,es}.md`.
- Added GitHub Issue Forms, PR Template, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, updated `SECURITY.md` & `NOTICE.md`, and automated GitHub Actions CI & Windows NSIS Release workflows.

---

## v2.2.0

- Updated release download mirrors and refreshed release documentation.
- Fixed music provider login, account recognition, and playback stability issues.
- Improved playlist loading, search pagination, and recovery after network errors.
- Added new 3D particle presets and gesture controls for smoother daily playback.

## v2.1.0

- Fixed login, account status recognition, and playback stability across core music backends.
- Improved Wallpaper Engine wallpaper and full-screen mode compatibility.
- Enhanced login state persistence and local music library experience.
- Improved long-running session and continuous playback stability.

## v2.0.3

- Fixed multi-line lyrics and 3D playlist shelf layering order.
- Refined external update entry and installer acquisition flow.

## v2.0.2

- Fixed QQ Music VIP state detection and login synchronization.
- Fixed stutter/crash loops when switching past tracks without playable sources.
- Improved continuous playback recovery and account state notifications.

## v2.0.1

- Corrected partial account status recognition and local Qishui login detection.
- Fixed initial theme accent color and 3D playlist shelf layering.
- Improved startup and playback reliability.

## v2.0.0

- Overhauled visual hierarchy and dynamic transitions across the UI.
- Polished Full Desktop Mode (`WorkerW`) and fullscreen interactions.
- Redesigned Home Dashboard and Search experience for long lists, recommendations, and history.
- Fixed continuous playback and track-switch stability while optimizing startup and background usage.

## v1.1.1

- **P0 Installer Safety Fix**: Defaults installation to the first available non-C drive (`D:\Mineradio` through `Z:\Mineradio`), falling back to `C:\Mineradio` only if no `D-Z` drive exists.
- Enforces dedicated `Mineradio` folder targets and safe uninstaller cleanup that deletes only known Mineradio/Electron files.
- Skips legacy unsafe uninstallers during upgrades.

## v1.1.0

- Clean-source rebuild from `resources/app`; deprecated `v1.0.10` and earlier installers.
- Added default `emily` visual snapshot, 3D playlist shelf podcast toggle & merged list option, frame-budgeted lyrics texture uploads, and advanced background/quality tier controls.

## v1.0.0 – v1.0.10

- Initial public `1.0.0` release through `1.0.10`: Home dashboard, Weather Radio, Desktop Lyrics overhaul, Cinema Camera beat-sync, custom covers/lyrics, 4 visual archive slots, and WebGL startup flow.

## v0.9.9 – v0.9.13

- Pre-1.0 public stabilization: WebGL flow-field startup animation, GitHub Releases update checker, DJ visual mode, and dual-platform integration.
