function songFromListenRecord(record) {
  if (!record) return null;
  var provider = typeof songProviderKey === 'function'
    ? songProviderKey({ provider: record.provider || record.sourceKey, source: record.sourceKey, type: record.type })
    : (record.provider || record.sourceKey || 'ytmusic');
  return {
    provider: provider,
    source: provider,
    type: record.type === 'podcast' || record.type === 'local' ? record.type : 'song',
    id: record.id || record.providerSongId || record.key || '',
    providerSongId: record.providerSongId || '',
    spotifyId: record.spotifyId || '',
    spotifyUri: record.uri || '',
    name: record.name || 'Nghe tiếp',
    artist: record.artist || '',
    cover: record.cover || '',
  };
}
async function playHomeRecent(record) {
  record = record || homeListenSummary().recent;
  if (!record) {
    showToast('Chưa có lịch sử nghe nhạc');
    return;
  }
  var song = songFromListenRecord(record);
  if (!song || !song.id) {
    runHomeSearch(record.name || '');
    return;
  }
  activeRadioContext = null;
  playQueue = [cloneSong(song)];
  currentIdx = 0;
  safeRenderQueuePanel('home-recent-song');
  safeShelfRebuild('home-recent-song', true);
  forcePlaybackControlsInteractive();
  await playQueueAt(0);
}
function openHomeInsight() {
  var summary = homeListenSummary();
  if (summary.topArtist && summary.topArtist.name) {
    runHomeSearch(summary.topArtist.name);
    return;
  }
  if (summary.topSong && summary.topSong.name) {
    runHomeSearch(summary.topSong.name);
    return;
  }
  showToast('Nghe thêm vài bài để tạo hồ sơ sở thích');
}
function handleHomeTileClick(index) {
  var row = document.getElementById('home-tile-row');
  var item = row && row._homeTiles && row._homeTiles[index];
  if (!item) return;
  if (item.kind === 'recent') playHomeRecent(item.record);
  else if (item.kind === 'profile') openHomeInsight();
  else if (item.kind === 'song') playHomeSong(item.index);
  else if (item.kind === 'login') showLoginModal({ source: 'home-tile' });
  else if (item.kind === 'local') openHomeLocalImport();
  else if (item.kind === 'guide') openHomeProductGuide();
  else if (item.kind === 'playlist') openHomePlaylist(item.index);
  else if (item.kind === 'podcast') openHomePodcast(item.index);
  else if (item.kind === 'podcastSearch') { setSearchMode('podcast'); loadPodcastHot(); }
  else if (item.kind === 'library') openHomeLibrary();
  else runHomeSearch(item.query || item.title || '');
}
