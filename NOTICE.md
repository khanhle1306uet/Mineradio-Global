# NOTICE

**Mineradio Global** is licensed under the GNU General Public License v3.0 (`GPL-3.0-only`). See [LICENSE](./LICENSE) for full terms.

## Upstream Project Attribution

Mineradio Global is derived from and prominently credits the original **Mineradio** project:

- **Upstream Repository**: [https://github.com/XxHuberrr/Mineradio-paused](https://github.com/XxHuberrr/Mineradio-paused)
- **Original Author & Creator**: **XxHuberrr** (`Copyright (C) 2026 XxHuberrr`)
- **International Edition & Global Fork Maintainer (v3.0.0+)**: **Khanh Le** ([@khanhle1306uet](https://github.com/khanhle1306uet)) — [https://github.com/khanhle1306uet/Mineradio-Global](https://github.com/khanhle1306uet/Mineradio-Global)

## Third-party Libraries

- Electron
- Three.js
- GSAP
- music-tempo
- music-metadata
- youtubei.js
- qrcode
- ffmpeg-static
- mpg123-decoder
- NeteaseCloudMusicApi (upstream heritage attribution)

## Community Contributions (Upstream Ports)

- Cuefield AutoMix planner/runtime: adapted for experimental local testing from [SLYysl/cuefield-mineradio](https://github.com/SLYysl/cuefield-mineradio) at revision `c16f05a0bc731a49da7d42c135337fcac58f6dba` (GPL-3.0). The optional remote-feedback component from that repository is not included; Mineradio stores Cuefield ratings locally in the current user's data directory.
- Wallpaper Engine local-library detection and import UX: independently adapted from the approach used by [ww085213/Mineradio-LX-Music](https://github.com/ww085213/Mineradio-LX-Music) at commit `a5ef80a219709080700be5b1d00f1ea71a5a2576` (GPL-3.0). Mineradio only indexes local `project.json` metadata; it does not execute imported Web/Application projects or replace the user's existing background-media settings.
- Full-desktop main-window mode and home-dashboard information hierarchy: initially adapted from [ww085213/Mineradio-LX-Music](https://github.com/ww085213/Mineradio-LX-Music) at commit `82826df814c32853d99697c0ee60f749a2fcad79`, with the homepage refreshed against `812e2dc2e18bbc263e61dbd0206cb765e003d6e9` (GPL-3.0). Mineradio keeps its own provider, queue, playlist, listening-history, WorkerW validation, DPI, lifecycle, and cleanup implementations; see `docs/THIRD_PARTY_PORTS.md` in the corresponding source distribution.
- Qishui Passport Web QR authentication bridge: focused port from [Wx2yZx/Mineradio-Qishui-QR-Login](https://github.com/Wx2yZx/Mineradio-Qishui-QR-Login) at commit `aaadaab7d011714f94fbe45b382ba8dcc7cf17b9` (declared `GPL-3.0-only`). Only the official QR create/poll, security-signing host, session persistence, and second-verification path are integrated; Mineradio keeps its own catalogue, playlist, entitlement, and playback adapters. The bundled ByteDance/Qishui web security runtime resources remain the property of their respective rights holders and are used only to interoperate with the user's own official account session.

## v3.0.0 International Providers & Localization Notes

Mineradio Global v3.0.0 introduces zero-dependency international streaming, radio, and multi-language capabilities:

- **Global Music & Lyrics Providers**: YouTube Music (`ytmusic-api.js`), SoundCloud (`soundcloud-api.js`), Audius (`audius-api.js`), Deezer (`deezer-api.js`), JioSaavn (`jiosaavn-api.js`), NhacCuaTui (`nct-api.js`), LRCLIB (`lrclib-api.js`), and optional user-configured Spotify (`spotify-api.js`) + Local FLAC/audio library support.
- **Global Live FM/Internet Radio**: Radio Browser API (`radiobrowser-api.js`), connecting to community-maintained public Radio Browser mirrors for 30,000+ live stations worldwide.
- **6-Language Runtime Localization (`EN` / `VI` / `JA` / `KO` / `ZH` / `ES`)**: Zero-dependency client-side i18n engine (`public/js/modules/00-state/00a-i18n.js`) and JSON locale dictionaries (`public/locales/*.json`) with automatic OS language detection and lossless live switching.
- **Performance & Security Hardening**: Smart GPU tiering, Ultra-Lite 2D mode, SSRF DNS-rebinding guards, loopback HLS proxying, and fail-closed `yt-dlp` SHA-256 verification.

## Third-party Services

Mineradio Global interacts with public endpoints and user-authorized third-party music services (including YouTube Music, SoundCloud, Audius, Deezer, JioSaavn, NhacCuaTui, LRCLIB, Radio Browser, and optionally Spotify, NetEase Cloud Music, or QQ Music in legacy/user-session paths).

Mineradio Global is **not** an official client of any of these services and is not affiliated with any music platform, record label, or broadcaster. Users must comply with each service's terms of service, copyright laws, and membership rules.

## Original Design & Early Contributors

The Mineradio name, MR Logo, UI visual design, startup flow direction, particle visual experience, and cinema camera system expression originated with **XxHuberrr**.

Special thanks to **emily** as a co-creator and inspiration for Mineradio's early visual direction and the `emily` visual preset.

Thanks also to early community testers and contributors: 小天才e宝, 应春日, 锋将军, 軌跡, 林中, 骊, 风痕, and 花椰菜🥦 for early testing, feedback, and release preparation.
