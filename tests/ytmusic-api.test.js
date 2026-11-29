'use strict';

const assert = require('assert');
const crypto = require('crypto');
const fs = require('fs');
const os = require('os');
const path = require('path');
const ytmusic = require('../ytmusic-api');

const {
  extractVideoId,
  extractPlaylistId,
  extractAlbumId,
  mapYtMusicTrack,
  searchYtMusic,
  getYtMusicHome,
  getYtMusicSongUrl,
  getYtMusicLyric,
  getYtMusicPlaylist,
  getYtMusicAlbum,
  searchYtMusicPodcasts,
  getYtMusicHotPodcasts,
  ensureYtDlpBinary,
  _test,
} = ytmusic;

async function testExtractVideoId() {
  assert.strictEqual(extractVideoId('qHpE45b4INk'), 'qHpE45b4INk');
  assert.strictEqual(extractVideoId('  dQw4w9WgXcQ  '), 'dQw4w9WgXcQ');
  assert.strictEqual(extractVideoId('https://www.youtube.com/watch?v=qHpE45b4INk&list=RDqHpE45b4INk'), 'qHpE45b4INk');
  assert.strictEqual(extractVideoId('https://music.youtube.com/watch?v=qHpE45b4INk&si=xyz'), 'qHpE45b4INk');
  assert.strictEqual(extractVideoId('https://youtu.be/qHpE45b4INk?t=42'), 'qHpE45b4INk');
  assert.strictEqual(extractVideoId('https://www.youtube.com/shorts/qHpE45b4INk'), 'qHpE45b4INk');
  assert.strictEqual(extractVideoId('https://www.youtube.com/embed/qHpE45b4INk'), 'qHpE45b4INk');

  // Invalid / injection rejection
  assert.strictEqual(extractVideoId(''), null);
  assert.strictEqual(extractVideoId(null), null);
  assert.strictEqual(extractVideoId('short'), null);
  assert.strictEqual(extractVideoId('too_long_123456'), null);
  assert.strictEqual(extractVideoId('qHpE45b4INk; rm -rf /'), null);
  assert.strictEqual(extractVideoId('qHpE45b4INk && calc.exe'), null);
  assert.strictEqual(extractVideoId('$(whoami)12'), null);
  assert.strictEqual(extractVideoId('https://evil.example.com/watch?v=qHpE45b4INk'), null);
  assert.strictEqual(extractVideoId('https://www.youtube.com/watch?v=abc;calc'), null);
  assert.strictEqual(extractVideoId('javascript:alert(1)'), null);
}

async function testExtractPlaylistId() {
  assert.strictEqual(extractPlaylistId('PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY'), 'PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY');
  assert.strictEqual(extractPlaylistId('VLPLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY'), 'VLPLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY');
  assert.strictEqual(
    extractPlaylistId('https://music.youtube.com/playlist?list=PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY'),
    'PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY'
  );
  assert.strictEqual(
    extractPlaylistId('https://www.youtube.com/watch?v=qHpE45b4INk&list=RDCLAK5uy_kset8DisdE7LSD4TNjEVvrKRTmG7a56sY'),
    'RDCLAK5uy_kset8DisdE7LSD4TNjEVvrKRTmG7a56sY'
  );

  // Invalid / injection rejection
  assert.strictEqual(extractPlaylistId('short'), null);
  assert.strictEqual(extractPlaylistId('PL12345;whoami'), null);
  assert.strictEqual(extractPlaylistId('https://evil.example.com/playlist?list=PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY'), null);
  assert.strictEqual(extractPlaylistId(''), null);
}

async function testValidationBeforeExecution() {
  _test.resetRuntimeForTests();
  let touched = false;
  _test.runtime.importYoutubei = async () => {
    touched = true;
    throw new Error('should not be reached');
  };
  _test.runtime.execFile = async () => {
    touched = true;
    throw new Error('should not be reached');
  };

  await assert.rejects(() => getYtMusicSongUrl('bad;id'), (e) => e.code === 'YTMUSIC_INVALID_VIDEO_ID');
  await assert.rejects(() => getYtMusicLyric('$(calc)'), (e) => e.code === 'YTMUSIC_INVALID_VIDEO_ID');
  await assert.rejects(() => getYtMusicPlaylist('bad;list'), (e) => e.code === 'YTMUSIC_INVALID_PLAYLIST_ID');
  assert.strictEqual(touched, false, 'invalid IDs must fail before touching youtubei or yt-dlp');
}

async function testMapYtMusicTrackShapes() {
  // 1. MusicResponsiveListItem
  const responsive = mapYtMusicTrack({
    type: 'MusicResponsiveListItem',
    id: 'qHpE45b4INk',
    item_type: 'song',
    title: 'Nơi Này Có Anh',
    artists: [{ name: 'Sơn Tùng M-TP', channel_id: 'UC3muIvzjhubNpJ4Pn_0kCQw' }],
    album: { id: 'MPREb_wu5shzfVUs3', name: 'Nơi Này Có Anh' },
    duration: { text: '4:21', seconds: 261 },
    thumbnail: {
      type: 'MusicThumbnail',
      contents: [
        { url: 'https://example.com/small.jpg', width: 60, height: 60 },
        { url: 'https://example.com/large.jpg', width: 544, height: 544 },
      ],
    },
  });
  assert.deepStrictEqual(responsive, {
    id: 'qHpE45b4INk',
    provider: 'ytmusic',
    source: 'ytmusic',
    providerSongId: 'qHpE45b4INk',
    name: 'Nơi Này Có Anh',
    title: 'Nơi Này Có Anh',
    artist: 'Sơn Tùng M-TP',
    artists: [{ id: 'UC3muIvzjhubNpJ4Pn_0kCQw', name: 'Sơn Tùng M-TP' }],
    album: 'Nơi Này Có Anh',
    albumId: 'MPREb_wu5shzfVUs3',
    cover: 'https://example.com/large.jpg',
    picUrl: 'https://example.com/large.jpg',
    duration: 261000,
    dt: 261000,
    playable: true,
    url: 'https://music.youtube.com/watch?v=qHpE45b4INk',
  });

  // 2. MusicTwoRowItem
  const twoRow = mapYtMusicTrack({
    type: 'MusicTwoRowItem',
    id: 'tzCUaUrEY54',
    item_type: 'video',
    title: { text: 'Bế Em Qua Thềm' },
    author: { name: 'Machiot Official', channel_id: 'UCwbFud4xEgkIS_KAOYjIuXw' },
    subtitle: { text: 'Machiot Official • 3:45' },
    thumbnail: [
      { url: 'https://example.com/400.jpg', width: 400, height: 225 },
      { url: 'https://example.com/800.jpg', width: 800, height: 450 },
    ],
  });
  assert.strictEqual(twoRow.id, 'tzCUaUrEY54');
  assert.strictEqual(twoRow.name, 'Bế Em Qua Thềm');
  assert.strictEqual(twoRow.artist, 'Machiot Official');
  assert.strictEqual(twoRow.cover, 'https://example.com/800.jpg');

  // 3. PlaylistPanelVideo
  const panelVideo = mapYtMusicTrack({
    type: 'PlaylistPanelVideo',
    video_id: 'abc12345678',
    title: { text: 'Panel Track' },
    artists: [{ name: 'Artist A', channel_id: 'UC1' }],
    album: { id: 'MPRE1', name: 'Album A' },
    duration: { text: '3:00', seconds: 180 },
    thumbnail: [{ url: 'https://example.com/panel.jpg', width: 300, height: 300 }],
  });
  assert.strictEqual(panelVideo.id, 'abc12345678');
  assert.strictEqual(panelVideo.duration, 180000);
  assert.strictEqual(panelVideo.album, 'Album A');

  // 4. Video / CompactVideo with flex_columns fallback
  const compact = mapYtMusicTrack({
    type: 'CompactVideo',
    id: 'xyz98765432',
    flex_columns: [
      { title: { text: 'Flex Track', endpoint: { payload: { videoId: 'xyz98765432' } } } },
      {
        title: {
          text: 'Nghệ Sĩ X • Album Y • 5:10',
          runs: [
            {
              text: 'Nghệ Sĩ X',
              endpoint: {
                payload: {
                  browseId: 'UCartistX',
                  browseEndpointContextSupportedConfigs: {
                    browseEndpointContextMusicConfig: { pageType: 'MUSIC_PAGE_TYPE_ARTIST' },
                  },
                },
              },
            },
            { text: ' • ' },
            {
              text: 'Album Y',
              endpoint: {
                payload: {
                  browseId: 'MPREalbumY',
                  browseEndpointContextSupportedConfigs: {
                    browseEndpointContextMusicConfig: { pageType: 'MUSIC_PAGE_TYPE_ALBUM' },
                  },
                },
              },
            },
            { text: ' • ' },
            { text: '5:10' },
          ],
        },
      },
    ],
    thumbnails: [{ url: 'https://example.com/compact.jpg', width: 320, height: 180 }],
  });
  assert.strictEqual(compact.name, 'Flex Track');
  assert.strictEqual(compact.artist, 'Nghệ Sĩ X');
  assert.strictEqual(compact.album, 'Album Y');
  assert.strictEqual(compact.albumId, 'MPREalbumY');
  assert.strictEqual(compact.duration, 310000);

  // 5. Message / non-track items return null
  assert.strictEqual(mapYtMusicTrack({ type: 'Message' }), null);
  assert.strictEqual(mapYtMusicTrack({ type: 'MusicResponsiveListItem', item_type: 'playlist', id: 'PL1234567890' }), null);
  assert.strictEqual(mapYtMusicTrack(null), null);
}

async function testInnertubeAutoRecovery() {
  _test.resetRuntimeForTests();
  let attempts = 0;
  _test.runtime.importYoutubei = async () => ({
    Log: { Level: { NONE: 0 }, setLevel: () => {} },
    Innertube: {
      create: async () => {
        attempts += 1;
        if (attempts === 1) throw new Error('transient create failure');
        return { ok: true };
      },
    },
  });

  const yt = await _test.getInnertube();
  assert.strictEqual(yt.ok, true);
  assert.strictEqual(attempts, 2);
}

async function testProbeStreamUrlBehavior() {
  _test.resetRuntimeForTests();
  let capturedHeaders = null;
  _test.runtime.fetch = async (url, opts) => {
    capturedHeaders = opts && opts.headers;
    assert.strictEqual(url, 'https://cdn.example.com/audio.m4a');
    return {
      status: 206,
      ok: true,
      body: {
        getReader: () => {
          let readOnce = false;
          return {
            read: async () => {
              if (!readOnce) {
                readOnce = true;
                return { done: false, value: Uint8Array.from([1, 2, 3, 4]) };
              }
              return { done: true, value: undefined };
            },
            cancel: async () => {},
          };
        },
      },
    };
  };

  const okProbe = await _test.probeStreamUrl('https://cdn.example.com/audio.m4a');
  assert.strictEqual(okProbe.ok, true);
  assert.strictEqual(okProbe.status, 206);
  assert.strictEqual(okProbe.bytesRead, 4);
  assert.strictEqual(capturedHeaders.Range, 'bytes=0-', 'probe must use open-ended Range: bytes=0- like Chromium audio');

  _test.runtime.fetch = async () => ({
    status: 403,
    ok: false,
    body: { cancel: async () => {} },
  });
  const forbiddenProbe = await _test.probeStreamUrl('https://cdn.example.com/forbidden.m4a');
  assert.strictEqual(forbiddenProbe.ok, false);
  assert.strictEqual(forbiddenProbe.status, 403);
}

async function testStreamCacheAndYtDlpFallbacks() {
  // Case A: yt-dlp primary succeeds + probe 206 (Range: bytes=0-) -> cache hit on 2nd call
  _test.resetRuntimeForTests();
  let execCalls = 0;
  let probeCalls = 0;
  let infoCalls = 0;

  _test.setInnertubePromise(
    Promise.resolve({
      session: { player: {} },
      getBasicInfo: async () => {
        infoCalls += 1;
        throw new Error('should not need youtubei when yt-dlp succeeds');
      },
      getInfo: async () => {
        throw new Error('should not need getInfo');
      },
    })
  );

  _test.runtime.resolveYtDlpBinary = async () => 'C:\\mock\\yt-dlp.exe';
  let capturedCall = null;
  _test.runtime.execFile = async (bin, args, opts) => {
    execCalls += 1;
    capturedCall = { bin, args, opts };
    return {
      stdout: 'https://rr1.googlevideo.com/videoplayback?mime=audio%2Fwebm&itag=251\n',
      stderr: '',
    };
  };
  _test.runtime.fetch = async (url, opts) => {
    probeCalls += 1;
    assert.strictEqual(opts.headers.Range, 'bytes=0-');
    assert.strictEqual(url, 'https://rr1.googlevideo.com/videoplayback?mime=audio%2Fwebm&itag=251');
    return { status: 206, ok: true, body: { cancel: async () => {} } };
  };

  const first = await getYtMusicSongUrl('qHpE45b4INk');
  assert.strictEqual(first.engine, 'yt-dlp');
  assert.strictEqual(first.source, 'ytmusic');
  assert.strictEqual(first.mimeType, 'audio/webm');
  assert.strictEqual(first.url, 'https://rr1.googlevideo.com/videoplayback?mime=audio%2Fwebm&itag=251');
  assert.strictEqual(execCalls, 1);
  assert.strictEqual(probeCalls, 1);
  assert.strictEqual(infoCalls, 0);
  assert.strictEqual(capturedCall.bin, 'C:\\mock\\yt-dlp.exe');
  assert(capturedCall.args.includes('--no-playlist'));
  assert(capturedCall.args.includes('--no-cache-dir'));
  assert(capturedCall.args.includes('-g'));
  assert.strictEqual(
    capturedCall.args[capturedCall.args.length - 1],
    'https://www.youtube.com/watch?v=qHpE45b4INk'
  );
  assert.strictEqual(capturedCall.opts.shell, undefined, 'must never use shell option');

  const second = await getYtMusicSongUrl('https://music.youtube.com/watch?v=qHpE45b4INk');
  assert.strictEqual(second.url, 'https://rr1.googlevideo.com/videoplayback?mime=audio%2Fwebm&itag=251');
  assert.strictEqual(execCalls, 1, 'cache hit must skip yt-dlp');
  assert.strictEqual(probeCalls, 1, 'cache hit must skip probe');
  assert.strictEqual(infoCalls, 0);

  // Case B: yt-dlp stream returns 403 on Range: bytes=0- -> automatic fallback to youtubei passing open-Range probe
  _test.resetRuntimeForTests();
  _test.runtime.resolveYtDlpBinary = async () => 'C:\\mock\\yt-dlp.exe';
  _test.runtime.execFile = async () => ({
    stdout: 'https://cdn.example.com/ytdlp-403.m4a\n',
    stderr: '',
  });
  _test.setInnertubePromise(
    Promise.resolve({
      session: { player: {} },
      getBasicInfo: async () => ({
        basic_info: { duration: 200 },
        chooseFormat: () => ({
          url: 'https://cdn.example.com/youtubei-ok.m4a',
          mime_type: 'audio/mp4; codecs="mp4a.40.2"',
          bitrate: 129000,
          approx_duration_ms: 200000,
        }),
      }),
    })
  );
  _test.runtime.fetch = async (url, opts) => {
    assert.strictEqual(opts.headers.Range, 'bytes=0-');
    if (String(url).includes('ytdlp-403')) {
      return { status: 403, ok: false, body: { cancel: async () => {} } };
    }
    return { status: 206, ok: true, body: { cancel: async () => {} } };
  };

  const fallbackRes = await getYtMusicSongUrl('dQw4w9WgXcQ');
  assert.strictEqual(fallbackRes.engine, 'youtubei');
  assert.strictEqual(fallbackRes.source, 'ytmusic');
  assert.strictEqual(fallbackRes.url, 'https://cdn.example.com/youtubei-ok.m4a');
}

async function testLiveIntegration() {
  _test.resetRuntimeForTests();

  console.log('[Live] Searching "Son Tung M-TP"...');
  const searchRes = await searchYtMusic('Son Tung M-TP', { type: 'song', limit: 5 });
  assert(Array.isArray(searchRes.songs) && searchRes.songs.length > 0, 'live search should return songs');
  const sampleSong = searchRes.songs[0];
  assert(extractVideoId(sampleSong.id), 'live song id must be valid 11-char ID');
  assert.strictEqual(sampleSong.provider, 'ytmusic');
  assert(sampleSong.name && sampleSong.artist, 'live song must have name and artist');

  console.log('[Live] Fetching getYtMusicHome()...');
  const home = await getYtMusicHome({ limit: 8 });
  assert(Array.isArray(home.dailySongs) && home.dailySongs.length > 0, 'home.dailySongs must be non-empty');
  assert(Array.isArray(home.playlists) && home.playlists.length > 0, 'home.playlists must be non-empty');
  assert(Array.isArray(home.charts) && home.charts.length > 0, 'home.charts must be non-empty');

  console.log('[Live] Fetching lyrics for', sampleSong.id, '...');
  const lyric = await getYtMusicLyric(sampleSong.id);
  assert.strictEqual(lyric.source, 'ytmusic');
  assert.strictEqual(lyric.synced, false);
  assert.strictEqual(typeof lyric.plainLyrics, 'string');

  console.log('[Live] Fetching playlist...');
  const pl = await getYtMusicPlaylist('PLL6O4RnjOZCVbxKNDznzuBYtI9cQfFmkY', { limit: 5 });
  assert.strictEqual(pl.playlist.provider, 'ytmusic');
  assert(pl.tracks.length > 0, 'playlist tracks must be non-empty');

  console.log('[Live] Fetching album...');
  const alb = await getYtMusicAlbum('MPREb_wu5shzfVUs3', { limit: 10 });
  assert.strictEqual(alb.album.provider, 'ytmusic');
  assert.strictEqual(alb.album.id, 'MPREb_wu5shzfVUs3');
  assert(alb.album.name && alb.album.artist, 'live album must have name and artist');
  assert(Array.isArray(alb.songs) && alb.songs.length > 0, 'live album songs must be non-empty');
  assert.strictEqual(alb.songs[0].artist, alb.album.artist);

  console.log('[Live] Searching podcasts...');
  const pods = await searchYtMusicPodcasts('podcast', 5);
  assert(Array.isArray(pods.items) && pods.items.length > 0, 'podcast search should return items');
  const hotPods = await getYtMusicHotPodcasts(5);
  assert(Array.isArray(hotPods.items) && hotPods.items.length > 0, 'hot podcasts should return items');

  console.log('[Live] Resolving playable stream URL for', sampleSong.id, '...');
  const stream = await getYtMusicSongUrl(sampleSong.id);
  assert(stream && stream.url && /^https?:\/\//.test(stream.url), 'resolved stream URL must be HTTP(S)');
  assert(['youtubei', 'yt-dlp'].includes(stream.engine), 'engine must be youtubei or yt-dlp');
  console.log('[Live] Resolved stream via engine:', stream.engine, 'mime:', stream.mimeType);

  const probeResp = await fetch(stream.url, {
    method: 'GET',
    headers: {
      Range: 'bytes=0-',
      'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
    },
  });
  assert(
    probeResp.status === 200 || probeResp.status === 206,
    `expected HTTP 200/206 from open Range bytes=0- stream URL, got ${probeResp.status}`
  );
  const reader = probeResp.body.getReader();
  let byteLength = 0;
  while (byteLength < 16384) {
    const chunk = await reader.read();
    if (chunk.done) break;
    byteLength += chunk.value ? chunk.value.byteLength : 0;
  }
  await reader.cancel().catch(() => {});
  assert(byteLength >= 4096, `expected >= 4096 audio bytes, got ${byteLength}`);
  console.log('[Live] Verified open-Range HTTP', probeResp.status, 'with', byteLength, 'bytes!');
}

async function testGetYtMusicAlbum() {
  _test.resetRuntimeForTests();
  assert.strictEqual(extractAlbumId('MPREb_wu5shzfVUs3'), 'MPREb_wu5shzfVUs3');
  assert.strictEqual(
    extractAlbumId('https://music.youtube.com/browse/MPREb_wu5shzfVUs3'),
    'MPREb_wu5shzfVUs3'
  );
  assert.strictEqual(extractAlbumId('bad;album'), null);
  assert.strictEqual(extractAlbumId('https://evil.example.com/browse/MPREb_wu5shzfVUs3'), null);

  await assert.rejects(() => getYtMusicAlbum('bad;album'), (e) => e.code === 'YTMUSIC_INVALID_ALBUM_ID');

  // Case A: yt.music.getAlbum succeeds
  _test.setInnertubePromise(
    Promise.resolve({
      music: {
        getAlbum: async (id) => ({
          header: {
            title: { text: 'Test Album' },
            author: { name: 'Test Artist' },
            thumbnails: [{ url: 'https://example.com/alb.jpg', width: 544, height: 544 }],
          },
          contents: [
            {
              type: 'MusicResponsiveListItem',
              id: 'qHpE45b4INk',
              title: 'Track One',
              duration: { seconds: 210 },
            },
          ],
        }),
      },
    })
  );
  const res = await getYtMusicAlbum('MPREb_wu5shzfVUs3');
  assert.deepStrictEqual(res.album, {
    id: 'MPREb_wu5shzfVUs3',
    provider: 'ytmusic',
    name: 'Test Album',
    cover: 'https://example.com/alb.jpg',
    artist: 'Test Artist',
  });
  assert.strictEqual(res.songs.length, 1);
  assert.strictEqual(res.songs[0].artist, 'Test Artist');
  assert.strictEqual(res.songs[0].album, 'Test Album');
  assert.strictEqual(res.songs[0].cover, 'https://i.ytimg.com/vi/qHpE45b4INk/hqdefault.jpg');

  // Case B: getAlbum throws -> fallback to getYtMusicPlaylist
  _test.resetRuntimeForTests();
  _test.setInnertubePromise(
    Promise.resolve({
      music: {
        getAlbum: async () => {
          throw new Error('not an album browseId');
        },
        getPlaylist: async () => ({
          header: {
            title: { text: 'Fallback Playlist Album' },
            author: { name: 'Playlist Creator' },
            thumbnail: { contents: [{ url: 'https://example.com/pl.jpg', width: 544, height: 544 }] },
          },
          items: [
            {
              type: 'MusicResponsiveListItem',
              id: 'dQw4w9WgXcQ',
              title: 'Fallback Song',
              artists: [{ name: 'Fallback Artist' }],
            },
          ],
        }),
      },
    })
  );
  const fb = await getYtMusicAlbum('OLAK5uy_kset8DisdE7LSD4TNjEVvrKRTmG7a56sY');
  assert.strictEqual(fb.album.provider, 'ytmusic');
  assert.strictEqual(fb.album.name, 'Fallback Playlist Album');
  assert.strictEqual(fb.album.artist, 'Playlist Creator');
  assert.strictEqual(fb.songs.length, 1);
  assert.strictEqual(fb.songs[0].id, 'dQw4w9WgXcQ');
}

async function testEnsureYtDlpBinaryHardening() {
  _test.resetRuntimeForTests();
  const savedEnv = {
    MINERADIO_YTDLP_CACHE_DIR: process.env.MINERADIO_YTDLP_CACHE_DIR,
    MINERADIO_USER_DATA_DIR: process.env.MINERADIO_USER_DATA_DIR,
    LOCALAPPDATA: process.env.LOCALAPPDATA,
    APPDATA: process.env.APPDATA,
  };
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'mineradio-ytdlp-test-'));

  try {
    // 1. Cache dir resolution priority
    delete process.env.MINERADIO_YTDLP_CACHE_DIR;
    process.env.MINERADIO_USER_DATA_DIR = path.join(tempRoot, 'userdata');
    assert.strictEqual(
      _test.getDefaultYtDlpCacheDir(),
      path.join(path.resolve(process.env.MINERADIO_USER_DATA_DIR), 'bin')
    );
    delete process.env.MINERADIO_USER_DATA_DIR;
    process.env.LOCALAPPDATA = path.join(tempRoot, 'localappdata');
    assert.strictEqual(
      _test.getDefaultYtDlpCacheDir(),
      path.join(path.resolve(process.env.LOCALAPPDATA), 'Mineradio', 'bin')
    );

    const cacheDir = path.join(tempRoot, 'cache-bin');
    process.env.MINERADIO_YTDLP_CACHE_DIR = cacheDir;
    assert.strictEqual(_test.getDefaultYtDlpCacheDir(), path.resolve(cacheDir));

    // Magic-byte validator unit checks for win32 & POSIX
    const validWinBuf = Buffer.alloc(1024 * 1024 + 16, 0x90);
    validWinBuf[0] = 0x4d; // M
    validWinBuf[1] = 0x5a; // Z
    assert.strictEqual(_test.isValidYtDlpBinaryBuffer(validWinBuf, 'win32'), true);
    assert.strictEqual(_test.isValidYtDlpBinaryBuffer(Buffer.alloc(1024 * 1024 + 16, 0x00), 'win32'), false);
    assert.strictEqual(_test.isValidYtDlpBinaryBuffer(validWinBuf.subarray(0, 1024), 'win32'), false);

    const validElfBuf = Buffer.alloc(1024 * 1024 + 16, 0x00);
    validElfBuf[0] = 0x7f; validElfBuf[1] = 0x45; validElfBuf[2] = 0x4c; validElfBuf[3] = 0x46;
    assert.strictEqual(_test.isValidYtDlpBinaryBuffer(validElfBuf, 'linux'), true);
    const validShebangBuf = Buffer.alloc(1024 * 1024 + 16, 0x20);
    validShebangBuf[0] = 0x23; validShebangBuf[1] = 0x21;
    assert.strictEqual(_test.isValidYtDlpBinaryBuffer(validShebangBuf, 'linux'), true);

    const exeName = process.platform === 'win32' ? 'yt-dlp.exe' : 'yt-dlp';
    const targetPath = path.join(cacheDir, exeName);
    const validPayload = process.platform === 'win32' ? validWinBuf : validElfBuf;
    const validSha = crypto.createHash('sha256').update(validPayload).digest('hex');

    // 2. Reject < 1MB binary
    _test.runtime.fetch = async (url, opts) => {
      assert(opts && opts.signal instanceof AbortSignal, 'must pass AbortSignal to fetch');
      return { ok: true, status: 200, arrayBuffer: async () => Buffer.from('MZtiny').buffer };
    };
    await assert.rejects(() => ensureYtDlpBinary(), (e) => e.code === 'YTDLP_DOWNLOAD_FAILED');

    // 3. Reject wrong magic bytes even when >= 1MB
    _test.runtime.fetch = async () => ({
      ok: true,
      status: 200,
      arrayBuffer: async () => Buffer.alloc(1024 * 1024 + 32, 0x41).buffer,
    });
    await assert.rejects(() => ensureYtDlpBinary(), (e) => e.code === 'YTDLP_DOWNLOAD_FAILED');

    // 4. Fail closed when SHA2-256SUMS is unavailable
    _test.runtime.fetch = async (url) => {
      if (String(url).endsWith('SHA2-256SUMS')) {
        return { ok: false, status: 503, text: async () => '' };
      }
      return { ok: true, status: 200, arrayBuffer: async () => validPayload.buffer.slice(validPayload.byteOffset, validPayload.byteOffset + validPayload.byteLength) };
    };
    await assert.rejects(() => ensureYtDlpBinary(), (e) => e.code === 'YTDLP_CHECKSUM_UNAVAILABLE');

    // 5. Reject SHA2-256SUMS mismatch
    _test.runtime.fetch = async (url) => {
      if (String(url).endsWith('SHA2-256SUMS')) {
        return { ok: true, status: 200, text: async () => `${'0'.repeat(64)}  ${exeName}\n` };
      }
      return { ok: true, status: 200, arrayBuffer: async () => validPayload.buffer.slice(validPayload.byteOffset, validPayload.byteOffset + validPayload.byteLength) };
    };
    await assert.rejects(() => ensureYtDlpBinary(), (e) => e.code === 'YTDLP_CHECKSUM_MISMATCH');

    // 6. Replace corrupted pre-existing file & succeed when SHA2-256SUMS matches (and write .sha256 sidecar)
    fs.mkdirSync(cacheDir, { recursive: true });
    fs.writeFileSync(targetPath, Buffer.from('corrupt-small-file'));
    let downloadFetchCount = 0;
    _test.runtime.fetch = async (url) => {
      if (String(url).endsWith('SHA2-256SUMS')) {
        return { ok: true, status: 200, text: async () => `${validSha}  ${exeName}\n` };
      }
      downloadFetchCount += 1;
      return { ok: true, status: 200, arrayBuffer: async () => validPayload.buffer.slice(validPayload.byteOffset, validPayload.byteOffset + validPayload.byteLength) };
    };
    const resolvedPath = await ensureYtDlpBinary();
    assert.strictEqual(resolvedPath, targetPath);
    assert.strictEqual(downloadFetchCount, 1);
    assert.strictEqual(fs.existsSync(`${resolvedPath}.sha256`), true);
    assert.strictEqual(_test.isValidExistingYtDlpFile(resolvedPath), true);

    // 7. Second call reuses valid cached binary without fetching again
    const reusedPath = await ensureYtDlpBinary();
    assert.strictEqual(reusedPath, targetPath);
    assert.strictEqual(downloadFetchCount, 1);

    // 8. Tampered .sha256 sidecar invalidates existing cached binary
    fs.writeFileSync(`${resolvedPath}.sha256`, `${'f'.repeat(64)}\n`, 'utf8');
    assert.strictEqual(_test.isValidExistingYtDlpFile(resolvedPath), false);
  } finally {
    for (const [k, v] of Object.entries(savedEnv)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
    try { fs.rmSync(tempRoot, { recursive: true, force: true }); } catch (_) {}
  }
}

async function run() {
  const tests = [
    ['extractVideoId', testExtractVideoId],
    ['extractPlaylistId', testExtractPlaylistId],
    ['validationBeforeExecution', testValidationBeforeExecution],
    ['mapYtMusicTrackShapes', testMapYtMusicTrackShapes],
    ['innertubeAutoRecovery', testInnertubeAutoRecovery],
    ['probeStreamUrlBehavior', testProbeStreamUrlBehavior],
    ['streamCacheAndYtDlpFallbacks', testStreamCacheAndYtDlpFallbacks],
    ['getYtMusicAlbum', testGetYtMusicAlbum],
    ['ensureYtDlpBinaryHardening', testEnsureYtDlpBinaryHardening],
    ['liveIntegration', testLiveIntegration],
  ];

  for (const [name, fn] of tests) {
    if (name === 'liveIntegration' && process.env.MINERADIO_SKIP_LIVE_TESTS === '1') {
      console.log('SKIP: liveIntegration (MINERADIO_SKIP_LIVE_TESTS=1)');
      continue;
    }
    await fn();
    console.log(`PASS: ${name}`);
  }
  console.log('ALL TESTS PASSED');
}

run().catch((err) => {
  console.error('TEST FAILED:', err);
  process.exit(1);
});
