'use strict';

const http = require('http');
const https = require('https');
const zlib = require('zlib');

const NCT_API_BASE = 'https://graph.nhaccuatui.com';
const NCT_HEADERS = {
  'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36',
  'Referer': 'https://www.nhaccuatui.com/',
  'Origin': 'https://www.nhaccuatui.com',
  'Content-Type': 'application/json',
};

const DEFAULT_NCT_LRC_KEY = 'Lyr1cjust4nct';
const REQUEST_TIMEOUT_MS = 12000;

function decodeBodyBuffer(buffer, contentEncoding) {
  const enc = String(contentEncoding || '').toLowerCase();
  if (enc.includes('gzip')) return zlib.gunzipSync(buffer).toString('utf8');
  if (enc.includes('deflate')) return zlib.inflateSync(buffer).toString('utf8');
  if (enc.includes('br') && typeof zlib.brotliDecompressSync === 'function') {
    return zlib.brotliDecompressSync(buffer).toString('utf8');
  }
  return buffer.toString('utf8');
}

function requestText(targetUrl, options = {}, redirectCount = 0) {
  return new Promise((resolve, reject) => {
    let parsed;
    try {
      parsed = new URL(targetUrl);
    } catch (err) {
      reject(new Error(`URL NhacCuaTui không hợp lệ: ${targetUrl}`));
      return;
    }
    const lib = parsed.protocol === 'http:' ? http : https;
    const method = String(options.method || 'GET').toUpperCase();
    const headers = Object.assign({}, options.headers || {});
    const body = options.body != null ? String(options.body) : null;
    if (body != null && headers['Content-Length'] == null && headers['content-length'] == null) {
      headers['Content-Length'] = Buffer.byteLength(body, 'utf8');
    }

    let settled = false;
    const finish = (err, res) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (err) reject(err);
      else resolve(res);
    };

    const req = lib.request(parsed, { method, headers }, (res) => {
      const status = Number(res.statusCode || 0);
      if (status >= 300 && status < 400 && res.headers && res.headers.location && redirectCount < 4) {
        res.resume();
        const nextUrl = new URL(res.headers.location, parsed).toString();
        requestText(nextUrl, { method: 'GET', headers: options.headers }, redirectCount + 1)
          .then((r) => finish(null, r))
          .catch((e) => finish(e));
        return;
      }

      const chunks = [];
      res.on('data', (chunk) => chunks.push(chunk));
      res.on('end', () => {
        try {
          const raw = Buffer.concat(chunks);
          const text = decodeBodyBuffer(raw, res.headers && res.headers['content-encoding']);
          if (status >= 400) {
            const err = new Error(`NCT HTTP ${status}`);
            err.statusCode = status;
            err.body = text;
            finish(err);
            return;
          }
          finish(null, { statusCode: status, headers: res.headers || {}, text });
        } catch (err) {
          finish(err);
        }
      });
    });

    const timer = setTimeout(() => {
      req.destroy(new Error(`NCT request timeout (${options.timeoutMs || REQUEST_TIMEOUT_MS}ms)`));
    }, Number(options.timeoutMs || REQUEST_TIMEOUT_MS));

    req.on('error', (err) => finish(err));
    if (body != null) req.write(body);
    req.end();
  });
}

async function requestJson(targetUrl, options = {}) {
  const headers = Object.assign({}, NCT_HEADERS, options.headers || {});
  const res = await requestText(targetUrl, Object.assign({}, options, { headers }));
  try {
    return JSON.parse(res.text);
  } catch (err) {
    throw new Error(`Phản hồi JSON từ NhacCuaTui không hợp lệ: ${err.message}`);
  }
}

function normalizeNctArtists(rawSong) {
  if (Array.isArray(rawSong && rawSong.artist) && rawSong.artist.length) {
    return rawSong.artist
      .map((a) => ({
        id: String((a && (a.key || a.id)) || ''),
        name: String((a && a.name) || '').trim(),
      }))
      .filter((a) => a.name);
  }
  const artistName = String((rawSong && rawSong.artistName) || '').trim();
  if (!artistName) return [];
  return artistName
    .split(/\s*,\s*/)
    .map((name) => ({ id: '', name: name.trim() }))
    .filter((a) => a.name);
}

function mapNctSong(s) {
  if (!s || typeof s !== 'object') return null;
  const key = String(s.key || s.id || '').trim();
  if (!key) return null;

  const artists = normalizeNctArtists(s);
  const artist = String(s.artistName || artists.map((a) => a.name).join(', ') || '').trim();
  const albumObj = s.album && !Array.isArray(s.album) && typeof s.album === 'object' ? s.album : null;
  const cover = String(s.image || s.imageShare || '').trim();
  const durationMs = Math.max(0, Math.round(Number(s.duration || 0) * 1000));
  const name = String(s.name || s.title || '').trim();

  return {
    id: key,
    provider: 'nct',
    source: 'nct',
    providerSongId: key,
    name,
    title: name,
    artist,
    artists,
    album: String((albumObj && albumObj.name) || ''),
    albumId: String((albumObj && (albumObj.key || albumObj.id)) || ''),
    cover,
    picUrl: cover,
    duration: durationMs,
    dt: durationMs,
    playable: true,
    url: `https://www.nhaccuatui.com/song/${key}`,
  };
}

function streamTypeRank(type) {
  const t = String(type || '').toLowerCase();
  if (t.includes('lossless') || t.includes('flac')) return 3;
  if (t.includes('320')) return 2;
  if (t.includes('128')) return 1;
  return 0;
}

function mapStreamQuality(type) {
  const t = String(type || '').toLowerCase();
  if (t.includes('lossless') || t.includes('flac')) return 'lossless';
  if (t.includes('320')) return 'exhigh';
  return 'standard';
}

function mapStreamBitrate(type) {
  const t = String(type || '').toLowerCase();
  if (t.includes('lossless') || t.includes('flac')) return 999000;
  if (t.includes('320')) return 320000;
  return 128000;
}

function mapStreamMimeType(type) {
  const t = String(type || '').toLowerCase();
  if (t.includes('lossless') || t.includes('flac')) return 'audio/flac';
  return 'audio/mpeg';
}

function cleanNctLrcText(rawText) {
  const normalized = String(rawText || '')
    .replace(/^\uFEFF/, '')
    .replace(/\r\n?/g, '\n');

  const lines = normalized.split('\n');
  const cleaned = [];
  for (const line of lines) {
    const trimmedRight = line.replace(/[ \t]+$/g, '');
    // NCT LRC files append empty `[mm:ss.xx]` end-marker lines after every lyric line.
    if (/^\s*(?:\[\d{1,3}:\d{2}(?:[.:]\d{1,3})?\])+\s*$/.test(trimmedRight)) {
      continue;
    }
    if (!trimmedRight && (!cleaned.length || cleaned[cleaned.length - 1] === '')) {
      continue;
    }
    cleaned.push(trimmedRight);
  }
  while (cleaned.length && cleaned[cleaned.length - 1] === '') {
    cleaned.pop();
  }
  return cleaned.join('\n');
}

function decryptNctLrcHex(hexText, key = DEFAULT_NCT_LRC_KEY) {
  if (typeof hexText !== 'string' || !hexText) return '';
  const trimmed = hexText.trim();
  if (!trimmed) return '';
  if (trimmed.startsWith('[')) return hexText;
  if (trimmed.length % 2 !== 0 || !/^[0-9a-fA-F]+$/.test(trimmed)) {
    return hexText;
  }

  const cipherBytes = Buffer.from(trimmed, 'hex');
  const keyBytes = Buffer.from(String(key || DEFAULT_NCT_LRC_KEY), 'utf8');
  if (!keyBytes.length) return hexText;

  const sBox = new Uint8Array(256);
  for (let i = 0; i < 256; i++) sBox[i] = i;

  let j = 0;
  for (let i = 0; i < 256; i++) {
    j = (j + sBox[i] + keyBytes[i % keyBytes.length]) & 0xff;
    const tmp = sBox[i];
    sBox[i] = sBox[j];
    sBox[j] = tmp;
  }

  const out = Buffer.allocUnsafe(cipherBytes.length);
  let i = 0;
  j = 0;
  for (let k = 0; k < cipherBytes.length; k++) {
    i = (i + 1) & 0xff;
    j = (j + sBox[i]) & 0xff;
    const tmp = sBox[i];
    sBox[i] = sBox[j];
    sBox[j] = tmp;
    const keystreamByte = sBox[(sBox[i] + sBox[j]) & 0xff];
    out[k] = cipherBytes[k] ^ keystreamByte;
  }

  return cleanNctLrcText(out.toString('utf8'));
}

async function searchNct(keyword, limit = 20, offset = 0) {
  const q = String(keyword || '').trim();
  if (!q) return { songs: [], total: 0, hasMore: false };

  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 20));
  const safeOffset = Math.max(0, Number(offset) || 0);
  const pageindex = Math.floor(safeOffset / safeLimit) + 1;
  const pagesize = safeLimit;

  const url = `${NCT_API_BASE}/api/v1/search/song?keyword=${encodeURIComponent(q)}&pageindex=${pageindex}&pagesize=${pagesize}&correct=false`;
  const json = await requestJson(url, { method: 'POST', body: '{}' });
  const rawSongs = (json && json.data && Array.isArray(json.data.songs)) ? json.data.songs : [];
  const songs = rawSongs.map(mapNctSong).filter(Boolean);
  const total = Number((json && json.total) != null ? json.total : songs.length);
  const hasMore = Boolean(
    json && typeof json.loadmore === 'boolean'
      ? json.loadmore && songs.length > 0
      : (songs.length >= safeLimit && safeOffset + songs.length < total)
  );

  return { songs, total, hasMore };
}

async function getNctSongUrl(songKey, options = {}) {
  const key = String(songKey || '').trim();
  if (!key) {
    return {
      url: '',
      vipOnly: false,
      reason: 'invalid_key',
      message: 'Thiếu mã bài hát NhacCuaTui.',
    };
  }

  const url = `${NCT_API_BASE}/api/v1/song/detail/${encodeURIComponent(key)}`;
  const json = await requestJson(url, { method: 'GET' });
  const data = (json && json.data && typeof json.data === 'object') ? json.data : {};
  const streamList = Array.isArray(data.streamURL) ? data.streamURL : [];
  const freeStreams = streamList.filter((item) => item && item.stream && !item.onlyVIP);

  if (!freeStreams.length) {
    return {
      url: '',
      vipOnly: true,
      reason: 'vip_required',
      message: 'Bài hát yêu cầu tài khoản VIP trên NhacCuaTui; hệ thống sẽ tự động chuyển nguồn phát khác.',
    };
  }

  const requestedQuality = String((options && options.quality) || '').toLowerCase();
  const sorted = freeStreams.slice().sort((a, b) => {
    const rankA = streamTypeRank(a.type);
    const rankB = streamTypeRank(b.type);
    if (requestedQuality === 'standard') {
      const stdRankA = rankA === 1 ? 10 : -rankA;
      const stdRankB = rankB === 1 ? 10 : -rankB;
      return stdRankB - stdRankA;
    }
    return rankB - rankA;
  });

  const best = sorted[0];
  return {
    url: best.stream,
    protocol: 'http',
    mimeType: mapStreamMimeType(best.type),
    quality: mapStreamQuality(best.type),
    bitrate: mapStreamBitrate(best.type),
    duration: Math.max(0, Math.round(Number(data.duration || 0) * 1000)),
    source: 'nct',
    vipOnly: false,
  };
}

async function getNctLyric(songKey) {
  const key = String(songKey || '').trim();
  if (!key) {
    return { lrc: '', tlyric: '', klyric: '', plainLyrics: '', synced: false, source: 'nct' };
  }

  const url = `${NCT_API_BASE}/api/v1/song/lyric/detail?songKey=${encodeURIComponent(key)}`;
  const json = await requestJson(url, { method: 'GET' });
  const data = (json && json.data && typeof json.data === 'object') ? json.data : {};

  let syncedLrc = '';
  if (data.timedLyric) {
    try {
      const lrcRes = await requestText(String(data.timedLyric), {
        method: 'GET',
        headers: {
          'User-Agent': NCT_HEADERS['User-Agent'],
          'Referer': NCT_HEADERS.Referer,
        },
      });
      syncedLrc = decryptNctLrcHex(lrcRes.text, data.keyDecryptLyric || DEFAULT_NCT_LRC_KEY);
    } catch (_) {
      syncedLrc = '';
    }
  }

  const plainLyrics = String(data.content || '')
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/\r\n?/g, '\n')
    .trim();

  return {
    lrc: syncedLrc,
    tlyric: '',
    klyric: '',
    plainLyrics,
    synced: Boolean(syncedLrc),
    source: 'nct',
  };
}

async function getNctCharts() {
  const url = `${NCT_API_BASE}/api/v1/playlist/charts`;
  const json = await requestJson(url, { method: 'GET' });
  const list = Array.isArray(json && json.data) ? json.data : [];
  return list.map((item) => ({
    id: String(item.key || item.id || ''),
    key: String(item.key || item.id || ''),
    title: String(item.titleDetail || item.title || item.name || ''),
    name: String(item.name || ''),
    tag: String(item.tag || ''),
    image: String(item.image || ''),
    cover: String(item.cover || item.image || ''),
    link: String(item.linkShare || ''),
  }));
}

async function getNctChartDetail(chartKey) {
  const key = String(chartKey || '').trim();
  if (!key) throw new Error('Thiếu mã bảng xếp hạng NhacCuaTui.');
  const url = `${NCT_API_BASE}/api/v1/playlist/charts/${encodeURIComponent(key)}`;
  const json = await requestJson(url, { method: 'GET' });
  const data = (json && json.data && typeof json.data === 'object') ? json.data : {};
  const rawItems = Array.isArray(data.items)
    ? data.items
    : (Array.isArray(data.songs) ? data.songs : []);
  const tracks = rawItems.map(mapNctSong).filter(Boolean);

  return {
    chart: {
      id: String(data.key || key),
      key: String(data.key || key),
      title: String(data.titleDetail || data.title || data.name || ''),
      name: String(data.name || ''),
      tag: String(data.tag || ''),
      image: String(data.image || ''),
      cover: String(data.cover || data.image || ''),
      pubDate: String(data.pubDate || ''),
    },
    tracks,
    songs: tracks,
  };
}

async function getNctTop100() {
  const url = `${NCT_API_BASE}/api/v1/app/playlist/top-100`;
  const json = await requestJson(url, { method: 'GET' });
  const groups = Array.isArray(json && json.data) ? json.data : [];
  return groups.map((group) => ({
    area: String((group && group.area) || ''),
    updateTime: String((group && group.updateTime) || ''),
    playlists: (Array.isArray(group && group.data) ? group.data : []).map((pl) => ({
      id: String(pl.key || ''),
      key: String(pl.key || ''),
      provider: 'nct',
      name: String(pl.name || ''),
      subName: String(pl.subName || ''),
      cover: String(pl.image || ''),
      image: String(pl.image || ''),
      type: String(pl.type || 'playlist'),
    })),
  }));
}

function extractNctPlaylistKey(keyOrUrl) {
  const raw = String(keyOrUrl || '').trim();
  if (!raw) return '';
  if (!/^https?:\/\//i.test(raw) && !raw.includes('/')) {
    return raw;
  }
  try {
    const parsed = new URL(raw.startsWith('http') ? raw : `https://www.nhaccuatui.com/${raw.replace(/^\/+/, '')}`);
    const pathname = parsed.pathname.replace(/\/+$/, '');
    // Formats:
    // /playlist/slug-name.<key>.html
    // /album/slug-name.<key>.html
    // /playlist/<key>
    // /album/<key>
    const htmlMatch = pathname.match(/\/(?:playlist|album)\/[^/]*\.([A-Za-z0-9]+)\.html$/i);
    if (htmlMatch) return htmlMatch[1];
    const directMatch = pathname.match(/\/(?:playlist|album)\/([A-Za-z0-9]+)(?:\.html)?$/i);
    if (directMatch) return directMatch[1];
    const lastSeg = pathname.split('/').filter(Boolean).pop() || '';
    const dotSeg = lastSeg.match(/\.([A-Za-z0-9]+)\.html$/i);
    if (dotSeg) return dotSeg[1];
    return lastSeg.replace(/\.html$/i, '');
  } catch (_) {
    const dotFallback = raw.match(/\.([A-Za-z0-9]+)\.html/i);
    if (dotFallback) return dotFallback[1];
    return raw;
  }
}

async function getNctPlaylist(keyOrUrl) {
  const key = extractNctPlaylistKey(keyOrUrl);
  if (!key) throw new Error('Liên kết hoặc mã playlist NhacCuaTui không hợp lệ.');

  const url = `${NCT_API_BASE}/api/v1/playlist/detail/${encodeURIComponent(key)}`;
  const json = await requestJson(url, { method: 'GET' });
  const data = (json && json.data && typeof json.data === 'object') ? json.data : {};
  const rawSongs = Array.isArray(data.listSong)
    ? data.listSong
    : (Array.isArray(data.songs) ? data.songs : []);
  const tracks = rawSongs.map(mapNctSong).filter(Boolean);

  return {
    playlist: {
      id: String(data.key || key),
      provider: 'nct',
      name: String(data.name || ''),
      cover: String(data.image || ''),
      trackCount: Number(data.totalSongs || tracks.length),
      creator: String(data.userCreated || data.artistName || ''),
    },
    tracks,
  };
}

module.exports = {
  NCT_API_BASE,
  NCT_HEADERS,
  DEFAULT_NCT_LRC_KEY,
  searchNct,
  getNctSongUrl,
  decryptNctLrcHex,
  cleanNctLrcText,
  getNctLyric,
  getNctCharts,
  getNctChartDetail,
  getNctTop100,
  getNctPlaylist,
  extractNctPlaylistKey,
  mapNctSong,
};
