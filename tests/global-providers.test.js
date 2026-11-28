'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');

const audius = require('../audius-api');
const deezer = require('../deezer-api');
const jiosaavn = require('../jiosaavn-api');
const radio = require('../radiobrowser-api');

function jsonResponse(body, status = 200, extraHeaders = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json', ...extraHeaders },
  });
}

async function withMockFetch(handler, fn) {
  const originalFetch = globalThis.fetch;
  const calls = [];
  audius._test.resetCaches();
  globalThis.fetch = async (url, init = {}) => {
    const urlStr = String(url);
    calls.push({ url: urlStr, init });
    return handler(urlStr, init, calls);
  };
  try {
    return await fn(calls);
  } finally {
    globalThis.fetch = originalFetch;
    audius._test.resetCaches();
  }
}

function assertNormalizedTrackContract(track, expectedProvider, options = {}) {
  assert.ok(track && typeof track === 'object', 'track must be an object');
  assert.equal(typeof track.id, 'string');
  assert.ok(track.id.length > 0, 'track.id must be non-empty');
  assert.equal(track.provider, expectedProvider);
  assert.equal(track.source, expectedProvider);
  assert.equal(track.providerSongId, track.id);
  assert.equal(typeof track.name, 'string');
  assert.equal(track.title, track.name);
  assert.equal(typeof track.artist, 'string');
  assert.ok(Array.isArray(track.artists), 'track.artists must be an array');
  assert.equal(typeof track.album, 'string');
  assert.equal(typeof track.albumId, 'string');
  assert.equal(typeof track.cover, 'string');
  assert.equal(track.picUrl, track.cover);
  assert.equal(Number.isInteger(track.duration), true, 'duration must be integer ms');
  assert.equal(Number.isInteger(track.dt), true, 'dt must be integer ms');
  assert.equal(track.duration, track.dt);
  assert.ok(track.duration >= 0);
  assert.equal(typeof track.playable, 'boolean');
  assert.equal(typeof track.url, 'string');
  assert.equal(typeof track.isLiveStream, 'boolean');
  assert.equal(track.isLiveStream, Boolean(options.isLiveStream));
  if (track.country !== undefined) {
    assert.equal(typeof track.country, 'string');
  }
  if (track.tags !== undefined) {
    assert.ok(Array.isArray(track.tags));
  }
}

async function fetchStreamBytesProbe(streamUrl) {
  const res = await fetch(streamUrl, {
    method: 'GET',
    redirect: 'follow',
    headers: {
      'User-Agent': 'Mineradio-Global/3.0.0',
      Range: 'bytes=0-1023',
    },
    signal: AbortSignal.timeout(10000),
  });
  assert.ok(
    res.status === 200 || res.status === 206,
    `Expected HTTP 200/206 for stream ${streamUrl}, got ${res.status}`
  );
  const reader = res.body && res.body.getReader ? res.body.getReader() : null;
  let byteCount = 0;
  if (reader) {
    const firstChunk = await reader.read();
    byteCount = firstChunk && firstChunk.value ? firstChunk.value.byteLength : 0;
    await reader.cancel().catch(() => {});
  } else {
    const buf = await res.arrayBuffer();
    byteCount = buf.byteLength;
  }
  assert.ok(byteCount > 0, `Expected non-empty stream bytes from ${streamUrl}`);
  return { status: res.status, contentType: res.headers.get('content-type') || '', byteCount };
}

// ============================================================================
// OFFLINE UNIT TESTS
// ============================================================================

test('URL validation rejects unsafe schemes, credentials, and private IPs across providers', () => {
  for (const mod of [audius, deezer, jiosaavn, radio]) {
    assert.equal(mod._test.sanitizeHttpUrl('javascript:alert(1)'), '');
    assert.equal(mod._test.sanitizeHttpUrl('file:///C:/Windows/win.ini'), '');
    assert.equal(mod._test.sanitizeHttpUrl('https://user:pass@example.com/audio.mp3'), '');
    assert.equal(mod._test.sanitizeHttpUrl('http://127.0.0.1:8080/stream'), '');
    assert.equal(mod._test.sanitizeHttpUrl('http://169.254.169.254/latest/meta-data/'), '');
    assert.equal(mod._test.sanitizeHttpUrl('https://cdn.example.com/track.mp3'), 'https://cdn.example.com/track.mp3');
  }
});

test('audius-api: caches discovery host for 15m, falls back on failure, normalizes tracks, and resolves stream via Range fallback', async () => {
  const sampleTrack = {
    id: 'tr123',
    title: 'Midnight Horizon',
    duration: 185.4,
    genre: 'Electronic',
    tags: 'synthwave, ambient',
    permalink: '/artist-one/midnight-horizon',
    is_streamable: true,
    is_delete: false,
    is_stream_gated: false,
    artwork: {
      '150x150': 'https://cdn.audius.co/150.jpg',
      '480x480': 'https://cdn.audius.co/480.jpg',
    },
    user: { id: 'u9', name: 'Artist One', handle: 'artistone' },
  };

  await withMockFetch(async (url, init) => {
    if (url === 'https://api.audius.co/') {
      return jsonResponse({ data: ['https://node1.audius.example'] });
    }
    if (url.startsWith('https://node1.audius.example/v1/tracks/search')) {
      return jsonResponse({ data: [sampleTrack] });
    }
    if (url.startsWith('https://node1.audius.example/v1/tracks/tr123?')) {
      return jsonResponse({ data: sampleTrack });
    }
    if (url.startsWith('https://node1.audius.example/v1/tracks/tr123/stream')) {
      if (init.method === 'HEAD') {
        return new Response('', { status: 405 });
      }
      return new Response(new Uint8Array([0x49, 0x44, 0x33, 0x04]), {
        status: 206,
        headers: { 'Content-Type': 'audio/mpeg' },
      });
    }
    if (url.startsWith('https://node1.audius.example/v1/playlists/pl1')) {
      return jsonResponse({
        data: [{ id: 'pl1', playlist_name: 'Night Drive', tracks: [sampleTrack], user: { name: 'Curator' } }],
      });
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async (calls) => {
    const searchRes = await audius.searchAudius('midnight', 10);
    assert.equal(searchRes.songs.length, 1);
    assertNormalizedTrackContract(searchRes.songs[0], 'audius');
    assert.equal(searchRes.songs[0].duration, 185400);
    assert.deepEqual(searchRes.songs[0].tags, ['synthwave', 'ambient', 'Electronic']);

    const plRes = await audius.getAudiusPlaylist('pl1');
    assert.equal(plRes.playlist.name, 'Night Drive');
    assert.equal(plRes.tracks.length, 1);

    const streamRes = await audius.getAudiusSongUrl('tr123');
    assert.ok(streamRes.url.includes('/v1/tracks/tr123/stream'));
    assert.equal(streamRes.type, 'audio/mpeg');
    assert.equal(streamRes.bitrate, 320000);
    assertNormalizedTrackContract(streamRes.track, 'audius');

    const discoveryCalls = calls.filter((c) => c.url === 'https://api.audius.co/');
    assert.equal(discoveryCalls.length, 1, 'discovery host must be cached across calls');
  });

  // Verify fallback host when discovery fails
  await withMockFetch(async () => {
    throw new Error('network down');
  }, async () => {
    const host = await audius._test.getDiscoveryHost(true);
    assert.equal(host, audius._test.AUDIUS_FALLBACK_HOST);
  });
});

test('deezer-api: normalizes track contract, handles API errors, and returns preview payload', async () => {
  const rawTrack = {
    id: 67238732,
    title: 'Instant Crush',
    duration: 337,
    readable: true,
    link: 'https://www.deezer.com/track/67238732',
    preview: 'https://cdnt-preview.dzcdn.net/api/1/1/d/6/b/0/test.mp3',
    artist: { id: 27, name: 'Daft Punk' },
    album: {
      id: 302127,
      title: 'Random Access Memories',
      cover_big: 'https://e-cdns-images.dzcdn.net/images/cover/big.jpg',
    },
  };

  await withMockFetch(async (url) => {
    if (url.startsWith('https://api.deezer.com/search?')) {
      return jsonResponse({ data: [rawTrack], total: 1 });
    }
    if (url.startsWith('https://api.deezer.com/chart/0/tracks')) {
      return jsonResponse({ data: [rawTrack] });
    }
    if (url.startsWith('https://api.deezer.com/chart/0/playlists')) {
      return jsonResponse({ data: [{ id: 100, title: 'Top Hits', nb_tracks: 50 }] });
    }
    if (url === 'https://api.deezer.com/track/67238732') {
      return jsonResponse(rawTrack);
    }
    if (url === 'https://api.deezer.com/track/99999999') {
      return jsonResponse({ error: { type: 'DataException', message: 'no data', code: 800 } });
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const sr = await deezer.searchDeezer('daft punk', 5);
    assert.equal(sr.songs.length, 1);
    assertNormalizedTrackContract(sr.songs[0], 'deezer');
    assert.equal(sr.songs[0].duration, 337000);

    const charts = await deezer.getDeezerCharts(5);
    assert.equal(charts.songs.length, 1);
    assert.equal(charts.playlists.length, 1);

    const songUrl = await deezer.getDeezerSongUrl('67238732');
    assert.equal(songUrl.url, rawTrack.preview);
    assert.equal(songUrl.previewUrl, rawTrack.preview);
    assert.equal(songUrl.isPreview, true);
    assertNormalizedTrackContract(songUrl.track, 'deezer');

    await assert.rejects(() => deezer.getDeezerTrack('99999999'), /no data/i);
  });
});

test('jiosaavn-api: decodes HTML entities, decrypts DES-ECB encrypted_media_url, and upgrades media_preview_url', async () => {
  assert.equal(
    jiosaavn.decodeHtmlEntities('Love &amp; &quot;Peace&quot; &#039;24 &#x2605;'),
    'Love & "Peace" \'24 \u2605'
  );

  const sampleEncrypted =
    'ID2ieOjCrwfgWvL5sXl4B1ImC5QfbsDy8nVlJ30W/JWSHLJuuQw3aQwm7MpPuw33buRfgf8pZQ4/IwtEzJQ4+Rw7tS9a8Gtq';
  const decrypted = jiosaavn.decryptJioSaavnUrl(sampleEncrypted);
  assert.equal(
    decrypted,
    'https://aac.saavncdn.com/423/852ad6cc81d7733c5e9bfc46d7b063e2_96.mp4'
  );

  assert.equal(
    jiosaavn.upgradeMediaPreviewUrl('https://preview.saavncdn.com/123/abc_96_p.mp4', 320),
    'https://aac.saavncdn.com/123/abc_320.mp4'
  );
  assert.equal(
    jiosaavn.upgradeMediaPreviewUrl('https://preview.saavncdn.com/123/abc_96_p.mp4', 160),
    'https://aac.saavncdn.com/123/abc_160.mp4'
  );

  const rawSong = {
    id: 'song01',
    title: 'Tum &amp; Main &quot;Live&quot;',
    image: 'https://c.saavncdn.com/100/test-150x150.jpg',
    perma_url: 'https://www.jiosaavn.com/song/tum/abc',
    language: 'hindi',
    more_info: {
      album: 'Best &amp; Hits',
      album_id: '555',
      duration: '245',
      '320kbps': 'true',
      media_preview_url: 'https://preview.saavncdn.com/999/xyz_96_p.mp4',
      artistMap: {
        primary_artists: [{ id: '1', name: 'Arijit &amp; Co' }],
      },
    },
  };

  await withMockFetch(async (url, init) => {
    if (url.includes('__call=song.getDetails')) {
      return jsonResponse({ songs: [rawSong] });
    }
    if (url === 'https://aac.saavncdn.com/999/xyz_320.mp4') {
      return new Response('', { status: 404 });
    }
    if (url === 'https://aac.saavncdn.com/999/xyz_160.mp4' && init.method === 'HEAD') {
      return new Response('', { status: 200 });
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const res = await jiosaavn.getJioSaavnSongUrl('song01');
    assert.equal(res.url, 'https://aac.saavncdn.com/999/xyz_160.mp4');
    assert.equal(res.bitrate, 160000);
    assert.equal(res.type, 'audio/mp4');
    assertNormalizedTrackContract(res.track, 'jiosaavn');
    assert.equal(res.track.name, 'Tum & Main "Live"');
    assert.equal(res.track.album, 'Best & Hits');
    assert.equal(res.track.duration, 245000);
    assert.equal(res.track.cover, 'https://c.saavncdn.com/100/test-500x500.jpg');
  });
});

test('radiobrowser-api: enforces radio contract, fallback cover, mirror failover, and click tracking', async () => {
  const sampleStation = {
    stationuuid: '78012206-1aa1-11e9-a80b-52543be04c81',
    name: '  Mango   FM  ',
    url: 'https://stream.example.org/mango.mp3',
    url_resolved: 'https://stream.example.org/mango-live.mp3',
    favicon: '',
    tags: 'jazz, chill, lofi',
    country: 'Germany',
    countrycode: 'de',
    codec: 'MP3',
    bitrate: 192,
    votes: 420,
  };

  const mapped = radio.mapRadioStation(sampleStation);
  assertNormalizedTrackContract(mapped, 'radio', { isLiveStream: true });
  assert.equal(mapped.name, 'Mango FM');
  assert.equal(mapped.duration, 0);
  assert.equal(mapped.dt, 0);
  assert.equal(mapped.playable, true);
  assert.equal(mapped.cover, radio._test.FALLBACK_RADIO_COVER);
  assert.equal(mapped.country, 'Germany');
  assert.deepEqual(mapped.tags, ['jazz', 'chill', 'lofi']);

  await withMockFetch(async (url, init) => {
    assert.equal(init.headers['User-Agent'], 'Mineradio-Global/3.0.0');
    if (url.startsWith('https://de1.api.radio-browser.info/')) {
      return new Response('unavailable', { status: 503 });
    }
    if (url.startsWith('https://de2.api.radio-browser.info/json/stations/search')) {
      return jsonResponse([sampleStation]);
    }
    if (url.startsWith('https://de2.api.radio-browser.info/json/url/')) {
      return jsonResponse({
        ok: true,
        stationuuid: sampleStation.stationuuid,
        name: 'Mango FM',
        url: 'https://stream.example.org/mango-live.mp3',
      });
    }
    if (url.startsWith('https://de2.api.radio-browser.info/json/stations/byuuid')) {
      return jsonResponse([sampleStation]);
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const searchRes = await radio.searchRadioStations('mango', { limit: 5, countryCode: 'DE', tag: 'jazz' });
    assert.equal(searchRes.songs.length, 1);
    assertNormalizedTrackContract(searchRes.songs[0], 'radio', { isLiveStream: true });

    const streamRes = await radio.getRadioStationUrl(sampleStation.stationuuid);
    assert.equal(streamRes.url, 'https://stream.example.org/mango-live.mp3');
    assert.equal(streamRes.isLiveStream, true);
    assert.equal(streamRes.clickOk, true);
    assertNormalizedTrackContract(streamRes.track, 'radio', { isLiveStream: true });
  });
});

// ============================================================================
// LIVE INTEGRATION TESTS
// ============================================================================

test('LIVE Audius: search, charts, playlist, and playable stream bytes (HTTP 200/206)', async () => {
  const searchRes = await audius.searchAudius('lofi', 5);
  assert.ok(searchRes.songs.length > 0, 'Audius search should return tracks');
  assertNormalizedTrackContract(searchRes.songs[0], 'audius');

  const charts = await audius.getAudiusCharts(5);
  assert.ok(charts.songs.length > 0, 'Audius charts should return trending tracks');
  assertNormalizedTrackContract(charts.songs[0], 'audius');

  if (charts.playlists.length > 0) {
    const pl = await audius.getAudiusPlaylist(charts.playlists[0].id);
    assert.ok(pl.playlist && pl.playlist.id);
    assert.ok(Array.isArray(pl.tracks));
  }

  const playableCandidate = charts.songs.find((t) => t.playable) || searchRes.songs.find((t) => t.playable);
  assert.ok(playableCandidate, 'Must find a playable Audius candidate');
  const songUrlRes = await audius.getAudiusSongUrl(playableCandidate.id);
  assert.ok(songUrlRes.url.startsWith('http'), 'Audius resolved URL must be http/https');
  const probe = await fetchStreamBytesProbe(songUrlRes.url);
  assert.ok(probe.byteCount > 0);
});

test('LIVE Deezer: search, charts, playlist, album, track, and playable 30s preview bytes (HTTP 200/206)', async () => {
  const searchRes = await deezer.searchDeezer('daft punk', 5);
  assert.ok(searchRes.songs.length > 0, 'Deezer search should return tracks');
  assertNormalizedTrackContract(searchRes.songs[0], 'deezer');

  const charts = await deezer.getDeezerCharts(5);
  assert.ok(charts.songs.length > 0, 'Deezer charts should return tracks');
  assert.ok(charts.playlists.length > 0, 'Deezer charts should return playlists');

  const pl = await deezer.getDeezerPlaylist(charts.playlists[0].id);
  assert.ok(pl.tracks.length > 0, 'Deezer playlist should contain tracks');
  assertNormalizedTrackContract(pl.tracks[0], 'deezer');

  const albumId = searchRes.songs[0].albumId || '302127';
  const album = await deezer.getDeezerAlbum(albumId);
  assert.ok(album.tracks.length > 0, 'Deezer album should contain tracks');
  assertNormalizedTrackContract(album.tracks[0], 'deezer');

  const track = await deezer.getDeezerTrack(searchRes.songs[0].id);
  assertNormalizedTrackContract(track, 'deezer');

  const songUrlRes = await deezer.getDeezerSongUrl(track.id);
  assert.equal(songUrlRes.isPreview, true);
  assert.ok(songUrlRes.url.startsWith('http'));
  const probe = await fetchStreamBytesProbe(songUrlRes.url);
  assert.ok(probe.byteCount > 0);
});

test('LIVE JioSaavn: search, charts, playlist, album, DES decrypt, and playable stream bytes (HTTP 200/206)', async () => {
  const searchRes = await jiosaavn.searchJioSaavn('kesariya', 5);
  assert.ok(searchRes.songs.length > 0, 'JioSaavn search should return tracks');
  assertNormalizedTrackContract(searchRes.songs[0], 'jiosaavn');

  const charts = await jiosaavn.getJioSaavnCharts(5);
  assert.ok(charts.playlists.length > 0, 'JioSaavn charts should return chart playlists');
  assert.ok(charts.songs.length > 0, 'JioSaavn charts should populate chart tracks');

  const pl = await jiosaavn.getJioSaavnPlaylist(charts.playlists[0].id);
  assert.ok(pl.tracks.length > 0, 'JioSaavn playlist should return tracks');
  assertNormalizedTrackContract(pl.tracks[0], 'jiosaavn');

  const album = await jiosaavn.getJioSaavnAlbum('38845390');
  assert.ok(album.tracks.length > 0, 'JioSaavn album should return tracks');
  assertNormalizedTrackContract(album.tracks[0], 'jiosaavn');

  const songUrlRes = await jiosaavn.getJioSaavnSongUrl(searchRes.songs[0].id);
  assert.ok(songUrlRes.url.startsWith('https://'), 'JioSaavn stream URL must be https');
  assert.ok(songUrlRes.bitrate >= 96000);
  const probe = await fetchStreamBytesProbe(songUrlRes.url);
  assert.ok(probe.byteCount > 0);
});

test('LIVE Radio Browser: countries, top stations, search, click tracking, and live stream bytes (HTTP 200/206)', async () => {
  const countries = await radio.getRadioCountries(10);
  assert.ok(countries.length > 0, 'Radio Browser should return countries');
  assert.ok(countries[0].countryCode && countries[0].stationCount > 0);

  const top = await radio.getTopRadioStations({ limit: 8 });
  assert.ok(top.songs.length > 0, 'Radio Browser should return top stations');
  assertNormalizedTrackContract(top.songs[0], 'radio', { isLiveStream: true });

  const searchRes = await radio.searchRadioStations('jazz', { limit: 5 });
  assert.ok(searchRes.songs.length > 0, 'Radio Browser search should return stations');
  assertNormalizedTrackContract(searchRes.songs[0], 'radio', { isLiveStream: true });

  // Try top stations until one live third-party broadcaster responds with HTTP 200/206 bytes
  let verifiedProbe = null;
  let lastError = null;
  for (const station of top.songs.slice(0, 6)) {
    try {
      const stationUrlRes = await radio.getRadioStationUrl(station.id);
      assert.equal(stationUrlRes.isLiveStream, true);
      assert.equal(stationUrlRes.clickOk, true);
      verifiedProbe = await fetchStreamBytesProbe(stationUrlRes.url);
      break;
    } catch (err) {
      lastError = err;
    }
  }
  assert.ok(verifiedProbe && verifiedProbe.byteCount > 0, `No live radio stream succeeded: ${lastError && lastError.message}`);
});
