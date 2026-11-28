function normalizeBuiltInPlaylistRows(rows) {
  return (Array.isArray(rows) ? rows : []).map(function (playlist) {
    return Object.assign({}, playlist, {
      provider: 'mineradio',
      source: 'mineradio',
      builtin: true,
      creator: playlist.creator || 'Mineradio',
      shelfPane: 'mine',
      subscribed: false
    });
  }).filter(function (playlist) { return !!playlist.id; });
}

function applyBuiltInPlaylistSnapshot(result, opts) {
  opts = opts || {};
  if (!result || result.ok !== true) return false;
  builtInPlaylists = normalizeBuiltInPlaylistRows(result.playlists);
  if (typeof rebuildUserPlaylistsFromCatalog === 'function') {
    rebuildUserPlaylistsFromCatalog({
      animate: !!opts.animate,
      preserveScroll: opts.preserveScroll !== false,
      reason: opts.reason || 'built-in-playlists'
    });
  } else {
    userPlaylists = builtInPlaylists.concat(spotifyPlaylists || []);
    playlistCatalogRevision += 1;
  }
  return true;
}

function builtInPlaylistApiAvailable() {
  return !!(window.desktopWindow && typeof window.desktopWindow.listBuiltInPlaylists === 'function');
}

function builtInPlaylistErrorMessage(result, fallback) {
  var code = String(result && result.error || '');
  if (code === 'BUILT_IN_PLAYLIST_LIMIT_REACHED') return 'Đã đạt giới hạn số lượng playlist tích hợp';
  if (code === 'BUILT_IN_PLAYLIST_TRACK_LIMIT_REACHED') return 'Playlist tích hợp này đã đầy';
  if (code === 'BUILT_IN_PLAYLIST_INDEX_TOO_LARGE') return 'Dữ liệu playlist tích hợp đã đạt giới hạn lưu trữ';
  if (code === 'BUILT_IN_PLAYLIST_TRACK_INVALID') return 'Bài hát này thiếu mã nguồn phát hợp lệ để lưu';
  if (code === 'BUILT_IN_PLAYLIST_NOT_FOUND') return 'Playlist tích hợp không còn tồn tại';
  return fallback || 'Thao tác playlist tích hợp thất bại';
}

function refreshBuiltInPlaylists(force) {
  if (!builtInPlaylistApiAvailable()) return Promise.resolve(false);
  if (builtInPlaylistLoadPromise && !force) return builtInPlaylistLoadPromise;
  var request = window.desktopWindow.listBuiltInPlaylists().then(function (result) {
    if (!result || result.ok !== true) throw new Error(result && result.error || 'BUILT_IN_PLAYLIST_READ_FAILED');
    applyBuiltInPlaylistSnapshot(result, { preserveScroll: true, reason: 'built-in-playlists-refresh' });
    return true;
  }).catch(function (error) {
    console.warn('[BuiltInPlaylists]', error);
    return false;
  }).finally(function () {
    if (builtInPlaylistLoadPromise === request) builtInPlaylistLoadPromise = null;
  });
  builtInPlaylistLoadPromise = request;
  return request;
}

async function builtInPlaylistTracksPage(id, options) {
  if (!builtInPlaylistApiAvailable() || typeof window.desktopWindow.readBuiltInPlaylist !== 'function') {
    return { ok: false, playlist: null, tracks: [], total: 0, hasMore: false, error: 'BUILT_IN_PLAYLIST_UNAVAILABLE' };
  }
  return window.desktopWindow.readBuiltInPlaylist(String(id || ''), options || {});
}

async function createBuiltInPlaylist(name, initialTrack) {
  name = String(name || '').trim();
  if (!name) {
    if (typeof showToast === 'function') showToast('Vui lòng nhập tên playlist');
    return null;
  }
  if (!builtInPlaylistApiAvailable() || typeof window.desktopWindow.createBuiltInPlaylist !== 'function') {
    if (typeof showToast === 'function') showToast('Môi trường hiện tại không hỗ trợ lưu playlist tích hợp');
    return null;
  }
  var result = await window.desktopWindow.createBuiltInPlaylist(name);
  if (!result || result.ok !== true || !result.playlist) {
    if (typeof showToast === 'function') showToast(builtInPlaylistErrorMessage(result, 'Tạo playlist thất bại'));
    return null;
  }
  applyBuiltInPlaylistSnapshot(result, { animate: true, reason: 'built-in-playlist-create' });
  if (initialTrack) {
    var added = await addTrackToBuiltInPlaylist(result.playlist.id, initialTrack, { silentSuccess: true });
    if (!added) return result.playlist;
  }
  if (typeof showToast === 'function') showToast('Đã tạo playlist tích hợp');
  return result.playlist;
}

function promptCreateBuiltInPlaylist() {
  var name = window.prompt('Tạo playlist Mineradio mới', 'Playlist của tôi');
  if (name == null) return;
  createBuiltInPlaylist(name).catch(function (error) {
    console.warn('[BuiltInPlaylistCreate]', error);
    if (typeof showToast === 'function') showToast('Tạo playlist thất bại');
  });
}

async function addTrackToBuiltInPlaylist(id, track, opts) {
  opts = opts || {};
  if (!builtInPlaylistApiAvailable() || typeof window.desktopWindow.addBuiltInPlaylistTrack !== 'function') return false;
  var result = await window.desktopWindow.addBuiltInPlaylistTrack(String(id || ''), track || {});
  if (!result || result.ok !== true) {
    if (typeof showToast === 'function') showToast(builtInPlaylistErrorMessage(result, 'Thêm vào playlist thất bại'));
    return false;
  }
  applyBuiltInPlaylistSnapshot(result, { preserveScroll: true, reason: 'built-in-playlist-add-track' });
  if (typeof showToast === 'function' && !opts.silentSuccess) showToast(result.duplicate ? 'Bài hát đã có trong playlist này' : 'Đã thêm vào playlist');
  return result.duplicate ? 'duplicate' : true;
}

async function removeTrackFromBuiltInPlaylist(id, index) {
  if (!builtInPlaylistApiAvailable() || typeof window.desktopWindow.removeBuiltInPlaylistTrack !== 'function') return false;
  var result = await window.desktopWindow.removeBuiltInPlaylistTrack(String(id || ''), Number(index));
  if (!result || result.ok !== true) {
    if (typeof showToast === 'function') showToast(builtInPlaylistErrorMessage(result, 'Xóa bài hát thất bại'));
    return false;
  }
  if (playlistPanelDetailState && playlistPanelDetailState.key === 'mineradio:' + String(id || '')) {
    playlistPanelDetailState.tracks.splice(Number(index), 1);
    playlistPanelDetailState.total = Math.max(0, playlistPanelDetailState.tracks.length);
    playlistPanelDetailState.nextOffset = playlistPanelDetailState.tracks.length;
    playlistPanelDetailState.hasMore = false;
  }
  applyBuiltInPlaylistSnapshot(result, { preserveScroll: true, reason: 'built-in-playlist-remove-track' });
  if (typeof showToast === 'function') showToast('Đã xóa khỏi playlist');
  return true;
}

async function renameBuiltInPlaylist(id, currentName) {
  var name = window.prompt('Đổi tên playlist', String(currentName || ''));
  if (name == null || !String(name).trim()) return false;
  var result = await window.desktopWindow.renameBuiltInPlaylist(String(id || ''), String(name).trim());
  if (!result || result.ok !== true) {
    if (typeof showToast === 'function') showToast(builtInPlaylistErrorMessage(result, 'Đổi tên thất bại'));
    return false;
  }
  if (playlistPanelDetailState && playlistPanelDetailState.key === 'mineradio:' + String(id || '') && playlistPanelDetailState.playlist) {
    playlistPanelDetailState.playlist.name = String(name).trim();
  }
  applyBuiltInPlaylistSnapshot(result, { preserveScroll: true, reason: 'built-in-playlist-rename' });
  if (typeof showToast === 'function') showToast('Đã đổi tên playlist');
  return true;
}

async function deleteBuiltInPlaylist(id, currentName) {
  if (!window.confirm('Xóa playlist "' + String(currentName || 'Chưa đặt tên') + '"?\nChỉ xóa danh sách phát, không xóa bài hát hoặc tệp cục bộ.')) return false;
  var result = await window.desktopWindow.deleteBuiltInPlaylist(String(id || ''));
  if (!result || result.ok !== true) {
    if (typeof showToast === 'function') showToast(builtInPlaylistErrorMessage(result, 'Xóa playlist thất bại'));
    return false;
  }
  if (playlistPanelDetailState && playlistPanelDetailState.key === 'mineradio:' + String(id || '')) {
    cancelPlaylistPanelDetailRequest();
    playlistPanelDetailState.key = '';
    playlistPanelDetailState.tracks = [];
    playlistPanelDetailState.playlist = null;
  }
  applyBuiltInPlaylistSnapshot(result, { preserveScroll: true, reason: 'built-in-playlist-delete' });
  if (typeof showToast === 'function') showToast('Đã xóa playlist');
  return true;
}
