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
      MINERADIO_ELECTRON_PERF_CHILD: '1',
      // Disables Electron dev-only security-warnings.ts check on empty SVG <feImage> timing entries.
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

app.commandLine.appendSwitch('js-flags', '--max-old-space-size=256');
app.commandLine.appendSwitch('disk-cache-size', String(50 * 1024 * 1024));
app.commandLine.appendSwitch('media-cache-size', String(50 * 1024 * 1024));

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function runBenchmark() {
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'mineradio-perf-bench-'));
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

  let bundleRequests = 0;
  let individualModuleRequests = 0;
  server.on('request', (req) => {
    const u = String(req.url || '');
    if (u.startsWith('/api/bundle/index-modules.js')) bundleRequests += 1;
    else if (u.startsWith('/js/modules/')) individualModuleRequests += 1;
  });

  const win = new BrowserWindow({
    width: 1280,
    height: 760,
    show: true,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
    },
  });

  async function sampleMetrics(label, rafCount) {
    await sleep(1500);
    const metrics = app.getAppMetrics();
    let totalWsMB = 0;
    let totalPrivMB = 0;
    let gpuWsMB = 0;
    let gpuPrivMB = 0;
    let totalCpu = 0;
    for (const m of metrics) {
      const ws = Math.round((m.memory.workingSetSize || 0) / 1024);
      const priv = Math.round((m.memory.privateBytes || 0) / 1024);
      totalWsMB += ws;
      totalPrivMB += priv;
      totalCpu += (m.cpu && m.cpu.percentCPUUsage) || 0;
      if (m.type === 'GPU') {
        gpuWsMB = ws;
        gpuPrivMB = priv;
      }
    }
    const dom = await win.webContents.executeJavaScript(`(async () => {
      const frames = [];
      let last = performance.now();
      await new Promise((res) => {
        let n = 0;
        function tick(now) {
          frames.push(now - last);
          last = now;
          n += 1;
          if (n >= ${Number(rafCount) || 75}) res();
          else requestAnimationFrame(tick);
        }
        requestAnimationFrame(tick);
      });
      frames.sort((a, b) => a - b);
      const avgMs = frames.reduce((s, v) => s + v, 0) / Math.max(1, frames.length);
      const p95Ms = frames[Math.floor(frames.length * 0.95)] || avgMs;
      let visibleBackdropCount = 0;
      let hiddenBackdropCount = 0;
      function hasDisplayNoneAncestor(node) {
        for (let p = node; p; p = p.parentElement) {
          if (getComputedStyle(p).display === 'none') return true;
        }
        return false;
      }
      for (const el of document.querySelectorAll('*')) {
        const st = getComputedStyle(el);
        if (st.backdropFilter && st.backdropFilter !== 'none') {
          if (hasDisplayNoneAncestor(el)) continue;
          const rect = el.getBoundingClientRect();
          const vis = rect.width > 0 && rect.height > 0 && st.visibility !== 'hidden' && parseFloat(st.opacity) > 0;
          if (vis) visibleBackdropCount += 1;
          else hiddenBackdropCount += 1;
        }
      }
      const splash = document.getElementById('splash-canvas');
      const idle = document.getElementById('idle-guide-canvas');
      const glInfo = (typeof renderer !== 'undefined' && renderer && renderer.info) ? {
        dpr: renderer.getPixelRatio ? +renderer.getPixelRatio().toFixed(2) : null,
        w: renderer.domElement ? renderer.domElement.width : 0,
        h: renderer.domElement ? renderer.domElement.height : 0,
        calls: renderer.info.render.calls,
        points: renderer.info.render.points,
        textures: renderer.info.memory.textures
      } : null;
      const hw = typeof runtimeHardwareProfile !== 'undefined' ? runtimeHardwareProfile : {};
      return {
        fps: +(1000 / Math.max(0.1, avgMs)).toFixed(1),
        avgMs: +avgMs.toFixed(2),
        p95Ms: +p95Ms.toFixed(2),
        visibleBackdropCount,
        hiddenBackdropCount,
        splashSize: splash ? (splash.width + 'x' + splash.height) : 'none',
        idleSize: idle ? (idle.width + 'x' + idle.height) : 'none',
        glInfo,
        gpuTier: hw.gpuTier || 'unknown',
        gpuRenderer: hw.gpuRenderer || '',
        perfGpuLite: document.documentElement.classList.contains('perf-gpu-lite'),
        ultraLite: document.body.classList.contains('ultra-lite-2d'),
        hasPreblurredBg: !!document.querySelector('#album-bg.preblurred, #album-bg-next.preblurred'),
        audioTime: typeof audio !== 'undefined' && audio ? +(audio.currentTime || 0).toFixed(2) : 0,
        audioPaused: typeof audio !== 'undefined' && audio ? !!audio.paused : true
      };
    })()`, true);
    const row = {
      label,
      fps: dom.fps,
      avgMs: dom.avgMs,
      p95Ms: dom.p95Ms,
      totalWsMB,
      totalPrivMB,
      gpuWsMB,
      gpuPrivMB,
      cpuPct: +totalCpu.toFixed(1),
      dom,
    };
    console.log(
      `[BENCH:${label}] FPS=${row.fps} (avg=${row.avgMs}ms p95=${row.p95Ms}ms) | ` +
      `RAM TotalWS=${row.totalWsMB}MB TotalPriv=${row.totalPrivMB}MB GPU_WS=${row.gpuWsMB}MB CPU=${row.cpuPct}% | ` +
      `Blur vis=${dom.visibleBackdropCount} hidden=${dom.hiddenBackdropCount} | ` +
      `Splash=${dom.splashSize} Idle=${dom.idleSize} | Points=${dom.glInfo && dom.glInfo.points} DPR=${dom.glInfo && dom.glInfo.dpr} Calls=${dom.glInfo && dom.glInfo.calls} | ` +
      `GPU=${dom.gpuTier} perfGpuLite=${dom.perfGpuLite} ultraLite=${dom.ultraLite}`
    );
    return row;
  }

  try {
    const t0 = Date.now();
    await win.loadURL(baseUrl);
    await sleep(1600);
    await win.webContents.executeJavaScript('(() => { const sp = document.getElementById("splash"); if (sp) sp.click(); })()', true);
    const deadline = Date.now() + 20000;
    while (Date.now() < deadline) {
      const ready = await win.webContents.executeJavaScript('!!(typeof homeDiscoverState !== "undefined" && homeDiscoverState && homeDiscoverState.loaded)', true);
      if (ready) break;
      await sleep(300);
    }
    const loadMs = Date.now() - t0;
    console.log(`[STARTUP] Ready in ${loadMs}ms | bundleRequests=${bundleRequests} | individualModuleRequests=${individualModuleRequests}`);

    assert.strictEqual(bundleRequests, 1, `Expected 1 bundle request, got ${bundleRequests}`);
    assert.strictEqual(individualModuleRequests, 0, `Expected 0 individual module requests, got ${individualModuleRequests}`);

    const home = await sampleMetrics('HOME_IDLE', 75);
    assert.strictEqual(home.dom.hiddenBackdropCount, 0, `Expected 0 hidden backdrop-filter nodes, got ${home.dom.hiddenBackdropCount}`);
    assert.strictEqual(home.dom.splashSize, '1x1', `Expected splash canvas shrunk to 1x1, got ${home.dom.splashSize}`);
    assert.strictEqual(home.dom.idleSize, '1x1', `Expected idle-guide canvas shrunk to 1x1, got ${home.dom.idleSize}`);
    assert(home.fps >= 60, `Expected HOME_IDLE FPS >= 60, got ${home.fps}`);

    // Play a live track with lyrics + 3D particles (close search peek so real playback stage is measured)
    await win.webContents.executeJavaScript('(async () => { setSearchMode("nct"); document.getElementById("search-input").value = "Son Tung MTP"; await doSearch("Son Tung MTP"); playSearchResult(0); if (typeof setPeek === "function") setPeek(document.getElementById("search-area"), false, "search"); })()', true);
    const playDeadline = Date.now() + 25000;
    while (Date.now() < playDeadline) {
      const ok = await win.webContents.executeJavaScript('!!(typeof audio !== "undefined" && audio && !audio.paused && audio.currentTime > 0.5)', true);
      if (ok) break;
      await sleep(300);
    }
    await sleep(2500);
    const playing = await sampleMetrics('PLAYING_ACTIVE', 75);
    assert.strictEqual(playing.dom.hiddenBackdropCount, 0, `Expected 0 hidden backdrop-filter nodes while playing, got ${playing.dom.hiddenBackdropCount}`);
    assert.strictEqual(playing.dom.hasPreblurredBg, true, 'Expected #album-bg.preblurred during playback');
    assert(playing.dom.glInfo && playing.dom.glInfo.points <= 9500, `Expected eco/iGPU points <= 9500 (down from 33489), got ${playing.dom.glInfo && playing.dom.glInfo.points}`);
    assert(playing.fps >= 45, `Expected PLAYING_ACTIVE FPS >= 45, got ${playing.fps}`);

    // Toggle Ultra-Lite 2D Mode and measure
    const tBeforeLite = playing.dom.audioTime;
    await win.webContents.executeJavaScript('(() => { setUltraLite2dMode("on", true); })()', true);
    const ultraLite = await sampleMetrics('ULTRA_LITE_2D', 75);
    assert.strictEqual(ultraLite.dom.ultraLite, true, 'Expected body.ultra-lite-2d active');
    assert.strictEqual(ultraLite.dom.visibleBackdropCount, 0, 'Expected 0 visible backdrop-filter nodes in Ultra-Lite 2D');
    assert.strictEqual(ultraLite.dom.hiddenBackdropCount, 0, 'Expected 0 hidden backdrop-filter nodes in Ultra-Lite 2D');
    assert(ultraLite.dom.glInfo && ultraLite.dom.glInfo.textures <= 8, `Expected 3D lyric textures released (<=8) in Ultra-Lite 2D, got ${ultraLite.dom.glInfo && ultraLite.dom.glInfo.textures}`);
    assert(ultraLite.dom.audioTime > tBeforeLite, `Expected audio playback to keep advancing in Ultra-Lite 2D (${tBeforeLite} -> ${ultraLite.dom.audioTime})`);
    assert(ultraLite.fps >= 80, `Expected ULTRA_LITE_2D FPS >= 80, got ${ultraLite.fps}`);

    console.log('\n=== BASELINE vs OPTIMIZED SUMMARY (Intel i5-1334U / Intel UHD Graphics) ===');
    console.log(`Baseline  HOME_IDLE     :  34.9 FPS | TotalWS=1104 MB | Priv= 817 MB | GPU_WS=522 MB | hiddenBlur=208`);
    console.log(`Optimized HOME_IDLE     : ${String(home.fps).padStart(5)} FPS | TotalWS=${String(home.totalWsMB).padStart(4)} MB | Priv=${String(home.totalPrivMB).padStart(4)} MB | GPU_WS=${String(home.gpuWsMB).padStart(3)} MB | hiddenBlur=${home.dom.hiddenBackdropCount}`);
    console.log(`Baseline  PLAYING_ACTIVE:  18.9 FPS | TotalWS=1366 MB | Priv=1058 MB | GPU_WS=754 MB | points=33489`);
    console.log(`Optimized PLAYING_ACTIVE: ${String(playing.fps).padStart(5)} FPS | TotalWS=${String(playing.totalWsMB).padStart(4)} MB | Priv=${String(playing.totalPrivMB).padStart(4)} MB | GPU_WS=${String(playing.gpuWsMB).padStart(3)} MB | points=${playing.dom.glInfo.points}`);
    console.log(`Optimized ULTRA_LITE_2D : ${String(ultraLite.fps).padStart(5)} FPS | TotalWS=${String(ultraLite.totalWsMB).padStart(4)} MB | Priv=${String(ultraLite.totalPrivMB).padStart(4)} MB | GPU_WS=${String(ultraLite.gpuWsMB).padStart(3)} MB | blurs=0`);
    console.log('[PASS] Electron performance benchmark met all targets!');
  } finally {
    try {
      if (win && !win.isDestroyed() && !win.webContents.isDestroyed()) {
        await win.webContents.executeJavaScript(`(async () => {
          try { if (typeof setUltraLite2dMode === 'function') setUltraLite2dMode('auto', true); } catch (_) {}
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
  .then(runBenchmark)
  .then(() => {
    setTimeout(() => app.exit(0), 120);
  })
  .catch((err) => {
    console.error('[FAIL]', err && err.stack ? err.stack : err);
    setTimeout(() => app.exit(1), 120);
  });
