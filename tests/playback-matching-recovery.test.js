'use strict';

const assert = require('assert');
const fs = require('fs');
const path = require('path');
const vm = require('vm');

const ROOT_DIR = path.resolve(__dirname, '..');

function makeDummyEl() {
  return {
    value: '',
    innerHTML: '',
    children: [],
    scrollTop: 0,
    clientHeight: 0,
    scrollHeight: 0,
    addEventListener() {},
    removeEventListener() {},
    focus() {},
    blur() {},
    classList: {
      add() {},
      remove() {},
      toggle() {},
      contains() { return false; },
    },
  };
}

function loadPlaybackModules() {
  const ctx = {
    console,
    Date,
    Math,
    JSON,
    URL,
    Array,
    Object,
    String,
    Number,
    Boolean,
    RegExp,
    Error,
    Promise,
    Set,
    Map,
    setTimeout,
    clearTimeout,
    encodeURIComponent,
    decodeURIComponent,
    CUSTOM_COVER_STORE_KEY: 'mineradio.customCover.test',
    searchMode: 'song',
    requestAnimationFrame() { return 0; },
    cancelAnimationFrame() {},
    updateSearchPillGlassDisplacementMap() {},
    localStorage: {
      _map: Object.create(null),
      getItem(k) { return Object.prototype.hasOwnProperty.call(this._map, k) ? this._map[k] : null; },
      setItem(k, v) { this._map[k] = String(v); },
    },
    window: { location: { origin: 'http://127.0.0.1:41234' }, addEventListener() {}, removeEventListener() {} },
    document: {
      addEventListener() {},
      removeEventListener() {},
      getElementById(id) {
        if (id === 'search-input' || id === 'search-results' || id === 'loading-overlay') {
          return makeDummyEl();
        }
        return null;
      },
      querySelector() { return null; },
      querySelectorAll() { return []; },
    },
    navigator: {},
    fetch: async () => { throw new Error('unexpected fetch'); },
  };
  ctx.globalThis = ctx;
  ctx.self = ctx;
  vm.createContext(ctx);

  const files = [
    path.join(ROOT_DIR, 'public', 'js', 'modules', '05-playback', '01-cover-custom-map.js'),
    path.join(ROOT_DIR, 'public', 'js', 'modules', '05-playback', '07-search.js'),
    path.join(ROOT_DIR, 'public', 'js', 'modules', '05-playback', '11-provider-fallback.js'),
  ];
  for (const filePath of files) {
    const code = fs.readFileSync(filePath, 'utf8');
    vm.runInContext(code, ctx, { filename: filePath });
  }
  return ctx;
}

function run() {
  const ui = loadPlaybackModules();
  const providersRegistry = require(path.join(ROOT_DIR, 'providers-registry.js'));

  // 1. Cover proxy URL validation (fail-closed + block loopback/self-origin)
  assert.strictEqual(ui.isProxyableCoverUrl(''), false);
  assert.strictEqual(ui.isProxyableCoverUrl('http://127.0.0.1:41234/'), false);
  assert.strictEqual(ui.isProxyableCoverUrl('http://127.0.0.1:9999/cover.jpg'), false);
  assert.strictEqual(ui.isProxyableCoverUrl('http://localhost:3000/cover.jpg'), false);
  assert.strictEqual(ui.isProxyableCoverUrl('http://[::1]:3000/cover.jpg'), false);
  assert.strictEqual(ui.isProxyableCoverUrl('http://not valid url with spaces'), false);
  assert.strictEqual(ui.isProxyableCoverUrl('https://i.ytimg.com/vi/abc123/hqdefault.jpg'), true);
  assert.strictEqual(ui.coverProxySrc('http://127.0.0.1:41234/', false), '');
  assert.strictEqual(ui.coverProxySrc('data:image/png;base64,AAAA', false), 'data:image/png;base64,AAAA');
  console.log('[OK] isProxyableCoverUrl and coverProxySrc reject loopback/self-origin/malformed URLs');

  // 2. Vietnamese diacritics matching + strict false-positive rejection (07-search.js)
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'Lạc Trôi', artist: 'Sơn Tùng M-TP' },
      { name: 'Lac Troi (Official MV)', artist: 'Son Tung MTP' },
      'ytmusic'
    ),
    ''
  );
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'Lạc Trôi', artist: 'Sơn Tùng M-TP' },
      { name: 'Lac Troi - Official Music Video', artist: 'Sơn Tùng M-TP' },
      'soundcloud'
    ),
    ''
  );
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'Yêu', artist: 'Khắc Việt' },
      { name: 'Tình Yêu', artist: 'Khắc Việt' },
      'nct'
    ),
    'title_mismatch'
  );
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'One', artist: 'Artist Name' },
      { name: 'Someone Like You', artist: 'Artist Name' },
      'ytmusic'
    ),
    'title_mismatch'
  );
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'Lạc Trôi', artist: 'An' },
      { name: 'Lạc Trôi', artist: 'Hoàng Dũng' },
      'ytmusic'
    ),
    'artist_mismatch'
  );
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'Lạc Trôi', artist: 'Sơn Tùng M-TP' },
      { name: 'Lạc Trôi (Remix 2025)', artist: 'Sơn Tùng M-TP' },
      'soundcloud'
    ),
    'derivative'
  );
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'Lạc Trôi', artist: 'Sơn Tùng M-TP' },
      { name: 'Lạc Trôi (8D Audio)', artist: 'Sơn Tùng M-TP' },
      'ytmusic'
    ),
    'derivative'
  );
  // Standalone title "Audio" must NOT be wiped to empty string
  assert.strictEqual(ui.simpleSearchNorm('Audio'), 'audio');
  assert.strictEqual(
    ui.sourceCandidateRejectReason(
      { name: 'Audio', artist: 'LSD' },
      { name: 'Audio (Official Video)', artist: 'LSD' },
      'ytmusic'
    ),
    ''
  );
  console.log('[OK] 07-search Vietnamese diacritics folding & anti-false-positive rules verified');

  // 3. Fallback matching + duration guard + option sanitization (11-provider-fallback.js)
  assert.strictEqual(
    ui.isSameTitleArtist(
      { name: 'Nơi Này Có Anh', artist: 'Sơn Tùng M-TP', duration: 260 },
      { name: 'Noi Nay Co Anh (Official MV)', artist: 'Son Tung M-TP', duration: 263 }
    ),
    true
  );
  assert.strictEqual(
    ui.isSameTitleArtist(
      { name: 'Nơi Này Có Anh', artist: 'Sơn Tùng M-TP', duration: 260 },
      { name: 'Noi Nay Co Anh', artist: 'Sơn Tùng M-TP', duration: 400 }
    ),
    false
  );
  assert.strictEqual(
    ui.isSameTitleArtist(
      { name: 'Yêu', artist: 'Khắc Việt', duration: 200 },
      { name: 'Tình Yêu', artist: 'Khắc Việt', duration: 200 }
    ),
    false
  );
  assert.strictEqual(
    ui.isSameTitleArtist(
      { name: 'Yêu Là Tha Thu', artist: 'An', duration: 200 },
      { name: 'Yêu Là Tha Thu', artist: 'Only C', duration: 200 }
    ),
    false
  );
  const sanitized = ui.sourceFallbackQueuePlaybackOptions(
    { manual: true, forceRefresh: true, refreshedStreamUrl: true, fallbackDepth: 3, fallbackOriginalSong: { id: 'x' } },
    { id: 'rec-1' }
  );
  assert.strictEqual(sanitized.forceRefresh, undefined);
  assert.strictEqual(sanitized.refreshedStreamUrl, undefined);
  assert.strictEqual(sanitized.fallbackOriginalSong, undefined);
  assert.strictEqual(sanitized.fallbackDepth, 0);
  console.log('[OK] 11-provider-fallback Vietnamese matching, duration guard & option reset verified');

  // 4. providers-registry.js scoreTrackMatch false-positive guards
  const emptyArtistScore = providersRegistry.scoreTrackMatch(
    { name: 'Lạc Trôi', artist: '' },
    { name: 'Lạc Trôi', artist: 'Hoàng Dũng' }
  );
  const matchedArtistScore = providersRegistry.scoreTrackMatch(
    { name: 'Lạc Trôi', artist: 'Sơn Tùng M-TP' },
    { name: 'Lạc Trôi', artist: 'Son Tung M-TP' }
  );
  assert(matchedArtistScore > emptyArtistScore + 20,
    `Expected matched artist score (${matchedArtistScore}) >> empty artist score (${emptyArtistScore})`);

  const shortSubScore = providersRegistry.scoreTrackMatch(
    { name: 'One', artist: 'Artist' },
    { name: 'Someone Else', artist: 'Artist' }
  );
  assert(shortSubScore < 40, `Expected short 3-char title not to trigger substring boost, got ${shortSubScore}`);
  console.log('[OK] providers-registry scoreTrackMatch length and empty-artist guards verified');
  console.log('[PASS] All playback matching & recovery unit checks passed!');
}

run();
