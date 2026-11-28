'use strict';

const https = require('https');

const LRCLIB_BASE = 'https://lrclib.net';
const LRCLIB_USER_AGENT = 'Mineradio/2.3.0 (https://github.com/mineradio-vn)';
const LRCLIB_CACHE_MAX = 500;
const LRCLIB_CACHE_TTL_MS = 6 * 60 * 60 * 1000;
const REQUEST_TIMEOUT_MS = 10000;

const lrcLruCache = new Map();

function normalizeForCompare(str) {
  return String(str || '')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[\u0111\u0110]/g, 'd')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s]/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function cleanTrackTitleForLyrics(title) {
  let text = String(title || '').trim();
  if (!text) return '';

  // Drop trailing pipe sections such as "Song Title | Official MV"
  text = text.replace(/\s*\|\s*.*$/g, '');
  // Drop YouTube auto-generated "- Topic" suffix
  text = text.replace(/\s*[-–—]\s*Topic$/i, '');
  // Drop trailing "- Official MV / Official Video / Official Audio / Lyrics"
  text = text.replace(
    /\s*[-–—]\s*(?:official(?:\s+(?:music\s+)?(?:video|mv|audio|lyric(?:\s+video)?|visualizer))?|music\s+video|mv|audio|lyrics?|lyric\s+video|visualizer|live(?:\s+performance)?)\s*$/i,
    ''
  );

  // Strip parenthesized or bracketed upload/video/feature noise
  const bracketNoisePattern =
    /\s*[\(\[]\s*(?:official(?:\s+(?:music\s+)?(?:video|mv|audio|lyric(?:\s+video)?|visualizer))?|music\s+video|mv|audio|lyrics?|lyric\s+video|visualizer|live(?:\s+(?:at\s+[^\)\]]+|version|session|performance))?|hd|4k|hq|vietsub(?:\s*\+\s*kara(?:oke)?)?|karaoke|full\s*(?:mv|audio|hd)|remaster(?:ed)?(?:\s+\d{4})?|(?:feat|ft|featuring|prod)\.?\s+[^\)\]]+)\s*[\)\]]/gi;

  let prev;
  do {
    prev = text;
    text = text.replace(bracketNoisePattern, '');
  } while (text !== prev);

  // Strip trailing inline "feat. ..." / "ft. ..."
  text = text.replace(/\s+(?:feat|ft|featuring)\.?\s+[^()\[\]]+$/i, '');

  return text.replace(/[\s\-–—]+$/g, '').replace(/\s+/g, ' ').trim();
}

function cleanArtistNameForLyrics(artist) {
  let text = String(artist || '').trim();
  if (!text) return '';

  text = text
    .replace(/\s*[-–—]\s*Topic$/i, '')
    .replace(/\s*[\(\[]\s*(?:official|topic|artist)\s*[\)\]]/gi, '')
    .replace(/\s+/g, ' ')
    .trim();

  // Extract primary artist when multiple artists are separated by delimiters
  const parts = text.split(/\s*(?:,|\/|&|;|\s+\b(?:feat|ft|featuring|with|vs|x)\b\.?\s+|×)\s*/i);
  const primary = (parts[0] || '').trim();
  return primary || text;
}

function requestLrclibJson(endpointPath) {
  return new Promise((resolve, reject) => {
    const url = new URL(endpointPath, LRCLIB_BASE);
    let settled = false;
    const finish = (err, value) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (err) reject(err);
      else resolve(value);
    };

    const req = https.request(
      url,
      {
        method: 'GET',
        headers: {
          'User-Agent': LRCLIB_USER_AGENT,
          'Accept': 'application/json',
        },
      },
      (res) => {
        const status = Number(res.statusCode || 0);
        const chunks = [];
        res.on('data', (chunk) => chunks.push(chunk));
        res.on('end', () => {
          const text = Buffer.concat(chunks).toString('utf8');
          if (status === 404) {
            finish(null, { statusCode: 404, data: null });
            return;
          }
          if (status >= 400) {
            const err = new Error(`LRCLIB HTTP ${status}`);
            err.statusCode = status;
            err.body = text;
            finish(err);
            return;
          }
          try {
            finish(null, { statusCode: status, data: JSON.parse(text) });
          } catch (err) {
            finish(new Error(`Phản hồi JSON từ LRCLIB không hợp lệ: ${err.message}`));
          }
        });
      }
    );

    const timer = setTimeout(() => {
      req.destroy(new Error(`LRCLIB request timeout (${REQUEST_TIMEOUT_MS}ms)`));
    }, REQUEST_TIMEOUT_MS);

    req.on('error', (err) => finish(err));
    req.end();
  });
}

function getCachedLrc(key) {
  const entry = lrcLruCache.get(key);
  if (!entry) return null;
  if (Date.now() - entry.at > LRCLIB_CACHE_TTL_MS) {
    lrcLruCache.delete(key);
    return null;
  }
  // Refresh LRU recency
  lrcLruCache.delete(key);
  lrcLruCache.set(key, entry);
  return entry.value;
}

function setCachedLrc(key, value) {
  if (lrcLruCache.has(key)) {
    lrcLruCache.delete(key);
  } else if (lrcLruCache.size >= LRCLIB_CACHE_MAX) {
    const oldestKey = lrcLruCache.keys().next().value;
    if (oldestKey !== undefined) lrcLruCache.delete(oldestKey);
  }
  lrcLruCache.set(key, { at: Date.now(), value });
}

function clearLrclibCache() {
  lrcLruCache.clear();
}

function tokenOverlapRatio(aNorm, bNorm) {
  if (!aNorm || !bNorm) return 0;
  const aTokens = new Set(aNorm.split(' ').filter(Boolean));
  const bTokens = new Set(bNorm.split(' ').filter(Boolean));
  if (!aTokens.size || !bTokens.size) return 0;
  let shared = 0;
  for (const t of aTokens) {
    if (bTokens.has(t)) shared += 1;
  }
  return shared / Math.max(aTokens.size, bTokens.size);
}

function scoreLrclibCandidate(item, target) {
  if (!item || typeof item !== 'object') return -Infinity;
  const candTitle = normalizeForCompare(cleanTrackTitleForLyrics(item.trackName || item.name || ''));
  const candArtist = normalizeForCompare(cleanArtistNameForLyrics(item.artistName || ''));
  const targetTitle = normalizeForCompare(target.cleanTitle);
  const targetArtist = normalizeForCompare(target.cleanArtist);

  if (!candTitle || !targetTitle) return -Infinity;

  let score = 0;
  if (candTitle === targetTitle) {
    score += 50;
  } else if (candTitle.includes(targetTitle) || targetTitle.includes(candTitle)) {
    score += 30;
  } else {
    const ratio = tokenOverlapRatio(candTitle, targetTitle);
    if (ratio === 0) return -100;
    score += Math.round(ratio * 28);
  }

  if (targetArtist) {
    if (candArtist === targetArtist) {
      score += 35;
    } else if (candArtist && (candArtist.includes(targetArtist) || targetArtist.includes(candArtist))) {
      score += 22;
    } else {
      const aRatio = tokenOverlapRatio(candArtist, targetArtist);
      score += aRatio > 0 ? Math.round(aRatio * 18) : -15;
    }
  }

  const targetDur = Number(target.durationSec || 0);
  const candDur = Number(item.duration || 0);
  if (targetDur > 0 && candDur > 0) {
    const diff = Math.abs(candDur - targetDur);
    if (diff <= 3) score += 25;
    else if (diff <= 8) score += 15;
    else if (diff <= 15) score += 5;
    else if (diff > 30) score -= 25;
  }

  if (item.syncedLyrics) score += 30;
  else if (item.plainLyrics) score += 5;

  return score;
}

function formatLrclibResponse(best) {
  const syncedLyrics = best && best.syncedLyrics ? String(best.syncedLyrics).trim() : '';
  const plainLyrics = best && best.plainLyrics ? String(best.plainLyrics).trim() : '';
  return {
    lrc: syncedLyrics,
    tlyric: '',
    klyric: '',
    plainLyrics,
    synced: Boolean(syncedLyrics),
    instrumental: Boolean(best && best.instrumental),
    source: 'lrclib',
  };
}

async function fetchLrclibLyrics({ name, title, artist = '', album = '', durationSec = 0, duration = 0 } = {}) {
  const cleanTitle = cleanTrackTitleForLyrics(name || title || '');
  const cleanArtist = cleanArtistNameForLyrics(artist);
  const cleanAlbum = String(album || '').trim();
  const resolvedDurationSec = Number(durationSec) > 0
    ? Math.round(Number(durationSec))
    : (Number(duration) > 1000 ? Math.round(Number(duration) / 1000) : Math.round(Number(duration) || 0));

  if (!cleanTitle) {
    return formatLrclibResponse(null);
  }

  const cacheKey = `${cleanTitle.toLowerCase()}|${cleanArtist.toLowerCase()}|${cleanAlbum.toLowerCase()}|${resolvedDurationSec}`;
  const cached = getCachedLrc(cacheKey);
  if (cached) return cached;

  let getCandidate = null;

  // Step 1: Direct /api/get lookup when both track_name and artist_name are available
  if (cleanArtist) {
    const params = new URLSearchParams({
      track_name: cleanTitle,
      artist_name: cleanArtist,
    });
    if (cleanAlbum) params.set('album_name', cleanAlbum);
    if (resolvedDurationSec > 0) params.set('duration', String(resolvedDurationSec));

    try {
      const res = await requestLrclibJson(`/api/get?${params.toString()}`);
      if (res.statusCode === 200 && res.data) {
        if (res.data.syncedLyrics) {
          const payload = formatLrclibResponse(res.data);
          setCachedLrc(cacheKey, payload);
          return payload;
        }
        getCandidate = res.data;
      }
    } catch (_) {
      // Fall through to /api/search
    }
  }

  // Step 2: /api/search with title + artist, then title-only fallback if needed
  const candidates = [];
  const primaryQuery = cleanArtist ? `${cleanTitle} ${cleanArtist}` : cleanTitle;
  try {
    const res = await requestLrclibJson(`/api/search?q=${encodeURIComponent(primaryQuery)}`);
    if (Array.isArray(res.data)) candidates.push(...res.data);
  } catch (_) {}

  const hasSyncedInPrimary = candidates.some((item) => item && item.syncedLyrics);
  if ((!candidates.length || !hasSyncedInPrimary) && cleanArtist) {
    try {
      const res2 = await requestLrclibJson(`/api/search?q=${encodeURIComponent(cleanTitle)}`);
      if (Array.isArray(res2.data)) candidates.push(...res2.data);
    } catch (_) {}
  }

  if (getCandidate) candidates.push(getCandidate);

  let best = null;
  let bestScore = 25;
  const target = { cleanTitle, cleanArtist, durationSec: resolvedDurationSec };
  for (const item of candidates) {
    const score = scoreLrclibCandidate(item, target);
    if (score > bestScore) {
      bestScore = score;
      best = item;
    }
  }

  const payload = formatLrclibResponse(best);
  setCachedLrc(cacheKey, payload);
  return payload;
}

module.exports = {
  LRCLIB_BASE,
  LRCLIB_USER_AGENT,
  cleanTrackTitleForLyrics,
  cleanArtistNameForLyrics,
  fetchLrclibLyrics,
  scoreLrclibCandidate,
  clearLrclibCache,
};
