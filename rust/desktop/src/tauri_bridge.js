(function () {
  'use strict';

  const __APP_PORT__ = __MINERADIO_APP_PORT__;
  const __DESKTOP_PORT__ = __MINERADIO_DESKTOP_PORT__;
  const __DESKTOP_TOKEN__ = __MINERADIO_DESKTOP_TOKEN__;
  const __WINDOW_KIND__ = __MINERADIO_WINDOW_KIND__;
  let __fxAutosaveCache = __MINERADIO_FX_AUTOSAVE__;
  let __fxCacheHydratedFromDisk = false;

  const expectedOrigin = 'http://127.0.0.1:' + __APP_PORT__;
  if (window.location.origin !== expectedOrigin) return;

  const desktopBaseUrl = 'http://127.0.0.1:' + __DESKTOP_PORT__;

  function invoke(cmd, args) {
    const internals = window.__TAURI_INTERNALS__;
    if (!internals || typeof internals.invoke !== 'function') {
      return Promise.reject(new Error('TAURI_INTERNALS_UNAVAILABLE'));
    }
    return internals.invoke(cmd, args || {});
  }

  function sendFireAndForget(cmd, args) {
    invoke(cmd, args).catch(function () {});
  }

  function listenEvent(eventName, callback) {
    if (typeof callback !== 'function') return function () {};
    const internals = window.__TAURI_INTERNALS__;
    if (!internals || typeof internals.invoke !== 'function' || typeof internals.transformCallback !== 'function') {
      return function () {};
    }
    let unlistenId = null;
    let disposed = false;
    const cbId = internals.transformCallback(function (event) {
      if (disposed) return;
      callback((event && event.payload) || {});
    });
    internals.invoke('plugin:event|listen', {
      event: eventName,
      target: { kind: 'Any' },
      handler: cbId,
    }).then(function (id) {
      if (disposed) {
        internals.invoke('plugin:event|unlisten', { event: eventName, eventId: id }).catch(function () {});
      } else {
        unlistenId = id;
      }
    }).catch(function () {});
    return function () {
      disposed = true;
      if (unlistenId !== null) {
        internals.invoke('plugin:event|unlisten', { event: eventName, eventId: unlistenId }).catch(function () {});
        unlistenId = null;
      }
    };
  }

  // Track recent native Tauri file drops so DOM File objects can resolve OS paths without Electron webUtils.
  const __recentNativeDrops = [];
  if (__WINDOW_KIND__ === 'main') {
    listenEvent('mineradio-native-drop', function (payload) {
      const now = Date.now();
      while (__recentNativeDrops.length && now - __recentNativeDrops[0].at > 12000) {
        __recentNativeDrops.shift();
      }
      const list = Array.isArray(payload && payload.files) ? payload.files : [];
      for (let i = 0; i < list.length; i++) {
        const entry = list[i];
        if (entry && entry.path) {
          __recentNativeDrops.push({
            name: String(entry.name || ''),
            size: Number(entry.size) || 0,
            path: String(entry.path),
            at: now,
          });
        }
      }
      if (__recentNativeDrops.length > 3000) {
        __recentNativeDrops.splice(0, __recentNativeDrops.length - 3000);
      }
    });
  }

  function syncRefreshFxAutosaveIfNeeded() {
    if (__fxCacheHydratedFromDisk) return;
    __fxCacheHydratedFromDisk = true;
    try {
      const navEntries = typeof performance !== 'undefined' && performance.getEntriesByType
        ? performance.getEntriesByType('navigation')
        : [];
      const navType = navEntries && navEntries[0] && navEntries[0].type;
      if (navType !== 'reload' && navType !== 'back_forward') return;
      const xhr = new XMLHttpRequest();
      xhr.open('GET', desktopBaseUrl + '/__desktop/fx-autosave?token=' + encodeURIComponent(__DESKTOP_TOKEN__), false);
      xhr.send(null);
      if (xhr.status >= 200 && xhr.status < 300 && xhr.responseText) {
        const parsed = JSON.parse(xhr.responseText);
        if (parsed && parsed.ok === true) {
          __fxAutosaveCache = parsed.payload && typeof parsed.payload === 'object' ? parsed.payload : null;
        }
      }
    } catch (_) {}
  }

  function readCurrentFxAutosaveSync() {
    syncRefreshFxAutosaveIfNeeded();
    let cloned = null;
    if (__fxAutosaveCache && typeof __fxAutosaveCache === 'object' && !Array.isArray(__fxAutosaveCache)) {
      try {
        cloned = typeof structuredClone === 'function'
          ? structuredClone(__fxAutosaveCache)
          : JSON.parse(JSON.stringify(__fxAutosaveCache));
      } catch (_) {
        cloned = __fxAutosaveCache;
      }
    }
    return { ok: true, payload: cloned };
  }

  function saveCurrentFxAutosaveSync(payload) {
    if (!payload || typeof payload !== 'object' || Array.isArray(payload)) {
      return { ok: false, error: 'INVALID_AUTOSAVE_PAYLOAD' };
    }
    try {
      const text = JSON.stringify(payload);
      if (text.length > 12 * 1024 * 1024) {
        return { ok: false, error: 'AUTOSAVE_PAYLOAD_TOO_LARGE' };
      }
      __fxAutosaveCache = JSON.parse(text);
      __fxCacheHydratedFromDisk = true;
      const url = desktopBaseUrl + '/__desktop/fx-autosave?token=' + encodeURIComponent(__DESKTOP_TOKEN__);
      let sent = false;
      if (typeof navigator !== 'undefined' && typeof navigator.sendBeacon === 'function') {
        try {
          sent = navigator.sendBeacon(url, new Blob([text], { type: 'application/json' }));
        } catch (_) {
          sent = false;
        }
      }
      if (!sent) {
        const xhr = new XMLHttpRequest();
        xhr.open('POST', url, false);
        xhr.setRequestHeader('Content-Type', 'application/json');
        xhr.send(text);
      }
      return { ok: true };
    } catch (e) {
      return { ok: false, error: String((e && e.message) || e || 'AUTOSAVE_WRITE_FAILED') };
    }
  }

  async function importLocalMusicFiles(files) {
    const fileList = Array.from(files || []);
    if (!fileList.length) {
      return { ok: false, count: 0, tracks: [], error: 'NO_AUTHORIZED_LOCAL_AUDIO' };
    }

    const now = Date.now();
    const entries = [];
    const unresolvedFiles = [];

    for (let i = 0; i < fileList.length; i++) {
      const file = fileList[i];
      if (!file) continue;
      let matchedPath = '';
      for (let j = __recentNativeDrops.length - 1; j >= 0; j--) {
        const cand = __recentNativeDrops[j];
        if (now - cand.at > 12000) continue;
        if (cand.name === file.name && (!file.size || cand.size === file.size)) {
          matchedPath = cand.path;
          break;
        }
      }
      if (!matchedPath && typeof file.path === 'string' && file.path) {
        matchedPath = file.path;
      }
      if (matchedPath) {
        entries.push({
          path: matchedPath,
          relativePath: String(file.webkitRelativePath || file.name || ''),
        });
      } else {
        unresolvedFiles.push(file);
      }
    }

    if (!entries.length && unresolvedFiles.length) {
      const matchQuery = unresolvedFiles.map(function (f) {
        return { name: String(f.name || ''), size: Number(f.size) || 0 };
      });
      try {
        const resolved = await invoke('mineradio_resolve_recent_drop_paths', { items: matchQuery });
        if (resolved && typeof resolved === 'object') {
          const stillUnresolved = [];
          for (let i = 0; i < unresolvedFiles.length; i++) {
            const p = resolved[String(i)];
            if (p) {
              entries.push({
                path: String(p),
                relativePath: String(unresolvedFiles[i].webkitRelativePath || unresolvedFiles[i].name || ''),
              });
            } else {
              stillUnresolved.push(unresolvedFiles[i]);
            }
          }
          unresolvedFiles.length = 0;
          Array.prototype.push.apply(unresolvedFiles, stillUnresolved);
        }
      } catch (_) {}
    }

    let combinedTracks = [];
    let totalCount = 0;
    let failures = [];
    let metadataWarnings = [];

    if (entries.length) {
      const authorization = await invoke('mineradio_local_library_authorize', { payload: { files: entries } });
      if (authorization && authorization.ok === true && authorization.token) {
        const res = await invoke('mineradio_local_library_import', { payload: { token: authorization.token } });
        if (res && res.ok) {
          combinedTracks = Array.isArray(res.tracks) ? res.tracks : [];
          totalCount = Number(res.count) || combinedTracks.length;
          failures = Array.isArray(res.failures) ? res.failures : [];
          metadataWarnings = Array.isArray(res.metadataWarnings) ? res.metadataWarnings : [];
        } else if (res) {
          return res;
        }
      } else if (!unresolvedFiles.length) {
        return authorization || { ok: false, count: 0, tracks: [], error: 'NO_AUTHORIZED_LOCAL_AUDIO' };
      }
    }

    if (unresolvedFiles.length) {
      const formData = new FormData();
      for (let i = 0; i < unresolvedFiles.length; i++) {
        const file = unresolvedFiles[i];
        formData.append('files', file, file.webkitRelativePath || file.name || ('track-' + i));
      }
      const response = await fetch(
        desktopBaseUrl + '/__desktop/local-library/import-upload?token=' + encodeURIComponent(__DESKTOP_TOKEN__),
        { method: 'POST', body: formData }
      );
      const uploaded = await response.json();
      if (uploaded && uploaded.ok) {
        return uploaded;
      }
      if (!entries.length) return uploaded;
    }

    if (!combinedTracks.length && totalCount === 0) {
      return { ok: false, count: 0, tracks: [], error: 'NO_AUTHORIZED_LOCAL_AUDIO' };
    }
    return {
      ok: true,
      version: 1,
      count: totalCount,
      tracks: combinedTracks,
      failures: failures,
      metadataWarnings: metadataWarnings,
    };
  }

  if (__WINDOW_KIND__ === 'main') {
    const desktopWindowApi = {
      isDesktop: true,
      minimize: function () { return invoke('desktop_window_minimize'); },
      restore: function () { return invoke('desktop_window_restore'); },
      toggleMaximize: function () { return invoke('desktop_window_toggle_maximize'); },
      toggleFullscreen: function () { return invoke('desktop_window_toggle_fullscreen'); },
      exitFullscreenWindowed: function () { return invoke('desktop_window_exit_fullscreen_windowed'); },
      getState: function () { return invoke('desktop_window_get_state'); },
      getGpuDiagnostics: function () { return invoke('mineradio_get_gpu_diagnostics'); },
      getMemorySnapshot: function () { return invoke('mineradio_memory_get_snapshot'); },
      configureMemoryReduct: function (payload) { return invoke('mineradio_memory_configure_auto', { payload: payload || {} }); },
      trimAppMemory: function (payload) { return invoke('mineradio_memory_trim_app', { payload: payload || {} }); },
      purgeSystemMemory: function (payload) { return invoke('mineradio_memory_purge_system', { payload: payload || {} }); },
      getCacheSettings: function () { return invoke('mineradio_cache_get_settings'); },
      chooseCacheDirectory: function () { return invoke('mineradio_cache_choose_directory'); },
      setCacheSettings: function (payload) { return invoke('mineradio_cache_set_settings', { payload: payload || {} }); },
      listWallpaperEngineProjects: function (payload) { return invoke('mineradio_wallpaper_engine_list', { payload: payload || {} }); },
      getWallpaperEngineProjectDetails: function (id) { return invoke('mineradio_wallpaper_engine_project_details', { id: String(id || '') }); },
      openWallpaperEngineProjectDetails: function (id, target) {
        return invoke('mineradio_wallpaper_engine_open_project_details', {
          payload: { id: String(id || ''), target: target === 'workshop' ? 'workshop' : 'we' },
        });
      },
      chooseWallpaperEngineDirectory: function () { return invoke('mineradio_wallpaper_engine_choose_directory'); },
      chooseWallpaperEngineProjectFile: function () { return invoke('mineradio_wallpaper_engine_choose_project_file'); },
      removeWallpaperEngineDirectory: function (rootId) { return invoke('mineradio_wallpaper_engine_remove_directory', { rootId: String(rootId || '') }); },
      getWallpaperEngineRuntimeStatus: function (payload) { return invoke('mineradio_wallpaper_engine_runtime_status', { payload: payload || {} }); },
      startWallpaperEngineScene: function (payload) { return invoke('mineradio_wallpaper_engine_start_scene', { payload: payload || {} }); },
      reportWallpaperEngineCaptureResult: function (payload) { return invoke('mineradio_wallpaper_engine_capture_result', { payload: payload || {} }); },
      prepareWallpaperEngineGlassCapture: function (payload) { return invoke('mineradio_wallpaper_engine_prepare_glass_capture', { payload: payload || {} }); },
      activateWallpaperEngineDwmSurface: function (payload) { return invoke('mineradio_wallpaper_engine_activate_dwm_surface', { payload: payload || {} }); },
      updateWallpaperEngineGlassSurface: function (payload) { sendFireAndForget('mineradio_wallpaper_engine_glass_surface', { payload: payload || {} }); },
      updateWallpaperEngineVisualSettings: function (payload) { sendFireAndForget('mineradio_wallpaper_engine_visual_settings', { payload: payload || {} }); },
      reportWallpaperEnginePointerActivity: function (payload) { sendFireAndForget('mineradio_wallpaper_engine_pointer_activity', { payload: payload || {} }); },
      stopWallpaperEngineScene: function (payload) { return invoke('mineradio_wallpaper_engine_stop_scene', { payload: payload || {} }); },
      onWallpaperEngineHostBoundsChanged: function (callback) { return listenEvent('mineradio-wallpaper-engine-host-bounds-changed', callback); },
      listLocalMusicLibrary: function () { return invoke('mineradio_local_library_list'); },
      readLocalMusicLyric: function (localFileId) { return invoke('mineradio_local_library_lyric', { localFileId: String(localFileId || '') }); },
      listBuiltInPlaylists: function () { return invoke('mineradio_built_in_playlists_list'); },
      readBuiltInPlaylist: function (id, options) { return invoke('mineradio_built_in_playlist_page', { id: String(id || ''), options: options || {} }); },
      createBuiltInPlaylist: function (name) { return invoke('mineradio_built_in_playlist_create', { name: String(name || '') }); },
      renameBuiltInPlaylist: function (id, name) { return invoke('mineradio_built_in_playlist_rename', { id: String(id || ''), name: String(name || '') }); },
      deleteBuiltInPlaylist: function (id) { return invoke('mineradio_built_in_playlist_delete', { id: String(id || '') }); },
      addBuiltInPlaylistTrack: function (id, track) { return invoke('mineradio_built_in_playlist_add_track', { id: String(id || ''), track: track || {} }); },
      removeBuiltInPlaylistTrack: function (id, index) { return invoke('mineradio_built_in_playlist_remove_track', { id: String(id || ''), index: Number(index) }); },
      reorderBuiltInPlaylistTrack: function (id, fromIndex, toIndex) {
        return invoke('mineradio_built_in_playlist_reorder_track', {
          id: String(id || ''),
          fromIndex: Number(fromIndex),
          toIndex: Number(toIndex),
        });
      },
      importLocalMusicFiles: importLocalMusicFiles,
      readLyricCache: function (key) { return invoke('mineradio_cache_read_lyric', { key: String(key || '') }); },
      writeLyricCache: function (key, payload) { return invoke('mineradio_cache_write_lyric', { key: String(key || ''), payload: payload || {} }); },
      close: function (behavior) { return invoke('desktop_window_close', { behavior: behavior == null ? null : String(behavior) }); },
      getCloseBehavior: function () { return invoke('desktop_window_get_close_behavior'); },
      setCloseBehavior: function (behavior) { return invoke('desktop_window_set_close_behavior', { behavior: behavior == null ? null : String(behavior) }); },
      openSpotifyMusicLogin: function () { return invoke('spotify_music_open_login'); },
      verifySpotifyMusicSetup: function () { return invoke('spotify_music_verify_setup'); },
      clearSpotifyMusicLogin: function () { return invoke('spotify_music_clear_login'); },
      openUpdatePage: function (url) { return invoke('mineradio_open_update_page', { url: String(url || '') }); },
      restartApp: function () { return invoke('mineradio_restart_app'); },
      configureGlobalHotkeys: function (bindings) { return invoke('mineradio_hotkeys_configure_global', { bindings: bindings || [] }); },
      copyText: function (text) {
        const value = String(text || '');
        sendFireAndForget('desktop_copy_clipboard_text', { text: value });
        try {
          if (navigator && navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
            navigator.clipboard.writeText(value).catch(function () {});
          }
        } catch (_) {}
        return { ok: true };
      },
      readText: function () { return invoke('desktop_read_clipboard_text'); },
      exportJsonFile: function (payload) { return invoke('mineradio_export_json_file', { payload: payload || {} }); },
      exportLoginCookie: function (provider) { return invoke('mineradio_export_login_cookie', { provider: String(provider || '') }); },
      importJsonFile: function () { return invoke('mineradio_import_json_file'); },
      readCurrentFxAutosaveSync: readCurrentFxAutosaveSync,
      saveCurrentFxAutosaveSync: saveCurrentFxAutosaveSync,
      saveCurrentFxAutosave: function (payload) {
        if (payload && typeof payload === 'object' && !Array.isArray(payload)) {
          try {
            __fxAutosaveCache = JSON.parse(JSON.stringify(payload));
            __fxCacheHydratedFromDisk = true;
          } catch (_) {}
        }
        return invoke('mineradio_current_fx_autosave_save', { payload: payload || {} });
      },
      onGlobalHotkey: function (callback) { return listenEvent('mineradio-global-hotkey', callback); },
      setDesktopLyricsEnabled: function (enabled, payload) {
        return invoke('mineradio_desktop_lyrics_set_enabled', { enabled: !!enabled, payload: payload || {} });
      },
      updateDesktopLyrics: function (payload) { return invoke('mineradio_desktop_lyrics_update', { payload: payload || {} }); },
      onDesktopLyricsLockState: function (callback) { return listenEvent('mineradio-desktop-lyrics-lock-state', callback); },
      onDesktopLyricsEnabledState: function (callback) { return listenEvent('mineradio-desktop-lyrics-enabled-state', callback); },
      setWallpaperMode: function (enabled, payload) {
        return invoke('mineradio_wallpaper_set_enabled', { enabled: !!enabled, payload: payload || {} });
      },
      updateWallpaperMode: function (payload) { return invoke('mineradio_wallpaper_update', { payload: payload || {} }); },
      getWallpaperModeStatus: function () { return invoke('mineradio_wallpaper_get_status'); },
      requestGestureCameraPermission: function () { return invoke('mineradio_gesture_camera_request_permission'); },
      updateDesktopIconShields: function (payload) { sendFireAndForget('mineradio_full_desktop_icon_shields', { payload: payload || {} }); },
      setDesktopSoftwareLocked: function (locked) { return invoke('mineradio_full_desktop_set_software_lock', { locked: locked === true }); },
      setDesktopIconsVisible: function (visible) { return invoke('mineradio_full_desktop_set_icons_visible', { visible: visible !== false }); },
      requestDesktopKeyboardFocus: function (reason) {
        return invoke('mineradio_full_desktop_request_keyboard_focus', {
          reason: String(reason || 'renderer-pointerdown').slice(0, 80),
        });
      },
      updateDesktopPointerRoute: function (payload) {
        sendFireAndForget('mineradio_full_desktop_pointer_route', {
          payload: {
            overSoftwareUi: !!(payload && payload.overSoftwareUi === true),
            overDesktopControls: !!(payload && payload.overDesktopControls === true),
          },
        });
      },
      onWallpaperModeState: function (callback) { return listenEvent('mineradio-wallpaper-runtime-state', callback); },
      onStateChange: function (callback) { return listenEvent('desktop-window-state', callback); },
    };

    try {
      Object.defineProperty(window, 'desktopWindow', {
        value: Object.freeze(desktopWindowApi),
        writable: false,
        configurable: false,
      });
    } catch (_) {
      window.desktopWindow = desktopWindowApi;
    }

    window.addEventListener('DOMContentLoaded', function () {
      if (document.documentElement) document.documentElement.classList.add('desktop-shell-root');
      if (document.body) document.body.classList.add('desktop-shell');
    });
  } else if (__WINDOW_KIND__ === 'desktop-lyrics') {
    const desktopOverlayApi = {
      onLyricsState: function (callback) { return listenEvent('mineradio-desktop-lyrics-state', callback); },
      onWallpaperState: function (callback) { return listenEvent('mineradio-wallpaper-state', callback); },
      setLyricsDrag: function (dragging) { return invoke('mineradio_desktop_lyrics_set_dragging', { dragging: !!dragging }); },
      setLyricsPointerCapture: function (active) { return invoke('mineradio_desktop_lyrics_set_pointer_capture', { active: !!active }); },
      setLyricsHotBounds: function (bounds) { return invoke('mineradio_desktop_lyrics_set_hot_bounds', { bounds: bounds || {} }); },
      setLyricsLockState: function (locked) { return invoke('mineradio_desktop_lyrics_set_lock_state', { locked: !!locked }); },
      moveLyricsBy: function (dx, dy) {
        return invoke('mineradio_desktop_lyrics_move_by', { dx: Number(dx) || 0, dy: Number(dy) || 0 });
      },
      closeLyrics: function () {
        return invoke('mineradio_desktop_lyrics_set_enabled', { enabled: false, payload: {} });
      },
    };

    try {
      Object.defineProperty(window, 'desktopOverlay', {
        value: Object.freeze(desktopOverlayApi),
        writable: false,
        configurable: false,
      });
    } catch (_) {
      window.desktopOverlay = desktopOverlayApi;
    }
  }
})();
