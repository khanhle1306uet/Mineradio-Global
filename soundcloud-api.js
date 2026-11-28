'use strict';

const crypto = require('node:crypto');

const SOUNDCLOUD_WEB_URL = 'https://soundcloud.com';
const SOUNDCLOUD_API_BASE = 'https://api-v2.soundcloud.com';
const SOUNDCLOUD_UA =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';

const CLIENT_ID_TTL_MS = 6 * 60 * 60 * 1000;
const STREAM_URL_TTL_MS = 5 * 60 * 1000;
const REQUEST_TIMEOUT_MS = 10000;
const MAX_BUNDLES_TO_SCAN = 8;
const MAX_TRACKS_BATCH = 50;

const ALLOWED_SOUNDCLOUD_HOSTS = ['soundcloud.com', 'on.soundcloud.com', 'sndcdn.com'];
const BUNDLE_URL_REGEX = /https:\/\/a-v2\.sndcdn\.com\/assets\/[^\s"']+\.js/g;
const CLIENT_ID_REGEX = /client_id[:=]["']([a-zA-Z0-9]{24,40})["']/;

let clientIdCache = {
  value: '',
  expiresAt: 0,
};
let clientIdInflight = null;
const streamUrlCache = new Map();

function createSoundCloudError(code, message, extra = {}) {
  const err = new Error(message);
  err.code = code;
  Object.assign(err, extra);
  return err;
}

function normalizeText(value) {
  return String(value == null ? '' : value).replace(/\s+/g, ' ').trim();
}

function isValidSoundCloudId(value) {
  return /^[a-zA-Z0-9_-]{1,64}$/.test(String(value || '').trim());
}

function validateSoundCloudUrl(rawUrl) {
  const input = normalizeText(rawUrl);
  if (!input) {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_URL', 'URL SoundCloud không được để trống.');
  }
  let parsed;
  try {
    parsed = new URL(input);
  } catch {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_URL', 'URL SoundCloud không hợp lệ.');
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_URL', 'Chỉ hỗ trợ giao thức http hoặc https cho SoundCloud.');
  }
  if (parsed.username || parsed.password) {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_URL', 'URL SoundCloud không được chứa thông tin đăng nhập.');
  }
  const host = parsed.hostname.toLowerCase();
  const isAllowedHost = ALLOWED_SOUNDCLOUD_HOSTS.some(
    (domain) => host === domain || host.endsWith(`.${domain}`)
  );
  if (!isAllowedHost) {
    throw createSoundCloudError(
      'SOUNDCLOUD_INVALID_URL',
      'Tên miền URL không thuộc SoundCloud (soundcloud.com / on.soundcloud.com / sndcdn.com).'
    );
  }
  return parsed.toString();
}

async function fetchWithTimeout(url, options = {}) {
  const timeoutMs = Number(options.timeoutMs || REQUEST_TIMEOUT_MS);
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const headers = {
      'User-Agent': SOUNDCLOUD_UA,
      Accept: 'application/json, text/plain, */*',
      ...(options.headers || {}),
    };
    return await fetch(url, {
      method: options.method || 'GET',
      headers,
      signal: controller.signal,
    });
  } catch (err) {
    if (err && (err.name === 'AbortError' || err.code === 'ABORT_ERR')) {
      throw createSoundCloudError(
        'SOUNDCLOUD_REQUEST_TIMEOUT',
        `Yêu cầu SoundCloud vượt quá thời gian chờ (${timeoutMs}ms).`,
        { cause: err }
      );
    }
    throw err;
  } finally {
    clearTimeout(timer);
  }
}

async function extractClientIdFromSoundCloudWeb() {
  const homeRes = await fetchWithTimeout(SOUNDCLOUD_WEB_URL, {
    headers: { Accept: 'text/html,application/xhtml+xml' },
  });
  if (!homeRes.ok) {
    throw createSoundCloudError(
      'SOUNDCLOUD_CLIENT_ID_FAILED',
      `Không thể tải trang chủ SoundCloud (HTTP ${homeRes.status}).`,
      { status: homeRes.status }
    );
  }
  const html = await homeRes.text();
  const matches = html.match(BUNDLE_URL_REGEX) || [];
  const uniqueBundles = [];
  const seen = new Set();
  for (const url of matches) {
    if (!seen.has(url)) {
      seen.add(url);
      uniqueBundles.push(url);
    }
  }
  const candidates = uniqueBundles.slice(-MAX_BUNDLES_TO_SCAN).reverse();
  for (const bundleUrl of candidates) {
    try {
      const jsRes = await fetchWithTimeout(bundleUrl, {
        headers: { Accept: 'application/javascript, text/javascript, */*' },
      });
      if (!jsRes.ok) continue;
      const jsText = await jsRes.text();
      const idMatch = jsText.match(CLIENT_ID_REGEX);
      if (idMatch && idMatch[1]) {
        return idMatch[1];
      }
    } catch {
      // Thử bundle tiếp theo nếu một bundle bị lỗi mạng hoặc timeout
    }
  }
  throw createSoundCloudError(
    'SOUNDCLOUD_CLIENT_ID_FAILED',
    'Không tìm thấy client_id hợp lệ trong các bundle JS của SoundCloud.'
  );
}

async function getSoundCloudClientId(forceRefresh = false) {
  const now = Date.now();
  if (!forceRefresh && clientIdCache.value && now < clientIdCache.expiresAt) {
    return clientIdCache.value;
  }
  if (!forceRefresh && clientIdInflight) {
    return clientIdInflight;
  }

  const task = (async () => {
    const clientId = await extractClientIdFromSoundCloudWeb();
    clientIdCache = {
      value: clientId,
      expiresAt: Date.now() + CLIENT_ID_TTL_MS,
    };
    return clientId;
  })();

  if (!forceRefresh) {
    clientIdInflight = task;
  }
  try {
    return await task;
  } finally {
    if (clientIdInflight === task) {
      clientIdInflight = null;
    }
  }
}

function buildApiUrl(urlOrPath, clientId, extraParams = {}) {
  const raw = /^https?:\/\//i.test(urlOrPath)
    ? urlOrPath
    : `${SOUNDCLOUD_API_BASE}${urlOrPath.startsWith('/') ? '' : '/'}${urlOrPath}`;
  const url = new URL(raw);
  if (clientId) {
    url.searchParams.set('client_id', clientId);
  }
  for (const [key, val] of Object.entries(extraParams)) {
    if (val !== undefined && val !== null && val !== '') {
      url.searchParams.set(key, String(val));
    }
  }
  return url.toString();
}

async function fetchSoundCloudApiJson(urlOrPath, extraParams = {}) {
  let clientId = await getSoundCloudClientId(false);
  let targetUrl = buildApiUrl(urlOrPath, clientId, extraParams);
  let res = await fetchWithTimeout(targetUrl);

  if (res.status === 401 || res.status === 403) {
    clientId = await getSoundCloudClientId(true);
    targetUrl = buildApiUrl(urlOrPath, clientId, extraParams);
    res = await fetchWithTimeout(targetUrl);
  }

  if (!res.ok) {
    const code = res.status === 404 ? 'SOUNDCLOUD_NOT_FOUND' : 'SOUNDCLOUD_API_ERROR';
    throw createSoundCloudError(
      code,
      `Lỗi API SoundCloud (HTTP ${res.status}).`,
      { status: res.status, url: targetUrl }
    );
  }

  return res.json();
}

function upscaleArtwork(url) {
  const raw = normalizeText(url);
  if (!raw) return '';
  return raw.replace(/-large\./g, '-t500x500.');
}

function isSnippedOnly(raw) {
  if (!raw || typeof raw !== 'object') return true;
  if (String(raw.policy || '').toUpperCase() === 'SNIP') return true;
  const transcodings =
    raw.media && Array.isArray(raw.media.transcodings) ? raw.media.transcodings : [];
  if (transcodings.length === 0) return true;
  return transcodings.every((tc) => Boolean(tc && tc.snipped));
}

function normalizeTranscoding(tc) {
  if (!tc || typeof tc !== 'object') return null;
  const format = tc.format && typeof tc.format === 'object' ? tc.format : {};
  return {
    url: tc.url || '',
    preset: tc.preset || '',
    duration: Number(tc.duration || 0),
    snipped: Boolean(tc.snipped),
    quality: tc.quality || '',
    format: {
      protocol: format.protocol || '',
      mime_type: format.mime_type || '',
    },
  };
}

function mapSoundCloudTrack(raw) {
  const track = raw && typeof raw === 'object' ? raw : {};
  const user = track.user && typeof track.user === 'object' ? track.user : null;
  const artistName = (user && (user.username || user.full_name)) || 'SoundCloud';
  const cover = upscaleArtwork(track.artwork_url || (user && user.avatar_url) || '');
  const duration = Number(track.duration || 0);
  const snippedOnly = isSnippedOnly(track);
  const rawTranscodings =
    track.media && Array.isArray(track.media.transcodings) ? track.media.transcodings : [];

  return {
    id: String(track.id || ''),
    provider: 'soundcloud',
    source: 'soundcloud',
    providerSongId: String(track.id || ''),
    name: track.title || '',
    title: track.title || '',
    artist: artistName,
    artists: [
      {
        id: String((user && user.id) || ''),
        name: artistName,
      },
    ],
    album: (track.publisher_metadata && track.publisher_metadata.album_title) || '',
    albumId: '',
    cover,
    picUrl: cover,
    duration,
    dt: duration,
    playable: !snippedOnly,
    previewOnly: snippedOnly,
    url: track.permalink_url || '',
    permalink: track.permalink_url || '',
    transcodings: rawTranscodings.map(normalizeTranscoding).filter(Boolean),
  };
}

function filterAndSortTracks(rawTracks, options = {}) {
  const mapped = (Array.isArray(rawTracks) ? rawTracks : [])
    .filter((item) => item && typeof item === 'object' && item.id != null)
    .map(mapSoundCloudTrack);
  const playable = mapped.filter((t) => t.playable);

  if (options.includePreviews) {
    return mapped.sort((a, b) => Number(b.playable) - Number(a.playable));
  }
  return playable.length > 0 ? playable : mapped;
}

async function searchSoundCloud(query, limit = 20, offset = 0, options = {}) {
  const q = normalizeText(query);
  if (!q) {
    return { songs: [], total: 0, hasMore: false };
  }
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 20));
  const safeOffset = Math.max(0, Number(offset) || 0);

  const data = await fetchSoundCloudApiJson('/search/tracks', {
    q,
    limit: safeLimit,
    offset: safeOffset,
  });

  const collection = Array.isArray(data && data.collection) ? data.collection : [];
  const songs = filterAndSortTracks(collection, options);
  const total = Number((data && data.total_results) || songs.length);
  const hasMore = Boolean(data && data.next_href) || safeOffset + collection.length < total;

  return {
    songs,
    total,
    hasMore,
  };
}

function mapSoundCloudPlaylistSummary(raw, fallbackTracks = []) {
  const pl = raw && typeof raw === 'object' ? raw : {};
  const user = pl.user && typeof pl.user === 'object' ? pl.user : null;
  const firstCover = fallbackTracks[0] && fallbackTracks[0].cover ? fallbackTracks[0].cover : '';
  return {
    id: String(pl.id || ''),
    provider: 'soundcloud',
    name: pl.title || '',
    cover: upscaleArtwork(pl.artwork_url || (user && user.avatar_url) || '') || firstCover,
    trackCount: Number(pl.track_count || fallbackTracks.length || 0),
    creator: (user && (user.username || user.full_name)) || 'SoundCloud',
    url: pl.permalink_url || '',
  };
}

async function getSoundCloudCharts(options = {}) {
  const kind = normalizeText(options.kind || 'trending') || 'trending';
  const genre = normalizeText(options.genre || 'soundcloud:genres:all-music') || 'soundcloud:genres:all-music';
  const limit = Math.max(1, Math.min(50, Number(options.limit) || 20));

  try {
    const data = await fetchSoundCloudApiJson('/charts', {
      kind,
      genre,
      limit,
    });
    const collection = Array.isArray(data && data.collection) ? data.collection : [];
    const rawTracks = collection.map((item) => (item && item.track ? item.track : item));
    const songs = filterAndSortTracks(rawTracks, options);
    if (songs.length > 0) {
      return {
        songs,
        playlists: [],
      };
    }
  } catch {
    // Fallback sang tìm kiếm bài hát/playlist khám phá khi endpoint charts lỗi hoặc không khả dụng
  }

  const fallbackQuery = normalizeText(options.fallbackQuery || 'top hits') || 'top hits';
  const [tracksResult, playlistData] = await Promise.all([
    searchSoundCloud(fallbackQuery, limit, 0, options).catch(() => ({ songs: [] })),
    fetchSoundCloudApiJson('/search/playlists', {
      q: fallbackQuery,
      limit: 6,
      offset: 0,
    }).catch(() => ({ collection: [] })),
  ]);

  const rawPlaylists = Array.isArray(playlistData && playlistData.collection)
    ? playlistData.collection
    : [];
  const playlists = rawPlaylists
    .filter((pl) => pl && pl.id != null)
    .map((pl) => {
      const embeddedTracks = Array.isArray(pl.tracks)
        ? pl.tracks.filter((t) => t && t.title).map(mapSoundCloudTrack)
        : [];
      return mapSoundCloudPlaylistSummary(pl, embeddedTracks);
    });

  return {
    songs: tracksResult.songs || [],
    playlists,
  };
}

function needsTrackHydration(track) {
  if (!track || typeof track !== 'object') return false;
  return !track.title || !track.media || !Array.isArray(track.media.transcodings);
}

async function hydratePlaylistTracks(rawTracks) {
  const items = Array.isArray(rawTracks) ? rawTracks : [];
  if (items.length === 0) return [];

  const missingIds = [];
  const seenMissing = new Set();
  for (const item of items) {
    if (item && item.id != null && needsTrackHydration(item)) {
      const idStr = String(item.id);
      if (!seenMissing.has(idStr)) {
        seenMissing.add(idStr);
        missingIds.push(idStr);
      }
    }
  }

  const hydratedById = new Map();
  for (let i = 0; i < missingIds.length; i += MAX_TRACKS_BATCH) {
    const chunk = missingIds.slice(i, i + MAX_TRACKS_BATCH);
    const idsParam = chunk.map(encodeURIComponent).join(',');
    const batchData = await fetchSoundCloudApiJson(`/tracks?ids=${idsParam}`);
    if (Array.isArray(batchData)) {
      for (const fullTrack of batchData) {
        if (fullTrack && fullTrack.id != null) {
          hydratedById.set(String(fullTrack.id), fullTrack);
        }
      }
    }
  }

  return items
    .map((item) => {
      if (!item || item.id == null) return null;
      const hydrated = hydratedById.get(String(item.id));
      const merged = hydrated || item;
      if (!merged.title && !merged.permalink_url) return null;
      return mapSoundCloudTrack(merged);
    })
    .filter(Boolean);
}

async function buildPlaylistResponse(playlistData) {
  const tracks = await hydratePlaylistTracks(playlistData && playlistData.tracks);
  return {
    kind: 'playlist',
    playlist: mapSoundCloudPlaylistSummary(playlistData, tracks),
    tracks,
  };
}

async function resolveSoundCloudUrl(rawUrl) {
  const normalizedUrl = validateSoundCloudUrl(rawUrl);
  const data = await fetchSoundCloudApiJson('/resolve', { url: normalizedUrl });

  if (!data || typeof data !== 'object') {
    throw createSoundCloudError(
      'SOUNDCLOUD_RESOLVE_FAILED',
      'Không thể phân giải liên kết SoundCloud.'
    );
  }

  if (data.kind === 'playlist' || data.kind === 'system-playlist') {
    return buildPlaylistResponse(data);
  }
  if (data.kind === 'track') {
    return {
      kind: 'track',
      track: mapSoundCloudTrack(data),
    };
  }
  return {
    kind: data.kind || 'unknown',
    data,
  };
}

async function getSoundCloudPlaylist(idOrUrl) {
  const raw = normalizeText(idOrUrl);
  if (!raw) {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_ID', 'ID hoặc URL playlist SoundCloud không hợp lệ.');
  }
  if (/^https?:\/\//i.test(raw)) {
    const resolved = await resolveSoundCloudUrl(raw);
    if (resolved.kind !== 'playlist') {
      throw createSoundCloudError(
        'SOUNDCLOUD_NOT_A_PLAYLIST',
        'Liên kết SoundCloud không trỏ tới một playlist.'
      );
    }
    return resolved;
  }
  if (!isValidSoundCloudId(raw)) {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_ID', 'ID playlist SoundCloud không hợp lệ.');
  }
  const data = await fetchSoundCloudApiJson(`/playlists/${encodeURIComponent(raw)}`);
  return buildPlaylistResponse(data);
}

function scoreTranscoding(tc) {
  const protocol = String(tc && tc.format && tc.format.protocol || '').toLowerCase();
  const mime = String(tc && tc.format && tc.format.mime_type || '').toLowerCase();
  const preset = String((tc && tc.preset) || '').toLowerCase();

  if (protocol === 'progressive') {
    if (mime.includes('audio/mpeg')) return 100;
    return 90;
  }
  if (protocol === 'hls') {
    if (mime.includes('audio/mpeg')) return 70;
    if (mime.includes('audio/ogg')) return 60;
    if (mime.includes('audio/mp4')) {
      return preset.includes('160') ? 55 : 50;
    }
    if (mime.includes('audio/mpegurl') || preset === 'abr_sq') return 10;
    return 40;
  }
  return 1;
}

function pickRankedTranscodings(rawTrack) {
  const list =
    rawTrack && rawTrack.media && Array.isArray(rawTrack.media.transcodings)
      ? rawTrack.media.transcodings
      : [];
  return list
    .filter((tc) => tc && tc.url && !tc.snipped)
    .slice()
    .sort((a, b) => scoreTranscoding(b) - scoreTranscoding(a));
}

async function getSoundCloudSongUrl(trackIdOrUrl, options = {}) {
  const input = normalizeText(trackIdOrUrl);
  if (!input) {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_ID', 'ID hoặc URL bài hát SoundCloud không hợp lệ.');
  }

  let trackId = input;
  if (/^https?:\/\//i.test(input)) {
    const resolved = await resolveSoundCloudUrl(input);
    if (resolved.kind !== 'track' || !resolved.track || !resolved.track.id) {
      throw createSoundCloudError(
        'SOUNDCLOUD_NOT_A_TRACK',
        'Liên kết SoundCloud không trỏ tới một bài hát.'
      );
    }
    trackId = resolved.track.id;
  } else if (!isValidSoundCloudId(trackId)) {
    throw createSoundCloudError('SOUNDCLOUD_INVALID_ID', 'ID bài hát SoundCloud không hợp lệ.');
  }

  const now = Date.now();
  const cached = streamUrlCache.get(trackId);
  if (!options.forceRefresh && cached && now < cached.expiresAt) {
    return { ...cached.value };
  }

  const trackData = await fetchSoundCloudApiJson(`/tracks/${encodeURIComponent(trackId)}`);
  if (!trackData || typeof trackData !== 'object') {
    throw createSoundCloudError('SOUNDCLOUD_TRACK_NOT_FOUND', 'Không tìm thấy bài hát SoundCloud.');
  }

  if (isSnippedOnly(trackData) && !options.allowPreview) {
    throw createSoundCloudError(
      'SOUNDCLOUD_NO_PLAYABLE_STREAM',
      'Bài hát SoundCloud này chỉ hỗ trợ nghe thử (preview/snipped).'
    );
  }

  const candidates = pickRankedTranscodings(trackData);
  const effectiveCandidates =
    candidates.length > 0
      ? candidates
      : options.allowPreview && trackData.media && Array.isArray(trackData.media.transcodings)
        ? trackData.media.transcodings.filter((tc) => tc && tc.url)
        : [];

  if (effectiveCandidates.length === 0) {
    throw createSoundCloudError(
      'SOUNDCLOUD_NO_PLAYABLE_STREAM',
      'Không tìm thấy luồng phát hợp lệ cho bài hát SoundCloud.'
    );
  }

  let lastError = null;
  for (const tc of effectiveCandidates) {
    try {
      const extraParams = {};
      if (trackData.track_authorization) {
        extraParams.track_authorization = trackData.track_authorization;
      }
      const streamPayload = await fetchSoundCloudApiJson(tc.url, extraParams);
      if (streamPayload && streamPayload.url) {
        const protocol =
          tc.format && tc.format.protocol === 'progressive' ? 'progressive' : 'hls';
        const mimeType =
          (tc.format && tc.format.mime_type) ||
          (protocol === 'progressive' ? 'audio/mpeg' : 'application/vnd.apple.mpegurl');
        const result = {
          url: streamPayload.url,
          protocol,
          mimeType,
          quality: protocol === 'progressive' ? 'exhigh' : 'standard',
          bitrate: 128000,
          duration: Number(trackData.duration || tc.duration || 0),
          source: 'soundcloud',
          snipped: Boolean(tc.snipped),
          requestId: crypto.randomUUID(),
        };
        streamUrlCache.set(trackId, {
          value: result,
          expiresAt: Date.now() + STREAM_URL_TTL_MS,
        });
        return { ...result };
      }
    } catch (err) {
      lastError = err;
    }
  }

  throw (
    lastError ||
    createSoundCloudError(
      'SOUNDCLOUD_NO_PLAYABLE_STREAM',
      'Không thể lấy liên kết phát nhạc từ các transcoding của SoundCloud.'
    )
  );
}

function resetCaches() {
  clientIdCache = { value: '', expiresAt: 0 };
  clientIdInflight = null;
  streamUrlCache.clear();
}

module.exports = {
  getSoundCloudClientId,
  upscaleArtwork,
  isSnippedOnly,
  mapSoundCloudTrack,
  searchSoundCloud,
  getSoundCloudCharts,
  resolveSoundCloudUrl,
  getSoundCloudSongUrl,
  getSoundCloudPlaylist,
  _test: {
    resetCaches,
    hydratePlaylistTracks,
    pickRankedTranscodings,
    validateSoundCloudUrl,
    CLIENT_ID_TTL_MS,
    STREAM_URL_TTL_MS,
    REQUEST_TIMEOUT_MS,
    MAX_TRACKS_BATCH,
  },
};
