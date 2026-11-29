<p align="center">
  <img src="docs/assets/banner.svg" alt="Mineradio Global Banner" width="100%" />
</p>

<h1 align="center">Mineradio Global</h1>

<p align="center">
  <strong>Immersive 3D Cross-Platform Music &amp; Global Visual Radio Player • Windows, macOS &amp; Linux • 6 Languages • 8+ Platforms</strong>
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
    <img src="https://img.shields.io/badge/Release-v4.0.0-06b6d4?style=for-the-badge&logo=github" alt="Release v4.0.0" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-GPL--3.0-8b5cf6?style=for-the-badge" alt="License GPL-3.0" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Linux-0ea5e9?style=for-the-badge" alt="Windows | macOS | Linux" />
  <img src="https://img.shields.io/badge/Core-Pure%20Rust%20%2B%20Tauri%20v2-f97316?style=for-the-badge&logo=rust" alt="Pure Rust + Tauri v2" />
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

**Mineradio Global v4.0.0** transforms your desktop into a real-time 3D audiovisual stage—now powered by a **Pure Rust backend (`rust/app`)** and a **cross-platform Tauri v2 desktop shell (`rust/desktop`)** for **Windows, macOS (Apple Silicon & Intel), and Linux**. It combines **zero-auth global music streaming**, **30,000+ live FM/internet radio stations**, **beat-synced 3D particle stages**, **3D floating & desktop lyrics**, **Windows DWM desktop wallpaper mode**, and **smart GPU tiering up to 120 FPS**—with zero forced accounts and instant switching across **6 languages**.

> [!NOTE]
> The original Node.js + Electron implementation (`server.js`, `desktop/main.js`, `*-api.js`) is preserved in the repository as the upstream reference and parity baseline.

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

- **Pure Rust + Tauri v2 Native Architecture**
  Lightweight native system WebView shell (`rust/desktop`) paired with an embedded Axum + Tokio Rust backend (`rust/app`) and 11 modular provider/DSP crates (`rust/*-rs`)—eliminating Chromium/Node.js bundle bloat while shipping native installers for **Windows, macOS, and Linux** plus standalone server binaries.
- **Zero-Auth 8+ Global Music & 30,000+ Live Radio Providers**
  Stream immediately without mandatory logins: **YouTube Music**, **SoundCloud**, **Audius**, **Deezer**, **JioSaavn**, **NhacCuaTui**, **LRCLIB** (synced lyrics), and **Radio Browser** (30,000+ worldwide FM/internet stations by country & genre), plus optional **Spotify** integration and **Local FLAC/MP3/WAV** libraries.
- **Real-Time 3D Particle Stages & Presets**
  GPU-accelerated Three.js particle fields (`emily`, Requiem, Galaxy, Vinyl, Planet, Cylinder, Void) reactive to live frequency energy, BPM beatmaps, and album artwork depth.
- **3D Floating & Desktop Lyrics + Beat-Synced Cinema Camera**
  Crisp distance-scaled 3D stage lyrics with frame-budgeted texture uploads, standalone translucent Desktop Lyrics overlay with click-through lock, and rhythmic Cinema Camera motion.
- **Wallpaper Engine & Windows Desktop Mode**
  Native Windows `WorkerW` DWM desktop integration (`win32_wallpaper.rs`) lets Mineradio run behind your desktop icons as a live interactive music wallpaper on Windows, alongside local Wallpaper Engine video/scene indexing.
- **Visual FX Console & 3D Playlist Shelf**
  Fine-tune particle density, bloom/glow, camera shake, color palettes, glass chromaticity, and 4 custom visual save slots—plus a right-click 3D rotating Playlist Shelf.
- **6-Language Live Switching (`EN` / `VI` / `JA` / `KO` / `ZH` / `ES`)**
  Automatic OS locale detection with lossless runtime switching across English, Vietnamese, Japanese, Korean, Chinese, and Spanish without restarting playback.
- **Smart GPU Tiering + Ultra-Lite 2D Mode**
  Designed for integrated graphics and ultrabooks as well as high-refresh rigs—eliminating hidden blur overhead while keeping 100% of original frosted-glass aesthetics when active.

---

## Verified Rendering Benchmarks

Measured live on **Intel Core i5-1334U / Intel UHD Graphics (Integrated GPU, Windows 11 x64)** for the 3D WebGL stage & UI tiering engine:

| Scenario | Before Optimization | Optimized 3D Stage | Improvement & Notes |
| --- | :---: | :---: | --- |
| **Home Idle** | `34.9 FPS` | **`120.3 FPS`** | **+244.7%** — `-100%` hidden CSS/backdrop blurs while idle |
| **Active 3D + Lyrics Playback** | `18.9 FPS` | **`49.8 FPS`** | **+163.5%** — Preserves 100% original frosted glass & particle effects |
| **Ultra-Lite 2D Mode** | — | **`120.4 FPS`** | Zero-WebGL 2D fallback for ultra-low CPU/GPU & battery life |

---

## Quick Start

### Option 1 — Cross-Platform Installers & Standalone Server (Recommended)

Download the pre-built release for your OS from [GitHub Releases](https://github.com/khanhle1306uet/Mineradio-Global/releases/latest) and verify hashes against `SHA256SUMS.txt`:

| Platform | Desktop Installers | Standalone Server Binary |
| --- | --- | --- |
| **Windows (x86_64)** | `.exe` (NSIS Setup) / `.msi` | `mineradio-server-windows-x86_64.exe` |
| **macOS (Apple Silicon `aarch64` & Intel `x86_64`)** | `.dmg` / `.app.tar.gz` | `mineradio-server-macos-aarch64` / `mineradio-server-macos-x86_64` |
| **Linux (x86_64)** | `.AppImage` / `.deb` | `mineradio-server-linux-x86_64` |

> [!NOTE]
> Unsigned indie desktop releases may trigger Windows SmartScreen or macOS Gatekeeper prompts on first launch. Always download strictly from the official `khanhle1306uet/Mineradio-Global` GitHub Releases page.

### Option 2 — Build & Run from Source (Rust + Tauri v2)

**Prerequisites:**
- **Rust toolchain** (stable, edition 2024; `rustfmt` and `clippy` components)
- **Tauri CLI v2** (`cargo install tauri-cli --version "^2" --locked`) for building desktop bundles
- **Linux only:** `libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libasound2-dev`

```bash
git clone https://github.com/khanhle1306uet/Mineradio-Global.git
cd Mineradio-Global

# Run the Tauri v2 desktop app in dev mode
cargo run --manifest-path rust/desktop/Cargo.toml

# Or run the standalone Rust HTTP server (serves public/ on http://127.0.0.1:3000)
cargo run --manifest-path rust/app/Cargo.toml --release
```

To build native desktop installers for your host OS:

```bash
cd rust/desktop
cargo tauri build
```

To run the Rust formatting, lint, and test suites:

```bash
cargo fmt --manifest-path rust/app/Cargo.toml --check
cargo clippy --manifest-path rust/app/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path rust/app/Cargo.toml

cargo fmt --manifest-path rust/desktop/Cargo.toml --check
cargo clippy --manifest-path rust/desktop/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path rust/desktop/Cargo.toml
```

### Reference Node.js / Electron Runtime

The original JS implementation (`server.js`, `desktop/main.js`, `*-api.js`) remains available for reference and parity checks (`npm install`, `npm start`, `node scripts/quick-check.js`).

---

## Architecture

```mermaid
flowchart LR
  subgraph Desktop["Tauri v2 Desktop Host (rust/desktop/)"]
    DWM["Windows WorkerW / DWM Mode (cfg windows)"]
    IPC["Tauri Command Bridge & Capabilities"]
    LYR["Translucent Desktop Lyrics Window"]
    LOC["Local Library, Playlists & Custom URI Schemes"]
  end

  subgraph Backend["Pure Rust Engine (rust/app/ & rust/*-rs/)"]
    REG["providers-registry-rs"]
    SSRF["SSRF DNS/IP Guard & HLS Loopback Proxy"]
    YTDLP["ytmusic-api-rs (yt-dlp SHA-256 Resolver)"]
    DJ["dj-analyzer-rs & cuefield-rs (BPM / Beatmap)"]
  end

  subgraph Providers["Global Music & Radio Providers"]
    P1["YT Music / SoundCloud / Audius"]
    P2["Deezer / JioSaavn / NhacCuaTui"]
    P3["Radio Browser (30,000+ FM) / LRCLIB"]
    P4["Optional Spotify & Local FLAC"]
  end

  subgraph Renderer["WebView UI & 3D Stage (public/)"]
    THREE["Three.js 3D Particles & Cinema Camera"]
    FX["Visual FX Console & 3D Shelf"]
    I18N["6-Language Live i18n Engine"]
    PERF["Smart GPU Tiering & Ultra-Lite 2D"]
  end

  Desktop <-->|Tauri IPC + Helper HTTP| Renderer
  Renderer <-->|127.0.0.1 HTTP + Audio Stream| Backend
  REG --> Providers
  SSRF --> Providers
  YTDLP --> P1
```

---

## Security Hardening

Mineradio Global v4.0.0 applies defense-in-depth across network proxies, external binaries, and Tauri IPC:

- **SSRF DNS-Rebinding Protection & HLS Loopback Proxy**: Outgoing audio/HLS proxy routes (`rust/app/src/ssrf.rs`, `rust/app/src/hls.rs`) validate URLs and resolve DNS records before connecting, blocking loopback, link-local, RFC 1918 private IPv4/IPv6 ranges, and multicast addresses.
- **Fail-Closed `yt-dlp` SHA-256 Verification**: Automatic `yt-dlp` binary downloads (`rust/ytmusic-api-rs`) verify official `SHA2-256SUMS` digests and executable magic bytes before execution; mismatches abort immediately.
- **Tauri Capability Enforcement & Safe Storage**: Desktop windows use scoped Tauri v2 capabilities (`rust/desktop/capabilities/default.json`), origin-checked IPC/helper tokens, safe DOM text rendering, and local-only storage for optional user tokens/cookies.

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
