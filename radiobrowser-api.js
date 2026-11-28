'use strict';

const RADIOBROWSER_MIRRORS = [
  'https://de1.api.radio-browser.info',
  'https://de2.api.radio-browser.info',
  'https://nl1.api.radio-browser.info',
  'https://fi1.api.radio-browser.info',
];
const USER_AGENT = 'Mineradio-Global/3.0.0';
const FALLBACK_RADIO_COVER = 'https://www.radio-browser.info/favicon.ico';
const REQUEST_TIMEOUT_MS = 10000;

function createRadioError(code, message, extra = {}) {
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
    throw createRadioError('RADIO_INVALID_URL', `Invalid or unsafe ${label}.`);
  }
  return safe;
}

function isValidStationUuid(value) {
  return /^[a-f0-9-]{8,64}$/i.test(normalizeText(value));
}

async function fetchRadioMirrorJson(path, params = {}) {
  const cleanPath = String(path || '').startsWith('/') ? path : `/${path}`;
  let lastErr = null;

  for (const mirror of RADIOBROWSER_MIRRORS) {
    const url = new URL(`${mirror}${cleanPath}`);
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== null && v !== '') {
        url.searchParams.set(k, String(v));
      }
    }
    const safeUrl = assertValidHttpUrl(url.toString(), 'Radio Browser API URL');

    try {
      const res = await fetch(safeUrl, {
        method: 'GET',
        headers: {
          'User-Agent': USER_AGENT,
          Accept: 'application/json',
        },
        signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
      });
      if (!res.ok) {
        const err = createRadioError(
          res.status === 404 ? 'RADIO_NOT_FOUND' : 'RADIO_API_ERROR',
          `Radio Browser returned HTTP ${res.status}.`,
          { status: res.status, mirror }
        );
        if (res.status >= 500) {
          lastErr = err;
          continue;
        }
        throw err;
      }
      return await res.json();
    } catch (err) {
      if (err && (err.name === 'TimeoutError' || err.name === 'AbortError' || err.code === 'ABORT_ERR')) {
        lastErr = createRadioError('RADIO_TIMEOUT', `Radio Browser request timed out (${REQUEST_TIMEOUT_MS}ms).`, {
          cause: err,
          mirror,
        });
        continue;
      }
      lastErr = err;
      if (err && err.status && err.status < 500) {
        throw err;
      }
    }
  }

  throw lastErr || createRadioError('RADIO_API_ERROR', 'All Radio Browser mirrors failed.');
}

function parseRadioTags(rawTags) {
  if (Array.isArray(rawTags)) {
    return rawTags.map((t) => normalizeText(t)).filter(Boolean);
  }
  const str = normalizeText(rawTags);
  if (!str) return [];
  return str
    .split(',')
    .map((t) => normalizeText(t))
    .filter(Boolean);
}

function formatCountryLabel(country, countryCode) {
  const raw = normalizeText(country);
  if (!raw) return countryCode || 'Global Radio';
  const map = {
    'the united kingdom of great britain and northern ireland': 'United Kingdom',
    'united kingdom of great britain and northern ireland': 'United Kingdom',
    'the united states of america': 'United States',
    'united states of america': 'United States',
    'the russian federation': 'Russia',
    'russian federation': 'Russia',
    'the netherlands': 'Netherlands',
    'the united arab emirates': 'UAE',
    'united arab emirates': 'UAE',
    'republic of korea': 'South Korea',
    'korea, republic of': 'South Korea',
    'viet nam': 'Vietnam',
    'islamic republic of iran': 'Iran',
    'bolivarian republic of venezuela': 'Venezuela',
  };
  return map[raw.toLowerCase()] || raw;
}

function mapRadioStation(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const id = normalizeText(raw.stationuuid || raw.id);
  if (!id) return null;

  const name = normalizeText(raw.name) || 'Live Radio';
  const streamUrl = sanitizeHttpUrl(raw.url_resolved, '') || sanitizeHttpUrl(raw.url, '');
  const rawCountry = normalizeText(raw.country);
  const countryCode = normalizeText(raw.countrycode).toUpperCase();
  const country = formatCountryLabel(rawCountry, countryCode);
  const bitrate = Number(raw.bitrate || 0) || 0;
  const cover = sanitizeHttpUrl(raw.favicon, '') || FALLBACK_RADIO_COVER;
  const artistLabel = [country || countryCode || 'Global Radio', bitrate ? `${bitrate} kbps` : '']
    .filter(Boolean)
    .join(' - ');
  const tags = parseRadioTags(raw.tags);
  const state = normalizeText(raw.state);
  const codec = normalizeText(raw.codec);
  const metaFallback = tags.length
    ? tags.slice(0, 2).join(', ')
    : (codec ? `${codec.toUpperCase()} Live` : 'Live FM Radio');
  const cleanAlbum = (state && state.toLowerCase() !== country.toLowerCase() && state.toLowerCase() !== rawCountry.toLowerCase())
    ? state
    : metaFallback;

  const track = {
    id,
    provider: 'radio',
    source: 'radio',
    providerSongId: id,
    name,
    title: name,
    artist: artistLabel,
    artists: [{ id: countryCode, name: country || 'Global Radio' }],
    album: cleanAlbum,
    albumId: countryCode,
    cover,
    picUrl: cover,
    duration: 0,
    dt: 0,
    playable: Boolean(streamUrl),
    url: streamUrl,
    isLiveStream: true,
    country,
    countryCode,
    codec,
    bitrate,
    votes: Number(raw.votes || 0) || 0,
  };
  if (tags.length > 0) {
    track.tags = tags;
  }
  return track;
}

async function searchRadioStations(keywords, opts = {}) {
  const options = opts && typeof opts === 'object' ? opts : {};
  const limit = Math.max(1, Math.min(100, Number(options.limit) || 20));
  const query = normalizeText(keywords);
  const countryCode = normalizeText(options.countryCode).toUpperCase();
  const tag = normalizeText(options.tag);

  const params = {
    limit,
    hidebroken: 'true',
    order: 'clickcount',
    reverse: 'true',
  };
  if (query) params.name = query;
  if (countryCode) params.countrycode = countryCode;
  if (tag) params.tag = tag;

  const data = await fetchRadioMirrorJson('/json/stations/search', params);
  const list = Array.isArray(data) ? data : [];
  const songs = list.map(mapRadioStation).filter((s) => s && s.playable).slice(0, limit);

  return {
    songs,
    tracks: songs,
    stations: songs,
    total: songs.length,
    hasMore: false,
  };
}

async function getTopRadioStations(opts = {}) {
  const options = opts && typeof opts === 'object' ? opts : {};
  const limit = Math.max(1, Math.min(100, Number(options.limit) || 20));
  const countryCode = normalizeText(options.countryCode).toUpperCase();
  const tag = normalizeText(options.tag);

  let data;
  if (countryCode || tag) {
    const params = {
      limit,
      hidebroken: 'true',
      order: 'votes',
      reverse: 'true',
    };
    if (countryCode) params.countrycode = countryCode;
    if (tag) params.tag = tag;
    data = await fetchRadioMirrorJson('/json/stations/search', params);
  } else {
    data = await fetchRadioMirrorJson(`/json/stations/topvote/${limit}`, {
      hidebroken: 'true',
    });
  }

  const list = Array.isArray(data) ? data : [];
  const songs = list.map(mapRadioStation).filter((s) => s && s.playable).slice(0, limit);

  return {
    songs,
    tracks: songs,
    stations: songs,
    total: songs.length,
    hasMore: false,
  };
}

async function getRadioCountries(limit = 30) {
  const safeLimit = Math.max(1, Math.min(250, Number(limit) || 30));
  const data = await fetchRadioMirrorJson('/json/countries', {
    order: 'stationcount',
    reverse: 'true',
    hidebroken: 'true',
  });
  const list = Array.isArray(data) ? data : [];
  return list
    .filter((c) => c && normalizeText(c.name))
    .slice(0, safeLimit)
    .map((c) => ({
      name: normalizeText(c.name),
      code: normalizeText(c.iso_3166_1).toUpperCase(),
      countryCode: normalizeText(c.iso_3166_1).toUpperCase(),
      stationCount: Number(c.stationcount || 0) || 0,
    }));
}

function guessRadioMimeType(codec, url) {
  const c = normalizeText(codec).toLowerCase();
  const u = normalizeText(url).toLowerCase();
  if (c.includes('aac') || u.includes('.aac')) return 'audio/aac';
  if (c.includes('ogg') || u.includes('.ogg')) return 'audio/ogg';
  if (c.includes('flac') || u.includes('.flac')) return 'audio/flac';
  if (u.includes('.m3u8')) return 'application/vnd.apple.mpegurl';
  return 'audio/mpeg';
}

async function getRadioStationUrl(stationuuid) {
  const uuid = normalizeText(stationuuid);
  if (!isValidStationUuid(uuid)) {
    throw createRadioError('RADIO_INVALID_UUID', 'Invalid Radio Browser station UUID.');
  }

  const [clickRes, metaList] = await Promise.all([
    fetchRadioMirrorJson(`/json/url/${encodeURIComponent(uuid)}`),
    fetchRadioMirrorJson('/json/stations/byuuid', { uuids: uuid }).catch(() => []),
  ]);

  const rawStation = Array.isArray(metaList) && metaList[0] ? metaList[0] : null;
  const track = rawStation ? mapRadioStation(rawStation) : null;
  const resolvedUrl =
    sanitizeHttpUrl(clickRes && clickRes.url, '') ||
    (track && sanitizeHttpUrl(track.url, '')) ||
    '';

  if (!resolvedUrl) {
    throw createRadioError('RADIO_STREAM_UNAVAILABLE', 'Radio station stream URL is missing or unsafe.');
  }

  const codec = (track && track.codec) || '';
  const bitrate = (track && track.bitrate ? track.bitrate * 1000 : 128000);
  const type = guessRadioMimeType(codec, resolvedUrl);

  return {
    url: resolvedUrl,
    bitrate,
    type,
    mimeType: type,
    codec,
    isLiveStream: true,
    clickOk: Boolean(clickRes && clickRes.ok !== false),
    source: 'radio',
    track: track || {
      id: uuid,
      provider: 'radio',
      source: 'radio',
      providerSongId: uuid,
      name: normalizeText(clickRes && clickRes.name) || 'Live Radio',
      title: normalizeText(clickRes && clickRes.name) || 'Live Radio',
      artist: 'Global Radio',
      artists: [{ id: '', name: 'Global Radio' }],
      album: 'Live FM / Internet Radio',
      albumId: '',
      cover: FALLBACK_RADIO_COVER,
      picUrl: FALLBACK_RADIO_COVER,
      duration: 0,
      dt: 0,
      playable: true,
      url: resolvedUrl,
      isLiveStream: true,
    },
  };
}

module.exports = {
  searchRadioStations,
  getTopRadioStations,
  getRadioCountries,
  getRadioStationUrl,
  mapRadioStation,
  _test: {
    sanitizeHttpUrl,
    assertValidHttpUrl,
    RADIOBROWSER_MIRRORS,
    FALLBACK_RADIO_COVER,
    USER_AGENT,
    REQUEST_TIMEOUT_MS,
  },
};
