'use strict';

const {
  cleanTrackTitleForLyrics,
  cleanArtistNameForLyrics,
} = require('./lrclib-api');

const DEFAULT_FALLBACK_ORDER = ['ytmusic', 'soundcloud', 'audius', 'jiosaavn', 'nct'];
const UNWANTED_EDIT_KEYWORDS = [
  'remix',
  '8d',
  'slowed',
  'reverb',
  'nightcore',
  'cover',
  'karaoke',
  'instrumental',
  'mashup',
  'sped up',
  'speed up',
];

const lazyModules = {};

function loadProviderModule(name, deps) {
  const overrides = (deps && (deps.providers || deps)) || {};
  if (overrides[name]) return overrides[name];
  if (lazyModules[name]) {
    return lazyModules[name];
  }
  const moduleMap = {
    ytmusic: './ytmusic-api',
    soundcloud: './soundcloud-api',
    audius: './audius-api',
    deezer: './deezer-api',
    jiosaavn: './jiosaavn-api',
    radio: './radiobrowser-api',
    nct: './nct-api',
    lrclib: './lrclib-api',
  };
  const modulePath = moduleMap[name];
  if (!modulePath) return null;
  try {
    const loaded = require(modulePath);
    if (loaded) lazyModules[name] = loaded;
    return loaded || null;
  } catch (_) {
    return null;
  }
}

function normalizeMatchText(str) {
  return String(str || '')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[\u0111\u0110]/g, 'd')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s]/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function tokenizeNormalized(normStr) {
  return normStr ? normStr.split(' ').filter(Boolean) : [];
}

function tokenOverlapRatio(aNorm, bNorm) {
  const aTokens = new Set(tokenizeNormalized(aNorm));
  const bTokens = new Set(tokenizeNormalized(bNorm));
  if (!aTokens.size || !bTokens.size) return 0;
  let shared = 0;
  for (const t of aTokens) {
    if (bTokens.has(t)) shared += 1;
  }
  return shared / Math.max(aTokens.size, bTokens.size);
}

function hasEditKeyword(normText, keyword) {
  if (!normText) return false;
  const escaped = keyword.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(`(?:^|\\s)${escaped}(?:$|\\s)`, 'i').test(normText);
}

function extractDurationSec(track) {
  if (!track || typeof track !== 'object') return 0;
  if (Number(track.durationSec) > 0) return Number(track.durationSec);
  const msOrSec = Number(track.duration || track.dt || 0);
  if (!(msOrSec > 0)) return 0;
  return msOrSec > 1000 ? msOrSec / 1000 : msOrSec;
}

function normalizeTrack(raw, provider) {
  if (!raw || typeof raw !== 'object') return null;
  const resolvedProvider = String(provider || raw.provider || raw.source || 'unknown').toLowerCase();
  const id = String(raw.id || raw.providerSongId || raw.key || raw.videoId || '').trim();
  const name = String(raw.name || raw.title || '').trim();

  let artists = [];
  if (Array.isArray(raw.artists) && raw.artists.length) {
    artists = raw.artists
      .map((a) => (typeof a === 'string'
        ? { id: '', name: a.trim() }
        : { id: String((a && (a.id || a.key)) || ''), name: String((a && a.name) || '').trim() }))
      .filter((a) => a.name);
  } else if (Array.isArray(raw.artist) && raw.artist.length) {
    artists = raw.artist
      .map((a) => ({ id: String((a && (a.id || a.key)) || ''), name: String((a && a.name) || '').trim() }))
      .filter((a) => a.name);
  }

  const artistStr = typeof raw.artist === 'string' && raw.artist.trim()
    ? raw.artist.trim()
    : String(raw.artistName || artists.map((a) => a.name).join(', ') || '').trim();

  if (!artists.length && artistStr) {
    artists = artistStr
      .split(/\s*,\s*/)
      .map((n) => ({ id: '', name: n.trim() }))
      .filter((a) => a.name);
  }

  const albumObj = raw.album && !Array.isArray(raw.album) && typeof raw.album === 'object' ? raw.album : null;
  const album = albumObj ? String(albumObj.name || '') : String(raw.album || raw.albumName || '');
  const albumId = String(raw.albumId || (albumObj && (albumObj.id || albumObj.key)) || '');
  const cover = String(raw.cover || raw.picUrl || raw.artwork || raw.image || (albumObj && albumObj.picUrl) || '').trim();

  let durationMs = Number(raw.duration || raw.dt || 0);
  if (!(durationMs > 0) && Number(raw.durationSec) > 0) {
    durationMs = Math.round(Number(raw.durationSec) * 1000);
  } else {
    durationMs = Math.max(0, Math.round(durationMs));
  }

  const out = {
    id,
    provider: resolvedProvider,
    source: resolvedProvider,
    providerSongId: String(raw.providerSongId || id),
    name,
    title: name,
    artist: artistStr,
    artists,
    album,
    albumId,
    cover,
    picUrl: cover,
    duration: durationMs,
    dt: durationMs,
    playable: raw.playable !== false,
    url: String(raw.url || raw.permalink_url || raw.linkShare || ''),
  };
  if (raw.isLiveStream || resolvedProvider === 'radio') out.isLiveStream = true;
  if (raw.previewUrl) out.previewUrl = String(raw.previewUrl);
  if (raw.streamUrl) out.streamUrl = String(raw.streamUrl);
  if (raw.country) out.country = String(raw.country);
  if (raw.countryCode) out.countryCode = String(raw.countryCode);
  if (Number(raw.bitrate) > 0) out.bitrate = Number(raw.bitrate);
  if (raw.codec) out.codec = String(raw.codec);
  if (Array.isArray(raw.tags) && raw.tags.length) out.tags = raw.tags.slice();
  return out;
}

function scoreTrackMatch(target, candidate) {
  if (!target || !candidate) return 0;

  const targetRawTitle = String(target.name || target.title || '');
  const candRawTitle = String(candidate.name || candidate.title || '');
  const targetCleanTitle = normalizeMatchText(cleanTrackTitleForLyrics(targetRawTitle));
  const candCleanTitle = normalizeMatchText(cleanTrackTitleForLyrics(candRawTitle));
  const targetFullTitleNorm = normalizeMatchText(targetRawTitle);
  const candFullTitleNorm = normalizeMatchText(candRawTitle);

  if (!targetCleanTitle || !candCleanTitle) return 0;

  let score = 0;

  if (candCleanTitle === targetCleanTitle) {
    score += 55;
  } else if (
    (candCleanTitle.length >= 6 && targetCleanTitle.length >= 6) &&
    (candCleanTitle.includes(targetCleanTitle) || targetCleanTitle.includes(candCleanTitle))
  ) {
    score += 38;
  } else {
    const titleRatio = tokenOverlapRatio(candCleanTitle, targetCleanTitle);
    if (titleRatio === 0) {
      return 0;
    }
    score += Math.round(titleRatio * 36);
  }

  const targetArtistStr = String(target.artist || target.artistName || '');
  const candArtistStr = String(candidate.artist || candidate.artistName || '');
  const targetArtistFull = normalizeMatchText(targetArtistStr);
  const candArtistFull = normalizeMatchText(candArtistStr);
  const targetPrimaryArtist = normalizeMatchText(cleanArtistNameForLyrics(targetArtistStr));
  const candPrimaryArtist = normalizeMatchText(cleanArtistNameForLyrics(candArtistStr));

  if (targetArtistFull && candArtistFull) {
    if (candArtistFull === targetArtistFull || (targetPrimaryArtist && candPrimaryArtist === targetPrimaryArtist)) {
      score += 30;
    } else if (
      (targetPrimaryArtist.length >= 3 && candArtistFull.includes(targetPrimaryArtist)) ||
      (candPrimaryArtist.length >= 3 && targetArtistFull.includes(candPrimaryArtist)) ||
      (targetArtistFull.length >= 3 && candArtistFull.includes(targetArtistFull)) ||
      (candArtistFull.length >= 3 && targetArtistFull.includes(candArtistFull))
    ) {
      score += 22;
    } else {
      const artistRatio = tokenOverlapRatio(candArtistFull, targetArtistFull);
      score += artistRatio > 0 ? Math.round(artistRatio * 18) : -12;
    }
  }

  const targetSec = extractDurationSec(target);
  const candSec = extractDurationSec(candidate);
  if (targetSec > 0 && candSec > 0) {
    const diff = Math.abs(candSec - targetSec);
    if (diff <= 5) score += 20;
    else if (diff <= 12) score += 10;
    else if (diff > 40) score -= 20;
  }

  // Penalize unwanted edits (remix, 8D, slowed, cover, etc.) unless present in target title
  let unwantedHits = 0;
  for (const kw of UNWANTED_EDIT_KEYWORDS) {
    if (hasEditKeyword(candFullTitleNorm, kw) && !hasEditKeyword(targetFullTitleNorm, kw)) {
      unwantedHits += 1;
    }
  }
  if (unwantedHits > 0) {
    score -= 45 + (unwantedHits - 1) * 20;
  }

  if (candidate.playable === false) {
    score -= 40;
  }

  return Math.max(0, Math.round(score));
}

async function searchProviderTracks(providerName, mod, query, limit = 8) {
  if (!mod) return [];
  let res = null;
  if (providerName === 'ytmusic' && typeof mod.searchYtMusic === 'function') {
    res = await mod.searchYtMusic(query, limit);
  } else if (providerName === 'soundcloud' && typeof mod.searchSoundCloud === 'function') {
    res = await mod.searchSoundCloud(query, limit);
  } else if (providerName === 'audius' && typeof mod.searchAudius === 'function') {
    res = await mod.searchAudius(query, limit);
  } else if (providerName === 'deezer' && typeof mod.searchDeezer === 'function') {
    res = await mod.searchDeezer(query, limit);
  } else if (providerName === 'jiosaavn' && typeof mod.searchJioSaavn === 'function') {
    res = await mod.searchJioSaavn(query, limit);
  } else if (providerName === 'radio' && typeof mod.searchRadioStations === 'function') {
    res = await mod.searchRadioStations(query, { limit });
  } else if (providerName === 'nct' && typeof mod.searchNct === 'function') {
    res = await mod.searchNct(query, limit);
  } else if (typeof mod.search === 'function') {
    res = await mod.search(query, limit);
  }
  if (Array.isArray(res)) return res;
  if (res && Array.isArray(res.songs)) return res.songs;
  if (res && Array.isArray(res.tracks)) return res.tracks;
  if (res && Array.isArray(res.items)) return res.items;
  return [];
}

async function fetchProviderSongUrl(providerName, mod, songId, options = {}) {
  if (!mod || !songId) return null;
  if (providerName === 'ytmusic' && typeof mod.getYtMusicSongUrl === 'function') {
    return mod.getYtMusicSongUrl(songId, options);
  }
  if (providerName === 'soundcloud' && typeof mod.getSoundCloudSongUrl === 'function') {
    return mod.getSoundCloudSongUrl(songId, options);
  }
  if (providerName === 'audius' && typeof mod.getAudiusSongUrl === 'function') {
    return mod.getAudiusSongUrl(songId, options);
  }
  if (providerName === 'deezer' && typeof mod.getDeezerSongUrl === 'function') {
    return mod.getDeezerSongUrl(songId, options);
  }
  if (providerName === 'jiosaavn' && typeof mod.getJioSaavnSongUrl === 'function') {
    return mod.getJioSaavnSongUrl(songId, options);
  }
  if (providerName === 'radio' && typeof mod.getRadioStationUrl === 'function') {
    return mod.getRadioStationUrl(songId, options);
  }
  if (providerName === 'nct' && typeof mod.getNctSongUrl === 'function') {
    return mod.getNctSongUrl(songId, options);
  }
  if (typeof mod.getSongUrl === 'function') {
    return mod.getSongUrl(songId, options);
  }
  return null;
}

async function resolvePlayableFallback(song, options = {}) {
  if (!song || typeof song !== 'object') {
    return {
      url: '',
      vipOnly: false,
      reason: 'invalid_song',
      message: 'Thiếu thông tin bài hát để tìm nguồn phát thay thế.',
      matchedSong: null,
      fallbackProvider: '',
    };
  }

  const cleanTitle = cleanTrackTitleForLyrics(song.name || song.title || '');
  const cleanArtist = cleanArtistNameForLyrics(song.artist || song.artistName || '');
  const query = [cleanTitle, cleanArtist].filter(Boolean).join(' ').trim();
  if (!query) {
    return {
      url: '',
      vipOnly: false,
      reason: 'empty_query',
      message: 'Không đủ tên bài hát để tìm nguồn phát thay thế.',
      matchedSong: null,
      fallbackProvider: '',
    };
  }

  const order = Array.isArray(options.order) && options.order.length
    ? options.order.map((p) => String(p || '').toLowerCase())
    : DEFAULT_FALLBACK_ORDER;
  const excluded = options.includeSameProvider
    ? ''
    : String(options.excludeProvider || song.provider || song.source || '').toLowerCase();
  const minScore = Number.isFinite(Number(options.minScore)) ? Number(options.minScore) : 48;

  for (const providerName of order) {
    if (!providerName || (excluded && providerName === excluded)) continue;
    const mod = loadProviderModule(providerName, options.providers || options.deps);
    if (!mod) continue;

    let rawCandidates = [];
    try {
      rawCandidates = await searchProviderTracks(providerName, mod, query, 8);
    } catch (_) {
      continue;
    }

    const scored = rawCandidates
      .map((item) => normalizeTrack(item, providerName))
      .filter((item) => item && item.id)
      .map((item) => ({ track: item, score: scoreTrackMatch(song, item) }))
      .filter((entry) => entry.score >= minScore)
      .sort((a, b) => b.score - a.score);

    for (const candidate of scored.slice(0, 3)) {
      try {
        const urlPayload = await fetchProviderSongUrl(providerName, mod, candidate.track.id, options);
        if (urlPayload && urlPayload.url && !urlPayload.vipOnly) {
          return Object.assign({}, urlPayload, {
            matchedSong: candidate.track,
            fallbackProvider: providerName,
            matchScore: candidate.score,
          });
        }
      } catch (_) {
        // Try next candidate
      }
    }
  }

  return {
    url: '',
    vipOnly: false,
    reason: 'fallback_not_found',
    message: 'Không tìm thấy nguồn phát thay thế khả dụng.',
    matchedSong: null,
    fallbackProvider: '',
  };
}

function normalizeLyricResult(raw, defaultSource) {
  raw = raw && typeof raw === 'object' ? raw : {};
  const lrc = String(raw.lrc || raw.lyric || '').trim();
  const plainLyrics = String(raw.plainLyrics || raw.plain || '').trim();
  return {
    lrc,
    tlyric: String(raw.tlyric || ''),
    klyric: String(raw.klyric || ''),
    plainLyrics,
    synced: Boolean(lrc && raw.synced !== false),
    source: String(raw.source || defaultSource || ''),
  };
}

function lyricHasContent(res) {
  return Boolean(res && (res.lrc || res.plainLyrics));
}

async function fetchNctSearchLyric(song, nctMod) {
  if (!nctMod || typeof nctMod.searchNct !== 'function' || typeof nctMod.getNctLyric !== 'function') {
    return null;
  }
  const cleanTitle = cleanTrackTitleForLyrics(song.name || song.title || '');
  const cleanArtist = cleanArtistNameForLyrics(song.artist || song.artistName || '');
  const query = [cleanTitle, cleanArtist].filter(Boolean).join(' ').trim();
  if (!query) return null;

  try {
    const searchRes = await nctMod.searchNct(query, 5, 0);
    const list = (searchRes && Array.isArray(searchRes.songs) ? searchRes.songs : [])
      .map((item) => normalizeTrack(item, 'nct'))
      .filter(Boolean)
      .map((item) => ({ track: item, score: scoreTrackMatch(song, item) }))
      .filter((entry) => entry.score >= 45)
      .sort((a, b) => b.score - a.score);

    if (!list.length) return null;
    const lyricRes = await nctMod.getNctLyric(list[0].track.id);
    return normalizeLyricResult(lyricRes, 'nct');
  } catch (_) {
    return null;
  }
}

async function fetchFromLrclib(song, lrclibMod) {
  if (!lrclibMod || typeof lrclibMod.fetchLrclibLyrics !== 'function') return null;
  try {
    const res = await lrclibMod.fetchLrclibLyrics({
      name: song.name || song.title || '',
      artist: song.artist || song.artistName || '',
      album: typeof song.album === 'string' ? song.album : (song.album && song.album.name) || '',
      durationSec: extractDurationSec(song),
    });
    return normalizeLyricResult(res, 'lrclib');
  } catch (_) {
    return null;
  }
}

async function resolveUnifiedLyrics(song, options = {}) {
  const empty = { lrc: '', tlyric: '', klyric: '', plainLyrics: '', synced: false, source: '' };
  if (!song || typeof song !== 'object') return empty;

  const deps = options.providers || options.deps;
  const nctMod = loadProviderModule('nct', deps);
  const lrclibMod = loadProviderModule('lrclib', deps);
  const ytmusicMod = loadProviderModule('ytmusic', deps);
  const provider = String(song.provider || song.source || '').toLowerCase();
  const songId = String(song.id || song.providerSongId || '').trim();

  const plainCandidates = [];

  if (provider === 'nct') {
    if (nctMod && typeof nctMod.getNctLyric === 'function' && songId) {
      try {
        const nctRes = normalizeLyricResult(await nctMod.getNctLyric(songId), 'nct');
        if (nctRes.synced) return nctRes;
        if (lyricHasContent(nctRes)) plainCandidates.push(nctRes);
      } catch (_) {}
    }

    const lrcRes = await fetchFromLrclib(song, lrclibMod);
    if (lrcRes && lrcRes.synced) return lrcRes;
    if (lyricHasContent(lrcRes)) plainCandidates.push(lrcRes);
  } else if (provider === 'ytmusic') {
    const lrcRes = await fetchFromLrclib(song, lrclibMod);
    if (lrcRes && lrcRes.synced) return lrcRes;
    if (lyricHasContent(lrcRes)) plainCandidates.push(lrcRes);

    const nctRes = await fetchNctSearchLyric(song, nctMod);
    if (nctRes && nctRes.synced) return nctRes;
    if (lyricHasContent(nctRes)) plainCandidates.push(nctRes);

    if (ytmusicMod && typeof ytmusicMod.getYtMusicLyric === 'function' && songId) {
      try {
        const ytRes = normalizeLyricResult(await ytmusicMod.getYtMusicLyric(songId), 'ytmusic');
        if (ytRes.synced) return ytRes;
        if (lyricHasContent(ytRes)) plainCandidates.push(ytRes);
      } catch (_) {}
    }
  } else {
    const lrcRes = await fetchFromLrclib(song, lrclibMod);
    if (lrcRes && lrcRes.synced) return lrcRes;
    if (lyricHasContent(lrcRes)) plainCandidates.push(lrcRes);

    const nctRes = await fetchNctSearchLyric(song, nctMod);
    if (nctRes && nctRes.synced) return nctRes;
    if (lyricHasContent(nctRes)) plainCandidates.push(nctRes);
  }

  return plainCandidates[0] || empty;
}

function detectPlaylistProvider(rawUrl) {
  const input = String(rawUrl || '').trim();
  if (!input) return null;
  let parsed;
  try {
    parsed = new URL(input);
  } catch (_) {
    return null;
  }

  const host = parsed.hostname.toLowerCase();
  const pathname = parsed.pathname;

  if (/(?:^|\.)nhaccuatui\.com$/i.test(host) && /\/(?:playlist|album)\//i.test(pathname)) {
    return { provider: 'nct', url: input, parsed };
  }

  if (
    /(?:^|\.)(?:youtube\.com|music\.youtube\.com|youtu\.be)$/i.test(host) &&
    (parsed.searchParams.has('list') || /\/playlist(?:\/|$)/i.test(pathname))
  ) {
    const listId = parsed.searchParams.get('list') || pathname.split('/').filter(Boolean).pop() || '';
    return { provider: 'ytmusic', url: input, listId, parsed };
  }

  if (/(?:^|\.)(?:soundcloud\.com|on\.soundcloud\.com)$/i.test(host)) {
    return { provider: 'soundcloud', url: input, parsed };
  }

  if (/(?:^|\.)deezer\.com$/i.test(host)) {
    const plMatch = pathname.match(/\/playlist\/(\d+)/i);
    if (plMatch) {
      return { provider: 'deezer', url: input, listId: plMatch[1], parsed };
    }
  }

  if (/(?:^|\.)audius\.co$/i.test(host)) {
    const idMatch = pathname.match(/\/playlists\/([a-zA-Z0-9_-]+)/i);
    if (idMatch || /\/(?:playlist|album)\//i.test(pathname)) {
      return { provider: 'audius', url: input, listId: idMatch ? idMatch[1] : '', parsed };
    }
  }

  if (/(?:^|\.)(?:jiosaavn|saavn)\.com$/i.test(host) && /\/(?:featured|s\/playlist|playlist)\//i.test(pathname)) {
    return { provider: 'jiosaavn', url: input, parsed };
  }

  return null;
}

async function resolveAudiusPlaylistInput(mod, detected) {
  if (detected.listId && typeof mod.getAudiusPlaylist === 'function') {
    return mod.getAudiusPlaylist(detected.listId);
  }
  if (typeof mod.resolveAudiusPlaylist === 'function') {
    return mod.resolveAudiusPlaylist(detected.url);
  }
  const endpoints = [
    `https://api.audius.co/v1/resolve?url=${encodeURIComponent(detected.url)}&app_name=MineradioGlobal`,
    `https://discoveryprovider.audius.co/v1/resolve?url=${encodeURIComponent(detected.url)}&app_name=MineradioGlobal`,
  ];
  for (const endpoint of endpoints) {
    try {
      const resp = await fetch(endpoint, {
        headers: { 'User-Agent': 'Mineradio-Global/3.0.0', Accept: 'application/json' },
        signal: AbortSignal.timeout(9000),
      });
      if (!resp.ok) continue;
      const json = await resp.json();
      const raw = Array.isArray(json && json.data) ? json.data[0] : (json && json.data);
      const resolvedId = raw && String(raw.id || raw.playlist_id || '').trim();
      if (resolvedId && typeof mod.getAudiusPlaylist === 'function') {
        return mod.getAudiusPlaylist(resolvedId);
      }
      if (raw && Array.isArray(raw.tracks)) {
        return {
          playlist: {
            id: resolvedId,
            name: String(raw.playlist_name || raw.name || ''),
            cover: (raw.artwork && (raw.artwork['480x480'] || raw.artwork['150x150'])) || '',
            trackCount: Number(raw.track_count || raw.tracks.length),
            creator: String((raw.user && (raw.user.name || raw.user.handle)) || 'Audius'),
          },
          tracks: raw.tracks.map((t) => (typeof mod.mapAudiusTrack === 'function' ? mod.mapAudiusTrack(t) : t)).filter(Boolean),
        };
      }
    } catch (_) {}
  }
  if (typeof mod.getAudiusPlaylist === 'function') {
    const slug = (detected.parsed && detected.parsed.pathname ? detected.parsed.pathname : '')
      .split('/')
      .filter(Boolean)
      .pop() || '';
    if (slug) return mod.getAudiusPlaylist(slug);
  }
  throw new Error('Không thể phân giải playlist Audius từ liên kết này.');
}

async function resolveDeezerSongUrl(song, options = {}) {
  const target = song && typeof song === 'object' ? Object.assign({}, song) : {};
  const songId = String(target.id || target.providerSongId || '').trim();
  const deps = options.providers || options.deps;
  const deezerMod = loadProviderModule('deezer', deps);

  let deezerPayload = null;
  if (deezerMod && songId) {
    try {
      deezerPayload = await fetchProviderSongUrl('deezer', deezerMod, songId, options);
    } catch (_) {}
  }

  const enrichedTrack = Object.assign({}, (deezerPayload && deezerPayload.track) || {}, target, {
    provider: 'deezer',
    id: songId,
    name: target.name || target.title || (deezerPayload && deezerPayload.track && deezerPayload.track.name) || '',
    artist: target.artist || target.artistName || (deezerPayload && deezerPayload.track && deezerPayload.track.artist) || '',
    duration: Number(target.duration || target.dt || (deezerPayload && deezerPayload.track && deezerPayload.track.duration) || 0) || 0,
  });

  if (enrichedTrack.name) {
    const fallbackRes = await resolvePlayableFallback(enrichedTrack, Object.assign({}, options, {
      excludeProvider: 'deezer',
      order: Array.isArray(options.order) && options.order.length ? options.order : DEFAULT_FALLBACK_ORDER,
    }));
    if (fallbackRes && fallbackRes.url) {
      return Object.assign({}, fallbackRes, {
        provider: fallbackRes.fallbackProvider || fallbackRes.source || 'ytmusic',
        source: fallbackRes.source || fallbackRes.fallbackProvider || 'ytmusic',
        requestedProvider: 'deezer',
        id: songId,
        isPreview: false,
        playable: true,
        sourceMatch: true,
      });
    }
  }

  const previewUrl = String((deezerPayload && (deezerPayload.previewUrl || deezerPayload.url)) || target.previewUrl || '').trim();
  if (previewUrl) {
    return Object.assign({}, deezerPayload || {}, {
      id: songId,
      url: previewUrl,
      previewUrl,
      provider: 'deezer',
      source: 'deezer',
      requestedProvider: 'deezer',
      bitrate: Number((deezerPayload && deezerPayload.bitrate) || 128000),
      type: (deezerPayload && deezerPayload.type) || 'audio/mpeg',
      mimeType: (deezerPayload && deezerPayload.mimeType) || 'audio/mpeg',
      isPreview: true,
      playable: true,
      track: enrichedTrack,
    });
  }

  return {
    provider: 'deezer',
    source: 'deezer',
    id: songId,
    url: '',
    playable: false,
    isPreview: false,
    reason: 'deezer_unavailable',
    message: 'Không tìm thấy luồng phát Deezer khả dụng.',
  };
}

async function importPublicPlaylistUrl(rawUrl, deps = {}) {
  const detected = detectPlaylistProvider(rawUrl);
  if (!detected) {
    return {
      ok: false,
      provider: '',
      error: 'Liên kết không được hỗ trợ. Vui lòng nhập URL công khai từ YouTube/YT Music, SoundCloud, Audius, Deezer, JioSaavn hoặc NhacCuaTui.',
    };
  }

  const mod = loadProviderModule(detected.provider, deps);
  if (!mod) {
    return {
      ok: false,
      provider: detected.provider,
      error: `Nguồn phát ${detected.provider} hiện chưa khả dụng.`,
    };
  }

  try {
    let result = null;
    if (detected.provider === 'nct') {
      const fn = mod.getNctPlaylist || mod.getPlaylist;
      if (typeof fn !== 'function') throw new Error('Thiếu trình xử lý playlist NhacCuaTui.');
      result = await fn(detected.url);
    } else if (detected.provider === 'ytmusic') {
      const fn = mod.getYtMusicPlaylist || mod.getPlaylist;
      if (typeof fn !== 'function') throw new Error('Thiếu trình xử lý playlist YouTube Music.');
      result = await fn(detected.listId || detected.url);
    } else if (detected.provider === 'soundcloud') {
      const fn = mod.getSoundCloudPlaylist || mod.resolveSoundCloudUrl || mod.getPlaylist;
      if (typeof fn !== 'function') throw new Error('Thiếu trình xử lý playlist SoundCloud.');
      result = await fn(detected.url);
    } else if (detected.provider === 'deezer') {
      const fn = mod.getDeezerPlaylist || mod.getPlaylist;
      if (typeof fn !== 'function') throw new Error('Thiếu trình xử lý playlist Deezer.');
      result = await fn(detected.listId || detected.url);
    } else if (detected.provider === 'audius') {
      result = await resolveAudiusPlaylistInput(mod, detected);
    } else if (detected.provider === 'jiosaavn') {
      const fn = mod.getJioSaavnPlaylist || mod.getPlaylist;
      if (typeof fn !== 'function') throw new Error('Thiếu trình xử lý playlist JioSaavn.');
      result = await fn(detected.url);
    }

    const rawTracks = (result && (result.tracks || result.songs || result.items)) || [];
    const tracks = rawTracks.map((t) => normalizeTrack(t, detected.provider)).filter(Boolean);
    const rawPlaylist = (result && result.playlist) || {};
    const playlist = {
      id: String(rawPlaylist.id || detected.listId || ''),
      provider: detected.provider,
      name: String(rawPlaylist.name || rawPlaylist.title || ''),
      cover: String(rawPlaylist.cover || rawPlaylist.picUrl || ''),
      trackCount: Number(rawPlaylist.trackCount || tracks.length),
      creator: String(rawPlaylist.creator || rawPlaylist.author || ''),
    };

    return {
      ok: true,
      provider: detected.provider,
      playlist,
      tracks,
    };
  } catch (err) {
    return {
      ok: false,
      provider: detected.provider,
      error: err && err.message ? err.message : 'Không thể nhập playlist từ liên kết đã chọn.',
    };
  }
}

module.exports = {
  DEFAULT_FALLBACK_ORDER,
  UNWANTED_EDIT_KEYWORDS,
  loadProviderModule,
  searchProviderTracks,
  fetchProviderSongUrl,
  normalizeTrack,
  scoreTrackMatch,
  resolvePlayableFallback,
  resolveDeezerSongUrl,
  resolveUnifiedLyrics,
  importPublicPlaylistUrl,
  detectPlaylistProvider,
};
