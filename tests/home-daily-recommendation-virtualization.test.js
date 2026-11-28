'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const appRoot = path.resolve(__dirname, '..');
const dashboardScript = fs.readFileSync(
  path.join(appRoot, 'public', 'js', 'modules', '05-playback', '03a-home-dashboard.js'),
  'utf8',
);
const homeActionsScript = fs.readFileSync(
  path.join(appRoot, 'public', 'js', 'modules', '05-playback', '04-home-empty-wallpaper.js'),
  'utf8',
);

function namedFunctionSource(source, name) {
  const declaration = new RegExp(`(?:async\\s+)?function\\s+${name}\\s*\\(`).exec(source);
  if (!declaration) return '';
  const bodyStart = source.indexOf('{', declaration.index + declaration[0].length);
  if (bodyStart < 0) return '';
  let depth = 0;
  let quote = '';
  let escaped = false;
  for (let index = bodyStart; index < source.length; index += 1) {
    const character = source[index];
    if (quote) {
      if (escaped) escaped = false;
      else if (character === '\\') escaped = true;
      else if (character === quote) quote = '';
      continue;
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
  return '';
}

test('daily recommendation modal consumes the full frontend dataset without an eight-song slice', () => {
  const render = namedFunctionSource(dashboardScript, 'renderHomePlatformRecommendations');
  assert.ok(render, 'expected renderHomePlatformRecommendations()');
  assert.match(render, /var songs = Array\.isArray\(homeDiscoverState\.songs\) \? homeDiscoverState\.songs : \[\]/);
  assert.doesNotMatch(render, /homeDiscoverState\.songs\.slice\s*\(\s*0\s*,\s*8\s*\)/);
  assert.match(render, /id="home-platform-daily-grid"/);
  assert.match(render, /renderHomePlatformDailyWindow\s*\(\s*true\s*\)/);
  assert.match(render, /Đã tải .* bài thịnh hành từ YouTube Music/);
  assert.doesNotMatch(render, /热门播客|网易云热门播客|netease-podcast/);
});

test('daily recommendation viewport range exposes every index while keeping each DOM window bounded', () => {
  const rangeSource = namedFunctionSource(dashboardScript, 'homePlatformRecommendationDailyRange');
  assert.ok(rangeSource, 'expected homePlatformRecommendationDailyRange()');
  const context = {
    HOME_PLATFORM_DAILY_ROW_HEIGHT: 84,
    HOME_PLATFORM_DAILY_OVERSCAN_ROWS: 3,
    HOME_PLATFORM_DAILY_MAX_RENDERED_CARDS: 24,
  };
  const range = vm.runInNewContext(`(${rangeSource})`, context);

  const first = range(80, 2, 0, 500, 0);
  assert.equal(first.start, 0);
  assert.ok(first.end - first.start <= 24, 'first DOM window must stay within 24 cards');
  assert.ok(first.bottomRows > 0, 'remaining recommendations should stay represented by a spacer');

  const last = range(80, 2, 100000, 500, 0);
  assert.equal(last.end, 80, 'scrolling to the end must expose the final recommendation');
  assert.ok(last.end - last.start <= 24, 'last DOM window must stay within 24 cards');
  assert.ok(last.start > 0, 'old off-screen cards should leave the DOM');
});

test('virtualized daily cards preserve absolute indexes and full-queue playback', () => {
  const renderWindow = namedFunctionSource(dashboardScript, 'renderHomePlatformDailyWindow');
  assert.ok(renderWindow, 'expected renderHomePlatformDailyWindow()');
  assert.match(renderWindow, /for \(var index = range\.start; index < range\.end; index \+= 1\)/);
  assert.match(renderWindow, /homePlatformRecommendationCard\('ytmusic-song', index, songs\[index\]/);
  assert.match(renderWindow, /homePlatformRecommendationSpacer\(range\.topRows/);
  assert.match(renderWindow, /homePlatformRecommendationSpacer\(range\.bottomRows/);

  const playDaily = namedFunctionSource(homeActionsScript, 'playHomeDaily');
  const playSong = namedFunctionSource(homeActionsScript, 'playHomeSong');
  assert.match(playDaily, /playQueue\s*=\s*homeDiscoverState\.songs\.map\(cloneSong\)/);
  assert.match(playSong, /playQueue\s*=\s*homeDiscoverState\.songs\.map\(cloneSong\)/);
  assert.doesNotMatch(playDaily + playSong, /\.slice\s*\(/);
});

test('daily viewport updates are scroll-driven and animation-frame throttled', () => {
  const bind = namedFunctionSource(dashboardScript, 'bindHomePlatformRecommendationControls');
  const schedule = namedFunctionSource(dashboardScript, 'scheduleHomePlatformDailyWindowRender');
  assert.match(bind, /addEventListener\(\s*'scroll'\s*,\s*scheduleHomePlatformDailyWindowRender/);
  assert.match(bind, /\{\s*passive:\s*true\s*\}/);
  assert.match(schedule, /requestAnimationFrame\s*\(/);
  assert.match(schedule, /renderHomePlatformDailyWindow\s*\(\s*false\s*\)/);
});

test('ytmusic charts separate track items from playlists and deduplicate merged tracks', () => {
  const fnNames = [
    'isHomePlatformPlaylistItem',
    'homePlatformSongDedupeKey',
    'mergeHomePlatformSongs',
    'getHomePlatformYTMusicPlaylists',
    'partitionHomePlatformFeedItems',
    'homePlatformRecommendationEmptyHtml',
    'homePlatformRecommendationCard',
    'homePlatformRecommendationDailyRange',
    'homePlatformRecommendationGridColumns',
    'homePlatformRecommendationSpacer',
    'renderHomePlatformDailyWindow',
    'renderHomePlatformRecommendations',
    'openHomePlatformPlaylist',
  ];
  const maskHtml = { innerHTML: '' };
  const listEl = {
    innerHTML: '',
    scrollTop: 0,
    clientHeight: 600,
    offsetTop: 0,
    setAttribute() {},
  };
  const statusEl = { textContent: '', classList: { remove() {}, toggle() {} } };
  const dailyGridEl = {
    innerHTML: '',
    clientWidth: 800,
    offsetTop: 0,
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    getAttribute(k) { return this.attrs[k] || ''; },
  };
  const dailyCountEl = { textContent: '' };
  const playedHomeIndexes = [];
  const loadedPlaylistIds = [];

  const sandbox = {
    HOME_PLATFORM_DAILY_ROW_HEIGHT: 84,
    HOME_PLATFORM_DAILY_OVERSCAN_ROWS: 3,
    HOME_PLATFORM_DAILY_MAX_RENDERED_CARDS: 24,
    homePlatformRecommendationDailyRenderRaf: 0,
    homePlatformRecommendationState: { source: 'ytmusic', ytmusicLoading: false, feeds: {} },
    homeDiscoverState: {
      loading: false,
      error: '',
      songs: [
        { id: 'vid1', videoId: 'vid1', provider: 'ytmusic', name: 'Existing Song', artist: 'Artist 1', duration: 200000 },
      ],
      playlists: [
        { id: 'PLreal12345678', provider: 'ytmusic', type: 'playlist', name: 'Real Playlist', trackCount: 15 },
      ],
      charts: {
        ytmusic: [
          { id: 'vid1', videoId: 'vid1', provider: 'ytmusic', name: 'Existing Song', artist: 'Artist 1', duration: 200000 },
          { id: 'vid2', videoId: 'vid2', provider: 'ytmusic', name: 'Chart Track 2', artist: 'Artist 2', duration: 185000 },
        ],
      },
    },
    homeForcedOpen: true,
    homeSuppressed: true,
    escHtml: (s) => String(s || '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;'),
    cssImageUrl: (u) => String(u || ''),
    homeDashboardSubtitle: (item) => item.artist || '',
    homeDashboardSongCover: () => '',
    compactHomeCount: () => '',
    cloneSong: (s) => Object.assign({}, s),
    setHomeControlsLocked() {},
    playlistPanelProviderId: (provider, id) => `${provider}:${id}`,
    playHomeSong: (idx) => { playedHomeIndexes.push(idx); },
    loadPlaylistIntoQueueById: (id) => { loadedPlaylistIds.push(id); },
    window: { getComputedStyle: () => ({ gridTemplateColumns: '1fr 1fr' }) },
    document: {
      getElementById(id) {
        if (id === 'home-platform-recommend-mask') return maskHtml;
        if (id === 'home-platform-recommend-list') return listEl;
        if (id === 'home-platform-recommend-status') return statusEl;
        if (id === 'home-platform-daily-grid') return dailyGridEl;
        if (id === 'home-platform-daily-count') return dailyCountEl;
        return null;
      },
      querySelectorAll() { return []; },
    },
  };
  const bundle = fnNames.map((n) => namedFunctionSource(dashboardScript, n)).join('\n');
  vm.runInNewContext(`${bundle}\nthis.render = renderHomePlatformRecommendations;\nthis.openPl = openHomePlatformPlaylist;\nthis.isPl = isHomePlatformPlaylistItem;`, sandbox);

  assert.equal(sandbox.isPl({ id: 'vid2', videoId: 'vid2', artist: 'A', duration: 180000 }, 'ytmusic'), false);
  assert.equal(sandbox.isPl({ id: 'PLabcdef123456', type: 'playlist', name: 'PL' }, 'ytmusic'), true);

  sandbox.render();
  assert.equal(sandbox.homeDiscoverState.songs.length, 2, 'chart track should be merged deduplicated into songs');
  assert.equal(sandbox.homeDiscoverState.songs[1].id, 'vid2');
  assert.match(listEl.innerHTML, /data-home-recommend-kind="ytmusic-playlist"[^>]*>[\s\S]*Real Playlist/);
  assert.doesNotMatch(listEl.innerHTML, /data-home-recommend-kind="ytmusic-playlist"[^>]*>[\s\S]*Chart Track 2/);

  sandbox.openPl('ytmusic', 0);
  assert.deepEqual(loadedPlaylistIds, ['ytmusic:PLreal12345678']);

  // Guard: getHomePlatformYTMusicPlaylists excludes tracks, and openHomePlatformPlaylist plays mistaken track objects instead of loadPlaylistIntoQueueById
  sandbox.homeDiscoverState.charts.ytmusic = [];
  sandbox.homeDiscoverState.playlists = [sandbox.homeDiscoverState.songs[1]];
  sandbox.openPl('ytmusic', 0);
  assert.deepEqual(loadedPlaylistIds, ['ytmusic:PLreal12345678'], 'must not call loadPlaylistIntoQueueById for a track');

  const playedFeedSongs = [];
  sandbox.playHomePlatformFeedSong = (src, idx) => { playedFeedSongs.push([src, idx]); };
  sandbox.homePlatformRecommendationState.feeds.soundcloud = {
    songs: [],
    playlists: [{ id: 'sc-mistake-track', artist: 'SC Artist', duration: 180000 }],
  };
  sandbox.openPl('soundcloud', 0);
  assert.deepEqual(loadedPlaylistIds, ['ytmusic:PLreal12345678']);
  assert.deepEqual(playedFeedSongs, [['soundcloud', 0]]);
});

test('soundcloud track charts route to feedState.songs instead of feedState.playlists', async () => {
  const fnNames = [
    'isHomePlatformPlaylistItem',
    'homePlatformSongDedupeKey',
    'mergeHomePlatformSongs',
    'partitionHomePlatformFeedItems',
    'homePlatformRecommendationFeedConfig',
    'loadHomePlatformFeedRecommendations',
  ];
  const feedState = { loading: false, loaded: false, songs: [], playlists: [], error: '', message: '' };
  const sandbox = {
    homePlatformRecommendationState: { source: 'soundcloud', feeds: { soundcloud: feedState } },
    homeDiscoverState: {
      charts: {
        soundcloud: [
          { id: 'sc-track-1', provider: 'soundcloud', kind: 'track', name: 'SC Hit', artist: 'DJ SC', duration: 190000 },
        ],
      },
    },
    cloneSong: (s) => Object.assign({}, s),
    renderHomePlatformRecommendations() {},
    apiJson: async () => ({ provider: 'soundcloud', songs: [], playlists: [] }),
  };
  const bundle = fnNames.map((n) => namedFunctionSource(dashboardScript, n)).join('\n');
  vm.runInNewContext(`${bundle}\nthis.loadFeed = loadHomePlatformFeedRecommendations;`, sandbox);

  await sandbox.loadFeed('soundcloud', true);
  assert.equal(feedState.playlists.length, 0);
  assert.equal(feedState.songs.length, 1);
  assert.equal(feedState.songs[0].id, 'sc-track-1');

  // Catch fallback branch when API fails
  sandbox.apiJson = async () => { throw new Error('NETWORK_DOWN'); };
  feedState.songs = [];
  feedState.playlists = [];
  await sandbox.loadFeed('soundcloud', true);
  assert.equal(feedState.playlists.length, 0);
  assert.equal(feedState.songs.length, 1);
  assert.equal(feedState.error, '');
});

test('beat prefetch and podcast DJ analysis include HLS protocol flag for m3u8 audio URLs', async () => {
  const prefetchScript = fs.readFileSync(
    path.join(appRoot, 'public', 'js', 'modules', '03-beat', '00-tempo-worker-cache-prefetch.js'),
    'utf8',
  );
  const podcastDjScript = fs.readFileSync(
    path.join(appRoot, 'public', 'js', 'modules', '03-beat', '02-podcast-dj-analysis.js'),
    'utf8',
  );
  const fetchPrefetchSrc = namedFunctionSource(prefetchScript, 'fetchBeatPrefetchAudioUrl');
  assert.ok(fetchPrefetchSrc);

  const sandbox = {
    encodeURIComponent,
    songProviderKey: () => 'ytmusic',
    resolveAlbumGaplessPlaybackData: async () => ({ url: 'https://cdn.example.com/stream.m3u8?token=1', protocol: 'hls' }),
    apiJson: async () => ({ url: 'https://cdn.example.com/alt.m3u8', protocol: 'hls' }),
  };
  vm.runInNewContext(`${fetchPrefetchSrc}\nthis.fetchPrefetch = fetchBeatPrefetchAudioUrl;`, sandbox);
  const url1 = await sandbox.fetchPrefetch({ id: '1' });
  assert.match(url1, /^\/api\/audio\?url=.*&protocol=hls$/);

  delete sandbox.resolveAlbumGaplessPlaybackData;
  const url2 = await sandbox.fetchPrefetch({ id: '2' });
  assert.match(url2, /^\/api\/audio\?url=.*&protocol=hls$/);

  const djSrc = namedFunctionSource(podcastDjScript, 'analyzePodcastDjBeats');
  assert.match(djSrc, /buildAudioProxyUrl|protocol=hls/);
});
