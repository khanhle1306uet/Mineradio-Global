# Audio DSP & Cuefield Transition Research Report

Target scope for porting `dj-analyzer.js` (1,061 lines) and `cuefield/` (19 files, 6,484 lines total) from Node.js to pure Rust (`rust/app`), verified against `server.js`, `tests/cuefield-mineradio-integration.test.js`, `tests/cuefield-transition-runtime.test.js`, and `C:\Users\ADMIN\.agents\skills\rust-anything\languages\typescript.md`.

---

## 1. `dj-analyzer.js` — Exports, Data Structures, Constants & DSP Algorithms

### 1.1 Module Constants & Dependencies
- **Imports** (`dj-analyzer.js:1-2, 565, 951`):
  - Built-in `net` (`net.isIP`), `dns.promises` (`dns.lookup`).
  - Dynamic ESM import of `mpg123-decoder` (`const { MPEGDecoder } = await import('mpg123-decoder')`) inside `decodePodcastDjEnergyRange` (`dj-analyzer.js:565`) and `analyzePodcastDjStreamFull` (`dj-analyzer.js:951`). In `package.json:115`, `"mpg123-decoder": "^1.0.3"`.
- **Top-level Constants** (`dj-analyzer.js:4-7`):
  - `DEFAULT_UA`: Chrome 120 Win64 User-Agent string (`dj-analyzer.js:4`).
  - `FULL_STREAM_QUALITY_LIMIT_SEC = 7200` (2 hours; `dj-analyzer.js:5`).
  - `DNS_LOOKUP_TIMEOUT_MS = 4000` (`dj-analyzer.js:6`).
  - `FETCH_CONNECT_TIMEOUT_MS = 15000` (`dj-analyzer.js:7`).
- **Mutable Test Hook**: `runtime = { fetch: (...args) => globalThis.fetch(...args) }` (`dj-analyzer.js:9-11`).

### 1.2 Exports (`dj-analyzer.js:1048-1061`)
Public exports:
1. `analyzePodcastDjStream(audioUrl, opts)` (`dj-analyzer.js:924-947`)
2. `analyzePodcastDjIntro(audioUrl, opts)` (`dj-analyzer.js:666-701`)
3. `analyzePodcastDjRangeSamples(audioUrl, opts)` (`dj-analyzer.js:703-922`)
4. `decodePodcastDjEnergyRange(audioUrl, opts)` (`dj-analyzer.js:563-664`)
5. `buildBeatMapFromLowEnergy(lowEnergy, hitEnergy, hopSec, durationSec)` (`dj-analyzer.js:245-561`)

Test-only exports under `_test` (`dj-analyzer.js:1054-1060`):
- `runtime`, `isSafePublicHttpUrl`, `isSafePublicHostAndUrl`, `fetchSafeRedirectUrl`, `audioFetchHeadersFor`.

Used by `server.js:29, 3983-4005` (`GET /api/podcast/dj-beatmap`):
- If query `intro > 0`, calls `analyzePodcastDjIntro(audioUrl, { durationSec, introSec, userAgent: UA })`.
- Otherwise calls `analyzePodcastDjStream(audioUrl, { durationSec, userAgent: UA })`.

### 1.3 SSRF Protection & Streaming HTTP Fetch (`dj-analyzer.js:13-181`)
1. `isPrivateIpv4Octets(a, b)` (`dj-analyzer.js:13-23`): blocks `0.0.0.0/8`, `10.0.0.0/8`, `127.0.0.0/8`, `169.254.0.0/16`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10` (CGNAT), and `>= 224` (multicast/reserved).
2. `isPrivateOrLocalIp(host)` (`dj-analyzer.js:25-64`): strips `%zone`, checks IPv4 octets and IPv6 (`::`, `::1`, `::ffff:` IPv4-mapped dotted or hex `hi:lo`, ULA `fc00::/7` via `(firstVal & 0xfe00) === 0xfc00`, link-local `fe80::/10` via `(firstVal & 0xffc0) === 0xfe80`, multicast `ff00::/8` via `(firstVal & 0xff00) === 0xff00`).
3. `isSafePublicHttpUrl(rawUrl)` (`dj-analyzer.js:66-85`): rejects non-HTTP(S), embedded `username`/`password`, `%` in host, `localhost`, `.localhost`, `.local`, and private IP literals.
4. `isSafePublicHostAndUrl(rawUrl)` (`dj-analyzer.js:87-121`): runs `dns.lookup(host, { all: true })` with `DNS_LOOKUP_TIMEOUT_MS` (4000 ms) race; every resolved IP must pass `!isPrivateOrLocalIp(ip)`.
5. `audioFetchHeadersFor(audioUrl, opts)` (`dj-analyzer.js:123-138`): sets `User-Agent`, adds `Referer: https://www.nhaccuatui.com/` for `nct.vn`/`nhaccuatui.com`, `Referer: https://soundcloud.com/` for `sndcdn.com`/`soundcloud.com`, and optional `Range`.
6. `fetchSafeRedirectUrl(targetUrl, buildHeaders, timeoutMs, maxRedirects = 5, method = 'GET')` (`dj-analyzer.js:150-181`): validates every hop (up to 5 redirects, i.e., `i <= maxRedirects` = 6 iterations) with `isSafePublicHostAndUrl`; throws `Error('BLOCKED_UNSAFE_AUDIO_URL')` / `Error('BLOCKED_UNSAFE_REDIRECT_URL')` with `err.code = 'SSRF_BLOCKED'`, `err.statusCode = 403`, or `Error('TOO_MANY_REDIRECTS')` (`err.code = 'TOO_MANY_REDIRECTS'`). Note `fetchWithConnectTimeout` (`dj-analyzer.js:140-148`) uses `AbortController` with `15000` ms connect timeout.

### 1.4 `mpg123-decoder` Usage, PCM Sample Rates, Channels & Filtering
Both `decodePodcastDjEnergyRange` (`dj-analyzer.js:563-664`) and `analyzePodcastDjStreamFull` (`dj-analyzer.js:949-1046`) duplicate the same decoder + filter loop:
1. **Decoder initialization**: `new MPEGDecoder({ enableGapless: false })`, `await decoder.ready`, wrapped in `try { ... } finally { decoder.free(); }`.
2. **Hop selection**:
   - `decodePodcastDjEnergyRange`: `hopSec = durationHint > 4200 ? 0.0125 : 0.010` (`dj-analyzer.js:570`).
   - `analyzePodcastDjStreamFull`: `hopSec = durationHint > 9000 ? 0.0125 : 0.010` (`dj-analyzer.js:956`).
3. **Downsampling / Decimation (`initFilters(sampleRate)`, `dj-analyzer.js:586-593, 971-978`)**:
   - Triggered on first non-empty decoded frame (`if (effectiveSr) return;`).
   - `sampleStep = sampleRate >= 44100 ? 4 : (sampleRate >= 32000 ? 3 : 2)` (e.g., 44.1 kHz -> 11,025 Hz, 48 kHz -> 12,000 Hz, 32 kHz -> 10,666.67 Hz, 22.05 kHz -> 11,025 Hz).
   - `effectiveSr = sampleRate / sampleStep`.
   - `hopSize = Math.max(80, Math.floor(effectiveSr * hopSec))`.
   - **Biquad bandpass chain** (`makeBiquad`, `dj-analyzer.js:213-234`, Direct Form I `runBiquad`, `dj-analyzer.js:236-243`):
     - Highpass: `freq = 32 Hz`, `Q = 0.72` at `effectiveSr`.
     - Lowpass: `freq = 178 Hz`, `Q = 0.82` at `effectiveSr`.
     - Frequency clamped to `[8, sr * 0.45]`. RBJ Audio EQ Cookbook formulas (`w0 = 2*PI*freq/sr`, `alpha = sin(w0)/(2*q)`).
4. **Channel downmix & Energy framing (`processDecoded`, `dj-analyzer.js:604-622, 989-1007`)**:
   - `mpg123-decoder` outputs planar `Float32Array[]` in `result.channelData` with `result.samplesDecoded` and `result.sampleRate` (defaults to `44100` if falsy).
   - Mono mixdown at decimated indices `i = 0, sampleStep, 2*sampleStep, ... < n`:
     - If `right` channel exists: `x = ((left[i] || 0) + (right[i] || 0)) * 0.5`; else `left[i] || 0`.
   - Cascade: `y = runBiquad(lp, runBiquad(hp, x))`.
   - Accumulates `frameSum += y * y` and `framePeak = max(framePeak, |y|)`.
   - When `frameCount >= hopSize`: `pushFrame()` appends `sqrt(frameSum / count)` to `lowEnergy` and `framePeak` to `hitEnergy`.
   - `decodePodcastDjEnergyRange` supports `opts.range` (`Range` header) and early abort when `limitSec && effectiveSr && effectiveSamples / effectiveSr >= limitSec` (`dj-analyzer.js:639-642`), canceling the `ReadableStream` reader.
   - At EOF, flushes `decoder.decode(new Uint8Array(0))` and flushes any remaining `frameCount > 0` (`dj-analyzer.js:645-646, 1025-1027`).
   - Every 12 chunks, yields to the Node event loop (`setImmediate`, `dj-analyzer.js:643, 1023`).

### 1.5 Beatmap, Onset, BPM/Step, Grid & Energy Analysis (`buildBeatMapFromLowEnergy`, `dj-analyzer.js:245-561`)
1. **Empty guard (`nFrames < 20`, `dj-analyzer.js:247-258`)**: returns `{ kicks: [], beats: [], pulseBeats: [], cameraBeats: [], duration: durationSec || 0, visualBeatCount: 0, tempoSource: 'podcast-dj-server-empty', analyzedAt }`.
2. **3-tap Triangular Smoothing (`bandAt(arr, idx)`, `dj-analyzer.js:260-266`)**: `(arr[idx-1] + 2*arr[idx] + arr[idx+1]) * 0.25`.
3. **Percentile Energy Normalization (`percentile`, `dj-analyzer.js:192-206, 268-272`)**:
   - Samples up to `maxSamples = 16000` evenly via `Math.floor(i * (len - 1) / (maxSamples - 1))`, sorts ascending, picks `Math.floor(sample.length * p)` (fallback `0.001` if 0/falsy!).
   - `lowFloor = max(0.0004, P22(lowEnergy))`, `lowMid = max(lowFloor + 0.0002, P58)`, `lowRef = max(lowMid + 0.0002, P86)`, `lowCeil = max(lowRef + 0.0004, P96)`, `hitRef = max(0.0004, P86(hitEnergy))`.
4. **Onset Function (`Float32Array(nFrames)`, `dj-analyzer.js:274-281`)**:
   - For `i = 4 .. nFrames - 1`:
     - `prev = 0.62*low[i-1] + 0.28*low[i-2] + 0.10*low[i-3]`
     - `lowRise = max(0, low[i] - prev)`
     - `wideRise = max(0, 0.5*(low[i]+low[i-1]) - 0.5*(low[i-3]+low[i-4]))`
     - `peakRise = max(0, hit[i] - 0.84*hit[i-2])`
     - `onset[i] = lowRise * 1.72 + wideRise * 0.86 + peakRise * 0.10` (stored in `Float32Array`, i.e., `f32` precision!).
5. **Adaptive Peak Picking (`dj-analyzer.js:283-335`)**:
   - Sliding window `winN = max(52, round(0.82 / hopSec))`, `minFrameGap = max(18, round(0.215 / hopSec))`.
   - For `f = winN + 4 .. nFrames - 5`:
     - `th = mean + std * 1.66 + lowRef * 0.0038`
     - Local maximum `o > th && o >= onset[f-1] && o > onset[f+1]`, refined over `[f-2, f+3]` maximizing `onset[pf] + 0.10 * lowEnergy[pf]`.
     - Computes `lowTone`, `hitTone`, `lowRel`, `score`, and `power = score*0.56 + clamp01((lowTone-0.22)/1.42)^0.82 * 0.34 + min(1.5, hitTone)*0.08 + lowRel*0.10`.
     - Filters `score > 0.16 && (lowTone > 0.32 || lowRel > 0.22 || hitTone > 0.52)`; deduplicates within `minFrameGap` keeping higher `power`.
   - If `candidates.length === 0`, returns `tempoSource: 'podcast-dj-server-empty'` (`dj-analyzer.js:337-348`).
6. **Tempo / Step Estimation (`estimateStep`, `dj-analyzer.js:358-394`)**:
   - `strong` = candidates with `power >= P50 && lowTone > 0.34` (fallback all candidates if `< 16`).
   - Histogram over 6 ms bins (`bin = 0.006`) for inter-onset intervals `rawGap` in `[0.24, 2.55]` s across up to `ai + 9` neighbors, divided by `div = 1..6` where `g = rawGap / div` in `[0.31, 0.86]` s (~70–193 BPM).
   - Weight: `sqrt(max(0.001, power[ai] * power[bi])) / sqrt((bi - ai) * div)`.
   - Neighbor smoothing on histogram keys: `hist[k] + 0.72*hist[k-1] + 0.72*hist[k+1]`.
   - `globalStep = clampRange(estimateStep(strong) || estimateStep(candidates) || 0.50, 0.32, 0.86)`.
7. **Phase Anchoring & Half-Step Disambiguation (`dj-analyzer.js:412-451`)**:
   - Evaluates up to first 72 `strong` candidates in `[0, min(duration, 180))` via `scorePhase(anchorTime, globalStep)`.
   - Checks `halfStep = globalStep * 0.5`: if `halfStep >= 0.31` and `scorePhase(bestAnchor, halfStep) > bestAnchorScore * 1.04`, adopts `halfStep`.
   - Rewinds `anchor` back by `globalStep` while `anchor - globalStep > 0.05`.
8. **Section Tempo Tracking (`dj-analyzer.js:453-470`)**:
   - `sectionLen = duration > 3600 ? 96 : 72` seconds; smooths local step (`0.30 * localStep + 0.70 * prevStep`), clamped within `[0.94, 1.06]` of `prevStep` and `[0.86, 1.14]` of `globalStep`.
9. **Beat Grid Generation (`dj-analyzer.js:472-541`)**:
   - Steps from `anchor` to `duration - 0.04` by `localStep`, snapping partially (`timingPull`) toward `nearestCandidate` in `winSec = clamp(localStep*0.20, 0.060, 0.135)`.
   - Assigns `slot = gridIndex % 4` -> `combo` in `['downbeat', 'push', 'drop', 'rebound']` (upgraded to `'accent'` if `kickRel > 0.84 && combo !== 'downbeat'`).
   - Emits full beat objects (`time`, `strength`, `confidence`, `impact`, `primary`, `camera`, `pulse`, `tone: 'podcast-dj-server-low-grid'`, `low`, `body`, `snap`, `mass`, `sharpness`, `combo`, `step`, `index`, `dj`, `grid`, `kickOnly`, `server`), plus `kicks`, `cameraBeats`, `pulseBeats`, `gridStep`, `sectionSteps`, `tempoSource: 'podcast-dj-server-low-offline'`, `duration`, `visualBeatCount`, `analyzedAt`, `debug`.

### 1.6 Multi-Mode Orchestration & Fallback Paths (`dj-analyzer.js:666-947`)
- **`analyzePodcastDjIntro` (`dj-analyzer.js:666-701`)**:
  - Validates URL via `isSafePublicHostAndUrl` (403 `SSRF_BLOCKED` on failure).
  - `introSec = clampRange(Number(opts.introSec) || 180, 90, 240)`; calls `decodePodcastDjEnergyRange` with `limitSec: introSec + 8`, slices to `frameLimit`, sets `partial: true`, `partialUntilSec`, `fullDuration`, `tempoSource: 'podcast-dj-server-intro-offline'`.
- **`analyzePodcastDjStream` (`dj-analyzer.js:924-947`)**:
  - Validates URL (`SSRF_BLOCKED` 403 on failure).
  - If `3300 < durationSec <= 7200`: tries `analyzePodcastDjStreamFull` (`preferQualityFullStream: true`); on error, logs warning and **falls back** to `analyzePodcastDjRangeSamples`.
  - If `durationSec > 7200`: calls `analyzePodcastDjRangeSamples`.
  - Otherwise (`<= 3300` or `0`): calls `analyzePodcastDjStreamFull`.
- **`analyzePodcastDjRangeSamples` (`dj-analyzer.js:703-922`)**:
  - Requires `duration > 0` (else throws `Error('Long podcast analysis needs duration')`).
  - Sends `HEAD` request via `fetchSafeRedirectUrl` to read `content-length`. On non-SSRF error or `contentLength === 0`, **falls back** to `analyzePodcastDjStreamFull` (`dj-analyzer.js:718-724`).
  - Samples `8` (`<= 9000s`), `10` (`9000..14400s`), or `12` (`> 14400s`) byte ranges (`sampleWindow` = 96/88/82 s) using HTTP `Range: bytes=start-end`.
  - Keeps maps with `visualBeatCount >= 8 && gridStep`. If none succeed, returns `tempoSource: 'podcast-dj-server-range-empty'` (`dj-analyzer.js:759-770`).
  - Computes weighted circular mean phase (`phaseFromMap`) and interpolates energy profiles (`profileAt`) across sections, emitting synthetic `sampled: true` grid beats with `tempoSource: 'podcast-dj-server-range-offline'`.

---

## 2. `cuefield/` — All 19 Modules, Dependency Graph, JSONL Log, Planner & Math

### 2.1 Dependency Order (Topological Wave Order)
No circular dependencies exist inside `cuefield/`. The strict topological port order is:

| Wave | File | Lines | Internal `cuefield/` Dependencies | External Node / Builtin Deps |
| :--- | :--- | ---: | :--- | :--- |
| **0 (Leaf)** | `cuefield/version.js` | 91 | None | `node:crypto`, `node:fs`, `node:path` |
| **0 (Leaf)** | `cuefield/planner-contracts.js` | 81 | None | None |
| **0 (Leaf)** | `cuefield/boundary-evidence.js` | 104 | None | None |
| **0 (Leaf)** | `cuefield/lrc-anchors.js` | 131 | None | None |
| **0 (Leaf)** | `cuefield/lyric-link.js` | 106 | None | None |
| **0 (Leaf)** | `cuefield/adapter-mineradio.js` | 186 | None | None |
| **0 (Leaf)** | `cuefield/shadow-diagnostics.js` | 213 | None | None |
| **0 (Leaf)** | `cuefield/transition-evaluator.js` | 273 | None | None |
| **0 (Leaf)** | `cuefield/transition-router.js` | 218 | None | None |
| **0 (Leaf)** | `cuefield/feedback-log.js` | 466 | None | `fs`, `path` |
| **1** | `cuefield/cue-profile.js` | 218 | `shadow-diagnostics` | None |
| **1** | `cuefield/section-candidates.js` | 346 | `transition-evaluator` | None |
| **1** | `cuefield/transition-artifact.js` | 196 | `feedback-log` | `node:crypto` |
| **2** | `cuefield/musical-profile.js` | 189 | `cue-profile` | None |
| **2** | `cuefield/structure-map.js` | 307 | `cue-profile` | None |
| **2** | `cuefield/bridge-planner.js` | 202 | `cue-profile` | None |
| **3** | `cuefield/recipe-planner.js` | 1287 | `cue-profile`, `musical-profile`, `planner-contracts` | None |
| **4** | `cuefield/transition-window-planner.js` | 1352 | `cue-profile`, `recipe-planner`, `section-candidates`, `transition-router`, `musical-profile`, `planner-contracts`, `boundary-evidence` | None |
| **5 (Facade)** | `cuefield/mineradio-bridge.js` | 717 | `section-candidates`, `adapter-mineradio`, `cue-profile`, `lrc-anchors`, `structure-map`, `transition-window-planner`, `lyric-link`, `bridge-planner`, `transition-artifact`, `planner-contracts` | None |

*(Note: `cuefield/version.js` is not `require`d by the other 18 files, but is part of the `cuefield/` directory and supplies the `version` shape expected by `transition-artifact.js` and `feedback-log.js`.)*

### 2.2 Inventory & Exports of All 19 Modules

1. **`cuefield/version.js`** (`version.js:1-91`)
   - Exports (`version.js:87-90`): `buildCuefieldVersion`, `cuefieldSourceFiles`.
   - Computes deterministic 16-char SHA-256 fingerprint across `cuefield/**/*.js`, `server.js`, `public/index.html`, `public/cuefield-*.js`; reads `CUEFIELD_VARIANT_ID`, `CUEFIELD_BUILD_SHA`, `CUEFIELD_PLANNER_VERSION`, `CUEFIELD_RUNTIME_VERSION`, `CUEFIELD_CAPABILITY_LEVEL`, `CUEFIELD_STEM_ANALYZER`, `CUEFIELD_STEM_MODEL_VERSION`, `CUEFIELD_AUDITION_COHORT`. Throws `INVALID_CUEFIELD_VERSION_IDENTIFIER:<name>` on invalid characters (`^[A-Za-z0-9][A-Za-z0-9._-]*$`).
2. **`cuefield/planner-contracts.js`** (`planner-contracts.js:1-81`)
   - Exports (`planner-contracts.js:74-80`): `LANDING_TOLERANCE_SEC` (`0.05`), `fallbackListenFloor`, `overlapContractFor`, `resolveListeningFloor`, `scoreOverlapContract`.
   - Defines `OVERLAP_CONTRACTS` for all 13 recipes (`planner-contracts.js:5-19`). `resolveListeningFloor` requires `structureSource` in `['lyric+beat', 'beat-only']` and `confidence >= 0.6`, else falls back to `clamp(duration * 0.35, 24, 72)` capped at `duration - 12`.
3. **`cuefield/boundary-evidence.js`** (`boundary-evidence.js:1-104`)
   - Exports (`boundary-evidence.js:100-103`): `evaluateCadenceBoundary`, `chooseEndCrossfadeDuration`.
   - Maps evidence sources into 6 families (`lyric`, `audio-envelope`, `spectral-change`, `beat-grid`, `section`, `stem`); requires `audioBoundaryDistance <= 0.1`, `barBoundaryDistance <= 0.1`, `>= 2` non-lyric support families, `confidence >= 0.72`, `vocalState !== 'active'`, measured silence (`>= 120ms`, `<= -45 dB`) if `vocalState === 'unknown'` in a timed vocal section, and `>= 3 dB` drop or strong `spectralChange >= 0.65` with `section`.
4. **`cuefield/lrc-anchors.js`** (`lrc-anchors.js:1-131`)
   - Exports (`lrc-anchors.js:124-130`): `findHookEntry`, `findOutgoingPhrase`, `findSectionEntries`, `findSectionEntry`, `normalizeText`, `parseLrc`.
   - Parses `[mm:ss.xx]` / `[mm:ss:xxx]` LRC lines (`lrc-anchors.js:22`), normalizes Unicode letters/digits (`[^\p{L}\p{N}]+/gu`), groups repeated lines (`length >= 4`, `count >= 2`), scores `repeated-vocal` and `pre-section` anchors.
5. **`cuefield/lyric-link.js`** (`lyric-link.js:1-106`)
   - Exports (`lyric-link.js:103-105`): `scoreLyricLink`.
   - Extracts deduplicated Latin tokens and single CJK characters (`units`, `lyric-link.js:17-22`), scores token overlap (`0.65 * ratio`), Vietnamese/English pronoun call-response (`+0.18`: `tôi/mình/ta/i/me/we/us` <-> `bạn/người/you`), suffix rhyme/link (`+0.17`, 2–4 char match), and `vocalOverlapSec > 1.5` penalty (`-0.25`).
6. **`cuefield/adapter-mineradio.js`** (`adapter-mineradio.js:1-186`)
   - Exports (`adapter-mineradio.js:184-185`): `normalizeMineradioBeatMap`.
   - Decodes both object beats and compressed 12-element array beats (`[time, strength, confidence, impact, low, body, snap, comboIdx, flagsBitmask, mass, sharpness, step]`, `adapter-mineradio.js:19-45`; tested in `tests/cuefield-transition-runtime.test.js:97-109`). Computes `beatGridQuality` (`tempoStability`, `beatConfidence`, `downbeatStability`, `dataConfidence` with `0.72` penalty if `map.partial`).
7. **`cuefield/shadow-diagnostics.js`** (`shadow-diagnostics.js:1-213`)
   - Exports (`shadow-diagnostics.js:210-212`): `buildShadowDiagnostics`.
   - Produces `schema: 'cuefield-shadow-v1'` with `phrase` (`PHRASE_BAR_COUNTS = [4, 8, 16, 32]`), `tempo` (`medianStep`, `localBpm`, `driftRatio`), `downbeat` (`phaseErrorMs`), and `loudness` (`shortTermLufs`, `truePeakDbtp` in `[-80, 6]`).
8. **`cuefield/transition-evaluator.js`** (`transition-evaluator.js:1-273`)
   - Exports (`transition-evaluator.js:269-272`): `evaluateTransitionPair`, `inferStyleCompatibility`, `isClosedOutgoingPhrase`.
   - Scores 5+1 dimensions (`pairCompatibility`, `exitSuitability`, `entryPromise`, `lyricHandoff`, `directionality`, optional `styleCompatibility`), classifies into recipes (`lyric-handoff`, `instrumental-outro-to-vocal-hook`, `outro-to-chorus`, `section-jump`) and tiers (`reject`, `weak`, `usable_but_not_magic`, `usable`, `magic`). Contains hardcoded artist/title `profiles` table (`transition-evaluator.js:131-145`) and closed phrase list (`transition-evaluator.js:59-64`).
9. **`cuefield/transition-router.js`** (`transition-router.js:1-218`)
   - Exports (`transition-router.js:217`): `classifyTransitionRoute`.
   - Routes pairs into `terminal-rescue`, `late-contrast-rise`, `late-contrast-release`, `clean-boundary-handoff`, or `structure-mix` using `snapDelta`, `energyDelta`, `tempoDelta`, `risks`, and `overlapEvidence`.
10. **`cuefield/feedback-log.js`** (`feedback-log.js:1-466`)
    - Exports (`feedback-log.js:455-465`): `appendCuefieldFeedback`, `buildCuefieldFeedbackRecord`, `compactPair`, `compactLocalMusical`, `compactString`, `compactVersion`, `feedbackCohort`, `readCuefieldFeedbackStats`, `sanitizeShadowDiagnostics`, `compactTransition`.
    - **JSONL Append/Read Semantics**:
      - `buildCuefieldFeedbackRecord` (`feedback-log.js:377-387`) builds `{ schema: 'cuefield-feedback-v2', version, createdAt: now.toISOString(), rating, note, pair, transition }`. `normalizeRating` throws `RATING_MUST_BE_1_2_OR_3` (`feedback-log.js:115-123`) unless `Number(value)` is strictly `1`, `2`, or `3`.
      - `appendCuefieldFeedback(filePath, input, now)` (`feedback-log.js:389-394`) creates parent dir (`fs.mkdirSync(..., { recursive: true })`) and appends `JSON.stringify(record) + '\n'` via `fs.appendFileSync`.
      - `readCuefieldFeedbackStats(filePath)` (`feedback-log.js:396-453`) reads UTF-8 file (empty string if missing), splits on `/\r?\n/`, trims, skips empty/invalid JSON lines (`safeParseJsonLine`), ignores records whose `rating` is not `1 | 2 | 3`, and aggregates buckets (`byCohort`, `byRecipe`, `byTier`, `byOverlapClass`, `byRisk`, `byPair` top 20) plus top 20 `failedSamples` (`rating !== 1`, sorted by `rating` asc then `createdAt` desc).
      - Default path in `server.js:43`: `process.env.CUEFIELD_FEEDBACK_FILE || path.join(__dirname, 'data', 'cuefield-feedback.jsonl')`.
11. **`cuefield/cue-profile.js`** (`cue-profile.js:1-218`)
    - Exports (`cue-profile.js:214-217`): `buildCueProfile`, `toNumber`, `round`.
    - Builds `beats`, `downbeats` (explicit or every 4th beat), `bars` (energy, low/body/snap densities, `beatStability` at confidence `>= 0.75` or `0.7` for `gridBars`), `gridQuality` (`timingStability`), 8-bar `phrases`, 8-second `windows` (`energy`, `bass`, `vocal`), `cuePoints`, `audioMetrics`, and `shadow` (`buildShadowDiagnostics`).
12. **`cuefield/section-candidates.js`** (`section-candidates.js:1-346`)
    - Exports (`section-candidates.js:340-345`): `analyzeSectionCandidates`, `chooseTransitionCandidates`, `scoreExit`, `scoreEntry`, `scoreCandidatePair`.
    - Extracts energy-based (`intro`, `peak` [`avoid-exit`], `release`, `outro`) and repeated-LRC (`chorus`/`hook`, `pre-section`, `outro`) candidates; deduplicates within `1.5s` by role/confidence/time (`uniqueCandidates`). Evaluates top 6 exits x top 6 entries via `evaluateTransitionPair`.
13. **`cuefield/transition-artifact.js`** (`transition-artifact.js:1-196`)
    - Exports (`transition-artifact.js:190-195`): `ACTION_FIELDS` (30 allowed fields), `buildTransitionArtifact`, `computeTransitionArtifactId`, `verifyTransitionArtifact`.
    - Canonicalizes payload (`schema: 'cuefield-transition-artifact-v1'`), recursively sorts object keys (`stableJson`, `transition-artifact.js:128-143`), hashes UTF-8 JSON with SHA-256 to `artifactId`, and deep-freezes; `verifyTransitionArtifact` uses `crypto.timingSafeEqual` and throws `TRANSITION_ARTIFACT_INTEGRITY_FAILED`.
14. **`cuefield/musical-profile.js`** (`musical-profile.js:1-189`)
    - Exports (`musical-profile.js:180-188`): `buildMusicalProfile`, `compareMusicalProfiles`, `compareLocalMusicalWindows`, `distanceToWindow`, `estimateKey`, `keyCompatibility`, `nearestReliableWindow`.
    - Krumhansl-Schmuckler major/minor templates (`MAJOR_TEMPLATE`, `MINOR_TEMPLATE`, `musical-profile.js:4-5`) with cosine similarity on L1-normalized 12-bin pitch-class profile (`pitch >= 36 && pitch <= 96`, `duration >= 0.08`, `amplitude >= 0.25`).
    - 25-bin melodic contour interval profile (`[-12, +12]` semitones sampled at `frameSize = 0.25s`, capped at 64 contour notes).
    - `compareMusicalProfiles`: `clamp(0.45 * harmonicSimilarity + 0.35 * keyScore + 0.20 * melodySimilarity)`.
15. **`cuefield/structure-map.js`** (`structure-map.js:1-307`)
    - Exports (`structure-map.js:304-306`): `buildStructureMap`.
    - Detects repeated 2-line lyric blocks (`repeatedLyricBlocks`, `structure-map.js:22-49`) aligned with sustained energy phrases (`>= 0.95 * mean`, confidence `0.88`, `lyric+beat`); falls back to single repeated lines (`0.5`), sustained high-energy beat phrases (`0.62`), or peak energy phrase (`0.42`). Builds `vocalWindows`, `exitCandidates`, `entryCandidates`, and `protectedUntil`.
16. **`cuefield/bridge-planner.js`** (`bridge-planner.js:1-202`)
    - Exports (`bridge-planner.js:198-201`): `planBridge`, `trustedClimax`.
    - Plans synthetic 4/8/16-bar transitions (`echo-break`, `loop-rise`, `drum-build`, `impact-drop`) into a `hook` or `drop` climax (`confidence >= 0.72`). Splits total bar duration into 3 stages `[0.25, 0.50, 0.25]`, checks `improvement >= 0.12 || contrastRoute || strongLyric`, and emits a 11-action timeline starting with `op: 'bridge'` containing `fallbackTimeline`.
17. **`cuefield/recipe-planner.js`** (`recipe-planner.js:1-1287`)
    - Exports (`recipe-planner.js:1283-1286`): `buildSafetyTimelineForAnchors`, `measureTimelineWindow`, `planRecipeCandidates`.
    - Evaluates 12 transition recipes (`safety-long-blend`, `clean-boundary-handoff`, `intro-outro-long-blend`, `filtered-pickup`, `bass-eq-handoff`, `spectral-emergence`, `quick-safe-fade`, `echo-out`, `source-loop-roll`, `hook-teaser`, `harmonic-double-drop`, `tease-roll-double-drop`) using `buildGainEnvelope` + `5ms` sampling (`measureTimelineWindow`), `landingDiagnostics`/`naturalEntryDiagnostics`, `tempoFamilyAssessment` (checking `1x`, `0.5x`, `2x` tempo families and `[0.94, 1.06]` playback rate lock), and `recipeEligibility` gates (including 2-recipe cooldown on `tease-roll-double-drop`).
18. **`cuefield/transition-window-planner.js`** (`transition-window-planner.js:1-1352`)
    - Exports (`transition-window-planner.js:1352`): `chooseTransitionWindow`, `isAnchoredLandingDiagnosticValid`.
    - Orchestrates `positiveOverlapEvidence` -> `classifyTransitionRoute` -> `(exit x entry x recipe)` Cartesian search -> `rejectionReasons` filtering -> `rankWindow` scoring (`0.34*section + 0.20*recipe + 0.16*avgConf + 0.12*overlapFit + 0.18*continuity - latePenalty - routePenalty + musicalAdj + localMusicalAdj`).
    - If `enableCadenceFallback === true`, runs `chooseCadenceFallbackWindow` (`cadence-complete` -> `trustedFullOutroIntro` -> `endOfTrackCrossfade`).
    - If no structural window survives or route is `terminal-rescue`, runs `terminalRescue` (Classes `A`, `B`, `C`; requires `MINIMUM_TERMINAL_OVERLAP = 2.2s`), or returns `technicalFailure` with explicit error codes (`TERMINAL_RESCUE_INVALID_DURATION`, `TERMINAL_RESCUE_INVALID_TARGET_DURATION`, `TERMINAL_RESCUE_INSUFFICIENT_TARGET_RUNWAY`, `TERMINAL_RESCUE_INSUFFICIENT_POST_PROTECTION_RUNWAY`).
19. **`cuefield/mineradio-bridge.js`** (`mineradio-bridge.js:1-717`)
    - Exports (`mineradio-bridge.js:714-716`): `buildLiveTailEvidence`, `planCuefieldTransitionFromCache`.
    - Entry point called by `server.js:2679` (`POST /api/cuefield/transition`) and `tests/cuefield-transition-runtime.test.js:117`.
    - Reads both cache entries (`BEATMAP_CACHE_MISS:<key>` if absent), normalizes maps, computes section candidates, cue profiles, and structure maps; resolves `listenFloor = max(structuralFloor, clamp(minimumListenUntil, 0, duration))`; runs `chooseTransitionWindow`; optionally runs `enableLiveEndCrossfadeFallback` (`buildLiveTailEvidence` using `map.edgeEvidence`); optionally upgrades to `planBridge` (`syntheticBridgeEnabled`); and seals output with `buildTransitionArtifact`.

---

## 3. Exact Crate Mapping (`mpg123-decoder` -> `symphonia` & Pure-Rust DSP)

### 3.1 `symphonia` Replacing `mpg123-decoder`
Latest crates.io / docs.rs version: **`symphonia = "0.6.1"`**.

```toml
[dependencies]
# Recommended multi-format config for parity + local/stream podcasts (MP3, M4A/AAC, FLAC, WAV, OGG):
symphonia = { version = "0.6.1", default-features = false, features = ["mp3", "isomp4", "aac", "flac", "wav", "ogg"] }
# Minimal MP3-only equivalent to mpg123-decoder (plus ID3 metadata skipping if needed):
# symphonia = { version = "0.6.1", default-features = false, features = ["mp3", "id3v1", "id3v2"] }
```

**Verified `symphonia` 0.6.1 feature names**:
- Codecs: `mp3` (or `mpa` for MP1+MP2+MP3), `aac`, `flac`, `pcm`, `vorbis`, `adpcm`, `alac`.
- Containers/Demuxers: `isomp4` (`.mp4`/`.m4a`), `wav`, `ogg`, `mkv`, `caf`, `aiff`.
- Metadata: `id3v1`, `id3v2`, `ape` (note: MP3 streams often begin with ID3v2 tags, so include `id3v2` or rely on `MpaReader` skipping ID3 headers).
- Umbrella flags: `all`, `all-codecs`, `all-formats`, `all-meta`.

**Critical Integration Differences vs `mpg123-decoder`**:
1. **Unseekable Streaming + Early Stop (`decodePodcastDjEnergyRange`, `analyzePodcastDjStreamFull`)**:
   - `mpg123-decoder` accepts raw byte chunks incrementally via `decoder.decode(Uint8Array)`.
   - `symphonia` uses `MediaSourceStream::new(Box::new(source), Default::default())` where `source: impl symphonia::core::io::MediaSource` (`Read + Seek + Send + Sync`). Wrap a `reqwest::blocking::Response` or async `mpsc` bridge reader in `symphonia::core::io::ReadOnlySource::new(reader)` (where `is_seekable() == false`).
   - Stop early as soon as `limitSec` of effective audio samples has been decoded (dropping the HTTP body reader immediately to cancel the stream).
2. **Mid-Stream HTTP `Range: bytes=...` Resync (`analyzePodcastDjRangeSamples`)**:
   - `dj-analyzer.js:741-750` requests arbitrary byte slices (`bytes=startByte-endByte`) mid-file! `mpg123-decoder` automatically scans for the next valid MP3 frame sync word (`0xFFE`).
   - In `symphonia`, **always pass `Hint::with_extension(&mut hint, "mp3")`** (or `mime_type` `"audio/mpeg"`) to `symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())`. Without a hint, mid-file MP3 chunks lacking ID3 headers may fail format probing or suffer frame-sync errors. Also handle `symphonia::core::errors::Error::DecodeError(_)` by continuing to the next packet (do not abort on the first partial/corrupted frame at a byte-range boundary!).
3. **Sample Conversion & Channel Layout**:
   - Use `symphonia::core::codecs::DecoderOptions::default()`, `decoder.decode(&packet)` -> `AudioBufferRef`.
   - Convert via `SampleBuffer::<f32>::new(decoded.capacity() as u64, *decoded.spec())` + `sample_buffer.copy_interleaved_ref(decoded)` (or match `AudioBufferRef::F32` / `I16` / `S24` / `S32` planar planes directly to avoid extra interleaved allocation).
   - **Planar vs Interleaved check**: `dj-analyzer.js:613` accesses planar `left[i]` and `right[i]` (mixing `(left[i] + right[i]) * 0.5`). If using interleaved `SampleBuffer::<f32>`, stride by `channels * sample_step`, averaging channels `0` and `1` (note: JS only averages `channelData[0]` and `channelData[1]`, ignoring channels >= 2).
   - **F32 Precision**: `mpg123-decoder` emits `Float32Array` (`f32`). Keep PCM samples in `f32` until biquad/energy math (JS converts `f32` element reads to `f64` during arithmetic; storing decoded samples as `f32` and running `run_biquad` in `f64` matches JS semantics).

### 3.2 Pure-Rust Crate Mapping for Remaining Components

| Responsibility | JS Module / API | Rust Crate / Module | Notes |
| :--- | :--- | :--- | :--- |
| HTTP Streaming & Redirects | `globalThis.fetch`, `AbortController`, `redirect: 'manual'` | `reqwest` (`default-features = false`, `features = ["rustls-tls", "stream"]`) | Disable auto-redirect (`reqwest::redirect::Policy::none()`) so every `3xx` `Location` hop is validated by `is_safe_public_host_and_url` before fetching. |
| DNS + IP SSRF Validation | `dns.lookup({ all: true })`, `net.isIP` | `tokio::net::lookup_host` + `std::net::IpAddr` | Race `lookup_host` against `tokio::time::timeout(Duration::from_millis(4000), ...)`. Parse IPv6 `::ffff:` mapped IPv4 (`Ipv6Addr::to_ipv4_mapped()`). |
| URL Parsing | `new URL(...)` | `url = "2"` | WHATWG-compliant; matches JS `URL` resolution (`URL::options().base_url(...)`). |
| Biquad, Onset, Beat Grid | `makeBiquad`, `runBiquad`, `buildBeatMapFromLowEnergy` | Pure Rust (`std`) | Use `Vec<f32>` for `onset` (`dj-analyzer.js:274`) and `f64` for `biquad`, `lowEnergy`, `hitEnergy`, `histogram`, and beat fields. |
| SHA-256 & Timing-Safe Compare | `node:crypto` (`createHash('sha256')`, `timingSafeEqual`) | `sha2`, `hex`, `subtle` (or constant-time byte XOR loop) | Used in `cuefield/version.js` (16-hex prefix) and `cuefield/transition-artifact.js` (64-hex `artifactId`). |
| Ordered Maps / JSON Keys | `Map`, `Object.keys`, `stableJson` | `indexmap = { version = "2", features = ["serde"] }`, `serde`, `serde_json` | Preserves insertion order; `BTreeMap` for `stableJson` sorted-key hashing (`transition-artifact.js:136`). |
| JSONL Feedback Log | `fs.appendFileSync`, `fs.readFileSync` | `std::fs::OpenOptions` (`.create(true).append(true)`), `std::io::BufReader` | Use `chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)` to match `Date.toISOString()`. |
| Unicode Regex | `/[^\p{L}\p{N}]+/gu`, `/^\[.../` | `regex = "1"` | `regex` crate supports `\p{L}`, `\p{N}` natively; use `(?i-u)` for case-insensitive ASCII-only regexes if needed. |

---

## 4. Semantic Traps & Verification Rules

Per `C:\Users\ADMIN\.agents\skills\rust-anything\languages\typescript.md` and direct inspection of `dj-analyzer.js` and `cuefield/`:

### 4.1 `Math.round` vs Rust `.round()`
- JS `Math.round(x)` rounds half toward `+Infinity` (`Math.round(-2.5) == -2`, `Math.round(2.5) == 3`), whereas Rust `f64::round()` rounds half away from zero (`(-2.5_f64).round() == -3.0`).
- Use `js::math_round(x)` (`(x + 0.5).floor()` for finite values, handling `-0.0` / `NaN` / `±Infinity`):
  - `cuefield/cue-profile.js:10`, `transition-evaluator.js:8`, `section-candidates.js:14`, `feedback-log.js:11`: `Math.round(value * factor) / factor`.
  - `cuefield/planner-contracts.js:26`, `boundary-evidence.js:12`, `shadow-diagnostics.js:18`: `Math.round((value + Number.EPSILON) * factor) / factor` — replicate `+ f64::EPSILON` before `math_round` for exact parity on boundary decimals (e.g. `1.005`).
  - `dj-analyzer.js:283, 284, 373, 480, 798`: integer rounding of frame indices and histogram keys.

### 4.2 Negative Zero (`-0.0`)
- In JS, `JSON.stringify(-0)` produces `"0"`, and `shadow-diagnostics.js:19` explicitly guards `Object.is(result, -0) ? 0 : result`.
- In Rust, `serde_json::to_string(&(-0.0_f64))` outputs `"-0.0"`! Always normalize `if val == 0.0 { 0.0 } else { val }` before serializing floats or hashing `stableJson` in `transition-artifact.js:128-143` (where `-0` vs `0` would change the SHA-256 `artifactId`!).

### 4.3 Float Precision & `--float-tolerance 1e-6`
- **Mixed `f32` / `f64`**: `dj-analyzer.js:274` stores `onset` in `new Float32Array(nFrames)` (`f32`) while accumulating `sumO`/`sqO` and `biquad` state in `f64` (`dj-analyzer.js:236-243, 286-335`). Matching `Vec<f32>` for `onset` avoids drift in peak-picking thresholds.
- **Transcendentals & `symphonia` vs `mpg123` PCM**: `symphonia`'s IMDCT MP3 synthesizer produces slightly different LSB rounding (~`1e-6` to `1e-5`) than `mpg123-decoder`'s assembly/C decoder, and `f64::sin`/`cos`/`sqrt`/`powf` in Rust `libm` can differ by 1–2 ULPs from V8 `Math.*` in `recipe-planner.js` (`equal-power-in`/`out`) and `dj-analyzer.js`. Always run parity comparisons with `--float-tolerance 1e-6` (and compare `cuefield/` deterministic JSON outputs against identical fixture inputs first).

### 4.4 `indexmap` & JS Integer-Key Object Ordering
- **Histogram key iteration in `dj-analyzer.js:381`**: `const hist = {}; hist[key] = ...; Object.keys(hist).forEach(...)`. In JS, non-negative integer-like property keys (`"53"`, `"100"`) are iterated in **ascending numeric order**, NOT insertion order! If ties occur in `if (score > bestScore)` (`dj-analyzer.js:384`), the smallest numeric key wins. In Rust, use `BTreeMap<i64, f64>` for `hist` (not `HashMap` or unsorted `IndexMap`) so key order is deterministically ascending!
- **JSON Output Key Order**: Use `indexmap::IndexMap` (or fixed `struct` field order matching JS object literals) for `buildCuefieldFeedbackRecord`, `readCuefieldFeedbackStats`, `buildBeatMapFromLowEnergy`, and `planCuefieldTransitionFromCache` so serialized JSON matches JS key insertion order.
- **`stableJson` in `cuefield/transition-artifact.js:128-143`**: Sorts object keys lexicographically (`Object.keys(value).sort()`) and **drops** `undefined` properties (and turns `NaN`/`Infinity` into `'null'`). Note: JS `.sort()` sorts by **UTF-16 code units**; ASCII field names in `ACTION_FIELDS` and artifact payloads match Rust `Ord` on `String` (`BTreeMap<String, Value>`).

### 4.5 JSONL Atomic Append/Read (`cuefield/feedback-log.js:389-453`)
- **Append (`appendCuefieldFeedback`, `feedback-log.js:389-394`)**:
  - Single-line serialized JSON + `\n` written via `fs::OpenOptions::new().create(true).append(true).open(path)` + `write_all(line.as_bytes())` (on POSIX `O_APPEND` and Windows `FILE_APPEND_DATA` for buffers < 4 KB, a single `write_all` of the compact ~1–2 KB line is atomic at the OS level; optionally wrap in a `tokio::sync::Mutex` / `std::sync::Mutex` in-process so concurrent HTTP POST `/api/cuefield/feedback` handlers never interleave).
- **Read (`readCuefieldFeedbackStats`, `feedback-log.js:396-453`)**:
  - Missing file (`ErrorKind::NotFound`) is NOT an error — return empty stats (`total: 0`, `ratingCounts: {1: 0, 2: 0, 3: 0}`, empty bucket arrays).
  - Split on `\r?\n`, trim whitespace, ignore empty lines, and **skip malformed JSON lines** (`safeParseJsonLine` -> `None`) and records with `rating` outside `{1, 2, 3}` (`feedback-log.js:406-410`) without failing the endpoint.
  - Note `cuefieldCohort` check (`feedback-log.js:362-375`): validates `schema === 'cuefield-feedback-v2'`, plain object `version`, and `CUEFIELD_VERSION_IDENTIFIER` regex on `buildSha` & `auditionCohort`, else buckets under `'legacy-unversioned'`.

### 4.6 Additional JS Semantics in `dj-analyzer.js` & `cuefield/`
- **`Number(x)` vs `parseFloat`**: In JS, `Number("") === 0` and `Number(null) === 0`, whereas `finiteOrNull` (`boundary-evidence.js:5-9`, `transition-router.js:1-5`, `transition-artifact.js:24-28`, `feedback-log.js:6-12`, `mineradio-bridge.js:91-95`) explicitly rejects `null`, `undefined`, and `""` as `null` before calling `Number(...)`. Conversely, `toNumber` in `cue-profile.js:3-6` treats `Number("") === 0` (when `fallback = 0`). Preserve this exact distinction!
- **`localeCompare` tie-breakers**: Used in `feedback-log.js:353, 450` (`a.key.localeCompare(b.key)`, `String(b.createdAt).localeCompare(String(a.createdAt))`) and `version.js:24`. For ASCII timestamps (`ISO-8601`) and ASCII recipe/tier keys, bytewise `Ord` matches; for arbitrary UTF-8 `byPair` keys, note JS `localeCompare` is locale-sensitive while `Ord` is code-point order.
- **Unicode case folding & Regex (`lrc-anchors.js:14`, `transition-evaluator.js:20`, `lyric-link.js:12,19-20`)**:
  - `lrc-anchors.js:14` and `transition-evaluator.js:20` use `/[^\p{L}\p{N}]+/gu` (full Unicode letters/numbers).
  - `lyric-link.js:12, 19-20` uses explicit UTF-16 ranges (`\u00c0-\u024f\u1e00-\u1eff\u3400-\u9fff\u3040-\u30ff\uac00-\ud7af`) — Rust `char` ranges `'\u{00C0}'..='\u{024F}'` etc. match identically since none are surrogate code points.
- **`NaN` & `Infinity` in `Array.prototype.sort` / comparators**:
  - `cuefield` sorts frequently use `a.time - b.time` after filtering `Number.isFinite`, or fallback `|| 0`. Use `f64::total_cmp` (or `.partial_cmp(...).unwrap_or(Ordering::Equal)`) in Rust `.sort_by(...)` to avoid panicking on `NaN`.
- **Beatmap `analyzedAt: Date.now()`**: Non-deterministic timestamp field in `dj-analyzer.js:256, 346, 553, 768, 913` — normalize with `--normalize timestamps` during `rust-anything app record/replay` and `diff`.
