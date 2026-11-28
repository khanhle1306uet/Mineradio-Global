<p align="center">
  <img src="docs/assets/banner.svg" alt="Mineradio Global Banner" width="100%" />
</p>

<h1 align="center">Mineradio Global</h1>

<p align="center">
  <strong>Immersive 3D Windows Music &amp; Global Visual Radio Player • 6 Languages • 8+ Platforms</strong>
</p>

<p align="center">
  <strong>English</strong> |
  <a href="docs/i18n/README.vi.md">Tiếng Việt</a> |
  <a href="docs/i18n/README.ja.md">日本語</a> |
  <a href="docs/i18n/README.ko.md">한국어</a> |
  <a href="docs/i18n/README.zh.md">中文</a> |
  <a href="docs/i18n/README.es.md">Español</a>
</p>

<p align="center">
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/releases/latest">
    <img src="https://img.shields.io/badge/Release-v3.0.0-06b6d4?style=for-the-badge&logo=github" alt="Release v3.0.0" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-GPL--3.0-8b5cf6?style=for-the-badge" alt="License GPL-3.0" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-0ea5e9?style=for-the-badge&logo=windows" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Languages-6%20Locales-ec4899?style=for-the-badge" alt="6 Languages" />
  <img src="https://img.shields.io/badge/Providers-8%2B%20Global%20%26%20FM-10b981?style=for-the-badge" alt="8+ Providers" />
</p>

<p align="center">
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/stargazers">
    <img src="https://img.shields.io/github/stars/khanhle1306uet/Mineradio-Global?style=social" alt="GitHub Stars" />
  </a>
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/network/members">
    <img src="https://img.shields.io/github/forks/khanhle1306uet/Mineradio-Global?style=social" alt="GitHub Forks" />
  </a>
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/issues">
    <img src="https://img.shields.io/github/issues/khanhle1306uet/Mineradio-Global?style=flat-square&color=f43f5e" alt="GitHub Issues" />
  </a>
</p>

---

**Mineradio Global** transforms your Windows desktop into a real-time 3D audiovisual stage. Built on Electron, Three.js, and WebAudio, it combines **zero-auth global music streaming**, **30,000+ live FM/internet radio stations**, **beat-synced 3D particle stages**, **3D floating & desktop lyrics**, **Wallpaper Engine DWM desktop mode**, and **smart GPU tiering up to 120 FPS**—with zero forced accounts and instant switching across **6 languages**.

---

## Visual Showcase

| Home Dashboard (English) | 3D Particle Stage & Floating Lyrics |
| :---: | :---: |
| ![Mineradio Global Home Dashboard](docs/assets/screenshots/home-en.png) | ![3D Particle Stage and Floating Lyrics](docs/assets/screenshots/stage-3d-lyrics.png) |
| **Global Live Radio & Discovery** | **Real-time Visual FX Console** |
| ![Global Radio Browser and Providers](docs/assets/screenshots/global-radio.png) | ![Visual FX Console](docs/assets/screenshots/fx-console.png) |

<p align="center">
  <img src="docs/assets/readme/cinema-beat-smoke.png" alt="Beat-Synced Cinema Camera Stage" width="92%" />
  <br />
  <sub><em>Beat-Synced Cinema Camera &amp; Atmospheric Smoke Particle Stage</em></sub>
</p>

---

## Key Highlights

- **Zero-Auth 8+ Global Music & 30,000+ Live Radio Providers**
  Stream immediately without mandatory logins: **YouTube Music**, **SoundCloud**, **Audius**, **Deezer**, **JioSaavn**, **NhacCuaTui**, **LRCLIB** (synced lyrics), and **Radio Browser** (30,000+ worldwide FM/internet stations by country & genre), plus optional **Spotify** integration and **Local FLAC/MP3/WAV** libraries.
- **Real-Time 3D Particle Stages & Presets**
  GPU-accelerated Three.js particle fields (`emily`, Requiem, Galaxy, Vinyl, Planet, Cylinder, Void) reactive to live frequency energy, BPM beatmaps, and album artwork depth.
- **3D Floating & Desktop Lyrics + Beat-Synced Cinema Camera**
  Crisp distance-scaled 3D stage lyrics with frame-budgeted texture uploads, standalone translucent Desktop Lyrics overlay with click-through lock, and rhythmic Cinema Camera motion.
- **Wallpaper Engine & Full Windows Desktop Mode**
  Native Windows `WorkerW` DWM desktop integration lets Mineradio run behind your desktop icons as a live interactive music wallpaper, alongside local Wallpaper Engine video/scene indexing.
- **Visual FX Console & 3D Playlist Shelf**
  Fine-tune particle density, bloom/glow, camera shake, color palettes, glass chromaticity, and 4 custom visual save slots—plus a right-click 3D rotating Playlist Shelf.
- **6-Language Live Switching (`EN` / `VI` / `JA` / `KO` / `ZH` / `ES`)**
  Automatic OS locale detection with lossless runtime switching across English, Vietnamese, Japanese, Korean, Chinese, and Spanish without restarting playback.
- **Smart GPU Tiering + Ultra-Lite 2D Mode**
  Designed for integrated graphics and ultrabooks as well as high-refresh rigs—eliminating hidden blur overhead while keeping 100% of original frosted-glass aesthetics when active.

---

## Verified Performance Benchmarks

Measured live on **Intel Core i5-1334U / Intel UHD Graphics (Integrated GPU, Windows 11 x64)**:

| Scenario | Before Optimization | Mineradio Global v3.0.0 | Improvement & Notes |
| --- | :---: | :---: | --- |
| **Home Idle** | `34.9 FPS` | **`120.3 FPS`** | **+244.7%** — `-100%` hidden CSS/backdrop blurs while idle |
| **Active 3D + Lyrics Playback** | `18.9 FPS` | **`49.8 FPS`** | **+163.5%** — Preserves 100% original frosted glass & particle effects |
| **Ultra-Lite 2D Mode** | — | **`120.4 FPS`** | Zero-WebGL 2D fallback for ultra-low CPU/GPU & battery life |

---

## Quick Start

### Option 1 — 1-Click Windows Installer (Recommended)

1. Download **`Mineradio-Global-3.0.0-Setup.exe`** from the [GitHub Releases](https://github.com/khanhle1306uet/Mineradio-Global/releases/latest) page.
2. Verify the installer hash against the release `SHA256SUMS.txt` if desired.
3. Run the installer (defaults safely to a dedicated `Mineradio` folder on a non-`C:` drive when available, or `C:\Mineradio`) and launch **Mineradio Global**.

> [!NOTE]
> Unverified/unsigned indie Electron installers may trigger a Windows SmartScreen prompt on first launch. Always download strictly from the official `khanhle1306uet/Mineradio-Global` GitHub Releases page.

### Option 2 — Run & Build from Source

**Prerequisites:** [Node.js](https://nodejs.org/) `20+` (developed & verified on Node `24.x`), Windows 10/11 x64.

```bash
git clone https://github.com/khanhle1306uet/Mineradio-Global.git
cd Mineradio-Global
npm install
npm start
```

To build the Windows NSIS installer (`dist/Mineradio-Global-3.0.0-Setup.exe`):

```bash
npm run build:win
```

To run the static and unit verification suite:

```bash
node scripts/quick-check.js
```

---

## Architecture

```mermaid
flowchart LR
  subgraph Electron["Electron Desktop Host (desktop/main.js)"]
    DWM["Windows WorkerW / DWM Desktop Mode"]
    IPC["Trusted IPC Bridge & Window Lifecycle"]
    LYR["Translucent Desktop Lyrics Window"]
  end

  subgraph Backend["Local Node.js Engine (server.js)"]
    REG["Unified Providers Registry"]
    SSRF["SSRF DNS-Rebinding Guard & HLS Loopback Proxy"]
    YTDLP["yt-dlp SHA-256 Verified Resolver"]
    DJ["BPM / Beatmap Analyzer"]
  end

  subgraph Providers["Global Music & Radio Providers"]
    P1["YT Music / SoundCloud / Audius"]
    P2["Deezer / JioSaavn / NhacCuaTui"]
    P3["Radio Browser (30,000+ FM) / LRCLIB"]
    P4["Optional Spotify & Local FLAC"]
  end

  subgraph Renderer["Renderer UI & 3D Stage (public/)"]
    THREE["Three.js 3D Particles & Cinema Camera"]
    FX["Visual FX Console & 3D Shelf"]
    I18N["6-Language Live i18n Engine"]
    PERF["Smart GPU Tiering & Ultra-Lite 2D"]
  end

  Electron <-->|contextIsolation IPC| Renderer
  Renderer <-->|127.0.0.1 HTTP + Audio Stream| Backend
  REG --> Providers
  SSRF --> Providers
  YTDLP --> P1
```

---

## Security Hardening

Mineradio Global v3.0.0 applies defense-in-depth across network proxies, external binaries, and Electron IPC:

- **SSRF DNS-Rebinding Protection & HLS Loopback Proxy**: Outgoing audio/HLS proxy routes validate URLs and resolve DNS records (`dns.lookup(..., { all: true })`) before connecting, blocking loopback, link-local, RFC 1918 private IPv4/IPv6 ranges, and multicast addresses.
- **Fail-Closed `yt-dlp` SHA-256 Verification**: Automatic `yt-dlp` binary downloads are verified against official `SHA2-256SUMS` digests and executable magic bytes before execution; mismatches abort immediately.
- **DOM XSS & IPC Trust Enforcement**: Browser views enforce `contextIsolation: true`, strict IPC sender verification, safe text rendering, and local-only storage for optional user tokens/cookies (never committed or transmitted).

See [SECURITY.md](SECURITY.md) and [PRIVACY.md](PRIVACY.md) for full details and vulnerability reporting instructions.

---

## Star History

<p align="center">
  <a href="https://star-history.com/#khanhle1306uet/Mineradio-Global&Date">
    <img src="https://api.star-history.com/svg?repos=khanhle1306uet/Mineradio-Global&type=Date" alt="Star History Chart" width="85%" />
  </a>
</p>

---

## Contributing

Contributions, bug reports, translations, and new zero-auth provider integrations are warmly welcome!

- Read [CONTRIBUTING.md](CONTRIBUTING.md) for setup, coding standards, and testing instructions.
- Review our [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) before participating.
- Open a [Bug Report](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=bug_report.yml), [Feature Request](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=feature_request.yml), or [Provider Request](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=provider_request.yml).

---

## Upstream Attribution & Credits

**Mineradio Global** is maintained by **Khanh Le ([@khanhle1306uet](https://github.com/khanhle1306uet))** and builds upon the original **[Mineradio](https://github.com/XxHuberrr/Mineradio-paused)** created by **XxHuberrr**, whose visual direction, MR logo, 3D particle stages, and cinema camera architecture made this project possible.

We also gratefully acknowledge **emily** (co-creator of the early visual direction and `emily` preset), the upstream community contributors (**SLYysl/cuefield-mineradio**, **ww085213/Mineradio-LX-Music**, **Wx2yZx/Mineradio-Qishui-QR-Login**), and early testers. Full third-party attributions and licenses are documented in [NOTICE.md](NOTICE.md) and [docs/THIRD_PARTY_PORTS.md](docs/THIRD_PARTY_PORTS.md).

---

## License

Licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**. See [LICENSE](LICENSE) for the full license text.

> Mineradio Global is an independent open-source client and is not affiliated with YouTube Music, SoundCloud, Audius, Deezer, JioSaavn, NhacCuaTui, Spotify, or any third-party radio broadcaster. Users are responsible for complying with the terms of service and copyright rules of all third-party services.
