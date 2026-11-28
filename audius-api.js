'use strict';

const AUDIUS_DISCOVERY_API = 'https://api.audius.co';
const AUDIUS_FALLBACK_HOST = 'https://discoveryprovider.audius.co';
const AUDIUS_APP_NAME = 'MineradioGlobal';
const USER_AGENT = 'Mineradio-Global/3.0.0';
const DISCOVERY_CACHE_TTL_MS = 15 * 60 * 1000;
const REQUEST_TIMEOUT_MS = 10000;

let discoveryCache = {
  host: '',
  expiresAt: 0,
};
let discoveryInflight = null;

function createAudiusError(code, message, extra = {}) {
  const err = new Error(message);
  err.code = code;
  Object.assign(err, extra);
  return err;
}

function normalizeText(value) {
  return String(value == null ? '' : value).replace(/\s+/g, ' ').trim();
}

function isPrivateOrUnsafeHost(hostname) {
  const host = String(hostname || '').toLowerCase().replace(/^\[|\]$/g, '');
  if (!host) return true;
  if (host === 'localhost' || host.endsWith('.localhost') || host === '0.0.0.0') return true;
  if (host === '::1' || host.startsWith('fe80:') || host.startsWith('fc') || host.startsWith('fd')) {
    return true;
  }
  const ipv4Match = host.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/);
  if (ipv4Match) {
    const a = Number(ipv4Match[1]);
    const b = Number(ipv4Match[2]);
    if (a === 10 || a === 127 || a === 0) return true;
    if (a === 169 && b === 254) return true;
    if (a === 172 && b >= 16 && b <= 31) return true;
    if (a === 192 && b === 168) return true;
  }
  return false;
}

function sanitizeHttpUrl(rawUrl, fallback = '') {
  const input = normalizeText(rawUrl);
  if (!input) return fallback;
  try {
    const parsed = new URL(input);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return fallback;
    if (parsed.username || parsed.password) return fallback;
    if (isPrivateOrUnsafeHost(parsed.hostname)) return fallback;
    return parsed.toString();
  } catch {
    return fallback;
  }
}

function assertValidHttpUrl(rawUrl, label = 'URL') {
  const safe = sanitizeHttpUrl(rawUrl, '');
  if (!safe) {
    throw createAudiusError('AUDIUS_INVALID_URL', `Invalid or unsafe ${label}.`);
  }
  return safe;
}

function isValidAudiusId(value) {
  return /^[a-zA-Z0-9_-]{1,64}$/.test(normalizeText(value));
}

async function fetchWithTimeout(url, options = {}) {
  const safeUrl = assertValidHttpUrl(url, 'Audius URL');
  const timeoutMs = Number(options.timeoutMs || REQUEST_TIMEOUT_MS);
  try {
    return await fetch(safeUrl, {
      method: options.method || 'GET',
      redirect: options.redirect || 'follow',
      headers: {
        'User-Agent': USER_AGENT,
        Accept: 'application/json, text/plain, */*',
        ...(options.headers || {}),
      },
      signal: AbortSignal.timeout(timeoutMs),
    });
  } catch (err) {
    if (err && (err.name === 'TimeoutError' || err.name === 'AbortError' || err.code === 'ABORT_ERR')) {
      throw createAudiusError('AUDIUS_TIMEOUT', `Audius request timed out (${timeoutMs}ms).`, { cause: err });
    }
    throw err;
  }
}

async function getDiscoveryHost(forceRefresh = false) {
  const now = Date.now();
  if (!forceRefresh && discoveryCache.host && now < discoveryCache.expiresAt) {
    return discoveryCache.host;
  }
  if (!forceRefresh && discoveryInflight) {
    return discoveryInflight;
  }

  const task = (async () => {
    let chosenHost = AUDIUS_FALLBACK_HOST;
    try {
      const res = await fetchWithTimeout(AUDIUS_DISCOVERY_API);
      if (res.ok) {
        const json = await res.json();
        const hosts = Array.isArray(json && json.data) ? json.data : [];
        for (const candidate of hosts) {
          const safe = sanitizeHttpUrl(candidate, '');
          if (safe) {
            chosenHost = safe.replace(/\/+$/, '');
            break;
          }
        }
      }
    } catch {
      chosenHost = AUDIUS_FALLBACK_HOST;
    }

    discoveryCache = {
      host: chosenHost,
      expiresAt: Date.now() + DISCOVERY_CACHE_TTL_MS,
    };
    return chosenHost;
  })();

  if (!forceRefresh) {
    discoveryInflight = task;
  }
  try {
    return await task;
  } finally {
    if (discoveryInflight === task) {
      discoveryInflight = null;
    }
  }
}

function buildAudiusApiUrl(host, path, params = {}) {
  const base = assertValidHttpUrl(host, 'Audius discovery host').replace(/\/+$/, '');
  const cleanPath = String(path || '').startsWith('/') ? path : `/${path}`;
  const url = new URL(`${base}${cleanPath}`);
  url.searchParams.set('app_name', AUDIUS_APP_NAME);
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null && v !== '') {
      url.searchParams.set(k, String(v));
    }
  }
  return url.toString();
}

async function fetchAudiusJson(path, params = {}) {
  const host = await getDiscoveryHost(false);
  const candidates = host === AUDIUS_FALLBACK_HOST ? [host] : [host, AUDIUS_FALLBACK_HOST];

  let lastErr = null;
  for (let i = 0; i < candidates.length; i += 1) {
    const currentHost = candidates[i];
    const targetUrl = buildAudiusApiUrl(currentHost, path, params);
    try {
      const res = await fetchWithTimeout(targetUrl);
      if (!res.ok) {
        const err = createAudiusError(
          res.status === 404 ? 'AUDIUS_NOT_FOUND' : 'AUDIUS_API_ERROR',
          `Audius API returned HTTP ${res.status}.`,
          { status: res.status, url: targetUrl }
        );
        if (res.status >= 500 && i < candidates.length - 1) {
          lastErr = err;
          continue;
        }
        throw err;
      }
      return await res.json();
    } catch (err) {
      lastErr = err;
      if (i < candidates.length - 1 && (!err.status || err.status >= 500)) {
        continue;
      }
      throw err;
    }
  }
  throw lastErr || createAudiusError('AUDIUS_API_ERROR', 'Audius API request failed.');
}

function pickAudiusArtwork(artwork) {
  if (!artwork) return '';
  if (typeof artwork === 'string') return sanitizeHttpUrl(artwork, '');
  if (typeof artwork !== 'object') return '';
  return (
    sanitizeHttpUrl(artwork['480x480'], '') ||
    sanitizeHttpUrl(artwork['1000x1000'], '') ||
    sanitizeHttpUrl(artwork['150x150'], '') ||
    ''
  );
}

function extractAudiusTags(raw) {
  const tagSet = new Set();
  if (typeof raw.tags === 'string' && raw.tags.trim()) {
    for (const part of raw.tags.split(',')) {
      const t = normalizeText(part);
      if (t) tagSet.add(t);
    }
  } else if (Array.isArray(raw.tags)) {
    for (const part of raw.tags) {
      const t = normalizeText(part);
      if (t) tagSet.add(t);
    }
  }
  const genre = normalizeText(raw.genre);
  if (genre) tagSet.add(genre);
  return Array.from(tagSet);
}

function mapAudiusTrack(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const id = normalizeText(raw.id || raw.track_id);
  if (!id) return null;

  const user = raw.user && typeof raw.user === 'object' ? raw.user : null;
  const artistName = normalizeText((user && (user.name || user.handle)) || 'Audius');
  const artistId = normalizeText((user && user.id) || raw.user_id || '');
  const title = normalizeText(raw.title);
  const cover = pickAudiusArtwork(raw.artwork);
  const durationMs = Math.max(0, Math.round(Number(raw.duration || 0) * 1000));
  const albumBacklink = raw.album_backlink && typeof raw.album_backlink === 'object' ? raw.album_backlink : null;
  const album = normalizeText((albumBacklink && albumBacklink.playlist_name) || '');
  const albumId = normalizeText((albumBacklink && albumBacklink.playlist_id) || '');

  let permalink = '';
  if (raw.permalink) {
    const rawLink = String(raw.permalink).trim();
    permalink = /^https?:\/\//i.test(rawLink)
      ? sanitizeHttpUrl(rawLink, '')
      : sanitizeHttpUrl(`https://audius.co${rawLink.startsWith('/') ? '' : '/'}${rawLink}`, '');
  }

  const playable = raw.is_streamable !== false && !raw.is_delete && !raw.is_stream_gated;
  const tags = extractAudiusTags(raw);

  const track = {
    id,
    provider: 'audius',
    source: 'audius',
    providerSongId: id,
    name: title,
    title,
    artist: artistName,
    artists: artistName ? [{ id: artistId, name: artistName }] : [],
    album,
    albumId,
    cover,
    picUrl: cover,
    duration: durationMs,
    dt: durationMs,
    playable,
    url: permalink,
    isLiveStream: false,
  };
  if (tags.length > 0) {
    track.tags = tags;
  }
  return track;
}

function mapAudiusPlaylistSummary(raw, fallbackTracks = []) {
  const pl = raw && typeof raw === 'object' ? raw : {};
  const user = pl.user && typeof pl.user === 'object' ? pl.user : null;
  const cover = pickAudiusArtwork(pl.artwork) || (fallbackTracks[0] && fallbackTracks[0].cover) || '';
  const rawPermalink = normalizeText(pl.permalink);
  const url = rawPermalink
    ? sanitizeHttpUrl(
        /^https?:\/\//i.test(rawPermalink)
          ? rawPermalink
          : `https://audius.co${rawPermalink.startsWith('/') ? '' : '/'}${rawPermalink}`,
        ''
      )
    : '';

  return {
    id: normalizeText(pl.id || pl.playlist_id),
    provider: 'audius',
    name: normalizeText(pl.playlist_name || pl.name || pl.title),
    cover,
    trackCount: Number(pl.track_count || fallbackTracks.length || 0),
    creator: normalizeText((user && (user.name || user.handle)) || 'Audius'),
    url,
  };
}

async function searchAudius(keywords, limit = 12) {
  const query = normalizeText(keywords);
  if (!query) {
    return { songs: [], tracks: [], total: 0, hasMore: false };
  }
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 12));
  const json = await fetchAudiusJson('/v1/tracks/search', {
    query,
    limit: safeLimit,
  });
  const list = Array.isArray(json && json.data) ? json.data : [];
  const songs = list.map(mapAudiusTrack).filter(Boolean).slice(0, safeLimit);
  return {
    songs,
    tracks: songs,
    total: songs.length,
    hasMore: false,
  };
}

async function getAudiusCharts(limit = 20, genre = '') {
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 20));
  const params = { limit: safeLimit };
  const cleanGenre = normalizeText(genre);
  if (cleanGenre) params.genre = cleanGenre;

  const [tracksRes, playlistsRes] = await Promise.all([
    fetchAudiusJson('/v1/tracks/trending', params),
    fetchAudiusJson('/v1/playlists/trending', { limit: 6 }).catch(() => ({ data: [] })),
  ]);

  const rawTracks = Array.isArray(tracksRes && tracksRes.data) ? tracksRes.data : [];
  const songs = rawTracks.map(mapAudiusTrack).filter(Boolean).slice(0, safeLimit);

  const rawPlaylists = Array.isArray(playlistsRes && playlistsRes.data) ? playlistsRes.data : [];
  const playlists = rawPlaylists
    .filter((pl) => pl && typeof pl === 'object')
    .map((pl) => {
      const embedded = Array.isArray(pl.tracks) ? pl.tracks.map(mapAudiusTrack).filter(Boolean) : [];
      return mapAudiusPlaylistSummary(pl, embedded);
    })
    .filter((pl) => pl.id);

  return {
    songs,
    tracks: songs,
    playlists,
  };
}

async function getAudiusPlaylist(playlistId) {
  const id = normalizeText(playlistId);
  if (!isValidAudiusId(id)) {
    throw createAudiusError('AUDIUS_INVALID_ID', 'Invalid Audius playlist ID.');
  }

  const json = await fetchAudiusJson(`/v1/playlists/${encodeURIComponent(id)}`);
  const rawList = Array.isArray(json && json.data) ? json.data[0] : (json && json.data);
  if (!rawList || typeof rawList !== 'object') {
    throw createAudiusError('AUDIUS_NOT_FOUND', 'Audius playlist not found.');
  }

  let rawTracks = Array.isArray(rawList.tracks) ? rawList.tracks : [];
  if (rawTracks.length === 0) {
    try {
      const tracksJson = await fetchAudiusJson(`/v1/playlists/${encodeURIComponent(id)}/tracks`);
      if (Array.isArray(tracksJson && tracksJson.data)) {
        rawTracks = tracksJson.data;
      }
    } catch {
      // Keep empty tracks array if sub-resource fails
    }
  }

  const tracks = rawTracks.map(mapAudiusTrack).filter(Boolean);
  return {
    kind: 'playlist',
    playlist: mapAudiusPlaylistSummary(rawList, tracks),
    tracks,
  };
}

async function probeAudiusStream(streamEndpoint) {
  const safeEndpoint = assertValidHttpUrl(streamEndpoint, 'Audius stream URL');

  try {
    const headRes = await fetchWithTimeout(safeEndpoint, {
      method: 'HEAD',
      redirect: 'follow',
    });
    if (headRes.ok) {
      const finalUrl = assertValidHttpUrl(headRes.url || safeEndpoint, 'Audius resolved stream URL');
      return {
        url: finalUrl,
        contentType: normalizeText(headRes.headers.get('content-type')) || 'audio/mpeg',
      };
    }
  } catch {
    // Fallback to Range GET probe below
  }

  const rangeRes = await fetchWithTimeout(safeEndpoint, {
    method: 'GET',
    redirect: 'follow',
    headers: { Range: 'bytes=0-1023' },
  });
  if (rangeRes.body && typeof rangeRes.body.cancel === 'function') {
    rangeRes.body.cancel().catch(() => {});
  }
  if (!rangeRes.ok) {
    throw createAudiusError(
      'AUDIUS_STREAM_UNAVAILABLE',
      `Audius stream probe failed (HTTP ${rangeRes.status}).`,
      { status: rangeRes.status }
    );
  }
  const finalUrl = assertValidHttpUrl(rangeRes.url || safeEndpoint, 'Audius resolved stream URL');
  return {
    url: finalUrl,
    contentType: normalizeText(rangeRes.headers.get('content-type')) || 'audio/mpeg',
  };
}

async function getAudiusSongUrl(trackId) {
  const id = normalizeText(trackId);
  if (!isValidAudiusId(id)) {
    throw createAudiusError('AUDIUS_INVALID_ID', 'Invalid Audius track ID.');
  }

  const host = await getDiscoveryHost(false);
  const trackJson = await fetchAudiusJson(`/v1/tracks/${encodeURIComponent(id)}`);
  const rawTrack = trackJson && trackJson.data ? trackJson.data : null;
  const track = mapAudiusTrack(rawTrack);

  if (track && !track.playable) {
    throw createAudiusError('AUDIUS_STREAM_GATED', 'Audius track is not streamable.');
  }

  const streamEndpoint = buildAudiusApiUrl(host, `/v1/tracks/${encodeURIComponent(id)}/stream`);
  let probe;
  try {
    probe = await probeAudiusStream(streamEndpoint);
  } catch (err) {
    if (host !== AUDIUS_FALLBACK_HOST) {
      const fallbackEndpoint = buildAudiusApiUrl(
        AUDIUS_FALLBACK_HOST,
        `/v1/tracks/${encodeURIComponent(id)}/stream`
      );
      probe = await probeAudiusStream(fallbackEndpoint);
    } else {
      throw err;
    }
  }

  const mimeType = probe.contentType.split(';')[0].trim() || 'audio/mpeg';
  const bitrate = mimeType.includes('flac') ? 999000 : 320000;

  return {
    url: probe.url,
    bitrate,
    type: mimeType,
    mimeType,
    source: 'audius',
    track,
  };
}

function resetCaches() {
  discoveryCache = { host: '', expiresAt: 0 };
  discoveryInflight = null;
}

module.exports = {
  searchAudius,
  getAudiusCharts,
  getAudiusPlaylist,
  getAudiusSongUrl,
  mapAudiusTrack,
  _test: {
    resetCaches,
    getDiscoveryHost,
    sanitizeHttpUrl,
    assertValidHttpUrl,
    AUDIUS_DISCOVERY_API,
    AUDIUS_FALLBACK_HOST,
    AUDIUS_APP_NAME,
    DISCOVERY_CACHE_TTL_MS,
    REQUEST_TIMEOUT_MS,
  },
};
