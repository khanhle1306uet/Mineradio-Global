const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');

const { BuiltInPlaylistLibrary } = require('../desktop/built-in-playlist-library');

test('built-in playlists persist mixed-provider songs without changing their source', async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'mineradio-built-in-playlists-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const library = new BuiltInPlaylistLibrary({ userDataPath: root });

  const created = await library.create('Bộ sưu tập đa nền tảng');
  const id = created.playlist.id;
  assert.match(id, /^[a-f0-9]{24}$/);

  await library.addTrack(id, { provider: 'ytmusic', id: 'yt-1001', videoId: 'yt-1001', name: 'Bài hát YouTube Music', artist: 'A', cover: 'https://example.com/yt.jpg' });
  await library.addTrack(id, { provider: 'soundcloud', id: 'sc-1', permalink: 'https://soundcloud.com/artist/sc-1', name: 'Bài hát SoundCloud', artist: 'B' });
  await library.addTrack(id, { provider: 'nct', id: 'nct-1', nctKey: 'NCTKEY1', name: 'Bài hát NhacCuaTui', artist: 'C' });
  await library.addTrack(id, { provider: 'spotify', id: 'sp-1', spotifyId: 'sp-1', name: 'Bài hát Spotify', artist: 'D' });
  await library.addTrack(id, { provider: 'local', id: 'local:0123456789abcdef01234567', localFileId: '0123456789abcdef01234567', localKey: '0123456789abcdef01234567', localUrl: 'mineradio-local://audio/0123456789abcdef01234567?cap=test', name: 'Nhạc cục bộ', artist: 'E' });

  const duplicate = await library.addTrack(id, { provider: 'nct', nctKey: 'NCTKEY1', name: 'Cùng bài NhacCuaTui', artist: 'C' });
  assert.equal(duplicate.duplicate, true);
  assert.equal(duplicate.playlist.trackCount, 5);

  const firstPage = library.page(id, { offset: 0, limit: 3 });
  assert.deepEqual(firstPage.tracks.map((track) => track.provider), ['ytmusic', 'soundcloud', 'nct']);
  assert.equal(firstPage.hasMore, true);
  assert.equal(firstPage.total, 5);
  assert.equal(firstPage.tracks[0].videoId, 'yt-1001');
  assert.equal(firstPage.tracks[2].nctKey, 'NCTKEY1');

  const restored = new BuiltInPlaylistLibrary({ userDataPath: root });
  const restoredPage = restored.page(id, { offset: 3, limit: 10 });
  assert.deepEqual(restoredPage.tracks.map((track) => track.provider), ['spotify', 'local']);
  assert.equal(restored.listSync().playlists[0].cover, 'https://example.com/yt.jpg');

  await restored.rename(id, 'Tuyển tập hay nghe');
  await restored.reorderTrack(id, 4, 0);
  assert.equal(restored.page(id, { limit: 1 }).tracks[0].provider, 'local');
  await restored.removeTrack(id, 0);
  assert.equal(restored.page(id, { limit: 20 }).total, 4);

  for (const legacyProvider of ['netease', 'qq', 'kugou', 'qishui']) {
    await assert.rejects(
      () => restored.addTrack(id, { provider: legacyProvider, id: 'legacy-1', name: 'Nguồn cũ đã loại bỏ' }),
      /BUILT_IN_PLAYLIST_TRACK_INVALID/
    );
  }
  await restored.delete(id);
  assert.equal(restored.listSync().count, 0);
});

test('Electron and renderer wiring exposes built-in playlists in collection, panel, queue and shelf', () => {
  const appRoot = path.join(__dirname, '..');
  const main = fs.readFileSync(path.join(appRoot, 'desktop', 'main.js'), 'utf8');
  const preload = fs.readFileSync(path.join(appRoot, 'desktop', 'preload.js'), 'utf8');
  const loader = fs.readFileSync(path.join(appRoot, 'public', 'js', 'index-loader.js'), 'utf8');
  const builtInRenderer = fs.readFileSync(path.join(appRoot, 'public', 'js', 'modules', '06-lyrics', '00-built-in-playlists.js'), 'utf8');
  const panel = fs.readFileSync(path.join(appRoot, 'public', 'js', 'modules', '06-lyrics', '02-playlist-detail.js'), 'utf8');
  const loaders = fs.readFileSync(path.join(appRoot, 'public', 'js', 'modules', '06-lyrics', '03-podcast-playlist-loaders.js'), 'utf8');
  const collect = fs.readFileSync(path.join(appRoot, 'public', 'js', 'modules', '05-playback', '06-track-detail-lyrics-actions.js'), 'utf8');
  const shelf = fs.readFileSync(path.join(appRoot, 'public', 'js', 'modules', '04-shelf', '01-manager-core.js'), 'utf8');
  const shelfContent = fs.readFileSync(path.join(appRoot, 'public', 'js', 'modules', '04-shelf', '03-content-list-manager.js'), 'utf8');

  assert.match(main, /new BuiltInPlaylistLibrary\(\{ userDataPath: STABLE_USER_DATA_PATH \}\)/);
  assert.match(main, /mineradio-built-in-playlist-add-track/);
  assert.match(preload, /listBuiltInPlaylists/);
  assert.match(preload, /addBuiltInPlaylistTrack/);
  assert.match(loader, /06-lyrics\/00-built-in-playlists\.js/);
  assert.match(builtInRenderer, /function addTrackToBuiltInPlaylist/);
  assert.match(panel, /Danh sách tích hợp Mineradio/);
  assert.match(panel, /fetchPlaylistTracksPage/);
  assert.match(loaders, /mineradio:/);
  assert.match(collect, /Trộn mọi nền tảng/);
  assert.doesNotMatch(collect, /function openCollectModal\(song\)[\s\S]{0,240}ensureLoggedInForAction/);
  assert.match(shelf, /provider === 'mineradio'/);
  assert.match(shelfContent, /builtInPlaylistTracksPage/);
});
