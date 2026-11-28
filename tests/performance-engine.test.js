'use strict';

const assert = require('assert');
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');
const vm = require('vm');

const ROOT_DIR = path.resolve(__dirname, '..');

function loadPowerAndPersistenceVm(overrides) {
  const store = Object.create(null);
  const domClasses = { html: new Set(), body: new Set() };
  const dummyEl = () => ({
    style: {},
    classList: { toggle() {}, add() {}, remove() {}, contains() { return false; } },
    setAttribute() {},
    removeAttribute() {},
    textContent: '',
  });
  const ctx = {
    console,
    Math,
    Number,
    String,
    Boolean,
    Array,
    Object,
    Date,
    JSON,
    RegExp,
    isFinite,
    performance: { now: () => 1000 },
    setTimeout,
    clearTimeout,
    localStorage: {
      getItem(k) { return Object.prototype.hasOwnProperty.call(store, k) ? store[k] : null; },
      setItem(k, v) { store[k] = String(v); },
      removeItem(k) { delete store[k]; },
    },
    innerWidth: (overrides && overrides.innerWidth) || 1280,
    innerHeight: (overrides && overrides.innerHeight) || 760,
    window: {
      innerWidth: (overrides && overrides.innerWidth) || 1280,
      innerHeight: (overrides && overrides.innerHeight) || 760,
      devicePixelRatio: (overrides && overrides.devicePixelRatio) || 1.25,
      navigator: {
        hardwareConcurrency: (overrides && overrides.cores) || 12,
        deviceMemory: (overrides && overrides.memory) || 8,
      },
      addEventListener() {},
      removeEventListener() {},
    },
    navigator: {
      hardwareConcurrency: (overrides && overrides.cores) || 12,
      deviceMemory: (overrides && overrides.memory) || 8,
    },
    document: {
      hidden: false,
      documentElement: {
        classList: {
          toggle(c, force) { if (force === undefined) { if (domClasses.html.has(c)) domClasses.html.delete(c); else domClasses.html.add(c); } else if (force) domClasses.html.add(c); else domClasses.html.delete(c); },
          contains(c) { return domClasses.html.has(c); },
        },
      },
      body: {
        classList: {
          toggle(c, force) { if (force === undefined) { if (domClasses.body.has(c)) domClasses.body.delete(c); else domClasses.body.add(c); } else if (force) domClasses.body.add(c); else domClasses.body.delete(c); },
          contains(c) { return domClasses.body.has(c); },
        },
      },
      getElementById(id) {
        const custom = overrides && overrides.elementsById && overrides.elementsById[id];
        return custom || dummyEl();
      },
      querySelectorAll() { return []; },
      addEventListener() {},
    },
    fxDefaults: {
      performanceQuality: (overrides && overrides.quality) || 'eco',
      performanceBackground: 'release',
      liveBackgroundKeep: false,
      lyricTextureClarity: 1,
    },
    fx: {
      performanceQuality: (overrides && overrides.quality) || 'eco',
      performanceBackground: 'release',
      liveBackgroundKeep: false,
      coverResolution: 1.55,
      lyricTextureClarity: 1,
    },
  };
  if (overrides && overrides.globals) Object.assign(ctx, overrides.globals);
  ctx.globalThis = ctx;
  ctx.self = ctx;
  ctx.window.localStorage = ctx.localStorage;
  ctx.devicePixelRatio = ctx.window.devicePixelRatio;
  vm.createContext(ctx);

  for (const rel of [
    'public/js/modules/02-visual/04-visual-settings-persistence.js',
    'public/js/modules/00-state/08-desktop-render-power.js',
  ]) {
    const filePath = path.join(ROOT_DIR, rel);
    const code = fs.readFileSync(filePath, 'utf8');
    // Inject only the helper portion cleanly for 04-visual-settings-persistence top helpers if global deps are missing
    if (rel.endsWith('04-visual-settings-persistence.js')) {
      const idx = code.indexOf('var currentFxAutosaveDiskTimer');
      vm.runInContext(idx > 0 ? code.slice(0, idx) : code, ctx, { filename: filePath });
    } else {
      vm.runInContext(code, ctx, { filename: filePath });
    }
  }
  ctx._domClasses = domClasses;
  return ctx;
}

async function runBundleEndpointTests() {
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'perf-engine-test-'));
  const savedEnv = {
    PORT: process.env.PORT,
    HOST: process.env.HOST,
    MINERADIO_BEAT_CACHE_DIR: process.env.MINERADIO_BEAT_CACHE_DIR,
    CUEFIELD_FEEDBACK_FILE: process.env.CUEFIELD_FEEDBACK_FILE,
    MINERADIO_LISTEN_SYNC_FILE: process.env.MINERADIO_LISTEN_SYNC_FILE,
  };
  process.env.PORT = '0';
  process.env.HOST = '127.0.0.1';
  process.env.MINERADIO_BEAT_CACHE_DIR = path.join(tempDir, 'b');
  process.env.CUEFIELD_FEEDBACK_FILE = path.join(tempDir, 'c.jsonl');
  process.env.MINERADIO_LISTEN_SYNC_FILE = path.join(tempDir, 'l.json');

  const server = require(path.join(ROOT_DIR, 'server.js'));
  if (!server.listening) {
    await new Promise((resolve) => server.once('listening', resolve));
  }
  const port = server.address().port;
  const baseUrl = `http://127.0.0.1:${port}`;

  try {
    // 1. Path traversal / allowlist checks on server._test.resolveSafeIndexModulePath
    const publicDir = path.join(ROOT_DIR, 'public');
    assert.throws(() => server._test.resolveSafeIndexModulePath('../server.js', publicDir));
    assert.throws(() => server._test.resolveSafeIndexModulePath('/etc/passwd', publicDir));
    assert.throws(() => server._test.resolveSafeIndexModulePath('C:\\Windows\\win.ini', publicDir));
    assert.throws(() => server._test.resolveSafeIndexModulePath('js/modules/bad\0.js', publicDir));
    assert.throws(() => server._test.resolveSafeIndexModulePath('css/index.css', publicDir));
    assert(server._test.resolveSafeIndexModulePath('js/modules/11-main-loop.js', publicDir));

    // 2. Live HTTP /api/bundle/index-modules.js 200 + ETag + 304 + 405
    const first = await new Promise((resolve, reject) => {
      http.get(`${baseUrl}/api/bundle/index-modules.js`, (res) => {
        const chunks = [];
        res.on('data', (c) => chunks.push(c));
        res.on('end', () => resolve({
          status: res.statusCode,
          headers: res.headers,
          body: Buffer.concat(chunks).toString('utf8'),
        }));
      }).on('error', reject);
    });
    assert.strictEqual(first.status, 200);
    assert(first.headers.etag, 'Expected ETag header on /api/bundle/index-modules.js');
    assert(String(first.headers['content-type'] || '').includes('application/javascript'));
    assert(first.body.length > 500000, `Expected full bundle > 500KB, got ${first.body.length}`);
    assert.doesNotThrow(() => new Function(first.body), 'Bundled index modules must parse cleanly');

    const notModified = await new Promise((resolve, reject) => {
      const req = http.get(`${baseUrl}/api/bundle/index-modules.js`, {
        headers: { 'If-None-Match': first.headers.etag },
      }, (res) => {
        const chunks = [];
        res.on('data', (c) => chunks.push(c));
        res.on('end', () => resolve({ status: res.statusCode, len: Buffer.concat(chunks).length }));
      });
      req.on('error', reject);
    });
    assert.strictEqual(notModified.status, 304);
    assert.strictEqual(notModified.len, 0);

    const methodCheck = await new Promise((resolve, reject) => {
      const req = http.request(`${baseUrl}/api/bundle/index-modules.js`, { method: 'POST' }, (res) => {
        res.resume();
        res.on('end', () => resolve(res.statusCode));
      });
      req.on('error', reject);
      req.end();
    });
    assert.strictEqual(methodCheck, 405);
    console.log('[OK] /api/bundle/index-modules.js path guard, syntax, ETag 200/304 & 405 verified');
  } finally {
    await new Promise((resolve) => server.close(() => resolve()));
    for (const [k, v] of Object.entries(savedEnv)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
    try { fs.rmSync(tempDir, { recursive: true, force: true }); } catch (_) {}
  }
}

async function run() {
  // 1. GPU classifier tests
  const vmEco = loadPowerAndPersistenceVm({ quality: 'eco', cores: 12, memory: 8 });
  assert.strictEqual(vmEco.classifyGpuRenderer('ANGLE (Intel, Intel(R) UHD Graphics (0x0000A721) Direct3D11)').tier, 'igpu');
  assert.strictEqual(vmEco.classifyGpuRenderer('Intel(R) Iris(R) Xe Graphics').tier, 'igpu');
  assert.strictEqual(vmEco.classifyGpuRenderer('AMD Radeon(TM) Graphics').tier, 'igpu');
  assert.strictEqual(vmEco.classifyGpuRenderer('Google SwiftShader').tier, 'software');
  assert.strictEqual(vmEco.classifyGpuRenderer('Microsoft Basic Render Driver').tier, 'software');
  assert.strictEqual(vmEco.classifyGpuRenderer('NVIDIA GeForce RTX 4060 Laptop GPU').tier, 'discrete');
  assert.strictEqual(vmEco.classifyGpuRenderer('AMD Radeon RX 7800 XT').tier, 'discrete');
  console.log('[OK] GPU renderer classifier (software/igpu/discrete) verified');

  // 2. Particle & Ultra-Lite 2D budgets across GPU classes
  vmEco.syncRuntimeGpuProfile({
    getContext() {
      return {
        getExtension() { return { UNMASKED_RENDERER_WEBGL: 1 }; },
        getParameter() { return 'ANGLE (Intel, Intel(R) UHD Graphics (0x0000A721))'; },
      };
    },
  });
  assert.strictEqual(vmEco.runtimeHardwareProfile.integratedGpu, true);
  assert.strictEqual(vmEco.shouldUseGpuLiteGlass(), false, 'Real Intel UHD iGPU keeps 100% original frosted glass');
  assert(!vmEco._domClasses.html.has('perf-gpu-lite'), 'perf-gpu-lite must stay off on real Intel UHD iGPU');
  const igpuGrid = vmEco.effectiveCoverParticleGrid(1.55);
  assert.strictEqual(igpuGrid, 95, `Expected iGPU eco particle grid === 95 (9025 pts), got ${igpuGrid}`);
  assert(vmEco.coverParticlePointSizeCompensation(1.55) > 1, 'Expected point size compensation > 1 for lighter 95 grid');

  const vmBalanced = loadPowerAndPersistenceVm({ quality: 'balanced', cores: 16, memory: 8, innerWidth: 1280, innerHeight: 760 });
  vmBalanced.syncRuntimeGpuProfile({
    getContext() {
      return {
        getExtension() { return { UNMASKED_RENDERER_WEBGL: 1 }; },
        getParameter() { return 'NVIDIA GeForce RTX 4070'; },
      };
    },
  });
  const balancedGrid = vmBalanced.effectiveCoverParticleGrid(1.55);
  assert.strictEqual(balancedGrid, 135, `Expected balanced discrete particle grid === 135, got ${balancedGrid}`);

  const vmDiscrete = loadPowerAndPersistenceVm({ quality: 'high', cores: 16, memory: 8, innerWidth: 1280, innerHeight: 760 });
  vmDiscrete.syncRuntimeGpuProfile({
    getContext() {
      return {
        getExtension() { return { UNMASKED_RENDERER_WEBGL: 1 }; },
        getParameter() { return 'NVIDIA GeForce RTX 4070'; },
      };
    },
  });
  assert.strictEqual(vmDiscrete.runtimeHardwareProfile.tier || vmDiscrete.runtimeHardwareProfile.gpuTier, 'discrete');
  assert.strictEqual(vmDiscrete.shouldUseGpuLiteGlass(), false);
  const discreteGrid = vmDiscrete.effectiveCoverParticleGrid(1.55);
  assert(discreteGrid >= 181, `Expected discrete high-quality full grid >= 181, got ${discreteGrid}`);

  const vmSoftware = loadPowerAndPersistenceVm({ quality: 'balanced', cores: 4, memory: 4 });
  vmSoftware.syncRuntimeGpuProfile({
    getContext() {
      return {
        getExtension() { return { UNMASKED_RENDERER_WEBGL: 1 }; },
        getParameter() { return 'Google SwiftShader'; },
      };
    },
  });
  assert.strictEqual(vmSoftware.shouldUseGpuLiteGlass(), true, 'Software GPU enables GPU-Lite glass fallback');
  assert.strictEqual(vmSoftware.isUltraLite2dMode(), true, 'Software GPU in auto mode must activate Ultra-Lite 2D automatically');
  assert(vmSoftware._domClasses.html.has('perf-ultra-lite') && vmSoftware._domClasses.body.has('ultra-lite-2d'));
  console.log('[OK] Adaptive iGPU/discrete particle caps, size compensation & Software-GPU Ultra-Lite 2D verified');

  // 3. CSS, HTML, Pre-blurred Album Backdrop & Lyric VRAM invariants
  const css = fs.readFileSync(path.join(ROOT_DIR, 'public', 'css', 'index.css'), 'utf8');
  assert(css.includes('#fx-panel:not(.show):not(.peek):not(.closing)'), 'Closed fx-panel compositor rule missing');
  assert(css.includes('body:not(.empty-home-active) #empty-home'), 'Hidden #empty-home compositor blur strip rule missing');
  assert(css.includes('#fx-panel *,'), 'Nested #fx-panel blur strip missing');
  assert(css.includes('#album-bg.preblurred'), '#album-bg.preblurred CSS rule missing');
  assert(css.includes('body.ultra-lite-2d #ultra-lite-stage'), 'ultra-lite-2d stage styling missing');

  const coverCropCode = fs.readFileSync(path.join(ROOT_DIR, 'public', 'js', 'modules', '03-beat', '05-cover-loading-crop.js'), 'utf8');
  assert(coverCropCode.includes('function buildPreblurredAlbumBackgroundDataUrl('), 'Pre-blurred album backdrop helper missing');

  const lyricTexCode = fs.readFileSync(path.join(ROOT_DIR, 'public', 'js', 'modules', '02-visual', '10-lyrics-mask-textures.js'), 'utf8');
  assert(lyricTexCode.includes('function getSharedLyricMeasureContext('), 'Shared lyric measure context helper missing');
  assert((lyricTexCode.match(/willReadFrequently:\s*true/g) || []).length >= 3, 'Expected willReadFrequently:true on shared measure ctx + readability/glow blur canvases');
  assert(lyricTexCode.includes('noMipmaps: true'), 'Expected noMipmaps:true on blurred lyric glow/readability textures');

  const html = fs.readFileSync(path.join(ROOT_DIR, 'public', 'index.html'), 'utf8');
  assert(html.includes('id="ultra-lite-stage"'), 'HTML missing #ultra-lite-stage');
  assert(html.includes('id="ultra-lite-mode-btn"'), 'HTML missing #ultra-lite-mode-btn');
  assert(!/<div id="ultra-lite-stage"[^>]*\bstyle=/i.test(html), '#ultra-lite-stage must not have inline style overriding CSS');

  // 3b. QA regression assertions (Ultra-Lite stage display, paused lyrics rebuild, beat duration guard, main-loop renderer guards)
  const stageEl = { style: { display: 'flex' }, classList: { toggle() {}, add() {}, remove() {} }, setAttribute() {}, removeAttribute() {}, textContent: '' };
  let pausedLyricTicks = 0;
  const qaVm = loadPowerAndPersistenceVm({
    elementsById: { 'ultra-lite-stage': stageEl },
    globals: { tickLyricsParticles: () => { pausedLyricTicks += 1; } },
  });
  qaVm.setUltraLite2dMode('on', true);
  assert.strictEqual(stageEl.style.display, '', 'setUltraLite2dMode(on) should clear inline display so CSS controls visibility');
  qaVm.setUltraLite2dMode('off', true);
  assert.strictEqual(stageEl.style.display, 'none', 'setUltraLite2dMode(off) should hide #ultra-lite-stage');
  assert(pausedLyricTicks >= 1, 'Exiting Ultra-Lite 2D should trigger tickLyricsParticles()');

  const beatCode = fs.readFileSync(path.join(ROOT_DIR, 'public', 'js', 'modules', '03-beat', '01-audio-beat-analysis.js'), 'utf8');
  const durationRefs = beatCode.match(/buffer\.duration/g) || [];
  assert.strictEqual(durationRefs.length, 1, '01-audio-beat-analysis.js must only read buffer.duration once in guarded bufferDuration');
  assert(beatCode.includes('var bufferDuration = Number(buffer.duration) || 0;'), 'Guarded bufferDuration declaration missing');

  const mainLoopCode = fs.readFileSync(path.join(ROOT_DIR, 'public', 'js', 'modules', '11-main-loop.js'), 'utf8');
  assert(mainLoopCode.includes('if (renderer && renderer.render)'), '11-main-loop.js missing renderer && renderer.render guard');
  assert(mainLoopCode.includes('(renderer && renderer.getPixelRatio)'), '11-main-loop.js missing renderer && renderer.getPixelRatio guard');

  const stageLyricsCode = fs.readFileSync(path.join(ROOT_DIR, 'public', 'js', 'modules', '02-visual', '14-stage-lyrics-rendering.js'), 'utf8');
  assert(stageLyricsCode.includes('if (pausedWithTrack && !stageLyrics.current)'), '14-stage-lyrics-rendering.js missing pausedWithTrack rebuild guard');
  console.log('[OK] CSS compositor optimizations & HTML Ultra-Lite 2D markup verified');

  // 4. Server single-bundle startup test
  await runBundleEndpointTests();
  console.log('[PASS] All performance-engine unit and bundle checks passed!');
}

run().catch((err) => {
  console.error('[FAIL]', err && err.stack ? err.stack : err);
  process.exit(1);
});
