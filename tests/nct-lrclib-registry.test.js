'use strict';

const assert = require('assert');
const https = require('https');
const { EventEmitter } = require('events');

const nct = require('../nct-api');
const lrclib = require('../lrclib-api');
const registry = require('../providers-registry');

function rc4EncryptHex(plainText, key = 'Lyr1cjust4nct') {
  const plainBytes = Buffer.from(plainText, 'utf8');
  const keyBytes = Buffer.from(key, 'utf8');
  const sBox = new Uint8Array(256);
  for (let i = 0; i < 256; i++) sBox[i] = i;
  let j = 0;
  for (let i = 0; i < 256; i++) {
    j = (j + sBox[i] + keyBytes[i % keyBytes.length]) & 0xff;
    const tmp = sBox[i];
    sBox[i] = sBox[j];
    sBox[j] = tmp;
  }
  const out = Buffer.allocUnsafe(plainBytes.length);
  let i = 0;
  j = 0;
  for (let k = 0; k < plainBytes.length; k++) {
    i = (i + 1) & 0xff;
    j = (j + sBox[i]) & 0xff;
    const tmp = sBox[i];
    sBox[i] = sBox[j];
    sBox[j] = tmp;
    out[k] = plainBytes[k] ^ sBox[(sBox[i] + sBox[j]) & 0xff];
  }
  return out.toString('hex').toUpperCase();
}

function withHttpsMock(handler, task) {
  const original = https.request;
  https.request = function mockedHttpsRequest(targetUrl, options, callback) {
    if (typeof options === 'function') {
      callback = options;
      options = {};
    }
    const req = new EventEmitter();
    const chunks = [];
    req.write = (chunk) => chunks.push(Buffer.from(String(chunk)));
    req.destroy = (err) => process.nextTick(() => req.emit('error', err || new Error('destroyed')));
    req.end = () => {
      Promise.resolve(handler({
        url: String(targetUrl),
        options: options || {},
        body: Buffer.concat(chunks).toString('utf8'),
      }))
        .then((res) => {
          res = res || {};
          const response = new EventEmitter();
          response.statusCode = Number(res.statusCode || 200);
          response.headers = res.headers || {};
          callback(response);
          process.nextTick(() => {
            if (res.body != null) {
              response.emit('data', Buffer.from(typeof res.body === 'string' ? res.body : JSON.stringify(res.body)));
            }
            response.emit('end');
          });
        })
        .catch((err) => req.emit('error', err));
    };
    return req;
  };
  return Promise.resolve().then(task).finally(() => {
    https.request = original;
  });
}

async function runUnitTests() {
  console.log('[Unit] 1. RC4 LRC decryption & passthrough...');
  const sampleRawLrc = '[00:04.66]\r\n[00:19.85]Bóng ai đó nhẹ nhàng\r\n[00:20.42]\r\n[00:20.65]vụt qua nơi đây\r\n[00:21.28]\r\n';
  const encryptedHex = rc4EncryptHex(sampleRawLrc);
  const decrypted = nct.decryptNctLrcHex(encryptedHex);
  assert.strictEqual(decrypted, '[00:19.85]Bóng ai đó nhẹ nhàng\n[00:20.65]vụt qua nơi đây');

  const plainPassthrough = '[00:01.00]Hello\n[00:02.00]World';
  assert.strictEqual(nct.decryptNctLrcHex(plainPassthrough), plainPassthrough);
  assert.strictEqual(nct.decryptNctLrcHex('not-valid-hex!'), 'not-valid-hex!');
  assert.strictEqual(nct.decryptNctLrcHex('ABC'), 'ABC');

  console.log('[Unit] 2. NCT playlist key extraction & VIP stream handling...');
  assert.strictEqual(
    nct.extractNctPlaylistKey('https://www.nhaccuatui.com/playlist/top-100-pop-usuk.zE23R7bc8e9X.html'),
    'zE23R7bc8e9X'
  );
  assert.strictEqual(
    nct.extractNctPlaylistKey('https://www.nhaccuatui.com/album/sky-tour.AbCd1234EfGh.html?st=1'),
    'AbCd1234EfGh'
  );
  assert.strictEqual(
    nct.extractNctPlaylistKey('https://www.nhaccuatui.com/playlist/zE23R7bc8e9X'),
    'zE23R7bc8e9X'
  );
  assert.strictEqual(nct.extractNctPlaylistKey('zE23R7bc8e9X'), 'zE23R7bc8e9X');

  await withHttpsMock(({ url }) => {
    assert(url.includes('/api/v1/song/detail/vipSong123'));
    return {
      body: {
        data: {
          key: 'vipSong123',
          duration: 210,
          streamURL: [
            { stream: 'https://vip.nct.vn/128.mp3', onlyVIP: true, type: '128', status: 1 },
            { stream: 'https://vip.nct.vn/320.mp3', onlyVIP: true, type: '320', status: 1 },
          ],
        },
      },
    };
  }, async () => {
    const vipRes = await nct.getNctSongUrl('vipSong123');
    assert.strictEqual(vipRes.vipOnly, true);
    assert.strictEqual(vipRes.reason, 'vip_required');
    assert.strictEqual(vipRes.url, '');
  });

  await withHttpsMock(() => ({
    body: {
      data: {
        key: 'freeSong123',
        duration: 245,
        streamURL: [
          { stream: 'https://free.nct.vn/128.mp3', onlyVIP: false, type: '128', status: 1 },
          { stream: 'https://free.nct.vn/320.mp3', onlyVIP: false, type: '320', status: 1 },
          { stream: 'https://vip.nct.vn/lossless.flac', onlyVIP: true, type: 'lossless', status: 1 },
        ],
      },
    },
  }), async () => {
    const hq = await nct.getNctSongUrl('freeSong123', { quality: 'exhigh' });
    assert.strictEqual(hq.vipOnly, false);
    assert.strictEqual(hq.url, 'https://free.nct.vn/320.mp3');
    assert.strictEqual(hq.bitrate, 320000);
    assert.strictEqual(hq.quality, 'exhigh');

    const std = await nct.getNctSongUrl('freeSong123', { quality: 'standard' });
    assert.strictEqual(std.url, 'https://free.nct.vn/128.mp3');
    assert.strictEqual(std.bitrate, 128000);
    assert.strictEqual(std.quality, 'standard');
  });

  console.log('[Unit] 3. LRCLIB title/artist cleaning & /api/search fallback...');
  assert.strictEqual(
    lrclib.cleanTrackTitleForLyrics('Hãy Trao Cho Anh (Official MV) [Lyrics] | Sơn Tùng M-TP'),
    'Hãy Trao Cho Anh'
  );
  assert.strictEqual(
    lrclib.cleanTrackTitleForLyrics('Blinding Lights (Official Audio) (Visualizer)'),
    'Blinding Lights'
  );
  assert.strictEqual(
    lrclib.cleanTrackTitleForLyrics('See You Again (feat. Charlie Puth) (Official Video)'),
    'See You Again'
  );
  assert.strictEqual(
    lrclib.cleanTrackTitleForLyrics('Shape of You (Live) - Topic'),
    'Shape of You'
  );
  assert.strictEqual(
    lrclib.cleanArtistNameForLyrics('Sơn Tùng M-TP - Topic'),
    'Sơn Tùng M-TP'
  );
  assert.strictEqual(
    lrclib.cleanArtistNameForLyrics('Sơn Tùng M-TP, Snoop Dogg'),
    'Sơn Tùng M-TP'
  );

  lrclib.clearLrclibCache();
  let lrclibCalls = 0;
  await withHttpsMock(({ url, options }) => {
    lrclibCalls += 1;
    assert.strictEqual(options.headers['User-Agent'], 'Mineradio/2.3.0 (https://github.com/mineradio-vn)');
    if (url.includes('/api/get')) {
      return { statusCode: 404, body: { message: 'Not found' } };
    }
    return {
      statusCode: 200,
      body: [
        {
          id: 1,
          trackName: 'Lạc Trôi',
          artistName: 'Sơn Tùng M-TP',
          duration: 233,
          syncedLyrics: '',
          plainLyrics: 'Người theo hương hoa mây mù giăng lối',
        },
        {
          id: 2,
          trackName: 'Lạc Trôi',
          artistName: 'Sơn Tùng M-TP',
          duration: 234,
          syncedLyrics: '[00:15.00]Người theo hương hoa mây mù giăng lối',
          plainLyrics: 'Người theo hương hoa mây mù giăng lối',
        },
      ],
    };
  }, async () => {
    const res1 = await lrclib.fetchLrclibLyrics({
      name: 'Lạc Trôi (Official Video)',
      artist: 'Sơn Tùng M-TP - Topic',
      durationSec: 235,
    });
    assert.strictEqual(res1.synced, true);
    assert(res1.lrc.includes('[00:15.00]'));
    assert.strictEqual(res1.source, 'lrclib');

    // Second identical call should hit in-memory LRU cache
    const callsBeforeCache = lrclibCalls;
    const res2 = await lrclib.fetchLrclibLyrics({
      name: 'Lạc Trôi',
      artist: 'Sơn Tùng M-TP',
      durationSec: 235,
    });
    assert.strictEqual(res2.lrc, res1.lrc);
    assert.strictEqual(lrclibCalls, callsBeforeCache, 'LRCLIB LRU cache must prevent duplicate HTTP call');
  });

  console.log('[Unit] 4. scoreTrackMatch (diacritics + unwanted edit penalties)...');
  const target = { name: 'Hãy Trao Cho Anh', artist: 'Sơn Tùng M-TP', duration: 245000 };
  const exactCand = { name: 'Hay Trao Cho Anh', artist: 'Son Tung M-TP', duration: 246000 };
  const bad8dCand = { name: 'Hãy Trao Cho Anh (8D Audio)', artist: 'Sơn Tùng M-TP', duration: 245000 };
  const badSlowedCand = { name: 'Hãy Trao Cho Anh (Slowed + Reverb)', artist: 'Sơn Tùng M-TP', duration: 290000 };
  const badCoverCand = { name: 'Hãy Trao Cho Anh (Cover)', artist: 'Random Singer', duration: 245000 };

  const exactScore = registry.scoreTrackMatch(target, exactCand);
  const bad8dScore = registry.scoreTrackMatch(target, bad8dCand);
  const badSlowedScore = registry.scoreTrackMatch(target, badSlowedCand);
  const badCoverScore = registry.scoreTrackMatch(target, badCoverCand);

  assert(exactScore >= 90, `Expected exactScore >= 90, got ${exactScore}`);
  assert(bad8dScore < 50, `Expected 8D edit penalty score < 50, got ${bad8dScore}`);
  assert(badSlowedScore < 40, `Expected Slowed+Reverb penalty score < 40, got ${badSlowedScore}`);
  assert(badCoverScore < 40, `Expected Cover penalty score < 40, got ${badCoverScore}`);

  // When target explicitly requests a remix, remix must NOT be penalized
  const remixTarget = { name: 'Hãy Trao Cho Anh (Remix)', artist: 'Sơn Tùng M-TP', duration: 220000 };
  const remixCand = { name: 'Hãy Trao Cho Anh (Remix)', artist: 'Sơn Tùng M-TP', duration: 220000 };
  assert(registry.scoreTrackMatch(remixTarget, remixCand) >= 95);

  console.log('[Unit] 5. resolvePlayableFallback with mocked providers...');
  const mockProviders = {
    ytmusic: {
      async searchYtMusic() {
        return {
          songs: [
            { id: 'yt-8d', name: 'Hãy Trao Cho Anh (8D Audio)', artist: 'Sơn Tùng M-TP', duration: 245000 },
          ],
        };
      },
      async getYtMusicSongUrl() {
        throw new Error('Should not resolve penalized 8D track');
      },
    },
    soundcloud: {
      async searchSoundCloud() {
        return {
          songs: [
            { id: 'sc-exact', name: 'Hãy Trao Cho Anh', artist: 'Sơn Tùng M-TP', duration: 245000 },
          ],
        };
      },
      async getSoundCloudSongUrl(id) {
        return { url: `https://cdn.sc/${id}.mp3`, protocol: 'http', mimeType: 'audio/mpeg', source: 'soundcloud' };
      },
    },
    nct: {
      async searchNct() {
        throw new Error('Should not reach NCT when excluded or already resolved');
      },
    },
  };

  const fallbackRes = await registry.resolvePlayableFallback(
    { id: 'nct-vip-1', provider: 'nct', name: 'Hãy Trao Cho Anh', artist: 'Sơn Tùng M-TP', duration: 245000 },
    { providers: mockProviders }
  );
  assert.strictEqual(fallbackRes.fallbackProvider, 'soundcloud');
  assert.strictEqual(fallbackRes.url, 'https://cdn.sc/sc-exact.mp3');
  assert.strictEqual(fallbackRes.matchedSong.id, 'sc-exact');

  console.log('[Unit] 6. resolveUnifiedLyrics routing...');
  const lyricCalls = [];
  const lyricMocks = {
    lrclib: {
      async fetchLrclibLyrics() {
        lyricCalls.push('lrclib');
        return { lrc: '[00:10.00]Synced from LRCLIB', tlyric: '', klyric: '', plainLyrics: 'Synced from LRCLIB', synced: true, source: 'lrclib' };
      },
    },
    ytmusic: {
      async getYtMusicLyric() {
        lyricCalls.push('ytmusic');
        return { lrc: '', plainLyrics: 'Plain YT Music', synced: false, source: 'ytmusic' };
      },
    },
    nct: {
      async searchNct() {
        lyricCalls.push('nct-search');
        return { songs: [] };
      },
      async getNctLyric() {
        lyricCalls.push('nct-lyric');
        return { lrc: '[00:05.00]NCT LRC', plainLyrics: 'NCT Plain', synced: true, source: 'nct' };
      },
    },
  };

  const ytUnified = await registry.resolveUnifiedLyrics(
    { id: 'yt-1', provider: 'ytmusic', name: 'Blinding Lights', artist: 'The Weeknd', duration: 200000 },
    { providers: lyricMocks }
  );
  assert.strictEqual(ytUnified.source, 'lrclib');
  assert.strictEqual(ytUnified.synced, true);
  assert.deepStrictEqual(lyricCalls, ['lrclib']);

  console.log('[Unit] 7. importPublicPlaylistUrl routing...');
  const importDeps = {
    ytmusic: {
      async getYtMusicPlaylist(listId) {
        return {
          playlist: { id: listId, name: 'YT Playlist', cover: 'https://yt/img.jpg', creator: 'YTUser' },
          tracks: [{ id: 'vid1', name: 'Track YT', artist: 'Artist YT', duration: 180000 }],
        };
      },
    },
    soundcloud: {
      async getSoundCloudPlaylist(url) {
        return {
          playlist: { id: 'sc-set-1', name: 'SC Set', cover: 'https://sc/img.jpg', creator: 'SCUser' },
          tracks: [{ id: 'sc1', name: 'Track SC', artist: 'Artist SC', duration: 200000 }],
        };
      },
    },
    nct: {
      async getNctPlaylist(url) {
        return {
          playlist: { id: 'zE23R7bc8e9X', name: 'NCT List', cover: 'https://nct/img.jpg', creator: 'NCTUser' },
          tracks: [{ id: 'nct1', name: 'Track NCT', artist: 'Artist NCT', duration: 210000 }],
        };
      },
    },
  };

  const ytImport = await registry.importPublicPlaylistUrl('https://music.youtube.com/playlist?list=PL123456', importDeps);
  assert.strictEqual(ytImport.ok, true);
  assert.strictEqual(ytImport.provider, 'ytmusic');
  assert.strictEqual(ytImport.playlist.id, 'PL123456');
  assert.strictEqual(ytImport.tracks[0].provider, 'ytmusic');

  const scImport = await registry.importPublicPlaylistUrl('https://soundcloud.com/artist-name/sets/chill-mix', importDeps);
  assert.strictEqual(scImport.ok, true);
  assert.strictEqual(scImport.provider, 'soundcloud');
  assert.strictEqual(scImport.tracks[0].provider, 'soundcloud');

  const nctImport = await registry.importPublicPlaylistUrl('https://www.nhaccuatui.com/playlist/top-100.zE23R7bc8e9X.html', importDeps);
  assert.strictEqual(nctImport.ok, true);
  assert.strictEqual(nctImport.provider, 'nct');
  assert.strictEqual(nctImport.tracks[0].provider, 'nct');

  const badImport = await registry.importPublicPlaylistUrl('https://example.com/unknown', importDeps);
  assert.strictEqual(badImport.ok, false);
}

async function runLiveIntegrationTests() {
  console.log('[Live] 1. Real NCT search ("Hãy Trao Cho Anh")...');
  const searchRes = await nct.searchNct('Hãy Trao Cho Anh', 5, 0);
  assert(Array.isArray(searchRes.songs) && searchRes.songs.length > 0, 'Expected live NCT search results');
  assert(searchRes.total > 0, 'Expected live NCT search total > 0');
  const firstSong = searchRes.songs[0];
  assert.strictEqual(firstSong.provider, 'nct');
  assert(firstSong.id && firstSong.name, 'Expected valid mapped NCT song');
  console.log(`  -> Found: ${firstSong.name} - ${firstSong.artist} (key=${firstSong.id})`);

  console.log('[Live] 2. Real NCT song stream URL check...');
  const streamRes = await nct.getNctSongUrl(firstSong.id, { quality: 'exhigh' });
  assert.strictEqual(streamRes.source, 'nct');
  if (!streamRes.vipOnly) {
    assert(streamRes.url && streamRes.url.startsWith('http'), 'Expected valid NCT stream URL');
    console.log(`  -> Stream OK (${streamRes.quality}, ${streamRes.bitrate}bps)`);
  } else {
    assert.strictEqual(streamRes.reason, 'vip_required');
    console.log('  -> Stream marked VIP-only as expected');
  }

  console.log('[Live] 3. Real NCT RC4 LRC decryption...');
  const lyricRes = await nct.getNctLyric(firstSong.id);
  assert.strictEqual(lyricRes.source, 'nct');
  assert.strictEqual(lyricRes.synced, true, 'Expected synced LRC from live NCT track');
  assert(/\[\d{2}:\d{2}\.\d{2}\]/.test(lyricRes.lrc), 'Expected [mm:ss.xx] timestamps in decrypted LRC');
  console.log(`  -> Decrypted LRC lines: ${lyricRes.lrc.split('\n').length}`);

  console.log('[Live] 4. Real NCT charts & Top 100 & playlist...');
  const charts = await nct.getNctCharts();
  assert(Array.isArray(charts) && charts.length > 0, 'Expected live NCT charts');
  const chartDetail = await nct.getNctChartDetail(charts[0].key);
  assert(Array.isArray(chartDetail.tracks) && chartDetail.tracks.length > 0, 'Expected tracks in live NCT chart detail');

  const top100 = await nct.getNctTop100();
  assert(Array.isArray(top100) && top100.length > 0, 'Expected live NCT Top 100 groups');
  const samplePlaylistKey = top100[0].playlists[0].key;
  const playlistRes = await nct.getNctPlaylist(`https://www.nhaccuatui.com/playlist/sample.${samplePlaylistKey}.html`);
  assert.strictEqual(playlistRes.playlist.provider, 'nct');
  assert(Array.isArray(playlistRes.tracks) && playlistRes.tracks.length > 0, 'Expected tracks in live NCT Top 100 playlist');
  console.log(`  -> Charts: ${charts.length}, Top100 groups: ${top100.length}, Playlist "${playlistRes.playlist.name}" tracks: ${playlistRes.tracks.length}`);

  console.log('[Live] 5. Real LRCLIB synced lyrics lookup...');
  lrclib.clearLrclibCache();
  const lrclibRes = await lrclib.fetchLrclibLyrics({
    name: 'Blinding Lights (Official Audio)',
    artist: 'The Weeknd - Topic',
    durationSec: 200,
  });
  assert.strictEqual(lrclibRes.source, 'lrclib');
  assert.strictEqual(lrclibRes.synced, true, 'Expected synced LRC from LRCLIB');
  assert(/\[\d{2}:\d{2}\.\d{2}\]/.test(lrclibRes.lrc), 'Expected [mm:ss.xx] timestamps in LRCLIB LRC');
  console.log(`  -> LRCLIB synced lines: ${lrclibRes.lrc.split('\n').length}`);
}

async function main() {
  await runUnitTests();
  if (process.env.MINERADIO_SKIP_LIVE_TESTS === '1') {
    console.log('[SKIP] Live NCT/LRCLIB integration tests (MINERADIO_SKIP_LIVE_TESTS=1)');
  } else {
    await runLiveIntegrationTests();
  }
  console.log('ALL TESTS PASSED');
}

main().catch((err) => {
  console.error('TEST FAILED:', err);
  process.exit(1);
});
