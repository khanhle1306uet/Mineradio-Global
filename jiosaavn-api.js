'use strict';

const crypto = require('node:crypto');
const dns = require('node:dns');
const https = require('node:https');

const JIOSAAVN_API_BASE = 'https://www.jiosaavn.com/api.php';
const JIOSAAVN_DES_KEY = '38346591';
const USER_AGENT =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';
const REQUEST_TIMEOUT_MS = 10000;
const TRANSIENT_RETRY_COUNT = 2;

// Standard FIPS 46-3 DES tables for pure-JS fallback when OpenSSL 3 disables des-ecb
const DES_IP = [
  58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4,
  62, 54, 46, 38, 30, 22, 14, 6, 64, 56, 48, 40, 32, 24, 16, 8,
  57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3,
  61, 53, 45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
];
const DES_FP = [
  40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31,
  38, 6, 46, 14, 54, 22, 62, 30, 37, 5, 45, 13, 53, 21, 61, 29,
  36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27,
  34, 2, 42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
];
const DES_E = [
  32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11,
  12, 13, 12, 13, 14, 15, 16, 17, 16, 17, 18, 19, 20, 21, 20, 21,
  22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
];
const DES_P = [
  16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10,
  2, 8, 24, 14, 32, 27, 3, 9, 19, 13, 30, 6, 22, 11, 4, 25,
];
const DES_PC1 = [
  57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2,
  59, 51, 43, 35, 27, 19, 11, 3, 60, 52, 44, 36, 63, 55, 47, 39,
  31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37,
  29, 21, 13, 5, 28, 20, 12, 4,
];
const DES_PC2 = [
  14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4,
  26, 8, 16, 7, 27, 20, 13, 2, 41, 52, 31, 37, 47, 55, 30, 40,
  51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
];
const DES_SHIFTS = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const DES_SBOX = [
  [14,4,13,1,2,15,11,8,3,10,6,12,5,9,0,7,0,15,7,4,14,2,13,1,10,6,12,11,9,5,3,8,4,1,14,8,13,6,2,11,15,12,9,7,3,10,5,0,15,12,8,2,4,9,1,7,5,11,3,14,10,0,6,13],
  [15,1,8,14,6,11,3,4,9,7,2,13,12,0,5,10,3,13,4,7,15,2,8,14,12,0,1,10,6,9,11,5,0,14,7,11,10,4,13,1,5,8,12,6,9,3,2,15,13,8,10,1,3,15,4,2,11,6,7,12,0,5,14,9],
  [10,0,9,14,6,3,15,5,1,13,12,7,11,4,2,8,13,7,0,9,3,4,6,10,2,8,5,14,12,11,15,1,13,6,4,9,8,15,3,0,11,1,2,12,5,10,14,7,1,10,13,0,6,9,8,7,4,15,14,3,11,5,2,12],
  [7,13,14,3,0,6,9,10,1,2,8,5,11,12,4,15,13,8,11,5,6,15,0,3,4,7,2,12,1,10,14,9,10,6,9,0,12,11,7,13,15,1,3,14,5,2,8,4,3,15,0,6,10,1,13,8,9,4,5,11,12,7,2,14],
  [2,12,4,1,7,10,11,6,8,5,3,15,13,0,14,9,14,11,2,12,4,7,13,1,5,0,15,10,3,9,8,6,4,2,1,11,10,13,7,8,15,9,12,5,6,3,0,14,11,8,12,7,1,14,2,13,6,15,0,9,10,4,5,3],
  [12,1,10,15,9,2,6,8,0,13,3,4,14,7,5,11,10,15,4,2,7,12,9,5,6,1,13,14,0,11,3,8,9,14,15,5,2,8,12,3,7,0,4,10,1,13,11,6,4,3,2,12,9,5,15,10,11,14,1,7,6,0,8,13],
  [4,11,2,14,15,0,8,13,3,12,9,7,5,10,6,1,13,0,11,7,4,9,1,10,14,3,5,12,2,15,8,6,1,4,11,13,12,3,7,14,10,15,6,8,0,5,9,2,6,11,13,8,1,4,10,7,9,5,0,15,14,2,3,12],
  [13,2,8,4,6,15,11,1,10,9,3,14,5,0,12,7,1,15,13,8,10,3,7,4,12,5,6,11,0,14,9,2,7,11,4,1,9,12,14,2,0,6,10,13,15,3,5,8,2,1,14,7,4,10,8,13,15,12,9,0,3,5,6,11],
];

function createJioSaavnError(code, message, extra = {}) {
  const err = new Error(message);
  err.code = code;
  Object.assign(err, extra);
  return err;
}

function normalizeText(value) {
  return String(value == null ? '' : value).replace(/\s+/g, ' ').trim();
}

function decodeHtmlEntities(value) {
  const raw = String(value == null ? '' : value);
  if (!raw || !raw.includes('&')) return normalizeText(raw);
  const named = {
    amp: '&',
    quot: '"',
    apos: "'",
    lt: '<',
    gt: '>',
    nbsp: ' ',
  };
  const decoded = raw.replace(/&(#x[0-9a-fA-F]+|#\d+|[a-zA-Z]+);/g, (full, entity) => {
    if (entity.startsWith('#x') || entity.startsWith('#X')) {
      const cp = parseInt(entity.slice(2), 16);
      return Number.isFinite(cp) && cp > 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : full;
    }
    if (entity.startsWith('#')) {
      const cp = parseInt(entity.slice(1), 10);
      return Number.isFinite(cp) && cp > 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : full;
    }
    const lower = entity.toLowerCase();
    return Object.prototype.hasOwnProperty.call(named, lower) ? named[lower] : full;
  });
  return normalizeText(decoded);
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
    throw createJioSaavnError('JIOSAAVN_INVALID_URL', `Invalid or unsafe ${label}.`);
  }
  return safe;
}

function getBit(buf, pos) {
  const p = pos - 1;
  return (buf[p >> 3] >> (7 - (p & 7))) & 1;
}

function setBit(buf, pos, val) {
  if (!val) return;
  const p = pos - 1;
  buf[p >> 3] |= 1 << (7 - (p & 7));
}

function permuteBits(input, table, outBytes) {
  const out = Buffer.alloc(outBytes);
  for (let i = 0; i < table.length; i += 1) {
    setBit(out, i + 1, getBit(input, table[i]));
  }
  return out;
}

function buildDesSubkeys(keyBuf) {
  const pc1 = permuteBits(keyBuf, DES_PC1, 7);
  let c = 0;
  let d = 0;
  for (let i = 0; i < 28; i += 1) c = (c << 1) | getBit(pc1, i + 1);
  for (let i = 0; i < 28; i += 1) d = (d << 1) | getBit(pc1, i + 29);

  const subkeys = [];
  for (let r = 0; r < 16; r += 1) {
    const shift = DES_SHIFTS[r];
    c = ((c << shift) | (c >>> (28 - shift))) & 0x0fffffff;
    d = ((d << shift) | (d >>> (28 - shift))) & 0x0fffffff;
    const cd = Buffer.alloc(7);
    for (let i = 0; i < 28; i += 1) setBit(cd, i + 1, (c >>> (27 - i)) & 1);
    for (let i = 0; i < 28; i += 1) setBit(cd, i + 29, (d >>> (27 - i)) & 1);
    subkeys.push(permuteBits(cd, DES_PC2, 6));
  }
  return subkeys;
}

function desFeistel(rBuf, subkey) {
  const expanded = permuteBits(rBuf, DES_E, 6);
  for (let i = 0; i < 6; i += 1) expanded[i] ^= subkey[i];
  const sOut = Buffer.alloc(4);
  for (let box = 0; box < 8; box += 1) {
    const b0 = getBit(expanded, box * 6 + 1);
    const b1 = getBit(expanded, box * 6 + 2);
    const b2 = getBit(expanded, box * 6 + 3);
    const b3 = getBit(expanded, box * 6 + 4);
    const b4 = getBit(expanded, box * 6 + 5);
    const b5 = getBit(expanded, box * 6 + 6);
    const row = (b0 << 1) | b5;
    const col = (b1 << 3) | (b2 << 2) | (b3 << 1) | b4;
    const val = DES_SBOX[box][row * 16 + col];
    if (box & 1) sOut[box >> 1] |= val;
    else sOut[box >> 1] |= val << 4;
  }
  return permuteBits(sOut, DES_P, 4);
}

function decryptDesEcbPureJs(cipherBuf, keyBuf) {
  if (!cipherBuf.length || cipherBuf.length % 8 !== 0) {
    throw createJioSaavnError('JIOSAAVN_DECRYPT_FAILED', 'Invalid DES-ECB ciphertext length.');
  }
  const subkeys = buildDesSubkeys(keyBuf);
  const out = Buffer.alloc(cipherBuf.length);
  for (let off = 0; off < cipherBuf.length; off += 8) {
    const ip = permuteBits(cipherBuf.subarray(off, off + 8), DES_IP, 8);
    let left = Buffer.from(ip.subarray(0, 4));
    let right = Buffer.from(ip.subarray(4, 8));
    for (let r = 15; r >= 0; r -= 1) {
      const f = desFeistel(right, subkeys[r]);
      const nextRight = Buffer.alloc(4);
      for (let i = 0; i < 4; i += 1) nextRight[i] = left[i] ^ f[i];
      left = right;
      right = nextRight;
    }
    permuteBits(Buffer.concat([right, left]), DES_FP, 8).copy(out, off);
  }
  const pad = out[out.length - 1];
  if (pad >= 1 && pad <= 8) {
    let validPad = true;
    for (let i = out.length - pad; i < out.length; i += 1) {
      if (out[i] !== pad) {
        validPad = false;
        break;
      }
    }
    if (validPad) {
      return out.subarray(0, out.length - pad).toString('utf8');
    }
  }
  return out.toString('utf8');
}

function decryptJioSaavnUrl(encryptedMediaUrl) {
  const raw = normalizeText(encryptedMediaUrl);
  if (!raw) return '';
  const keyBuf = Buffer.from(JIOSAAVN_DES_KEY, 'ascii');
  const cipherBuf = Buffer.from(raw, 'base64');
  if (!cipherBuf.length) return '';

  let decrypted = '';
  try {
    const decipher = crypto.createDecipheriv('des-ecb', keyBuf, null);
    decipher.setAutoPadding(true);
    decrypted = Buffer.concat([decipher.update(cipherBuf), decipher.final()]).toString('utf8');
  } catch (err) {
    const code = String((err && err.code) || '');
    const msg = String((err && err.message) || '');
    if (code === 'ERR_OSSL_EVP_UNSUPPORTED' || msg.toLowerCase().includes('unsupported')) {
      decrypted = decryptDesEcbPureJs(cipherBuf, keyBuf);
    } else {
      throw createJioSaavnError('JIOSAAVN_DECRYPT_FAILED', `Failed to decrypt media URL: ${msg}`, { cause: err });
    }
  }

  return sanitizeHttpUrl(decrypted.replace(/^http:\/\//i, 'https://'), '');
}

function upgradeMediaPreviewUrl(previewUrl, targetKbps = 320) {
  const safe = sanitizeHttpUrl(previewUrl, '');
  if (!safe) return '';
  const suffix = `_${Number(targetKbps) || 320}.mp4`;
  let upgraded = safe.replace(/_96_p\.mp4(\?.*)?$/i, `${suffix}$1`);
  if (upgraded === safe) {
    upgraded = safe.replace(/_(96|160|320)\.mp4(\?.*)?$/i, `${suffix}$2`);
  }
  upgraded = upgraded.replace(/^https?:\/\/preview\.saavncdn\.com\//i, 'https://aac.saavncdn.com/');
  return sanitizeHttpUrl(upgraded, '');
}

function upgradeJioSaavnArtwork(imageUrl) {
  const safe = sanitizeHttpUrl(imageUrl, '');
  if (!safe) return '';
  return safe.replace(/-(50x50|150x150)\.(jpg|jpeg|png|webp)(\?.*)?$/i, '-500x500.$2$3');
}

function isTransientFetchError(err) {
  if (!err) return false;
  const code = String(err.code || (err.cause && err.cause.code) || '');
  const msg = String(err.message || '').toLowerCase();
  return (
    code === 'ENOTFOUND' ||
    code === 'EAI_AGAIN' ||
    code === 'ECONNRESET' ||
    code === 'ETIMEDOUT' ||
    msg === 'fetch failed'
  );
}

function lookupWithResolveFallback(hostname, options, callback) {
  const cb = typeof options === 'function' ? options : callback;
  const opts = typeof options === 'function' ? {} : options;
  dns.lookup(hostname, opts, (err, address, family) => {
    if (!err) {
      cb(null, address, family);
      return;
    }
    dns.resolve4(hostname, (rErr, addrs) => {
      if (rErr || !Array.isArray(addrs) || addrs.length === 0) {
        cb(err);
        return;
      }
      if (opts && opts.all) {
        cb(null, addrs.map((addr) => ({ address: addr, family: 4 })));
      } else {
        cb(null, addrs[0], 4);
      }
    });
  });
}

function httpsFetchFallback(targetUrl, options = {}, redirectCount = 0) {
  return new Promise((resolve, reject) => {
    let parsed;
    try {
      parsed = new URL(assertValidHttpUrl(targetUrl, 'JioSaavn URL'));
    } catch (err) {
      reject(err);
      return;
    }
    if (parsed.protocol !== 'https:') {
      reject(createJioSaavnError('JIOSAAVN_INVALID_URL', 'HTTPS required for JioSaavn fallback request.'));
      return;
    }
    const timeoutMs = Number(options.timeoutMs || REQUEST_TIMEOUT_MS);
    const method = String(options.method || 'GET').toUpperCase();
    const headers = {
      'User-Agent': USER_AGENT,
      Accept: 'application/json, text/plain, */*',
      Referer: 'https://www.jiosaavn.com/',
      ...(options.headers || {}),
    };

    const req = https.request(
      {
        hostname: parsed.hostname,
        port: parsed.port || 443,
        path: `${parsed.pathname}${parsed.search}`,
        method,
        headers,
        servername: parsed.hostname,
        lookup: lookupWithResolveFallback,
      },
      (res) => {
        const status = Number(res.statusCode || 0);
        if (
          status >= 300 &&
          status < 400 &&
          res.headers &&
          res.headers.location &&
          options.redirect !== 'manual' &&
          redirectCount < 4
        ) {
          res.resume();
          const nextUrl = new URL(res.headers.location, parsed).toString();
          httpsFetchFallback(nextUrl, options, redirectCount + 1).then(resolve, reject);
          return;
        }
        if (method === 'HEAD' || headers.Range) {
          res.resume();
          resolve({
            ok: status >= 200 && status < 300,
            status,
            url: parsed.toString(),
            headers: new Headers(Object.entries(res.headers || {}).filter(([, v]) => typeof v === 'string')),
            text: async () => '',
            json: async () => ({}),
            body: null,
          });
          return;
        }
        const chunks = [];
        res.on('data', (chunk) => chunks.push(chunk));
        res.on('end', () => {
          const textBody = Buffer.concat(chunks).toString('utf8');
          resolve({
            ok: status >= 200 && status < 300,
            status,
            url: parsed.toString(),
            headers: new Headers(Object.entries(res.headers || {}).filter(([, v]) => typeof v === 'string')),
            text: async () => textBody,
            json: async () => JSON.parse(textBody),
            body: null,
          });
        });
      }
    );

    const timer = setTimeout(() => {
      req.destroy(createJioSaavnError('JIOSAAVN_TIMEOUT', `JioSaavn request timed out (${timeoutMs}ms).`));
    }, timeoutMs);

    req.on('close', () => clearTimeout(timer));
    req.on('error', (err) => {
      clearTimeout(timer);
      reject(err);
    });
    req.end();
  });
}

async function fetchWithRetry(url, options = {}) {
  const safeUrl = assertValidHttpUrl(url, 'JioSaavn URL');
  const timeoutMs = Number(options.timeoutMs || REQUEST_TIMEOUT_MS);
  let lastErr = null;

  for (let attempt = 0; attempt <= TRANSIENT_RETRY_COUNT; attempt += 1) {
    try {
      return await fetch(safeUrl, {
        method: options.method || 'GET',
        redirect: options.redirect || 'follow',
        headers: {
          'User-Agent': USER_AGENT,
          Accept: 'application/json, text/plain, */*',
          Referer: 'https://www.jiosaavn.com/',
          ...(options.headers || {}),
        },
        signal: AbortSignal.timeout(timeoutMs),
      });
    } catch (err) {
      if (err && (err.name === 'TimeoutError' || err.name === 'AbortError' || err.code === 'ABORT_ERR')) {
        throw createJioSaavnError('JIOSAAVN_TIMEOUT', `JioSaavn request timed out (${timeoutMs}ms).`, { cause: err });
      }
      lastErr = err;
      const causeCode = String((err && err.cause && err.cause.code) || (err && err.code) || '');
      if ((causeCode === 'ENOTFOUND' || causeCode === 'EAI_AGAIN') && safeUrl.startsWith('https://')) {
        return await httpsFetchFallback(safeUrl, options);
      }
      if (attempt < TRANSIENT_RETRY_COUNT && isTransientFetchError(err)) {
        await new Promise((resolve) => setTimeout(resolve, 150 * (attempt + 1)));
        continue;
      }
      throw err;
    }
  }
  throw lastErr;
}

async function fetchJioSaavnJson(callMethod, params = {}, options = {}) {
  const url = new URL(JIOSAAVN_API_BASE);
  url.searchParams.set('_format', 'json');
  url.searchParams.set('_marker', '0');
  if (options.apiVersion !== false) {
    url.searchParams.set('api_version', String(options.apiVersion || '4'));
  }
  url.searchParams.set('ctx', 'web6dot0');
  url.searchParams.set('__call', callMethod);
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null && v !== '') {
      url.searchParams.set(k, String(v));
    }
  }

  const res = await fetchWithRetry(url.toString());
  if (!res.ok) {
    throw createJioSaavnError(
      res.status === 404 ? 'JIOSAAVN_NOT_FOUND' : 'JIOSAAVN_API_ERROR',
      `JioSaavn API returned HTTP ${res.status}.`,
      { status: res.status }
    );
  }
  const text = await res.text();
  try {
    return JSON.parse(text);
  } catch (err) {
    throw createJioSaavnError('JIOSAAVN_INVALID_JSON', `Invalid JSON from JioSaavn: ${err.message}`);
  }
}

function extractJioSaavnArtists(raw, moreInfo) {
  const artistMap = moreInfo && moreInfo.artistMap && typeof moreInfo.artistMap === 'object' ? moreInfo.artistMap : null;
  const primary =
    (artistMap && Array.isArray(artistMap.primary_artists) && artistMap.primary_artists.length
      ? artistMap.primary_artists
      : null) ||
    (artistMap && Array.isArray(artistMap.artists) && artistMap.artists.length ? artistMap.artists : null) ||
    [];

  const seen = new Set();
  const artists = [];
  for (const a of primary) {
    const name = decodeHtmlEntities(a && a.name);
    if (!name) continue;
    const key = name.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    artists.push({ id: normalizeText(a && a.id), name });
  }

  if (artists.length === 0) {
    const fallbackStr = decodeHtmlEntities(
      (moreInfo && moreInfo.singers) ||
        raw.primary_artists ||
        raw.singers ||
        (moreInfo && moreInfo.music) ||
        raw.music ||
        ''
    );
    if (fallbackStr) {
      for (const part of fallbackStr.split(/\s*,\s*/)) {
        const name = normalizeText(part);
        if (name && !seen.has(name.toLowerCase())) {
          seen.add(name.toLowerCase());
          artists.push({ id: '', name });
        }
      }
    }
  }

  return artists;
}

function mapJioSaavnTrack(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const id = normalizeText(raw.id);
  if (!id) return null;

  const moreInfo = raw.more_info && typeof raw.more_info === 'object' ? raw.more_info : {};
  const title = decodeHtmlEntities(raw.title || raw.song);
  const artists = extractJioSaavnArtists(raw, moreInfo);
  const artistStr = artists.map((a) => a.name).join(', ') || 'JioSaavn';
  const album = decodeHtmlEntities(moreInfo.album || raw.album);
  const albumId = normalizeText(moreInfo.album_id || raw.albumid);
  const cover = upgradeJioSaavnArtwork(raw.image);
  const durationSec = Number(moreInfo.duration || raw.duration || 0);
  const durationMs = Math.max(0, Math.round((Number.isFinite(durationSec) ? durationSec : 0) * 1000));
  const permaUrl = sanitizeHttpUrl(raw.perma_url || raw.url, '');
  const hasMediaHint = Boolean(
    moreInfo.encrypted_media_url ||
      raw.encrypted_media_url ||
      moreInfo.media_preview_url ||
      raw.media_preview_url ||
      id
  );
  const language = decodeHtmlEntities(raw.language);

  const track = {
    id,
    provider: 'jiosaavn',
    source: 'jiosaavn',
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
    playable: hasMediaHint,
    url: permaUrl,
    isLiveStream: false,
  };
  if (language) {
    track.tags = [language];
  }
  return track;
}

function mapJioSaavnPlaylistSummary(raw, fallbackTracks = []) {
  const pl = raw && typeof raw === 'object' ? raw : {};
  const moreInfo = pl.more_info && typeof pl.more_info === 'object' ? pl.more_info : {};
  const cover = upgradeJioSaavnArtwork(pl.image) || (fallbackTracks[0] && fallbackTracks[0].cover) || '';
  return {
    id: normalizeText(pl.id || pl.listid),
    provider: 'jiosaavn',
    name: decodeHtmlEntities(pl.title || pl.listname),
    cover,
    trackCount: Number(pl.count || pl.list_count || fallbackTracks.length || 0),
    creator: decodeHtmlEntities(moreInfo.firstname || pl.firstname || 'JioSaavn'),
    url: sanitizeHttpUrl(pl.perma_url, ''),
  };
}

function extractJioSaavnToken(idOrUrl, expectedType = 'playlist') {
  const raw = normalizeText(idOrUrl);
  if (!raw) return '';
  if (/^https?:\/\//i.test(raw)) {
    try {
      const parsed = new URL(raw);
      const parts = parsed.pathname.split('/').filter(Boolean);
      return parts[parts.length - 1] || '';
    } catch {
      return '';
    }
  }
  if (/^[a-zA-Z0-9,_-]+_$/.test(raw) && expectedType) {
    return raw;
  }
  return '';
}

async function searchJioSaavn(keywords, limit = 12) {
  const q = normalizeText(keywords);
  if (!q) {
    return { songs: [], tracks: [], total: 0, hasMore: false };
  }
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 12));
  const data = await fetchJioSaavnJson('search.getResults', {
    q,
    n: safeLimit,
    p: 1,
  });

  const results = Array.isArray(data && data.results) ? data.results : [];
  const songs = results.map(mapJioSaavnTrack).filter(Boolean).slice(0, safeLimit);
  const total = Number((data && data.total) || songs.length);
  return {
    songs,
    tracks: songs,
    total,
    hasMore: songs.length < total && results.length >= safeLimit,
  };
}

async function getJioSaavnPlaylist(id) {
  const rawId = normalizeText(id);
  if (!rawId) {
    throw createJioSaavnError('JIOSAAVN_INVALID_ID', 'Invalid JioSaavn playlist ID.');
  }

  let data;
  const token = extractJioSaavnToken(rawId, 'playlist');
  if (token) {
    data = await fetchJioSaavnJson('webapi.get', { type: 'playlist', token });
  } else {
    data = await fetchJioSaavnJson('playlist.getDetails', { listid: rawId });
  }

  if (!data || data.error) {
    throw createJioSaavnError(
      'JIOSAAVN_NOT_FOUND',
      decodeHtmlEntities((data && data.error && data.error.msg) || 'JioSaavn playlist not found.')
    );
  }

  const rawList = Array.isArray(data.list) ? data.list : (Array.isArray(data.songs) ? data.songs : []);
  const tracks = rawList.map(mapJioSaavnTrack).filter(Boolean);

  return {
    kind: 'playlist',
    playlist: mapJioSaavnPlaylistSummary(data, tracks),
    tracks,
  };
}

async function getJioSaavnCharts(limit = 20) {
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 20));
  const rawCharts = await fetchJioSaavnJson('content.getCharts');
  const chartList = Array.isArray(rawCharts)
    ? rawCharts
    : Array.isArray(rawCharts && rawCharts.charts)
      ? rawCharts.charts
      : [];

  const playlists = chartList.map((pl) => mapJioSaavnPlaylistSummary(pl)).filter((pl) => pl.id);
  let songs = [];

  if (playlists.length > 0) {
    try {
      const firstChart = await getJioSaavnPlaylist(playlists[0].id);
      songs = (firstChart.tracks || []).slice(0, safeLimit);
    } catch {
      songs = [];
    }
  }

  return {
    songs,
    tracks: songs,
    playlists,
  };
}

async function getJioSaavnAlbum(id) {
  const rawId = normalizeText(id);
  if (!rawId) {
    throw createJioSaavnError('JIOSAAVN_INVALID_ID', 'Invalid JioSaavn album ID.');
  }

  let data = null;
  const token = extractJioSaavnToken(rawId, 'album');
  if (token) {
    data = await fetchJioSaavnJson('webapi.get', { type: 'album', token });
  } else {
    data = await fetchJioSaavnJson('album.getDetails', { albumid: rawId });
    if (!data || data.error) {
      data = await fetchJioSaavnJson('content.getAlbumDetails', { albumid: rawId });
    }
  }

  if (!data || data.error) {
    throw createJioSaavnError(
      'JIOSAAVN_NOT_FOUND',
      decodeHtmlEntities((data && data.error && data.error.msg) || 'JioSaavn album not found.')
    );
  }

  const rawList = Array.isArray(data.list) ? data.list : (Array.isArray(data.songs) ? data.songs : []);
  const tracks = rawList.map(mapJioSaavnTrack).filter(Boolean);

  return {
    kind: 'album',
    album: {
      id: normalizeText(data.id || data.albumid || rawId),
      provider: 'jiosaavn',
      name: decodeHtmlEntities(data.title || data.name),
      cover: upgradeJioSaavnArtwork(data.image) || (tracks[0] && tracks[0].cover) || '',
      artist: decodeHtmlEntities(data.primary_artists || data.subtitle || (tracks[0] && tracks[0].artist) || ''),
      trackCount: Number(data.list_count || tracks.length),
      url: sanitizeHttpUrl(data.perma_url, ''),
    },
    tracks,
  };
}

function buildQualityCandidates(baseUrl, supports320 = true) {
  const safeBase = sanitizeHttpUrl(baseUrl, '');
  if (!safeBase) return [];
  const tiers = supports320 ? [320, 160, 96] : [160, 96];
  const out = [];
  const seen = new Set();

  for (const kbps of tiers) {
    const candidate = safeBase.replace(/_(96|160|320)(_p)?\.mp4(\?.*)?$/i, `_${kbps}.mp4$3`);
    const safeCandidate = sanitizeHttpUrl(candidate, '');
    if (safeCandidate && !seen.has(safeCandidate)) {
      seen.add(safeCandidate);
      out.push({ url: safeCandidate, bitrate: kbps * 1000 });
    }
  }
  if (!seen.has(safeBase)) {
    out.push({ url: safeBase, bitrate: 96000 });
  }
  return out;
}

async function probePlayableAudioUrl(candidateUrl) {
  const safeUrl = sanitizeHttpUrl(candidateUrl, '');
  if (!safeUrl) return false;
  try {
    const headRes = await fetchWithRetry(safeUrl, { method: 'HEAD' });
    if (headRes.ok) return true;
  } catch {
    // Fallback to byte-range GET below
  }
  try {
    const rangeRes = await fetchWithRetry(safeUrl, {
      method: 'GET',
      headers: { Range: 'bytes=0-1' },
    });
    if (rangeRes.body && typeof rangeRes.body.cancel === 'function') {
      rangeRes.body.cancel().catch(() => {});
    }
    return rangeRes.ok;
  } catch {
    return false;
  }
}

async function getJioSaavnSongUrl(id) {
  const songId = normalizeText(id);
  if (!songId || !/^[a-zA-Z0-9_-]{1,64}$/.test(songId)) {
    throw createJioSaavnError('JIOSAAVN_INVALID_ID', 'Invalid JioSaavn song ID.');
  }

  const data = await fetchJioSaavnJson('song.getDetails', { pids: songId });
  const rawSong =
    (Array.isArray(data && data.songs) && data.songs[0]) ||
    (data && data[songId]) ||
    null;
  if (!rawSong || typeof rawSong !== 'object') {
    throw createJioSaavnError('JIOSAAVN_NOT_FOUND', 'JioSaavn song not found.');
  }

  const track = mapJioSaavnTrack(rawSong);
  const moreInfo = rawSong.more_info && typeof rawSong.more_info === 'object' ? rawSong.more_info : {};
  const encUrl = normalizeText(moreInfo.encrypted_media_url || rawSong.encrypted_media_url);
  const previewUrl = normalizeText(moreInfo.media_preview_url || rawSong.media_preview_url);
  const supports320 = String(moreInfo['320kbps'] || rawSong['320kbps'] || 'true').toLowerCase() === 'true';

  const candidates = [];
  if (encUrl) {
    try {
      const decrypted = decryptJioSaavnUrl(encUrl);
      candidates.push(...buildQualityCandidates(decrypted, supports320));
    } catch {
      // Fall through to media_preview_url fallback
    }
  }

  if (previewUrl) {
    const upgraded320 = upgradeMediaPreviewUrl(previewUrl, 320);
    const upgraded160 = upgradeMediaPreviewUrl(previewUrl, 160);
    const upgraded96 = upgradeMediaPreviewUrl(previewUrl, 96);
    for (const entry of [
      { url: upgraded320, bitrate: 320000 },
      { url: upgraded160, bitrate: 160000 },
      { url: upgraded96, bitrate: 96000 },
    ]) {
      if (entry.url && !candidates.some((c) => c.url === entry.url)) {
        candidates.push(entry);
      }
    }
  }

  if (candidates.length === 0) {
    throw createJioSaavnError('JIOSAAVN_NO_PLAYABLE_STREAM', 'No playable media URL found for JioSaavn song.');
  }

  let chosen = null;
  for (const candidate of candidates) {
    if (await probePlayableAudioUrl(candidate.url)) {
      chosen = candidate;
      break;
    }
  }
  if (!chosen) {
    throw createJioSaavnError('JIOSAAVN_NO_PLAYABLE_STREAM', 'All JioSaavn stream candidates failed verification.');
  }

  return {
    url: chosen.url,
    bitrate: chosen.bitrate,
    type: 'audio/mp4',
    mimeType: 'audio/mp4',
    source: 'jiosaavn',
    track,
  };
}

module.exports = {
  searchJioSaavn,
  getJioSaavnCharts,
  getJioSaavnPlaylist,
  getJioSaavnAlbum,
  getJioSaavnSongUrl,
  mapJioSaavnTrack,
  decodeHtmlEntities,
  decryptJioSaavnUrl,
  upgradeMediaPreviewUrl,
  _test: {
    decryptDesEcbPureJs,
    buildQualityCandidates,
    sanitizeHttpUrl,
    assertValidHttpUrl,
    JIOSAAVN_API_BASE,
    JIOSAAVN_DES_KEY,
    REQUEST_TIMEOUT_MS,
  },
};
