'use strict';

const assert = require('node:assert/strict');
const test = require('node:test');
const sc = require('../soundcloud-api');

const {
  getSoundCloudClientId,
  upscaleArtwork,
  isSnippedOnly,
  mapSoundCloudTrack,
  searchSoundCloud,
  getSoundCloudCharts,
  resolveSoundCloudUrl,
  getSoundCloudSongUrl,
  getSoundCloudPlaylist,
  _test,
} = sc;

function jsonResponse(body, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

function textResponse(body, status = 200) {
  return new Response(body, {
    status,
    headers: { 'Content-Type': 'text/plain' },
  });
}

async function withMockFetch(handler, task) {
  const originalFetch = globalThis.fetch;
  const calls = [];
  _test.resetCaches();
  globalThis.fetch = async (url, init = {}) => {
    const urlStr = String(url);
    calls.push({ url: urlStr, init });
    return handler(urlStr, init, calls);
  };
  try {
    return await task(calls);
  } finally {
    globalThis.fetch = originalFetch;
    _test.resetCaches();
  }
}

function makeRawTrack(id, overrides = {}) {
  return {
    id,
    kind: 'track',
    title: `Track ${id}`,
    duration: 215000,
    policy: 'ALLOW',
    artwork_url: `https://i1.sndcdn.com/artworks-${id}-large.jpg`,
    permalink_url: `https://soundcloud.com/artist/track-${id}`,
    user: {
      id: 9000 + Number(id),
      username: 'Son Tung M-TP',
      full_name: 'Nguyen Thanh Tung',
      avatar_url: `https://i1.sndcdn.com/avatars-${id}-large.jpg`,
    },
    publisher_metadata: {
      album_title: 'Sky Tour',
    },
    track_authorization: `auth-${id}`,
    media: {
      transcodings: [
        {
          url: `https://api-v2.soundcloud.com/media/soundcloud:tracks:${id}/prog/progressive`,
          preset: 'mp3_0_1',
          duration: 215000,
          snipped: false,
          quality: 'sq',
          format: { protocol: 'progressive', mime_type: 'audio/mpeg' },
        },
        {
          url: `https://api-v2.soundcloud.com/media/soundcloud:tracks:${id}/hls/hls`,
          preset: 'mp3_0_1',
          duration: 215000,
          snipped: false,
          quality: 'sq',
          format: { protocol: 'hls', mime_type: 'audio/mpeg' },
        },
      ],
    },
    ...overrides,
  };
}

test('upscaleArtwork upgrades -large. to -t500x500. and handles edge cases', () => {
  assert.equal(
    upscaleArtwork('https://i1.sndcdn.com/artworks-abc123-large.jpg'),
    'https://i1.sndcdn.com/artworks-abc123-t500x500.jpg'
  );
  assert.equal(
    upscaleArtwork('https://i1.sndcdn.com/avatars-xyz-large.png?v=1'),
    'https://i1.sndcdn.com/avatars-xyz-t500x500.png?v=1'
  );
  assert.equal(
    upscaleArtwork('https://i1.sndcdn.com/artworks-abc123-t500x500.jpg'),
    'https://i1.sndcdn.com/artworks-abc123-t500x500.jpg'
  );
  assert.equal(upscaleArtwork(''), '');
  assert.equal(upscaleArtwork(null), '');
});

test('isSnippedOnly detects SNIP policy, snipped transcodings, and empty transcodings', () => {
  assert.equal(isSnippedOnly(null), true);
  assert.equal(isSnippedOnly({ policy: 'ALLOW', media: { transcodings: [] } }), true);
  assert.equal(
    isSnippedOnly({
      policy: 'SNIP',
      media: { transcodings: [{ snipped: false }] },
    }),
    true
  );
  assert.equal(
    isSnippedOnly({
      policy: 'ALLOW',
      media: { transcodings: [{ snipped: true }, { snipped: true }] },
    }),
    true
  );
  assert.equal(
    isSnippedOnly({
      policy: 'ALLOW',
      media: { transcodings: [{ snipped: true }, { snipped: false }] },
    }),
    false
  );
});

test('mapSoundCloudTrack normalizes full schema and avatar fallback', () => {
  const full = mapSoundCloudTrack(makeRawTrack(101));
  assert.deepEqual(
    {
      id: full.id,
      provider: full.provider,
      source: full.source,
      providerSongId: full.providerSongId,
      name: full.name,
      title: full.title,
      artist: full.artist,
      artists: full.artists,
      album: full.album,
      albumId: full.albumId,
      cover: full.cover,
      picUrl: full.picUrl,
      duration: full.duration,
      dt: full.dt,
      playable: full.playable,
      previewOnly: full.previewOnly,
      url: full.url,
      permalink: full.permalink,
    },
    {
      id: '101',
      provider: 'soundcloud',
      source: 'soundcloud',
      providerSongId: '101',
      name: 'Track 101',
      title: 'Track 101',
      artist: 'Son Tung M-TP',
      artists: [{ id: '9101', name: 'Son Tung M-TP' }],
      album: 'Sky Tour',
      albumId: '',
      cover: 'https://i1.sndcdn.com/artworks-101-t500x500.jpg',
      picUrl: 'https://i1.sndcdn.com/artworks-101-t500x500.jpg',
      duration: 215000,
      dt: 215000,
      playable: true,
      previewOnly: false,
      url: 'https://soundcloud.com/artist/track-101',
      permalink: 'https://soundcloud.com/artist/track-101',
    }
  );
  assert.equal(full.transcodings.length, 2);

  const fallbackTrack = mapSoundCloudTrack(
    makeRawTrack(102, {
      artwork_url: null,
      policy: 'SNIP',
      user: { id: 42, full_name: 'Fallback Artist', avatar_url: 'https://i1.sndcdn.com/avatars-42-large.jpg' },
      publisher_metadata: null,
    })
  );
  assert.equal(fallbackTrack.artist, 'Fallback Artist');
  assert.equal(fallbackTrack.cover, 'https://i1.sndcdn.com/avatars-42-t500x500.jpg');
  assert.equal(fallbackTrack.album, '');
  assert.equal(fallbackTrack.playable, false);
  assert.equal(fallbackTrack.previewOnly, true);
});

test('getSoundCloudClientId scans last 8 bundles newest-first, caches, and handles 401/403 retry', async () => {
  const clientId1 = 'AbCdEfGhIjKlMnOpQrStUvWxYz123456';
  const clientId2 = 'ZyXwVuTsRqPoNmLkJiHgFeDcBa654321';
  let generation = 1;

  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      const scripts = [];
      for (let i = 1; i <= 10; i++) {
        scripts.push(`<script src="https://a-v2.sndcdn.com/assets/${i}-bundle.js"></script>`);
      }
      return textResponse(`<html>${scripts.join('')}</html>`);
    }
    if (url === 'https://a-v2.sndcdn.com/assets/10-bundle.js') {
      return textResponse('console.log("no id here");');
    }
    if (url === 'https://a-v2.sndcdn.com/assets/9-bundle.js') {
      const id = generation === 1 ? clientId1 : clientId2;
      return textResponse(`var cfg={client_id:"${id}"};`);
    }
    if (url.startsWith('https://api-v2.soundcloud.com/search/tracks')) {
      const parsed = new URL(url);
      if (parsed.searchParams.get('client_id') === clientId1) {
        return jsonResponse({ error: 'Unauthorized' }, 401);
      }
      return jsonResponse({
        collection: [makeRawTrack(1)],
        total_results: 1,
        next_href: null,
      });
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async (calls) => {
    const cidA = await getSoundCloudClientId();
    const cidB = await getSoundCloudClientId();
    assert.equal(cidA, clientId1);
    assert.equal(cidB, clientId1);

    const homeCallsBefore = calls.filter((c) => c.url === 'https://soundcloud.com').length;
    assert.equal(homeCallsBefore, 1, 'client_id should be cached across calls');
    assert.equal(
      calls.some((c) => c.url.includes('/1-bundle.js') || c.url.includes('/2-bundle.js')),
      false,
      'should only scan up to last 8 bundles'
    );

    generation = 2;
    const searchRes = await searchSoundCloud('test', 10, 0);
    assert.equal(searchRes.songs.length, 1);
    assert.equal(searchRes.songs[0].id, '1');
    const cachedRefreshedId = await getSoundCloudClientId();
    assert.equal(cachedRefreshedId, clientId2, '401 response should trigger client_id refresh and retry');
  });
});

test('searchSoundCloud filters snipped-only tracks by default, keeps if nothing else, and supports includePreviews', async () => {
  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      return textResponse('<script src="https://a-v2.sndcdn.com/assets/1-a.js"></script>');
    }
    if (url.endsWith('/assets/1-a.js')) {
      return textResponse('client_id="ValidClientId123456789012345678"');
    }
    if (url.includes('/search/tracks')) {
      const q = new URL(url).searchParams.get('q');
      if (q === 'mixed') {
        return jsonResponse({
          collection: [
            makeRawTrack(1, { policy: 'SNIP' }),
            makeRawTrack(2, { policy: 'ALLOW' }),
          ],
          total_results: 2,
          next_href: null,
        });
      }
      return jsonResponse({
        collection: [makeRawTrack(3, { policy: 'SNIP' })],
        total_results: 1,
        next_href: null,
      });
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const mixedDefault = await searchSoundCloud('mixed', 20, 0);
    assert.deepEqual(mixedDefault.songs.map((s) => s.id), ['2']);

    const mixedWithPreviews = await searchSoundCloud('mixed', 20, 0, { includePreviews: true });
    assert.deepEqual(mixedWithPreviews.songs.map((s) => s.id), ['2', '1']);

    const onlySnip = await searchSoundCloud('only-snip', 20, 0);
    assert.deepEqual(onlySnip.songs.map((s) => s.id), ['3']);
  });
});

test('playlist stub hydration batches missing tracks in chunks of 50', async () => {
  const tracks = [];
  for (let i = 1; i <= 120; i++) {
    if (i <= 5) {
      tracks.push(makeRawTrack(i));
    } else {
      tracks.push({ id: i, kind: 'track' });
    }
  }
  const batchRequests = [];

  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      return textResponse('<script src="https://a-v2.sndcdn.com/assets/1-a.js"></script>');
    }
    if (url.endsWith('/assets/1-a.js')) {
      return textResponse('client_id="ValidClientId123456789012345678"');
    }
    if (url.includes('/resolve?')) {
      return jsonResponse({
        id: 777,
        kind: 'playlist',
        title: 'Big Playlist',
        track_count: 120,
        artwork_url: 'https://i1.sndcdn.com/artworks-pl-large.jpg',
        user: { username: 'Curator' },
        tracks,
      });
    }
    if (url.includes('/tracks?ids=')) {
      const ids = new URL(url).searchParams.get('ids').split(',');
      batchRequests.push(ids.length);
      return jsonResponse(ids.map((id) => makeRawTrack(Number(id))));
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const resolved = await resolveSoundCloudUrl('https://soundcloud.com/curator/sets/big-playlist');
    assert.equal(resolved.kind, 'playlist');
    assert.equal(resolved.playlist.id, '777');
    assert.equal(resolved.playlist.provider, 'soundcloud');
    assert.equal(resolved.playlist.name, 'Big Playlist');
    assert.equal(resolved.playlist.cover, 'https://i1.sndcdn.com/artworks-pl-t500x500.jpg');
    assert.equal(resolved.playlist.trackCount, 120);
    assert.equal(resolved.playlist.creator, 'Curator');
    assert.deepEqual(batchRequests, [50, 50, 15]);
    assert.equal(resolved.tracks.length, 120);
    assert.equal(resolved.tracks[0].id, '1');
    assert.equal(resolved.tracks[5].id, '6');
    assert.equal(resolved.tracks[119].id, '120');
    assert.equal(resolved.tracks[119].title, 'Track 120');
  });
});

test('resolveSoundCloudUrl validates allowed SoundCloud hosts and rejects unsafe URLs', async () => {
  await assert.rejects(
    () => resolveSoundCloudUrl('https://evil-soundcloud.com/user/track'),
    (err) => err && err.code === 'SOUNDCLOUD_INVALID_URL'
  );
  await assert.rejects(
    () => resolveSoundCloudUrl('file:///etc/passwd'),
    (err) => err && err.code === 'SOUNDCLOUD_INVALID_URL'
  );
  await assert.rejects(
    () => resolveSoundCloudUrl('https://user:pass@soundcloud.com/user/track'),
    (err) => err && err.code === 'SOUNDCLOUD_INVALID_URL'
  );
  await assert.rejects(
    () => getSoundCloudPlaylist('../tracks/123'),
    (err) => err && err.code === 'SOUNDCLOUD_INVALID_ID'
  );
});

test('getSoundCloudCharts falls back to curated search & playlists when charts returns 404', async () => {
  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      return textResponse('<script src="https://a-v2.sndcdn.com/assets/1-a.js"></script>');
    }
    if (url.endsWith('/assets/1-a.js')) {
      return textResponse('client_id="ValidClientId123456789012345678"');
    }
    if (url.includes('/charts?')) {
      return jsonResponse({ error: 'Not Found' }, 404);
    }
    if (url.includes('/search/tracks?')) {
      return jsonResponse({
        collection: [makeRawTrack(55)],
        total_results: 1,
        next_href: null,
      });
    }
    if (url.includes('/search/playlists?')) {
      return jsonResponse({
        collection: [
          {
            id: 888,
            title: 'Trending Discover',
            track_count: 25,
            artwork_url: 'https://i1.sndcdn.com/artworks-888-large.jpg',
            user: { username: 'SoundCloud' },
            permalink_url: 'https://soundcloud.com/discover/sets/trending',
          },
        ],
      });
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const charts = await getSoundCloudCharts({ limit: 10 });
    assert.equal(charts.songs.length, 1);
    assert.equal(charts.songs[0].id, '55');
    assert.equal(charts.playlists.length, 1);
    assert.equal(charts.playlists[0].id, '888');
    assert.equal(charts.playlists[0].cover, 'https://i1.sndcdn.com/artworks-888-t500x500.jpg');
  });
});

test('getSoundCloudSongUrl prefers progressive MP3, falls back to HLS, skips 404 abr_sq, and caches stream URL', async () => {
  let trackLookupCount = 0;

  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      return textResponse('<script src="https://a-v2.sndcdn.com/assets/1-a.js"></script>');
    }
    if (url.endsWith('/assets/1-a.js')) {
      return textResponse('client_id="ValidClientId123456789012345678"');
    }
    if (url.includes('/tracks/201?')) {
      trackLookupCount += 1;
      return jsonResponse(makeRawTrack(201));
    }
    if (url.includes('/tracks/202?')) {
      return jsonResponse(
        makeRawTrack(202, {
          media: {
            transcodings: [
              {
                url: 'https://api-v2.soundcloud.com/media/202/abr_sq',
                preset: 'abr_sq',
                snipped: false,
                format: { protocol: 'hls', mime_type: 'audio/mpegurl' },
              },
              {
                url: 'https://api-v2.soundcloud.com/media/202/aac_160k',
                preset: 'aac_160k',
                snipped: false,
                format: { protocol: 'hls', mime_type: 'audio/mp4; codecs="mp4a.40.2"' },
              },
            ],
          },
        })
      );
    }
    if (url.includes('/media/soundcloud:tracks:201/prog/progressive')) {
      return jsonResponse({ url: 'https://cf-media.sndcdn.com/track-201.mp3?Policy=sig' });
    }
    if (url.includes('/media/202/abr_sq')) {
      return jsonResponse({}, 404);
    }
    if (url.includes('/media/202/aac_160k')) {
      return jsonResponse({ url: 'https://playback.media-streaming.soundcloud.cloud/202/playlist.m3u8' });
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const stream1 = await getSoundCloudSongUrl('201');
    assert.equal(stream1.protocol, 'progressive');
    assert.equal(stream1.mimeType, 'audio/mpeg');
    assert.equal(stream1.quality, 'exhigh');
    assert.equal(stream1.bitrate, 128000);
    assert.equal(stream1.source, 'soundcloud');
    assert.equal(stream1.snipped, false);
    assert.equal(stream1.url, 'https://cf-media.sndcdn.com/track-201.mp3?Policy=sig');

    const stream1Cached = await getSoundCloudSongUrl('201');
    assert.equal(stream1Cached.url, stream1.url);
    assert.equal(trackLookupCount, 1, 'second call should return cached stream URL');

    const stream2 = await getSoundCloudSongUrl('202');
    assert.equal(stream2.protocol, 'hls');
    assert.equal(stream2.quality, 'standard');
    assert.equal(stream2.url, 'https://playback.media-streaming.soundcloud.cloud/202/playlist.m3u8');
  });
});

test('getSoundCloudSongUrl rejects snipped-only tracks and getSoundCloudClientId throws on missing client_id', async () => {
  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      return textResponse('<script src="https://a-v2.sndcdn.com/assets/1-empty.js"></script>');
    }
    if (url.endsWith('/1-empty.js')) {
      return textResponse('console.log("nothing");');
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    await assert.rejects(
      () => getSoundCloudClientId(true),
      (err) => err && err.code === 'SOUNDCLOUD_CLIENT_ID_FAILED'
    );
  });

  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      return textResponse('<script src="https://a-v2.sndcdn.com/assets/1-a.js"></script>');
    }
    if (url.endsWith('/1-a.js')) {
      return textResponse('client_id="ValidClientId123456789012345678"');
    }
    if (url.includes('/tracks/303?')) {
      return jsonResponse(makeRawTrack(303, { policy: 'SNIP' }));
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    await assert.rejects(
      () => getSoundCloudSongUrl('303'),
      (err) => err && err.code === 'SOUNDCLOUD_NO_PLAYABLE_STREAM'
    );
  });
});

test('resolveSoundCloudUrl resolves track URLs and getSoundCloudPlaylist hydrates playlist IDs', async () => {
  await withMockFetch(async (url) => {
    if (url === 'https://soundcloud.com') {
      return textResponse('<script src="https://a-v2.sndcdn.com/assets/1-a.js"></script>');
    }
    if (url.endsWith('/1-a.js')) {
      return textResponse('client_id="ValidClientId123456789012345678"');
    }
    if (url.includes('/resolve?')) {
      return jsonResponse(makeRawTrack(404));
    }
    if (url.includes('/playlists/999?')) {
      return jsonResponse({
        id: 999,
        kind: 'playlist',
        title: 'Playlist By ID',
        track_count: 2,
        user: { username: 'DJ' },
        tracks: [makeRawTrack(1), { id: 2, kind: 'track' }],
      });
    }
    if (url.includes('/tracks?ids=2')) {
      return jsonResponse([makeRawTrack(2)]);
    }
    throw new Error(`Unexpected URL: ${url}`);
  }, async () => {
    const trackResolved = await resolveSoundCloudUrl('https://on.soundcloud.com/abc123');
    assert.equal(trackResolved.kind, 'track');
    assert.equal(trackResolved.track.id, '404');

    const pl = await getSoundCloudPlaylist('999');
    assert.equal(pl.kind, 'playlist');
    assert.equal(pl.playlist.id, '999');
    assert.deepEqual(pl.tracks.map((t) => t.id), ['1', '2']);
  });
});

test(
  'LIVE integration: extracts client_id, searches "Son Tung M-TP", resolves playable stream URL and verifies HTTP 200/206',
  { skip: process.env.MINERADIO_SKIP_LIVE_TESTS === '1' ? 'MINERADIO_SKIP_LIVE_TESTS=1' : false },
  async () => {
  _test.resetCaches();
  const clientId = await getSoundCloudClientId(true);
  assert.match(clientId, /^[a-zA-Z0-9]{24,40}$/);

  const search = await searchSoundCloud('Son Tung M-TP', 10, 0);
  assert.ok(search.songs.length > 0, 'Expected live search results for Son Tung M-TP');

  const playableTrack = search.songs.find((t) => t.playable && !t.previewOnly);
  assert.ok(playableTrack, 'Expected at least one full non-snipped playable track');

  const stream = await getSoundCloudSongUrl(playableTrack.id);
  assert.ok(stream.url && stream.url.startsWith('https://'), 'Expected valid HTTPS CDN stream URL');
  assert.equal(stream.source, 'soundcloud');
  assert.equal(stream.snipped, false);
  assert.ok(stream.protocol === 'progressive' || stream.protocol === 'hls');

  const cdnRes = await fetch(stream.url, {
    method: 'GET',
    headers: {
      Range: 'bytes=0-1023',
      'User-Agent':
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
    },
  });
  await cdnRes.body?.cancel();
  assert.ok(
    cdnRes.status === 200 || cdnRes.status === 206,
    `Expected CDN stream HTTP 200 or 206, got ${cdnRes.status}`
  );
});
