'use strict';

const assert = require('assert');
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..');
const server = fs.readFileSync(path.join(root, 'server.js'), 'utf8');
const listenStats = fs.readFileSync(
  path.join(root, 'public', 'js', 'modules', '05-playback', '02-listen-stats.js'),
  'utf8'
);
const accountActions = fs.readFileSync(
  path.join(root, 'public', 'js', 'modules', '05-playback', '06-track-detail-lyrics-actions.js'),
  'utf8'
);
const playlistDetail = fs.readFileSync(
  path.join(root, 'public', 'js', 'modules', '06-lyrics', '02-playlist-detail.js'),
  'utf8'
);

assert(
  /snapshot\.provider\s*\|\|\s*snapshot\.sourceKey\s*\|\|\s*snapshot\.resolvedPlaybackProvider/.test(listenStats),
  'listen reports must follow the song account provider before a matched playback source'
);
assert(
  /body\.provider\s*\|\|\s*song\.provider\s*\|\|\s*song\.source\s*\|\|\s*song\.sourceKey\s*\|\|\s*song\.type\s*\|\|\s*song\.resolvedPlaybackProvider/.test(server),
  'the server must preserve account-provider affinity for listen reports'
);
assert(
  /fetch\('\/api\/listen\/report'/.test(listenStats)
    && /mineradio-listen-rollup-v2/.test(listenStats)
    && /sessionId:\s*createListenSessionId\(\)/.test(listenStats),
  'local rollup and idempotent listen reporting must stay connected'
);

[
  '/api/platform/capabilities',
  '/api/spotify/song/like',
  '/api/spotify/album/like',
  '/api/spotify/playlist/add-song',
  '/api/spotify/playlist/create',
  '/api/spotify/playlist/collect',
  '/api/spotify/playlist/tracks',
  '/api/spotify/album/detail',
  '/api/listen/report',
].forEach(endpoint => {
  assert(server.includes(endpoint), `server route missing: ${endpoint}`);
});

assert(
  /ytmusic:\s*\{\s*playlists:\s*true,\s*search:\s*true/.test(server)
    && /soundcloud:\s*\{\s*playlists:\s*true,\s*search:\s*true/.test(server)
    && /nct:\s*\{\s*playlists:\s*true,\s*search:\s*true/.test(server)
    && /spotify:\s*\{\s*playlists:\s*true,\s*search:\s*true/.test(server),
  'platform capabilities must declare ytmusic, soundcloud, nct, and spotify'
);
assert(
  /accountDurationSync:\s*'local-only'/.test(server)
    && /platformSubmitted:\s*false/.test(server),
  'listen-time capability responses must truthfully report local-only persistence'
);
assert(
  /provider\s*\+\s*':'\s*\+\s*id/.test(accountActions),
  'liked-state identity must remain provider scoped'
);
assert(
  /\/api\/spotify\/playlist\/collect/.test(playlistDetail),
  'playlist collection must remain wired for Spotify'
);

console.log('[OK] Platform account actions, provider-affine listen reports, and truthful duration-sync boundaries are guarded.');
