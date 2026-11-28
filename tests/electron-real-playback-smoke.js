'use strict';

const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawnSync } = require('child_process');

const ROOT_DIR = path.resolve(__dirname, '..');

if (!process.versions.electron) {
  const electronExe = path.join(
    ROOT_DIR,
    'node_modules',
    'electron',
    'dist',
    process.platform === 'win32' ? 'electron.exe' : 'electron'
  );
  if (!fs.existsSync(electronExe)) {
    console.error('[FAIL] Electron binary not found at', electronExe);
    process.exit(1);
  }
  const result = spawnSync(electronExe, [__filename], {
    cwd: ROOT_DIR,
    stdio: 'inherit',
    timeout: 120000,
    env: Object.assign({}, process.env, {
      MINERADIO_ELECTRON_PLAYBACK_CHILD: '1',
      // Disables Electron's unpackaged dev-only security-warnings.ts check that throws TypeError
      // on empty resource names emitted by SVG <feImage> displacement maps in public/index.html.
      ELECTRON_DISABLE_SECURITY_WARNINGS: 'true',
    }),
  });
  if (result.error) {
    console.error('[FAIL] Electron spawn error:', result.error);
    process.exit(1);
  }
  process.exit(result.status == null ? 1 : result.status);
}

const { app, BrowserWindow } = require('electron');

app.commandLine.appendSwitch('autoplay-policy', 'no-user-gesture-required');

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function runElectronPlaybackSmoke() {
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'mineradio-electron-playback-'));
  process.env.PORT = '0';
  process.env.HOST = '127.0.0.1';
  process.env.MINERADIO_BEAT_CACHE_DIR = path.join(tempDir, 'beatmaps');
  process.env.CUEFIELD_FEEDBACK_FILE = path.join(tempDir, 'cuefield-feedback.jsonl');
  process.env.MINERADIO_LISTEN_SYNC_FILE = path.join(tempDir, 'listen-sync-journal.json');
  process.env.SPOTIFY_TOKEN_FILE = path.join(tempDir, '.spotify-token.json');
  process.env.SPOTIFY_CONFIG_FILE = path.join(tempDir, '.spotify-credentials.json');

  const server = require(path.join(ROOT_DIR, 'server.js'));
  if (!server.listening) {
    await new Promise((resolve) => server.once('listening', resolve));
  }
  const port = server.address().port;
  const baseUrl = `http://127.0.0.1:${port}/`;

  const proxyErrors = [];
  server.on('request', (req, res) => {
    const urlStr = String(req.url || '');
    if (!urlStr.startsWith('/api/audio') && !urlStr.startsWith('/api/cover')) return;
    res.on('finish', () => {
      if (res.statusCode >= 400) {
        proxyErrors.push({ status: res.statusCode, method: req.method, url: urlStr.slice(0, 140) });
      }
    });
  });

  const win = new BrowserWindow({
    width: 1280,
    height: 760,
    show: false,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
    },
  });

  const rendererErrors = [];
  win.webContents.on('pageerror', (err) => {
    rendererErrors.push(String(err && err.message || err));
  });
  win.webContents.on('did-fail-load', (_e, code, desc, url) => {
    rendererErrors.push(`did-fail-load ${code} ${desc} ${url}`);
  });
  win.webContents.on('render-process-gone', (_e, details) => {
    rendererErrors.push(`render-process-gone: ${details && details.reason || 'unknown'}`);
  });
  win.webContents.on('console-message', (event) => {
    if (event && event.level === 'error') {
      rendererErrors.push(`console[error] ${event.message || ''} (${event.sourceId || ''}:${event.lineNumber || 0})`);
    }
  });

  try {
    await win.loadURL(baseUrl);
    await sleep(1000);

    // Dismiss splash screen to activate normal Home UI
    await win.webContents.executeJavaScript(`(() => {
      const sp = document.getElementById('splash');
      if (sp) sp.click();
    })()`, true);

    // 1. Wait for Home Discover load & assert all 3 providers + podcasts
    const homeDeadline = Date.now() + 20000;
    let homeSummary = null;
    while (Date.now() < homeDeadline) {
      homeSummary = await win.webContents.executeJavaScript(`(() => {
        const st = typeof homeDiscoverState !== 'undefined' ? homeDiscoverState : null;
        if (!st || !st.loaded) return null;
        const providers = Array.from(new Set((st.songs || []).map(s => s && (s.provider || s.source))));
        return {
          songs: (st.songs || []).length,
          playlists: (st.playlists || []).length,
          podcasts: (st.podcasts || []).length,
          providers
        };
      })()`, true);
      if (homeSummary) break;
      await sleep(350);
    }
    assert(homeSummary, 'Home Discover did not finish loading within 20s');
    assert(homeSummary.songs >= 12, `Expected >=12 Home dailySongs, got ${homeSummary.songs}`);
    assert(homeSummary.providers.includes('ytmusic'), `Expected ytmusic in Home dailySongs, got ${homeSummary.providers.join(',')}`);
    assert(homeSummary.providers.includes('nct'), `Expected nct in Home dailySongs, got ${homeSummary.providers.join(',')}`);
    assert(homeSummary.providers.includes('soundcloud'), `Expected soundcloud in Home dailySongs, got ${homeSummary.providers.join(',')}`);
    assert(homeSummary.podcasts > 0, `Expected non-empty podcasts on Home, got ${homeSummary.podcasts}`);
    console.log(`[OK] Home Discover loaded: ${homeSummary.songs} songs (${homeSummary.providers.join(', ')}), ${homeSummary.playlists} playlists, ${homeSummary.podcasts} podcasts`);

    async function readAudioSnapshot() {
      return await win.webContents.executeJavaScript(`(() => {
        const a = typeof audio !== 'undefined' ? audio : null;
        const ctx = typeof audioCtx !== 'undefined' ? audioCtx : null;
        const gn = typeof gainNode !== 'undefined' ? gainNode : null;
        const sig = typeof readPlaybackAnalyserSignal === 'function' ? Number(readPlaybackAnalyserSignal() || 0) : 0;
        const song = typeof playQueue !== 'undefined' && currentIdx >= 0 && playQueue[currentIdx] ? playQueue[currentIdx] : null;
        return {
          hasAudio: !!a,
          src: a ? String(a.src || '') : '',
          paused: a ? !!a.paused : true,
          ended: a ? !!a.ended : false,
          muted: a ? !!a.muted : true,
          volume: a ? Number(a.volume || 0) : 0,
          readyState: a ? Number(a.readyState || 0) : 0,
          currentTime: a && isFinite(a.currentTime) ? Number(a.currentTime) : 0,
          error: a && a.error ? { code: a.error.code, message: a.error.message || '' } : null,
          ctxState: ctx ? String(ctx.state || '') : '',
          gainVal: gn && gn.gain ? Number(gn.gain.value || 0) : null,
          targetVolume: typeof targetVolume !== 'undefined' ? Number(targetVolume || 0) : 0,
          signal: sig,
          playingFlag: typeof playing !== 'undefined' ? !!playing : false,
          songName: song ? String(song.name || '') : '',
          songProvider: song ? String(song.resolvedPlaybackProvider || song.provider || song.source || '') : '',
        };
      })()`, true);
    }

    async function verifyActivePlayback(label, expectedProvider) {
      const startWaitDeadline = Date.now() + 18000;
      let startSnap = null;
      while (Date.now() < startWaitDeadline) {
        const snap = await readAudioSnapshot();
        if (snap.error) {
          throw new Error(`[${label}] HTMLAudioElement error: code=${snap.error.code} msg=${snap.error.message}`);
        }
        if (snap.hasAudio && snap.src && !snap.paused && snap.readyState >= 2 && snap.currentTime > 0.15) {
          startSnap = snap;
          break;
        }
        await sleep(250);
      }
      assert(startSnap, `[${label}] Audio failed to start advancing within 18s`);

      let peakSignal = startSnap.signal || 0;
      let latestSnap = startSnap;
      const sampleEndAt = Date.now() + 2600;
      while (Date.now() < sampleEndAt) {
        await sleep(250);
        latestSnap = await readAudioSnapshot();
        if (latestSnap.error) {
          throw new Error(`[${label}] HTMLAudioElement errored mid-playback: code=${latestSnap.error.code}`);
        }
        if (latestSnap.signal > peakSignal) peakSignal = latestSnap.signal;
      }

      const advancedSec = latestSnap.currentTime - startSnap.currentTime;
      assert.strictEqual(latestSnap.error, null, `[${label}] expected audio.error === null`);
      assert.strictEqual(latestSnap.paused, false, `[${label}] expected audio.paused === false`);
      assert(latestSnap.readyState >= 2, `[${label}] expected readyState >= 2, got ${latestSnap.readyState}`);
      assert(advancedSec >= 0.8, `[${label}] expected currentTime to advance >= 0.8s, got ${advancedSec.toFixed(3)}s`);
      assert(latestSnap.currentTime >= 1.0, `[${label}] expected currentTime >= 1.0s, got ${latestSnap.currentTime.toFixed(3)}s`);
      assert.strictEqual(latestSnap.ctxState, 'running', `[${label}] expected audioCtx.state === 'running', got ${latestSnap.ctxState}`);
      const effectiveGain = latestSnap.gainVal != null ? latestSnap.gainVal : latestSnap.volume;
      assert(effectiveGain > 0.1 && latestSnap.muted === false && latestSnap.volume > 0.1,
        `[${label}] expected audible unmuted output, gain=${effectiveGain} volume=${latestSnap.volume} muted=${latestSnap.muted}`);
      assert(peakSignal > 0.01, `[${label}] expected non-zero decoded Web Audio waveform signal (>0.01), got ${peakSignal.toFixed(5)}`);
      if (expectedProvider) {
        assert.strictEqual(latestSnap.songProvider, expectedProvider,
          `[${label}] expected resolved provider ${expectedProvider}, got ${latestSnap.songProvider}`);
      }
      console.log(
        `[OK] [${label}] playing "${latestSnap.songName}" (${latestSnap.songProvider}) ` +
        `t=${startSnap.currentTime.toFixed(2)}s->${latestSnap.currentTime.toFixed(2)}s ` +
        `ctx=${latestSnap.ctxState} gain=${effectiveGain.toFixed(2)} peakSignal=${peakSignal.toFixed(4)}`
      );
    }

    async function testSearchAndPlay(provider, query) {
      const searchRes = await win.webContents.executeJavaScript(`(async () => {
        setSearchMode(${JSON.stringify(provider)});
        const inp = document.getElementById('search-input');
        inp.value = ${JSON.stringify(query)};
        await doSearch(${JSON.stringify(query)});
        return { count: Array.isArray(playlist) ? playlist.length : 0 };
      })()`, true);
      assert(searchRes.count > 0, `[${provider}] search returned 0 results for "${query}"`);
      await win.webContents.executeJavaScript(`(() => { playSearchResult(0); })()`, true);
      await verifyActivePlayback(provider, provider);
    }

    await testSearchAndPlay('ytmusic', 'Son Tung MTP Lac Troi');
    await testSearchAndPlay('soundcloud', 'lofi hip hop');
    await testSearchAndPlay('nct', 'Son Tung MTP');

    // Test Home Dashboard click playback
    await win.webContents.executeJavaScript(`(() => { playHomeDaily(); })()`, true);
    await verifyActivePlayback('home-daily', null);

    assert.strictEqual(proxyErrors.length, 0, `Expected zero /api/audio or /api/cover errors, got: ${JSON.stringify(proxyErrors)}`);
    assert.strictEqual(rendererErrors.length, 0, `Expected zero renderer errors, got: ${JSON.stringify(rendererErrors)}`);
    console.log('[PASS] All real Electron audio playback tests verified with audible non-zero signal!');
  } finally {
    try {
      if (win && !win.isDestroyed() && !win.webContents.isDestroyed()) {
        await win.webContents.executeJavaScript(`(async () => {
          try { if (typeof audio !== 'undefined' && audio) { audio.pause(); audio.removeAttribute('src'); audio.load(); } } catch (_) {}
          try { if (typeof audioCtx !== 'undefined' && audioCtx && audioCtx.state !== 'closed' && audioCtx.close) await audioCtx.close(); } catch (_) {}
        })()`, true).catch(() => {});
        win.close();
      }
    } catch (_) {}
    await new Promise((resolve) => {
      try { server.close(() => resolve()); } catch (_) { resolve(); }
      setTimeout(resolve, 1000);
    });
    try { fs.rmSync(tempDir, { recursive: true, force: true }); } catch (_) {}
  }
}

app.on('window-all-closed', (e) => {
  e.preventDefault();
});

app.whenReady()
  .then(runElectronPlaybackSmoke)
  .then(() => {
    setTimeout(() => app.exit(0), 120);
  })
  .catch((err) => {
    console.error('[FAIL]', err && err.stack ? err.stack : err);
    setTimeout(() => app.exit(1), 120);
  });
