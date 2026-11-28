'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const appRoot = path.resolve(__dirname, '..');
const searchPath = path.join(appRoot, 'public', 'js', 'modules', '05-playback', '07-search.js');
const searchSource = fs.readFileSync(searchPath, 'utf8');

function namedFunctionSource(source, name) {
  const declaration = new RegExp(`(?:async\\s+)?function\\s+${name}\\s*\\(`).exec(source);
  assert.ok(declaration, `missing ${name}()`);
  const bodyStart = source.indexOf('{', declaration.index + declaration[0].length);
  let depth = 0;
  let quote = '';
  let regex = false;
  let regexClass = false;
  let lineComment = false;
  let blockComment = false;
  let escaped = false;
  for (let index = bodyStart; index < source.length; index += 1) {
    const character = source[index];
    const nextCharacter = source[index + 1];
    if (lineComment) {
      if (character === '\n') lineComment = false;
      continue;
    }
    if (blockComment) {
      if (character === '*' && nextCharacter === '/') {
        blockComment = false;
        index += 1;
      }
      continue;
    }
    if (quote) {
      if (escaped) escaped = false;
      else if (character === '\\') escaped = true;
      else if (character === quote) quote = '';
      continue;
    }
    if (regex) {
      if (escaped) escaped = false;
      else if (character === '\\') escaped = true;
      else if (character === '[') regexClass = true;
      else if (character === ']') regexClass = false;
      else if (character === '/' && !regexClass) regex = false;
      continue;
    }
    if (character === '/' && nextCharacter === '/') {
      lineComment = true;
      index += 1;
      continue;
    }
    if (character === '/' && nextCharacter === '*') {
      blockComment = true;
      index += 1;
      continue;
    }
    if (character === '/') {
      let previousIndex = index - 1;
      while (previousIndex >= bodyStart && /\s/.test(source[previousIndex])) previousIndex -= 1;
      const previous = source[previousIndex] || '';
      if (!previous || /[=(,:;!&|?{}\[]/.test(previous)) {
        regex = true;
        regexClass = false;
        continue;
      }
    }
    if (character === '"' || character === "'" || character === '`') {
      quote = character;
      continue;
    }
    if (character === '{') depth += 1;
    if (character === '}') {
      depth -= 1;
      if (depth === 0) return source.slice(declaration.index, index + 1);
    }
  }
  throw new Error(`unterminated ${name}()`);
}

function functionBundle(names, prelude, expose) {
  return `${prelude || ''}\n${names.map((name) => namedFunctionSource(searchSource, name)).join('\n')}\n${expose || ''}`;
}

test('legacy search histories migrate into one list shared by every tab', () => {
  const values = new Map([
    ['mineradio-search-history', JSON.stringify(['Nắng Ấm', 'Nắng Ấm', 'Bản Dạ Khúc'])],
  ]);
  const sandbox = {
    searchMode: 'song',
    localStorage: {
      getItem: (key) => values.has(key) ? values.get(key) : null,
      setItem: (key, value) => values.set(key, String(value)),
    },
  };
  vm.runInNewContext(functionBundle([
    'emptySearchHistoryState',
    'normalizeSearchHistoryItems',
    'readSearchHistoryState',
    'writeSearchHistoryState',
    'readSearchHistory',
    'writeSearchHistory',
    'rememberSearchQuery',
  ], `
    var SEARCH_HISTORY_STORE_KEY = 'mineradio-search-history';
    var SEARCH_HISTORY_STORE_VERSION = 3;
    var SEARCH_HISTORY_MODES = ['song', 'ytmusic', 'soundcloud', 'nct', 'spotify', 'podcast'];
  `, `
    this.readSearchHistory = readSearchHistory;
    this.writeSearchHistory = writeSearchHistory;
    this.rememberSearchQuery = rememberSearchQuery;
  `), sandbox);

  assert.deepEqual(Array.from(sandbox.readSearchHistory('song')), ['Nắng Ấm', 'Bản Dạ Khúc']);
  assert.deepEqual(Array.from(sandbox.readSearchHistory('ytmusic')), ['Nắng Ấm', 'Bản Dạ Khúc']);
  sandbox.rememberSearchQuery('Hương Lúa', 'nct');
  let stored = JSON.parse(values.get('mineradio-search-history'));
  assert.equal(stored.version, 3);
  assert.deepEqual(stored.items, ['Hương Lúa', 'Nắng Ấm', 'Bản Dạ Khúc']);
  assert.deepEqual(Array.from(sandbox.readSearchHistory('podcast')), stored.items);

  values.set('mineradio-search-history', JSON.stringify({
    version: 2,
    modes: {
      song: ['Nắng Ấm', 'Bản Dạ Khúc'],
      ytmusic: ['Biển Rộng Trời Cao'],
      soundcloud: ['Bản Dạ Khúc', 'Hương Lúa'],
      podcast: ['Podcast FM'],
    },
  }));
  assert.deepEqual(Array.from(sandbox.readSearchHistory('spotify')), ['Nắng Ấm', 'Bản Dạ Khúc', 'Biển Rộng Trời Cao', 'Hương Lúa', 'Podcast FM']);
  sandbox.rememberSearchQuery('Một Đường Về Bắc', 'podcast');
  stored = JSON.parse(values.get('mineradio-search-history'));
  assert.deepEqual(stored.items, ['Một Đường Về Bắc', 'Nắng Ấm', 'Bản Dạ Khúc', 'Biển Rộng Trời Cao', 'Hương Lúa', 'Podcast FM']);

  sandbox.writeSearchHistory([], 'nct');
  assert.deepEqual(JSON.parse(values.get('mineradio-search-history')).items, []);
  assert.deepEqual(Array.from(sandbox.readSearchHistory('song')), []);
});

test('history rendering and replay keep the currently selected tab', () => {
  const renderSource = namedFunctionSource(searchSource, 'renderSearchHistory');
  const replaySource = namedFunctionSource(searchSource, 'runSearchHistory');
  const modeSource = namedFunctionSource(searchSource, 'setSearchMode');
  const podcastSource = namedFunctionSource(searchSource, 'doPodcastSearch');

  assert.doesNotMatch(renderSource, /isMusicSearchMode/);
  assert.doesNotMatch(renderSource, /data-history-mode/);
  assert.doesNotMatch(replaySource, /searchMode\s*=/);
  assert.match(modeSource, /else if \(!renderSearchHistory\(\)\) loadPodcastHot\(\)/);
  assert.match(podcastSource, /rememberSearchQuery\(q\)/);
});

test('catalogue search readiness is separate from login state', () => {
  const statuses = {
    ytmusic: { loggedIn: false, searchReady: true, publicCatalog: true },
    soundcloud: { loggedIn: false, searchReady: true, publicCatalog: true },
    nct: { loggedIn: false, searchReady: true, publicCatalog: true },
    spotify: { loggedIn: true, reauthRequired: false },
    spotifyOff: { loggedIn: false, searchReady: false },
  };
  const sandbox = {
    searchProviderStatus(provider) {
      return provider === 'spotify-off' ? statuses.spotifyOff : (statuses[provider] || {});
    },
  };
  vm.runInNewContext(`${namedFunctionSource(searchSource, 'searchProviderCanSearch')}\nthis.canSearch = searchProviderCanSearch;`, sandbox);
  assert.equal(sandbox.canSearch('ytmusic'), true);
  assert.equal(sandbox.canSearch('soundcloud'), true);
  assert.equal(sandbox.canSearch('nct'), true);
  assert.equal(sandbox.canSearch('spotify'), true);
  assert.equal(sandbox.canSearch('spotify-off'), false);
  // Logged-out Spotify must not search
  statuses.spotify = { loggedIn: false, searchReady: false };
  assert.equal(sandbox.canSearch('spotify'), false);
});

test('ranking favors exact originals while preserving explicitly requested versions', () => {
  const names = [
    'simpleSearchNorm',
    'searchQueryTokens',
    'searchVersionSignature',
    'searchTokenCoverage',
    'searchMentionsKnownArtist',
    'searchLooksLikeDerivative',
    'sourceSwitchArtistParts',
    'searchPopularityScore',
    'searchCanonicalSongKey',
    'scoreSongSearchResult',
  ];
  const sandbox = {};
  vm.runInNewContext(functionBundle(names, '', `
    this.score = scoreSongSearchResult;
    this.key = searchCanonicalSongKey;
  `), sandbox);

  const original = { name: 'Lạc Trôi', artist: 'Sơn Tùng M-TP', album: 'm-tp M-TP', popularity: 80 };
  const live = { name: 'Lạc Trôi (Live)', artist: 'Sơn Tùng M-TP', album: 'Liveshow', popularity: 95 };
  const cover = { name: 'Lạc Trôi (Cover)', artist: 'Ca sĩ khác', album: 'Cover Album', popularity: 100 };
  const unrelated = { name: 'Nơi Này Có Anh', artist: 'Ca sĩ khác', album: 'Tuyển tập', popularity: 100 };
  assert.ok(sandbox.score(original, 'Lạc Trôi Sơn Tùng M-TP', 0) > sandbox.score(cover, 'Lạc Trôi Sơn Tùng M-TP', 0));
  assert.ok(sandbox.score(original, 'Lạc Trôi', 0) > sandbox.score(unrelated, 'Lạc Trôi', 0));
  assert.ok(sandbox.score(live, 'Lạc Trôi live', 0) > sandbox.score(original, 'Lạc Trôi live', 0));
  assert.notEqual(sandbox.key(original), sandbox.key(live), 'studio and live editions must not collapse');
});

test('search pagination carries provider offsets and ignores stale sessions', () => {
  const providerUrl = namedFunctionSource(searchSource, 'searchProviderUrl');
  const sandbox = { encodeURIComponent };
  vm.runInNewContext(`${providerUrl}\nthis.url = searchProviderUrl;`, sandbox);
  assert.match(sandbox.url('ytmusic', 'Lạc Trôi', 12, 24), /\/api\/ytmusic\/search\?keywords=.*&limit=12&offset=24$/);
  assert.match(sandbox.url('soundcloud', 'Lạc Trôi', 16, 32), /\/api\/soundcloud\/search\?keywords=.*&limit=16&offset=32$/);
  assert.match(sandbox.url('nct', 'Lạc Trôi', 16, 16), /\/api\/nct\/search\?keywords=.*&limit=16&offset=16$/);
  assert.match(sandbox.url('spotify', 'Muse', 10, 30), /\/api\/spotify\/search\?keywords=.*&limit=10&offset=30$/);

  assert.match(searchSource, /fetchMusicSearchResults\(q, mode, previousPages\)/);
  assert.match(searchSource, /value\.nextOffset/);
  assert.match(searchSource, /value\.hasMore/);
  assert.match(searchSource, /new IntersectionObserver/);
  assert.match(searchSource, /MUSIC_SEARCH_INITIAL_VISIBLE\s*=\s*18/);
  assert.match(searchSource, /loadNextMusicSearchPage\(expectedKey\)/);
  assert.match(searchSource, /requestSeq\s*!==\s*searchRequestSeq/);
  assert.match(searchSource, /searchMode\s*!==\s*mode/);

  const mergeSource = namedFunctionSource(searchSource, 'mergeSongSearchResults');
  assert.doesNotMatch(mergeSource, /sourceSwitchSongHasBlockedArtist/,
    'source-switch blacklist must not remove ordinary search results');
  const scoreSource = namedFunctionSource(searchSource, 'scoreSongSearchResult');
  assert.doesNotMatch(scoreSource, /provider\s*===|searchIntentPrefersQQ/,
    'ordinary relevance must not contain platform-specific score boosts');
});

test('safeImgSrcAttr and UI img renderers block XSS schemes and quote breakouts', () => {
  const coverMapPath = path.join(appRoot, 'public', 'js', 'modules', '05-playback', '01-cover-custom-map.js');
  const coverMapSource = fs.readFileSync(coverMapPath, 'utf8');
  const safeImgFn = namedFunctionSource(coverMapSource, 'safeImgSrcAttr');

  const sandbox = {
    escHtml: (s) => String(s || '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;'),
  };
  vm.runInNewContext(`${safeImgFn}\nthis.safeImgSrcAttr = safeImgSrcAttr;`, sandbox);

  assert.equal(sandbox.safeImgSrcAttr('javascript:alert(1)'), '');
  assert.equal(sandbox.safeImgSrcAttr('  \n\tJaVaScRiPt:alert(1)'), '');
  assert.equal(sandbox.safeImgSrcAttr('vbscript:msgbox(1)'), '');
  assert.equal(sandbox.safeImgSrcAttr('data:text/html,<script>alert(1)</script>'), '');
  assert.equal(sandbox.safeImgSrcAttr('ftp://example.com/a.jpg'), '');
  assert.equal(sandbox.safeImgSrcAttr('https://example.com/a.jpg" onerror="alert(1)'), 'https://example.com/a.jpg&quot; onerror=&quot;alert(1)');
  assert.equal(sandbox.safeImgSrcAttr('https://example.com/cover.jpg'), 'https://example.com/cover.jpg');
  assert.equal(sandbox.safeImgSrcAttr('/api/cover?url=https%3A%2F%2Fexample.com%2Fa.jpg'), '/api/cover?url=https%3A%2F%2Fexample.com%2Fa.jpg');
  assert.equal(sandbox.safeImgSrcAttr('data:image/png;base64,AAAA'), 'data:image/png;base64,AAAA');
  assert.equal(sandbox.safeImgSrcAttr('data:image/svg+xml;base64,AAAA'), 'data:image/svg+xml;base64,AAAA');
  assert.equal(sandbox.safeImgSrcAttr('blob:https://localhost/123'), 'blob:https://localhost/123');
  assert.equal(sandbox.safeImgSrcAttr('mineradio-local://cover/abc'), 'mineradio-local://cover/abc');

  const thumbSandbox = {
    safeImgSrcAttr: sandbox.safeImgSrcAttr,
    coverUrlWithSize: (u) => u,
    songCoverSrc: (s) => s.cover || '',
    songVipTagHtml: () => '',
    songSourceTagHtml: () => '',
    songProviderKey: () => 'ytmusic',
    searchResultMetaHtml: () => '',
    isSongLiked: () => false,
    heartIconSvg: () => '',
    playlistPlusIconSvg: () => '',
    escHtml: sandbox.escHtml,
  };
  vm.runInNewContext(
    `${namedFunctionSource(searchSource, 'searchThumbHtml')}\n${namedFunctionSource(searchSource, 'searchSongResultHtml')}\nthis.thumb = searchThumbHtml;\nthis.row = searchSongResultHtml;`,
    thumbSandbox,
  );
  assert.doesNotMatch(thumbSandbox.thumb('javascript:alert(1)'), /<img/i);
  assert.doesNotMatch(thumbSandbox.row({ name: 'Test', cover: 'https://evil.com/x.jpg" onerror="alert(1)' }, 0), /onerror="alert/);

  for (const rel of [
    ['05-playback', '06-track-detail-lyrics-actions.js'],
    ['05-playback', '07-search.js'],
    ['06-lyrics', '01-playlist-panel-shell.js'],
    ['06-lyrics', '02-playlist-detail.js'],
    ['06-lyrics', '03-podcast-playlist-loaders.js'],
  ]) {
    const text = fs.readFileSync(path.join(appRoot, 'public', 'js', 'modules', ...rel), 'utf8');
    assert.match(text, /safeImgSrcAttr/, `${rel.join('/')} must use safeImgSrcAttr`);
  }
});

test('isDirectPlaylistImportUrl matches all providers-registry playlist URLs', () => {
  const fnSrc = namedFunctionSource(searchSource, 'isDirectPlaylistImportUrl');
  const sandbox = {};
  vm.runInNewContext(`${fnSrc}\nthis.isDirect = isDirectPlaylistImportUrl;`, sandbox);

  assert.equal(sandbox.isDirect('https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL12345'), true);
  assert.equal(sandbox.isDirect('https://music.youtube.com/playlist?list=PL12345'), true);
  assert.equal(sandbox.isDirect('https://youtu.be/dQw4w9WgXcQ?list=PL12345'), true);
  assert.equal(sandbox.isDirect('https://youtube.com/playlist/PL12345'), true);
  assert.equal(sandbox.isDirect('https://www.youtube.com/watch?v=dQw4w9WgXcQ'), false);
  assert.equal(sandbox.isDirect('https://soundcloud.com/artist/sets/chill-mix'), true);
  assert.equal(sandbox.isDirect('https://on.soundcloud.com/abc123'), true);
  assert.equal(sandbox.isDirect('https://www.nhaccuatui.com/playlist/nhac-tre.abc.html'), true);
  assert.equal(sandbox.isDirect('https://www.nhaccuatui.com/album/album-hay.xyz.html'), true);
  assert.equal(sandbox.isDirect('https://www.nhaccuatui.com/bai-hat/song.xyz.html'), false);
});

test('local favorites sync paginates beyond 96 tracks and playlist import handles errors & web fallback', async () => {
  const actionsSource = fs.readFileSync(
    path.join(appRoot, 'public', 'js', 'modules', '05-playback', '06-track-detail-lyrics-actions.js'),
    'utf8',
  );
  const syncFnSrc = namedFunctionSource(actionsSource, 'syncTrackWithLocalFavoritesBuiltInPlaylist');
  const allTracks = Array.from({ length: 120 }, (_, i) => ({ provider: 'ytmusic', id: `track-${i}` }));
  const removedIndices = [];
  const syncSandbox = {
    LOCAL_FAVORITES_PLAYLIST_NAME: 'Bài hát yêu thích',
    builtInPlaylists: [{ id: 'fav-1', name: 'Bài hát yêu thích' }],
    builtInPlaylistApiAvailable: () => true,
    songAccountStateKey: (s) => `${s.provider}:${s.id}`,
    refreshBuiltInPlaylists: async () => true,
    safeShelfRebuild() {},
    window: {
      desktopWindow: {
        async readBuiltInPlaylist(id, opts) {
          const offset = Number(opts && opts.offset) || 0;
          const limit = Number(opts && opts.limit) || 96;
          const slice = allTracks.slice(offset, offset + limit);
          const nextOffset = offset + slice.length;
          return { ok: true, tracks: slice, nextOffset, hasMore: nextOffset < allTracks.length };
        },
        async removeBuiltInPlaylistTrack(id, idx) {
          removedIndices.push(idx);
          return { ok: true };
        },
      },
    },
  };
  vm.runInNewContext(`${syncFnSrc}\nthis.syncFav = syncTrackWithLocalFavoritesBuiltInPlaylist;`, syncSandbox);
  await syncSandbox.syncFav({ provider: 'ytmusic', id: 'track-115' }, false);
  assert.deepEqual(removedIndices, [115], 'must paginate past 96 tracks to remove index 115');

  const panelShellSource = fs.readFileSync(
    path.join(appRoot, 'public', 'js', 'modules', '06-lyrics', '01-playlist-panel-shell.js'),
    'utf8',
  );
  const detailSource = fs.readFileSync(
    path.join(appRoot, 'public', 'js', 'modules', '06-lyrics', '02-playlist-detail.js'),
    'utf8',
  );
  const store = new Map([
    ['mineradio-local-liked-songs-v1', JSON.stringify({ 'ytmusic:s1': { id: 's1', provider: 'ytmusic', name: 'Liked 1', likedAt: 100 } })],
  ]);
  const toasts = [];
  const initialQueue = [{ id: 'keep-me' }];
  let builtInAvailable = true;
  const importSandbox = {
    playQueue: initialQueue,
    currentIdx: 0,
    builtInPlaylists: [],
    spotifyPlaylists: [],
    userPlaylists: [],
    playlistCatalogRevision: 0,
    emptyHomeActive: false,
    localStorage: {
      getItem: (k) => (store.has(k) ? store.get(k) : null),
      setItem: (k, v) => store.set(k, String(v)),
    },
    document: { getElementById: () => null },
    cloneSong: (s) => Object.assign({}, s),
    playlistProviderName: (p) => p,
    builtInPlaylistApiAvailable: () => builtInAvailable,
    builtInPlaylistErrorMessage: (res, fb) => (res && res.error === 'BUILT_IN_PLAYLIST_LIMIT_REACHED' ? 'Đã đạt giới hạn playlist' : fb),
    showToast: (m) => toasts.push(m),
    renderUserPlaylistsList() {},
    scheduleShelfRebuild() {},
    safeRenderQueuePanel() {},
    safeSwitchPlaylistTab() {},
    safeShelfRebuild() {},
    forcePlaybackControlsInteractive() {},
    playQueueAt: async () => true,
    apiJson: async () => ({
      ok: true,
      provider: 'ytmusic',
      playlist: { name: 'Imported Mix', creator: 'Tester' },
      tracks: [{ id: 't1', provider: 'ytmusic', name: 'Song 1' }],
    }),
    window: {
      desktopWindow: {
        createBuiltInPlaylist: async () => ({ ok: false, error: 'BUILT_IN_PLAYLIST_LIMIT_REACHED' }),
        addBuiltInPlaylistTrack: async () => ({ ok: true }),
      },
    },
  };
  const shellBundle = [
    'readWebImportedPlaylists',
    'writeWebImportedPlaylists',
    'saveWebImportedPlaylist',
    'readWebLocalFavoritesTracks',
    'getWebOnlyFallbackPlaylists',
    'localBasePlaylistsForCatalog',
    'rebuildUserPlaylistsFromCatalog',
  ].map((n) => namedFunctionSource(panelShellSource, n)).join('\n');
  const importSrc = namedFunctionSource(detailSource, 'importPublicPlaylistFromUrl');
  vm.runInNewContext(`
    var WEB_IMPORTED_PLAYLISTS_STORE_KEY = 'mineradio-web-imported-playlists-v1';
    var WEB_LOCAL_FAVORITES_PLAYLIST_ID = 'web-local-favorites';
    ${shellBundle}
    ${importSrc}
    this.importPl = importPublicPlaylistFromUrl;
    this.rebuild = rebuildUserPlaylistsFromCatalog;
  `, importSandbox);

  // Desktop built-in limit failure must not overwrite playQueue
  const failRes = await importSandbox.importPl('https://music.youtube.com/playlist?list=PL123');
  assert.equal(failRes, false);
  assert.equal(importSandbox.playQueue, initialQueue);
  assert.match(toasts[toasts.length - 1], /giới hạn/i);

  // Web-only fallback persists imported playlist and exposes local favorites
  builtInAvailable = false;
  const webRes = await importSandbox.importPl('https://music.youtube.com/playlist?list=PL123');
  assert.equal(webRes, true);
  const persisted = JSON.parse(store.get('mineradio-web-imported-playlists-v1'));
  assert.equal(persisted.length, 1);
  assert.equal(persisted[0].name, 'Imported Mix');
  assert.ok(importSandbox.userPlaylists.some((p) => p.name === 'Bài hát yêu thích (Cục bộ)'));
  assert.ok(importSandbox.userPlaylists.some((p) => p.name === 'Imported Mix'));
});
