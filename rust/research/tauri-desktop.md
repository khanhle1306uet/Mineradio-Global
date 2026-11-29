# Tauri v2 Desktop Shell Architectural Specification (`rust/desktop`)

This specification defines the pure-Rust Tauri v2 replacement for the Electron desktop shell (`desktop/main.js`, `desktop/preload.js`, `desktop/overlay-preload.js`, and supporting `desktop/*.js` modules), embedding `rust/app` (`axum` + `tokio`) in-process and serving `public/` across **Windows**, **Linux**, and **macOS** with zero Node.js or Electron dependencies.

---

## 1. Complete IPC & Preload Contract Inventory

The frontend in `public/` interacts with two preload bridges:
- `window.desktopWindow` (main window, defined in `desktop/preload.js`)
- `window.desktopOverlay` (overlay windows, defined in `desktop/overlay-preload.js`)

In Electron, all handlers validate the caller (`isTrustedMainWindowIpc` / `isTrustedDesktopLyricsWindowIpc` / `isTrustedWallpaperEngineIpc`) by checking `event.senderFrame === mainFrame`, `!senderFrame.parent`, and `isLocalAppUrl(url)` (`http://127.0.0.1:<mainServerPort>/...`). In Tauri v2, the same trust boundary is enforced via window-label scoping (`command.window().label() == "main"` or `"desktop-lyrics"`), strict URL origin validation (`http://127.0.0.1:<port>`), and `capabilities/default.json` remote URL scoping.

### 1.1 `window.desktopWindow` (`desktop/preload.js`)

In addition to the object below, `desktop/preload.js` registers a `DOMContentLoaded` listener adding classes `desktop-shell-root` to `document.documentElement` and `desktop-shell` to `document.body`.

| # | JS Member / Signature | IPC Channel & Kind | Handler Behavior & Exact Return Shape |
|---|---|---|---|
| 1 | `isDesktop` | Property (`boolean`) | Constant `true`. Used by `public/` (`04-desktop-overlay-fullscreen.js`, `08-desktop-render-power.js`) to detect desktop mode. |
| 2 | `minimize()` | `invoke('desktop-window-minimize')` | If Full Desktop Mode is enabled, calls `setFullDesktopModeInteractive(false, 'window-minimize')`. Otherwise arms minimize intent and minimizes `mainWindow`. Returns `WindowState` (or `{ ok: false, error: 'UNTRUSTED_IPC_SENDER' }`). |
| 3 | `restore()` | `invoke('desktop-window-restore')` | If Full Desktop Mode is enabled, calls `setFullDesktopModeInteractive(true, 'window-restore')`. Otherwise unminimizes, shows, raises, focuses `mainWindow`, emits `desktop-window-state`, returns `WindowState` (or `null` if destroyed). |
| 4 | `toggleMaximize()` | `invoke('desktop-window-toggle-maximize')` | No-op returning `WindowState` when Full Desktop Mode is active; otherwise calls `toggleFullscreen(win)` (note: toggles fullscreen/windowed, not OS maximize!) and returns `WindowState`. |
| 5 | `toggleFullscreen()` | `invoke('desktop-window-toggle-fullscreen')` | Same as `toggleMaximize()`: no-op in Full Desktop Mode; otherwise calls `toggleFullscreen(win)` and returns `WindowState`. |
| 6 | `exitFullscreenWindowed()` | `invoke('desktop-window-exit-fullscreen-windowed')` | No-op in Full Desktop Mode; otherwise exits fullscreen and restores windowed bounds (`exitFullscreenToWindow`), returns `WindowState`. |
| 7 | `getState()` | `invoke('desktop-window-get-state')` | Returns `WindowState`: `{ isMaximized, isNativeFullScreen, isHtmlFullScreen, isWindowFullScreen, isFullScreen, isMinimized, isVisible, isFocused, isDesktopEmbedded, isDesktopInteractive, isDesktopIconCoexisting, displayId, primaryDisplayId, isPrimaryDisplay, hasDisplayOnLeft, hasDisplayOnRight, displayBounds: { x, y, width, height } \| null }`. |
| 8 | `close(behavior)` | `invoke('desktop-window-close', behavior)` | If `behavior` is truthy, sets `closeBehavior = behavior === 'tray' ? 'tray' : 'exit'`, then closes `mainWindow`. Returns `undefined` (or `{ ok: false, error }` on untrusted sender). |
| 9 | `getCloseBehavior()` | `invoke('desktop-window-get-close-behavior')` | Returns `{ behavior: 'exit' \| 'tray' }`. |
| 10 | `setCloseBehavior(behavior)` | `invoke('desktop-window-set-close-behavior', behavior)` | Normalizes `'tray'` vs `'exit'`; creates/updates tray if `'tray'`, or releases recovery tray if not in Full Desktop Mode. Returns `{ ok: true, behavior }`. |
| 11 | `getGpuDiagnostics()` | `invoke('mineradio-get-gpu-diagnostics')` | Returns `{ status, basicInfo, switches: { safeGpuRasterization, ignoreGpuBlocklist, forceHighPerformanceGpu, keepBackgroundRendering, angle } }`. |
| 12 | `getMemorySnapshot()` | `invoke('mineradio-memory-get-snapshot')` | Returns `{ ok: true, snapshot: MemorySnapshot, elevated: bool, systemPurgeAvailable: bool, systemPurgeEnabled: bool, appMetrics: { rssMB, heapMB }, auto: MemoryAutoState, lastTrimAt: number, lastTrimReason: string }`. `MemorySnapshot` has `{ platform, totalBytes, freeBytes, usedBytes, totalMB, freeMB, usedMB, usedPercent, process: { rssMB, heapMB }, source? }`. On error: `{ ok: false, error, snapshot, auto }`. |
| 13 | `configureMemoryReduct(payload)` | `invoke('mineradio-memory-configure-auto', payload \|\| {})` | Updates `memoryAutoState` (`appTrimEnabled`, `backgroundTrimEnabled`, `enabled`, `mask`, `intervalMin` 5..180, `thresholdPercent` 0..100, `autoElevate`), syncs timer, optionally runs immediately if `runNow === true` and not foreground-visible. Returns `{ ok: true, state: MemoryAutoState, systemPurgeAvailable, systemPurgeEnabled }`. |
| 14 | `trimAppMemory(payload)` | `invoke('mineradio-memory-trim-app', payload \|\| {})` | Trims working sets of app PIDs (Windows) or returns `{ ok: true, trimmed: 0, unsupported: true, scope: 'app' }` (non-Windows). Returns `{ ok: true, reason, before, trim, after }` or `{ ok: false, skipped: true, reason }` (`'in-flight'` \| `'foreground-visible'`) or `{ ok: false, reason, error, snapshot }`. |
| 15 | `purgeSystemMemory(payload)` | `invoke('mineradio-memory-purge-system', payload \|\| {})` | Skips if foreground-visible (`{ ok: true, result: { ok: false, skipped: true, reason: 'foreground-visible', message }, snapshot, elevated, systemPurgeAvailable, systemPurgeEnabled }`). On non-Windows returns `result: { ok: false, unsupported: true, message }`. On Windows purges standby/working-set lists (`mask`, `autoElevate`). |
| 16 | `getCacheSettings()` | `invoke('mineradio-cache-get-settings')` | Returns `{ ok: true, settings: { rootPath, lyricsPath, chromiumPath, activeChromiumPath, beatmapsPath, activeBeatmapsPath, nativePath, activeNativePath, wallpaperEnginePath, activeWallpaperEnginePath, userDataPath, restartRequired }, usage: { lyricsBytes, chromiumBytes, beatmapsBytes, wallpaperEngineBytes, userDataBytes, totalManagedBytes } }`. |
| 17 | `chooseCacheDirectory()` | `invoke('mineradio-cache-choose-directory')` | Opens native directory picker. Returns `{ ok: true, canceled: true }` or `{ ok: true, canceled: false, rootPath }`. |
| 18 | `setCacheSettings(payload)` | `invoke('mineradio-cache-set-settings', payload \|\| {})` | Validates & creates `rootPath` (must be writable), writes `cache-settings.json`, updates `cacheSettings`, returns `getCacheSettings()` snapshot + top-level `restartRequired: boolean`. |
| 19 | `listWallpaperEngineProjects(payload)` | `invoke('mineradio-wallpaper-engine-list', payload \|\| {})` | Scans Steam Workshop/local & manual roots (30s cache TTL unless `payload.force === true`). Returns `{ ok: true, projects: WallpaperProjectItem[], count, dynamicCount, enginePlayableCount, previewOnlyCount, sourceCount, manualRoots: [{ id, name }], scannedAt, elapsedMs, mediaToken, runtime: RuntimeProbe }`. |
| 20 | `getWallpaperEngineProjectDetails(id)` | `invoke('mineradio-wallpaper-engine-project-details', String(id \|\| ''))` | Reads `project.json` for 24-hex `id`. Returns `{ ok: true, id, title, projectType, workshopId, propertyCount, audioPropertyCount, mutedAudioPropertyCount, properties: ScenePropertyDescriptor[] }` or `{ ok: false, error }`. |
| 21 | `openWallpaperEngineProjectDetails(id, target)` | `invoke('mineradio-wallpaper-engine-open-project-details', { id, target: target === 'workshop' ? 'workshop' : 'we' })` | Reveals `workshopId` (`^\d{5,32}$`) via Wallpaper Engine CLI (`target === 'we'`) or opens `steam://url/CommunityFilePage/<id>` / `https://steamcommunity.com/sharedfiles/filedetails/?id=<id>`. Returns `{ ok: true, opened: 'wallpaper-engine' \| 'steam-workshop' \| 'web-workshop', workshopId, fallback?, revealError? }` or `{ ok: false, error }`. |
| 22 | `chooseWallpaperEngineDirectory()` | `invoke('mineradio-wallpaper-engine-choose-directory')` | Opens folder picker, adds manual root (`addManualRoot`), re-scans. Returns `{ ok: true, canceled: true }` or `{ ...snapshot, runtime, canceled: false }` or `{ ok: false, canceled: false, projects: [], count: 0, error }`. |
| 23 | `chooseWallpaperEngineProjectFile()` | `invoke('mineradio-wallpaper-engine-choose-project-file')` | Opens file picker (`pkg`, `pak`, `json`), validates `PKGV\d{4}` header or `project.json`, re-scans. Returns `{ ok: true, canceled: true }` or `{ ...snapshot, runtime, canceled: false }`. |
| 24 | `removeWallpaperEngineDirectory(rootId)` | `invoke('mineradio-wallpaper-engine-remove-directory', String(rootId \|\| ''))` | Removes manual root & associated manual `.pkg`/`.pak` files, re-scans. Returns `{ ...snapshot, runtime }`. |
| 25 | `getWallpaperEngineRuntimeStatus(payload)` | `invoke('mineradio-wallpaper-engine-runtime-status', payload \|\| {})` | Probes `wallpaper32.exe`/`wallpaper64.exe` + merges current session status. Returns `{ ...probe, ...runtime.getStatus(), pending: boolean }`. On non-Windows: `{ ok: true, available: false, reason: 'WALLPAPER_ENGINE_WINDOWS_ONLY', active: false, ... }`. |
| 26 | `startWallpaperEngineScene(payload)` | `invoke('mineradio-wallpaper-engine-start-scene', payload \|\| {})` | Windows-only native WE scene launch + DWM thumbnail embed. Returns `{ ...result, ...embedded, capturePrepared: true, captureMode: 'dwm-thumbnail' }` or `{ ok: false, error, sessionId? }`. |
| 27 | `reportWallpaperEngineCaptureResult(payload)` | `invoke('mineradio-wallpaper-engine-capture-result', payload \|\| {})` | Confirms readiness of WE session (`sessionId`, `ok`). Returns `{ ok: boolean, accepted: boolean, captureReady: boolean, error: string }`. |
| 28 | `prepareWallpaperEngineGlassCapture(payload)` | `invoke('mineradio-wallpaper-engine-prepare-glass-capture', payload \|\| {})` | Prepares `dwm-glass-svg-sampler` capture source for glass backdrop. Returns `{ ok, capturePrepared, captureMode: 'dwm-glass-svg-sampler', error }`. |
| 29 | `activateWallpaperEngineDwmSurface(payload)` | `invoke('mineradio-wallpaper-engine-activate-dwm-surface', payload \|\| {})` | Activates DWM thumbnail surface for `sessionId`. Returns `{ ok, active, captureMode: 'dwm-thumbnail', error }`. |
| 30 | `updateWallpaperEngineGlassSurface(payload)` | `send('mineradio-wallpaper-engine-glass-surface', payload \|\| {})` | Fire-and-forget IPC. Updates DWM glass surface bounds/blur for `sessionId` when main window is visible & active. Returns `undefined`. |
| 31 | `updateWallpaperEngineVisualSettings(payload)` | `send('mineradio-wallpaper-engine-visual-settings', payload \|\| {})` | Fire-and-forget IPC. Updates `{ sessionId, opacity, positionX, positionY, scale }` (all finite numbers) on active DWM surface. Returns `undefined`. |
| 32 | `reportWallpaperEnginePointerActivity(payload)` | `send('mineradio-wallpaper-engine-pointer-activity', payload \|\| {})` | Fire-and-forget IPC. Forwards normalized `[0..65535]` `xUnit`, `yUnit` pointer coordinates to parked WE source window. Returns `undefined`. |
| 33 | `stopWallpaperEngineScene(payload)` | `invoke('mineradio-wallpaper-engine-stop-scene', payload \|\| {})` | Stops active WE scene (`payload.sessionId` or `payload.all === true`). Returns `{ ok: boolean, active?: false, error? }`. |
| 34 | `onWallpaperEngineHostBoundsChanged(callback)` | `on('mineradio-wallpaper-engine-host-bounds-changed')` | Event payload: `{ sessionId, reason, width, height, x, y, ... }`. Returns `unsubscribe: () => void`. |
| 35 | `listLocalMusicLibrary()` | `invoke('mineradio-local-library-list')` | Returns `{ ok: true, version: 1, count, tracks: LocalTrack[] }` (or `{ ok: false, count: 0, tracks: [], error }`). |
| 36 | `readLocalMusicLyric(localFileId)` | `invoke('mineradio-local-library-lyric', String(localFileId \|\| ''))` | Returns `{ ok: true, localFileId, lyric, lyricSource: 'sidecar' \| 'embedded' \| '' }` or `{ ok: false, localFileId, lyric: '', lyricSource: '', missing?, error }`. |
| 37 | `importLocalMusicFiles(files)` | `invoke('mineradio-local-library-authorize', { files })` then `invoke('mineradio-local-library-import', { token })` | Preload resolves native paths via `webUtils.getPathForFile(file)` (see §3.3 for Tauri file-path resolution). Returns `{ ok: true, version: 1, count, tracks, failures: [{ name, error }], metadataWarnings: [{ name, error }] }` or `{ ok: false, count: 0, tracks: [], error }`. |
| 38 | `listBuiltInPlaylists()` | `invoke('mineradio-built-in-playlists-list')` | Returns `{ ok: true, version: 1, count, playlists: BuiltInPlaylistSummary[] }`. |
| 39 | `readBuiltInPlaylist(id, options)` | `invoke('mineradio-built-in-playlist-page', String(id \|\| ''), options \|\| {})` | Paginates playlist (`offset >= 0`, `limit` 1..500 default 96). Returns `{ ok: true, playlist: BuiltInPlaylistSummary, tracks: SanitizedTrack[], total, nextOffset, hasMore }` or `{ ok: false, error: 'BUILT_IN_PLAYLIST_NOT_FOUND', playlist: null, tracks: [], total: 0, nextOffset: 0, hasMore: false }`. |
| 40 | `createBuiltInPlaylist(name)` | `invoke('mineradio-built-in-playlist-create', String(name \|\| ''))` | Prepends new playlist (24-hex ID, max 100 playlists). Returns `{ ...listSync(), playlist: BuiltInPlaylistSummary }` or `{ ok: false, error }`. |
| 41 | `renameBuiltInPlaylist(id, name)` | `invoke('mineradio-built-in-playlist-rename', String(id \|\| ''), String(name \|\| ''))` | Renames playlist (max 80 chars). Returns `{ ...listSync(), playlist }` or `{ ok: false, error }`. |
| 42 | `deleteBuiltInPlaylist(id)` | `invoke('mineradio-built-in-playlist-delete', String(id \|\| ''))` | Deletes playlist. Returns `{ ...listSync(), removedId }` or `{ ok: false, error }`. |
| 43 | `addBuiltInPlaylistTrack(id, track)` | `invoke('mineradio-built-in-playlist-add-track', String(id \|\| ''), track \|\| {})` | Sanitizes & dedups by `builtInIdentity` (max 5000 tracks). Returns `{ ...listSync(), playlist, added: true }` or `{ ...listSync(), playlist, duplicate: true }` or `{ ok: false, error }`. |
| 44 | `removeBuiltInPlaylistTrack(id, index)` | `invoke('mineradio-built-in-playlist-remove-track', String(id \|\| ''), Number(index))` | Removes track at `index`. Returns `{ ...listSync(), playlist, removedIndex }` or `{ ok: false, error }`. |
| 45 | `reorderBuiltInPlaylistTrack(id, fromIndex, toIndex)` | `invoke('mineradio-built-in-playlist-reorder-track', String(id \|\| ''), Number(fromIndex), Number(toIndex))` | Moves track from `fromIndex` to `toIndex`. Returns `{ ...listSync(), playlist }` or `{ ok: false, error }`. |
| 46 | `readLyricCache(key)` | `invoke('mineradio-cache-read-lyric', key \|\| '')` | Reads `<lyricsPath>/<sha256(key)>.json` (max 1 MiB, version 1), touches mtime. Returns `{ ok: true, hit: true, payload, cachedAt }` or `{ ok: true, hit: false }` or `{ ok: false, hit: false, error }`. |
| 47 | `writeLyricCache(key, payload)` | `invoke('mineradio-cache-write-lyric', key \|\| '', payload \|\| {})` | Writes `{ version: 1, cachedAt, payload }` atomically if `<= 1 MiB`, triggers async LRU prune (`96 MiB`). Returns `{ ok: true }` or `{ ok: false, error }`. |
| 48 | `openSpotifyMusicLogin()` | `invoke('spotify-music-open-login')` | Starts localhost HTTP callback server on `config.redirectUri` (`127.0.0.1:43879` default), opens external browser to Spotify PKCE authorize URL, exchanges code for token (3 min timeout). Returns `{ ok: true, provider: 'spotify', opened: true, ..., redirectUri, message }` or `{ ok: false, provider: 'spotify', error, missing?, redirectUri?, message }`. |
| 49 | `verifySpotifyMusicSetup()` | `invoke('spotify-music-verify-setup')` | Preflights `SPOTIFY_CLIENT_ID` config + binds/closes callback port. Returns `{ ok: boolean, provider: 'spotify', redirectUri, callbackReady?: boolean, error?, missing?, message }`. |
| 50 | `clearSpotifyMusicLogin()` | `invoke('spotify-music-clear-login')` | Clears Spotify session/cookies & deletes `.spotify-token.json`. Returns `{ ok: true, provider: 'spotify' }`. |
| 51 | `openUpdatePage(url)` | `invoke('mineradio-open-update-page', String(url \|\| ''))` | Validates `https:` URL (`<= 2048` chars) and opens in OS browser. Returns `{ ok: true }` or `{ ok: false, error }`. |
| 52 | `restartApp()` | `invoke('mineradio-restart-app')` | Relaunches and exits current process (`tauri::process::restart(&app.env())`). Returns `{ ok: true }` or `{ ok: false, error }`. |
| 53 | `configureGlobalHotkeys(bindings)` | `invoke('mineradio-hotkeys-configure-global', bindings \|\| [])` | Unregisters previous hotkeys, registers `{ action, accelerator }` list. Returns `{ ok: true, results: [{ action, accelerator, ok: true } \| { action, accelerator, ok: false, conflict: { sourceName, sourceIcon, reason } }] }`. |
| 54 | `copyText(text)` | Direct preload (sync) | Writes string to system clipboard. Returns `{ ok: true }`. |
| 55 | `readText()` | Direct preload (sync in Electron) | Reads system clipboard text. Returns `{ ok: true, text }`. (Note: caller in `07-fx/00-preset-archive-data.js` uses `await Promise.resolve(api.readText())`, so async Promise works identically.) |
| 56 | `exportJsonFile(payload)` | `invoke('mineradio-export-json-file', payload \|\| {})` | Opens native Save dialog (`.json` filter, `defaultName` sanitized), writes `payload.text` or `JSON.stringify(payload.data \|\| {}, null, 2)`. Returns `{ ok: true, filePath }` or `{ ok: false, canceled: true }` or `{ ok: false, error }`. |
| 57 | `exportLoginCookie(provider)` | `invoke('mineradio-export-login-cookie', provider \|\| '')` | Currently supports `'spotify'`; copies `.spotify-token.json` to Desktop as `Spotify_dang-nhap.txt`. Returns `{ ok: true, filePath }` or `{ ok: false, error, message? }`. |
| 58 | `importJsonFile()` | `invoke('mineradio-import-json-file')` | Opens native Open dialog (`.json`), reads UTF-8 text. Returns `{ ok: true, filePath, text }` or `{ ok: false, canceled: true }` or `{ ok: false, error }`. |
| 59 | `readCurrentFxAutosaveSync()` | `sendSync('mineradio-current-fx-autosave-read-sync')` | Synchronously returns `{ ok: true, payload: object \| null }` from `<userData>/current-fx-autosave.json` (max 12 MiB). See §3.3 for Tauri sync-bridge design. |
| 60 | `saveCurrentFxAutosaveSync(payload)` | `sendSync('mineradio-current-fx-autosave-save-sync', payload \|\| {})` | Synchronously writes `<userData>/current-fx-autosave.json` (max 12 MiB, atomic `.tmp` rename). Returns `{ ok: true }` or `{ ok: false, error }`. |
| 61 | `saveCurrentFxAutosave(payload)` | `invoke('mineradio-current-fx-autosave-save', payload \|\| {})` | Async equivalent of `saveCurrentFxAutosaveSync`. Returns `{ ok: true }` or `{ ok: false, error }`. |
| 62 | `onGlobalHotkey(callback)` | `on('mineradio-global-hotkey')` | Event payload: `{ action: string }`. Returns `unsubscribe: () => void`. |
| 63 | `setDesktopLyricsEnabled(enabled, payload)` | `invoke('mineradio-desktop-lyrics-set-enabled', !!enabled, payload \|\| {})` | Creates/shows or closes `desktop-lyrics` window, broadcasts `mineradio-desktop-lyrics-enabled-state`. Returns `{ ok: true }` or `{ ok: false, error }`. |
| 64 | `updateDesktopLyrics(payload)` | `invoke('mineradio-desktop-lyrics-update', payload \|\| {})` | Merges `payload` into `desktopLyricsState`; creates window if `nextState.enabled`, else forwards state to `desktop-lyrics`. Returns `{ ok: true }` or `{ ok: false, error }`. |
| 65 | `onDesktopLyricsLockState(callback)` | `on('mineradio-desktop-lyrics-lock-state')` | Event payload: `{ locked: boolean }`. Returns `unsubscribe: () => void`. |
| 66 | `onDesktopLyricsEnabledState(callback)` | `on('mineradio-desktop-lyrics-enabled-state')` | Event payload: `{ enabled: boolean }`. Returns `unsubscribe: () => void`. |
| 67 | `setWallpaperMode(enabled, payload)` | `invoke('mineradio-wallpaper-set-enabled', !!enabled, payload \|\| {})` | Enables/disables Full Desktop Mode (`fullDesktopModeRuntime` / `enableFullDesktopMode` / `disableFullDesktopMode`). Returns `{ ok, enabled, interactive?, error?, status }` (Linux/macOS: `{ ok: false, supported: false, reason: 'WINDOWS_ONLY', enabled: false }`). |
| 68 | `updateWallpaperMode(payload)` | `invoke('mineradio-wallpaper-update', payload \|\| {})` | Returns `{ ok: true, enabled: bool, interactive: bool, status: { ...fullDesktopStatus, recoveryTrayAvailable, escapeShortcutRegistered } }`. |
| 69 | `getWallpaperModeStatus()` | `invoke('mineradio-wallpaper-get-status')` | Returns `{ ok: true, status: { ...fullDesktopStatus, recoveryTrayAvailable, escapeShortcutRegistered } }`. |
| 70 | `requestGestureCameraPermission()` | `invoke('mineradio-gesture-camera-request-permission')` | Grants a 45s camera permission window for the main document. Returns `{ ok: true, expiresAt }` or `{ ok: false, error }`. |
| 71 | `updateDesktopIconShields(payload)` | `send('mineradio-full-desktop-icon-shields', payload \|\| {})` | Fire-and-forget IPC. Updates icon shield rects when `enabled === true && interactive === true`. Returns `undefined`. |
| 72 | `setDesktopSoftwareLocked(locked)` | `invoke('mineradio-full-desktop-set-software-lock', locked === true)` | Locks/unlocks software interaction in Full Desktop icon-coexistence mode. Returns `{ ok, enabled, interactive, locked, softwareInteractionLocked, ignoreMouseEvents, error, status }`. |
| 73 | `setDesktopIconsVisible(visible)` | `invoke('mineradio-full-desktop-set-icons-visible', visible !== false)` | Shows/hides Explorer desktop icons (`SysListView32`). Returns `{ ok, enabled, interactive, desktopIconsVisible, error?, status }`. |
| 74 | `requestDesktopKeyboardFocus(reason)` | `invoke('mineradio-full-desktop-request-keyboard-focus', String(reason \|\| 'renderer-pointerdown').slice(0, 80))` | Restores webview keyboard/IME focus during Full Desktop Mode (or refreshes ordinary window IME focus). Returns `{ ok, focused, mode?, error?, status? }`. |
| 75 | `updateDesktopPointerRoute(payload)` | `send('mineradio-full-desktop-pointer-route', { overSoftwareUi, overDesktopControls })` | Fire-and-forget IPC. Routes pointer pass-through vs interactive capture while software-locked in Full Desktop Mode. Returns `undefined`. |
| 76 | `onWallpaperModeState(callback)` | `on('mineradio-wallpaper-runtime-state')` | Event payload: `{ ...fullDesktopStatus, recoveryTrayAvailable, escapeShortcutRegistered }`. Returns `unsubscribe: () => void`. |
| 77 | `onStateChange(callback)` | `on('desktop-window-state')` | Event payload: `WindowState` (same shape as `getState()`). Returns `unsubscribe: () => void`. |

### 1.2 `window.desktopOverlay` (`desktop/overlay-preload.js`)

| # | JS Member / Signature | IPC Channel & Kind | Handler Behavior & Exact Return Shape |
|---|---|---|---|
| 1 | `onLyricsState(callback)` | `on('mineradio-desktop-lyrics-state')` | Event payload: `desktopLyricsState` (`{ enabled, text, progress, progressSpan, playing, playback, beatMapKey, beatMap, size, opacity, clickThrough, y, ... }`). Returns `unsubscribe: () => void`. |
| 2 | `onWallpaperState(callback)` | `on('mineradio-wallpaper-state')` | Event payload: `wallpaperState` (`{ enabled, title, artist, cover, playing, preset, opacity, frameRate, colors }`). Note: `wallpaper.html` is excluded from `package.json` build; keep `onWallpaperState` wired as a valid no-op listener for preload compatibility. Returns `unsubscribe: () => void`. |
| 3 | `setLyricsDrag(dragging)` | `invoke('mineradio-desktop-lyrics-set-dragging', !!dragging)` | Accepts `desktop-lyrics` or `main` sender. Returns `{ ok: true }`. |
| 4 | `setLyricsPointerCapture(active)` | `invoke('mineradio-desktop-lyrics-set-pointer-capture', !!active)` | Sets `desktopLyricsPointerCapture = !!active` and updates cursor ignore/capture behavior. Returns `{ ok: true }` or `{ ok: false, error }`. |
| 5 | `setLyricsHotBounds(bounds)` | `invoke('mineradio-desktop-lyrics-set-hot-bounds', bounds \|\| {})` | Clamps `{ left, top, right, bottom }` (`[-2000..4000]` / `[+1..6000]`) relative to `desktop-lyrics` window for middle-click hit testing. Returns `{ ok: true }`. |
| 6 | `setLyricsLockState(locked)` | `invoke('mineradio-desktop-lyrics-set-lock-state', !!locked)` | Updates `clickThrough = !!locked`, applies cursor pass-through, broadcasts `mineradio-desktop-lyrics-lock-state` to `main` and `mineradio-desktop-lyrics-state` to `desktop-lyrics`. Returns `{ ok: true, locked: boolean }`. |
| 7 | `moveLyricsBy(dx, dy)` | `invoke('mineradio-desktop-lyrics-move-by', Number(dx) \|\| 0, Number(dy) \|\| 0)` | When unlocked (`clickThrough === false`), clamps `dx, dy` to `[-160..160]` and moves `desktop-lyrics` window, storing `desktopLyricsUserBounds`. Returns `{ ok: true }` or `{ ok: false, error }` (`'NO_DESKTOP_LYRICS_WINDOW'` \| `'DESKTOP_LYRICS_LOCKED'`). |
| 8 | `closeLyrics()` | `invoke('mineradio-desktop-lyrics-set-enabled', false, {})` | Closes `desktop-lyrics` window and broadcasts `{ enabled: false }` on `mineradio-desktop-lyrics-enabled-state`. Returns `{ ok: true }`. |

---

## 2. Cargo Dependencies & `tauri.conf.json` Bundle Configuration

### 2.1 Workspace & `rust/desktop/Cargo.toml`

`rust/Cargo.toml` should define a Cargo workspace containing `"app"` and `"desktop"` so `rust/desktop` links `mineradio-app` in-process and shares `tokio`, `serde`, and `reqwest` without duplicate builds.

```toml
[package]
name = "mineradio-desktop"
version = "4.0.0"
edition = "2021"
description = "Mineradio Global Desktop Shell (Tauri v2)"
license = "GPL-3.0-only"

[build-dependencies]
tauri-build = { version = "2", features = [] }

[dependencies]
mineradio-app = { path = "../app" }

# Tauri v2 core + plugins
tauri = { version = "2", features = ["tray-icon", "image-png", "protocol-asset"] }
tauri-plugin-dialog = "2"
tauri-plugin-global-shortcut = "2"
tauri-plugin-clipboard-manager = "2"
tauri-plugin-shell = "2"

# Async runtime & serialization
tokio = { version = "1", features = ["rt-multi-thread", "net", "fs", "sync", "time", "process", "macros"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
axum = "0.7" # matches rust/app for desktop-internal endpoints (/ __desktop/*) or direct router merge

# HTTP client (pure Rust TLS — zero OpenSSL system dependency on Linux/macOS/Windows)
reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }

# Local music metadata, lyric decoding, system info, crypto
lofty = "0.22"
sysinfo = "0.33"
sha2 = "0.10"
hex = "0.4"
rand = "0.8"
base64 = "0.22"
url = "2"
encoding_rs = "0.8"
regex = "1"
percent-encoding = "2"

[target.'cfg(windows)'.dependencies]
windows = { version = "0.58", features = [
  "Win32_Foundation",
  "Win32_Graphics_Dwm",
  "Win32_Graphics_Gdi",
  "Win32_Security",
  "Win32_System_Memory",
  "Win32_System_ProcessStatus",
  "Win32_System_Registry",
  "Win32_System_Threading",
  "Win32_UI_HiDpi",
  "Win32_UI_Input_KeyboardAndMouse",
  "Win32_UI_WindowsAndMessaging",
] }
```

### 2.2 `rust/desktop/tauri.conf.json`

Key migration details from `package.json` (`build` section) and `build/`:
- `identifier`: `"com.khanhle1306uet.mineradio.global"` (matches `APP_USER_MODEL_ID` / `build.appId`)
- `productName`: `"Mineradio Global"`
- `mainBinaryName`: `"Mineradio"` (matches `win.executableName`)
- `bundle.targets`: `["nsis", "msi", "deb", "appimage", "dmg", "app"]`
- `bundle.icon`: generate full icon set (`32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.icns`, `icon.ico`) from `build/icon.png` and `build/icon.ico` into `rust/desktop/icons/`, or reference `../../build/icon.ico` and `../../build/icon.png` (macOS `.dmg`/`.app` requires `.icns` generated via `cargo tauri icon ../../build/icon.png`).
- `bundle.windows.nsis`: point `installerIcon` (`../../build/icon.ico`), `headerImage` (`../../build/installerHeader.bmp`), `sidebarImage` (`../../build/installerSidebar.bmp`). Note: `build/installer.nsh` contains Electron-specific kill/migration logic (`Mineradio.exe`); either adapt a clean Tauri NSIS hook (`installerHooks`) or keep `installer.nsh` only if ported to Tauri NSIS macros (`!macro customInstall` / `!macro customUnInstall`).
- `bundle.resources`: `["../../public/**/*"]` so `public/` is available on disk in `resource_dir()` in all packaged builds.
- `app.windows`: define `"main"` with `visible: false`, `decorations: false`, `transparent: true`, `resizable: true`, `minWidth: 960`, `minHeight: 540`, `title: "Mineradio Global"` (actual initial bounds are computed dynamically in `setup` to match `getWindowedBounds()`, i.e., `16:9` at `3/4` of display work area).
- **CRITICAL Tauri v2 Security Capability (`rust/desktop/capabilities/default.json`)**:
  Because `main` and `desktop-lyrics` load `http://127.0.0.1:<port>/...` (and NOT `tauri://localhost`), Tauri v2 **blocks** `window.__TAURI_INTERNALS__` IPC unless the capability explicitly grants remote access to localhost:
  ```json
  {
    "$schema": "../gen/schemas/desktop-schema.json",
    "identifier": "default",
    "description": "Mineradio local loopback webview capabilities",
    "windows": ["main", "desktop-lyrics"],
    "remote": {
      "urls": ["http://127.0.0.1:*/*", "http://localhost:*/*"]
    },
    "permissions": [
      "core:default",
      "dialog:default",
      "global-shortcut:allow-register",
      "global-shortcut:allow-unregister",
      "global-shortcut:allow-is-registered",
      "clipboard-manager:allow-read-text",
      "clipboard-manager:allow-write-text",
      "shell:allow-open"
    ]
  }
  ```
  Additionally, in `tauri.conf.json` -> `app.macOSPrivateApi: true` is required for transparent macOS windows (`desktop-lyrics` and `main`), and `app.security.csp: null` (or preserving `server.js` CSP) prevents Tauri from rewriting external CDN / audio stream CSP headers on the loopback server.

---

## 3. Cross-Platform Architecture (Windows, Linux, macOS)

### 3.1 In-Process `rust/app` Spawning & `public/` Asset Serving

1. **Path & Env Setup Before Server Boot**:
   - Resolve `STABLE_USER_DATA_PATH`:
     - If `MINERADIO_STARTUP_QA_HIDDEN=1` and `MINERADIO_STARTUP_QA_USER_DATA` is an absolute path, use it.
     - Otherwise `app.path().app_data_dir()` (`%APPDATA%\Mineradio Global` on Windows, `~/.local/share/com.khanhle1306uet.mineradio.global` or `Mineradio Global` on Linux, `~/Library/Application Support/com.khanhle1306uet.mineradio.global` on macOS — preserve existing Electron `appData/Mineradio Global` on Windows so existing user data migrates automatically!).
   - Read `<userData>/cache-settings.json` (`defaultCacheRootPath`: `D:\MineradioCache` if `D:\` exists on Windows, else `<userData>/cache`). Create `lyrics/`, `beatmaps/`, `native-helper-temp/`.
   - Pass resolved config directly to `mineradio_app::AppConfig` (and set process env vars for compatibility):
     - `HOST=127.0.0.1`, `MINERADIO_BEAT_CACHE_DIR`, `CUEFIELD_FEEDBACK_FILE`, `MINERADIO_LISTEN_SYNC_FILE`, `SPOTIFY_TOKEN_FILE`, `SPOTIFY_CONFIG_FILE`.
2. **Ephemeral Loopback Bind (`127.0.0.1:0`)**:
   - Bind `tokio::net::TcpListener::bind("127.0.0.1:0").await` inside `tauri::async_runtime::block_on` (or spawned task with oneshot channel) during `Builder::setup`.
   - Read `let port = listener.local_addr()?.port();`. This guarantees zero `EADDRINUSE` collisions even if port 3000 is occupied, and avoids the race between `findOpenPort` and `listen` in `desktop/main.js`.
   - Attach two internal desktop-only routes onto the `axum::Router` (protected by a per-launch 256-bit `X-Mineradio-Desktop-Token` header or unguessable path token):
     - `POST /__desktop/fx-autosave` (for synchronous `saveCurrentFxAutosaveSync` via `sendBeacon` / sync XHR)
     - `/__desktop/local-media/{kind}/{id}` and `/__desktop/wallpaper-media/{kind}/{id}` (HTTP fallback with standard `Range` byte-serving alongside custom URI protocols).
   - Spawn `axum::serve(listener, router)` on `tauri::async_runtime::spawn`.
3. **Serving `public/` in Dev vs Bundled Builds**:
   - Resolution order for `public_dir`:
     1. `std::env::var("MINERADIO_PUBLIC_DIR")` if set and exists.
     2. In `cfg!(debug_assertions)` (`cargo tauri dev`): `Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public")`.
     3. In bundled release builds: `app.path().resource_dir()?.join("public")` (populated via `bundle.resources: ["../../public/**/*"]`; note Tauri preserves relative parent segments as `_up_/_up_/public` unless mapped as `"../../public": "public"` — use object syntax or check both `resource_dir.join("public")` and `resource_dir.join("_up_/_up_/public")`).
   - Pass `public_dir` to `rust/app` static asset handler.

### 3.2 `initialization_script` Injection & Sync FX Autosave Bridge

Tauri v2 executes `WebviewWindowBuilder::initialization_script(js)` **before** any page script on every navigation.

1. **Origin Guard**:
   - Wrap the entire script in an origin check:
     ```js
     if (window.location.origin !== "http://127.0.0.1:" + __PORT__) return;
     ```
     This mirrors Electron's `isTrustedMainWindowIpc` / `isTrustedDesktopLyricsWindowIpc` so external navigations never receive `window.desktopWindow` or `window.desktopOverlay`.
2. **Synchronous `readCurrentFxAutosaveSync` & `saveCurrentFxAutosaveSync`**:
   - **Problem**: `public/js/modules/02-visual/04-visual-settings-persistence.js` calls `window.desktopWindow.readCurrentFxAutosaveSync()` synchronously during initial script evaluation (`readSavedLyricLayout()`) and `saveCurrentFxAutosaveSync(payload)` synchronously inside `beforeunload` / `flushLyricLayoutSave()`. Tauri's `window.__TAURI_INTERNALS__.invoke` is strictly asynchronous (`Promise`).
   - **Solution (Zero `public/` changes required)**:
     - **Boot Read**: Before building the `main` window, Rust reads `<userData>/current-fx-autosave.json` (validating size `<= 12 MiB` and JSON object structure) and serializes it into the `initialization_script` as `let __fxAutosaveCache = <JSON_OR_NULL>;`. `readCurrentFxAutosaveSync()` synchronously returns `{ ok: true, payload: __fxAutosaveCache ? structuredClone(__fxAutosaveCache) : null }`.
     - **Note on Reloads**: Because `initialization_script` runs again on page reload, either update the window's stored payload via a tiny synchronous `GET /__desktop/fx-autosave?token=<desktopToken>` **only if** `__fxAutosaveCache` could be stale after an in-session write + reload, OR keep `initialization_script` reading a fresh snapshot? Even simpler: `initialization_script` is static per `WebviewWindow`, so on `saveCurrentFxAutosave` / `saveCurrentFxAutosaveSync`, ALSO update `window.__fxAutosaveCache` AND mirror to `localStorage` (which `04-visual-settings-persistence.js` already reads and merges by timestamp!), OR do a single synchronous `XMLHttpRequest('GET', '/__desktop/fx-autosave?token=...', false)` on boot if `performance.navigation` / reload occurred (a local loopback `127.0.0.1` sync XHR takes `< 0.5 ms` in `axum` and guarantees reload freshness!).
     - **Sync Write (`saveCurrentFxAutosaveSync(payload)`)**:
       1. Validate `payload` is a plain object; update `__fxAutosaveCache = payload`.
       2. During `pagehide` / `beforeunload` (or anywhere `saveCurrentFxAutosaveSync` is called), issue `navigator.sendBeacon("http://127.0.0.1:" + __PORT__ + "/__desktop/fx-autosave?token=" + __DESKTOP_TOKEN__, new Blob([JSON.stringify(payload)], { type: "application/json" }))` (if outside unload or if `sendBeacon` returns `false`, fallback to synchronous `XMLHttpRequest('POST', ...)` with `async = false`). Return `{ ok: true }`.
       3. Also intercept `tauri::WindowEvent::CloseRequested` on `main`: prevent immediate close once, run `window.eval("typeof flushLyricLayoutSave==='function' && flushLyricLayoutSave('main-close')")`, wait briefly (up to 800 ms) or receive flush ACK, then close — mirroring `flushMainWindowFxAutosave` in `desktop/main.js`.
3. **Clipboard (`copyText` / `readText`)**:
   - `copyText(text)`: Calls `window.__TAURI_INTERNALS__.invoke('plugin:clipboard-manager|write_text', { text: String(text || '') })` (and `navigator.clipboard?.writeText`) fire-and-forget, returning `{ ok: true }` synchronously.
   - `readText()`: Returns `window.__TAURI_INTERNALS__.invoke('desktop_read_clipboard_text')` resolving to `{ ok: true, text }`. (Verified: `07-fx/00-preset-archive-data.js:1060` awaits `Promise.resolve(api.readText())`.)
4. **Event Listeners (`onStateChange`, `onGlobalHotkey`, `onLyricsState`, etc.)**:
   - Use `window.__TAURI_INTERNALS__.invoke('plugin:event|listen', ...)` (or `@tauri-apps/api/event` equivalent helper embedded in `initialization_script`) to register listeners and return an unsubscribe function `() => unlisten()`.
5. **`importLocalMusicFiles(files)` Without Electron `webUtils.getPathForFile`**:
   - In Tauri v2, browser `<input type="file">` and DOM `DragEvent.dataTransfer.files` `File` objects do not carry OS file paths for security reasons.
   - **Drag-and-drop**: Register Tauri's `WebviewWindow` `on_window_event(WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }))` in Rust, emit a `"mineradio-native-drop"` event with `{ files: [{ name, size, path }] }` to `main`. In `initialization_script`, correlate `(file.name, file.size)` from `files` with the most recent native drop paths within ~2s and call `authorize` + `import`.
   - **`<input type="file">` fallback**: When no native path exists (e.g., user picked files via HTML `<input>`), read `file.arrayBuffer()` / upload via `fetch("http://127.0.0.1:" + __PORT__ + "/__desktop/local-library/import-upload?token=" + __DESKTOP_TOKEN__, { method: "POST", body: formData })` (saving uploaded files to `<userData>/local-music-library/imported/` or staging them for `lofty` parsing), OR intercept `triggerUploadInput` if needed. The `FormData` upload fallback keeps `public/js/modules/06-lyrics/05-upload-dragdrop.js` 100% untouched!

### 3.3 Subsystem Design Across Windows, Linux, and macOS

#### System Tray & Close Behavior
- Build via `tauri::tray::TrayIconBuilder::with_id("mineradio-tray")` using `include_bytes!("../../../build/icon.png")` (decoded via `tauri::image::Image::from_bytes`).
- Menu items:
  1. `Hiển thị Mineradio Global` -> restores/unhides/focuses `main`.
  2. `Thoát chế độ Desktop đầy đủ` (Windows-only, enabled/visible only when Full Desktop Mode is active) -> calls `disable_full_desktop_mode`.
  3. Predefined separator.
  4. `Thoát` -> runs cleanup, exits app (`app.exit(0)`).
- Left-click (`TrayIconEvent::Click { button: MouseButton::Left, .. }`) and double-click focus `main`.
- Works natively on Windows, Linux (requires `libayatana-appindicator3` / `libappindicator3` on X11/Wayland), and macOS menu bar.
- Persist/honor `closeBehavior` (`'exit' | 'tray'`): on `WindowEvent::CloseRequested`, if `closeBehavior == "tray"` and not quitting, `api.prevent_close()`, flush FX autosave, and `window.hide()`.

#### Global Hotkeys (`tauri-plugin-global-shortcut`)
- Implement `configure_global_hotkeys(bindings: Vec<{ action, accelerator }>)`:
  - Unregister all previously tracked shortcuts via `app.global_shortcut().unregister_all()`.
  - Translate Electron accelerator tokens (`CommandOrControl` -> `CmdOrCtrl` or `Super`/`Ctrl`, `MediaPlayPause`, `MediaNextTrack`, `MediaPreviousTrack`, `Escape`, etc.) to `tauri_plugin_global_shortcut::Shortcut`.
  - On registration failure, return `{ action, accelerator, ok: false, conflict: { sourceName: "Hệ thống / Phần mềm khác", sourceIcon: "warning", reason: "Tổ hợp phím này đang được sử dụng hoặc thuộc quyền giữ của hệ thống" } }`.
  - When triggered (`ShortcutState::Pressed`), emit `"mineradio-global-hotkey"` `{ action }` to `main`.
- **Linux Wayland note**: Global shortcuts on Wayland require desktop portal (`xdg-desktop-portal` GlobalShortcuts) or XWayland; if registration fails on Wayland, return the standard `conflict` object cleanly without panicking.

#### Transparent Click-Through `desktop-lyrics` Overlay Window
- Created via `tauri::WebviewWindowBuilder::new(app, "desktop-lyrics", WebviewUrl::External(url))` where `url` is `http://127.0.0.1:<port>/desktop-lyrics.html`.
- Window properties:
  - `transparent(true)`, `decorations(false)`, `shadow(false)`, `resizable(false)`, `skip_taskbar(true)`, `always_on_top(true)`, `visible(false)`, `focusable(false)`.
  - `visible_on_all_workspaces(true)` (macOS/Linux; guarded with `.ok()` if unsupported on some Linux WMs).
  - Default bounds computed identically to `desktopLyricsDefaultBounds`: `width = clamp(bounds.width * 0.72, 880, bounds.width - 96)`, `height = clamp(bounds.height * 0.38, 340, min(560, bounds.height - 96))`, centered horizontally, `yRatio` (0.08..0.92, default 0.76) vertically.
- **Click-Through & Middle-Click Unlock**:
  - `win.set_ignore_cursor_events(should_ignore)` (`should_ignore = locked || !pointer_capture`).
  - Because Tauri/winit `set_ignore_cursor_events(true)` does not forward hover events on Windows/macOS like Electron's `{ forward: true }`, run a lightweight background cursor/middle-click poller while `desktop-lyrics` is enabled:
    - **Windows (`#[cfg(windows)]`)**: `GetAsyncKeyState(VK_MBUTTON)` + `GetCursorPos` every 24 ms (matching `startDesktopLyricsMousePoller` in `desktop/main.js`, now pure Win32 with zero PowerShell subprocesses!). Also toggle `set_ignore_cursor_events(false)` when cursor enters `desktopLyricsHotBounds` while unlocked so hover hints and drag work seamlessly.
    - **macOS (`#[cfg(target_os = "macos")]`)**: Poll `CGEventSourceButtonState` (`kCGEventSourceStateCombinedSessionState`, middle button `2`) + `NSEvent::mouseLocation` / `CGEvent` cursor position.
    - **Linux (`#[cfg(target_os = "linux")]`)**: X11 `XQueryPointer` when running under X11; on Wayland where global pointer polling is restricted by the compositor, also bind a configurable global/window shortcut or allow unlocking from the main window's Desktop Lyrics settings toggle (`setLyricsLockState(false)` via `main`).
- **Platform caveats**:
  - Windows: Transparent WebView2 requires WebView2 runtime `>= 100` and `transparent(true)` (disable `use_https_scheme` on Windows so `http://127.0.0.1` loads fast without mixed-content issues).
  - Linux: Requires a compositing WM for `transparent(true)`. On Wayland, `set_position` on top-level windows is ignored by the compositor; consider `gtk-layer-shell` in future or document Wayland positioning limitation (`moveLyricsBy` returns `{ ok: true }` best-effort).
  - macOS: Requires `macOSPrivateApi: true` in `tauri.conf.json` for `transparent(true)` on `WKWebView`.

#### Local Music Library (`lofty`) & Audio/Cover Streaming
- **Metadata & Covers (`lofty`)**:
  - Replaces `music-metadata`. Use `lofty::probe::Probe::open(path)?.read()?`:
    - Duration: `tagged_file.properties().duration().as_secs_f64()`.
    - Tags: `primary_tag().or_else(|| first_tag())` -> `title()`, `artist()`, `album()`. Fallback title = file stem, fallback artist = `"Nhạc cục bộ"`, fallback album = parent relative dir.
    - Embedded cover: first `Picture` in `tag.pictures()`, check MIME (`image/jpeg`, `image/png`, `image/webp`, `image/gif`, `image/bmp`), enforce exact budget (`<= 6 MiB`, dimensions `<= 4096x4096`, `width * height <= 12_582_912`, unknown dimensions `<= 1 MiB`), write to `<userData>/local-music-library/covers/<id>-<sha256_16>.<ext>` atomically.
    - Lyrics: check sidecar `<stem>.lrc` in same directory first (`<= 512 KiB`, decode BOM UTF-8 / UTF-16LE / UTF-16BE / fallback UTF-8 / GB18030 via `encoding_rs`), then embedded lyrics (`ItemKey::Lyrics` / `SYLT` formatted as `[mm:ss.mmm]`).
- **ID & Index**:
  - `id`: first 24 hex chars of `SHA-256(normalized_path)` (lowercased on Windows, case-sensitive on Linux/macOS).
  - Persist `<userData>/local-music-library.json` (`version: 1`, `mediaToken: 48-hex`, `records[]`, max 16 MiB, atomic `.tmp` + `rename`).
- **Media Streaming (`mineradio-local://` + HTTP Range)**:
  - Register `mineradio-local` via `tauri::Builder::register_asynchronous_uri_scheme_protocol("mineradio-local", ...)`, parsing `mineradio-local://audio/<id>?v=...&cap=<mediaToken>` and `mineradio-local://cover/<id>?...`.
  - Support `GET` and `HEAD`, `Accept-Ranges: bytes`, `206 Partial Content` (`Content-Range: bytes start-end/size`), `416 Range Not Satisfiable`, `Cross-Origin-Resource-Policy: cross-origin`, `X-Content-Type-Options: nosniff`.
  - Note: WebKitGTK (Linux) and WKWebView (macOS) sometimes have quirks with `<audio>` seeking over custom URI schemes if `206` chunking isn't streamed cleanly. Using `http://127.0.0.1:<port>/__desktop/local-media/{kind}/{id}?v=...&cap=...` as an optional fallback (or primary `localUrl` if WebKitGTK fails custom scheme range seeks — remember `05-cover-loading-crop.js` & `11-main-loop.js` accept both `http://` and `mineradio-local://`!) guarantees rock-solid seeking on all 3 OSes. Register `mineradio-local://` regardless for full compatibility with persisted tracks.

#### Built-In Playlists Store, Lyric Cache & FX Autosave
- **Built-in Playlists (`<userData>/built-in-playlists.json`)**:
  - `version: 1`, max 100 playlists, max 5000 tracks/playlist, max 32 MiB file, max 48 KiB serialized per track.
  - Exact provider normalization (`ytmusic`, `soundcloud`, `nct`, `spotify`, `local`), `TRACK_FIELDS` allowlist, `builtInIdentity` deduplication, pagination (`offset`, `limit` 1..500 default 96), atomic `.tmp` + `rename`.
- **Lyric Cache (`<cacheRoot>/lyrics/<sha256(key)>.json`)**:
  - `version: 1`, max 1 MiB per entry, max 96 MiB total directory size pruned oldest-mtime-first asynchronously after writes.
- **FX Autosave (`<userData>/current-fx-autosave.json`)**:
  - Plain JSON object, max 12 MiB, atomic `.tmp` + `rename`, preloaded into `initialization_script` and synced via `sendBeacon` / sync XHR / `invoke`.

#### Spotify PKCE OAuth Flow
- Pure Rust implementation replacing `openSpotifyMusicLoginWindow` & `verifySpotifyOAuthCallbackEndpoint`:
  1. Read `SPOTIFY_CONFIG_FILE` (`.spotify-credentials.json`) / env `SPOTIFY_CLIENT_ID` & `SPOTIFY_REDIRECT_URI` (default `http://127.0.0.1:43879/callback`).
  2. `verifySpotifyMusicSetup`: binds `TcpListener` on `redirectUri` host:port (`127.0.0.1:43879`) and drops it immediately to detect `SPOTIFY_CALLBACK_PORT_BUSY`.
  3. `openSpotifyMusicLogin`:
     - Generates 48-byte `code_verifier` (`base64url`), `code_challenge = base64url(sha256(verifier))` (`S256`), and 16-byte hex `state`.
     - Binds ephemeral `axum` / `tokio` HTTP callback server on `redirectUri` with a 180s timeout (`SPOTIFY_OAUTH_TIMEOUT`).
     - Opens `https://accounts.spotify.com/authorize?...` via `app.shell().open(&auth_url, None)`.
     - On callback: verifies `state`, extracts `code`, POSTs `https://accounts.spotify.com/api/token` via `reqwest` (`rustls-tls`), writes `<userData>/.spotify-token.json` atomically, responds with `spotifyOAuthResultHtml(ok, message)`, closes callback server.

#### System Memory Snapshot & Trimming (`sysinfo`)
- Replace `desktop/system-memory.js` PowerShell + `GlobalMemoryStatusEx` polling with `sysinfo::System`:
  - `totalBytes = sys.total_memory()`, `freeBytes = sys.available_memory()` (or `free_memory()`), `usedBytes = totalBytes.saturating_sub(freeBytes)`, `rssMB = process.memory() / 1_048_576`. (Note: in `sysinfo` 0.30+, `total_memory()` returns bytes directly.)
  - `heapMB`: `0` (or WebView memory if queried; Rust has no V8 heap in the main process).
- **Trimming / System Purge**:
  - `#[cfg(windows)]`: Direct Win32 FFI via `windows` crate (`EmptyWorkingSet`, `OpenProcessToken` + `AdjustTokenPrivileges` for `SeProfileSingleProcessPrivilege`/`SeIncreaseQuotaPrivilege`, `NtSetSystemInformation` for `SystemMemoryListInformation` / `SystemFileCacheInformationEx`) — **eliminates all temporary `.ps1` scripts and `powershell.exe` spawns**. Elevated purge can still optionally relaunch a small `--purge-memory-elevated` flag on the own binary via `ShellExecuteW` (`runas`) if `autoElevate == true`.
  - `#[cfg(not(windows))]`: `trimAppMemory` returns `{ ok: true, trimmed: 0, unsupported: true, scope: 'app' }`; `purgeSystemMemory` returns `{ ok: false, unsupported: true, message: 'System memory purge is Windows-only.' }`.

#### Wallpaper Engine Library & Native Scene Runtime
- **Library Scanning (Cross-Platform)**:
  - **Steam library discovery**:
    - Windows (`#[cfg(windows)]`): Read registry `HKCU\Software\Valve\Steam` (`SteamPath`/`SteamExe`) and `HKLM\SOFTWARE\WOW6432Node\Valve\Steam` / `HKLM\SOFTWARE\Valve\Steam` (`InstallPath`) via `windows::Win32::System::Registry` + standard drive fallbacks (`C:\Program Files (x86)\Steam`, etc.).
    - Linux (`#[cfg(target_os = "linux")]`): Check `~/.local/share/Steam`, `~/.steam/steam`, `~/.var/app/com.valvesoftware.Steam/.local/share/Steam`.
    - macOS (`#[cfg(target_os = "macos")]`): Check `~/Library/Application Support/Steam`.
  - Parse `steamapps/libraryfolders.vdf` & `config/libraryfolders.vdf`, scan `steamapps/workshop/content/431960` and `steamapps/common/wallpaper_engine/projects/myprojects` + user `manualRoots` (`wallpaper-engine-library.json`).
  - Parse `project.json` (<= 1 MiB), validate `PKGV\d{4}` magic in `.pkg`/`.pak` headers, compute `analyzeSceneProperties` & `muteProperties`, serve `mineradio-wallpaper://` (`media` and `preview` with `Range` support) via `register_asynchronous_uri_scheme_protocol("mineradio-wallpaper", ...)` (plus HTTP fallback).
  - Note: Direct video/image Wallpaper Engine projects (`safetyMode: "direct-media"`) play cross-platform on Windows, Linux, and macOS!
- **Native Scene Execution (`wallpaper32.exe` / `wallpaper64.exe` + DWM)**:
  - `#[cfg(windows)]`: Probe & launch native Wallpaper Engine executable and embed via Win32 DWM thumbnail APIs (`DwmRegisterThumbnail`, `DwmUpdateThumbnailProperties`).
  - `#[cfg(not(windows))]`: `getWallpaperEngineRuntimeStatus` returns `{ ok: true, available: false, reason: 'WALLPAPER_ENGINE_WINDOWS_ONLY', active: false, id: '', sessionId: '', sourceId: '' }`; `startWallpaperEngineScene` / `prepareWallpaperEngineGlassCapture` / `activateWallpaperEngineDwmSurface` return `{ ok: false, supported: false, reason: 'WINDOWS_ONLY', error: 'WALLPAPER_ENGINE_WINDOWS_ONLY' }`.

#### Full Desktop Mode (`#[cfg(windows)]` vs Linux/macOS)
- **`#[cfg(windows)]`**:
  - Port `wallpaper-mode-runtime.js` (`WorkerW` attach via `FindWindowW("Progman")`, `SendMessageTimeoutW(..., 0x052C, ...)`, `EnumWindows` for `SHELLDLL_DefView` + sibling `WorkerW`, `SetParent`, `SetWindowLongPtrW` `WS_CHILD` / `WS_POPUP`, `SetWindowPos`, `SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`) and `full-desktop-mode-runtime.js` / `desktop-icon-shape-runtime.js` / `desktop-native-icon-layer-runtime.js` to pure Rust Win32 calls via the `windows` crate using `main_window.hwnd()` (from `raw-window-handle` / Tauri `window.hwnd()`).
  - Eliminates all `powershell.exe` child processes and temp `.ps1` compilation overhead.
- **`#[cfg(not(windows))]` (Linux & macOS)**:
  - `setWallpaperMode`, `updateWallpaperMode`, `getWallpaperModeStatus`, `setDesktopSoftwareLocked`, `setDesktopIconsVisible`, `requestDesktopKeyboardFocus` (falls back to `window.set_focus()` on non-Windows) return clean structured non-error-throwing responses:
    ```json
    {
      "ok": false,
      "supported": false,
      "reason": "WINDOWS_ONLY",
      "enabled": false,
      "active": false,
      "interactive": false,
      "error": "WINDOWS_ONLY"
    }
    ```
  - `updateDesktopIconShields` and `updateDesktopPointerRoute` are silent no-ops on Linux/macOS.
  - Note: `desktop-lyrics` (transparent floating lyrics overlay) IS cross-platform and works on Windows, Linux, and macOS independently of Windows Full Desktop Mode.

---

## 4. Recommended `rust/desktop` Module Layout

```text
rust/desktop/
├── Cargo.toml
├── build.rs                      # tauri_build::build()
├── tauri.conf.json
├── capabilities/
│   └── default.json              # remote localhost:* / 127.0.0.1:* IPC permissions
├── icons/                        # generated from build/icon.png & build/icon.ico
└── src/
    ├── main.rs                   # #[cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
    ├── lib.rs                    # Tauri Builder, plugins, URI schemes, setup(), tray, window events
    ├── bridge_js.rs              # Generates initialization_script for main & desktop-lyrics
    ├── server_host.rs            # Spawns rust/app on 127.0.0.1:0 + /__desktop/* internal routes
    ├── state.rs                  # AppPaths, CacheSettings, DesktopState, closeBehavior, FX autosave
    ├── commands/
    │   ├── window.rs             # minimize/restore/fullscreen/close/state/focus/clipboard
    │   ├── local_library.rs      # lofty metadata, .lrc decoding, covers, atomic JSON store
    │   ├── playlists.rs          # built-in-playlists.json CRUD & pagination
    │   ├── cache_storage.rs      # cache-settings.json, lyric cache LRU prune, JSON import/export
    │   ├── memory.rs             # sysinfo snapshot + #[cfg(windows)] working-set/standby purge
    │   ├── spotify_oauth.rs      # PKCE + localhost:43879 callback server + reqwest exchange
    │   ├── hotkeys.rs            # tauri-plugin-global-shortcut registration & conflict reporting
    │   ├── desktop_lyrics.rs     # transparent overlay window, hot-bounds, middle-click poller
    │   ├── wallpaper_engine.rs   # Steam VDF discovery, project.json/PKGV scanner, #[cfg(windows)] runtime
    │   └── full_desktop.rs       # #[cfg(windows)] WorkerW/DefView vs #[cfg(not(windows))] WINDOWS_ONLY
    └── win32/                    # #[cfg(windows)] pure Rust FFI (workerw, dwm, icon_layer, memory)
```
