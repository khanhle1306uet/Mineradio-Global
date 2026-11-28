# Contributing to Mineradio Global

Thank you for your interest in contributing to **Mineradio Global**! Whether you are adding a new zero-auth music provider, improving 3D particle stages, refining translations, or fixing bugs, your help makes the project better for listeners worldwide.

## Code of Conduct

All contributors and maintainers are expected to follow our [Code of Conduct](./CODE_OF_CONDUCT.md).

## Development Setup

### Prerequisites

- **OS**: Windows 10 / Windows 11 (x64) for full Electron + DWM Desktop Mode testing (unit tests also run on Node.js cross-platform)
- **Node.js**: `20+` (CI and v3.0.0 development target **Node 24 LTS**)
- **Git**

### Clone & Run

```bash
git clone https://github.com/khanhle1306uet/Mineradio-Global.git
cd Mineradio-Global
npm install
npm start
```

### Build Windows Installer

```bash
npm run build:win
```

Installer artifacts are written to `dist/` (gitignored).

## Repository Architecture Overview

- `desktop/` — Electron main process (`main.js`), preloads, Windows `WorkerW` DWM desktop mode, Wallpaper Engine library metadata indexer
- `server.js` — Local Express/HTTP backend, SSRF protection, HLS loopback proxy, API routes
- `providers-registry.js` & `*-api.js` — Modular music & live radio adapters (`ytmusic`, `soundcloud`, `audius`, `deezer`, `jiosaavn`, `nct`, `lrclib`, `radiobrowser`, `spotify`)
- `public/js/modules/` — Frontend modular runtime (state & i18n, WebGL/Three.js 3D scene, particle stages, playback, lyrics, FX console, account UI)
- `public/locales/` — Runtime UI dictionaries (`en.json`, `vi.json`, `ja.json`, `ko.json`, `zh.json`, `es.json`)
- `tests/` — Node `node:test` unit, regression, security, localization, and performance tests

## Coding & Quality Guidelines

### 1. Zero-Auth & Normalized Provider Contract

New music/radio adapters (`*-api.js`) should avoid mandatory login barriers where public endpoints exist, use Node's built-in `fetch` with `AbortSignal.timeout(10000)` and `http`/`https` validation, and return normalized track objects:

```js
{
  id, provider, source, providerSongId,
  name, title, artist, artists, album, albumId,
  cover, picUrl, duration, dt, // duration & dt in integer milliseconds
  playable, url, isLiveStream, country, tags
}
```

### 2. Internationalization & Zero Accidental CJK Policy

- All UI strings must go through `public/locales/{en,vi,ja,ko,zh,es}.json` and `window.t()` / `applyAppI18n()`.
- Maintain **100% key and phrase parity** across all 6 locale JSON files.
- **Do not** hardcode non-ASCII UI text or CJK literals inside `.js`, `.html`, `.css`, or `.nsh` application source files (`tests/vietnamese-localization-audit.test.js` enforces this check).

### 3. Performance & Low-Spec First

- Never introduce NVIDIA/RTX-only runtime dependencies or unconditionally disable fallback renderers.
- Any new visual layer or animation must respect `Smart GPU Tiering`, pause/throttle when minimized or hidden, and degrade cleanly in `Ultra-Lite 2D` mode.

### 4. Security Hygiene

- Validate and sanitize all external URLs (no private IP/SSRF bypasses).
- Never use unsafe HTML injection (`innerHTML` with untrusted provider strings) — escape or use `textContent`.
- Never commit `.cookie`, `.spotify-*.json`, tokens, logs, or build artifacts.

## Running Tests

Before opening a Pull Request, run the verification scripts and relevant tests:

```bash
node scripts/quick-check.js
node --test tests/i18n-engine.test.js
node --test tests/vietnamese-localization-audit.test.js
node --test tests/global-providers.test.js
node --test tests/performance-engine.test.js
```

## Pull Request Process

1. Fork the repository and create a feature branch from `main` (e.g., `feat/provider-bandcamp` or `fix/lyrics-sync`).
2. Keep PRs focused, clean, and well-tested.
3. Fill out the [Pull Request Template](./.github/PULL_REQUEST_TEMPLATE.md) completely, including screenshots for UI/visual changes and benchmark notes for performance changes.
4. Ensure all GitHub Actions CI checks pass.
