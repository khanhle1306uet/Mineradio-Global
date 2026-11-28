'use strict';

const fs = require('fs');
const os = require('os');
const path = require('path');
const crypto = require('crypto');
const { execFile } = require('child_process');
const { promisify } = require('util');

const execFileAsync = promisify(execFile);

const VIDEO_ID_REGEX = /^[A-Za-z0-9_-]{11}$/;
const PLAYLIST_ID_REGEX = /^[A-Za-z0-9_-]{8,128}$/;

const ALLOWED_YT_HOSTS = new Set([
  'youtube.com',
  'www.youtube.com',
  'm.youtube.com',
  'music.youtube.com',
  'youtu.be',
  'www.youtube-nocookie.com',
  'youtube-nocookie.com',
]);

const STREAM_CACHE_TTL_MS = 15 * 60 * 1000;
const STREAM_PROBE_TIMEOUT_MS = 6000;
const YTDLP_TIMEOUT_MS = 20000;
const YTDLP_RELEASE_URL = 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe';

let innertubePromise = null;
const streamCache = new Map();
const streamInflight = new Map();

/**
 * Runtime hooks overrideable in unit tests via `_test`.
 */
const runtime = {
  importYoutubei: () => import('youtubei.js'),
  fetch: (...args) => globalThis.fetch(...args),
  execFile: (...args) => execFileAsync(...args),
  resolveYtDlpBinary: null,
  ensureYtDlpBinary: null,
};

function createError(code, message) {
  const err = new Error(message);
  err.code = code;
  return err;
}

function normalizeText(value) {
  return String(value == null ? '' : value).replace(/\s+/g, ' ').trim();
}

function textFromNode(node) {
  if (node == null) return '';
  if (typeof node === 'string') return normalizeText(node);
  if (typeof node === 'number') return String(node);
  if (typeof node === 'object') {
    if (typeof node.text === 'string') return normalizeText(node.text);
    if (typeof node.name === 'string') return normalizeText(node.name);
    if (Array.isArray(node.runs)) {
      return normalizeText(node.runs.map((r) => (r && r.text) || '').join(''));
    }
  }
  return '';
}

/**
 * Strictly validate and extract a 11-char YouTube video ID from a raw ID or YouTube URL.
 * Returns null if invalid or suspicious.
 */
function extractVideoId(idOrUrl) {
  if (typeof idOrUrl !== 'string') return null;
  const raw = idOrUrl.trim();
  if (!raw) return null;

  if (VIDEO_ID_REGEX.test(raw)) {
    return raw;
  }

  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    return null;
  }

  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return null;
  const host = parsed.hostname.toLowerCase();
  if (!ALLOWED_YT_HOSTS.has(host)) return null;

  let candidate = '';
  if (host === 'youtu.be') {
    const seg = parsed.pathname.replace(/^\/+/, '').split('/')[0] || '';
    candidate = seg;
  } else {
    const vParam = parsed.searchParams.get('v');
    if (vParam) {
      candidate = vParam;
    } else {
      const parts = parsed.pathname.replace(/^\/+/, '').split('/').filter(Boolean);
      if (parts.length >= 2 && ['embed', 'shorts', 'live', 'v', 'watch'].includes(parts[0])) {
        candidate = parts[1];
      }
    }
  }

  candidate = String(candidate || '').trim();
  return VIDEO_ID_REGEX.test(candidate) ? candidate : null;
}

/**
 * Strictly validate and extract a YouTube / YouTube Music playlist ID.
 * Returns null if invalid or suspicious.
 */
function extractPlaylistId(idOrUrl) {
  if (typeof idOrUrl !== 'string') return null;
  const raw = idOrUrl.trim();
  if (!raw) return null;

  if (PLAYLIST_ID_REGEX.test(raw)) {
    return raw;
  }

  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    return null;
  }

  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return null;
  const host = parsed.hostname.toLowerCase();
  if (!ALLOWED_YT_HOSTS.has(host)) return null;

  const listParam = String(parsed.searchParams.get('list') || '').trim();
  if (PLAYLIST_ID_REGEX.test(listParam)) {
    return listParam;
  }

  const parts = parsed.pathname.replace(/^\/+/, '').split('/').filter(Boolean);
  if (parts.length >= 2 && parts[0] === 'playlist' && PLAYLIST_ID_REGEX.test(parts[1])) {
    return parts[1];
  }

  return null;
}

function extractAlbumId(idOrUrl) {
  if (typeof idOrUrl !== 'string') return null;
  const raw = idOrUrl.trim();
  if (!raw) return null;

  if (PLAYLIST_ID_REGEX.test(raw)) {
    return raw;
  }

  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    return null;
  }

  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return null;
  const host = parsed.hostname.toLowerCase();
  if (!ALLOWED_YT_HOSTS.has(host)) return null;

  const listParam = String(parsed.searchParams.get('list') || '').trim();
  if (PLAYLIST_ID_REGEX.test(listParam)) {
    return listParam;
  }

  const parts = parsed.pathname.replace(/^\/+/, '').split('/').filter(Boolean);
  if (parts.length >= 2 && (parts[0] === 'browse' || parts[0] === 'playlist') && PLAYLIST_ID_REGEX.test(parts[1])) {
    return parts[1];
  }

  return null;
}

/**
 * Load youtubei.js via dynamic ESM import and cache Innertube creation with auto-recovery.
 */
async function getInnertube() {
  if (innertubePromise) {
    return innertubePromise;
  }

  const createOnce = async () => {
    const mod = await runtime.importYoutubei();
    const Innertube = mod.Innertube || (mod.default && mod.default.Innertube) || mod.default;
    const Log = mod.Log || (mod.default && mod.default.Log);
    if (Log && typeof Log.setLevel === 'function' && Log.Level && Log.Level.NONE !== undefined) {
      Log.setLevel(Log.Level.NONE);
    }
    if (!Innertube || typeof Innertube.create !== 'function') {
      throw createError('YTMUSIC_INIT_FAILED', 'youtubei.js Innertube.create is unavailable');
    }
    return Innertube.create({ lang: 'vi', location: 'VN', retrieve_player: false });
  };

  innertubePromise = (async () => {
    try {
      return await createOnce();
    } catch (firstErr) {
      // Auto-recover once if initial creation failed (e.g. transient network/player fetch)
      try {
        return await createOnce();
      } catch (retryErr) {
        innertubePromise = null;
        throw retryErr || firstErr;
      }
    }
  })();

  return innertubePromise;
}

function pickBestThumbnail(raw) {
  if (!raw) return '';
  let candidates = [];
  if (Array.isArray(raw)) {
    candidates = raw;
  } else if (Array.isArray(raw.contents)) {
    candidates = raw.contents;
  } else if (Array.isArray(raw.thumbnails)) {
    candidates = raw.thumbnails;
  } else if (raw.thumbnail) {
    return pickBestThumbnail(raw.thumbnail);
  } else if (raw.content_image && Array.isArray(raw.content_image.image)) {
    candidates = raw.content_image.image;
  }

  let bestUrl = '';
  let bestArea = -1;
  for (const item of candidates) {
    if (!item || typeof item.url !== 'string' || !item.url) continue;
    const w = Number(item.width || 0);
    const h = Number(item.height || 0);
    const area = w > 0 && h > 0 ? w * h : w || h || 0;
    if (area > bestArea || !bestUrl) {
      bestArea = area;
      bestUrl = item.url;
    }
  }
  return bestUrl;
}

function parseDurationToMs(duration) {
  if (duration == null) return 0;
  if (typeof duration === 'number' && Number.isFinite(duration)) {
    return duration > 0 ? Math.round(duration * 1000) : 0;
  }
  if (typeof duration === 'object') {
    if (typeof duration.seconds === 'number' && Number.isFinite(duration.seconds)) {
      return Math.max(0, Math.round(duration.seconds * 1000));
    }
    if (typeof duration.ms === 'number' && Number.isFinite(duration.ms)) {
      return Math.max(0, Math.round(duration.ms));
    }
    if (typeof duration.text === 'string') {
      return parseDurationToMs(duration.text);
    }
  }
  if (typeof duration === 'string') {
    const clean = duration.trim();
    if (!/^\d{1,2}(:\d{2}){1,2}$/.test(clean)) return 0;
    const parts = clean.split(':').map(Number);
    let seconds = 0;
    for (const part of parts) {
      seconds = seconds * 60 + part;
    }
    return seconds * 1000;
  }
  return 0;
}

function isMetadataNoiseRun(text) {
  const t = normalizeText(text);
  if (!t) return true;
  if (/^[•·|,\-/]+$/.test(t)) return true;
  if (/^\d{1,2}(:\d{2}){1,2}$/.test(t)) return true;
  if (/^(song|video|album|playlist|podcast|episode|single|ep|bài hát|tập|danh sách phát)$/i.test(t)) return true;
  if (/(\blượt xem\b|\bviews?\b|\blượt phát\b|\bplays?\b|\bsubscribers?\b|\bngười đăng ký\b|\btrước\b|\bago\b)/i.test(t)) return true;
  if (/^\d{4}$/.test(t)) return true;
  return false;
}

function extractArtistsAndAlbum(raw) {
  const artists = [];
  const seenArtists = new Set();
  let album = '';
  let albumId = '';

  const pushArtist = (name, id) => {
    const cleanName = normalizeText(name);
    if (!cleanName || isMetadataNoiseRun(cleanName)) return;
    const key = cleanName.toLowerCase();
    if (seenArtists.has(key)) return;
    seenArtists.add(key);
    artists.push({
      id: normalizeText(id),
      name: cleanName,
    });
  };

  if (Array.isArray(raw.artists)) {
    for (const a of raw.artists) {
      if (!a) continue;
      pushArtist(a.name || textFromNode(a), a.channel_id || a.id || a.endpoint?.payload?.browseId);
    }
  }
  if (artists.length === 0 && Array.isArray(raw.authors)) {
    for (const a of raw.authors) {
      if (!a) continue;
      pushArtist(a.name || textFromNode(a), a.channel_id || a.id || a.endpoint?.payload?.browseId);
    }
  }
  if (artists.length === 0 && raw.author) {
    if (typeof raw.author === 'string') {
      pushArtist(raw.author, '');
    } else {
      pushArtist(
        raw.author.name || textFromNode(raw.author),
        raw.author.channel_id || raw.author.id || raw.author.endpoint?.payload?.browseId
      );
    }
  }

  if (raw.album) {
    if (typeof raw.album === 'string') {
      album = normalizeText(raw.album);
    } else {
      album = normalizeText(raw.album.name || textFromNode(raw.album));
      albumId = normalizeText(raw.album.id || raw.album.endpoint?.payload?.browseId);
    }
  }

  // Fallback inspection of flex_columns / subtitle runs / LockupView metadata_rows
  const candidateRuns = [];
  if (Array.isArray(raw.flex_columns)) {
    for (let i = 1; i < raw.flex_columns.length; i += 1) {
      const col = raw.flex_columns[i];
      if (col?.title?.runs) candidateRuns.push(...col.title.runs);
    }
  }
  if (Array.isArray(raw.subtitle?.runs)) {
    candidateRuns.push(...raw.subtitle.runs);
  }
  if (Array.isArray(raw.metadata?.metadata?.metadata_rows)) {
    for (const row of raw.metadata.metadata.metadata_rows) {
      for (const part of row?.metadata_parts || []) {
        if (Array.isArray(part?.text?.runs)) {
          candidateRuns.push(...part.text.runs);
        } else if (part?.text?.text) {
          candidateRuns.push({ text: part.text.text });
        }
      }
    }
  }

  for (const run of candidateRuns) {
    if (!run || !run.text) continue;
    const pageType = run.endpoint?.payload?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType || '';
    const browseId = run.endpoint?.payload?.browseId || '';
    if (pageType === 'MUSIC_PAGE_TYPE_ALBUM') {
      if (!album) album = normalizeText(run.text);
      if (!albumId) albumId = normalizeText(browseId);
      continue;
    }
    if (artists.length === 0 && !isMetadataNoiseRun(run.text)) {
      if (pageType === 'MUSIC_PAGE_TYPE_ARTIST' || pageType === 'MUSIC_PAGE_TYPE_USER_CHANNEL' || !pageType) {
        pushArtist(run.text, browseId);
      }
    }
  }

  if (artists.length === 0) {
    const subText = textFromNode(raw.subtitle) || textFromNode(raw.flex_columns?.[1]?.title);
    if (subText) {
      const segments = subText.split(/\s*[•·]\s*/).map(normalizeText).filter(Boolean);
      for (const seg of segments) {
        if (!isMetadataNoiseRun(seg)) {
          pushArtist(seg, '');
          break;
        }
      }
    }
  }

  return { artists, album, albumId };
}

/**
 * Map any youtubei.js v18 item shape into Mineradio's unified track schema.
 * Returns null when the item does not represent a playable video/song.
 */
function mapYtMusicTrack(raw) {
  if (!raw || typeof raw !== 'object') return null;

  // Reject explicit non-track shelves/messages/playlists
  if (raw.type === 'Message' || raw.type === 'MusicNavigationButton') return null;
  if (raw.item_type === 'playlist' || raw.item_type === 'album' || raw.item_type === 'artist') {
    return null;
  }

  const candidateId =
    raw.video_id ||
    raw.id ||
    raw.content_id ||
    raw.endpoint?.payload?.videoId ||
    raw.navigation_endpoint?.payload?.videoId ||
    raw.title?.endpoint?.payload?.videoId ||
    raw.flex_columns?.[0]?.title?.endpoint?.payload?.videoId ||
    raw.overlay?.content?.endpoint?.payload?.videoId ||
    '';

  const videoId = extractVideoId(String(candidateId || ''));
  if (!videoId) return null;

  const name =
    textFromNode(raw.title) ||
    textFromNode(raw.name) ||
    textFromNode(raw.metadata?.title) ||
    textFromNode(raw.flex_columns?.[0]?.title) ||
    'Untitled Track';

  const { artists, album, albumId } = extractArtistsAndAlbum(raw);
  const artist = artists.map((a) => a.name).filter(Boolean).join(', ') || 'Unknown Artist';

  const bestThumbnail =
    pickBestThumbnail(raw.thumbnail) ||
    pickBestThumbnail(raw.thumbnails) ||
    pickBestThumbnail(raw.content_image?.image) ||
    `https://i.ytimg.com/vi/${videoId}/hqdefault.jpg`;

  let durationMs =
    parseDurationToMs(raw.duration) ||
    parseDurationToMs(raw.duration_seconds) ||
    parseDurationToMs(raw.length_seconds) ||
    parseDurationToMs(raw.length_text);

  if (!durationMs && Array.isArray(raw.flex_columns)) {
    for (const col of raw.flex_columns) {
      const runs = col?.title?.runs || [];
      for (const run of runs) {
        const parsed = parseDurationToMs(run?.text);
        if (parsed > 0) {
          durationMs = parsed;
          break;
        }
      }
      if (durationMs > 0) break;
    }
  }
  if (!durationMs && Array.isArray(raw.fixed_columns)) {
    for (const col of raw.fixed_columns) {
      const parsed = parseDurationToMs(textFromNode(col?.title));
      if (parsed > 0) {
        durationMs = parsed;
        break;
      }
    }
  }

  return {
    id: videoId,
    provider: 'ytmusic',
    source: 'ytmusic',
    providerSongId: videoId,
    name,
    title: name,
    artist,
    artists,
    album,
    albumId,
    cover: bestThumbnail,
    picUrl: bestThumbnail,
    duration: durationMs,
    dt: durationMs,
    playable: true,
    url: `https://music.youtube.com/watch?v=${videoId}`,
  };
}

function mapYtMusicPlaylistSummary(raw) {
  if (!raw || typeof raw !== 'object') return null;
  if (raw.type === 'Message' || raw.type === 'MusicNavigationButton') return null;

  const browseId =
    raw.id ||
    raw.content_id ||
    raw.endpoint?.payload?.browseId ||
    raw.navigation_endpoint?.payload?.browseId ||
    '';
  const playlistId = extractPlaylistId(String(browseId || ''));
  if (!playlistId) return null;

  const pageType =
    raw.endpoint?.payload?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType || '';
  const looksLikePlaylist =
    raw.item_type === 'playlist' ||
    pageType === 'MUSIC_PAGE_TYPE_PLAYLIST' ||
    /^(VL|PL|RD|OLAK|UU|LL)/.test(playlistId);
  if (!looksLikePlaylist) return null;

  const name =
    textFromNode(raw.title) ||
    textFromNode(raw.name) ||
    textFromNode(raw.metadata?.title) ||
    textFromNode(raw.flex_columns?.[0]?.title) ||
    'YouTube Music Playlist';

  const cover =
    pickBestThumbnail(raw.thumbnail) ||
    pickBestThumbnail(raw.thumbnails) ||
    pickBestThumbnail(raw.content_image?.image) ||
    '';

  const creator =
    (raw.author && (raw.author.name || textFromNode(raw.author))) ||
    (Array.isArray(raw.authors) && raw.authors[0] && (raw.authors[0].name || textFromNode(raw.authors[0]))) ||
    textFromNode(raw.subtitle) ||
    '';

  let trackCount = 0;
  const countSource = textFromNode(raw.song_count) || textFromNode(raw.item_count) || textFromNode(raw.subtitle);
  const countMatch = countSource.match(/(\d[\d.,]*)\s*(?:bản nhạc|bài hát|tracks?|songs?|videos?)/i);
  if (countMatch) {
    trackCount = Number(countMatch[1].replace(/[.,]/g, '')) || 0;
  }

  return {
    id: playlistId,
    provider: 'ytmusic',
    source: 'ytmusic',
    name,
    title: name,
    cover,
    picUrl: cover,
    creator,
    trackCount,
    url: `https://music.youtube.com/playlist?list=${playlistId.replace(/^VL/, '')}`,
  };
}

function collectNodesFromSearchResponse(res) {
  const nodes = [];
  if (!res || typeof res !== 'object') return nodes;
  if (Array.isArray(res.results)) nodes.push(...res.results);
  if (Array.isArray(res.songs?.contents)) nodes.push(...res.songs.contents);
  if (Array.isArray(res.videos?.contents)) nodes.push(...res.videos.contents);
  if (Array.isArray(res.playlists?.contents)) nodes.push(...res.playlists.contents);
  if (Array.isArray(res.contents)) {
    for (const shelf of res.contents) {
      if (!shelf) continue;
      if (Array.isArray(shelf.contents)) {
        nodes.push(...shelf.contents);
      } else {
        nodes.push(shelf);
      }
    }
  }
  return nodes;
}

function dedupeById(items) {
  const out = [];
  const seen = new Set();
  for (const item of items) {
    if (!item || !item.id || seen.has(item.id)) continue;
    seen.add(item.id);
    out.push(item);
  }
  return out;
}

async function searchYtMusic(query, options = {}) {
  const q = normalizeText(query);
  if (!q) {
    return { songs: [], playlists: [], hasMore: false };
  }

  const type = options.type ? String(options.type).toLowerCase() : undefined;
  const limit = Math.max(1, Math.min(100, Number(options.limit || 20)));
  const offset = Math.max(0, Number(options.offset || 0));

  const yt = await getInnertube();
  let page = options.continuation
    ? await options.continuation
    : await yt.music.search(q, type ? { type } : undefined);

  const collectedNodes = collectNodesFromSearchResponse(page);
  const targetCount = offset + limit;

  let guard = 0;
  while (
    collectedNodes.length < targetCount &&
    page &&
    page.has_continuation &&
    typeof page.getContinuation === 'function' &&
    guard < 3
  ) {
    guard += 1;
    try {
      page = await page.getContinuation();
      collectedNodes.push(...collectNodesFromSearchResponse(page));
    } catch {
      break;
    }
  }

  const songsAll = [];
  const playlistsAll = [];

  for (const node of collectedNodes) {
    if (!node || node.type === 'Message') continue;
    const pl = mapYtMusicPlaylistSummary(node);
    if (pl) {
      playlistsAll.push(pl);
      continue;
    }
    if (type !== 'playlist') {
      const track = mapYtMusicTrack(node);
      if (track) songsAll.push(track);
    }
  }

  const dedupedSongs = dedupeById(songsAll);
  const dedupedPlaylists = dedupeById(playlistsAll);

  const songs = type === 'playlist' ? [] : dedupedSongs.slice(offset, offset + limit);
  const playlists = dedupedPlaylists.slice(offset, offset + limit);

  const hasMore = Boolean(
    (page && page.has_continuation) ||
    (type === 'playlist' ? dedupedPlaylists.length > offset + limit : dedupedSongs.length > offset + limit)
  );

  return { songs, playlists, hasMore };
}

async function getYtMusicHome(options = {}) {
  const yt = await getInnertube();
  const limitSongs = Math.max(1, Math.min(50, Number(options.limit || 20)));

  const dailySongs = [];
  const playlists = [];
  const charts = [];

  const [homeRes, exploreRes] = await Promise.allSettled([
    yt.music.getHomeFeed(),
    yt.music.getExplore(),
  ]);

  if (homeRes.status === 'fulfilled' && homeRes.value) {
    for (const sec of homeRes.value.sections || []) {
      const secTitle = normalizeText(textFromNode(sec.header?.title) || textFromNode(sec.title)).toLowerCase();
      const isChartSection = /thịnh hành|chart|trending|bảng xếp hạng|top/i.test(secTitle);
      for (const item of sec.contents || []) {
        const pl = mapYtMusicPlaylistSummary(item);
        if (pl) {
          playlists.push(pl);
          continue;
        }
        const track = mapYtMusicTrack(item);
        if (track) {
          if (isChartSection) charts.push(track);
          else dailySongs.push(track);
        }
      }
    }
  }

  if (exploreRes.status === 'fulfilled' && exploreRes.value) {
    for (const sec of exploreRes.value.sections || []) {
      const secTitle = normalizeText(textFromNode(sec.header?.title) || textFromNode(sec.title)).toLowerCase();
      const isChartSection = /thịnh hành|chart|trending|video nhạc mới|top/i.test(secTitle);
      for (const item of sec.contents || []) {
        const pl = mapYtMusicPlaylistSummary(item);
        if (pl) {
          playlists.push(pl);
          continue;
        }
        const track = mapYtMusicTrack(item);
        if (track) {
          if (isChartSection || charts.length < limitSongs) charts.push(track);
          if (dailySongs.length < limitSongs) dailySongs.push(track);
        }
      }
    }
  }

  // Fallback searches if sections are sparse
  const fallbackTasks = [];
  if (dailySongs.length < 6) {
    fallbackTasks.push(
      searchYtMusic('V-Pop Hits Việt Nam', { type: 'song', limit: 15 })
        .then((fallbackSongs) => {
          dailySongs.push(...(fallbackSongs.songs || []));
        })
        .catch(() => {})
    );
  }
  if (playlists.length < 4) {
    fallbackTasks.push(
      searchYtMusic('Top Hits V-Pop Global', { type: 'playlist', limit: 10 })
        .then((fallbackPlaylists) => {
          playlists.push(...(fallbackPlaylists.playlists || []));
        })
        .catch(() => {})
    );
  }
  if (fallbackTasks.length > 0) {
    await Promise.allSettled(fallbackTasks);
  }
  if (charts.length < 6) {
    charts.push(...dailySongs);
  }

  return {
    dailySongs: dedupeById(dailySongs).slice(0, limitSongs),
    playlists: dedupeById(playlists).slice(0, limitSongs),
    charts: dedupeById(charts).slice(0, limitSongs),
  };
}

function getCachedStream(videoId) {
  const entry = streamCache.get(videoId);
  if (!entry) return null;
  if (Date.now() >= entry.expiresAt) {
    streamCache.delete(videoId);
    return null;
  }
  return { ...entry.value };
}

function setCachedStream(videoId, value) {
  streamCache.set(videoId, {
    expiresAt: Date.now() + STREAM_CACHE_TTL_MS,
    value: { ...value },
  });
}

async function probeStreamUrl(url) {
  if (!url || typeof url !== 'string') return { ok: false, status: 0 };
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), STREAM_PROBE_TIMEOUT_MS);
  try {
    const response = await runtime.fetch(url, {
      method: 'GET',
      headers: {
        Range: 'bytes=0-',
        'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
      },
      signal: controller.signal,
    });
    const status = Number(response && response.status ? response.status : 0);
    if (status === 200 || status === 206) {
      if (response.body && typeof response.body.getReader === 'function') {
        const reader = response.body.getReader();
        let bytesRead = 0;
        try {
          const first = await reader.read();
          if (first && !first.done && first.value) {
            bytesRead = first.value.byteLength || first.value.length || 0;
          }
        } finally {
          reader.cancel().catch(() => {});
        }
        return { ok: bytesRead > 0, status, bytesRead };
      }
      if (response.body && typeof response.body.cancel === 'function') {
        response.body.cancel().catch(() => {});
      }
      return { ok: true, status };
    }
    if (response && response.body && typeof response.body.cancel === 'function') {
      response.body.cancel().catch(() => {});
    }
    return { ok: false, status };
  } catch {
    return { ok: false, status: 0 };
  } finally {
    clearTimeout(timer);
  }
}

function getDefaultYtDlpCacheDir() {
  if (process.env.MINERADIO_YTDLP_CACHE_DIR) {
    return path.resolve(process.env.MINERADIO_YTDLP_CACHE_DIR);
  }
  if (process.env.MINERADIO_USER_DATA_DIR) {
    return path.join(path.resolve(process.env.MINERADIO_USER_DATA_DIR), 'bin');
  }
  const appDataBase = process.env.LOCALAPPDATA || process.env.APPDATA;
  if (appDataBase) {
    return path.join(path.resolve(appDataBase), 'Mineradio', 'bin');
  }
  return path.join(os.tmpdir(), 'mineradio-bin');
}

const YTDLP_MIN_SIZE_BYTES = 1024 * 1024;
const YTDLP_DOWNLOAD_TIMEOUT_MS = 30000;
const YTDLP_CHECKSUMS_TIMEOUT_MS = 8000;
const YTDLP_SHA256SUMS_URL = 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS';

function isValidYtDlpMagic(headerBytes, platform = process.platform) {
  if (!headerBytes || headerBytes.length < 2) return false;
  if (platform === 'win32') {
    return headerBytes[0] === 0x4d && headerBytes[1] === 0x5a; // 'MZ'
  }
  const isElf =
    headerBytes.length >= 4 &&
    headerBytes[0] === 0x7f &&
    headerBytes[1] === 0x45 &&
    headerBytes[2] === 0x4c &&
    headerBytes[3] === 0x46; // '\x7fELF'
  const isShebang = headerBytes[0] === 0x23 && headerBytes[1] === 0x21; // '#!'
  return isElf || isShebang;
}

function isValidYtDlpBinaryBuffer(buffer, platform = process.platform) {
  if (!Buffer.isBuffer(buffer) || buffer.length < YTDLP_MIN_SIZE_BYTES) return false;
  return isValidYtDlpMagic(buffer, platform);
}

function isValidExistingYtDlpFile(filePath, platform = process.platform) {
  try {
    const stat = fs.statSync(filePath);
    if (!stat.isFile() || stat.size < YTDLP_MIN_SIZE_BYTES) return false;
    const header = Buffer.alloc(4);
    const fd = fs.openSync(filePath, 'r');
    try {
      const bytesRead = fs.readSync(fd, header, 0, 4, 0);
      if (bytesRead < 2) return false;
    } finally {
      fs.closeSync(fd);
    }
    if (!isValidYtDlpMagic(header, platform)) return false;

    const sidecarPath = `${filePath}.sha256`;
    if (fs.existsSync(sidecarPath)) {
      const expected = String(fs.readFileSync(sidecarPath, 'utf8') || '').trim().toLowerCase();
      if (!/^[a-f0-9]{64}$/.test(expected)) return false;
      const actual = crypto.createHash('sha256').update(fs.readFileSync(filePath)).digest('hex').toLowerCase();
      if (actual !== expected) return false;
    }
    return true;
  } catch {
    return false;
  }
}

function parseSha256SumsForFile(sumsText, fileName) {
  if (typeof sumsText !== 'string' || !sumsText.trim()) return '';
  for (const rawLine of sumsText.split(/\r?\n/)) {
    const m = rawLine.trim().match(/^([a-fA-F0-9]{64})\s+\*?([^\s]+)$/);
    if (m && m[2] === fileName) {
      return m[1].toLowerCase();
    }
  }
  return '';
}

async function ensureYtDlpBinary() {
  const dir = getDefaultYtDlpCacheDir();
  const exeName = process.platform === 'win32' ? 'yt-dlp.exe' : 'yt-dlp';
  const targetPath = path.join(dir, exeName);
  if (fs.existsSync(targetPath)) {
    if (isValidExistingYtDlpFile(targetPath)) {
      return targetPath;
    }
    try {
      fs.unlinkSync(targetPath);
    } catch {
      // ignore unlink error; rename will overwrite
    }
  }

  fs.mkdirSync(dir, { recursive: true });
  const downloadUrl =
    process.platform === 'win32'
      ? YTDLP_RELEASE_URL
      : 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp';

  const dlCtrl = new AbortController();
  const dlTimer = setTimeout(() => dlCtrl.abort(), YTDLP_DOWNLOAD_TIMEOUT_MS);
  let res;
  try {
    res = await runtime.fetch(downloadUrl, { redirect: 'follow', signal: dlCtrl.signal });
  } finally {
    clearTimeout(dlTimer);
  }
  if (!res || !res.ok) {
    throw createError('YTDLP_DOWNLOAD_FAILED', `Failed to download yt-dlp (${res ? res.status : 'no response'})`);
  }
  const buffer = Buffer.from(await res.arrayBuffer());
  if (!isValidYtDlpBinaryBuffer(buffer)) {
    throw createError('YTDLP_DOWNLOAD_FAILED', 'Downloaded yt-dlp binary failed size or magic-byte validation');
  }

  let sumsText = '';
  const sumCtrl = new AbortController();
  const sumTimer = setTimeout(() => sumCtrl.abort(), YTDLP_CHECKSUMS_TIMEOUT_MS);
  try {
    const sumRes = await runtime.fetch(YTDLP_SHA256SUMS_URL, { redirect: 'follow', signal: sumCtrl.signal });
    if (sumRes && sumRes.ok && typeof sumRes.text === 'function') {
      sumsText = await sumRes.text();
    }
  } catch {
    // Non-fatal if SHA2-256SUMS endpoint is unreachable/timed out
  } finally {
    clearTimeout(sumTimer);
  }

  const expectedHash = parseSha256SumsForFile(sumsText, exeName);
  const allowUnverified = process.env.MINERADIO_YTDLP_ALLOW_UNVERIFIED === '1';
  if (!expectedHash && !allowUnverified) {
    throw createError(
      'YTDLP_CHECKSUM_UNAVAILABLE',
      `Unable to verify SHA-256 checksum for ${exeName} from release SHA2-256SUMS`
    );
  }
  const actualHash = crypto.createHash('sha256').update(buffer).digest('hex').toLowerCase();
  if (expectedHash && actualHash !== expectedHash) {
    throw createError(
      'YTDLP_CHECKSUM_MISMATCH',
      `Downloaded yt-dlp SHA-256 mismatch (expected ${expectedHash}, got ${actualHash})`
    );
  }

  const tmpPath = `${targetPath}.tmp-${process.pid}-${Date.now()}`;
  fs.writeFileSync(tmpPath, buffer);
  if (process.platform !== 'win32') {
    fs.chmodSync(tmpPath, 0o755);
  }
  fs.renameSync(tmpPath, targetPath);
  if (expectedHash) {
    fs.writeFileSync(`${targetPath}.sha256`, `${expectedHash}\n`, 'utf8');
  }
  return targetPath;
}

async function resolveYtDlpBinary() {
  const customPath = normalizeText(process.env.MINERADIO_YTDLP_PATH);
  if (customPath && fs.existsSync(customPath)) {
    return customPath;
  }

  const cachedPath = path.join(getDefaultYtDlpCacheDir(), process.platform === 'win32' ? 'yt-dlp.exe' : 'yt-dlp');
  if (isValidExistingYtDlpFile(cachedPath)) {
    return cachedPath;
  }

  const lookupCmd = process.platform === 'win32' ? 'where.exe' : 'which';
  try {
    const { stdout } = await runtime.execFile(lookupCmd, ['yt-dlp'], { timeout: 3000 });
    const firstLine = String(stdout || '')
      .split(/\r?\n/)
      .map((s) => s.trim())
      .find(Boolean);
    if (firstLine && fs.existsSync(firstLine)) {
      return firstLine;
    }
  } catch {
    // not in PATH; fall through to ensureYtDlpBinary
  }

  const ensureFn = runtime.ensureYtDlpBinary || ensureYtDlpBinary;
  return ensureFn();
}

async function resolveViaYoutubei(videoId) {
  const yt = await getInnertube();
  const player = yt.session && yt.session.player;

  // Try IOS client first or standard getBasicInfo/getInfo defensively
  const attempts = [
    () => yt.getBasicInfo(videoId, { client: 'IOS' }),
    () => yt.getBasicInfo(videoId),
    () => yt.getInfo(videoId),
  ];

  for (const attempt of attempts) {
    try {
      const info = await attempt();
      if (!info || typeof info.chooseFormat !== 'function') continue;

      const format = info.chooseFormat({ type: 'audio', quality: 'best' });
      if (!format) continue;

      let url = format.url || '';
      if (!url && typeof format.decipher === 'function') {
        url = await format.decipher(player);
      }
      if (!url || typeof url !== 'string') continue;

      const probe = await probeStreamUrl(url);
      if (!probe.ok) continue;

      const durationSec = Number(info.basic_info?.duration || 0);
      const durationMs =
        Number(format.approx_duration_ms || 0) ||
        (durationSec > 0 ? Math.round(durationSec * 1000) : 0);

      return {
        url,
        protocol: 'http',
        mimeType: format.mime_type || 'audio/mp4',
        quality: 'exhigh',
        bitrate: Number(format.bitrate || 128000),
        duration: durationMs,
        source: 'ytmusic',
        engine: 'youtubei',
      };
    } catch {
      // try next client or fallback to yt-dlp
    }
  }

  return null;
}

async function resolveViaYtDlp(videoId) {
  const resolveFn = runtime.resolveYtDlpBinary || resolveYtDlpBinary;
  const ytDlpPath = await resolveFn();
  const watchUrl = `https://www.youtube.com/watch?v=${videoId}`;

  const { stdout } = await runtime.execFile(
    ytDlpPath,
    [
      '--no-playlist',
      '--no-warnings',
      '--no-cache-dir',
      '-g',
      '-f',
      'bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio/best',
      watchUrl,
    ],
    { timeout: YTDLP_TIMEOUT_MS }
  );

  const streamUrl = String(stdout || '')
    .split(/\r?\n/)
    .map((line) => line.trim())
    .find((line) => /^https?:\/\//i.test(line));

  if (!streamUrl) {
    throw createError('YTDLP_NO_STREAM_URL', 'yt-dlp returned no playable stream URL');
  }

  let mimeType = 'audio/mp4';
  if (/[?&]mime=audio%2Fwebm/i.test(streamUrl) || /mime=audio\/webm/i.test(streamUrl)) {
    mimeType = 'audio/webm';
  }

  return {
    url: streamUrl,
    protocol: 'http',
    mimeType,
    quality: 'exhigh',
    bitrate: 128000,
    duration: 0,
    source: 'ytmusic',
    engine: 'yt-dlp',
  };
}

async function getYtMusicSongUrl(videoIdOrUrl, options = {}) {
  const videoId = extractVideoId(videoIdOrUrl);
  if (!videoId) {
    throw createError('YTMUSIC_INVALID_VIDEO_ID', 'Invalid YouTube video ID or URL');
  }

  if (!options.skipCache && !options.forceRefresh) {
    const cached = getCachedStream(videoId);
    if (cached) {
      return cached;
    }
  }

  if (streamInflight.has(videoId)) {
    return streamInflight.get(videoId);
  }

  const job = (async () => {
    let resolved = null;
    let primaryError = null;

    const tryYtDlp = async () => {
      try {
        const candidate = await resolveViaYtDlp(videoId);
        if (!candidate || !candidate.url) return null;
        const probe = await probeStreamUrl(candidate.url);
        if (!probe.ok) {
          throw createError(
            'YTDLP_STREAM_UNPLAYABLE',
            `yt-dlp stream returned HTTP ${probe.status || 0}`
          );
        }
        return candidate;
      } catch (err) {
        if (!primaryError) primaryError = err;
        return null;
      }
    };

    const tryYoutubei = async () => {
      try {
        return await resolveViaYoutubei(videoId);
      } catch (err) {
        if (!primaryError) primaryError = err;
        return null;
      }
    };

    if (options.preferYoutubei || options.forceYoutubei) {
      resolved = await tryYoutubei();
      if (!resolved && !options.forceYoutubei) {
        resolved = await tryYtDlp();
      }
    } else if (options.forceYtDlp) {
      resolved = await tryYtDlp();
    } else {
      resolved = await tryYtDlp();
      if (!resolved) {
        resolved = await tryYoutubei();
      }
    }

    if (!resolved || !resolved.url) {
      throw primaryError || createError('YTMUSIC_NO_PLAYABLE_STREAM', 'Không tìm thấy luồng phát khả dụng cho YouTube Music.');
    }

    setCachedStream(videoId, resolved);
    return { ...resolved };
  })();

  streamInflight.set(videoId, job);
  try {
    return await job;
  } finally {
    streamInflight.delete(videoId);
  }
}

async function getYtMusicLyric(videoIdOrUrl) {
  const videoId = extractVideoId(videoIdOrUrl);
  if (!videoId) {
    throw createError('YTMUSIC_INVALID_VIDEO_ID', 'Invalid YouTube video ID or URL');
  }

  const yt = await getInnertube();
  let plainLyrics = '';
  try {
    const lyr = await yt.music.getLyrics(videoId);
    plainLyrics = String(lyr?.description?.text || lyr?.text || '').trim();
  } catch {
    plainLyrics = '';
  }

  return {
    lrc: '',
    tlyric: '',
    klyric: '',
    plainLyrics,
    synced: false,
    source: 'ytmusic',
  };
}

async function getYtMusicPlaylist(idOrUrl, options = {}) {
  const playlistId = extractPlaylistId(idOrUrl);
  if (!playlistId) {
    throw createError('YTMUSIC_INVALID_PLAYLIST_ID', 'Invalid YouTube playlist ID or URL');
  }

  const limit = Math.max(1, Math.min(200, Number(options.limit || 100)));
  const yt = await getInnertube();

  let rawPlaylist = null;
  let usedFallback = false;

  try {
    rawPlaylist = await yt.music.getPlaylist(playlistId);
  } catch {
    rawPlaylist = null;
  }

  const musicItems = rawPlaylist && (rawPlaylist.items || rawPlaylist.contents);
  if (!rawPlaylist || !Array.isArray(musicItems) || musicItems.length === 0) {
    usedFallback = true;
    rawPlaylist = await yt.getPlaylist(playlistId.replace(/^VL/, ''));
  }

  const rawItems = (rawPlaylist && (rawPlaylist.items || rawPlaylist.videos || rawPlaylist.contents)) || [];
  const tracks = dedupeById(rawItems.map(mapYtMusicTrack).filter(Boolean)).slice(0, limit);

  let name = 'YouTube Music Playlist';
  let cover = '';
  let creator = '';
  let trackCount = tracks.length;

  if (!usedFallback && rawPlaylist && rawPlaylist.header) {
    name = textFromNode(rawPlaylist.header.title) || name;
    cover = pickBestThumbnail(rawPlaylist.header.thumbnail) || (tracks[0] && tracks[0].cover) || '';
    creator =
      (rawPlaylist.header.author && (rawPlaylist.header.author.name || textFromNode(rawPlaylist.header.author))) ||
      textFromNode(rawPlaylist.header.subtitle) ||
      '';
    const sub2 = textFromNode(rawPlaylist.header.second_subtitle);
    const m = sub2.match(/(\d[\d.,]*)\s*(?:bản nhạc|bài hát|tracks?|songs?|videos?)/i);
    if (m) {
      trackCount = Number(m[1].replace(/[.,]/g, '')) || tracks.length;
    }
  } else if (rawPlaylist && rawPlaylist.info) {
    name = textFromNode(rawPlaylist.info.title) || name;
    cover = pickBestThumbnail(rawPlaylist.info.thumbnails) || (tracks[0] && tracks[0].cover) || '';
    creator = (rawPlaylist.info.author && rawPlaylist.info.author.name) || '';
    trackCount = Number(rawPlaylist.info.total_items || tracks.length) || tracks.length;
  }

  return {
    playlist: {
      id: playlistId,
      provider: 'ytmusic',
      name,
      cover,
      trackCount,
      creator,
    },
    tracks,
  };
}

async function getYtMusicAlbum(idOrUrl, options = {}) {
  const albumId = extractAlbumId(idOrUrl);
  if (!albumId) {
    throw createError('YTMUSIC_INVALID_ALBUM_ID', 'Invalid YouTube Music album ID or URL');
  }

  const limit = Math.max(1, Math.min(200, Number(options.limit || 80)));
  const yt = await getInnertube();

  let rawAlbum = null;
  if (yt && yt.music && typeof yt.music.getAlbum === 'function') {
    try {
      rawAlbum = await yt.music.getAlbum(albumId);
    } catch {
      rawAlbum = null;
    }
  }

  const rawItems = (rawAlbum && (rawAlbum.contents || rawAlbum.items)) || [];
  if (rawAlbum && Array.isArray(rawItems) && rawItems.length > 0) {
    const header = rawAlbum.header || {};
    const name = textFromNode(header.title) || 'YouTube Music Album';
    const cover =
      pickBestThumbnail(header.thumbnail || header.thumbnails || rawAlbum.background) || '';

    let artist =
      (header.author && (header.author.name || textFromNode(header.author))) ||
      textFromNode(header.strapline_text_one) ||
      '';
    if (!artist && Array.isArray(header.subtitle?.runs)) {
      const parts = [];
      for (const run of header.subtitle.runs) {
        const t = normalizeText(run && run.text);
        if (!t || isMetadataNoiseRun(t)) continue;
        parts.push(t);
      }
      artist = parts.join(', ');
    }

    const mappedSongs = dedupeById(rawItems.map(mapYtMusicTrack).filter(Boolean))
      .slice(0, limit)
      .map((song) => {
        const resolvedArtist =
          song.artist && song.artist !== 'Unknown Artist'
            ? song.artist
            : artist || song.artist || 'Unknown Artist';
        const resolvedArtists =
          Array.isArray(song.artists) && song.artists.length > 0
            ? song.artists
            : resolvedArtist && resolvedArtist !== 'Unknown Artist'
              ? [{ id: '', name: resolvedArtist }]
              : [];
        return {
          ...song,
          album: song.album || name,
          albumId: song.albumId || albumId,
          cover: song.cover || cover,
          picUrl: song.picUrl || song.cover || cover,
          artist: resolvedArtist,
          artists: resolvedArtists,
        };
      });

    const albumCover = cover || (mappedSongs[0] && mappedSongs[0].cover) || '';
    const albumArtist = artist || (mappedSongs[0] && mappedSongs[0].artist) || '';

    return {
      album: {
        id: albumId,
        provider: 'ytmusic',
        name,
        cover: albumCover,
        artist: albumArtist,
      },
      songs: mappedSongs,
    };
  }

  // Fallback to playlist lookup (e.g. OLAK5uy_* or playlist-backed album ID)
  const pl = await getYtMusicPlaylist(albumId, { limit });
  const tracks = (pl && pl.tracks) || [];
  const plInfo = (pl && pl.playlist) || {};
  return {
    album: {
      id: plInfo.id || albumId,
      provider: 'ytmusic',
      name: plInfo.name || 'YouTube Music Album',
      cover: plInfo.cover || (tracks[0] && tracks[0].cover) || '',
      artist: plInfo.creator || (tracks[0] && tracks[0].artist) || '',
    },
    songs: tracks,
  };
}

async function searchYtMusicPodcasts(query, limit = 15) {
  const q = normalizeText(query) || 'podcast';
  const maxItems = Math.max(1, Math.min(50, Number(limit || 15)));

  const primary = await searchYtMusic(q, { type: 'podcast', limit: maxItems });
  if (primary.songs.length > 0) {
    return { items: primary.songs.slice(0, maxItems) };
  }

  const fallbackQuery = /podcast|radio|mix|dj/i.test(q) ? q : `${q} podcast`;
  const secondary = await searchYtMusic(fallbackQuery, { type: 'video', limit: maxItems });
  if (secondary.songs.length > 0) {
    return { items: secondary.songs.slice(0, maxItems) };
  }

  const tertiary = await searchYtMusic(fallbackQuery, { type: 'song', limit: maxItems });
  return { items: tertiary.songs.slice(0, maxItems) };
}

async function getYtMusicHotPodcasts(limit = 15) {
  const maxItems = Math.max(1, Math.min(50, Number(limit || 15)));
  const queries = ['podcast vietnam', 'lofi chill mix radio'];
  const collected = [];

  for (const q of queries) {
    if (collected.length >= maxItems) break;
    try {
      const res = await searchYtMusicPodcasts(q, maxItems);
      collected.push(...res.items);
    } catch {
      // continue to next query
    }
  }

  return { items: dedupeById(collected).slice(0, maxItems) };
}

function resetRuntimeForTests() {
  innertubePromise = null;
  streamCache.clear();
  streamInflight.clear();
  runtime.importYoutubei = () => import('youtubei.js');
  runtime.fetch = (...args) => globalThis.fetch(...args);
  runtime.execFile = (...args) => execFileAsync(...args);
  runtime.resolveYtDlpBinary = null;
  runtime.ensureYtDlpBinary = null;
}

module.exports = {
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
  resolveYtDlpBinary,
  ensureYtDlpBinary,
  _test: {
    runtime,
    streamCache,
    probeStreamUrl,
    getInnertube,
    resetRuntimeForTests,
    getDefaultYtDlpCacheDir,
    isValidYtDlpBinaryBuffer,
    isValidExistingYtDlpFile,
    parseSha256SumsForFile,
    setInnertubePromise: (p) => {
      innertubePromise = p;
    },
  },
};
