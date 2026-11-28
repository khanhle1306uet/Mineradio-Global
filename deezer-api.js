'use strict';

const DEEZER_API_BASE = 'https://api.deezer.com';
const USER_AGENT = 'Mineradio-Global/3.0.0';
const REQUEST_TIMEOUT_MS = 10000;

function createDeezerError(code, message, extra = {}) {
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
    throw createDeezerError('DEEZER_INVALID_URL', `Invalid or unsafe ${label}.`);
  }
  return safe;
}

function isValidDeezerId(value) {
  return /^\d{1,20}$/.test(normalizeText(value));
}

async function fetchDeezerJson(path, params = {}) {
  const cleanPath = String(path || '').startsWith('/') ? path : `/${path}`;
  const url = new URL(`${DEEZER_API_BASE}${cleanPath}`);
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null && v !== '') {
      url.searchParams.set(k, String(v));
    }
  }
  const safeUrl = assertValidHttpUrl(url.toString(), 'Deezer API URL');

  let res;
  try {
    res = await fetch(safeUrl, {
      method: 'GET',
      headers: {
        'User-Agent': USER_AGENT,
        Accept: 'application/json',
      },
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    });
  } catch (err) {
    if (err && (err.name === 'TimeoutError' || err.name === 'AbortError' || err.code === 'ABORT_ERR')) {
      throw createDeezerError('DEEZER_TIMEOUT', `Deezer request timed out (${REQUEST_TIMEOUT_MS}ms).`, { cause: err });
    }
    throw err;
  }

  if (!res.ok) {
    throw createDeezerError(
      res.status === 404 ? 'DEEZER_NOT_FOUND' : 'DEEZER_API_ERROR',
      `Deezer API returned HTTP ${res.status}.`,
      { status: res.status, url: safeUrl }
    );
  }

  const data = await res.json();
  if (data && data.error) {
    const errMsg = normalizeText(data.error.message || data.error.type || 'Deezer API error');
    const errCode = Number(data.error.code || 0) === 800 ? 'DEEZER_NOT_FOUND' : 'DEEZER_API_ERROR';
    throw createDeezerError(errCode, errMsg, { apiError: data.error });
  }
  return data;
}

function pickDeezerAlbumCover(albumObj, rawTrack) {
  const a = albumObj && typeof albumObj === 'object' ? albumObj : {};
  const artistObj = rawTrack && rawTrack.artist && typeof rawTrack.artist === 'object' ? rawTrack.artist : {};
  return (
    sanitizeHttpUrl(a.cover_big, '') ||
    sanitizeHttpUrl(a.cover_xl, '') ||
    sanitizeHttpUrl(a.cover_medium, '') ||
    sanitizeHttpUrl(a.cover, '') ||
    sanitizeHttpUrl(artistObj.picture_big, '') ||
    sanitizeHttpUrl(artistObj.picture_medium, '') ||
    ''
  );
}

function mapDeezerTrack(raw, fallbackAlbum = null) {
  if (!raw || typeof raw !== 'object') return null;
  const id = normalizeText(raw.id);
  if (!id) return null;

  const title = normalizeText(raw.title || raw.title_short);
  const artistObj = raw.artist && typeof raw.artist === 'object' ? raw.artist : null;
  const contributors = Array.isArray(raw.contributors) ? raw.contributors : [];

  let artists = [];
  if (contributors.length > 0) {
    artists = contributors
      .map((c) => ({ id: normalizeText(c && c.id), name: normalizeText(c && c.name) }))
      .filter((a) => a.name);
  } else if (artistObj && normalizeText(artistObj.name)) {
    artists = [{ id: normalizeText(artistObj.id), name: normalizeText(artistObj.name) }];
  }

  const artistStr = normalizeText(
    (artistObj && artistObj.name) || artists.map((a) => a.name).join(', ') || 'Deezer'
  );
  if (artists.length === 0 && artistStr) {
    artists = [{ id: normalizeText(artistObj && artistObj.id), name: artistStr }];
  }

  const albumObj = (raw.album && typeof raw.album === 'object' ? raw.album : null) || fallbackAlbum;
  const album = normalizeText(albumObj && albumObj.title);
  const albumId = normalizeText(albumObj && albumObj.id);
  const cover = pickDeezerAlbumCover(albumObj, raw);
  const durationMs = Math.max(0, Math.round(Number(raw.duration || 0) * 1000));
  const previewUrl = sanitizeHttpUrl(raw.preview, '');
  const linkUrl = sanitizeHttpUrl(raw.link, '') || previewUrl;

  return {
    id,
    provider: 'deezer',
    source: 'deezer',
    providerSongId: id,
    name: title,
    title,
    artist: artistStr,
    artists,
    album,
    albumId,
    cover,
    picUrl: cover,
    duration: durationMs,
    dt: durationMs,
    playable: raw.readable !== false && Boolean(previewUrl || id),
    url: linkUrl,
    preview: previewUrl,
    previewUrl,
    isPreview: Boolean(previewUrl),
    isLiveStream: false,
  };
}

function mapDeezerPlaylistSummary(raw, fallbackTracks = []) {
  const pl = raw && typeof raw === 'object' ? raw : {};
  const creatorObj = pl.creator && typeof pl.creator === 'object' ? pl.creator : (pl.user || null);
  const cover =
    sanitizeHttpUrl(pl.picture_big, '') ||
    sanitizeHttpUrl(pl.picture_xl, '') ||
    sanitizeHttpUrl(pl.picture_medium, '') ||
    sanitizeHttpUrl(pl.picture, '') ||
    (fallbackTracks[0] && fallbackTracks[0].cover) ||
    '';

  return {
    id: normalizeText(pl.id),
    provider: 'deezer',
    name: normalizeText(pl.title || pl.name),
    cover,
    trackCount: Number(pl.nb_tracks || fallbackTracks.length || 0),
    creator: normalizeText((creatorObj && creatorObj.name) || 'Deezer'),
    url: sanitizeHttpUrl(pl.link, ''),
  };
}

async function searchDeezer(keywords, limit = 12) {
  const q = normalizeText(keywords);
  if (!q) {
    return { songs: [], tracks: [], total: 0, hasMore: false };
  }
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 12));
  const data = await fetchDeezerJson('/search', { q, limit: safeLimit });
  const rawList = Array.isArray(data && data.data) ? data.data : [];
  const songs = rawList.map((item) => mapDeezerTrack(item)).filter(Boolean).slice(0, safeLimit);

  return {
    songs,
    tracks: songs,
    total: Number((data && data.total) || songs.length),
    hasMore: Boolean(data && data.next),
  };
}

async function getDeezerCharts(limit = 20) {
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 20));
  const [tracksData, playlistsData] = await Promise.all([
    fetchDeezerJson('/chart/0/tracks', { limit: safeLimit }),
    fetchDeezerJson('/chart/0/playlists', { limit: 10 }).catch(() => ({ data: [] })),
  ]);

  const rawTracks = Array.isArray(tracksData && tracksData.data) ? tracksData.data : [];
  const songs = rawTracks.map((item) => mapDeezerTrack(item)).filter(Boolean).slice(0, safeLimit);

  const rawPlaylists = Array.isArray(playlistsData && playlistsData.data) ? playlistsData.data : [];
  const playlists = rawPlaylists.map((pl) => mapDeezerPlaylistSummary(pl)).filter((pl) => pl.id);

  return {
    songs,
    tracks: songs,
    playlists,
  };
}

async function getDeezerPlaylist(playlistId) {
  const id = normalizeText(playlistId);
  if (!isValidDeezerId(id)) {
    throw createDeezerError('DEEZER_INVALID_ID', 'Invalid Deezer playlist ID.');
  }
  const data = await fetchDeezerJson(`/playlist/${encodeURIComponent(id)}`);
  const rawTracks = data && data.tracks && Array.isArray(data.tracks.data) ? data.tracks.data : [];
  const tracks = rawTracks.map((item) => mapDeezerTrack(item)).filter(Boolean);

  return {
    kind: 'playlist',
    playlist: mapDeezerPlaylistSummary(data, tracks),
    tracks,
  };
}

async function getDeezerAlbum(albumId) {
  const id = normalizeText(albumId);
  if (!isValidDeezerId(id)) {
    throw createDeezerError('DEEZER_INVALID_ID', 'Invalid Deezer album ID.');
  }
  const data = await fetchDeezerJson(`/album/${encodeURIComponent(id)}`);
  const albumMeta = {
    id: normalizeText(data && data.id),
    title: normalizeText(data && data.title),
    cover: data && data.cover,
    cover_medium: data && data.cover_medium,
    cover_big: data && data.cover_big,
    cover_xl: data && data.cover_xl,
  };
  const rawTracks = data && data.tracks && Array.isArray(data.tracks.data) ? data.tracks.data : [];
  const tracks = rawTracks.map((item) => mapDeezerTrack(item, albumMeta)).filter(Boolean);
  const artistObj = data && data.artist && typeof data.artist === 'object' ? data.artist : null;

  return {
    kind: 'album',
    album: {
      id: albumMeta.id || id,
      provider: 'deezer',
      name: albumMeta.title,
      cover: pickDeezerAlbumCover(albumMeta, null),
      artist: normalizeText((artistObj && artistObj.name) || ''),
      trackCount: Number((data && data.nb_tracks) || tracks.length),
      releaseDate: normalizeText(data && data.release_date),
      url: sanitizeHttpUrl(data && data.link, ''),
    },
    tracks,
  };
}

async function getDeezerTrack(trackId) {
  const id = normalizeText(trackId);
  if (!isValidDeezerId(id)) {
    throw createDeezerError('DEEZER_INVALID_ID', 'Invalid Deezer track ID.');
  }
  const data = await fetchDeezerJson(`/track/${encodeURIComponent(id)}`);
  const track = mapDeezerTrack(data);
  if (!track) {
    throw createDeezerError('DEEZER_NOT_FOUND', 'Deezer track not found.');
  }
  return track;
}

async function getDeezerSongUrl(trackId) {
  const track = await getDeezerTrack(trackId);
  const previewUrl = sanitizeHttpUrl(track.previewUrl || track.preview, '');
  if (!previewUrl) {
    throw createDeezerError('DEEZER_NO_PREVIEW', 'Deezer track has no valid preview audio URL.');
  }
  return {
    url: previewUrl,
    previewUrl,
    isPreview: true,
    bitrate: 128000,
    type: 'audio/mpeg',
    mimeType: 'audio/mpeg',
    source: 'deezer',
    track,
  };
}

module.exports = {
  searchDeezer,
  getDeezerCharts,
  getDeezerPlaylist,
  getDeezerAlbum,
  getDeezerTrack,
  getDeezerSongUrl,
  mapDeezerTrack,
  _test: {
    sanitizeHttpUrl,
    assertValidHttpUrl,
    DEEZER_API_BASE,
    REQUEST_TIMEOUT_MS,
  },
};
