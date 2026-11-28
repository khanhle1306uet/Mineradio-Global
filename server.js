// ====================================================================
//  Mineradio — Máy chủ âm thanh & trực quan hóa đa nền tảng
//  - YouTube Music / SoundCloud / NhacCuaTui / LRCLIB / Spotify (PKCE)
//  - Không yêu cầu đăng nhập cho tìm kiếm, trang chủ, nghe nhạc & lời bài hát
//  - Proxy ảnh bìa & luồng âm thanh (Range + HLS ffmpeg) có bảo vệ SSRF
// ====================================================================
'use strict';

const http = require('http');
const https = require('https');
const fs = require('fs');
const net = require('net');
const dns = require('dns').promises;
const path = require('path');
const crypto = require('crypto');
const tls = require('tls');
const { spawn } = require('child_process');

const ytmusic = require('./ytmusic-api');
const soundcloud = require('./soundcloud-api');
const audius = require('./audius-api');
const deezer = require('./deezer-api');
const jiosaavn = require('./jiosaavn-api');
const radiobrowser = require('./radiobrowser-api');
const nct = require('./nct-api');
const lrclib = require('./lrclib-api');
const registry = require('./providers-registry');
const spotifyApi = require('./spotify-api');
const { analyzePodcastDjStream, analyzePodcastDjIntro } = require('./dj-analyzer');
const {
  appendCuefieldFeedback,
  readCuefieldFeedbackStats,
} = require('./cuefield/feedback-log');
const { planCuefieldTransitionFromCache } = require('./cuefield/mineradio-bridge');

const PORT = process.env.PORT !== undefined && process.env.PORT !== ''
  ? Number(process.env.PORT)
  : 3000;
const HOST = process.env.HOST || '0.0.0.0';
const UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';
const PUBLIC_DIR = path.join(__dirname, 'public');
const BEATMAP_CACHE_DIR = process.env.MINERADIO_BEAT_CACHE_DIR || 'D:\\MineradioCache\\beatmaps';
const CUEFIELD_FEEDBACK_FILE = process.env.CUEFIELD_FEEDBACK_FILE || path.join(__dirname, 'data', 'cuefield-feedback.jsonl');
const LISTEN_SYNC_JOURNAL_FILE = process.env.MINERADIO_LISTEN_SYNC_FILE || path.join(__dirname, 'data', 'listen-sync-journal.json');
const LISTEN_SYNC_JOURNAL_LIMIT = 600;
const DISCOVER_HOME_CACHE_TTL_MS = 3 * 60 * 1000;
const AUDIO_CONNECT_TIMEOUT_MS = 18000;
const AUDIO_CHUNK_TIMEOUT_MS = 15000;
const HLS_STARTUP_TIMEOUT_MS = 18000;
const HLS_IDLE_TIMEOUT_MS = 25000;

const APP_PACKAGE = readPackageInfo();
const APP_VERSION = process.env.MINERADIO_VERSION || APP_PACKAGE.version || '2.2.0';
const UPDATE_CONFIG = readUpdateConfig(APP_PACKAGE);

const OPEN_METEO_FORECAST_URL = 'https://api.open-meteo.com/v1/forecast';
const OPEN_METEO_GEOCODE_URL = 'https://geocoding-api.open-meteo.com/v1/search';
const WEATHER_IP_LOCATION_URL = 'http://ip-api.com/json/';
const WEATHER_DEFAULT_LOCATION = {
  name: 'Hà Nội',
  country: 'Vietnam',
  latitude: 21.0285,
  longitude: 105.8542,
  timezone: 'Asia/Ho_Chi_Minh',
};

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js':   'application/javascript; charset=utf-8',
  '.css':  'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.png':  'image/png',
  '.jpg':  'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.ico':  'image/x-icon',
  '.svg':  'image/svg+xml',
  '.bin':  'application/octet-stream',
  '.gif':  'image/gif',
  '.woff2': 'font/woff2',
};

// ---------- Nhật ký nghe nhạc cục bộ ----------
function loadListenSyncJournal() {
  try {
    const parsed = JSON.parse(fs.readFileSync(LISTEN_SYNC_JOURNAL_FILE, 'utf8'));
    const entries = parsed && parsed.entries && typeof parsed.entries === 'object' ? parsed.entries : {};
    return { version: 1, entries };
  } catch (_) {
    return { version: 1, entries: {} };
  }
}

let listenSyncJournal = loadListenSyncJournal();

function listenSyncAccountKey(provider) {
  return String(provider || 'local') + ':local';
}

function listenSyncJournalKey(provider, sessionId) {
  return listenSyncAccountKey(provider) + ':' + String(sessionId || '');
}

function persistListenSyncJournal() {
  const entries = Object.entries(listenSyncJournal.entries || {})
    .sort((a, b) => Number((b[1] && b[1].submittedAt) || 0) - Number((a[1] && a[1].submittedAt) || 0))
    .slice(0, LISTEN_SYNC_JOURNAL_LIMIT);
  listenSyncJournal.entries = Object.fromEntries(entries);
  const dir = path.dirname(LISTEN_SYNC_JOURNAL_FILE);
  const temp = LISTEN_SYNC_JOURNAL_FILE + '.tmp-' + process.pid;
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(temp, JSON.stringify(listenSyncJournal, null, 2), 'utf8');
  fs.renameSync(temp, LISTEN_SYNC_JOURNAL_FILE);
}

function rememberListenSyncSubmission(key, result) {
  listenSyncJournal.entries[key] = {
    provider: result.provider,
    songId: String(result.songId || ''),
    listenMs: Number(result.listenMs || 0),
    durationMs: Number(result.durationMs || 0),
    submittedAt: Date.now(),
    accountDurationSync: 'local-only',
    historySynced: true,
  };
  try {
    persistListenSyncJournal();
  } catch (err) {
    console.warn('[ListenSyncJournal]', err.message);
  }
}

function applySystemCertificateAuthorities() {
  try {
    if (typeof tls.getCACertificates !== 'function' || typeof tls.setDefaultCACertificates !== 'function') return;
    const bundled = tls.getCACertificates('default') || [];
    const system = tls.getCACertificates('system') || [];
    if (!system.length) return;
    const seen = new Set();
    const merged = [];
    bundled.concat(system).forEach((cert) => {
      if (!cert || seen.has(cert)) return;
      seen.add(cert);
      merged.push(cert);
    });
    if (merged.length > bundled.length) tls.setDefaultCACertificates(merged);
  } catch (e) {
    console.warn('[TLS] Bỏ qua gộp chứng chỉ hệ thống:', e.message);
  }
}

applySystemCertificateAuthorities();

function clearAllRuntimeLoginCredentials(reason) {
  spotifyApi.clearSpotifyToken();
  return {
    ok: true,
    reason: String(reason || 'login-reset'),
  };
}

// ---------- Tiện ích HTTP & tệp tĩnh ----------
function serveStatic(res, filePath) {
  const resolved = path.resolve(filePath);
  const publicRoot = path.resolve(PUBLIC_DIR);
  const buildIcon = path.resolve(path.join(__dirname, 'build', 'icon.ico'));
  const insidePublic = resolved === publicRoot || resolved.startsWith(publicRoot + path.sep);
  if (!insidePublic && resolved !== buildIcon) {
    res.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Forbidden');
    return;
  }
  const ext = path.extname(resolved).toLowerCase();
  fs.readFile(resolved, (err, data) => {
    if (err) {
      res.writeHead(404);
      res.end('Not Found');
      return;
    }
    res.writeHead(200, {
      'Content-Type': MIME[ext] || 'text/plain; charset=utf-8',
      'Cache-Control': 'no-store, no-cache, must-revalidate, proxy-revalidate',
      'Pragma': 'no-cache',
      'Expires': '0',
    });
    res.end(data);
  });
}

const INDEX_LOADER_FILE = path.join(PUBLIC_DIR, 'js', 'index-loader.js');
const INDEX_BUNDLE_STAT_THROTTLE_MS = 2000;
let indexBundleModuleEntries = null;
let indexModuleBundleCache = null;
let indexModuleBundlePromise = null;

function resolveSafeIndexModulePath(relPath, publicDir = PUBLIC_DIR) {
  if (typeof relPath !== 'string' || !relPath || relPath.includes('\0')) {
    throw new Error('Invalid index module path');
  }
  const normalized = relPath.replace(/\\/g, '/');
  if (path.isAbsolute(relPath) || /^[a-zA-Z]:/.test(relPath) || normalized.startsWith('/')) {
    throw new Error('Absolute index module path is not allowed: ' + relPath);
  }
  const segments = normalized.split('/');
  if (segments.some((seg) => !seg || seg === '.' || seg === '..')) {
    throw new Error('Unsafe traversal in index module path: ' + relPath);
  }
  if (!/\.js$/i.test(normalized)) {
    throw new Error('Non-JS index module path is not allowed: ' + relPath);
  }
  const publicRoot = path.resolve(publicDir);
  const resolved = path.resolve(publicRoot, relPath);
  if (!resolved.startsWith(publicRoot + path.sep)) {
    throw new Error('Index module path escapes PUBLIC_DIR: ' + relPath);
  }
  return resolved;
}

function parseIndexLoaderModulePaths(loaderSource, publicDir = PUBLIC_DIR) {
  const match = String(loaderSource || '').match(/const modulePaths = \[([\s\S]*?)\];/);
  if (!match) {
    throw new Error('modulePaths array not found in public/js/index-loader.js');
  }
  const entries = [];
  for (const token of match[1].matchAll(/'([^']+)'|"([^"]+)"/g)) {
    const relPath = token[1] !== undefined ? token[1] : token[2];
    entries.push({
      relPath,
      absPath: resolveSafeIndexModulePath(relPath, publicDir),
    });
  }
  if (!entries.length) {
    throw new Error('modulePaths array in public/js/index-loader.js is empty');
  }
  return entries;
}

function resetIndexModuleBundleCache(clearParsed = false) {
  indexModuleBundleCache = null;
  indexModuleBundlePromise = null;
  if (clearParsed) indexBundleModuleEntries = null;
}

async function getIndexModuleBundle(options = {}) {
  const forceRevalidate = options && options.forceRevalidate === true;
  if (!indexBundleModuleEntries) {
    const loaderSource = await fs.promises.readFile(INDEX_LOADER_FILE, 'utf8');
    indexBundleModuleEntries = parseIndexLoaderModulePaths(loaderSource, PUBLIC_DIR);
  }
  const now = Date.now();
  if (
    indexModuleBundleCache
    && !forceRevalidate
    && (now - indexModuleBundleCache.checkedAt) < INDEX_BUNDLE_STAT_THROTTLE_MS
  ) {
    return indexModuleBundleCache;
  }
  if (indexModuleBundlePromise) {
    return indexModuleBundlePromise;
  }
  indexModuleBundlePromise = (async () => {
    const stats = await Promise.all(
      indexBundleModuleEntries.map((entry) => fs.promises.stat(entry.absPath))
    );
    let mtimeMax = 0;
    for (const stat of stats) {
      if (stat && Number.isFinite(stat.mtimeMs) && stat.mtimeMs > mtimeMax) {
        mtimeMax = stat.mtimeMs;
      }
    }
    const checkedAt = Date.now();
    if (indexModuleBundleCache && indexModuleBundleCache.mtimeMax === mtimeMax) {
      indexModuleBundleCache.checkedAt = checkedAt;
      return indexModuleBundleCache;
    }
    const chunks = await Promise.all(
      indexBundleModuleEntries.map((entry) => fs.promises.readFile(entry.absPath, 'utf8'))
    );
    const buffer = Buffer.from(chunks.join(';\n'), 'utf8');
    const etag = '"' + crypto.createHash('sha1').update(buffer).digest('hex') + '"';
    indexModuleBundleCache = {
      buffer,
      etag,
      mtimeMax,
      checkedAt,
    };
    return indexModuleBundleCache;
  })().finally(() => {
    indexModuleBundlePromise = null;
  });
  return indexModuleBundlePromise;
}

function sendJSON(res, data, status) {
  res.writeHead(status || 200, {
    'Content-Type': 'application/json; charset=utf-8',
    'Access-Control-Allow-Origin': '*',
    'Cache-Control': 'no-store, no-cache, must-revalidate, proxy-revalidate',
    'Pragma': 'no-cache',
    'Expires': '0',
  });
  res.end(JSON.stringify(data));
}

function readPackageInfo() {
  try {
    const raw = fs.readFileSync(path.join(__dirname, 'package.json'), 'utf8');
    return JSON.parse(raw);
  } catch (_) {
    return {};
  }
}

function readUpdateConfig(pkg) {
  const local = (pkg && pkg.mineradio && pkg.mineradio.update) || {};
  return {
    provider: local.provider || 'none',
    owner: '',
    repo: '',
    configured: false,
    disabled: local.disabled !== false || local.provider === 'none',
    preview: false,
    preferMirrors: false,
    mirrors: [],
    manifest: '',
  };
}

function readRequestBody(req) {
  return new Promise((resolve) => {
    let raw = '';
    req.on('data', (chunk) => {
      raw += chunk;
      if (raw.length > 8 * 1024 * 1024) req.destroy();
    });
    req.on('end', () => {
      if (!raw) {
        resolve({});
        return;
      }
      try {
        resolve(JSON.parse(raw));
      } catch (_) {
        const params = new URLSearchParams(raw);
        const out = {};
        params.forEach((v, k) => {
          out[k] = v;
        });
        resolve(out);
      }
    });
    req.on('error', () => resolve({}));
  });
}

function promiseWithTimeout(promise, timeoutMs, code) {
  let timer = null;
  return Promise.race([
    Promise.resolve(promise),
    new Promise((_, reject) => {
      timer = setTimeout(() => {
        const err = new Error(code || 'PROVIDER_REQUEST_TIMEOUT');
        err.code = code || 'PROVIDER_REQUEST_TIMEOUT';
        reject(err);
      }, Math.max(250, Number(timeoutMs) || 5000));
    }),
  ]).finally(() => {
    if (timer) clearTimeout(timer);
  });
}

async function fetchWithTimeout(url, opts, timeoutMs) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs || 12000);
  try {
    return await fetch(url, Object.assign({}, opts || {}, { signal: controller.signal }));
  } finally {
    clearTimeout(timer);
  }
}

async function readStreamChunkWithTimeout(reader, timeoutMs) {
  let timer = null;
  try {
    return await Promise.race([
      reader.read(),
      new Promise((_, reject) => {
        timer = setTimeout(() => {
          const err = new Error('UPSTREAM_STREAM_IDLE_TIMEOUT');
          err.code = 'UPSTREAM_STREAM_IDLE_TIMEOUT';
          reject(err);
        }, timeoutMs || AUDIO_CHUNK_TIMEOUT_MS);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

// ---------- Bảo mật SSRF & Proxy ----------
function isPrivateIpv4Octets(a, b) {
  if (a === 0) return true; // 0.0.0.0/8
  if (a === 10) return true; // 10.0.0.0/8
  if (a === 127) return true; // 127.0.0.0/8 loopback
  if (a === 169 && b === 254) return true; // 169.254.0.0/16 link-local
  if (a === 172 && b >= 16 && b <= 31) return true; // 172.16.0.0/12
  if (a === 192 && b === 168) return true; // 192.168.0.0/16
  if (a === 100 && b >= 64 && b <= 127) return true; // 100.64.0.0/10 CGNAT
  if (a >= 224) return true; // multicast & reserved
  return false;
}

function isPrivateOrLocalIp(host) {
  const cleanHost = String(host || '').split('%')[0];
  const ipVer = net.isIP(cleanHost);
  if (ipVer === 4) {
    const parts = cleanHost.split('.').map(Number);
    return parts.length !== 4 || parts.some((n) => !Number.isInteger(n) || n < 0 || n > 255)
      ? true
      : isPrivateIpv4Octets(parts[0], parts[1]);
  }
  if (ipVer === 6) {
    const norm = cleanHost.toLowerCase();
    if (norm === '::' || norm === '::1') return true;
    // IPv4-mapped IPv6 (::ffff:127.0.0.1 hoặc ::ffff:7f00:1)
    if (norm.startsWith('::ffff:')) {
      const tail = norm.slice(7);
      if (net.isIP(tail) === 4) {
        const parts = tail.split('.').map(Number);
        return isPrivateIpv4Octets(parts[0], parts[1]);
      }
      const hexMatch = tail.match(/^([0-9a-f]{1,4}):([0-9a-f]{1,4})$/i);
      if (hexMatch) {
        const hi = parseInt(hexMatch[1], 16);
        const lo = parseInt(hexMatch[2], 16);
        const a = (hi >> 8) & 0xff;
        const b = hi & 0xff;
        void lo;
        return isPrivateIpv4Octets(a, b);
      }
      return true;
    }
    // IPv4-compatible IPv6 (::127.0.0.1 hoặc ::7f00:1) & NAT64 (64:ff9b::/96)
    if (norm.startsWith('64:ff9b:')) return true;
    const compatMatch = norm.match(/^::(?:([0-9a-f]{1,4}):([0-9a-f]{1,4})|(\d+\.\d+\.\d+\.\d+))$/i);
    if (compatMatch) {
      if (compatMatch[3] && net.isIP(compatMatch[3]) === 4) {
        const parts = compatMatch[3].split('.').map(Number);
        return isPrivateIpv4Octets(parts[0], parts[1]);
      }
      if (compatMatch[1] && compatMatch[2]) {
        const hi = parseInt(compatMatch[1], 16);
        const a = (hi >> 8) & 0xff;
        const b = hi & 0xff;
        return isPrivateIpv4Octets(a, b);
      }
      return true;
    }
    const firstSeg = norm.split(':')[0];
    if (firstSeg) {
      const firstVal = parseInt(firstSeg, 16);
      if (Number.isFinite(firstVal)) {
        // fc00::/7 (Unique Local)
        if ((firstVal & 0xfe00) === 0xfc00) return true;
        // fe80::/10 (Link-Local)
        if ((firstVal & 0xffc0) === 0xfe80) return true;
        // ff00::/8 (Multicast)
        if ((firstVal & 0xff00) === 0xff00) return true;
      }
    }
    return false;
  }
  return false;
}

function isSafePublicHttpUrl(rawUrl) {
  if (typeof rawUrl !== 'string' || !rawUrl.trim()) return false;
  let parsed;
  try {
    parsed = new URL(rawUrl.trim());
  } catch (_) {
    return false;
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return false;
  if (parsed.username || parsed.password) return false;
  const host = parsed.hostname.toLowerCase().replace(/^\[|\]$/g, '').replace(/\.+$/, '');
  if (!host || host.includes('%')) return false;
  if (host === 'localhost' || host.endsWith('.localhost') || host.endsWith('.local')) {
    return false;
  }
  if (net.isIP(host) && isPrivateOrLocalIp(host)) {
    return false;
  }
  return true;
}

async function isSafePublicHostAndUrl(rawUrl) {
  if (!isSafePublicHttpUrl(rawUrl)) return false;
  let parsed;
  try {
    parsed = new URL(rawUrl.trim());
  } catch (_) {
    return false;
  }
  const host = parsed.hostname.toLowerCase().replace(/^\[|\]$/g, '').replace(/\.+$/, '');
  if (!host) return false;
  if (net.isIP(host)) {
    return !isPrivateOrLocalIp(host);
  }
  try {
    const addrs = await promiseWithTimeout(
      dns.lookup(host, { all: true }),
      4000,
      'DNS_LOOKUP_TIMEOUT'
    );
    if (!Array.isArray(addrs) || addrs.length === 0) return false;
    for (const addr of addrs) {
      const ip = addr && addr.address ? String(addr.address).split('%')[0] : '';
      if (!ip || !net.isIP(ip) || isPrivateOrLocalIp(ip)) {
        return false;
      }
    }
    return true;
  } catch (_) {
    return false;
  }
}

function coverProxyHeadersFor(coverUrl) {
  const headers = { 'User-Agent': UA };
  try {
    const host = new URL(coverUrl).hostname.toLowerCase();
    if (host === 'nhaccuatui.com' || host.endsWith('.nhaccuatui.com') || host === 'nct.vn' || host.endsWith('.nct.vn')) {
      headers.Referer = 'https://www.nhaccuatui.com/';
    } else if (host === 'soundcloud.com' || host.endsWith('.soundcloud.com') || host === 'sndcdn.com' || host.endsWith('.sndcdn.com')) {
      headers.Referer = 'https://soundcloud.com/';
    }
  } catch (_) {}
  return headers;
}

function audioProxyHeadersFor(audioUrl, range) {
  const headers = { 'User-Agent': UA };
  try {
    const host = new URL(audioUrl).hostname.toLowerCase();
    if (host === 'nct.vn' || host.endsWith('.nct.vn') || host === 'nhaccuatui.com' || host.endsWith('.nhaccuatui.com')) {
      headers.Referer = 'https://www.nhaccuatui.com/';
    } else if (host === 'sndcdn.com' || host.endsWith('.sndcdn.com') || host === 'soundcloud.com' || host.endsWith('.soundcloud.com')) {
      headers.Referer = 'https://soundcloud.com/';
    }
    // Với googlevideo.com / youtube.com chỉ giữ User-Agent sạch, không gắn Referer lạ
  } catch (_) {}
  if (range) headers.Range = range;
  return headers;
}

function audioContentTypeForUrl(audioUrl, upstreamType) {
  let pathname = '';
  try {
    pathname = new URL(audioUrl).pathname.toLowerCase();
  } catch (_) {}
  if (/\.flac$/i.test(pathname)) return 'audio/flac';
  if (/\.mp3$/i.test(pathname)) return 'audio/mpeg';
  if (/\.(m4a|mp4)$/i.test(pathname)) return 'audio/mp4';
  if (/\.webm$/i.test(pathname)) return 'audio/webm';
  if (/\.(ogg|opus)$/i.test(pathname)) return 'audio/ogg';
  if (/\.wav$/i.test(pathname)) return 'audio/wav';
  return upstreamType || 'audio/mpeg';
}

async function fetchSafeRedirectUrl(targetUrl, buildHeaders, timeoutMs, maxRedirects = 5) {
  let currentUrl = targetUrl;
  for (let i = 0; i <= maxRedirects; i += 1) {
    if (!(await isSafePublicHostAndUrl(currentUrl))) {
      const err = new Error('BLOCKED_UNSAFE_REDIRECT_URL');
      err.code = 'SSRF_BLOCKED';
      err.statusCode = 403;
      throw err;
    }
    const headers = typeof buildHeaders === 'function' ? buildHeaders(currentUrl) : (buildHeaders || { 'User-Agent': UA });
    const resp = await fetchWithTimeout(currentUrl, { headers, redirect: 'manual' }, timeoutMs);
    if (resp.status >= 300 && resp.status < 400) {
      const loc = resp.headers.get('location');
      if (resp.body && typeof resp.body.cancel === 'function') {
        resp.body.cancel().catch(() => {});
      }
      if (!loc) return { resp, finalUrl: currentUrl };
      currentUrl = new URL(loc, currentUrl).toString();
      continue;
    }
    return { resp, finalUrl: currentUrl };
  }
  const err = new Error('TOO_MANY_REDIRECTS');
  err.code = 'TOO_MANY_REDIRECTS';
  throw err;
}

function resolveFfmpegBinary() {
  const custom = String(process.env.MINERADIO_FFMPEG_PATH || '').trim();
  if (custom && fs.existsSync(custom)) return custom;
  const exeName = process.platform === 'win32' ? 'ffmpeg.exe' : 'ffmpeg';
  const besideExec = path.join(path.dirname(process.execPath), exeName);
  if (fs.existsSync(besideExec)) return besideExec;
  const localBin = path.join(__dirname, 'bin', exeName);
  if (fs.existsSync(localBin)) return localBin;
  try {
    const staticBin = require('ffmpeg-static');
    if (staticBin && fs.existsSync(staticBin)) return staticBin;
  } catch (_) {}
  return 'ffmpeg';
}

function isHlsStreamRequest(audioUrl, protocolParam) {
  if (String(protocolParam || '').toLowerCase() === 'hls') return true;
  try {
    const u = new URL(audioUrl);
    return /\.m3u8(?:$|[?#])/i.test(u.pathname);
  } catch (_) {
    return /\.m3u8(?:$|[?#])/i.test(String(audioUrl || ''));
  }
}

const HLS_CACHE_MAX_BYTES = 48 * 1024 * 1024;
const HLS_CACHE_MAX_ENTRIES = 4;
const hlsAudioCache = new Map();
let hlsAudioCacheBytes = 0;
const hlsTranscodeInflight = new Map();

function getCachedHlsAudio(cacheKey) {
  if (!cacheKey || !hlsAudioCache.has(cacheKey)) return null;
  const entry = hlsAudioCache.get(cacheKey);
  hlsAudioCache.delete(cacheKey);
  hlsAudioCache.set(cacheKey, entry);
  return entry;
}

function setCachedHlsAudio(cacheKey, buffer) {
  if (!cacheKey || !Buffer.isBuffer(buffer) || buffer.length === 0 || buffer.length > HLS_CACHE_MAX_BYTES) {
    return;
  }
  if (hlsAudioCache.has(cacheKey)) {
    const prev = hlsAudioCache.get(cacheKey);
    hlsAudioCacheBytes -= prev.bytes;
    hlsAudioCache.delete(cacheKey);
  }
  while (
    hlsAudioCache.size >= HLS_CACHE_MAX_ENTRIES ||
    (hlsAudioCacheBytes + buffer.length > HLS_CACHE_MAX_BYTES && hlsAudioCache.size > 0)
  ) {
    const oldestKey = hlsAudioCache.keys().next().value;
    const oldest = hlsAudioCache.get(oldestKey);
    if (oldest) hlsAudioCacheBytes -= oldest.bytes;
    hlsAudioCache.delete(oldestKey);
  }
  hlsAudioCache.set(cacheKey, { buffer, bytes: buffer.length, createdAt: Date.now() });
  hlsAudioCacheBytes += buffer.length;
}

function sendAudioBuffer(res, buffer, contentType, rangeHeader) {
  const total = buffer.length;
  const baseHeaders = {
    'Content-Type': contentType || 'audio/mpeg',
    'Access-Control-Allow-Origin': '*',
    'Accept-Ranges': 'bytes',
    'Cache-Control': 'no-store',
  };
  if (!rangeHeader) {
    res.writeHead(200, Object.assign({}, baseHeaders, { 'Content-Length': String(total) }));
    res.end(buffer);
    return;
  }
  const m = String(rangeHeader).trim().match(/^bytes=(\d*)-(\d*)$/i);
  if (!m || (!m[1] && !m[2])) {
    res.writeHead(200, Object.assign({}, baseHeaders, { 'Content-Length': String(total) }));
    res.end(buffer);
    return;
  }
  let start = 0;
  let end = total - 1;
  if (m[1] === '') {
    const suffix = parseInt(m[2], 10);
    if (!Number.isFinite(suffix) || suffix <= 0 || total === 0) {
      res.writeHead(416, Object.assign({}, baseHeaders, { 'Content-Range': `bytes */${total}` }));
      res.end();
      return;
    }
    start = Math.max(0, total - suffix);
  } else {
    start = parseInt(m[1], 10);
    end = m[2] !== '' ? Math.min(total - 1, parseInt(m[2], 10)) : total - 1;
    if (!Number.isFinite(start) || start < 0 || start >= total || !Number.isFinite(end) || end < start) {
      res.writeHead(416, Object.assign({}, baseHeaders, { 'Content-Range': `bytes */${total}` }));
      res.end();
      return;
    }
  }
  const slice = buffer.subarray(start, end + 1);
  res.writeHead(206, Object.assign({}, baseHeaders, {
    'Content-Length': String(slice.length),
    'Content-Range': `bytes ${start}-${end}/${total}`,
  }));
  res.end(slice);
}

const hlsProxySessions = new Map();
let hlsSafeProxyServer = null;
let hlsSafeProxyListenPromise = null;

const MAX_HLS_MANIFEST_BYTES = 2 * 1024 * 1024;

async function readBoundedTextResponse(resp, maxBytes = MAX_HLS_MANIFEST_BYTES) {
  if (!resp) return '';
  if (!resp.body || typeof resp.body.getReader !== 'function') {
    const text = await resp.text();
    if (Buffer.byteLength(text, 'utf8') > maxBytes) {
      throw new Error('HLS_MANIFEST_TOO_LARGE');
    }
    return text;
  }
  const reader = resp.body.getReader();
  const chunks = [];
  let total = 0;
  let cancelled = false;
  const cancelOnce = () => {
    if (cancelled) return;
    cancelled = true;
    try { return Promise.resolve(reader.cancel()).catch(() => {}); } catch (_) {}
  };
  try {
    while (true) {
      const { done, value } = await readStreamChunkWithTimeout(reader, AUDIO_CHUNK_TIMEOUT_MS);
      if (done) break;
      const buf = Buffer.from(value);
      total += buf.length;
      if (total > maxBytes) {
        await cancelOnce();
        throw new Error('HLS_MANIFEST_TOO_LARGE');
      }
      chunks.push(buf);
    }
  } catch (err) {
    await cancelOnce();
    throw err;
  }
  return Buffer.concat(chunks, total).toString('utf8');
}

function isHlsManifestResponse(targetUrl, contentType, bodyText) {
  const ct = String(contentType || '').toLowerCase();
  if (ct.includes('mpegurl') || ct.includes('x-mpegurl')) return true;
  try {
    if (/\.m3u8(?:$|[?#])/i.test(new URL(targetUrl).pathname)) return true;
  } catch (_) {}
  return typeof bodyText === 'string' && /^\s*#EXTM3U\b/m.test(bodyText);
}

function rewriteHlsManifestForProxy(manifestText, baseUrl, proxyOrigin, token) {
  const rewriteUri = (rawUri) => {
    const resolved = new URL(rawUri, baseUrl).toString();
    if (!isSafePublicHttpUrl(resolved)) {
      const err = new Error('BLOCKED_UNSAFE_HLS_MANIFEST_URI');
      err.code = 'SSRF_BLOCKED';
      err.statusCode = 403;
      throw err;
    }
    return `${proxyOrigin}/hls?token=${encodeURIComponent(token)}&u=${encodeURIComponent(resolved)}`;
  };

  const outLines = [];
  for (const rawLine of String(manifestText || '').split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed) {
      outLines.push(rawLine);
      continue;
    }
    if (!trimmed.startsWith('#')) {
      outLines.push(rewriteUri(trimmed));
      continue;
    }
    if (/^#EXT-X-(?:KEY|MAP|MEDIA|I-FRAME-STREAM-INF|SESSION-KEY|PART|PRELOAD-HINT|RENDITION-REPORT)\b/i.test(trimmed)) {
      const rewritten = trimmed.replace(/URI="([^"]+)"/gi, (_m, uriVal) => `URI="${rewriteUri(uriVal.trim())}"`);
      outLines.push(rewritten);
      continue;
    }
    outLines.push(rawLine);
  }
  return outLines.join('\n');
}

function ensureHlsSafeProxyServer() {
  if (hlsSafeProxyListenPromise) return hlsSafeProxyListenPromise;
  hlsSafeProxyListenPromise = new Promise((resolve, reject) => {
    const proxy = http.createServer(async (pReq, pRes) => {
      try {
        const parsed = new URL(pReq.url || '/', 'http://127.0.0.1');
        if (parsed.pathname !== '/hls') {
          pRes.writeHead(404);
          pRes.end('Not Found');
          return;
        }
        const token = String(parsed.searchParams.get('token') || '');
        const targetUrl = String(parsed.searchParams.get('u') || '');
        const session = token && hlsProxySessions.get(token);
        if (!session || !targetUrl) {
          pRes.writeHead(403);
          pRes.end('Forbidden');
          return;
        }
        const { resp, finalUrl } = await fetchSafeRedirectUrl(
          targetUrl,
          (u) => audioProxyHeadersFor(u, ''),
          12000
        );
        if (!resp.ok) {
          if (resp.body && typeof resp.body.cancel === 'function') {
            resp.body.cancel().catch(() => {});
          }
          pRes.writeHead(resp.status || 502);
          pRes.end('Upstream error');
          return;
        }
        const ct = String(resp.headers.get('content-type') || '');
        const sendRewrittenManifest = async (text) => {
          await validateHlsManifestSafety(finalUrl, text);
          const addr = proxy.address();
          const proxyOrigin = `http://127.0.0.1:${addr && addr.port}`;
          const rewritten = rewriteHlsManifestForProxy(text, finalUrl, proxyOrigin, token);
          pRes.writeHead(200, { 'Content-Type': 'application/vnd.apple.mpegurl', 'Cache-Control': 'no-store' });
          pRes.end(rewritten);
        };
        if (isHlsManifestResponse(finalUrl, ct, '')) {
          const text = await readBoundedTextResponse(resp, MAX_HLS_MANIFEST_BYTES);
          await sendRewrittenManifest(text);
          return;
        }
        if (!resp.body) {
          pRes.writeHead(200, {
            'Content-Type': ct || 'application/octet-stream',
            'Cache-Control': 'no-store',
          });
          pRes.end();
          return;
        }
        const reader = resp.body.getReader();
        let aborted = false;
        pRes.once('close', () => {
          aborted = true;
          try { Promise.resolve(reader.cancel()).catch(() => {}); } catch (_) {}
        });
        const firstChunk = await readStreamChunkWithTimeout(reader, AUDIO_CHUNK_TIMEOUT_MS);
        if (aborted) return;
        if (firstChunk.done) {
          pRes.writeHead(200, {
            'Content-Type': ct || 'application/octet-stream',
            'Cache-Control': 'no-store',
          });
          pRes.end();
          return;
        }
        const firstBuf = Buffer.from(firstChunk.value);
        const headText = firstBuf.subarray(0, 512).toString('utf8');
        if (isHlsManifestResponse(finalUrl, ct, headText)) {
          const manifestChunks = [firstBuf];
          let manifestBytes = firstBuf.length;
          const MAX_HLS_MANIFEST_BYTES = 2 * 1024 * 1024;
          while (!aborted) {
            const nextChunk = await readStreamChunkWithTimeout(reader, AUDIO_CHUNK_TIMEOUT_MS);
            if (nextChunk.done) break;
            const buf = Buffer.from(nextChunk.value);
            manifestBytes += buf.length;
            if (manifestBytes > MAX_HLS_MANIFEST_BYTES) {
              throw new Error('HLS_MANIFEST_TOO_LARGE');
            }
            manifestChunks.push(buf);
          }
          if (aborted) return;
          const fullText = Buffer.concat(manifestChunks, manifestBytes).toString('utf8');
          await sendRewrittenManifest(fullText);
          return;
        }
        pRes.writeHead(200, {
          'Content-Type': ct || 'application/octet-stream',
          'Cache-Control': 'no-store',
        });
        if (!pRes.writableEnded) pRes.write(firstBuf);
        while (!aborted) {
          const chunk = await readStreamChunkWithTimeout(reader, AUDIO_CHUNK_TIMEOUT_MS);
          if (chunk.done) break;
          if (!pRes.writableEnded) pRes.write(chunk.value);
        }
        if (!aborted && !pRes.writableEnded) pRes.end();
      } catch (err) {
        const token = (() => {
          try { return String(new URL(pReq.url || '/', 'http://127.0.0.1').searchParams.get('token') || ''); } catch (_) { return ''; }
        })();
        const session = token && hlsProxySessions.get(token);
        if (err && err.code === 'SSRF_BLOCKED' && session) {
          session.blockedError = err;
        }
        if (!pRes.headersSent) {
          pRes.writeHead(err && err.code === 'SSRF_BLOCKED' ? 403 : 502);
          pRes.end(err && err.message ? err.message : 'Proxy error');
        } else if (!pRes.writableEnded) {
          try { pRes.destroy(); } catch (_) {}
        }
      }
    });
    proxy.unref();
    proxy.once('error', (err) => {
      hlsSafeProxyListenPromise = null;
      reject(err);
    });
    proxy.listen(0, '127.0.0.1', () => {
      hlsSafeProxyServer = proxy;
      const addr = proxy.address();
      resolve(`http://127.0.0.1:${addr.port}`);
    });
  });
  return hlsSafeProxyListenPromise;
}

function buildHlsFfmpegArgs(manifestUrl) {
  return [
    '-hide_banner',
    '-loglevel', 'error',
    '-protocol_whitelist', 'http,tcp',
    '-rw_timeout', '15000000',
    '-reconnect', '1',
    '-reconnect_streamed', '1',
    '-reconnect_delay_max', '2',
    '-i', manifestUrl,
    '-vn',
    '-c:a', 'libmp3lame',
    '-b:a', '192k',
    '-f', 'mp3',
    'pipe:1',
  ];
}

async function validateHlsManifestSafety(audioUrl, preloadedManifestText = null) {
  let finalUrl = audioUrl;
  let manifestText = preloadedManifestText;
  if (typeof manifestText !== 'string') {
    const fetched = await fetchSafeRedirectUrl(
      audioUrl,
      (u) => audioProxyHeadersFor(u, ''),
      10000
    );
    finalUrl = fetched.finalUrl;
    if (!fetched.resp.ok) {
      if (fetched.resp.body && typeof fetched.resp.body.cancel === 'function') {
        fetched.resp.body.cancel().catch(() => {});
      }
      const err = new Error(`HLS_MANIFEST_HTTP_${fetched.resp.status}`);
      err.code = 'HLS_MANIFEST_FETCH_FAILED';
      throw err;
    }
    manifestText = await readBoundedTextResponse(fetched.resp, MAX_HLS_MANIFEST_BYTES);
  }
  const lines = manifestText.split(/\r?\n/);
  const candidateUris = [];
  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) continue;
    if (!line.startsWith('#')) {
      candidateUris.push(line);
      continue;
    }
    if (/^#EXT-X-(?:KEY|MAP|MEDIA|I-FRAME-STREAM-INF|SESSION-KEY|PART|PRELOAD-HINT|RENDITION-REPORT)\b/i.test(line)) {
      const uriRegex = /URI="([^"]+)"/gi;
      let m;
      while ((m = uriRegex.exec(line)) !== null) {
        if (m[1]) candidateUris.push(m[1].trim());
      }
    }
  }

  const perManifestHostSafety = new Map();
  for (const rawUri of candidateUris) {
    let resolvedUri;
    try {
      resolvedUri = new URL(rawUri, finalUrl).toString();
    } catch (_) {
      const err = new Error('BLOCKED_UNSAFE_HLS_MANIFEST_URI');
      err.code = 'SSRF_BLOCKED';
      err.statusCode = 403;
      throw err;
    }
    if (!isSafePublicHttpUrl(resolvedUri)) {
      const err = new Error('BLOCKED_UNSAFE_HLS_MANIFEST_URI');
      err.code = 'SSRF_BLOCKED';
      err.statusCode = 403;
      throw err;
    }
    const host = new URL(resolvedUri).hostname.toLowerCase().replace(/^\[|\]$/g, '').replace(/\.+$/, '');
    let hostSafe = perManifestHostSafety.get(host);
    if (hostSafe === undefined) {
      hostSafe = await isSafePublicHostAndUrl(resolvedUri);
      perManifestHostSafety.set(host, hostSafe);
    }
    if (!hostSafe) {
      const err = new Error('BLOCKED_UNSAFE_HLS_MANIFEST_URI');
      err.code = 'SSRF_BLOCKED';
      err.statusCode = 403;
      throw err;
    }
  }

  return { finalUrl, manifestText };
}

async function createHlsProxySessionUrl(finalManifestUrl) {
  const proxyOrigin = await ensureHlsSafeProxyServer();
  const token = crypto.randomBytes(16).toString('hex');
  const session = { rootUrl: finalManifestUrl, blockedError: null, createdAt: Date.now() };
  hlsProxySessions.set(token, session);
  return {
    token,
    session,
    localManifestUrl: `${proxyOrigin}/hls?token=${encodeURIComponent(token)}&u=${encodeURIComponent(finalManifestUrl)}`,
  };
}

function transcodeHlsToBuffer(finalManifestUrl, cacheKey) {
  const inflightKey = cacheKey || finalManifestUrl;
  if (hlsTranscodeInflight.has(inflightKey)) {
    return hlsTranscodeInflight.get(inflightKey);
  }
  const promise = (async () => {
    const { token, session, localManifestUrl } = await createHlsProxySessionUrl(finalManifestUrl);
    return new Promise((resolve, reject) => {
      const ffmpegBin = resolveFfmpegBinary();
      const proc = spawn(ffmpegBin, buildHlsFfmpegArgs(localManifestUrl), { stdio: ['ignore', 'pipe', 'pipe'] });
      const chunks = [];
      let totalBytes = 0;
      let stderrTail = '';
      let settled = false;
      let startupTimer = null;
      let idleTimer = null;

      const cleanup = (killProcess) => {
        hlsProxySessions.delete(token);
        if (startupTimer) {
          clearTimeout(startupTimer);
          startupTimer = null;
        }
        if (idleTimer) {
          clearTimeout(idleTimer);
          idleTimer = null;
        }
        if (killProcess) {
          try {
            if (!proc.killed) proc.kill('SIGKILL');
          } catch (_) {}
        }
      };

      const fail = (err, killProcess = true) => {
        if (settled) return;
        settled = true;
        cleanup(killProcess);
        reject(session.blockedError || err);
      };

      const resetIdleTimer = () => {
        if (idleTimer) clearTimeout(idleTimer);
        idleTimer = setTimeout(() => {
          fail(new Error('HLS transcode idle timeout'), true);
        }, HLS_IDLE_TIMEOUT_MS);
      };

      startupTimer = setTimeout(() => {
        if (totalBytes === 0) {
          fail(new Error('HLS stream startup timeout'), true);
        }
      }, HLS_STARTUP_TIMEOUT_MS);

      proc.stderr.on('data', (chunk) => {
        stderrTail = (stderrTail + chunk.toString('utf8')).slice(-2048);
      });

      proc.stdout.on('data', (chunk) => {
        if (settled) return;
        if (startupTimer) {
          clearTimeout(startupTimer);
          startupTimer = null;
        }
        resetIdleTimer();
        if (totalBytes + chunk.length > HLS_CACHE_MAX_BYTES) {
          fail(new Error('HLS buffer limit exceeded'), true);
          return;
        }
        chunks.push(chunk);
        totalBytes += chunk.length;
      });

      proc.on('error', (err) => {
        fail(err, true);
      });

      proc.on('close', (code) => {
        cleanup(false);
        if (settled) return;
        settled = true;
        if (session.blockedError) {
          reject(session.blockedError);
          return;
        }
        if (code === 0 && totalBytes > 0) {
          const buffer = Buffer.concat(chunks, totalBytes);
          setCachedHlsAudio(inflightKey, buffer);
          resolve(buffer);
        } else {
          reject(new Error(stderrTail || 'HLS transcode failed'));
        }
      });
    });
  })().finally(() => {
    hlsTranscodeInflight.delete(inflightKey);
  });

  hlsTranscodeInflight.set(inflightKey, promise);
  return promise;
}

async function streamHlsViaFfmpeg(audioUrl, req, res) {
  const cached = getCachedHlsAudio(audioUrl);
  if (cached) {
    sendAudioBuffer(res, cached.buffer, 'audio/mpeg', req.headers.range);
    return;
  }

  const rangeHeader = String(req.headers.range || '');
  const rangeMatch = rangeHeader.trim().match(/^bytes=(\d+)-/i);
  const rangeStart = rangeMatch ? parseInt(rangeMatch[1], 10) : 0;
  const isSeekOrSuffixRange = rangeStart > 0 || /^bytes=-\d+$/i.test(rangeHeader.trim());

  if (isSeekOrSuffixRange && hlsTranscodeInflight.has(audioUrl)) {
    const buffer = await hlsTranscodeInflight.get(audioUrl);
    if (!res.writableEnded && !req.destroyed) {
      sendAudioBuffer(res, buffer, 'audio/mpeg', rangeHeader);
    }
    return;
  }

  const { finalUrl: finalManifestUrl } = await validateHlsManifestSafety(audioUrl);
  if (res.writableEnded || req.destroyed) return;

  if (isSeekOrSuffixRange) {
    const buffer = await transcodeHlsToBuffer(finalManifestUrl, audioUrl);
    if (!res.writableEnded && !req.destroyed) {
      sendAudioBuffer(res, buffer, 'audio/mpeg', rangeHeader);
    }
    return;
  }

  const { token, session, localManifestUrl } = await createHlsProxySessionUrl(finalManifestUrl);
  const ffmpegBin = resolveFfmpegBinary();
  const args = buildHlsFfmpegArgs(localManifestUrl);

  const proc = spawn(ffmpegBin, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  let cleanedUp = false;
  let abortedByClient = false;
  let startedStreaming = false;
  let stderrTail = '';
  let startupTimer = null;
  let idleTimer = null;
  let cacheChunks = [];
  let cacheTotalBytes = 0;
  let cacheOverflow = false;
  let stdoutEnded = false;
  let exitCode = null;

  const maybeFinalizeCache = () => {
    if (
      stdoutEnded &&
      exitCode === 0 &&
      !abortedByClient &&
      !cacheOverflow &&
      cacheTotalBytes > 0
    ) {
      const buffer = Buffer.concat(cacheChunks, cacheTotalBytes);
      setCachedHlsAudio(audioUrl, buffer);
    }
  };

  const killProc = (fromClientClose = false) => {
    if (fromClientClose) abortedByClient = true;
    if (cleanedUp) return;
    cleanedUp = true;
    hlsProxySessions.delete(token);
    if (startupTimer) {
      clearTimeout(startupTimer);
      startupTimer = null;
    }
    if (idleTimer) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
    try {
      if (!proc.killed) proc.kill('SIGKILL');
    } catch (_) {}
  };

  const resetIdleTimer = () => {
    if (idleTimer) clearTimeout(idleTimer);
    idleTimer = setTimeout(() => {
      killProc(true);
      if (!res.writableEnded) {
        try { res.destroy(); } catch (_) {}
      }
    }, HLS_IDLE_TIMEOUT_MS);
  };

  startupTimer = setTimeout(() => {
    if (!startedStreaming) {
      killProc(true);
      if (!res.headersSent) {
        res.writeHead(504, { 'Cache-Control': 'no-store' });
        res.end('HLS stream startup timeout');
      } else if (!res.writableEnded) {
        try { res.destroy(); } catch (_) {}
      }
    }
  }, HLS_STARTUP_TIMEOUT_MS);

  const onClientClose = () => killProc(true);
  res.once('close', onClientClose);
  req.once('close', onClientClose);

  proc.stderr.on('data', (chunk) => {
    stderrTail = (stderrTail + chunk.toString('utf8')).slice(-2048);
  });

  proc.stdout.on('data', (chunk) => {
    if (cleanedUp) return;
    if (!startedStreaming) {
      startedStreaming = true;
      if (startupTimer) {
        clearTimeout(startupTimer);
        startupTimer = null;
      }
      if (!res.headersSent) {
        res.writeHead(200, {
          'Content-Type': 'audio/mpeg',
          'Access-Control-Allow-Origin': '*',
          'Accept-Ranges': 'bytes',
          'Cache-Control': 'no-store',
        });
      }
    }
    resetIdleTimer();
    if (!cacheOverflow) {
      if (cacheTotalBytes + chunk.length <= HLS_CACHE_MAX_BYTES) {
        cacheChunks.push(chunk);
        cacheTotalBytes += chunk.length;
      } else {
        cacheOverflow = true;
        cacheChunks = [];
      }
    }
    if (!res.writableEnded) {
      const ok = res.write(chunk);
      if (!ok) {
        proc.stdout.pause();
        res.once('drain', () => {
          if (!cleanedUp) proc.stdout.resume();
        });
      }
    }
  });

  proc.stdout.on('end', () => {
    stdoutEnded = true;
    hlsProxySessions.delete(token);
    res.removeListener('close', onClientClose);
    req.removeListener('close', onClientClose);
    if (idleTimer) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
    maybeFinalizeCache();
    if (!res.headersSent) {
      if (session.blockedError) {
        res.writeHead(403, { 'Cache-Control': 'no-store', 'Access-Control-Allow-Origin': '*' });
        res.end(session.blockedError.message || 'BLOCKED_UNSAFE_HLS_MANIFEST_URI');
        return;
      }
      res.writeHead(502, { 'Cache-Control': 'no-store' });
      res.end(stderrTail || 'HLS stream returned no audio');
      return;
    }
    if (!res.writableEnded) res.end();
  });

  proc.on('error', (err) => {
    killProc(true);
    res.removeListener('close', onClientClose);
    req.removeListener('close', onClientClose);
    console.error('[AudioHLS] ffmpeg error:', err.message);
    if (!res.headersSent) {
      res.writeHead(502, { 'Cache-Control': 'no-store' });
      res.end('HLS ffmpeg unavailable');
    } else if (!res.writableEnded) {
      try { res.destroy(); } catch (_) {}
    }
  });

  proc.on('exit', (code) => {
    exitCode = code;
    hlsProxySessions.delete(token);
    if (startupTimer) {
      clearTimeout(startupTimer);
      startupTimer = null;
    }
    if (idleTimer) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
    maybeFinalizeCache();
    if (code && code !== 0 && !startedStreaming && !res.headersSent) {
      if (session.blockedError) {
        res.writeHead(403, { 'Cache-Control': 'no-store', 'Access-Control-Allow-Origin': '*' });
        res.end(session.blockedError.message || 'BLOCKED_UNSAFE_HLS_MANIFEST_URI');
        return;
      }
      res.writeHead(502, { 'Cache-Control': 'no-store' });
      res.end(stderrTail || 'HLS transcode failed');
    }
  });
}

// ---------- Bộ nhớ đệm Beatmap ----------
function beatCacheRootInfo() {
  const dir = path.resolve(BEATMAP_CACHE_DIR);
  const root = path.parse(dir).root;
  const drive = root ? root.replace(/[\\\/]+$/, '').toUpperCase() : '';
  const allowed = !!root && !/^C:$/i.test(drive);
  const available = allowed && fs.existsSync(root);
  return { dir, root, drive, allowed, available };
}

function ensureBeatMapCacheDir() {
  const info = beatCacheRootInfo();
  if (!info.allowed) {
    const err = new Error('BEAT_CACHE_ON_C_DRIVE_DISABLED');
    err.code = 'BEAT_CACHE_ON_C_DRIVE_DISABLED';
    err.info = info;
    throw err;
  }
  if (!info.available) {
    const err = new Error('BEAT_CACHE_DRIVE_UNAVAILABLE');
    err.code = 'BEAT_CACHE_DRIVE_UNAVAILABLE';
    err.info = info;
    throw err;
  }
  fs.mkdirSync(info.dir, { recursive: true });
  return info.dir;
}

function safeBeatMapCacheFile(key) {
  const raw = String(key || '').trim();
  if (!raw || raw.length > 240) return null;
  const hash = crypto.createHash('sha1').update(raw).digest('hex');
  const label = raw.replace(/[^a-z0-9_.-]+/gi, '_').replace(/^_+|_+$/g, '').slice(0, 48) || 'beatmap';
  return path.join(ensureBeatMapCacheDir(), `${label}-${hash}.json`);
}

function compactBeatMapCachePayload(body) {
  const key = String((body && body.key) || '').trim();
  const map = body && body.map;
  if (!key || !map || typeof map !== 'object') return null;
  return {
    v: 1,
    key,
    savedAt: Date.now(),
    meta: {
      provider: String((body && body.provider) || '').slice(0, 32),
      title: String((body && body.title) || '').slice(0, 160),
      artist: String((body && body.artist) || '').slice(0, 160),
      mode: String((body && body.mode) || 'mr').slice(0, 32),
    },
    map,
  };
}

function readBeatMapCache(key) {
  const file = safeBeatMapCacheFile(key);
  if (!file || !fs.existsSync(file)) return null;
  const raw = JSON.parse(fs.readFileSync(file, 'utf8'));
  return raw && raw.map ? raw : null;
}

function writeBeatMapCache(body) {
  const payload = compactBeatMapCachePayload(body);
  if (!payload) return { ok: false, error: 'INVALID_BEATMAP_CACHE_PAYLOAD' };
  const file = safeBeatMapCacheFile(payload.key);
  if (!file) return { ok: false, error: 'INVALID_BEATMAP_CACHE_KEY' };
  const tmp = file + '.tmp';
  fs.writeFileSync(tmp, JSON.stringify(payload));
  fs.renameSync(tmp, file);
  return { ok: true, key: payload.key, savedAt: payload.savedAt, dir: path.dirname(file) };
}

// ---------- Chuẩn hóa bài hát & tiện ích trộn nguồn ----------
function normalizeTrackWithProvider(raw, defaultProvider) {
  if (!raw || typeof raw !== 'object') return null;
  const provider = String(raw.provider || raw.source || defaultProvider || '').toLowerCase();
  const base = registry.normalizeTrack(raw, provider);
  if (!base || !base.id) return null;
  return Object.assign({}, raw, base, {
    provider: base.provider || provider,
    source: base.source || provider,
    type: raw.type || 'song',
  });
}

function interleaveUniqueTracks(lists, limit) {
  const queues = (lists || []).map((arr) => (Array.isArray(arr) ? arr.slice() : []));
  const out = [];
  const seen = new Set();
  while (out.length < limit) {
    let pushed = false;
    for (const q of queues) {
      while (q.length) {
        const item = q.shift();
        if (!item || !item.id) continue;
        const key = `${item.provider || item.source || ''}:${item.id}`;
        if (seen.has(key)) continue;
        seen.add(key);
        out.push(item);
        pushed = true;
        break;
      }
      if (out.length >= limit) break;
    }
    if (!pushed) break;
  }
  return out;
}

function interleaveUniquePlaylists(lists, limit) {
  const queues = (lists || []).map((arr) => (Array.isArray(arr) ? arr.slice() : []));
  const out = [];
  const seen = new Set();
  while (out.length < limit) {
    let pushed = false;
    for (const q of queues) {
      while (q.length) {
        const pl = q.shift();
        if (!pl || !pl.id || !pl.name) continue;
        const key = `${pl.provider || 'unknown'}:${pl.id}`;
        if (seen.has(key)) continue;
        seen.add(key);
        out.push(pl);
        pushed = true;
        break;
      }
      if (out.length >= limit) break;
    }
    if (!pushed) break;
  }
  return out;
}

function parseProviderPrefixedId(rawId, explicitProvider) {
  const raw = String(rawId || '').trim();
  const explicit = String(explicitProvider || '').trim().toLowerCase();
  const match = raw.match(/^(ytmusic|soundcloud|audius|deezer|jiosaavn|radio|nct|spotify):(.+)$/i);
  if (match) {
    return {
      provider: explicit || match[1].toLowerCase(),
      id: match[2].trim(),
    };
  }
  return {
    provider: explicit,
    id: raw,
  };
}

function formatLyricContract(result) {
  const r = result && typeof result === 'object' ? result : {};
  const lrc = String(r.lrc || '').trim();
  const plainLyrics = String(r.plainLyrics || '').trim();
  return {
    lyric: lrc || plainLyrics || '',
    lrc,
    tlyric: String(r.tlyric || ''),
    klyric: '',
    plainLyrics,
    synced: Boolean(r.synced),
    source: String(r.source || 'none') || 'none',
  };
}

function sliceItems(items, offset, limit) {
  const arr = Array.isArray(items) ? items : [];
  const total = arr.length;
  const safeOffset = Math.max(0, Number(offset) || 0);
  const safeLimit = limit > 0 ? Math.max(1, Number(limit)) : total;
  const sliced = arr.slice(safeOffset, safeOffset + safeLimit);
  return {
    items: sliced,
    total,
    offset: safeOffset,
    limit: safeLimit,
    nextOffset: safeOffset + sliced.length,
    hasMore: safeOffset + sliced.length < total,
  };
}

// ---------- Trang chủ Khám phá (không cần đăng nhập) ----------
let discoverHomeCache = { data: null, expiresAt: 0 };

async function handleDiscoverHome() {
  const now = Date.now();
  if (discoverHomeCache.data && now < discoverHomeCache.expiresAt) {
    return Object.assign({}, discoverHomeCache.data, { cached: true });
  }

  const [
    ytRes,
    nctChartsRes,
    nctTopRes,
    scRes,
    podcastRes,
    audiusRes,
    deezerRes,
    jiosaavnRes,
    radioRes,
  ] = await Promise.allSettled([
    promiseWithTimeout(ytmusic.getYtMusicHome({ limit: 24 }), 12000, 'YTMUSIC_HOME_TIMEOUT'),
    promiseWithTimeout(nct.getNctCharts(), 9000, 'NCT_CHARTS_TIMEOUT'),
    promiseWithTimeout(nct.getNctTop100(), 9000, 'NCT_TOP100_TIMEOUT'),
    promiseWithTimeout(soundcloud.getSoundCloudCharts({ limit: 20 }), 10000, 'SOUNDCLOUD_CHARTS_TIMEOUT'),
    promiseWithTimeout(ytmusic.getYtMusicHotPodcasts(8), 10000, 'YTMUSIC_PODCAST_TIMEOUT'),
    promiseWithTimeout(audius.getAudiusCharts(16), 7500, 'AUDIUS_CHARTS_TIMEOUT'),
    promiseWithTimeout(deezer.getDeezerCharts(16), 7500, 'DEEZER_CHARTS_TIMEOUT'),
    promiseWithTimeout(jiosaavn.getJioSaavnCharts(16), 7500, 'JIOSAAVN_CHARTS_TIMEOUT'),
    promiseWithTimeout(radiobrowser.getTopRadioStations({ limit: 16 }), 7500, 'RADIO_TOP_TIMEOUT'),
  ]);

  const ytData = ytRes.status === 'fulfilled' && ytRes.value ? ytRes.value : { dailySongs: [], playlists: [], charts: [] };
  const nctCharts = nctChartsRes.status === 'fulfilled' && Array.isArray(nctChartsRes.value) ? nctChartsRes.value : [];
  const nctTopGroups = nctTopRes.status === 'fulfilled' && Array.isArray(nctTopRes.value) ? nctTopRes.value : [];
  const scData = scRes.status === 'fulfilled' && scRes.value ? scRes.value : { songs: [], playlists: [] };
  const podcasts = podcastRes.status === 'fulfilled' && podcastRes.value && Array.isArray(podcastRes.value.items)
    ? podcastRes.value.items
    : [];
  const audiusData = audiusRes.status === 'fulfilled' && audiusRes.value ? audiusRes.value : { songs: [], playlists: [] };
  const deezerData = deezerRes.status === 'fulfilled' && deezerRes.value ? deezerRes.value : { songs: [], playlists: [] };
  const jiosaavnData = jiosaavnRes.status === 'fulfilled' && jiosaavnRes.value ? jiosaavnRes.value : { songs: [], playlists: [] };
  const radioData = radioRes.status === 'fulfilled' && radioRes.value ? radioRes.value : { stations: [] };

  // Lấy bài hát từ BXH NhacCuaTui hàng đầu để gộp vào danh sách phát hằng ngày
  let nctSongs = [];
  if (nctCharts.length > 0) {
    const chartKeys = nctCharts.slice(0, 2).map((c) => c && (c.key || c.id)).filter(Boolean);
    const chartDetails = await Promise.allSettled(
      chartKeys.map((k) => promiseWithTimeout(nct.getNctChartDetail(k), 7000, 'NCT_CHART_DETAIL_TIMEOUT'))
    );
    for (const r of chartDetails) {
      if (r.status === 'fulfilled' && r.value && Array.isArray(r.value.tracks)) {
        nctSongs.push(...r.value.tracks);
      }
    }
  }

  const ytTracks = []
    .concat(ytData.dailySongs || [], ytData.charts || [])
    .map((t) => normalizeTrackWithProvider(t, 'ytmusic'))
    .filter(Boolean);
  const nctTracks = nctSongs
    .map((t) => normalizeTrackWithProvider(t, 'nct'))
    .filter(Boolean);
  const scTracks = (scData.songs || [])
    .map((t) => normalizeTrackWithProvider(t, 'soundcloud'))
    .filter(Boolean);
  const audiusTracks = (audiusData.songs || audiusData.tracks || [])
    .map((t) => normalizeTrackWithProvider(t, 'audius'))
    .filter(Boolean);
  const deezerTracks = (deezerData.songs || deezerData.tracks || [])
    .map((t) => normalizeTrackWithProvider(t, 'deezer'))
    .filter(Boolean);
  const jiosaavnTracks = (jiosaavnData.songs || jiosaavnData.tracks || [])
    .map((t) => normalizeTrackWithProvider(t, 'jiosaavn'))
    .filter(Boolean);
  const radioStations = (radioData.stations || radioData.songs || [])
    .map((s) => Object.assign({}, normalizeTrackWithProvider(s, 'radio') || {}, {
      isLiveStream: true,
      country: (s && s.country) || '',
      countryCode: (s && s.countryCode) || '',
      bitrate: Number((s && s.bitrate) || 0),
      codec: (s && s.codec) || '',
      tags: Array.isArray(s && s.tags) ? s.tags : [],
    }))
    .filter((s) => s && s.id);

  const coreDailySongs = interleaveUniqueTracks([ytTracks, nctTracks, scTracks], 24);
  const dailySongs = interleaveUniqueTracks([
    coreDailySongs,
    audiusTracks,
    deezerTracks,
    jiosaavnTracks,
  ], 48);

  const ytPlaylists = (ytData.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'ytmusic', source: 'ytmusic' }));
  const nctTopPlaylists = nctTopGroups.flatMap((g) => (Array.isArray(g && g.playlists) ? g.playlists : []));
  const nctChartPlaylists = nctCharts.map((c) => ({
    id: String(c.key || c.id || ''),
    key: String(c.key || c.id || ''),
    provider: 'nct',
    source: 'nct',
    type: 'playlist',
    name: String(c.title || c.name || ''),
    cover: String(c.cover || c.image || ''),
    creator: 'NhacCuaTui',
  })).filter((p) => p.id && p.name);
  const scPlaylists = (scData.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'soundcloud', source: 'soundcloud' }));
  const audiusPlaylists = (audiusData.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'audius', source: 'audius' }));
  const deezerPlaylists = (deezerData.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'deezer', source: 'deezer' }));
  const jiosaavnPlaylists = (jiosaavnData.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'jiosaavn', source: 'jiosaavn' }));

  const playlists = interleaveUniquePlaylists([
    ytPlaylists,
    nctTopPlaylists.concat(nctChartPlaylists),
    scPlaylists,
    deezerPlaylists,
    audiusPlaylists,
    jiosaavnPlaylists,
  ], 24);

  const payload = {
    loggedIn: true,
    guestReady: true,
    mode: 'live',
    dailySongs,
    dailySongTotal: dailySongs.length,
    dailySongsComplete: true,
    playlists,
    podcasts,
    radioStations,
    charts: {
      ytmusic: (ytData.charts || []).slice(0, 20),
      nct: nctCharts,
      soundcloud: (scData.songs || []).slice(0, 20),
      audius: audiusTracks.slice(0, 20),
      deezer: deezerTracks.slice(0, 20),
      jiosaavn: jiosaavnTracks.slice(0, 20),
      radio: radioStations.slice(0, 16),
    },
    updatedAt: Date.now(),
  };

  if (dailySongs.length > 0) {
    discoverHomeCache = { data: payload, expiresAt: Date.now() + DISCOVER_HOME_CACHE_TTL_MS };
  }
  return payload;
}

// ---------- Tìm kiếm đa nền tảng ----------
async function handleUnifiedSearch(keywords, provider, limit, offset) {
  const q = String(keywords || '').trim();
  const prov = String(provider || 'all').trim().toLowerCase() || 'all';
  const safeLimit = Math.max(1, Math.min(50, Number(limit) || 20));
  const safeOffset = Math.max(0, Number(offset) || 0);

  if (!q) {
    return { provider: prov, songs: [], offset: safeOffset, limit: safeLimit, nextOffset: safeOffset, hasMore: false };
  }

  if (prov === 'ytmusic') {
    const res = await ytmusic.searchYtMusic(q, { type: 'song', limit: safeLimit, offset: safeOffset });
    const songs = (res.songs || []).map((t) => normalizeTrackWithProvider(t, 'ytmusic')).filter(Boolean);
    return {
      provider: 'ytmusic',
      songs,
      playlists: res.playlists || [],
      offset: safeOffset,
      limit: safeLimit,
      nextOffset: safeOffset + songs.length,
      hasMore: Boolean(res.hasMore),
    };
  }

  if (prov === 'soundcloud') {
    const res = await soundcloud.searchSoundCloud(q, safeLimit, safeOffset);
    const songs = (res.songs || []).map((t) => normalizeTrackWithProvider(t, 'soundcloud')).filter(Boolean);
    return {
      provider: 'soundcloud',
      songs,
      total: Number(res.total || songs.length),
      offset: safeOffset,
      limit: safeLimit,
      nextOffset: safeOffset + songs.length,
      hasMore: Boolean(res.hasMore),
    };
  }

  if (prov === 'audius') {
    const res = await audius.searchAudius(q, safeLimit);
    const songs = (res.songs || []).map((t) => normalizeTrackWithProvider(t, 'audius')).filter(Boolean);
    return {
      provider: 'audius',
      songs,
      total: Number(res.total || songs.length),
      offset: safeOffset,
      limit: safeLimit,
      nextOffset: safeOffset + songs.length,
      hasMore: Boolean(res.hasMore),
    };
  }

  if (prov === 'deezer') {
    const res = await deezer.searchDeezer(q, safeLimit);
    const songs = (res.songs || []).map((t) => normalizeTrackWithProvider(t, 'deezer')).filter(Boolean);
    return {
      provider: 'deezer',
      songs,
      total: Number(res.total || songs.length),
      offset: safeOffset,
      limit: safeLimit,
      nextOffset: safeOffset + songs.length,
      hasMore: Boolean(res.hasMore),
    };
  }

  if (prov === 'jiosaavn') {
    const res = await jiosaavn.searchJioSaavn(q, safeLimit);
    const songs = (res.songs || []).map((t) => normalizeTrackWithProvider(t, 'jiosaavn')).filter(Boolean);
    return {
      provider: 'jiosaavn',
      songs,
      total: Number(res.total || songs.length),
      offset: safeOffset,
      limit: safeLimit,
      nextOffset: safeOffset + songs.length,
      hasMore: Boolean(res.hasMore),
    };
  }

  if (prov === 'radio') {
    const res = await radiobrowser.searchRadioStations(q, { limit: safeLimit });
    const stations = (res.stations || res.songs || []).map((s) => normalizeTrackWithProvider(s, 'radio')).filter(Boolean);
    return {
      provider: 'radio',
      songs: stations,
      stations,
      total: Number(res.total || stations.length),
      offset: safeOffset,
      limit: safeLimit,
      nextOffset: safeOffset + stations.length,
      hasMore: false,
    };
  }

  if (prov === 'nct') {
    const res = await nct.searchNct(q, safeLimit, safeOffset);
    const songs = (res.songs || []).map((t) => normalizeTrackWithProvider(t, 'nct')).filter(Boolean);
    return {
      provider: 'nct',
      songs,
      total: Number(res.total || songs.length),
      offset: safeOffset,
      limit: safeLimit,
      nextOffset: safeOffset + songs.length,
      hasMore: Boolean(res.hasMore),
    };
  }

  if (prov === 'spotify') {
    return spotifyApi.handleSpotifySearch(q, Math.min(20, safeLimit), safeOffset);
  }

  // provider === 'all' / 'song': tìm song song trên YT Music, SoundCloud, Audius, Deezer, JioSaavn và NhacCuaTui
  const perProviderLimit = Math.max(4, Math.ceil((safeLimit + 5) / 4));
  const perProviderOffset = Math.floor(safeOffset / 4);
  const [ytRes, scRes, audiusRes, deezerRes, jiosaavnRes, nctRes] = await Promise.allSettled([
    promiseWithTimeout(ytmusic.searchYtMusic(q, { type: 'song', limit: perProviderLimit, offset: perProviderOffset }), 8500, 'YTMUSIC_SEARCH_TIMEOUT'),
    promiseWithTimeout(soundcloud.searchSoundCloud(q, perProviderLimit, perProviderOffset), 8500, 'SOUNDCLOUD_SEARCH_TIMEOUT'),
    promiseWithTimeout(audius.searchAudius(q, perProviderLimit), 8500, 'AUDIUS_SEARCH_TIMEOUT'),
    promiseWithTimeout(deezer.searchDeezer(q, perProviderLimit), 8500, 'DEEZER_SEARCH_TIMEOUT'),
    promiseWithTimeout(jiosaavn.searchJioSaavn(q, perProviderLimit), 8500, 'JIOSAAVN_SEARCH_TIMEOUT'),
    promiseWithTimeout(nct.searchNct(q, perProviderLimit, perProviderOffset), 8500, 'NCT_SEARCH_TIMEOUT'),
  ]);

  const ytSongs = ytRes.status === 'fulfilled' && ytRes.value && Array.isArray(ytRes.value.songs)
    ? ytRes.value.songs.map((t) => normalizeTrackWithProvider(t, 'ytmusic')).filter(Boolean)
    : [];
  const scSongs = scRes.status === 'fulfilled' && scRes.value && Array.isArray(scRes.value.songs)
    ? scRes.value.songs.map((t) => normalizeTrackWithProvider(t, 'soundcloud')).filter(Boolean)
    : [];
  const audiusSongs = audiusRes.status === 'fulfilled' && audiusRes.value && Array.isArray(audiusRes.value.songs)
    ? audiusRes.value.songs.map((t) => normalizeTrackWithProvider(t, 'audius')).filter(Boolean)
    : [];
  const deezerSongs = deezerRes.status === 'fulfilled' && deezerRes.value && Array.isArray(deezerRes.value.songs)
    ? deezerRes.value.songs.map((t) => normalizeTrackWithProvider(t, 'deezer')).filter(Boolean)
    : [];
  const jiosaavnSongs = jiosaavnRes.status === 'fulfilled' && jiosaavnRes.value && Array.isArray(jiosaavnRes.value.songs)
    ? jiosaavnRes.value.songs.map((t) => normalizeTrackWithProvider(t, 'jiosaavn')).filter(Boolean)
    : [];
  const nctSongs = nctRes.status === 'fulfilled' && nctRes.value && Array.isArray(nctRes.value.songs)
    ? nctRes.value.songs.map((t) => normalizeTrackWithProvider(t, 'nct')).filter(Boolean)
    : [];

  const songs = interleaveUniqueTracks([
    ytSongs,
    scSongs,
    audiusSongs,
    deezerSongs,
    jiosaavnSongs,
    nctSongs,
  ], safeLimit);
  const hasMore = Boolean(
    (ytRes.status === 'fulfilled' && ytRes.value && ytRes.value.hasMore) ||
    (scRes.status === 'fulfilled' && scRes.value && scRes.value.hasMore) ||
    (audiusRes.status === 'fulfilled' && audiusRes.value && audiusRes.value.hasMore) ||
    (deezerRes.status === 'fulfilled' && deezerRes.value && deezerRes.value.hasMore) ||
    (jiosaavnRes.status === 'fulfilled' && jiosaavnRes.value && jiosaavnRes.value.hasMore) ||
    (nctRes.status === 'fulfilled' && nctRes.value && nctRes.value.hasMore)
  );

  return {
    provider: 'all',
    songs,
    offset: safeOffset,
    limit: safeLimit,
    nextOffset: safeOffset + songs.length,
    hasMore,
  };
}

// ---------- Thời tiết & Radio theo thời tiết ----------
async function requestText(targetUrl, opts, body) {
  opts = opts || {};
  return new Promise((resolve, reject) => {
    const u = new URL(targetUrl);
    const lib = u.protocol === 'https:' ? https : http;
    const req = lib.request(u, {
      method: opts.method || 'GET',
      headers: opts.headers || {},
    }, (response) => {
      const chunks = [];
      response.on('data', (chunk) => chunks.push(chunk));
      response.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8');
        if (response.statusCode >= 400) {
          const err = new Error('HTTP ' + response.statusCode);
          err.statusCode = response.statusCode;
          err.body = text;
          reject(err);
          return;
        }
        resolve(text);
      });
    });
    req.setTimeout(opts.timeoutMs || 10000, () => req.destroy(new Error('Request timeout')));
    req.on('error', reject);
    if (body) req.write(body);
    req.end();
  });
}

async function requestJson(targetUrl, opts, body) {
  const text = await requestText(targetUrl, opts, body);
  try {
    return JSON.parse(text);
  } catch (e) {
    const err = new Error('Invalid JSON from ' + targetUrl);
    err.cause = e;
    throw err;
  }
}

function clampNumber(value, min, max, fallback) {
  if (value === null || value === undefined || value === '') return fallback;
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

function openMeteoWeatherLabel(code) {
  code = Number(code);
  if (code === 0) return 'Trời quang';
  if (code === 1 || code === 2) return 'Ít mây';
  if (code === 3) return 'Nhiều mây';
  if (code === 45 || code === 48) return 'Sương mù';
  if (code === 51 || code === 53 || code === 55) return 'Mưa phùn';
  if (code === 56 || code === 57) return 'Mưa đóng băng';
  if (code === 61 || code === 63 || code === 65) return 'Mưa nhẹ';
  if (code === 66 || code === 67) return 'Mưa lạnh';
  if (code === 71 || code === 73 || code === 75 || code === 77) return 'Tuyết rơi';
  if (code === 80 || code === 81 || code === 82) return 'Mưa rào';
  if (code === 85 || code === 86) return 'Mưa tuyết';
  if (code === 95 || code === 96 || code === 99) return 'Giông bão';
  return 'Thời tiết';
}

function buildWeatherMood(weather, date) {
  const now = date || new Date();
  const hour = now.getHours();
  const code = Number(weather && weather.weatherCode);
  const temp = Number(weather && weather.temperature);
  const apparent = Number(weather && weather.apparentTemperature);
  const rain = Number(weather && weather.precipitation) || 0;
  const humidity = Number(weather && weather.humidity) || 0;
  const wind = Number(weather && weather.windSpeed) || 0;
  const isNight = (weather && weather.isDay === 0) || hour < 6 || hour >= 20;
  const isMorning = hour >= 5 && hour < 11;
  const isDusk = hour >= 17 && hour < 20;
  const isRain = rain > 0 || [51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 80, 81, 82, 95, 96, 99].includes(code);
  const isSnow = [71, 73, 75, 77, 85, 86].includes(code);
  const isCloud = [2, 3, 45, 48].includes(code);
  const isStorm = [95, 96, 99].includes(code);
  const feels = Number.isFinite(apparent) ? apparent : temp;

  let mood = {
    key: 'clear',
    title: 'Radio Trời Quang',
    tagline: 'Nhịp điệu tươi sáng như nắng sớm bên khung cửa',
    energy: 0.62,
    warmth: 0.58,
    focus: 0.48,
    melancholy: 0.24,
    keywords: ['nhạc V-Pop nhẹ nhàng', 'city pop', 'indie pop', 'chill pop', 'summer hits'],
  };
  if (isStorm) {
    mood = {
      key: 'storm',
      title: 'Radio Giông Bão',
      tagline: 'Âm trầm dày hơn, hợp để lắng nghe trong không gian yên tĩnh',
      energy: 0.46,
      warmth: 0.34,
      focus: 0.66,
      melancholy: 0.62,
      keywords: ['dark R&B', 'trip hop', 'ambient rock', 'late night electronic', 'ballad buồn'],
    };
  } else if (isRain) {
    mood = {
      key: 'rain',
      title: 'Radio Ngày Mưa',
      tagline: 'Dành chút khoảng lặng cho những giai điệu dịu êm bên tiếng mưa',
      energy: 0.38,
      warmth: 0.42,
      focus: 0.64,
      melancholy: 0.66,
      keywords: ['nhạc mưa buồn', 'lofi rainy', 'acoustic Việt', 'dream pop', 'R&B nhẹ nhàng'],
    };
  } else if (isSnow || feels <= 14) {
    mood = {
      key: 'snow',
      title: 'Radio Trời Lạnh',
      tagline: 'Trong trẻo, chậm rãi và ấm áp cho ngày se lạnh',
      energy: 0.34,
      warmth: 0.28,
      focus: 0.72,
      melancholy: 0.54,
      keywords: ['nhạc acoustic mùa đông', 'ambient piano', 'indie folk', 'nhạc nhẹ thư giãn', 'ballad ấm áp'],
    };
  } else if (feels >= 31 || humidity >= 78) {
    mood = {
      key: 'humid',
      title: 'Radio Ngày Nắng Ấm',
      tagline: 'Giảm bớt nhịp nặng, giữ không khí thoáng đãng và dễ chịu',
      energy: 0.48,
      warmth: 0.76,
      focus: 0.46,
      melancholy: 0.30,
      keywords: ['summer chill', 'bossa nova', 'city pop', 'indie Việt', 'nhạc biển'],
    };
  } else if (isCloud) {
    mood = {
      key: 'cloudy',
      title: 'Radio Nhiều Mây',
      tagline: 'Không vội vàng, để thanh âm trở nên mềm mại hơn',
      energy: 0.40,
      warmth: 0.46,
      focus: 0.58,
      melancholy: 0.52,
      keywords: ['nhạc indie Việt', 'indie rock mellow', 'neo soul', 'chillhop', 'acoustic ballad'],
    };
  }

  if (isNight) {
    mood.key += '-night';
    mood.title = mood.key.startsWith('clear') ? 'Radio Đêm Khuya' : mood.title + ' Đêm';
    mood.tagline = 'Hạ nhẹ âm lượng để màn đêm hòa cùng bản phối';
    mood.energy = Math.min(mood.energy, 0.42);
    mood.focus = Math.max(mood.focus, 0.68);
    mood.melancholy = Math.max(mood.melancholy, 0.52);
    mood.keywords = ['late night R&B', 'late night jazz', 'ambient', 'lofi sleep'].concat(mood.keywords.slice(0, 3));
  } else if (isMorning) {
    mood.title = mood.key.startsWith('rain') ? 'Radio Sáng Mưa' : 'Radio Buổi Sáng';
    mood.energy = Math.max(mood.energy, 0.52);
    mood.keywords = ['morning acoustic', 'nhạc buổi sáng tích cực', 'indie nhẹ nhàng'].concat(mood.keywords.slice(0, 3));
  } else if (isDusk) {
    mood.title = mood.key.startsWith('rain') ? 'Radio Chiều Mưa' : 'Radio Hoàng Hôn';
    mood.melancholy = Math.max(mood.melancholy, 0.48);
    mood.keywords = ['sunset city pop', 'hoàng hôn chill', 'soul pop', 'indie ballad'].concat(mood.keywords.slice(0, 3));
  }

  if (wind >= 28) {
    mood.energy = Math.max(mood.energy, 0.56);
    mood.keywords = ['indie rock', 'windy day playlist'].concat(mood.keywords.slice(0, 4));
  }
  mood.keywords = Array.from(new Set(mood.keywords)).slice(0, 7);
  return mood;
}

async function resolveOpenMeteoLocation(query) {
  const raw = String(query || '').trim();
  if (!raw) return WEATHER_DEFAULT_LOCATION;
  const u = new URL(OPEN_METEO_GEOCODE_URL);
  u.searchParams.set('name', raw);
  u.searchParams.set('count', '1');
  u.searchParams.set('language', 'vi');
  u.searchParams.set('format', 'json');
  const body = await requestJson(u.toString(), { headers: { 'User-Agent': UA } });
  const first = body && Array.isArray(body.results) && body.results[0];
  if (!first) return Object.assign({}, WEATHER_DEFAULT_LOCATION, { query: raw, fallback: true });
  return {
    name: first.name || raw,
    country: first.country || '',
    admin1: first.admin1 || '',
    latitude: first.latitude,
    longitude: first.longitude,
    timezone: first.timezone || 'auto',
  };
}

async function fetchOpenMeteoWeather(params) {
  params = params || {};
  let location;
  const lat = clampNumber(params.lat, -90, 90, NaN);
  const lon = clampNumber(params.lon, -180, 180, NaN);
  if (Number.isFinite(lat) && Number.isFinite(lon)) {
    location = {
      name: String(params.city || params.name || 'Vị trí hiện tại').trim() || 'Vị trí hiện tại',
      country: '',
      latitude: lat,
      longitude: lon,
      timezone: params.timezone || 'auto',
    };
  } else {
    location = await resolveOpenMeteoLocation(params.city || params.q || params.location);
  }
  const u = new URL(OPEN_METEO_FORECAST_URL);
  u.searchParams.set('latitude', String(location.latitude));
  u.searchParams.set('longitude', String(location.longitude));
  u.searchParams.set('current', 'temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,rain,showers,snowfall,weather_code,cloud_cover,wind_speed_10m,wind_gusts_10m');
  u.searchParams.set('hourly', 'precipitation_probability,weather_code,temperature_2m');
  u.searchParams.set('forecast_days', '1');
  u.searchParams.set('timezone', location.timezone || 'auto');
  const body = await requestJson(u.toString(), { headers: { 'User-Agent': UA } });
  const cur = (body && body.current) || {};
  const weather = {
    provider: 'open-meteo',
    location: {
      name: location.name,
      country: location.country || '',
      admin1: location.admin1 || '',
      latitude: location.latitude,
      longitude: location.longitude,
      timezone: body.timezone || location.timezone || '',
      fallback: !!location.fallback,
    },
    label: openMeteoWeatherLabel(cur.weather_code),
    weatherCode: Number(cur.weather_code),
    temperature: Number(cur.temperature_2m),
    apparentTemperature: Number(cur.apparent_temperature),
    humidity: Number(cur.relative_humidity_2m),
    precipitation: Number(cur.precipitation || cur.rain || cur.showers || cur.snowfall || 0),
    cloudCover: Number(cur.cloud_cover),
    windSpeed: Number(cur.wind_speed_10m),
    windGusts: Number(cur.wind_gusts_10m),
    isDay: Number(cur.is_day),
    time: cur.time || '',
    updatedAt: Date.now(),
  };
  weather.mood = buildWeatherMood(weather);
  return weather;
}

async function fetchIpWeatherLocation() {
  const u = new URL(WEATHER_IP_LOCATION_URL);
  u.searchParams.set('fields', 'status,message,country,regionName,city,lat,lon,timezone,query');
  const body = await requestJson(u.toString(), { headers: { 'User-Agent': UA } });
  if (!body || body.status !== 'success' || !Number.isFinite(Number(body.lat)) || !Number.isFinite(Number(body.lon))) {
    const err = new Error((body && body.message) || 'IP_LOCATION_FAILED');
    err.body = body;
    throw err;
  }
  return {
    provider: 'ip-api',
    city: body.city || WEATHER_DEFAULT_LOCATION.name,
    region: body.regionName || '',
    country: body.country || '',
    latitude: Number(body.lat),
    longitude: Number(body.lon),
    timezone: body.timezone || WEATHER_DEFAULT_LOCATION.timezone,
    ip: body.query || '',
  };
}

function weatherRadioSeedQueries(mood) {
  const key = String((mood && mood.key) || '');
  if (key.includes('rain') || key.includes('storm')) {
    return ['Hoàng Dũng Nàng Thơ', 'Vũ. Lạ Lùng', 'Hà Anh Tuấn Tháng Tư Là Lời Nói Dối Của Em', 'The Weeknd Die For You'];
  }
  if (key.includes('snow') || key.includes('cloudy')) {
    return ['Ngọt Cho Tôi Đi Theo', 'Chillies Mascara', 'Mỹ Tâm Hẹn Ước Từ Hư Vô', 'Billie Eilish Birds of a Feather'];
  }
  if (key.includes('humid')) {
    return ['Sơn Tùng M-TP Hãy Trao Cho Anh', 'tlinh Nếu Lúc Đó', 'MONO Waiting For You', 'Dua Lipa Levitating'];
  }
  if (key.includes('night')) {
    return ['Đen Vâu Lối Nhỏ', 'Wren Evans Thích Em Hơi Nhiều', 'Frank Ocean Pink + White', 'Joji Glimpse of Us'];
  }
  return ['Sơn Tùng M-TP Chúng Ta Của Hiện Tại', 'Hoàng Dũng', 'Vũ.', 'Ed Sheeran Shape of You'];
}

function fallbackWeatherForRadio(params, err) {
  params = params || {};
  const name = String(params.city || params.q || params.location || WEATHER_DEFAULT_LOCATION.name).trim() || WEATHER_DEFAULT_LOCATION.name;
  return {
    provider: 'open-meteo',
    location: {
      name,
      country: WEATHER_DEFAULT_LOCATION.country,
      admin1: '',
      latitude: WEATHER_DEFAULT_LOCATION.latitude,
      longitude: WEATHER_DEFAULT_LOCATION.longitude,
      timezone: params.timezone || WEATHER_DEFAULT_LOCATION.timezone,
      fallback: true,
    },
    label: 'Tạm chưa có dữ liệu thời tiết',
    weatherCode: null,
    temperature: null,
    apparentTemperature: null,
    humidity: null,
    precipitation: null,
    cloudCover: null,
    windSpeed: null,
    windGusts: null,
    isDay: null,
    time: '',
    updatedAt: Date.now(),
    error: (err && err.message) || '',
    mood: {
      key: 'fallback',
      title: 'Radio Dự Phòng',
      tagline: 'Không lấy được dữ liệu thời tiết, hãy thưởng thức danh sách nhạc tuyển chọn',
      energy: 0.54,
      warmth: 0.55,
      focus: 0.55,
      melancholy: 0.35,
      keywords: ['V-Pop thịnh hành', 'indie pop', 'city pop', 'acoustic chill'],
    },
  };
}

function isLowSignalWeatherSong(song) {
  const text = String([song && song.name, song && song.artist, song && song.album].filter(Boolean).join(' ')).toLowerCase();
  if (!text) return true;
  if (/\b(?:karaoke|instrumental|nightcore|sped up|8d audio)\b/i.test(text)) return true;
  if (/nhạc không lời|tiếng mưa|white noise|asmr|sleep sounds/i.test(text)) return true;
  return false;
}

function diversifyWeatherSongs(songs, artistLimit = 2) {
  const primary = [];
  const deferred = [];
  const counts = new Map();
  for (const song of songs || []) {
    const artistKey = String((song && (song.artist || song.name)) || '').split(/\s*[,/&]\s*/)[0].trim().toLowerCase() || 'unknown';
    const count = counts.get(artistKey) || 0;
    if (count < artistLimit) {
      primary.push(song);
      counts.set(artistKey, count + 1);
    } else {
      deferred.push(song);
    }
  }
  return primary.length >= 8 ? primary : primary.concat(deferred.slice(0, 8 - primary.length));
}

async function buildWeatherRadio(params) {
  let weather;
  try {
    weather = await fetchOpenMeteoWeather(params);
  } catch (e) {
    console.warn('[WeatherRadio] Không lấy được thời tiết, dùng cấu hình mặc định:', e.message);
    weather = fallbackWeatherForRadio(params, e);
  }
  const queries = weatherRadioSeedQueries(weather.mood);
  const searchTasks = [];
  for (const q of queries.slice(0, 3)) {
    searchTasks.push(
      promiseWithTimeout(ytmusic.searchYtMusic(q, { type: 'song', limit: 6 }), 7000, 'WEATHER_YT_TIMEOUT')
        .then((r) => (r && r.songs ? r.songs.map((t) => normalizeTrackWithProvider(t, 'ytmusic')).filter(Boolean) : []))
        .catch(() => [])
    );
    searchTasks.push(
      promiseWithTimeout(nct.searchNct(q, 6, 0), 7000, 'WEATHER_NCT_TIMEOUT')
        .then((r) => (r && r.songs ? r.songs.map((t) => normalizeTrackWithProvider(t, 'nct')).filter(Boolean) : []))
        .catch(() => [])
    );
  }
  const results = await Promise.all(searchTasks);
  const combined = interleaveUniqueTracks(results, 30).filter((s) => !isLowSignalWeatherSong(s));
  const songs = diversifyWeatherSongs(combined, 2).slice(0, 18);

  return {
    ok: true,
    weather,
    radio: {
      title: weather.mood.title,
      subtitle: weather.mood.tagline,
      seedQueries: queries.slice(0, 3),
      songs,
      updatedAt: Date.now(),
    },
  };
}

// ---------- Nhật ký lượt nghe cục bộ ----------
function normalizeListenReportProvider(value) {
  value = String(value || '').trim().toLowerCase();
  if (['ytmusic', 'soundcloud', 'nct', 'spotify', 'local'].includes(value)) return value;
  return '';
}

function listenReportSongId(provider, song) {
  song = song && typeof song === 'object' ? song : {};
  if (provider === 'spotify') return String(song.spotifyId || song.providerSongId || song.id || '').replace(/^spotify:track:/i, '');
  return String(song.id || song.providerSongId || song.key || '');
}

function validateListenReport(body) {
  body = body && typeof body === 'object' ? body : {};
  const song = body.song && typeof body.song === 'object' ? body.song : {};
  const provider = normalizeListenReportProvider(
    body.provider || song.provider || song.source || song.sourceKey || song.type || song.resolvedPlaybackProvider
  ) || 'local';
  const songId = listenReportSongId(provider, song);
  const sessionId = String(body.sessionId || '').trim().slice(0, 160);
  const listenMs = Math.max(0, Math.min(12 * 60 * 60 * 1000, Math.round(Number(body.listenMs) || 0)));
  const durationMs = Math.max(0, Math.min(12 * 60 * 60 * 1000, Math.round(Number(body.durationMs) || 0)));
  const cappedListenMs = durationMs > 0 ? Math.min(listenMs, durationMs + 2500) : listenMs;
  const requiredMs = durationMs > 0
    ? (durationMs <= 30000 ? durationMs * 0.8 : Math.min(30000, durationMs * 0.5))
    : 30000;
  const eligible = !!(
    provider &&
    songId &&
    sessionId.length >= 8 &&
    cappedListenMs >= Math.max(5000, requiredMs) &&
    song.type !== 'local' &&
    song.type !== 'podcast' &&
    song.source !== 'podcast' &&
    !song.trial
  );
  return {
    provider,
    song,
    songId,
    sessionId,
    listenMs: cappedListenMs,
    durationMs,
    requiredMs: Math.ceil(requiredMs),
    eligible,
    context: body.context && typeof body.context === 'object' ? body.context : {},
  };
}

async function handlePlatformListenReport(body) {
  const report = validateListenReport(body);
  const base = {
    provider: report.provider || 'local',
    songId: report.songId,
    sessionId: report.sessionId,
    listenMs: report.listenMs,
    durationMs: report.durationMs,
    eligible: report.eligible,
    localRecorded: true,
    platformSubmitted: false,
    historySynced: true,
    accountDurationSync: 'local-only',
  };
  if (!report.eligible) {
    return Object.assign(base, {
      accepted: false,
      localRecorded: false,
      historySynced: false,
      reason: 'LISTEN_REPORT_NOT_ELIGIBLE',
      requiredMs: report.requiredMs,
    });
  }

  const journalKey = listenSyncJournalKey(report.provider, report.sessionId);
  const previous = listenSyncJournal.entries[journalKey];
  if (previous) {
    return Object.assign(base, previous, {
      accepted: true,
      duplicate: true,
      localRecorded: true,
      platformSubmitted: false,
    });
  }

  const submitted = Object.assign(base, {
    accepted: true,
    platformSubmitted: false,
    historySynced: true,
    accountDurationSync: 'local-only',
  });
  rememberListenSyncSubmission(journalKey, submitted);
  return submitted;
}

// ---------- Phân giải URL phát nhạc & Lời bài hát ----------
async function resolveUnifiedSongUrl(params) {
  const parsedId = parseProviderPrefixedId(params.id, params.provider);
  const provider = parsedId.provider || 'ytmusic';
  const songId = parsedId.id;
  const quality = String(params.quality || 'exhigh').toLowerCase();
  const useFallback = params.fallback === '1' || params.fallback === 'true' || params.fallback === true;
  const songMeta = {
    provider,
    id: songId,
    name: String(params.name || '').trim(),
    artist: String(params.artist || '').trim(),
    album: String(params.album || '').trim(),
    duration: Number(params.duration || 0) || 0,
  };

  let primary = null;
  let primaryError = null;

  if (provider === 'ytmusic' && songId) {
    try {
      primary = await ytmusic.getYtMusicSongUrl(songId, { quality });
    } catch (err) {
      primaryError = err;
    }
  } else if (provider === 'soundcloud' && songId) {
    try {
      primary = await soundcloud.getSoundCloudSongUrl(songId, { quality });
    } catch (err) {
      primaryError = err;
    }
  } else if (provider === 'audius' && songId) {
    try {
      primary = await audius.getAudiusSongUrl(songId, { quality });
    } catch (err) {
      primaryError = err;
    }
  } else if (provider === 'jiosaavn' && songId) {
    try {
      primary = await jiosaavn.getJioSaavnSongUrl(songId, { quality });
    } catch (err) {
      primaryError = err;
    }
  } else if (provider === 'radio' && songId) {
    try {
      primary = await radiobrowser.getRadioStationUrl(songId);
    } catch (err) {
      primaryError = err;
    }
    if (primary && primary.url) {
      return Object.assign({}, primary, {
        provider: 'radio',
        source: 'radio',
        id: songId,
        isLiveStream: true,
        level: 'live',
        quality: 'live',
        playable: true,
      });
    }
    return {
      provider: 'radio',
      source: 'radio',
      id: songId,
      url: '',
      isLiveStream: true,
      level: 'live',
      quality: 'live',
      playable: false,
      reason: (primaryError && primaryError.code) || 'radio_unavailable',
      message: (primaryError && primaryError.message) || 'Đài phát thanh hiện không khả dụng.',
    };
  } else if (provider === 'deezer' && songId) {
    try {
      primary = await registry.resolveDeezerSongUrl(songMeta, { quality });
      if (primary && primary.url) {
        const resolvedQuality = primary.quality || quality || 'standard';
        return Object.assign({}, primary, {
          provider: primary.provider || 'deezer',
          source: primary.source || 'deezer',
          requestedProvider: 'deezer',
          id: songId,
          level: resolvedQuality,
          quality: resolvedQuality,
          playable: true,
        });
      }
    } catch (err) {
      primaryError = err;
    }
  } else if (provider === 'nct' && songId) {
    try {
      primary = await nct.getNctSongUrl(songId, { quality });
    } catch (err) {
      primaryError = err;
    }
  }

  if (primary && primary.url && !primary.vipOnly) {
    const resolvedQuality = primary.quality || quality || 'standard';
    return Object.assign({}, primary, {
      provider,
      source: primary.source || provider,
      id: songId,
      level: resolvedQuality,
      quality: resolvedQuality,
      playable: true,
    });
  }

  if (provider === 'spotify' || useFallback || (primary && primary.vipOnly)) {
    const fallbackRes = await registry.resolvePlayableFallback(songMeta, {
      quality,
      excludeProvider: provider === 'spotify' ? '' : provider,
    });
    if (fallbackRes && fallbackRes.url) {
      const resolvedQuality = fallbackRes.quality || quality || 'standard';
      return Object.assign({}, fallbackRes, {
        provider: fallbackRes.fallbackProvider || fallbackRes.source || provider,
        source: fallbackRes.source || fallbackRes.fallbackProvider || provider,
        requestedProvider: provider,
        id: songId,
        level: resolvedQuality,
        quality: resolvedQuality,
        playable: true,
        sourceMatch: true,
      });
    }
  }

  return {
    provider,
    source: provider,
    id: songId,
    url: '',
    level: quality,
    quality,
    playable: false,
    vipOnly: Boolean(primary && primary.vipOnly),
    reason: (primary && primary.reason) || (primaryError && primaryError.code) || 'url_unavailable',
    message: (primary && primary.message) || (primaryError && primaryError.message) || 'Không tìm thấy luồng phát nhạc khả dụng.',
  };
}

async function resolveSpotifyPlayableUrl(params) {
  const trackId = String(params.id || params.providerSongId || params.spotifyId || '')
    .trim()
    .replace(/^spotify:track:/i, '');
  let name = String(params.name || '').trim();
  let artist = String(params.artist || '').trim();
  let album = String(params.album || '').trim();
  let duration = Number(params.duration || 0) || 0;

  if (!name && trackId && spotifyApi._test && typeof spotifyApi._test.spotifyGet === 'function') {
    try {
      const cfg = spotifyApi.getSpotifyConfig();
      if (cfg && cfg.configured) {
        const track = await spotifyApi._test.spotifyGet(`/tracks/${encodeURIComponent(trackId)}`, {}, { preferUser: true });
        if (track && track.name) {
          name = track.name;
          artist = Array.isArray(track.artists) ? track.artists.map((a) => a && a.name).filter(Boolean).join(' / ') : '';
          album = (track.album && track.album.name) || '';
          duration = Number(track.duration_ms || 0);
        }
      }
    } catch (_) {}
  }

  if (name) {
    const resolved = await registry.resolvePlayableFallback(
      { provider: 'spotify', id: trackId, name, artist, album, duration },
      { order: ['ytmusic', 'soundcloud', 'nct'], quality: params.quality || 'exhigh' }
    );
    if (resolved && resolved.url) {
      return Object.assign({}, resolved, {
        id: trackId,
        provider: resolved.fallbackProvider || resolved.source || 'ytmusic',
        source: resolved.source || resolved.fallbackProvider || 'ytmusic',
        level: resolved.quality || 'exhigh',
        playable: true,
        playbackMode: 'recommend-match',
        matchedFrom: 'spotify',
        sourceMatch: true,
      });
    }
  }

  const base = await spotifyApi.handleSpotifySongUrl({ id: trackId });
  return Object.assign({}, base, {
    matchedFrom: 'spotify',
    sourceMatch: false,
  });
}

// ---------- Máy chủ HTTP ----------
const server = http.createServer(async (req, res) => {
  const activePort = (server.address() && server.address().port) || PORT || 3000;
  const url = new URL(req.url, 'http://localhost:' + activePort);
  const pn = url.pathname;

  if (req.method === 'OPTIONS') {
    res.writeHead(204, {
      'Access-Control-Allow-Origin': '*',
      'Access-Control-Allow-Methods': 'GET, POST, PUT, DELETE, OPTIONS',
      'Access-Control-Allow-Headers': 'Content-Type, Range',
    });
    res.end();
    return;
  }

  // ---------- Thông tin phiên bản & năng lực nền tảng ----------
  if (pn === '/api/app/version') {
    sendJSON(res, {
      name: APP_PACKAGE.name || 'mineradio',
      productName: APP_PACKAGE.productName || 'Mineradio',
      version: APP_VERSION,
      update: {
        provider: UPDATE_CONFIG.provider,
        configured: false,
        disabled: true,
        owner: '',
        repo: '',
        preview: false,
        manifestOverride: false,
      },
    });
    return;
  }

  if (pn === '/api/platform/capabilities') {
    sendJSON(res, {
      ytmusic: { playlists: true, search: true, home: true, podcasts: true, likeRead: false, likeWrite: false, lyrics: true, loginRequired: false },
      soundcloud: { playlists: true, search: true, home: true, likeRead: false, likeWrite: false, lyrics: true, loginRequired: false },
      audius: { playlists: true, search: true, home: true, charts: true, likeRead: false, likeWrite: false, lyrics: true, loginRequired: false },
      deezer: { playlists: true, search: true, home: true, charts: true, albumRead: true, previewOrFallback: true, likeRead: false, likeWrite: false, lyrics: true, loginRequired: false },
      jiosaavn: { playlists: true, search: true, home: true, charts: true, albumRead: true, likeRead: false, likeWrite: false, lyrics: true, loginRequired: false },
      radio: { search: true, home: true, top: true, countries: true, liveStream: true, lyrics: false, loginRequired: false },
      nct: { playlists: true, search: true, home: true, likeRead: false, likeWrite: false, lyrics: true, loginRequired: false },
      spotify: { playlists: true, search: true, likeRead: true, likeWrite: true, albumRead: true, albumCollect: true, playbackMode: 'recommend-match', loginRequired: true },
      local: { playlists: true, lyrics: true, loginRequired: false },
    });
    return;
  }

  if (pn === '/api/login/status') {
    sendJSON(res, {
      loggedIn: false,
      guestReady: true,
      mode: 'no-login-required',
      providers: {
        ytmusic: { loggedIn: true, guestReady: true },
        soundcloud: { loggedIn: true, guestReady: true },
        audius: { loggedIn: true, guestReady: true },
        deezer: { loggedIn: true, guestReady: true },
        jiosaavn: { loggedIn: true, guestReady: true },
        radio: { loggedIn: true, guestReady: true },
        nct: { loggedIn: true, guestReady: true },
      },
    });
    return;
  }

  if (pn === '/api/logout') {
    sendJSON(res, { ok: true });
    return;
  }

  if (pn === '/api/user/playlists') {
    sendJSON(res, { loggedIn: false, playlists: [] });
    return;
  }

  // ---------- Nhật ký lượt nghe cục bộ ----------
  if (pn === '/api/listen/report') {
    try {
      if (req.method !== 'POST') {
        sendJSON(res, { accepted: false, error: 'METHOD_NOT_ALLOWED' }, 405);
        return;
      }
      const body = await readRequestBody(req);
      sendJSON(res, await handlePlatformListenReport(body));
    } catch (err) {
      console.error('[ListenReport]', err);
      sendJSON(res, {
        accepted: false,
        platformSubmitted: false,
        error: err.code || err.message,
        message: err.message,
      }, 500);
    }
    return;
  }

  if (pn === '/api/listen/total') {
    const provider = normalizeListenReportProvider(url.searchParams.get('provider') || 'local') || 'all';
    const entries = Object.values(listenSyncJournal.entries || {});
    const filtered = provider === 'all' ? entries : entries.filter((e) => e && e.provider === provider);
    const totalListenMs = filtered.reduce((sum, e) => sum + (Number(e && e.listenMs) || 0), 0);
    sendJSON(res, {
      provider,
      supported: true,
      localOnly: true,
      readOnly: true,
      totalEntries: filtered.length,
      totalListenMs,
    });
    return;
  }

  // ---------- Kiểm tra cập nhật (đã tắt tự động cập nhật repo gốc) ----------
  if (pn === '/api/update/latest') {
    sendJSON(res, {
      currentVersion: APP_VERSION,
      latestVersion: APP_VERSION,
      hasUpdate: false,
      updateAvailable: false,
      disabled: true,
      configured: false,
      message: 'Chế độ tự động cập nhật từ repo gốc đã tắt.',
    });
    return;
  }

  if (
    pn === '/api/update/download' ||
    pn === '/api/update/download/status' ||
    pn === '/api/update/patch' ||
    pn === '/api/update/patch/status'
  ) {
    sendJSON(res, {
      ok: false,
      externalOnly: true,
      error: 'UPDATE_EXTERNAL_ONLY',
      message: 'Mineradio đã tắt tải bản cập nhật cục bộ và vá nhanh; vui lòng tải từ trang phát hành chính thức.',
    }, 410);
    return;
  }

  // ---------- Beatmap Cache & Cuefield ----------
  if (pn === '/api/beatmap/cache/status') {
    const info = beatCacheRootInfo();
    sendJSON(res, {
      enabled: info.allowed && info.available,
      dir: info.dir,
      drive: info.drive,
      reason: !info.allowed ? 'C_DRIVE_DISABLED' : (!info.available ? 'TARGET_DRIVE_UNAVAILABLE' : ''),
      mode: info.allowed && info.available ? 'disk' : 'memory-only',
    });
    return;
  }

  if (pn === '/api/cuefield/transition') {
    if (req.method !== 'POST') {
      sendJSON(res, { ok: false, error: 'METHOD_NOT_ALLOWED' }, 405);
      return;
    }
    try {
      const body = await readRequestBody(req);
      const plan = planCuefieldTransitionFromCache({
        fromKey: body.fromKey,
        toKey: body.toKey,
        fromLrc: body.fromLrc,
        toLrc: body.toLrc,
        exitBias: body.exitBias || 'late',
        maxEntryTime: Math.max(8, Math.min(32, Number(body.maxEntryTime) || 32)),
        recentRecipes: Array.isArray(body.recentRecipes) ? body.recentRecipes.slice(-2) : [],
        minimumListenUntil: body.minimumListenUntil,
        enableLiveEndCrossfadeFallback: body.enableLiveEndCrossfadeFallback === true,
        enableCadenceFallback: body.enableCadenceFallback === true,
        boundaryEvidence: body.boundaryEvidence,
        tailEvidence: body.tailEvidence,
        readBeatMapCache,
      });
      sendJSON(res, plan);
    } catch (err) {
      sendJSON(res, {
        ok: false,
        error: (err && (err.code || err.message)) || 'CUEFIELD_TRANSITION_FAILED',
      }, 400);
    }
    return;
  }

  if (pn === '/api/cuefield/feedback') {
    if (req.method === 'GET') {
      try {
        sendJSON(res, { ok: true, stats: readCuefieldFeedbackStats(CUEFIELD_FEEDBACK_FILE) });
      } catch (err) {
        sendJSON(res, { ok: false, error: err.message || 'CUEFIELD_FEEDBACK_READ_FAILED' }, 500);
      }
      return;
    }
    if (req.method === 'POST') {
      try {
        const body = await readRequestBody(req);
        const record = appendCuefieldFeedback(CUEFIELD_FEEDBACK_FILE, body);
        sendJSON(res, { ok: true, record });
      } catch (err) {
        sendJSON(res, { ok: false, error: err.code || err.message || 'CUEFIELD_FEEDBACK_SAVE_FAILED' }, 400);
      }
      return;
    }
    sendJSON(res, { ok: false, error: 'METHOD_NOT_ALLOWED' }, 405);
    return;
  }

  if (pn === '/api/beatmap/cache') {
    if (req.method === 'GET') {
      const key = url.searchParams.get('key') || '';
      try {
        const entry = readBeatMapCache(key);
        sendJSON(res, entry
          ? { ok: true, hit: true, key: entry.key || key, map: entry.map, meta: entry.meta || {}, savedAt: entry.savedAt || 0 }
          : { ok: true, hit: false, key });
      } catch (err) {
        const info = err.info || beatCacheRootInfo();
        sendJSON(res, {
          ok: false,
          hit: false,
          enabled: false,
          mode: 'memory-only',
          key,
          reason: err.code || err.message || 'BEAT_CACHE_READ_FAILED',
          dir: info.dir,
        });
      }
      return;
    }
    if (req.method === 'POST') {
      try {
        const body = await readRequestBody(req);
        sendJSON(res, writeBeatMapCache(body));
      } catch (err) {
        const info = err.info || beatCacheRootInfo();
        sendJSON(res, {
          ok: false,
          enabled: false,
          mode: 'memory-only',
          reason: err.code || err.message || 'BEAT_CACHE_WRITE_FAILED',
          dir: info.dir,
        });
      }
      return;
    }
    sendJSON(res, { ok: false, error: 'METHOD_NOT_ALLOWED' }, 405);
    return;
  }

  // ---------- Trang chủ & Radio thời tiết ----------
  if (pn === '/api/discover/home') {
    try {
      sendJSON(res, await handleDiscoverHome());
    } catch (err) {
      console.error('[DiscoverHome]', err);
      sendJSON(res, {
        loggedIn: true,
        guestReady: true,
        mode: 'fallback',
        dailySongs: [],
        dailySongTotal: 0,
        dailySongsComplete: true,
        playlists: [],
        podcasts: [],
        charts: { ytmusic: [], nct: [], soundcloud: [] },
        error: err.message,
      }, 500);
    }
    return;
  }

  if (pn === '/api/weather/radio') {
    try {
      const data = await buildWeatherRadio({
        city: url.searchParams.get('city') || url.searchParams.get('q') || '',
        lat: url.searchParams.get('lat'),
        lon: url.searchParams.get('lon'),
        timezone: url.searchParams.get('timezone') || '',
      });
      sendJSON(res, data);
    } catch (err) {
      console.error('[WeatherRadio]', err);
      sendJSON(res, {
        ok: false,
        error: err.message,
        weather: null,
        radio: { title: 'Radio Thời Tiết', subtitle: 'Chưa thể lấy dữ liệu thời tiết, hãy thử lại sau.', seedQueries: [], songs: [] },
      }, 500);
    }
    return;
  }

  if (pn === '/api/weather/ip-location') {
    try {
      sendJSON(res, { ok: true, location: await fetchIpWeatherLocation() });
    } catch (err) {
      console.error('[WeatherIpLocation]', err);
      sendJSON(res, { ok: false, error: err.message, location: null }, 500);
    }
    return;
  }

  // ---------- Tìm kiếm thống nhất ----------
  if (pn === '/api/search') {
    try {
      const kw = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const provider = url.searchParams.get('provider') || 'all';
      const limit = Math.max(1, Math.min(50, parseInt(url.searchParams.get('limit') || '20', 10) || 20));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      sendJSON(res, await handleUnifiedSearch(kw, provider, limit, offset));
    } catch (err) {
      console.error('[Search]', err);
      sendJSON(res, { error: err.message, songs: [] }, 500);
    }
    return;
  }

  // ---------- Routes YouTube Music ----------
  if (pn === '/api/ytmusic/search') {
    try {
      const kw = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const type = url.searchParams.get('type') || 'song';
      const limit = Math.max(1, Math.min(50, parseInt(url.searchParams.get('limit') || '20', 10) || 20));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      const resData = await ytmusic.searchYtMusic(kw, { type, limit, offset });
      const songs = (resData.songs || []).map((t) => normalizeTrackWithProvider(t, 'ytmusic')).filter(Boolean);
      sendJSON(res, {
        provider: 'ytmusic',
        songs,
        playlists: resData.playlists || [],
        offset,
        limit,
        nextOffset: offset + songs.length,
        hasMore: Boolean(resData.hasMore),
      });
    } catch (err) {
      console.error('[YtMusicSearch]', err);
      sendJSON(res, { provider: 'ytmusic', error: err.message, songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/ytmusic/song/url') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      const quality = url.searchParams.get('quality') || 'exhigh';
      const forceRefresh = url.searchParams.get('forceRefresh') === '1';
      if (!id) {
        sendJSON(res, { provider: 'ytmusic', url: '', error: 'Thiếu ID hoặc URL video YouTube Music.' }, 400);
        return;
      }
      const data = await ytmusic.getYtMusicSongUrl(id, { quality, forceRefresh });
      sendJSON(res, Object.assign({}, data, { provider: 'ytmusic', id, playable: Boolean(data && data.url) }));
    } catch (err) {
      console.error('[YtMusicSongUrl]', err);
      sendJSON(res, { provider: 'ytmusic', url: '', playable: false, error: err.code || err.message, message: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/ytmusic/lyric') {
    try {
      const result = await registry.resolveUnifiedLyrics({
        provider: 'ytmusic',
        id: url.searchParams.get('id') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        album: url.searchParams.get('album') || '',
        duration: Number(url.searchParams.get('duration') || 0) || 0,
      });
      sendJSON(res, formatLyricContract(result));
    } catch (err) {
      console.error('[YtMusicLyric]', err);
      sendJSON(res, formatLyricContract({}), 500);
    }
    return;
  }

  if (pn === '/api/ytmusic/home') {
    try {
      const limit = Math.max(1, Math.min(50, parseInt(url.searchParams.get('limit') || '20', 10) || 20));
      const data = await ytmusic.getYtMusicHome({ limit });
      sendJSON(res, Object.assign({ provider: 'ytmusic' }, data));
    } catch (err) {
      console.error('[YtMusicHome]', err);
      sendJSON(res, { provider: 'ytmusic', error: err.message, dailySongs: [], playlists: [], charts: [] }, 500);
    }
    return;
  }

  if (pn === '/api/ytmusic/playlist/tracks') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      if (!id) { sendJSON(res, { provider: 'ytmusic', error: 'Thiếu ID playlist YouTube Music.', tracks: [] }, 400); return; }
      const limit = parseInt(url.searchParams.get('limit') || '0', 10) || 0;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      const data = await ytmusic.getYtMusicPlaylist(id, { limit: Math.max(100, limit + offset) });
      const normalized = (data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'ytmusic')).filter(Boolean);
      const paged = sliceItems(normalized, offset, limit);
      sendJSON(res, {
        provider: 'ytmusic',
        playlist: data.playlist,
        tracks: paged.items,
        total: paged.total,
        offset: paged.offset,
        limit: paged.limit,
        nextOffset: paged.nextOffset,
        hasMore: paged.hasMore,
      });
    } catch (err) {
      console.error('[YtMusicPlaylist]', err);
      sendJSON(res, { provider: 'ytmusic', error: err.message, tracks: [] }, 500);
    }
    return;
  }

  // ---------- Routes SoundCloud ----------
  if (pn === '/api/soundcloud/search') {
    try {
      const kw = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const limit = Math.max(1, Math.min(50, parseInt(url.searchParams.get('limit') || '20', 10) || 20));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      const resData = await soundcloud.searchSoundCloud(kw, limit, offset);
      const songs = (resData.songs || []).map((t) => normalizeTrackWithProvider(t, 'soundcloud')).filter(Boolean);
      sendJSON(res, {
        provider: 'soundcloud',
        songs,
        total: Number(resData.total || songs.length),
        offset,
        limit,
        nextOffset: offset + songs.length,
        hasMore: Boolean(resData.hasMore),
      });
    } catch (err) {
      console.error('[SoundCloudSearch]', err);
      sendJSON(res, { provider: 'soundcloud', error: err.message, songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/soundcloud/song/url') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      const allowPreview = url.searchParams.get('allowPreview') === '1';
      const forceRefresh = url.searchParams.get('forceRefresh') === '1';
      if (!id) {
        sendJSON(res, { provider: 'soundcloud', url: '', error: 'Thiếu ID hoặc URL bài hát SoundCloud.' }, 400);
        return;
      }
      const data = await soundcloud.getSoundCloudSongUrl(id, { allowPreview, forceRefresh });
      sendJSON(res, Object.assign({}, data, { provider: 'soundcloud', id, playable: Boolean(data && data.url) }));
    } catch (err) {
      console.error('[SoundCloudSongUrl]', err);
      sendJSON(res, { provider: 'soundcloud', url: '', playable: false, error: err.code || err.message, message: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/soundcloud/lyric') {
    try {
      const result = await registry.resolveUnifiedLyrics({
        provider: 'soundcloud',
        id: url.searchParams.get('id') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        album: url.searchParams.get('album') || '',
        duration: Number(url.searchParams.get('duration') || 0) || 0,
      });
      sendJSON(res, formatLyricContract(result));
    } catch (err) {
      console.error('[SoundCloudLyric]', err);
      sendJSON(res, formatLyricContract({}), 500);
    }
    return;
  }

  if (pn === '/api/soundcloud/charts') {
    try {
      const kind = url.searchParams.get('kind') || 'trending';
      const genre = url.searchParams.get('genre') || 'soundcloud:genres:all-music';
      const limit = Math.max(1, Math.min(50, parseInt(url.searchParams.get('limit') || '20', 10) || 20));
      const data = await soundcloud.getSoundCloudCharts({ kind, genre, limit });
      sendJSON(res, Object.assign({ provider: 'soundcloud' }, data));
    } catch (err) {
      console.error('[SoundCloudCharts]', err);
      sendJSON(res, { provider: 'soundcloud', error: err.message, songs: [], playlists: [] }, 500);
    }
    return;
  }

  if (pn === '/api/soundcloud/playlist/tracks') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      if (!id) { sendJSON(res, { provider: 'soundcloud', error: 'Thiếu ID hoặc URL playlist SoundCloud.', tracks: [] }, 400); return; }
      const limit = parseInt(url.searchParams.get('limit') || '0', 10) || 0;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      const data = await soundcloud.getSoundCloudPlaylist(id);
      const normalized = (data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'soundcloud')).filter(Boolean);
      const paged = sliceItems(normalized, offset, limit);
      sendJSON(res, {
        provider: 'soundcloud',
        playlist: data.playlist,
        tracks: paged.items,
        total: paged.total,
        offset: paged.offset,
        limit: paged.limit,
        nextOffset: paged.nextOffset,
        hasMore: paged.hasMore,
      });
    } catch (err) {
      console.error('[SoundCloudPlaylist]', err);
      sendJSON(res, { provider: 'soundcloud', error: err.message, tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/soundcloud/resolve') {
    try {
      const targetUrl = url.searchParams.get('url') || '';
      if (!targetUrl) { sendJSON(res, { provider: 'soundcloud', error: 'Thiếu liên kết SoundCloud.' }, 400); return; }
      const resolved = await soundcloud.resolveSoundCloudUrl(targetUrl);
      sendJSON(res, Object.assign({ provider: 'soundcloud' }, resolved));
    } catch (err) {
      console.error('[SoundCloudResolve]', err);
      sendJSON(res, { provider: 'soundcloud', error: err.code || err.message, message: err.message }, 400);
    }
    return;
  }

  // ---------- Routes NhacCuaTui ----------
  if (pn === '/api/nct/search') {
    try {
      const kw = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const limit = Math.max(1, Math.min(50, parseInt(url.searchParams.get('limit') || '20', 10) || 20));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      const resData = await nct.searchNct(kw, limit, offset);
      const songs = (resData.songs || []).map((t) => normalizeTrackWithProvider(t, 'nct')).filter(Boolean);
      sendJSON(res, {
        provider: 'nct',
        songs,
        total: Number(resData.total || songs.length),
        offset,
        limit,
        nextOffset: offset + songs.length,
        hasMore: Boolean(resData.hasMore),
      });
    } catch (err) {
      console.error('[NctSearch]', err);
      sendJSON(res, { provider: 'nct', error: err.message, songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/nct/song/url') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('key') || '';
      const quality = url.searchParams.get('quality') || 'exhigh';
      if (!id) {
        sendJSON(res, { provider: 'nct', url: '', error: 'Thiếu mã bài hát NhacCuaTui.' }, 400);
        return;
      }
      const data = await nct.getNctSongUrl(id, { quality });
      sendJSON(res, Object.assign({}, data, { provider: 'nct', id, playable: Boolean(data && data.url && !data.vipOnly) }));
    } catch (err) {
      console.error('[NctSongUrl]', err);
      sendJSON(res, { provider: 'nct', url: '', playable: false, error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/nct/lyric') {
    try {
      const result = await registry.resolveUnifiedLyrics({
        provider: 'nct',
        id: url.searchParams.get('id') || url.searchParams.get('key') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        album: url.searchParams.get('album') || '',
        duration: Number(url.searchParams.get('duration') || 0) || 0,
      });
      sendJSON(res, formatLyricContract(result));
    } catch (err) {
      console.error('[NctLyric]', err);
      sendJSON(res, formatLyricContract({}), 500);
    }
    return;
  }

  if (pn === '/api/nct/charts') {
    try {
      const chartKey = url.searchParams.get('id') || url.searchParams.get('key') || '';
      if (chartKey) {
        const detail = await nct.getNctChartDetail(chartKey);
        sendJSON(res, Object.assign({ provider: 'nct' }, detail));
        return;
      }
      const [chartsRes, topRes] = await Promise.allSettled([nct.getNctCharts(), nct.getNctTop100()]);
      sendJSON(res, {
        provider: 'nct',
        charts: chartsRes.status === 'fulfilled' ? chartsRes.value : [],
        top100: topRes.status === 'fulfilled' ? topRes.value : [],
      });
    } catch (err) {
      console.error('[NctCharts]', err);
      sendJSON(res, { provider: 'nct', error: err.message, charts: [], top100: [] }, 500);
    }
    return;
  }

  if (pn === '/api/nct/playlist/tracks') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      if (!id) { sendJSON(res, { provider: 'nct', error: 'Thiếu mã hoặc liên kết playlist NhacCuaTui.', tracks: [] }, 400); return; }
      const limit = parseInt(url.searchParams.get('limit') || '0', 10) || 0;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      let data = null;
      try {
        data = await nct.getNctPlaylist(id);
      } catch (_) {
        data = null;
      }
      if ((!data || !data.tracks || !data.tracks.length) && !/^https?:\/\//i.test(id)) {
        try {
          const chart = await nct.getNctChartDetail(id);
          if (chart && chart.tracks && chart.tracks.length) {
            data = {
              playlist: {
                id: chart.chart.id || id,
                provider: 'nct',
                name: chart.chart.title || chart.chart.name || '',
                cover: chart.chart.cover || chart.chart.image || '',
                trackCount: chart.tracks.length,
                creator: 'NhacCuaTui',
              },
              tracks: chart.tracks,
            };
          }
        } catch (_) {}
      }
      const normalized = ((data && data.tracks) || []).map((t) => normalizeTrackWithProvider(t, 'nct')).filter(Boolean);
      const paged = sliceItems(normalized, offset, limit);
      sendJSON(res, {
        provider: 'nct',
        playlist: (data && data.playlist) || { id, provider: 'nct', name: '', cover: '', trackCount: paged.total },
        tracks: paged.items,
        total: paged.total,
        offset: paged.offset,
        limit: paged.limit,
        nextOffset: paged.nextOffset,
        hasMore: paged.hasMore,
      });
    } catch (err) {
      console.error('[NctPlaylist]', err);
      sendJSON(res, { provider: 'nct', error: err.message, tracks: [] }, 500);
    }
    return;
  }

  // ---------- Audius ----------
  if (pn === '/api/audius/search') {
    try {
      const q = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const limit = parseInt(url.searchParams.get('limit') || '12', 10) || 12;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      const data = await audius.searchAudius(q, limit);
      const songs = (data.songs || data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'audius')).filter(Boolean);
      sendJSON(res, {
        provider: 'audius',
        songs,
        tracks: songs,
        total: Number(data.total || songs.length),
        offset,
        limit,
        nextOffset: offset + songs.length,
        hasMore: Boolean(data.hasMore),
      });
    } catch (err) {
      console.error('[AudiusSearch]', err);
      sendJSON(res, { provider: 'audius', error: err.message, songs: [], tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/audius/song/url') {
    try {
      const id = url.searchParams.get('id') || '';
      const quality = url.searchParams.get('quality') || 'exhigh';
      if (!id) { sendJSON(res, { provider: 'audius', error: 'Thiếu ID bài hát Audius.' }, 400); return; }
      const data = await resolveUnifiedSongUrl({
        id,
        provider: 'audius',
        quality,
        fallback: url.searchParams.get('fallback') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        duration: url.searchParams.get('duration') || '',
      });
      sendJSON(res, data);
    } catch (err) {
      console.error('[AudiusSongUrl]', err);
      sendJSON(res, { provider: 'audius', playable: false, url: '', error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/audius/charts') {
    try {
      const limit = parseInt(url.searchParams.get('limit') || '20', 10) || 20;
      const genre = url.searchParams.get('genre') || '';
      const data = await audius.getAudiusCharts(limit, genre);
      const songs = (data.songs || data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'audius')).filter(Boolean);
      sendJSON(res, {
        provider: 'audius',
        songs,
        tracks: songs,
        playlists: (data.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'audius', source: 'audius' })),
      });
    } catch (err) {
      console.error('[AudiusCharts]', err);
      sendJSON(res, { provider: 'audius', error: err.message, songs: [], playlists: [] }, 500);
    }
    return;
  }

  if (pn === '/api/audius/playlist/tracks') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      if (!id) { sendJSON(res, { provider: 'audius', error: 'Thiếu ID hoặc liên kết playlist Audius.', tracks: [] }, 400); return; }
      const limit = parseInt(url.searchParams.get('limit') || '0', 10) || 0;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      let data;
      if (/^https?:\/\//i.test(id)) {
        const imported = await registry.importPublicPlaylistUrl(id);
        if (!imported.ok) {
          sendJSON(res, { provider: 'audius', error: imported.error || 'Không thể tải playlist Audius.', tracks: [] }, 400);
          return;
        }
        data = imported;
      } else {
        data = await audius.getAudiusPlaylist(id);
      }
      const normalized = ((data && data.tracks) || []).map((t) => normalizeTrackWithProvider(t, 'audius')).filter(Boolean);
      const paged = sliceItems(normalized, offset, limit);
      sendJSON(res, {
        provider: 'audius',
        playlist: (data && data.playlist) || { id, provider: 'audius', name: '', cover: '', trackCount: paged.total },
        tracks: paged.items,
        total: paged.total,
        offset: paged.offset,
        limit: paged.limit,
        nextOffset: paged.nextOffset,
        hasMore: paged.hasMore,
      });
    } catch (err) {
      console.error('[AudiusPlaylist]', err);
      sendJSON(res, { provider: 'audius', error: err.message, tracks: [] }, 500);
    }
    return;
  }

  // ---------- Deezer ----------
  if (pn === '/api/deezer/search') {
    try {
      const q = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const limit = parseInt(url.searchParams.get('limit') || '12', 10) || 12;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      const data = await deezer.searchDeezer(q, limit);
      const songs = (data.songs || data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'deezer')).filter(Boolean);
      sendJSON(res, {
        provider: 'deezer',
        songs,
        tracks: songs,
        total: Number(data.total || songs.length),
        offset,
        limit,
        nextOffset: offset + songs.length,
        hasMore: Boolean(data.hasMore),
      });
    } catch (err) {
      console.error('[DeezerSearch]', err);
      sendJSON(res, { provider: 'deezer', error: err.message, songs: [], tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/deezer/song/url') {
    try {
      const id = url.searchParams.get('id') || '';
      const quality = url.searchParams.get('quality') || 'exhigh';
      if (!id) { sendJSON(res, { provider: 'deezer', error: 'Thiếu ID bài hát Deezer.' }, 400); return; }
      const previewOnly = url.searchParams.get('previewOnly') === '1' || url.searchParams.get('full') === '0';
      if (previewOnly) {
        const previewData = await deezer.getDeezerSongUrl(id, { quality });
        sendJSON(res, Object.assign({ provider: 'deezer', playable: Boolean(previewData && previewData.url) }, previewData || {}));
        return;
      }
      const data = await resolveUnifiedSongUrl({
        id,
        provider: 'deezer',
        quality,
        fallback: url.searchParams.get('fallback') || '1',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        album: url.searchParams.get('album') || '',
        duration: url.searchParams.get('duration') || '',
      });
      sendJSON(res, data);
    } catch (err) {
      console.error('[DeezerSongUrl]', err);
      sendJSON(res, { provider: 'deezer', playable: false, url: '', error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/deezer/charts') {
    try {
      const limit = parseInt(url.searchParams.get('limit') || '20', 10) || 20;
      const data = await deezer.getDeezerCharts(limit);
      const songs = (data.songs || data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'deezer')).filter(Boolean);
      sendJSON(res, {
        provider: 'deezer',
        songs,
        tracks: songs,
        playlists: (data.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'deezer', source: 'deezer' })),
      });
    } catch (err) {
      console.error('[DeezerCharts]', err);
      sendJSON(res, { provider: 'deezer', error: err.message, songs: [], playlists: [] }, 500);
    }
    return;
  }

  if (pn === '/api/deezer/playlist/tracks') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      if (!id) { sendJSON(res, { provider: 'deezer', error: 'Thiếu ID playlist Deezer.', tracks: [] }, 400); return; }
      const limit = parseInt(url.searchParams.get('limit') || '0', 10) || 0;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      const cleanId = (id.match(/\/playlist\/(\d+)/i) || [])[1] || id;
      const data = await deezer.getDeezerPlaylist(cleanId);
      const normalized = ((data && data.tracks) || []).map((t) => normalizeTrackWithProvider(t, 'deezer')).filter(Boolean);
      const paged = sliceItems(normalized, offset, limit);
      sendJSON(res, {
        provider: 'deezer',
        playlist: (data && data.playlist) || { id: cleanId, provider: 'deezer', name: '', cover: '', trackCount: paged.total },
        tracks: paged.items,
        total: paged.total,
        offset: paged.offset,
        limit: paged.limit,
        nextOffset: paged.nextOffset,
        hasMore: paged.hasMore,
      });
    } catch (err) {
      console.error('[DeezerPlaylist]', err);
      sendJSON(res, { provider: 'deezer', error: err.message, tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/deezer/album/detail') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('albumId') || '';
      if (!id) { sendJSON(res, { provider: 'deezer', error: 'Thiếu ID album Deezer.', songs: [] }, 400); return; }
      const data = await deezer.getDeezerAlbum(id);
      const songs = ((data && (data.songs || data.tracks)) || []).map((t) => normalizeTrackWithProvider(t, 'deezer')).filter(Boolean);
      sendJSON(res, {
        provider: 'deezer',
        album: (data && data.album) || null,
        songs,
        total: songs.length,
      });
    } catch (err) {
      console.error('[DeezerAlbum]', err);
      sendJSON(res, { provider: 'deezer', error: err.message, album: null, songs: [], total: 0 }, 500);
    }
    return;
  }

  // ---------- JioSaavn ----------
  if (pn === '/api/jiosaavn/search') {
    try {
      const q = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const limit = parseInt(url.searchParams.get('limit') || '12', 10) || 12;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      const data = await jiosaavn.searchJioSaavn(q, limit);
      const songs = (data.songs || data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'jiosaavn')).filter(Boolean);
      sendJSON(res, {
        provider: 'jiosaavn',
        songs,
        tracks: songs,
        total: Number(data.total || songs.length),
        offset,
        limit,
        nextOffset: offset + songs.length,
        hasMore: Boolean(data.hasMore),
      });
    } catch (err) {
      console.error('[JioSaavnSearch]', err);
      sendJSON(res, { provider: 'jiosaavn', error: err.message, songs: [], tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/jiosaavn/song/url') {
    try {
      const id = url.searchParams.get('id') || '';
      const quality = url.searchParams.get('quality') || 'exhigh';
      if (!id) { sendJSON(res, { provider: 'jiosaavn', error: 'Thiếu ID bài hát JioSaavn.' }, 400); return; }
      const data = await resolveUnifiedSongUrl({
        id,
        provider: 'jiosaavn',
        quality,
        fallback: url.searchParams.get('fallback') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        duration: url.searchParams.get('duration') || '',
      });
      sendJSON(res, data);
    } catch (err) {
      console.error('[JioSaavnSongUrl]', err);
      sendJSON(res, { provider: 'jiosaavn', playable: false, url: '', error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/jiosaavn/charts') {
    try {
      const limit = parseInt(url.searchParams.get('limit') || '20', 10) || 20;
      const data = await jiosaavn.getJioSaavnCharts(limit);
      const songs = (data.songs || data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'jiosaavn')).filter(Boolean);
      sendJSON(res, {
        provider: 'jiosaavn',
        songs,
        tracks: songs,
        playlists: (data.playlists || []).map((pl) => Object.assign({}, pl, { provider: 'jiosaavn', source: 'jiosaavn' })),
      });
    } catch (err) {
      console.error('[JioSaavnCharts]', err);
      sendJSON(res, { provider: 'jiosaavn', error: err.message, songs: [], playlists: [] }, 500);
    }
    return;
  }

  if (pn === '/api/jiosaavn/playlist/tracks') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('url') || '';
      if (!id) { sendJSON(res, { provider: 'jiosaavn', error: 'Thiếu ID hoặc liên kết playlist JioSaavn.', tracks: [] }, 400); return; }
      const limit = parseInt(url.searchParams.get('limit') || '0', 10) || 0;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;
      const data = await jiosaavn.getJioSaavnPlaylist(id);
      const normalized = ((data && data.tracks) || []).map((t) => normalizeTrackWithProvider(t, 'jiosaavn')).filter(Boolean);
      const paged = sliceItems(normalized, offset, limit);
      sendJSON(res, {
        provider: 'jiosaavn',
        playlist: (data && data.playlist) || { id, provider: 'jiosaavn', name: '', cover: '', trackCount: paged.total },
        tracks: paged.items,
        total: paged.total,
        offset: paged.offset,
        limit: paged.limit,
        nextOffset: paged.nextOffset,
        hasMore: paged.hasMore,
      });
    } catch (err) {
      console.error('[JioSaavnPlaylist]', err);
      sendJSON(res, { provider: 'jiosaavn', error: err.message, tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/jiosaavn/album/detail') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('albumId') || '';
      if (!id) { sendJSON(res, { provider: 'jiosaavn', error: 'Thiếu ID album JioSaavn.', songs: [] }, 400); return; }
      const data = await jiosaavn.getJioSaavnAlbum(id);
      const songs = ((data && (data.songs || data.tracks)) || []).map((t) => normalizeTrackWithProvider(t, 'jiosaavn')).filter(Boolean);
      sendJSON(res, {
        provider: 'jiosaavn',
        album: (data && data.album) || null,
        songs,
        total: songs.length,
      });
    } catch (err) {
      console.error('[JioSaavnAlbum]', err);
      sendJSON(res, { provider: 'jiosaavn', error: err.message, album: null, songs: [], total: 0 }, 500);
    }
    return;
  }

  // ---------- Radio Browser (Live Global FM) ----------
  if (pn === '/api/radio/search') {
    try {
      const q = url.searchParams.get('keywords') || url.searchParams.get('q') || '';
      const limit = parseInt(url.searchParams.get('limit') || '20', 10) || 20;
      const countryCode = url.searchParams.get('countryCode') || url.searchParams.get('country') || '';
      const tag = url.searchParams.get('tag') || '';
      const data = await radiobrowser.searchRadioStations(q, { limit, countryCode, tag });
      const stations = (data.stations || data.songs || []).map((s) => normalizeTrackWithProvider(s, 'radio')).filter(Boolean);
      sendJSON(res, {
        provider: 'radio',
        stations,
        songs: stations,
        total: Number(data.total || stations.length),
      });
    } catch (err) {
      console.error('[RadioSearch]', err);
      sendJSON(res, { provider: 'radio', error: err.message, stations: [], songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/radio/top') {
    try {
      const limit = parseInt(url.searchParams.get('limit') || '24', 10) || 24;
      const countryCode = url.searchParams.get('countryCode') || url.searchParams.get('country') || '';
      const tag = url.searchParams.get('tag') || '';
      const data = await radiobrowser.getTopRadioStations({ limit, countryCode, tag });
      const stations = (data.stations || data.songs || []).map((s) => normalizeTrackWithProvider(s, 'radio')).filter(Boolean);
      sendJSON(res, {
        provider: 'radio',
        stations,
        songs: stations,
        total: Number(data.total || stations.length),
      });
    } catch (err) {
      console.error('[RadioTop]', err);
      sendJSON(res, { provider: 'radio', error: err.message, stations: [], songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/radio/countries') {
    try {
      const limit = parseInt(url.searchParams.get('limit') || '30', 10) || 30;
      const countries = await radiobrowser.getRadioCountries(limit);
      sendJSON(res, { provider: 'radio', countries: Array.isArray(countries) ? countries : [] });
    } catch (err) {
      console.error('[RadioCountries]', err);
      sendJSON(res, { provider: 'radio', error: err.message, countries: [] }, 500);
    }
    return;
  }

  if (pn === '/api/radio/song/url') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('stationuuid') || '';
      if (!id) { sendJSON(res, { provider: 'radio', error: 'Thiếu mã đài phát thanh.' }, 400); return; }
      const data = await resolveUnifiedSongUrl({ id, provider: 'radio' });
      sendJSON(res, data);
    } catch (err) {
      console.error('[RadioSongUrl]', err);
      sendJSON(res, { provider: 'radio', playable: false, isLiveStream: true, url: '', error: err.message }, 500);
    }
    return;
  }

  // ---------- Routes Spotify ----------
  if (pn === '/api/spotify/status') {
    try {
      sendJSON(res, await spotifyApi.handleSpotifyStatus());
    } catch (err) {
      console.error('[SpotifyStatus]', err);
      sendJSON(res, { provider: 'spotify', configured: false, loggedIn: false, error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/setup/diagnostics') {
    try {
      sendJSON(res, await spotifyApi.handleSpotifySetupDiagnostics());
    } catch (err) {
      console.error('[SpotifySetupDiagnostics]', err);
      sendJSON(res, {
        provider: 'spotify',
        ok: false,
        ready: false,
        error: err.code || err.message,
        message: err.message || 'Kiểm tra kết nối Spotify thất bại.',
        checks: [],
      }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/config') {
    try {
      if (req.method !== 'POST') {
        sendJSON(res, { provider: 'spotify', ok: false, error: 'METHOD_NOT_ALLOWED' }, 405);
        return;
      }
      const body = await readRequestBody(req);
      const saved = spotifyApi.saveSpotifyConfig(body);
      const status = await spotifyApi.handleSpotifyStatus();
      sendJSON(res, Object.assign({}, status, saved, {
        ok: true,
        configured: true,
        oauthConfigured: true,
        message: status.loggedIn
          ? status.message
          : 'Đã lưu Client ID Spotify, có thể mở ủy quyền OAuth chính thức.',
      }));
    } catch (err) {
      console.error('[SpotifyConfig]', err);
      const missing = (err && err.missing) || [];
      sendJSON(res, {
        provider: 'spotify',
        ok: false,
        configured: spotifyApi.getSpotifyConfig().configured,
        loggedIn: false,
        error: err.code || err.message,
        message: err.code === 'SPOTIFY_CLIENT_ID_REQUIRED' || err.message === 'SPOTIFY_CLIENT_ID_REQUIRED'
          ? 'Vui lòng dán Client ID Spotify trước.'
          : (err.code === 'SPOTIFY_CLIENT_ID_INVALID'
            ? 'Định dạng Client ID không hợp lệ, hãy sao chép đúng Client ID từ Spotify Dashboard.'
            : (err.code === 'SPOTIFY_REDIRECT_URI_INVALID'
              ? 'Địa chỉ callback không hợp lệ, vui lòng dùng đúng địa chỉ 127.0.0.1 do Mineradio hiển thị.'
              : err.message)),
        missing,
      }, err && /^SPOTIFY_(?:CLIENT_ID|REDIRECT_URI)_/.test(String(err.code || '')) ? 400 : 500);
    }
    return;
  }

  if (pn === '/api/spotify/logout') {
    try {
      sendJSON(res, spotifyApi.clearSpotifyToken());
    } catch (err) {
      console.error('[SpotifyLogout]', err);
      sendJSON(res, { provider: 'spotify', ok: false, error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/user/playlists') {
    try {
      const limit = Math.max(1, Math.min(500, parseInt(url.searchParams.get('limit') || '300', 10) || 300));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      sendJSON(res, await spotifyApi.handleSpotifyUserPlaylists({ limit, offset }));
    } catch (err) {
      console.error('[SpotifyUserPlaylists]', err);
      sendJSON(res, { provider: 'spotify', loggedIn: false, error: err.message, playlists: [] }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/song/like/check') {
    try {
      const ids = String(url.searchParams.get('ids') || url.searchParams.get('id') || '')
        .split(',').map((v) => v.trim()).filter(Boolean);
      sendJSON(res, await spotifyApi.handleSpotifyLibraryCheck('track', ids));
    } catch (err) {
      console.error('[SpotifyLikeCheck]', err);
      sendJSON(res, { provider: 'spotify', liked: {}, error: err.code || err.message, message: err.message }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/song/like') {
    try {
      const body = req.method === 'POST' ? await readRequestBody(req) : {};
      const song = body.song || {
        id: body.id || url.searchParams.get('id') || '',
        spotifyId: body.spotifyId || url.searchParams.get('spotifyId') || '',
        spotifyUri: body.spotifyUri || body.uri || url.searchParams.get('uri') || '',
      };
      const liked = String(body.like != null ? body.like : (url.searchParams.get('like') || 'true')) !== 'false';
      sendJSON(res, await spotifyApi.handleSpotifyLibrarySet('track', song, liked));
    } catch (err) {
      console.error('[SpotifyLike]', err);
      sendJSON(res, {
        provider: 'spotify',
        success: false,
        error: err.code || err.message,
        message: err.code === 'SPOTIFY_WRITE_SCOPE_REQUIRED'
          ? 'Vui lòng kết nối lại Spotify trong bảng tài khoản để cấp quyền ghi thư viện.'
          : err.message,
        missingScopes: err.missingScopes || [],
      }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/album/like/check') {
    try {
      const ids = String(url.searchParams.get('ids') || url.searchParams.get('id') || '')
        .split(',').map((v) => v.trim()).filter(Boolean);
      sendJSON(res, await spotifyApi.handleSpotifyLibraryCheck('album', ids));
    } catch (err) {
      console.error('[SpotifyAlbumLikeCheck]', err);
      sendJSON(res, { provider: 'spotify', liked: {}, error: err.code || err.message, message: err.message }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/album/like') {
    try {
      const body = req.method === 'POST' ? await readRequestBody(req) : {};
      const album = body.album || {
        id: body.id || body.albumId || url.searchParams.get('id') || '',
        albumId: body.albumId || '',
        spotifyUri: body.spotifyUri || body.uri || '',
      };
      const liked = String(body.like != null ? body.like : (url.searchParams.get('like') || 'true')) !== 'false';
      sendJSON(res, await spotifyApi.handleSpotifyLibrarySet('album', album, liked));
    } catch (err) {
      console.error('[SpotifyAlbumLike]', err);
      sendJSON(res, { provider: 'spotify', success: false, error: err.code || err.message, message: err.message, missingScopes: err.missingScopes || [] }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/playlist/add-song') {
    try {
      if (req.method !== 'POST') {
        sendJSON(res, { provider: 'spotify', success: false, error: 'METHOD_NOT_ALLOWED' }, 405);
        return;
      }
      const body = await readRequestBody(req);
      sendJSON(res, await spotifyApi.handleSpotifyPlaylistAddSong(body.pid || body.playlistId || '', body.song || body));
    } catch (err) {
      console.error('[SpotifyPlaylistAddSong]', err);
      sendJSON(res, {
        provider: 'spotify',
        success: false,
        error: err.code || err.message,
        message: err.code === 'SPOTIFY_WRITE_SCOPE_REQUIRED'
          ? 'Vui lòng kết nối lại Spotify để cấp quyền chỉnh sửa playlist.'
          : err.message,
        missingScopes: err.missingScopes || [],
      }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/playlist/create') {
    try {
      if (req.method !== 'POST') {
        sendJSON(res, { provider: 'spotify', success: false, error: 'METHOD_NOT_ALLOWED' }, 405);
        return;
      }
      const body = await readRequestBody(req);
      sendJSON(res, await spotifyApi.handleSpotifyCreatePlaylist(body.name || '', {
        public: body.public === true,
        description: body.description || '',
      }));
    } catch (err) {
      console.error('[SpotifyPlaylistCreate]', err);
      sendJSON(res, { provider: 'spotify', success: false, error: err.code || err.message, message: err.message, missingScopes: err.missingScopes || [] }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/playlist/collect') {
    try {
      if (req.method !== 'POST') {
        sendJSON(res, { provider: 'spotify', success: false, error: 'METHOD_NOT_ALLOWED' }, 405);
        return;
      }
      const body = await readRequestBody(req);
      const collected = String(body.collected != null ? body.collected : 'true') !== 'false';
      const result = await spotifyApi.handleSpotifyLibrarySet('playlist', {
        id: body.id || body.playlistId || '',
        spotifyUri: body.spotifyUri || body.uri || '',
      }, collected);
      sendJSON(res, Object.assign({ collected, success: true }, result));
    } catch (err) {
      console.error('[SpotifyPlaylistCollect]', err);
      sendJSON(res, { provider: 'spotify', success: false, error: err.code || err.message, message: err.message, missingScopes: err.missingScopes || [] }, Number(err.statusCode) || 500);
    }
    return;
  }

  if (pn === '/api/spotify/playlist/tracks') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('playlistId') || '';
      const limit = Math.max(1, Math.min(100, parseInt(url.searchParams.get('limit') || '48', 10) || 48));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      sendJSON(res, await spotifyApi.handleSpotifyPlaylistTracks(id, { limit, offset, market: url.searchParams.get('market') || '' }));
    } catch (err) {
      console.error('[SpotifyPlaylistTracks]', err);
      sendJSON(res, { provider: 'spotify', error: err.message, tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/album/detail') {
    try {
      const id = url.searchParams.get('id') || url.searchParams.get('albumId') || '';
      const limit = Math.max(1, Math.min(100, parseInt(url.searchParams.get('limit') || '80', 10) || 80));
      sendJSON(res, await spotifyApi.handleSpotifyAlbumDetail(id, { limit, market: url.searchParams.get('market') || '' }));
    } catch (err) {
      console.error('[SpotifyAlbumDetail]', err);
      sendJSON(res, { provider: 'spotify', error: err.message, album: null, songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/search') {
    try {
      const kw = url.searchParams.get('keywords') || '';
      const limit = Math.max(4, Math.min(20, parseInt(url.searchParams.get('limit') || '10', 10) || 10));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      sendJSON(res, await spotifyApi.handleSpotifySearch(kw, limit, offset));
    } catch (err) {
      console.error('[SpotifySearch]', err);
      sendJSON(res, { provider: 'spotify', configured: spotifyApi.getSpotifyConfig().configured, error: err.message, songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/recommendations') {
    try {
      const limit = Math.max(4, Math.min(10, parseInt(url.searchParams.get('limit') || '10', 10) || 10));
      sendJSON(res, await spotifyApi.handleSpotifyRecommendations(limit));
    } catch (err) {
      console.error('[SpotifyRecommendations]', err);
      sendJSON(res, { provider: 'spotify', error: err.message, songs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/song/url') {
    try {
      sendJSON(res, await resolveSpotifyPlayableUrl({
        id: url.searchParams.get('id') || '',
        providerSongId: url.searchParams.get('providerSongId') || '',
        spotifyId: url.searchParams.get('spotifyId') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        album: url.searchParams.get('album') || '',
        duration: url.searchParams.get('duration') || '',
        quality: url.searchParams.get('quality') || 'exhigh',
      }));
    } catch (err) {
      console.error('[SpotifySongUrl]', err);
      sendJSON(res, { provider: 'spotify', url: '', playable: false, error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/spotify/lyric') {
    try {
      const result = await registry.resolveUnifiedLyrics({
        provider: 'spotify',
        id: url.searchParams.get('id') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        album: url.searchParams.get('album') || '',
        duration: Number(url.searchParams.get('duration') || 0) || 0,
      });
      sendJSON(res, formatLyricContract(result));
    } catch (err) {
      console.error('[SpotifyLyric]', err);
      sendJSON(res, formatLyricContract({}), 500);
    }
    return;
  }

  // ---------- Podcast & DJ Beatmap ----------
  if (pn === '/api/podcast/my/items') {
    sendJSON(res, { ok: true, items: [], itemType: 'radio' });
    return;
  }

  if (pn === '/api/podcast/search') {
    try {
      const kw = String(url.searchParams.get('keywords') || url.searchParams.get('q') || '').trim();
      const limit = Math.max(6, Math.min(30, parseInt(url.searchParams.get('limit') || '18', 10) || 18));
      if (!kw) {
        sendJSON(res, { podcasts: [], total: 0 });
        return;
      }
      const resData = await ytmusic.searchYtMusicPodcasts(kw, limit);
      const podcasts = (resData.items || []).map((item) => Object.assign({}, item, {
        provider: 'ytmusic',
        source: 'ytmusic',
        type: 'podcast',
        djName: item.artist || 'YouTube Music Podcast',
      }));
      sendJSON(res, { podcasts, total: podcasts.length });
    } catch (err) {
      console.error('[PodcastSearch]', err);
      sendJSON(res, { error: err.message, podcasts: [] }, 500);
    }
    return;
  }

  if (pn === '/api/podcast/hot') {
    try {
      const limit = Math.max(6, Math.min(30, parseInt(url.searchParams.get('limit') || '18', 10) || 18));
      const resData = await ytmusic.getYtMusicHotPodcasts(limit);
      const podcasts = (resData.items || []).map((item) => Object.assign({}, item, {
        provider: 'ytmusic',
        source: 'ytmusic',
        type: 'podcast',
        djName: item.artist || 'YouTube Music Podcast',
      }));
      sendJSON(res, { podcasts, more: false });
    } catch (err) {
      console.error('[PodcastHot]', err);
      sendJSON(res, { error: err.message, podcasts: [] }, 500);
    }
    return;
  }

  if (pn === '/api/podcast/detail') {
    try {
      const rid = String(url.searchParams.get('id') || url.searchParams.get('rid') || '').trim();
      if (!rid) {
        sendJSON(res, { error: 'Thiếu ID podcast.' }, 400);
        return;
      }
      if (ytmusic.extractVideoId(rid)) {
        sendJSON(res, { podcast: { id: rid, provider: 'ytmusic', type: 'podcast', name: 'YouTube Music Podcast', programCount: 1 } });
        return;
      }
      const pl = await ytmusic.getYtMusicPlaylist(rid, { limit: 30 });
      sendJSON(res, { podcast: Object.assign({}, pl.playlist, { programCount: pl.tracks.length }) });
    } catch (err) {
      console.error('[PodcastDetail]', err);
      sendJSON(res, { error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/podcast/programs') {
    try {
      const rid = String(url.searchParams.get('id') || url.searchParams.get('rid') || '').trim();
      if (!rid) {
        sendJSON(res, { error: 'Thiếu ID podcast.', programs: [] }, 400);
        return;
      }
      const limit = Math.max(10, Math.min(60, parseInt(url.searchParams.get('limit') || '30', 10) || 30));
      const offset = Math.max(0, parseInt(url.searchParams.get('offset') || '0', 10) || 0);
      if (ytmusic.extractVideoId(rid)) {
        const single = {
          id: rid,
          provider: 'ytmusic',
          source: 'ytmusic',
          type: 'podcast',
          name: url.searchParams.get('title') || 'YouTube Music Podcast',
          artist: url.searchParams.get('artist') || 'Podcast',
          cover: url.searchParams.get('cover') || '',
          duration: Number(url.searchParams.get('duration') || 0) || 0,
        };
        sendJSON(res, { radio: { id: rid, name: single.name }, programs: [single], more: false, total: 1 });
        return;
      }
      const data = await ytmusic.getYtMusicPlaylist(rid, { limit: limit + offset });
      const mapped = (data.tracks || []).map((t) => Object.assign({}, normalizeTrackWithProvider(t, 'ytmusic'), { type: 'podcast' }));
      const paged = sliceItems(mapped, offset, limit);
      sendJSON(res, {
        radio: data.playlist,
        programs: paged.items,
        more: paged.hasMore,
        total: paged.total,
      });
    } catch (err) {
      console.error('[PodcastPrograms]', err);
      sendJSON(res, { error: err.message, programs: [] }, 500);
    }
    return;
  }

  if (pn === '/api/podcast/dj-beatmap') {
    try {
      const audioUrl = url.searchParams.get('url');
      const durationSec = Math.max(0, Number(url.searchParams.get('duration') || 0) || 0);
      if (!(await isSafePublicHostAndUrl(audioUrl))) {
        sendJSON(res, { error: 'URL âm thanh không hợp lệ hoặc không an toàn.' }, 403);
        return;
      }
      console.log('[PodcastDjBeatmap] start', Math.round(durationSec || 0) + 's');
      const started = Date.now();
      const introSec = Math.max(0, Number(url.searchParams.get('intro') || 0) || 0);
      const map = introSec
        ? await analyzePodcastDjIntro(audioUrl, { durationSec, introSec, userAgent: UA })
        : await analyzePodcastDjStream(audioUrl, { durationSec, userAgent: UA });
      console.log('[PodcastDjBeatmap] done beats:', map.visualBeatCount || 0, 'ms:', Date.now() - started);
      sendJSON(res, { ok: true, map });
    } catch (err) {
      console.error('[PodcastDjBeatmap]', err);
      const status = err && err.code === 'SSRF_BLOCKED' ? 403 : 500;
      sendJSON(res, { ok: false, error: err.message || String(err) }, status);
    }
    return;
  }

  // ---------- Routes thống nhất (URL phát nhạc, lời, playlist, album, nghệ sĩ, bình luận) ----------
  if (pn === '/api/song/url') {
    try {
      const data = await resolveUnifiedSongUrl({
        provider: url.searchParams.get('provider') || url.searchParams.get('source') || '',
        id: url.searchParams.get('id') || '',
        name: url.searchParams.get('name') || '',
        artist: url.searchParams.get('artist') || '',
        album: url.searchParams.get('album') || '',
        duration: url.searchParams.get('duration') || '',
        quality: url.searchParams.get('quality') || 'exhigh',
        fallback: url.searchParams.get('fallback') || '',
      });
      sendJSON(res, data);
    } catch (err) {
      console.error('[SongUrl]', err);
      sendJSON(res, { url: '', playable: false, error: err.message }, 500);
    }
    return;
  }

  if (pn === '/api/lyric') {
    try {
      const parsedId = parseProviderPrefixedId(url.searchParams.get('id') || '', url.searchParams.get('provider') || url.searchParams.get('source') || '');
      const name = url.searchParams.get('name') || '';
      const artist = url.searchParams.get('artist') || '';
      if (!parsedId.id && !name) {
        sendJSON(res, Object.assign({ error: 'Thiếu ID hoặc tên bài hát.' }, formatLyricContract({})), 400);
        return;
      }
      const result = await registry.resolveUnifiedLyrics({
        provider: parsedId.provider,
        id: parsedId.id,
        name,
        artist,
        album: url.searchParams.get('album') || '',
        duration: Number(url.searchParams.get('duration') || 0) || 0,
      });
      sendJSON(res, formatLyricContract(result));
    } catch (err) {
      console.error('[Lyric]', err);
      sendJSON(res, Object.assign({ error: err.message }, formatLyricContract({})), 500);
    }
    return;
  }

  if (pn === '/api/playlist/tracks') {
    try {
      const rawId = String(url.searchParams.get('id') || '').trim();
      if (!rawId) {
        sendJSON(res, { error: 'Thiếu ID playlist.', tracks: [] }, 400);
        return;
      }
      const parsed = parseProviderPrefixedId(rawId, url.searchParams.get('provider') || url.searchParams.get('source') || '');
      let provider = parsed.provider;
      let cleanId = parsed.id;
      if (!provider) {
        const detected = registry.detectPlaylistProvider(cleanId);
        if (detected) {
          provider = detected.provider;
          cleanId = detected.listId || detected.url;
        }
      }
      if (!provider) {
        if (/^(?:PL|VL|RD|OLAK|UU|FL)[A-Za-z0-9_-]{6,}$/.test(cleanId)) provider = 'ytmusic';
        else if (/^\d{4,}$/.test(cleanId)) provider = 'soundcloud';
        else provider = 'nct';
      }

      const limit = parseInt(url.searchParams.get('limit') || '0', 10) || 0;
      const offset = parseInt(url.searchParams.get('offset') || '0', 10) || 0;

      if (provider === 'spotify') {
        sendJSON(res, await spotifyApi.handleSpotifyPlaylistTracks(cleanId, {
          limit: limit || 48,
          offset,
          market: url.searchParams.get('market') || '',
        }));
        return;
      }

      let playlistData = null;
      if (provider === 'ytmusic') {
        playlistData = await ytmusic.getYtMusicPlaylist(cleanId, { limit: Math.max(100, limit + offset) });
      } else if (provider === 'soundcloud') {
        playlistData = await soundcloud.getSoundCloudPlaylist(cleanId);
      } else if (provider === 'audius') {
        if (/^https?:\/\//i.test(cleanId)) {
          const imported = await registry.importPublicPlaylistUrl(cleanId);
          playlistData = imported && imported.ok ? imported : null;
        } else {
          playlistData = await audius.getAudiusPlaylist(cleanId);
        }
      } else if (provider === 'deezer') {
        const dzId = (cleanId.match(/\/playlist\/(\d+)/i) || [])[1] || cleanId;
        playlistData = await deezer.getDeezerPlaylist(dzId);
      } else if (provider === 'jiosaavn') {
        playlistData = await jiosaavn.getJioSaavnPlaylist(cleanId);
      } else if (provider === 'nct') {
        try {
          playlistData = await nct.getNctPlaylist(cleanId);
        } catch (_) {
          playlistData = null;
        }
        if ((!playlistData || !playlistData.tracks || !playlistData.tracks.length) && !/^https?:\/\//i.test(cleanId)) {
          try {
            const chart = await nct.getNctChartDetail(cleanId);
            if (chart && chart.tracks && chart.tracks.length) {
              playlistData = {
                playlist: {
                  id: chart.chart.id || cleanId,
                  provider: 'nct',
                  name: chart.chart.title || chart.chart.name || '',
                  cover: chart.chart.cover || chart.chart.image || '',
                  trackCount: chart.tracks.length,
                  creator: 'NhacCuaTui',
                },
                tracks: chart.tracks,
              };
            }
          } catch (_) {}
        }
      }

      const normalized = ((playlistData && playlistData.tracks) || [])
        .map((t) => normalizeTrackWithProvider(t, provider))
        .filter(Boolean);
      const paged = sliceItems(normalized, offset, limit);
      const meta = (playlistData && playlistData.playlist) || { id: cleanId, provider, name: '', cover: '', trackCount: paged.total };
      if (!meta.trackCount) meta.trackCount = paged.total;

      sendJSON(res, {
        provider,
        playlist: meta,
        tracks: paged.items,
        total: paged.total,
        offset: paged.offset,
        limit: paged.limit,
        nextOffset: paged.nextOffset,
        hasMore: paged.hasMore,
      });
    } catch (err) {
      console.error('[PlaylistTracks]', err);
      sendJSON(res, { error: err.message, tracks: [] }, 500);
    }
    return;
  }

  if (pn === '/api/playlist/import') {
    try {
      const body = req.method === 'POST' ? await readRequestBody(req) : {};
      const targetUrl = String((body && body.url) || url.searchParams.get('url') || '').trim();
      if (!targetUrl) {
        sendJSON(res, { ok: false, error: 'Vui lòng cung cấp URL playlist công khai.' }, 400);
        return;
      }
      const imported = await registry.importPublicPlaylistUrl(targetUrl);
      sendJSON(res, imported, imported && imported.ok ? 200 : 400);
    } catch (err) {
      console.error('[PlaylistImport]', err);
      sendJSON(res, { ok: false, error: err.message || 'Không thể nhập playlist.' }, 500);
    }
    return;
  }

  if (pn === '/api/song/comments') {
    if (req.method === 'POST') {
      sendJSON(res, {
        created: false,
        supported: false,
        message: 'Tính năng gửi bình luận không khả dụng trên nguồn phát hiện tại.',
      }, 200);
      return;
    }
    sendJSON(res, {
      id: url.searchParams.get('id') || '',
      total: 0,
      comments: [],
      hot: false,
    });
    return;
  }

  if (pn === '/api/album/detail') {
    try {
      const id = String(url.searchParams.get('id') || url.searchParams.get('albumId') || '').trim();
      const provider = String(url.searchParams.get('provider') || '').trim().toLowerCase();
      const limit = Math.max(10, Math.min(120, parseInt(url.searchParams.get('limit') || '80', 10) || 80));
      if (provider === 'spotify' && id) {
        sendJSON(res, await spotifyApi.handleSpotifyAlbumDetail(id, { limit }));
        return;
      }
      if (provider === 'nct' && id) {
        const data = await nct.getNctPlaylist(id);
        const songs = (data.tracks || []).map((t) => normalizeTrackWithProvider(t, 'nct')).filter(Boolean);
        sendJSON(res, { provider: 'nct', album: data.playlist, songs, total: songs.length });
        return;
      }
      if (provider === 'deezer' && id) {
        const data = await deezer.getDeezerAlbum(id);
        const songs = ((data && (data.songs || data.tracks)) || []).map((t) => normalizeTrackWithProvider(t, 'deezer')).filter(Boolean);
        sendJSON(res, { provider: 'deezer', album: (data && data.album) || null, songs, total: songs.length });
        return;
      }
      if (provider === 'jiosaavn' && id) {
        const data = await jiosaavn.getJioSaavnAlbum(id);
        const songs = ((data && (data.songs || data.tracks)) || []).map((t) => normalizeTrackWithProvider(t, 'jiosaavn')).filter(Boolean);
        sendJSON(res, { provider: 'jiosaavn', album: (data && data.album) || null, songs, total: songs.length });
        return;
      }
      if (provider === 'ytmusic' && id) {
        const data = await ytmusic.getYtMusicAlbum(id, { limit });
        const songs = ((data && data.songs) || []).map((t) => normalizeTrackWithProvider(t, 'ytmusic')).filter(Boolean);
        sendJSON(res, {
          provider: 'ytmusic',
          album: (data && data.album) || null,
          songs,
          total: songs.length,
        });
        return;
      }
      sendJSON(res, { provider: provider || 'unknown', id, album: null, songs: [], total: 0 });
    } catch (err) {
      console.error('[AlbumDetail]', err);
      sendJSON(res, { provider: 'unknown', album: null, songs: [], total: 0, error: err.message }, 200);
    }
    return;
  }

  if (pn === '/api/artist/detail') {
    try {
      const id = String(url.searchParams.get('id') || '').trim();
      const name = String(url.searchParams.get('name') || '').trim();
      const limit = Math.max(5, Math.min(50, parseInt(url.searchParams.get('limit') || '20', 10) || 20));
      let songs = [];
      if (name) {
        const resData = await handleUnifiedSearch(name, url.searchParams.get('provider') || 'all', limit, 0);
        songs = resData.songs || [];
      }
      sendJSON(res, {
        id,
        artist: { id, name, avatar: '', brief: '', musicSize: songs.length, albumSize: 0 },
        songs,
      });
    } catch (err) {
      console.error('[ArtistDetail]', err);
      sendJSON(res, { id: '', artist: { id: '', name: '', avatar: '', brief: '' }, songs: [], error: err.message }, 200);
    }
    return;
  }

  // ---------- Proxy ảnh bìa (chống SSRF, đặt Referer theo host) ----------
  if (pn === '/api/cover') {
    try {
      const coverUrl = url.searchParams.get('url');
      if (!coverUrl) {
        res.writeHead(400, { 'Access-Control-Allow-Origin': '*' });
        res.end('Missing cover url');
        return;
      }
      if (!(await isSafePublicHostAndUrl(coverUrl))) {
        res.writeHead(403, { 'Access-Control-Allow-Origin': '*' });
        res.end('Blocked unsafe cover url');
        return;
      }
      const { resp } = await fetchSafeRedirectUrl(coverUrl, coverProxyHeadersFor, 12000);
      const ct = resp.headers.get('content-type') || 'image/jpeg';
      const cl = resp.headers.get('content-length');
      const hdr = {
        'Content-Type': ct,
        'Access-Control-Allow-Origin': '*',
        'Cross-Origin-Resource-Policy': 'cross-origin',
        'Cache-Control': 'public, max-age=86400',
      };
      if (cl) hdr['Content-Length'] = cl;
      res.writeHead(resp.status, hdr);
      if (!resp.body) {
        res.end();
        return;
      }
      const reader = resp.body.getReader();
      let closed = false;
      const onClose = () => {
        closed = true;
        try { Promise.resolve(reader.cancel()).catch(() => {}); } catch (_) {}
      };
      res.once('close', onClose);
      try {
        while (!closed) {
          const c = await readStreamChunkWithTimeout(reader, 12000);
          if (c.done) break;
          res.write(c.value);
        }
      } finally {
        res.removeListener('close', onClose);
      }
      if (!closed) res.end();
    } catch (err) {
      console.error('[Cover]', err && (err.code || err.message));
      const status = err && err.code === 'SSRF_BLOCKED' ? 403 : 502;
      if (!res.headersSent) {
        res.writeHead(status, { 'Access-Control-Allow-Origin': '*' });
        res.end();
      } else {
        try { res.destroy(); } catch (_) {}
      }
    }
    return;
  }

  // ---------- Proxy âm thanh (Range + HLS ffmpeg + chống SSRF) ----------
  if (pn === '/api/audio') {
    try {
      const audioUrl = url.searchParams.get('url');
      if (!audioUrl) {
        res.writeHead(400, { 'Access-Control-Allow-Origin': '*' });
        res.end('Missing url');
        return;
      }
      let parsedAudioUrl;
      try {
        parsedAudioUrl = new URL(audioUrl);
      } catch (_) {
        res.writeHead(400, { 'Access-Control-Allow-Origin': '*' });
        res.end('Invalid url');
        return;
      }
      if (!(await isSafePublicHostAndUrl(parsedAudioUrl.toString()))) {
        res.writeHead(403, { 'Access-Control-Allow-Origin': '*' });
        res.end('Blocked unsafe audio url');
        return;
      }

      const protocolParam = url.searchParams.get('protocol') || '';
      if (isHlsStreamRequest(audioUrl, protocolParam)) {
        await streamHlsViaFfmpeg(audioUrl, req, res);
        return;
      }

      const isLiveParam = url.searchParams.get('live') === '1';
      const range = isLiveParam ? '' : (req.headers.range || '');
      const { resp: up, finalUrl } = await fetchSafeRedirectUrl(
        audioUrl,
        (u) => Object.assign({}, audioProxyHeadersFor(u, range), isLiveParam ? { 'Icy-MetaData': '0' } : {}),
        AUDIO_CONNECT_TIMEOUT_MS
      );

      const upContentType = String(up.headers.get('content-type') || '');
      const cl = up.headers.get('content-length');
      const cr = up.headers.get('content-range');
      const isIcyOrLiveStream = Boolean(
        isLiveParam ||
        (!cl && (
          up.headers.get('icy-metaint') ||
          up.headers.get('icy-name') ||
          up.headers.get('icy-br') ||
          /^audio\/(?:mpeg|aac|aacp|ogg|opus)/i.test(upContentType)
        ))
      );
      const out = {
        'Content-Type': audioContentTypeForUrl(finalUrl || audioUrl, upContentType),
        'Access-Control-Allow-Origin': '*',
        'Accept-Ranges': isIcyOrLiveStream && !cl ? 'none' : 'bytes',
        'Cache-Control': 'no-store',
      };
      const icyName = up.headers.get('icy-name');
      if (icyName) out['icy-name'] = icyName;
      if (cl) out['Content-Length'] = cl;
      if (cr) out['Content-Range'] = cr;
      const chunkTimeoutMs = isIcyOrLiveStream ? Math.max(AUDIO_CHUNK_TIMEOUT_MS, 45000) : AUDIO_CHUNK_TIMEOUT_MS;

      res.writeHead(up.status, out);
      if (!up.body) {
        res.end();
        return;
      }

      const reader = up.body.getReader();
      let clientClosed = false;
      let streamCompleted = false;
      let readerCancelled = false;
      let notifyClose = null;
      const cancelReaderOnce = () => {
        if (readerCancelled) return;
        readerCancelled = true;
        try {
          return Promise.resolve(reader.cancel()).catch(() => {});
        } catch (_) {}
      };
      const closeReader = () => {
        clientClosed = true;
        if (notifyClose) notifyClose();
        cancelReaderOnce();
      };
      res.once('close', closeReader);
      res.once('error', closeReader);
      try {
        while (!clientClosed) {
          const c = await readStreamChunkWithTimeout(reader, chunkTimeoutMs);
          if (c.done) {
            streamCompleted = true;
            break;
          }
          if (clientClosed || res.destroyed || res.writableEnded) break;
          const canContinue = res.write(c.value);
          if (!canContinue && !clientClosed && !res.destroyed && !res.writableEnded) {
            await new Promise((resolve) => {
              let settled = false;
              const onDrain = () => done();
              const done = () => {
                if (settled) return;
                settled = true;
                res.removeListener('drain', onDrain);
                notifyClose = null;
                resolve();
              };
              notifyClose = done;
              res.once('drain', onDrain);
            });
          }
        }
      } finally {
        notifyClose = null;
        res.removeListener('close', closeReader);
        res.removeListener('error', closeReader);
        if (!streamCompleted) {
          await cancelReaderOnce();
        }
      }
      if (clientClosed) return;
      res.end();
    } catch (err) {
      console.error('[Audio]', err && (err.code || err.name || err.message || 'AUDIO_PROXY_FAILED'));
      if (res.headersSent) {
        try { res.destroy(); } catch (_) {}
      } else {
        const status = err && err.code === 'SSRF_BLOCKED'
          ? (Number(err.statusCode) || 403)
          : (err && err.name === 'AbortError' ? 504 : 502);
        res.writeHead(status, { 'Cache-Control': 'no-store', 'Access-Control-Allow-Origin': '*' });
        res.end(err && err.code === 'SSRF_BLOCKED' ? (err.message || 'Blocked unsafe audio url') : undefined);
      }
    }
    return;
  }

  // ---------- Gói module giao diện chính ----------
  if (pn === '/api/bundle/index-modules.js') {
    if (req.method !== 'GET' && req.method !== 'HEAD') {
      res.writeHead(405, {
        'Allow': 'GET, HEAD',
        'Content-Type': 'text/plain; charset=utf-8',
      });
      res.end('Method Not Allowed');
      return;
    }
    try {
      const bundle = await getIndexModuleBundle();
      const ifNoneMatch = String(req.headers['if-none-match'] || '').trim();
      const etagMatches = ifNoneMatch === bundle.etag
        || (ifNoneMatch.includes(',') && ifNoneMatch.split(',').map((item) => item.trim()).includes(bundle.etag));
      if (etagMatches) {
        res.writeHead(304, {
          'ETag': bundle.etag,
          'Cache-Control': 'public, max-age=3600',
        });
        res.end();
        return;
      }
      res.writeHead(200, {
        'Content-Type': 'application/javascript; charset=utf-8',
        'Content-Length': bundle.buffer.length,
        'ETag': bundle.etag,
        'Cache-Control': 'public, max-age=3600',
      });
      res.end(req.method === 'HEAD' ? undefined : bundle.buffer);
    } catch (err) {
      console.error('[Bundle]', err && (err.message || err));
      res.writeHead(500, { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store' });
      res.end('Failed to build index module bundle');
    }
    return;
  }

  // ---------- Tài nguyên tĩnh ----------
  if (pn === '/favicon.ico') {
    serveStatic(res, path.join(__dirname, 'build', 'icon.ico'));
    return;
  }

  const filePath = pn === '/' ? '/index.html' : pn;
  serveStatic(res, path.join(PUBLIC_DIR, filePath));
});

server.listen(PORT, HOST, () => {
  const actualPort = (server.address() && server.address().port) || PORT;
  console.log('======================================================');
  console.log(' Mineradio Server  →  http://localhost:' + actualPort);
  console.log(' Nguồn phát: YouTube Music / SoundCloud / NhacCuaTui / LRCLIB / Spotify');
  console.log('======================================================');
});

server.on('close', () => {
  hlsProxySessions.clear();
  if (hlsSafeProxyServer) {
    try { hlsSafeProxyServer.close(); } catch (_) {}
    hlsSafeProxyServer = null;
    hlsSafeProxyListenPromise = null;
  }
});

server.clearAllLoginCredentials = clearAllRuntimeLoginCredentials;
server._test = {
  isSafePublicHttpUrl,
  isSafePublicHostAndUrl,
  fetchSafeRedirectUrl,
  validateHlsManifestSafety,
  buildHlsFfmpegArgs,
  rewriteHlsManifestForProxy,
  createHlsProxySessionUrl,
  hlsProxySessions,
  resolveFfmpegBinary,
  sendAudioBuffer,
  hlsAudioCache,
  getCachedHlsAudio,
  setCachedHlsAudio,
  audioProxyHeadersFor,
  coverProxyHeadersFor,
  audioContentTypeForUrl,
  formatLyricContract,
  resolveSafeIndexModulePath,
  parseIndexLoaderModulePaths,
  getIndexModuleBundle,
  resetIndexModuleBundleCache,
};

module.exports = server;
