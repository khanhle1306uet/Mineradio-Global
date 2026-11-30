# Mineradio Global — Storage Layout & Process Lifecycle (`v4.0.2+`)

## 1. Directory Layout (Read-Only Install vs. Writable User Data & Cache)

To prevent permission errors (`EACCES` / read-only Program Files), cache bloat on system folders, and upgrade data loss, Mineradio Global strictly separates:

| Layer | Windows Default | macOS Default | Linux Default | Notes |
| --- | --- | --- | --- | --- |
| **Install / Binary Root (Read-Only)** | `%LOCALAPPDATA%\Programs\Mineradio Global\` (NSIS `currentUser`) | `/Applications/Mineradio Global.app` | `/usr/bin/Mineradio` or AppImage mount | Contains `Mineradio.exe`, `public/` bundle, resources. Never written to at runtime. |
| **Persistent User Data (`user_data_dir`)** | `%APPDATA%\Mineradio Global\` | `~/Library/Application Support/com.khanhle1306uet.mineradio.global/` | `$XDG_DATA_HOME/com.khanhle1306uet.mineradio.global/` | Stores `built-in-playlists.json`, `local-music-library.json`, `current-fx-autosave.json`, `cache-settings.json`, `webview-profile/`, OAuth tokens, and listen-sync journal (atomic temp-write + rename). |
| **WebView2 / Chromium Profile (`webview_data_dir`)** | `%APPDATA%\Mineradio Global\webview-profile\` | `~/Library/Application Support/com.khanhle1306uet.mineradio.global/webview-profile/` | `$XDG_DATA_HOME/com.khanhle1306uet.mineradio.global/webview-profile/` | Pinned inside `user_data_dir` (decoupled from disposable cache so changing/clearing cache never deletes `localStorage` or `IndexedDB`). Shared by `main` and `desktop-lyrics` windows, capped at 50 MB disk cache + 32 MB media cache, `--renderer-process-limit=2`. |
| **Managed Cache Root (`default_cache_root_path`)** | `%LOCALAPPDATA%\Mineradio Global\cache\` | `~/Library/Caches/com.khanhle1306uet.mineradio.global/` | `$XDG_CACHE_HOME/mineradio-global/` | User-configurable in Settings (`cache-settings.json`); auto-probed for write access at startup with clean fallback to `<user_data_dir>/cache-fallback` or `%TEMP%`. |
| **Beatmaps & Lyrics Cache** | `<cache_root>\beatmaps\`, `<cache_root>\lyrics\` | Same subfolders under cache root | Same subfolders under cache root | Any writable local drive is supported (no drive-letter blocks). |

## 2. Startup & Clean Shutdown Lifecycle

1. **Startup**:
   - Windows attaches `Mineradio.exe` to a kernel **`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`** Job Object ([process_lifecycle.rs](../rust/desktop/src/process_lifecycle.rs)). Any child (`msedgewebview2.exe`, `ffmpeg.exe`, Wallpaper Engine scene) inherits membership.
   - The embedded Axum app server binds deterministically to `http://127.0.0.1:17430` (probing `17430..17449` before ephemeral fallback, or honoring `MINERADIO_APP_PORT`) so frontend `localStorage` and `IndexedDB` keep the same origin across restarts and version upgrades.
   - A **single** `DesktopState` is constructed and shared across the embedded Axum app server (`127.0.0.1:<port>`), desktop helper server (`127.0.0.1:<ephemeral>`), IPC handlers, and URI schemes.
2. **Shutdown (`CloseBehavior::Exit`, Tray Quit, or Restart)**:
   - Flushes `current-fx-autosave.json` synchronously via WebView evaluation + `Notify`.
   - Stops Wallpaper Engine DWM/child runtime, disables Full-Desktop embed mode, closes `desktop-lyrics`, unregisters global shortcuts, and removes the tray icon.
   - Shuts down both embedded HTTP servers (`BoundServer` and `BoundDesktopHelper`), destroys WebView windows, trims backend runtime caches, kills all tracked `ffmpeg` PIDs (`kill_all_active_ffmpeg()`), and walks the descendant PID tree bottom-up (`terminate_all_descendant_processes()`).
   - `RunEvent::Exit` and the Win32 Job Object act as kernel/runtime backstops so zero orphan processes remain.

## 3. Memory Footprint Controls

- In-memory HLS cache capped at **16 MB / 2 entries** using zero-copy `bytes::Bytes` slices.
- Stale HLS proxy sessions pruned after 120s–600s and capped at 16 active entries.
- Duplicate `DesktopState` construction removed (halving local/wallpaper library index memory).
- `mineradio_memory_trim_app` clears backend HLS/bundle/discover caches alongside Win32 `EmptyWorkingSet` across the app tree.
- Note for Task Manager inspection: `language_server` belongs to the developer IDE/editor workspace, NOT Mineradio Global (`Mineradio.exe` + its `msedgewebview2.exe` child tree).
