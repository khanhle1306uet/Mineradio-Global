'use strict';

const assert = require('assert');
const dns = require('dns').promises;
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');

const ROOT_DIR = path.resolve(__dirname, '..');

function startTestServer() {
  return new Promise((resolve, reject) => {
    const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'mineradio-server-test-'));
    const env = Object.assign({}, process.env, {
      PORT: '0',
      HOST: '127.0.0.1',
      MINERADIO_BEAT_CACHE_DIR: path.join(tempDir, 'beatmaps'),
      CUEFIELD_FEEDBACK_FILE: path.join(tempDir, 'cuefield-feedback.jsonl'),
      MINERADIO_LISTEN_SYNC_FILE: path.join(tempDir, 'listen-sync-journal.json'),
    });

    const child = spawn(process.execPath, [path.join(ROOT_DIR, 'server.js')], {
      cwd: ROOT_DIR,
      env,
      stdio: ['ignore', 'pipe', 'pipe'],
    });

    let stdout = '';
    let stderr = '';
    let settled = false;

    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      try { child.kill('SIGKILL'); } catch (_) {}
      reject(new Error(`Server startup timeout.\nSTDOUT:\n${stdout}\nSTDERR:\n${stderr}`));
    }, 15000);

    child.stdout.on('data', (chunk) => {
      stdout += chunk.toString('utf8');
      const match = stdout.match(/http:\/\/localhost:(\d+)/);
      if (match && !settled) {
        settled = true;
        clearTimeout(timer);
        resolve({
          child,
          tempDir,
          port: Number(match[1]),
          baseUrl: `http://127.0.0.1:${match[1]}`,
        });
      }
    });

    child.stderr.on('data', (chunk) => {
      stderr += chunk.toString('utf8');
    });

    child.on('exit', (code) => {
      if (!settled) {
        settled = true;
        clearTimeout(timer);
        reject(new Error(`Server exited early (${code}).\nSTDOUT:\n${stdout}\nSTDERR:\n${stderr}`));
      }
    });
  });
}

async function stopTestServer(ctx) {
  if (!ctx) return;
  if (ctx.child && !ctx.child.killed) {
    await new Promise((resolve) => {
      const killTimer = setTimeout(() => {
        try { ctx.child.kill('SIGKILL'); } catch (_) {}
        resolve();
      }, 2000);
      ctx.child.once('exit', () => {
        clearTimeout(killTimer);
        resolve();
      });
      try { ctx.child.kill('SIGTERM'); } catch (_) { resolve(); }
    });
  }
  if (ctx.tempDir) {
    try { fs.rmSync(ctx.tempDir, { recursive: true, force: true }); } catch (_) {}
  }
}

async function fetchJson(url, options = {}) {
  const controller = new AbortController();
  const timeoutMs = options.timeoutMs || 25000;
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(url, {
      method: options.method || 'GET',
      headers: options.headers || {},
      body: options.body,
      signal: controller.signal,
    });
    const text = await res.text();
    let json = null;
    try { json = JSON.parse(text); } catch (_) {}
    return { status: res.status, headers: res.headers, text, json };
  } finally {
    clearTimeout(timer);
  }
}

async function fetchAudioBytes(proxyBaseUrl, audioUrl, protocol) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 25000);
  const target = `${proxyBaseUrl}/api/audio?url=${encodeURIComponent(audioUrl)}${protocol ? `&protocol=${encodeURIComponent(protocol)}` : ''}`;
  const isHls = protocol === 'hls' || /\.m3u8(?:$|[?#])/i.test(audioUrl);
  try {
    const res = await fetch(target, {
      headers: isHls ? {} : { Range: 'bytes=0-' },
      signal: controller.signal,
    });
    assert(res.status === 200 || res.status === 206, `Expected 200/206 from /api/audio, got ${res.status}`);
    const reader = res.body.getReader();
    let totalBytes = 0;
    while (totalBytes < 16384) {
      const { value, done } = await reader.read();
      if (done) break;
      totalBytes += value ? value.byteLength : 0;
    }
    try { await reader.cancel(); } catch (_) {}
    return { status: res.status, totalBytes, contentType: res.headers.get('content-type') || '' };
  } catch (err) {
    if (err && err.name === 'AbortError') {
      throw new Error('Timed out reading proxied audio bytes');
    }
    throw err;
  } finally {
    clearTimeout(timer);
  }
}

async function run() {
  const ctx = await startTestServer();
  console.log(`[Test] Started server at ${ctx.baseUrl}`);

  try {
    // 1. Version & platform capabilities
    const ver = await fetchJson(`${ctx.baseUrl}/api/app/version`);
    assert.strictEqual(ver.status, 200);
    assert.strictEqual(ver.json.productName, 'Mineradio Global');
    assert.strictEqual(ver.json.update.disabled, true);

    const caps = await fetchJson(`${ctx.baseUrl}/api/platform/capabilities`);
    assert.strictEqual(caps.status, 200);
    assert.strictEqual(caps.json.ytmusic.loginRequired, false);
    assert.strictEqual(caps.json.soundcloud.loginRequired, false);
    assert.strictEqual(caps.json.nct.loginRequired, false);
    assert.strictEqual(caps.json.spotify.playbackMode, 'recommend-match');
    assert.strictEqual(caps.json.local.playlists, true);
    assert.strictEqual(caps.json.netease, undefined);
    assert.strictEqual(caps.json.qq, undefined);
    assert.strictEqual(caps.json.kugou, undefined);
    assert.strictEqual(caps.json.qishui, undefined);
    console.log('[OK] /api/app/version & /api/platform/capabilities');

    // 2. SSRF Protection on /api/audio & /api/cover
    const ssrfUrls = [
      'http://127.0.0.1:1/secret',
      'http://localhost:3000/api/app/version',
      'http://10.0.0.1/internal',
      'http://169.254.169.254/latest/meta-data/',
      'http://172.16.0.1/admin',
      'http://192.168.1.1/router',
      'http://[::1]:3000/',
      'http://user:pass@example.com/audio.mp3',
      'file:///etc/passwd',
    ];
    for (const badUrl of ssrfUrls) {
      const audioBlocked = await fetch(`${ctx.baseUrl}/api/audio?url=${encodeURIComponent(badUrl)}`);
      assert(audioBlocked.status === 400 || audioBlocked.status === 403, `Expected 400/403 for audio SSRF ${badUrl}, got ${audioBlocked.status}`);
      const coverBlocked = await fetch(`${ctx.baseUrl}/api/cover?url=${encodeURIComponent(badUrl)}`);
      assert(coverBlocked.status === 400 || coverBlocked.status === 403, `Expected 400/403 for cover SSRF ${badUrl}, got ${coverBlocked.status}`);
    }
    console.log('[OK] SSRF protection blocked all private/local/credential/non-http URLs');

    // 3. Local listen report & disabled update check
    const updateRes = await fetchJson(`${ctx.baseUrl}/api/update/latest`);
    assert.strictEqual(updateRes.status, 200);
    assert.strictEqual(updateRes.json.hasUpdate, false);
    assert.strictEqual(updateRes.json.disabled, true);

    const listenRes = await fetchJson(`${ctx.baseUrl}/api/listen/report`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        provider: 'nct',
        sessionId: 'test-session-123456',
        listenMs: 45000,
        durationMs: 180000,
        song: { id: 'vtEybe9NxLw7', provider: 'nct', name: 'Test Song' },
      }),
    });
    assert.strictEqual(listenRes.status, 200);
    assert.strictEqual(listenRes.json.accepted, true);
    assert.strictEqual(listenRes.json.localRecorded, true);

    const listenTotal = await fetchJson(`${ctx.baseUrl}/api/listen/total?provider=nct`);
    assert.strictEqual(listenTotal.status, 200);
    assert(listenTotal.json.totalEntries >= 1);
    console.log('[OK] /api/update/latest & local /api/listen/report + /api/listen/total');

    if (process.env.MINERADIO_SKIP_LIVE_TESTS === '1') {
      console.log('[SKIP] Live provider integration assertions 4-12 (MINERADIO_SKIP_LIVE_TESTS=1)');
    } else {
    // 4. Guest Discover Home (without login)
    const home = await fetchJson(`${ctx.baseUrl}/api/discover/home`, { timeoutMs: 30000 });
    assert.strictEqual(home.status, 200);
    assert.strictEqual(home.json.loggedIn, true);
    assert.strictEqual(home.json.guestReady, true);
    assert.strictEqual(home.json.mode, 'live');
    assert(Array.isArray(home.json.dailySongs) && home.json.dailySongs.length >= 24, `Expected >=24 dailySongs, got ${home.json.dailySongs && home.json.dailySongs.length}`);
    assert(home.json.dailySongs.some((s) => s && s.provider === 'ytmusic'), 'Expected dailySongs to include ytmusic tracks');
    assert(Array.isArray(home.json.playlists) && home.json.playlists.length > 0, 'Expected non-empty playlists');
    assert(Array.isArray(home.json.podcasts) && home.json.podcasts.length > 0, 'Expected non-empty hot podcasts');
    console.log(`[OK] /api/discover/home returned ${home.json.dailySongs.length} dailySongs, ${home.json.playlists.length} playlists & ${home.json.podcasts.length} podcasts`);

    // 5. Multi-provider Search
    const searchAll = await fetchJson(`${ctx.baseUrl}/api/search?keywords=${encodeURIComponent('Son Tung M-TP')}&provider=all&limit=18`);
    assert.strictEqual(searchAll.status, 200);
    assert(Array.isArray(searchAll.json.songs) && searchAll.json.songs.length >= 6, 'Expected multi-provider search results');
    const providersFound = new Set(searchAll.json.songs.map((s) => s.provider));
    assert(providersFound.size >= 2, `Expected tracks from multiple providers, got ${Array.from(providersFound).join(', ')}`);
    console.log(`[OK] /api/search?provider=all returned ${searchAll.json.songs.length} tracks from [${Array.from(providersFound).join(', ')}]`);

    // 6. YouTube Music song URL + /api/audio Range proxy
    const ytSong = searchAll.json.songs.find((s) => s.provider === 'ytmusic') || (await fetchJson(`${ctx.baseUrl}/api/ytmusic/search?keywords=Shape+of+You&limit=5`)).json.songs[0];
    assert(ytSong && ytSong.id, 'Expected a YT Music track from search');
    const ytUrlRes = await fetchJson(`${ctx.baseUrl}/api/ytmusic/song/url?id=${encodeURIComponent(ytSong.id)}`, { timeoutMs: 30000 });
    assert.strictEqual(ytUrlRes.status, 200);
    assert(ytUrlRes.json.url && /^https?:\/\//i.test(ytUrlRes.json.url), 'Expected playable YT Music URL');
    const ytAudio = await fetchAudioBytes(ctx.baseUrl, ytUrlRes.json.url, ytUrlRes.json.protocol);
    assert(ytAudio.totalBytes > 1000, `Expected YT Music audio > 1000 bytes, got ${ytAudio.totalBytes}`);
    console.log(`[OK] /api/ytmusic/song/url + /api/audio (${ytAudio.totalBytes} bytes, status=${ytAudio.status})`);

    // 7. SoundCloud song URL + /api/audio proxy
    const scSearch = await fetchJson(`${ctx.baseUrl}/api/soundcloud/search?keywords=${encodeURIComponent('lofi chill')}&limit=8`);
    assert.strictEqual(scSearch.status, 200);
    assert(Array.isArray(scSearch.json.songs) && scSearch.json.songs.length > 0, 'Expected SoundCloud search results');
    let scUrlRes = null;
    for (const candidate of scSearch.json.songs.slice(0, 4)) {
      const attempt = await fetchJson(`${ctx.baseUrl}/api/soundcloud/song/url?id=${encodeURIComponent(candidate.id)}`, { timeoutMs: 25000 });
      if (attempt.status === 200 && attempt.json && attempt.json.url) {
        scUrlRes = attempt;
        break;
      }
    }
    assert(scUrlRes && scUrlRes.json.url, 'Expected playable SoundCloud URL');
    const scAudio = await fetchAudioBytes(ctx.baseUrl, scUrlRes.json.url, scUrlRes.json.protocol);
    assert(scAudio.totalBytes > 1000, `Expected SoundCloud audio > 1000 bytes, got ${scAudio.totalBytes}`);
    console.log(`[OK] /api/soundcloud/song/url (${scUrlRes.json.protocol}) + /api/audio (${scAudio.totalBytes} bytes, status=${scAudio.status})`);

    // 8. NhacCuaTui song URL + /api/audio Range proxy
    const nctSearch = await fetchJson(`${ctx.baseUrl}/api/nct/search?keywords=${encodeURIComponent('Son Tung M-TP')}&limit=6`);
    assert.strictEqual(nctSearch.status, 200);
    assert(Array.isArray(nctSearch.json.songs) && nctSearch.json.songs.length > 0, 'Expected NCT search results');
    let nctUrlRes = null;
    for (const candidate of nctSearch.json.songs.slice(0, 4)) {
      const attempt = await fetchJson(`${ctx.baseUrl}/api/nct/song/url?id=${encodeURIComponent(candidate.id)}`);
      if (attempt.status === 200 && attempt.json && attempt.json.url && !attempt.json.vipOnly) {
        nctUrlRes = attempt;
        break;
      }
    }
    assert(nctUrlRes && nctUrlRes.json.url, 'Expected playable NCT URL');
    const nctAudio = await fetchAudioBytes(ctx.baseUrl, nctUrlRes.json.url, nctUrlRes.json.protocol);
    assert(nctAudio.totalBytes > 1000, `Expected NCT audio > 1000 bytes, got ${nctAudio.totalBytes}`);
    console.log(`[OK] /api/nct/song/url + /api/audio (${nctAudio.totalBytes} bytes, status=${nctAudio.status})`);

    // 9. Lyrics (NCT synced LRC + LRCLIB for YT Music)
    const nctLyric = await fetchJson(`${ctx.baseUrl}/api/lyric?provider=nct&id=vtEybe9NxLw7`);
    assert.strictEqual(nctLyric.status, 200);
    assert.strictEqual(nctLyric.json.synced, true);
    assert(typeof nctLyric.json.lyric === 'string' && nctLyric.json.lyric.includes('[00:'), 'Expected synced NCT LRC starting with [00:');
    console.log('[OK] /api/lyric?provider=nct&id=vtEybe9NxLw7 returned synced LRC');

    const ytLyric = await fetchJson(`${ctx.baseUrl}/api/lyric?provider=ytmusic&name=${encodeURIComponent('Shape of You')}&artist=${encodeURIComponent('Ed Sheeran')}`);
    assert.strictEqual(ytLyric.status, 200);
    assert.strictEqual(ytLyric.json.synced, true);
    assert.strictEqual(ytLyric.json.source, 'lrclib');
    assert(typeof ytLyric.json.lyric === 'string' && ytLyric.json.lyric.includes('['), 'Expected synced LRCLIB LRC');
    console.log('[OK] /api/lyric?provider=ytmusic&name=Shape+of+You returned synced LRCLIB LRC');

    // 10. Public Playlist Import (POST /api/playlist/import)
    const ytPlaylist = (home.json.playlists || []).find((p) => p.provider === 'ytmusic' && p.id);
    const importUrl = ytPlaylist
      ? `https://music.youtube.com/playlist?list=${encodeURIComponent(String(ytPlaylist.id).replace(/^VL/, ''))}`
      : 'https://www.youtube.com/playlist?list=PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj';
    const imported = await fetchJson(`${ctx.baseUrl}/api/playlist/import`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: importUrl }),
      timeoutMs: 25000,
    });
    assert.strictEqual(imported.status, 200);
    assert.strictEqual(imported.json.ok, true);
    assert.strictEqual(imported.json.provider, 'ytmusic');
    assert(Array.isArray(imported.json.tracks) && imported.json.tracks.length > 0, 'Expected imported playlist tracks');
    console.log(`[OK] POST /api/playlist/import imported ${imported.json.tracks.length} tracks from ${imported.json.provider}`);

    // 11. Unified /api/song/url, /api/spotify/song/url fallback match, /api/playlist/tracks slicing
    const spotifyPlay = await fetchJson(
      `${ctx.baseUrl}/api/spotify/song/url?id=spotify-test-id&name=${encodeURIComponent('Shape of You')}&artist=${encodeURIComponent('Ed Sheeran')}`,
      { timeoutMs: 25000 }
    );
    assert.strictEqual(spotifyPlay.status, 200);
    assert.strictEqual(spotifyPlay.json.matchedFrom, 'spotify');
    assert.strictEqual(spotifyPlay.json.sourceMatch, true);
    assert.strictEqual(spotifyPlay.json.playable, true);
    assert(spotifyPlay.json.url && /^https?:\/\//i.test(spotifyPlay.json.url), 'Expected matched playable URL for Spotify track');
    console.log(`[OK] /api/spotify/song/url matched via ${spotifyPlay.json.fallbackProvider || spotifyPlay.json.source}`);

    const unifiedSong = await fetchJson(
      `${ctx.baseUrl}/api/song/url?provider=nct&id=${encodeURIComponent(nctSearch.json.songs[0].id)}&name=${encodeURIComponent(nctSearch.json.songs[0].name || '')}&artist=${encodeURIComponent(nctSearch.json.songs[0].artist || '')}&fallback=1`,
      { timeoutMs: 25000 }
    );
    assert.strictEqual(unifiedSong.status, 200);
    assert.strictEqual(unifiedSong.json.playable, true);
    assert(unifiedSong.json.url, 'Expected playable URL from unified /api/song/url');
    console.log(`[OK] /api/song/url resolved via ${unifiedSong.json.provider}`);

    const slicedPlaylist = await fetchJson(
      `${ctx.baseUrl}/api/playlist/tracks?provider=ytmusic&id=${encodeURIComponent(imported.json.playlist.id || 'PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj')}&offset=2&limit=5`,
      { timeoutMs: 25000 }
    );
    assert.strictEqual(slicedPlaylist.status, 200);
    assert(Array.isArray(slicedPlaylist.json.tracks) && slicedPlaylist.json.tracks.length <= 5 && slicedPlaylist.json.tracks.length > 0);
    assert.strictEqual(slicedPlaylist.json.offset, 2);
    console.log(`[OK] /api/playlist/tracks offset/limit slicing returned ${slicedPlaylist.json.tracks.length} tracks`);

    // 12. Podcasts & Weather Radio (Vietnamese localized)
    const podSearch = await fetchJson(`${ctx.baseUrl}/api/podcast/search?keywords=${encodeURIComponent('podcast vietnam')}&limit=6`, { timeoutMs: 20000 });
    assert.strictEqual(podSearch.status, 200);
    assert(Array.isArray(podSearch.json.podcasts), 'Expected podcasts array');
    console.log(`[OK] /api/podcast/search returned ${podSearch.json.podcasts.length} items`);

    const weather = await fetchJson(`${ctx.baseUrl}/api/weather/radio?city=Hanoi`, { timeoutMs: 25000 });
    assert.strictEqual(weather.status, 200);
    assert.strictEqual(weather.json.ok, true);
    assert(weather.json.weather && weather.json.radio && Array.isArray(weather.json.radio.songs), 'Expected weather radio payload');
    assert(!/[\u4e00-\u9fff]/.test(JSON.stringify(weather.json.radio.title + weather.json.radio.subtitle)), 'Weather radio text must not contain Chinese characters');
    console.log(`[OK] /api/weather/radio (${weather.json.radio.title}) returned ${weather.json.radio.songs.length} songs`);
    }

    // 13. Extra SSRF edge cases + DNS rebinding + new backend routes
    for (const edgeUrl of ['http://0.0.0.0/', 'http://[::ffff:127.0.0.1]/', 'http://127.0.0.1.nip.io/secret']) {
      const rAudio = await fetch(`${ctx.baseUrl}/api/audio?url=${encodeURIComponent(edgeUrl)}`);
      assert(rAudio.status === 400 || rAudio.status === 403, `Expected 400/403 for audio ${edgeUrl}, got ${rAudio.status}`);
      const rCover = await fetch(`${ctx.baseUrl}/api/cover?url=${encodeURIComponent(edgeUrl)}`);
      assert(rCover.status === 400 || rCover.status === 403, `Expected 400/403 for cover ${edgeUrl}, got ${rCover.status}`);
    }
    const beatmapSsrf = await fetchJson(`${ctx.baseUrl}/api/podcast/dj-beatmap?url=${encodeURIComponent('http://127.0.0.1.nip.io/secret.mp3')}`);
    assert(beatmapSsrf.status === 400 || beatmapSsrf.status === 403, `Expected 400/403 for dj-beatmap SSRF, got ${beatmapSsrf.status}`);
    console.log('[OK] SSRF edge cases (0.0.0.0, ::ffff:127.0.0.1, 127.0.0.1.nip.io) blocked');

    const myPodItems = await fetchJson(`${ctx.baseUrl}/api/podcast/my/items`);
    assert.strictEqual(myPodItems.status, 200);
    assert.strictEqual(myPodItems.json.ok, true);
    assert(Array.isArray(myPodItems.json.items));
    assert.strictEqual(myPodItems.json.itemType, 'radio');
    console.log('[OK] /api/podcast/my/items returned empty radio items contract');

    if (process.env.MINERADIO_SKIP_LIVE_TESTS !== '1') {
      const ytAlbum = await fetchJson(`${ctx.baseUrl}/api/album/detail?provider=ytmusic&id=MPREb_wu5shzfVUs3`, { timeoutMs: 25000 });
      assert.strictEqual(ytAlbum.status, 200);
      assert.strictEqual(ytAlbum.json.provider, 'ytmusic');
      assert(ytAlbum.json.album && ytAlbum.json.album.id === 'MPREb_wu5shzfVUs3', 'Expected ytmusic album detail');
      assert(Array.isArray(ytAlbum.json.songs) && ytAlbum.json.songs.length > 0, 'Expected ytmusic album songs');
      console.log(`[OK] /api/album/detail?provider=ytmusic returned ${ytAlbum.json.songs.length} songs`);
    }
  } finally {
    await stopTestServer(ctx);
  }

  await runSecurityAndHlsUnitTests();
  console.log('[PASS] All server-new-backends integration & security assertions passed!');
}

async function runSecurityAndHlsUnitTests() {
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'mineradio-unit-srv-'));
  const savedEnv = {
    PORT: process.env.PORT,
    HOST: process.env.HOST,
    MINERADIO_BEAT_CACHE_DIR: process.env.MINERADIO_BEAT_CACHE_DIR,
    CUEFIELD_FEEDBACK_FILE: process.env.CUEFIELD_FEEDBACK_FILE,
    MINERADIO_LISTEN_SYNC_FILE: process.env.MINERADIO_LISTEN_SYNC_FILE,
  };
  process.env.PORT = '0';
  process.env.HOST = '127.0.0.1';
  process.env.MINERADIO_BEAT_CACHE_DIR = path.join(tempDir, 'beatmaps');
  process.env.CUEFIELD_FEEDBACK_FILE = path.join(tempDir, 'cuefield-feedback.jsonl');
  process.env.MINERADIO_LISTEN_SYNC_FILE = path.join(tempDir, 'listen-sync-journal.json');

  const server = require('../server');
  if (!server.listening) {
    await new Promise((resolve) => server.once('listening', resolve));
  }
  const addr = server.address();
  const baseUrl = `http://127.0.0.1:${addr.port}`;

  const origDnsLookup = dns.lookup;
  const origGlobalFetch = globalThis.fetch;
  const djAnalyzer = require('../dj-analyzer');
  const origDjFetch = djAnalyzer._test.runtime.fetch;

  try {
    // Mock DNS: public-cdn.example.com -> 93.184.216.34; rebind/dual-stack -> private IP
    dns.lookup = async (hostname, opts) => {
      const h = String(hostname || '').toLowerCase();
      if (h === 'public-cdn.example.com') {
        return [{ address: '93.184.216.34', family: 4 }];
      }
      if (h === 'rebind-test.example.com') {
        return [{ address: '127.0.0.1', family: 4 }];
      }
      if (h === 'dual-stack.example.com') {
        return [
          { address: '93.184.216.34', family: 4 },
          { address: '10.0.0.5', family: 4 },
        ];
      }
      if (h === 'empty-dns.example.com') {
        return [];
      }
      return origDnsLookup.call(dns, hostname, opts);
    };

    // 1. DNS Rebinding SSRF checks
    assert.strictEqual(await server._test.isSafePublicHostAndUrl('https://public-cdn.example.com/track.mp3'), true);
    assert.strictEqual(await server._test.isSafePublicHostAndUrl('https://rebind-test.example.com/secret.mp3'), false);
    assert.strictEqual(await server._test.isSafePublicHostAndUrl('https://dual-stack.example.com/secret.mp3'), false);
    assert.strictEqual(await server._test.isSafePublicHostAndUrl('https://empty-dns.example.com/secret.mp3'), false);

    // Mock globalThis.fetch for redirect + HLS manifest tests (preserving real local requests to baseUrl)
    const manifests = {
      'https://public-cdn.example.com/evil-seg.m3u8':
        '#EXTM3U\n#EXTINF:5,\nhttp://127.0.0.1:9000/seg.ts\n',
      'https://public-cdn.example.com/evil-key.m3u8':
        '#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI="http://169.254.169.254/latest/meta-data/"\n#EXTINF:5,\nhttps://public-cdn.example.com/seg1.ts\n',
      'https://public-cdn.example.com/evil-map.m3u8':
        '#EXTM3U\n#EXT-X-MAP:URI="http://rebind-test.example.com/init.mp4"\n#EXTINF:5,\nhttps://public-cdn.example.com/seg1.ts\n',
      'https://public-cdn.example.com/good/index.m3u8':
        '#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI="keys/k.key"\n#EXTINF:5,\nseg0.ts\n',
    };

    globalThis.fetch = async (input, init) => {
      const target = typeof input === 'string' ? input : (input && input.url) || '';
      if (target.startsWith(baseUrl)) {
        return origGlobalFetch(input, init);
      }
      if (target === 'https://public-cdn.example.com/redir-to-private.mp3') {
        return new Response('', {
          status: 302,
          headers: { Location: 'http://rebind-test.example.com/internal.mp3' },
        });
      }
      if (Object.prototype.hasOwnProperty.call(manifests, target)) {
        return new Response(manifests[target], {
          status: 200,
          headers: { 'Content-Type': 'application/vnd.apple.mpegurl' },
        });
      }
      throw new Error(`Unexpected mocked fetch: ${target}`);
    };

    // HTTP /api/audio & /api/cover reject DNS-rebound hostname and unsafe 302 redirect
    const rebindAudio = await origGlobalFetch(`${baseUrl}/api/audio?url=${encodeURIComponent('https://rebind-test.example.com/a.mp3')}`);
    assert.strictEqual(rebindAudio.status, 403);
    const rebindCover = await origGlobalFetch(`${baseUrl}/api/cover?url=${encodeURIComponent('https://rebind-test.example.com/a.jpg')}`);
    assert.strictEqual(rebindCover.status, 403);
    const redirAudio = await origGlobalFetch(`${baseUrl}/api/audio?url=${encodeURIComponent('https://public-cdn.example.com/redir-to-private.mp3')}`);
    assert.strictEqual(redirAudio.status, 403);
    console.log('[OK] DNS rebinding & 302 redirect SSRF blocked with HTTP 403');

    // 2. HLS .m3u8 manifest URI validation
    for (const evilUrl of [
      'https://public-cdn.example.com/evil-seg.m3u8',
      'https://public-cdn.example.com/evil-key.m3u8',
      'https://public-cdn.example.com/evil-map.m3u8',
    ]) {
      const hlsRes = await origGlobalFetch(`${baseUrl}/api/audio?url=${encodeURIComponent(evilUrl)}&protocol=hls`);
      assert.strictEqual(hlsRes.status, 403, `Expected 403 for ${evilUrl}, got ${hlsRes.status}`);
      const hlsText = await hlsRes.text();
      assert.strictEqual(hlsText, 'BLOCKED_UNSAFE_HLS_MANIFEST_URI');
    }
    const validManifest = await server._test.validateHlsManifestSafety('https://public-cdn.example.com/good/index.m3u8');
    assert.strictEqual(validManifest.finalUrl, 'https://public-cdn.example.com/good/index.m3u8');

    // Verify ffmpeg protocol whitelist excludes file/https/tls and internal HLS proxy blocks nested/302 SSRF
    const ffArgs = server._test.buildHlsFfmpegArgs('http://127.0.0.1:9999/hls?token=abc&u=test');
    const wlIdx = ffArgs.indexOf('-protocol_whitelist');
    assert(wlIdx >= 0 && ffArgs[wlIdx + 1] === 'http,tcp', `protocol_whitelist must be http,tcp, got ${ffArgs[wlIdx + 1]}`);
    assert(!String(ffArgs[wlIdx + 1]).includes('file'), 'protocol_whitelist must not allow file protocol');

    const { token, session, localManifestUrl } = await server._test.createHlsProxySessionUrl('https://public-cdn.example.com/master.m3u8');
    try {
      manifests['https://public-cdn.example.com/master.m3u8'] =
        '#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=128000\nhttps://public-cdn.example.com/child-evil.m3u8\n';
      manifests['https://public-cdn.example.com/child-evil.m3u8'] =
        '#EXTM3U\n#EXTINF:5,\nhttp://127.0.0.1:8080/internal-seg.ts\n';

      const masterProxyRes = await origGlobalFetch(localManifestUrl);
      assert.strictEqual(masterProxyRes.status, 200);
      const rewrittenMaster = await masterProxyRes.text();
      assert(rewrittenMaster.includes('/hls?token='), 'master playlist URIs must be rewritten to local proxy');
      const childMatch = rewrittenMaster.match(/http:\/\/127\.0\.0\.1:\d+\/hls\?[^\r\n]+/);
      assert(childMatch, 'rewritten child m3u8 proxy URL must exist');

      const childProxyRes = await origGlobalFetch(childMatch[0]);
      assert.strictEqual(childProxyRes.status, 403, 'nested child m3u8 with private IP must be blocked with 403');
      assert(session.blockedError && session.blockedError.code === 'SSRF_BLOCKED');

      // 302 redirect on a segment inside proxy must also be blocked with 403
      const segProxyUrl = localManifestUrl.replace(
        encodeURIComponent('https://public-cdn.example.com/master.m3u8'),
        encodeURIComponent('https://public-cdn.example.com/redir-to-private.mp3')
      );
      const segProxyRes = await origGlobalFetch(segProxyUrl);
      assert.strictEqual(segProxyRes.status, 403, '302 redirect on segment to private IP must be blocked with 403');

      // Extensionless sub-playlist with text/plain Content-Type must be sniffed by #EXTM3U magic and blocked with 403
      const origPlainFetch = globalThis.fetch;
      globalThis.fetch = async (input, init) => {
        const target = typeof input === 'string' ? input : (input && input.url) || '';
        if (target === 'https://public-cdn.example.com/variant?id=1') {
          return new Response('#EXTM3U\n#EXT-X-PART:URI="http://169.254.169.254/part.ts"\n#EXTINF:5,\nhttps://public-cdn.example.com/seg1.ts\n', {
            status: 200,
            headers: { 'Content-Type': 'text/plain' },
          });
        }
        return origPlainFetch(input, init);
      };
      try {
        session.blockedError = null;
        const extlessProxyUrl = localManifestUrl.replace(
          encodeURIComponent('https://public-cdn.example.com/master.m3u8'),
          encodeURIComponent('https://public-cdn.example.com/variant?id=1')
        );
        const extlessRes = await origGlobalFetch(extlessProxyUrl);
        assert.strictEqual(extlessRes.status, 403, 'extensionless text/plain #EXTM3U sub-playlist must be sniffed and blocked with 403');
        assert(session.blockedError && session.blockedError.code === 'SSRF_BLOCKED');
      } finally {
        globalThis.fetch = origPlainFetch;
      }
    } finally {
      server._test.hlsProxySessions.delete(token);
    }
    console.log('[OK] HLS .m3u8 manifest URI validation, http,tcp whitelist, nested m3u8 & 302 segment proxy SSRF blocked with 403');

    // 3. resolveFfmpegBinary + HLS Range 206 seek + bounded LRU cache
    const ffmpegBin = server._test.resolveFfmpegBinary();
    assert(ffmpegBin && typeof ffmpegBin === 'string', 'resolveFfmpegBinary must return binary path');
    if (ffmpegBin !== 'ffmpeg') {
      assert.strictEqual(fs.existsSync(ffmpegBin), true, 'resolved ffmpeg binary must exist on disk');
    }

    server._test.hlsAudioCache.clear();
    const cachedHlsUrl = 'https://public-cdn.example.com/cached-track/index.m3u8';
    const sampleAudio = Buffer.from('0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz');
    server._test.setCachedHlsAudio(cachedHlsUrl, sampleAudio);

    const rangeRes = await origGlobalFetch(`${baseUrl}/api/audio?url=${encodeURIComponent(cachedHlsUrl)}&protocol=hls`, {
      headers: { Range: 'bytes=10-29' },
    });
    assert.strictEqual(rangeRes.status, 206);
    assert.strictEqual(rangeRes.headers.get('accept-ranges'), 'bytes');
    assert.strictEqual(rangeRes.headers.get('content-range'), `bytes 10-29/${sampleAudio.length}`);
    const rangeBuf = Buffer.from(await rangeRes.arrayBuffer());
    assert.strictEqual(rangeBuf.toString('utf8'), 'ABCDEFGHIJKLMNOPQRST');

    const badRangeRes = await origGlobalFetch(`${baseUrl}/api/audio?url=${encodeURIComponent(cachedHlsUrl)}&protocol=hls`, {
      headers: { Range: 'bytes=9999-' },
    });
    assert.strictEqual(badRangeRes.status, 416);

    // LRU eviction (max 4 entries)
    for (let i = 1; i <= 5; i += 1) {
      server._test.setCachedHlsAudio(`https://public-cdn.example.com/lru-${i}.m3u8`, Buffer.alloc(1024, i));
    }
    assert.strictEqual(server._test.hlsAudioCache.size, 4);
    assert.strictEqual(server._test.hlsAudioCache.has(cachedHlsUrl), false, 'oldest cache entry must be evicted');
    server._test.hlsAudioCache.clear();
    console.log('[OK] HLS Range 206 seek, 416 out-of-range, and 4-entry LRU cache verified');

    // 4. dj-analyzer SSRF protection & host-aware Referers
    assert.strictEqual(await djAnalyzer._test.isSafePublicHostAndUrl('http://127.0.0.1/test.mp3'), false);
    assert.strictEqual(await djAnalyzer._test.isSafePublicHostAndUrl('https://rebind-test.example.com/test.mp3'), false);
    assert.strictEqual(await djAnalyzer._test.isSafePublicHostAndUrl('https://public-cdn.example.com/test.mp3'), true);

    await assert.rejects(
      () => djAnalyzer.analyzePodcastDjStream('http://127.0.0.1/test.mp3', { durationSec: 120 }),
      (e) => e.code === 'SSRF_BLOCKED'
    );
    await assert.rejects(
      () => djAnalyzer.analyzePodcastDjIntro('https://rebind-test.example.com/test.mp3', { durationSec: 120 }),
      (e) => e.code === 'SSRF_BLOCKED'
    );
    await assert.rejects(
      () => djAnalyzer.analyzePodcastDjRangeSamples('https://rebind-test.example.com/test.mp3', { durationSec: 8000 }),
      (e) => e.code === 'SSRF_BLOCKED'
    );

    djAnalyzer._test.runtime.fetch = async (u) => {
      if (u === 'https://public-cdn.example.com/redir.mp3') {
        return new Response('', { status: 302, headers: { Location: 'http://10.0.0.1/secret.mp3' } });
      }
      throw new Error(`Unexpected dj-analyzer fetch: ${u}`);
    };
    await assert.rejects(
      () => djAnalyzer.decodePodcastDjEnergyRange('https://public-cdn.example.com/redir.mp3', {}),
      (e) => e.code === 'SSRF_BLOCKED'
    );

    assert.strictEqual(
      djAnalyzer._test.audioFetchHeadersFor('https://stream.nhaccuatui.com/a.mp3').Referer,
      'https://www.nhaccuatui.com/'
    );
    assert.strictEqual(
      djAnalyzer._test.audioFetchHeadersFor('https://cf-media.sndcdn.com/a.mp3').Referer,
      'https://soundcloud.com/'
    );
    assert.strictEqual(
      djAnalyzer._test.audioFetchHeadersFor('https://rr1.googlevideo.com/videoplayback').Referer,
      undefined
    );
    console.log('[OK] dj-analyzer SSRF protection, redirect validation, and host-aware Referers verified');

    // 5. IPv4-compatible IPv6 / NAT64 SSRF, bounded >2MB HLS manifest, /api/audio drain & idempotent reader.cancel()
    for (const badV6Url of [
      'http://[::127.0.0.1]/a.mp3',
      'http://[::7f00:1]/a.mp3',
      'http://[64:ff9b::127.0.0.1]/a.mp3',
    ]) {
      assert.strictEqual(server._test.isSafePublicHttpUrl(badV6Url), false, `Expected isSafePublicHttpUrl=false for ${badV6Url}`);
      const blockedRes = await origGlobalFetch(`${baseUrl}/api/audio?url=${encodeURIComponent(badV6Url)}`);
      assert.strictEqual(blockedRes.status, 403, `Expected 403 for ${badV6Url}, got ${blockedRes.status}`);
    }

    let hugeCancelCalls = 0;
    let streamAbortCancelCalls = 0;
    let streamErrorCancelCalls = 0;
    const prevFetch = globalThis.fetch;
    globalThis.fetch = async (input, init) => {
      const target = typeof input === 'string' ? input : (input && input.url) || '';
      if (target === 'https://public-cdn.example.com/huge.m3u8') {
        let sent = 0;
        const body = new ReadableStream({
          pull(controller) {
            const chunk = Buffer.alloc(512 * 1024, 0x41);
            controller.enqueue(sent === 0 ? Buffer.concat([Buffer.from('#EXTM3U\n'), chunk]) : chunk);
            sent += 1;
          },
          cancel() {
            hugeCancelCalls += 1;
          },
        });
        return new Response(body, { status: 200, headers: { 'Content-Type': 'application/vnd.apple.mpegurl' } });
      }
      if (target === 'https://public-cdn.example.com/backpressure-abort.mp3') {
        let count = 0;
        const body = new ReadableStream({
          async pull(controller) {
            count += 1;
            if (count > 2000) {
              controller.close();
              return;
            }
            if (count > 128) {
              await new Promise((r) => setTimeout(r, 5));
            }
            controller.enqueue(Buffer.alloc(64 * 1024, 0x42));
          },
          cancel() {
            streamAbortCancelCalls += 1;
          },
        });
        return new Response(body, {
          status: 200,
          headers: { 'Content-Type': 'audio/mpeg', 'Content-Length': String(2000 * 64 * 1024) },
        });
      }
      if (target === 'https://public-cdn.example.com/upstream-error.mp3') {
        let pulls = 0;
        const chunk = Buffer.alloc(16 * 1024, 0x43);
        return {
          ok: true,
          status: 200,
          url: target,
          headers: new Headers({ 'Content-Type': 'audio/mpeg', 'Content-Length': '65536' }),
          body: {
            getReader() {
              return {
                async read() {
                  pulls += 1;
                  if (pulls === 1) return { done: false, value: chunk };
                  throw new Error('Simulated upstream read error');
                },
                async cancel() {
                  streamErrorCancelCalls += 1;
                },
              };
            },
          },
        };
      }
      return prevFetch(input, init);
    };

    try {
      const hugeRes = await origGlobalFetch(`${baseUrl}/api/audio?url=${encodeURIComponent('https://public-cdn.example.com/huge.m3u8')}&protocol=hls`);
      assert.strictEqual(hugeRes.status, 502);
      await hugeRes.text();
      assert.strictEqual(hugeCancelCalls, 1, `Expected bounded reader cancel once, got ${hugeCancelCalls}`);

      const http = require('http');
      await new Promise((resolve, reject) => {
        const req = http.get(`${baseUrl}/api/audio?url=${encodeURIComponent('https://public-cdn.example.com/backpressure-abort.mp3')}`, (res) => {
          assert.strictEqual(res.statusCode, 200);
          let bytes = 0;
          let pausedOnce = false;
          res.on('data', (chunk) => {
            bytes += chunk.length;
            if (!pausedOnce && bytes >= 64 * 1024) {
              pausedOnce = true;
              res.pause();
              setTimeout(() => {
                res.resume();
                setTimeout(() => {
                  res.destroy();
                  resolve();
                }, 40);
              }, 40);
            }
          });
          res.on('error', () => resolve());
        });
        req.on('error', reject);
      });
      const waitForCount = async (getter, targetCount = 1, timeoutMs = 2000) => {
        const deadline = Date.now() + timeoutMs;
        while (getter() < targetCount && Date.now() < deadline) {
          await new Promise((r) => setTimeout(r, 25));
        }
        await new Promise((r) => setTimeout(r, 50));
      };

      await waitForCount(() => streamAbortCancelCalls, 1);
      assert.strictEqual(streamAbortCancelCalls, 1, `Expected idempotent reader.cancel() === 1 on abort, got ${streamAbortCancelCalls}`);

      await new Promise((resolve) => {
        const req = http.get(`${baseUrl}/api/audio?url=${encodeURIComponent('https://public-cdn.example.com/upstream-error.mp3')}`, (res) => {
          res.on('data', () => {});
          res.on('error', () => resolve());
          res.on('end', () => resolve());
          res.on('close', () => resolve());
        });
        req.on('error', () => resolve());
      });
      await waitForCount(() => streamErrorCancelCalls, 1);
      assert.strictEqual(streamErrorCancelCalls, 1, `Expected reader.cancel() === 1 on upstream error, got ${streamErrorCancelCalls}`);
      console.log('[OK] IPv4-compat/NAT64 SSRF, bounded HLS manifest, backpressure drain & idempotent reader.cancel() verified');
    } finally {
      globalThis.fetch = prevFetch;
    }
  } finally {
    dns.lookup = origDnsLookup;
    globalThis.fetch = origGlobalFetch;
    djAnalyzer._test.runtime.fetch = origDjFetch;
    await new Promise((resolve) => server.close(() => resolve()));
    for (const [k, v] of Object.entries(savedEnv)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
    try { fs.rmSync(tempDir, { recursive: true, force: true }); } catch (_) {}
  }
}

run().catch((err) => {
  console.error('[FAIL]', err && err.stack ? err.stack : err);
  process.exit(1);
});
