function currentCoverSong() {
  if (currentIdx >= 0 && playQueue[currentIdx]) return playQueue[currentIdx];
  return currentLocalSong || null;
}
function songDurationLabel(song) {
  var sec = playbackDurationFromSong(song);
  if (!sec && audio && isFinite(audio.duration) && audio.duration > 0) sec = audio.duration;
  if (!sec) return 'Không rõ';
  return formatProgramTime(sec);
}
function songSourceLabel(song) {
  if (!song) return 'Không rõ';
  if (song.type === 'podcast' || song.source === 'podcast') return 'Podcast';
  var key = typeof songProviderKey === 'function'
    ? songProviderKey(song)
    : String(song.provider || song.source || song.type || 'ytmusic').toLowerCase();
  if (key === 'spotify') return 'Spotify';
  if (key === 'soundcloud') return 'SoundCloud';
  if (key === 'nct') return 'NhacCuaTui';
  if (key === 'local') return 'Nhạc cục bộ';
  return 'YouTube Music';
}
function detailRow(label, value) {
  value = value == null || value === '' ? 'Không rõ' : value;
  return '<div class="detail-k">' + escHtml(label) + '</div><div class="detail-v">' + escHtml(String(value)) + '</div>';
}
function currentArtistNames(song) {
  var text = String((song && song.artist) || '').trim();
  if (!text) return [];
  return text.split(/\s*\/\s*|\s*,\s*|、/).map(function (s) { return s.trim(); }).filter(Boolean);
}
var trackDetailSeq = 0;
var detailArtistSongs = [];
var detailAlbumSongs = [];
var detailAlbumContext = null;
var detailAlbumGaplessEnabled = true;
var detailAlbumGaplessUserTouched = false;
var detailAlbumCollectionState = Object.create(null);
var detailCommentSong = null;
var detailCommentSubmitBusy = false;
function normalizeArtistNameForMatch(name) {
  return String(name || '')
    .toLowerCase()
    .replace(/[\s·・,，、/\\|&＋+_-]+/g, '')
    .replace(/[()（）\[\]【】"'“”‘’]/g, '');
}
function artistNameMatches(expectedNames, actualName) {
  var actual = normalizeArtistNameForMatch(actualName);
  if (!actual) return false;
  return (expectedNames || []).some(function (name) {
    var expected = normalizeArtistNameForMatch(name);
    return expected && (expected === actual || expected.indexOf(actual) >= 0 || actual.indexOf(expected) >= 0);
  });
}
function currentArtistId(song) {
  if (!song) return '';
  if (!isCloudSong(song)) return '';
  if (song.artistId) return String(song.artistId);
  if (song.channelId) return String(song.channelId);
  var artists = song.artists || [];
  for (var i = 0; i < artists.length; i++) {
    if (artists[i] && artists[i].id) return String(artists[i].id);
  }
  return '';
}
function currentAlbumKey(song) {
  if (!song) return '';
  var provider = songProviderKey(song);
  var albumId = song.albumId || song.album_id || song.spotifyAlbumId || '';
  return albumId ? (provider + ':' + albumId) : '';
}
function albumDetailUrlForSong(song) {
  var provider = songProviderKey(song);
  var albumId = song && (song.albumId || song.album_id || song.spotifyAlbumId || '');
  if (!albumId) return '';
  if (provider === 'spotify') {
    return '/api/spotify/album/detail?id=' + encodeURIComponent(albumId) + '&limit=100';
  }
  if (provider === 'ytmusic' || provider === 'nct') {
    return '/api/album/detail?provider=' + encodeURIComponent(provider) + '&id=' + encodeURIComponent(albumId) + '&limit=120';
  }
  return '';
}
function albumDetailMissingText(song) {
  var provider = songProviderKey(song);
  if (provider === 'soundcloud' || provider === 'local') {
    return 'Nguồn ' + songSourceLabel(song) + ' hiện chưa hỗ trợ xem chi tiết album.';
  }
  return 'Bài hát hiện tại chưa có mã album khả dụng để mở chi tiết.';
}
function albumCollectionConfig(song) {
  var provider = songProviderKey(song);
  var albumId = song && (song.albumId || song.album_id || song.spotifyAlbumId || '');
  if (!albumId) return null;
  if (provider === 'spotify') return { provider: provider, id: String(albumId), endpoint: '/api/spotify/album/like', field: 'like', label: 'Spotify' };
  return null;
}
function albumCollectionKey(song) {
  var config = albumCollectionConfig(song);
  return config ? (config.provider + ':' + config.id) : '';
}
function renderAlbumCollectionButton(song) {
  var config = albumCollectionConfig(song);
  if (!config) return '';
  var key = albumCollectionKey(song);
  var collected = !!detailAlbumCollectionState[key];
  return '<button id="album-collection-toggle" class="detail-action-toggle' + (collected ? ' on' : '') + '" type="button" onclick="toggleAlbumCollection()">' +
    (collected ? 'Đã lưu album' : 'Lưu album') +
    '</button>';
}
function syncAlbumCollectionButton(song) {
  song = song || detailCommentSong || currentCoverSong();
  var btn = document.getElementById('album-collection-toggle');
  if (!btn) return;
  var collected = !!detailAlbumCollectionState[albumCollectionKey(song)];
  btn.classList.toggle('on', collected);
  btn.textContent = collected ? 'Đã lưu album' : 'Lưu album';
}
function syncAlbumCollectionState(song) {
  var config = albumCollectionConfig(song);
  if (!config || !isSongAccountLoggedIn(config.provider)) return;
  if (config.provider !== 'spotify') return;
  var url = '/api/spotify/album/like/check?ids=' + encodeURIComponent(config.id);
  apiJson(url).then(function (result) {
    if (!result || result.error || !result.liked) return;
    detailAlbumCollectionState[albumCollectionKey(song)] = !!result.liked[config.id];
    syncAlbumCollectionButton(song);
  }).catch(function () {});
}
async function toggleAlbumCollection() {
  var song = detailCommentSong || currentCoverSong();
  var config = albumCollectionConfig(song);
  if (!config) { showToast('Nền tảng hiện tại chưa hỗ trợ lưu album'); return; }
  if (!ensureLoggedInForAction(config.provider)) return;
  var key = albumCollectionKey(song);
  var next = !detailAlbumCollectionState[key];
  var payload = { id: config.id, albumId: config.id };
  payload[config.field] = next;
  var btn = document.getElementById('album-collection-toggle');
  if (btn) btn.classList.add('busy');
  try {
    var result = await apiJson(config.endpoint, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    if (!result || result.error || result.success === false) throw new Error(result && (result.message || result.error) || 'ALBUM_COLLECTION_FAILED');
    detailAlbumCollectionState[key] = next;
    syncAlbumCollectionButton(song);
    showToast(next ? ('Đã lưu album vào ' + config.label) : 'Đã bỏ lưu album');
  } catch (err) {
    showToast(/SCOPE|PERMISSION/i.test(String(err && err.message || ''))
      ? 'Vui lòng cấp quyền lại trước khi lưu album'
      : 'Lưu album thất bại');
  } finally {
    if (btn) btn.classList.remove('busy');
  }
}
function renderAlbumGaplessButton() {
  return '<button id="album-gapless-toggle" class="detail-action-toggle' + (detailAlbumGaplessEnabled ? ' on' : '') + '" type="button" onclick="toggleAlbumGaplessPlayback()">' +
    (detailAlbumGaplessEnabled ? 'Phát liền mạch: Bật' : 'Phát liền mạch: Tắt') +
    '</button>';
}
function syncAlbumGaplessButton() {
  var btn = document.getElementById('album-gapless-toggle');
  if (!btn) return;
  btn.classList.toggle('on', detailAlbumGaplessEnabled);
  btn.textContent = detailAlbumGaplessEnabled ? 'Phát liền mạch: Bật' : 'Phát liền mạch: Tắt';
}
function toggleAlbumGaplessPlayback() {
  detailAlbumGaplessUserTouched = true;
  detailAlbumGaplessEnabled = !detailAlbumGaplessEnabled;
  if (typeof setAlbumGaplessPlaybackContext === 'function') {
    setAlbumGaplessPlaybackContext(detailAlbumGaplessEnabled, detailAlbumContext, { userToggle: true });
  }
  syncAlbumGaplessButton();
  showToast(detailAlbumGaplessEnabled ? 'Đã bật phát liền mạch theo album' : 'Đã tắt phát liền mạch theo album');
}
function tagAlbumSongsForGapless(songs, context) {
  var albumKey = context && context.albumKey || '';
  return (songs || []).map(function (song, i) {
    var copy = cloneSong(song);
    copy.__albumGaplessKey = albumKey;
    copy.__albumTrackIndex = i;
    return copy;
  });
}
function renderAlbumSongList(songs) {
  detailAlbumSongs = (songs || []).map(cloneSong);
  if (!detailAlbumSongs.length) return '<div class="detail-empty">Chưa có bài hát nào trong album</div>';
  return '<div class="detail-scroll">' + detailAlbumSongs.map(function (s, i) {
    var cover = songCoverSrc(s, 80);
    var safeCover = cover ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(cover) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(cover).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(cover) : String(cover)).replace(/"/g, '&quot;'))) : '';
    var coverHtml = safeCover ? '<img class="artist-song-cover" src="' + safeCover + '" alt="" onerror="this.style.opacity=0.18">' : '<div class="artist-song-cover"></div>';
    var actionsHtml = '<div class="artist-song-actions">' +
      '<button class="artist-song-action collect" type="button" title="Lưu vào danh sách phát" aria-label="Lưu vào danh sách phát" onclick="event.stopPropagation();collectAlbumDetailSong(' + i + ')">' + artistCollectTrayIconSvg() + '</button>' +
      '<button class="artist-song-action next" type="button" title="Phát tiếp theo" aria-label="Phát tiếp theo" onclick="event.stopPropagation();queueAlbumDetailSongNext(' + i + ')">' + artistNextPlusIconSvg() + '</button>' +
      '</div>';
    return '<div class="artist-song-item" onclick="playAlbumDetailSong(' + i + ')">' +
      '<div class="artist-song-rank">' + String(i + 1).padStart(2, '0') + '</div>' +
      coverHtml +
      '<div class="artist-song-main"><div class="artist-song-name">' + escHtml(s.name || '') + '</div>' +
      '<div class="artist-song-meta">' + escHtml((s.artist || 'Nghệ sĩ chưa rõ') + (s.duration ? (' · ' + songDurationLabel(s)) : '')) + '</div></div>' +
      actionsHtml +
      '</div>';
  }).join('') + '</div>';
}
function playAlbumDetailSong(i) {
  var song = detailAlbumSongs[i];
  if (!song) return;
  var taggedSongs = tagAlbumSongsForGapless(detailAlbumSongs, detailAlbumContext);
  playQueue = taggedSongs;
  currentIdx = i;
  if (typeof setAlbumGaplessPlaybackContext === 'function') {
    setAlbumGaplessPlaybackContext(detailAlbumGaplessEnabled, detailAlbumContext);
  }
  safeRenderQueuePanel('album-detail-play');
  safeShelfRebuild('album-detail-play', true);
  closeTrackDetailModal();
  playQueueAt(i, { skipShuffleOrder: true }).catch(function (e) { console.warn('[AlbumDetailPlay]', e); });
}
function collectAlbumDetailSong(i) {
  var song = detailAlbumSongs[i];
  if (!song) return;
  collectDetailSong(song);
}
function queueAlbumDetailSongNext(i) {
  var song = detailAlbumSongs[i];
  if (!song) return;
  queueDetailSongNext(song);
}
function commentTimeLabel(ms) {
  var t = Number(ms) || 0;
  if (!t) return '';
  try {
    return new Date(t).toLocaleDateString('vi-VN', { month: 'short', day: 'numeric' });
  } catch (e) {
    return '';
  }
}
function renderDetailComments(comments) {
  if (!comments || !comments.length) return '<div class="detail-empty">Chưa có bình luận</div>';
  return '<div class="detail-scroll">' + comments.map(function (c) {
    var user = c.user || {};
    var avatar = user.avatar ? coverUrlWithSize(user.avatar, 64) : '';
    var safeAvatar = avatar ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(avatar) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(avatar).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(avatar) : String(avatar)).replace(/"/g, '&quot;'))) : '';
    return '<div class="comment-item">' +
      (safeAvatar ? '<img class="comment-avatar" src="' + safeAvatar + '" alt="">' : '<div class="comment-avatar"></div>') +
      '<div class="comment-main"><div class="comment-meta">' + escHtml(user.nickname || 'Người nghe') + (c.likedCount ? (' · ' + c.likedCount + ' thích') : '') + (c.time ? (' · ' + escHtml(commentTimeLabel(c.time))) : '') + '</div>' +
      '<div class="comment-text">' + escHtml(c.content || '') + '</div></div>' +
      '</div>';
  }).join('') + '</div>';
}
function detailCommentsConfig(song) {
  return null;
}
function renderDetailCommentComposer(config) {
  if (!config || !config.canWrite) return '';
  return '<div class="detail-comment-compose">' +
    '<input id="detail-comment-input" type="text" maxlength="280" autocomplete="off" placeholder="Viết bình luận của bạn">' +
    '<button id="detail-comment-submit" type="button" onclick="submitDetailComment()">Gửi</button>' +
    '</div>';
}
function loadDetailComments(song, seq) {
  var config = detailCommentsConfig(song);
  var target = document.getElementById('song-comments');
  if (!config || !config.readUrl) {
    if (target) target.innerHTML = '<div class="detail-empty">Nền tảng hiện tại chưa hỗ trợ bình luận</div>';
    return Promise.resolve();
  }
  if (target) target.innerHTML = '<div class="detail-loading">Đang tải bình luận...</div>';
  return apiJson(config.readUrl).then(function (result) {
    if (seq !== trackDetailSeq) return;
    var nextTarget = document.getElementById('song-comments');
    if (nextTarget) nextTarget.innerHTML = result && !result.error
      ? renderDetailComments(result.comments || [])
      : '<div class="detail-empty">Tải bình luận thất bại</div>';
    bindTrackDetailScrollers();
  }).catch(function () {
    var nextTarget = document.getElementById('song-comments');
    if (seq === trackDetailSeq && nextTarget) nextTarget.innerHTML = '<div class="detail-empty">Tải bình luận thất bại</div>';
    bindTrackDetailScrollers();
  });
}
async function submitDetailComment() {
  if (detailCommentSubmitBusy || !detailCommentSong) return;
  var config = detailCommentsConfig(detailCommentSong);
  if (!config || !config.canWrite || !config.writeUrl) {
    showToast('Nền tảng hiện tại chỉ hỗ trợ đọc thông tin');
    return;
  }
  if (!ensureLoggedInForAction(config.provider)) return;
  var input = document.getElementById('detail-comment-input');
  var content = String(input && input.value || '').trim();
  if (!content) { showToast('Vui lòng nhập nội dung bình luận'); return; }
  detailCommentSubmitBusy = true;
  var button = document.getElementById('detail-comment-submit');
  if (button) { button.disabled = true; button.textContent = 'Đang gửi'; }
  try {
    var result = await apiJson(config.writeUrl, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ id: config.id, content: content })
    });
    if (!result || result.error || result.success === false || result.created === false) {
      throw new Error(result && (result.message || result.error) || 'COMMENT_CREATE_FAILED');
    }
    if (input) input.value = '';
    showToast('Đã đăng bình luận');
    await loadDetailComments(detailCommentSong, trackDetailSeq);
  } catch (err) {
    showToast('Đăng bình luận thất bại' + (err && err.message ? ': ' + err.message : ''));
  } finally {
    detailCommentSubmitBusy = false;
    if (button) { button.disabled = false; button.textContent = 'Gửi'; }
  }
}
function renderArtistSongList(songs) {
  detailArtistSongs = (songs || []).map(cloneSong);
  if (!detailArtistSongs.length) return '<div class="detail-empty">Chưa có bài hát nổi bật</div>';
  return '<div class="detail-scroll">' + detailArtistSongs.map(function (s, i) {
    var cover = songCoverSrc(s, 80);
    var safeCover = cover ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(cover) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(cover).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(cover) : String(cover)).replace(/"/g, '&quot;'))) : '';
    var coverHtml = safeCover ? '<img class="artist-song-cover" src="' + safeCover + '" alt="" onerror="this.style.opacity=0.18">' : '<div class="artist-song-cover"></div>';
    var actionsHtml = '<div class="artist-song-actions">' +
      '<button class="artist-song-action collect" type="button" title="Lưu vào danh sách phát" aria-label="Lưu vào danh sách phát" onclick="event.stopPropagation();collectArtistDetailSong(' + i + ')">' + artistCollectTrayIconSvg() + '</button>' +
      '<button class="artist-song-action next" type="button" title="Phát tiếp theo" aria-label="Phát tiếp theo" onclick="event.stopPropagation();queueArtistDetailSongNext(' + i + ')">' + artistNextPlusIconSvg() + '</button>' +
      '</div>';
    return '<div class="artist-song-item" onclick="playArtistDetailSong(' + i + ')">' +
      '<div class="artist-song-rank">' + String(i + 1).padStart(2, '0') + '</div>' +
      coverHtml +
      '<div class="artist-song-main"><div class="artist-song-name">' + escHtml(s.name || '') + '</div>' +
      '<div class="artist-song-meta">' + escHtml((s.album || 'Album chưa rõ') + (s.duration ? (' · ' + songDurationLabel(s)) : '')) + '</div></div>' +
      actionsHtml +
      '</div>';
  }).join('') + '</div>';
}
function playArtistDetailSong(i) {
  var song = detailArtistSongs[i];
  if (!song) return;
  playQueue = detailArtistSongs.map(cloneSong);
  currentIdx = i;
  safeRenderQueuePanel('artist-detail-play');
  safeShelfRebuild('artist-detail-play', true);
  closeTrackDetailModal();
  playQueueAt(i).catch(function (e) { console.warn('[ArtistDetailPlay]', e); });
}
function collectArtistDetailSong(i) {
  var song = detailArtistSongs[i];
  if (!song) return;
  collectDetailSong(song);
}
function queueArtistDetailSongNext(i) {
  var song = detailArtistSongs[i];
  if (!song) return;
  queueDetailSongNext(song);
}
function bindTrackDetailScrollers() {
  var body = document.getElementById('track-detail-body');
  bindSmoothWheelScroll(body);
  if (body) body.querySelectorAll('.detail-scroll').forEach(bindSmoothWheelScroll);
}
function closeTrackDetailModal() {
  closeGsapModal(document.getElementById('track-detail-modal'), function () {
    detailCommentSong = null;
    detailCommentSubmitBusy = false;
  });
}
function openTrackDetailModal(type, songOverride) {
  var song = songOverride || currentCoverSong();
  if (!song) { showToast('Hãy phát hoặc chọn một bài hát trước'); return; }
  if (immersiveMode) setImmersiveMode(false);
  var heading = document.getElementById('track-detail-heading');
  var body = document.getElementById('track-detail-body');
  if (!heading || !body) return;
  var cover = songCoverSrc(song, 180);
  var safeCover = cover ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(cover) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(cover).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(cover) : String(cover)).replace(/"/g, '&quot;'))) : '';
  var coverHtml = safeCover ? '<img class="detail-cover" src="' + safeCover + '" alt="">' : '<div class="detail-cover"></div>';
  var title = song.name || 'Bài hát hiện tại';
  var artists = currentArtistNames(song);
  var seq = ++trackDetailSeq;
  detailCommentSong = song;
  if (type === 'album') {
    var albumUrl = albumDetailUrlForSong(song);
    var albumTitle = song.album || (song.type === 'podcast' ? (song.radioName || 'Podcast') : 'Album chưa rõ');
    var albumKey = currentAlbumKey(song);
    detailAlbumGaplessUserTouched = false;
    detailAlbumGaplessEnabled = typeof albumGaplessDefaultEnabledForContext === 'function'
      ? albumGaplessDefaultEnabledForContext({ albumKey: albumKey })
      : true;
    detailAlbumSongs = [];
    detailAlbumContext = {
      provider: songProviderKey(song),
      albumKey: albumKey,
      album: { name: albumTitle, cover: cover, artist: song.artist || '', id: song.albumId || song.album_id || '', albumMid: song.albumMid || song.albummid || '' },
      songs: [],
    };
    heading.textContent = 'Chi tiết album';
    body.innerHTML =
      '<div class="detail-hero">' + coverHtml +
      '<div style="min-width:0;flex:1"><div class="detail-title" id="album-detail-title">' + escHtml(albumTitle) + '</div>' +
      '<div class="detail-sub" id="album-detail-sub">' + escHtml(song.artist || 'Nghệ sĩ chưa rõ') + ' · ' + escHtml(songSourceLabel(song)) + '</div></div>' +
      '</div>' +
      '<div class="detail-grid">' +
      detailRow('Bài hát hiện tại', title) +
      detailRow('Album', albumTitle) +
      detailRow('Nghệ sĩ', song.artist || 'Nghệ sĩ chưa rõ') +
      detailRow('Nguồn phát', songSourceLabel(song)) +
      '</div>' +
      '<div class="detail-chip-row">' +
      '<span class="detail-chip">' + escHtml(songSourceLabel(song)) + '</span>' +
      '<span class="detail-chip">Phát theo thứ tự album</span>' +
      '</div>' +
      '<div class="detail-section"><div class="detail-section-head"><div class="detail-section-title">Danh sách bài hát trong album</div><div class="detail-section-actions">' + renderAlbumCollectionButton(song) + renderAlbumGaplessButton() + '</div></div><div id="album-song-list">' +
      (albumUrl ? '<div class="detail-loading">Đang tải danh sách bài hát trong album...</div>' : '<div class="detail-empty">' + escHtml(albumDetailMissingText(song)) + '</div>') +
      '</div></div>';
    syncAlbumCollectionState(song);
    if (albumUrl) {
      apiJson(albumUrl).then(function (r) {
        if (seq !== trackDetailSeq) return;
        var target = document.getElementById('album-song-list');
        if (!r || r.error) {
          if (target) target.innerHTML = '<div class="detail-empty">Tải chi tiết album thất bại</div>';
          bindTrackDetailScrollers();
          return;
        }
        var albumInfo = r.album || {};
        var songs = (r.songs || []).map(cloneSong);
        detailAlbumContext = {
          provider: r.provider || songProviderKey(song),
          albumKey: albumKey || currentAlbumKey(songs[0]) || currentAlbumKey(song),
          album: albumInfo,
          songs: songs,
        };
        if (!detailAlbumContext.albumKey && albumInfo) {
          detailAlbumContext.albumKey = (r.provider || songProviderKey(song)) + ':' + (albumInfo.albumId || albumInfo.id || albumTitle);
        }
        if (!detailAlbumGaplessUserTouched && typeof albumGaplessDefaultEnabledForContext === 'function') {
          detailAlbumGaplessEnabled = albumGaplessDefaultEnabledForContext(detailAlbumContext);
        }
        if (detailAlbumGaplessEnabled && typeof setAlbumGaplessPlaybackContext === 'function') {
          setAlbumGaplessPlaybackContext(true, detailAlbumContext);
        }
        var titleEl = document.getElementById('album-detail-title');
        var subEl = document.getElementById('album-detail-sub');
        if (titleEl && albumInfo.name) titleEl.textContent = albumInfo.name;
        if (subEl) subEl.textContent = (albumInfo.artist || song.artist || 'Nghệ sĩ chưa rõ') + ' · ' + songSourceLabel(song);
        var detailCover = body.querySelector('.detail-cover');
        var albumCover = albumInfo.cover || (songs[0] && songs[0].cover) || cover;
        if (detailCover && albumCover) {
          if (detailCover.tagName === 'IMG') detailCover.src = coverUrlWithSize(albumCover, 180);
          else {
            detailCover.style.backgroundImage = 'url("' + coverUrlWithSize(albumCover, 180).replace(/"/g, '\\"') + '")';
            detailCover.style.backgroundSize = 'cover';
            detailCover.style.backgroundPosition = 'center';
          }
        }
        if (target) target.innerHTML = renderAlbumSongList(songs);
        syncAlbumGaplessButton();
        bindTrackDetailScrollers();
      }).catch(function () {
        var target = document.getElementById('album-song-list');
        if (seq === trackDetailSeq && target) target.innerHTML = '<div class="detail-empty">Tải chi tiết album thất bại</div>';
        bindTrackDetailScrollers();
      });
    }
  } else if (type === 'artist') {
    var artistId = currentArtistId(song);
    var artistName = artists.join(' / ') || song.artist || 'Nghệ sĩ chưa rõ';
    var artistProvider = songProviderKey(song);
    var artistDetailUrl = (artistId || (artistName && artistName !== 'Nghệ sĩ chưa rõ'))
      ? ('/api/artist/detail?id=' + encodeURIComponent(artistId || '') + '&name=' + encodeURIComponent(artistName === 'Nghệ sĩ chưa rõ' ? '' : artistName) + '&provider=' + encodeURIComponent(artistProvider) + '&limit=36')
      : '';
    var artistNamesForMatch = artists.length ? artists : (song.artist ? [song.artist] : []);
    var artistInitial = artistName && artistName !== 'Nghệ sĩ chưa rõ' ? artistName.slice(0, 1).toUpperCase() : '♪';
    var artistCoverHtml = '<div id="artist-detail-cover" class="detail-cover detail-artist-avatar">' + escHtml(artistInitial) + '</div>';
    var artistEmptyText = 'Bài hát hiện tại chưa có thông tin trang nghệ sĩ';
    var artistLoadingText = 'Đang tải trang nghệ sĩ...';
    heading.textContent = 'Chi tiết nghệ sĩ';
    body.innerHTML =
      '<div class="detail-hero">' + artistCoverHtml +
      '<div style="min-width:0;flex:1"><div class="detail-title">' + escHtml(artistName) + '</div>' +
      '<div class="detail-sub">Từ bài đang phát · ' + escHtml(title) + '</div></div>' +
      '</div>' +
      '<div class="detail-grid">' +
      detailRow('Bài hát hiện tại', title) +
      detailRow('Nghệ sĩ liên quan', artistName) +
      detailRow('Album', song.album || (song.type === 'podcast' ? (song.radioName || 'Podcast') : 'Không rõ')) +
      detailRow('Nguồn phát', songSourceLabel(song)) +
      '</div>' +
      '<div class="detail-chip-row">' + (artists.length ? artists.map(function (name) { return '<span class="detail-chip">' + escHtml(name) + '</span>'; }).join('') : '<span class="detail-chip">Nghệ sĩ chưa rõ</span>') + '</div>' +
      '<div class="detail-section"><div class="detail-section-head"><div class="detail-section-title">Bài hát nổi bật</div></div><div id="artist-hot-songs">' + (artistDetailUrl ? '<div class="detail-loading">' + escHtml(artistLoadingText) + '</div>' : '<div class="detail-empty">' + escHtml(artistEmptyText) + '</div>') + '</div></div>';
    if (artistDetailUrl) {
      apiJson(artistDetailUrl).then(function (r) {
        if (seq !== trackDetailSeq) return;
        var returnedName = r && r.artist && r.artist.name;
        var target = document.getElementById('artist-hot-songs');
        if (returnedName && artistNamesForMatch.length && !artistNameMatches(artistNamesForMatch, returnedName)) {
          if (target) target.innerHTML = '<div class="detail-empty">Thông tin nghệ sĩ không khớp với bài hát hiện tại.</div>';
          bindTrackDetailScrollers();
          return;
        }
        if (returnedName) {
          var titleEl = body.querySelector('.detail-title');
          if (titleEl) titleEl.textContent = r.artist.name;
        }
        if (r && r.artist && r.artist.avatar) {
          var avatarEl = document.getElementById('artist-detail-cover');
          if (avatarEl) {
            avatarEl.textContent = '';
            avatarEl.style.backgroundImage = 'url("' + coverUrlWithSize(r.artist.avatar, 180).replace(/"/g, '\\"') + '")';
            avatarEl.style.backgroundSize = 'cover';
            avatarEl.style.backgroundPosition = 'center';
          }
        }
        if (target) target.innerHTML = r && !r.error ? renderArtistSongList(r.songs || []) : '<div class="detail-empty">Tải trang nghệ sĩ thất bại</div>';
        bindTrackDetailScrollers();
      }).catch(function () {
        var target = document.getElementById('artist-hot-songs');
        if (seq === trackDetailSeq && target) target.innerHTML = '<div class="detail-empty">Tải trang nghệ sĩ thất bại</div>';
        bindTrackDetailScrollers();
      });
    }
  } else {
    heading.textContent = 'Chi tiết bài hát';
    var commentConfig = detailCommentsConfig(song);
    var detailCommentTitle = commentConfig ? commentConfig.title : ('Thông tin từ ' + songSourceLabel(song));
    var detailCanLoadComments = !!(commentConfig && commentConfig.readUrl);
    var detailEmptyText = detailCanLoadComments ? 'Chưa có bình luận' : 'Nền tảng hiện tại chưa hỗ trợ bình luận';
    body.innerHTML =
      '<div class="detail-hero">' + coverHtml +
      '<div style="min-width:0;flex:1"><div class="detail-title">' + escHtml(title) + '</div>' +
      '<div class="detail-sub">' + escHtml(song.artist || (song.type === 'local' ? 'Tệp cục bộ' : 'Nghệ sĩ chưa rõ')) + '</div></div>' +
      '</div>' +
      '<div class="detail-grid">' +
      detailRow('Tên bài hát', title) +
      detailRow('Nghệ sĩ', song.artist || 'Nghệ sĩ chưa rõ') +
      detailRow('Album', song.album || (song.type === 'podcast' ? (song.radioName || 'Podcast') : 'Không rõ')) +
      detailRow('Thời lượng', songDurationLabel(song)) +
      detailRow('Nguồn phát', songSourceLabel(song)) +
      detailRow('Nguồn lời', lyricSourceMode === 'custom' ? 'Lời tùy chỉnh' : (lyricsTimingSource === 'fallback' ? 'Lời tạm thời' : 'Lời gốc')) +
      '</div>' +
      '<div class="detail-chip-row">' +
      '<span class="detail-chip">' + escHtml(songSourceLabel(song)) + '</span>' +
      (isSongLiked(song) ? '<span class="detail-chip">Đã yêu thích</span>' : '') +
      (getCustomCoverForSong(song) ? '<span class="detail-chip">Ảnh bìa tùy chỉnh</span>' : '') +
      (hasCustomLyricForSong(song) ? '<span class="detail-chip">Lời tùy chỉnh</span>' : '') +
      '</div>' +
      '<div class="detail-section"><div class="detail-section-head"><div class="detail-section-title">' + detailCommentTitle + '</div></div>' +
      renderDetailCommentComposer(commentConfig) +
      '<div id="song-comments">' + (detailCanLoadComments ? '<div class="detail-loading">Đang tải...</div>' : '<div class="detail-empty">' + detailEmptyText + '</div>') + '</div></div>';
    if (detailCanLoadComments) {
      loadDetailComments(song, seq);
    }
  }
  bindTrackDetailScrollers();
  openGsapModal(document.getElementById('track-detail-modal'));
}
function openArtistDetailForSong(song) {
  if (!song) { showToast('Không tìm thấy thông tin nghệ sĩ'); return; }
  if (currentArtistId(song) || song.artist) {
    openTrackDetailModal('artist', song);
    return;
  }
  var artist = String(song.artist || '').split(/\s*\/\s*|\s*,\s*|、|&| feat\.? | ft\.? /i).filter(Boolean)[0] || '';
  if (artist) {
    resolveArtistSongForDetail(song, artist).then(function (found) {
      openTrackDetailModal('artist', found || Object.assign({}, song, { artist: artist }));
    }).catch(function () {
      openTrackDetailModal('artist', Object.assign({}, song, { artist: artist }));
    });
    showToast('Đang tìm trang nghệ sĩ: ' + artist);
  } else {
    showToast('Bài hát hiện tại thiếu thông tin nghệ sĩ');
  }
}
function resolveArtistSongForDetail(song, artist) {
  var provider = typeof songProviderKey === 'function' ? songProviderKey(song) : 'ytmusic';
  if (provider === 'local') provider = 'ytmusic';
  var url = '/api/search?provider=' + encodeURIComponent(provider) + '&keywords=' + encodeURIComponent(artist) + '&limit=10';
  return apiJson(url).then(function (r) {
    var songs = (r && r.songs) || [];
    for (var i = 0; i < songs.length; i++) {
      var candidate = songs[i];
      if (!candidate) continue;
      if (!artistNameMatches([artist], candidate.artist || '')) continue;
      if (currentArtistId(candidate) || candidate.artist) return candidate;
    }
    return null;
  });
}
function setCustomCoverForCurrent(dataUrl, opts) {
  if (!dataUrl) return;
  var song = currentCoverSong();
  var saved = false;
  var hasKey = false;
  if (song) {
    var key = songCustomCoverKey(song);
    song.customCover = dataUrl;
    if (key) {
      hasKey = true;
      customCoverMap[key] = dataUrl;
      saved = saveCustomCoverMap();
      for (var i = 0; i < playQueue.length; i++) {
        if (songCustomCoverKey(playQueue[i]) === key) playQueue[i].customCover = dataUrl;
      }
      if (currentLocalSong && songCustomCoverKey(currentLocalSong) === key) currentLocalSong.customCover = dataUrl;
    }
  }
  applyCoverDataUrl(dataUrl, opts);
  safeRenderQueuePanel('custom-cover-apply', { scrollCurrent: miniQueueOpen });
  safeShelfRebuild('custom-cover-apply');
  updateCustomCoverButton();
  showToast(song ? (!hasKey ? 'Đã áp dụng ảnh bìa' : (saved ? 'Đã lưu ảnh bìa tùy chỉnh' : 'Đã áp dụng ảnh bìa (bộ nhớ trình duyệt đầy)')) : 'Đã áp dụng ảnh bìa tạm thời');
}
function updateCustomCoverButton() {
  var btn = document.getElementById('clear-cover-btn');
  var hasCover = !!getCustomCoverForSong(currentCoverSong());
  var area = document.getElementById('search-area');
  if (area) area.classList.toggle('has-cover-action', hasCover);
  if (!btn) return;
  btn.classList.toggle('has-cover', hasCover);
  btn.title = hasCover ? 'Xóa ảnh bìa tùy chỉnh' : 'Chưa có ảnh bìa tùy chỉnh';
  btn.setAttribute('aria-label', btn.title);
}
function clearCustomCoverForCurrent() {
  var song = currentCoverSong();
  if (!song) {
    showToast('Hãy phát hoặc chọn một bài hát trước');
    updateCustomCoverButton();
    return;
  }
  var custom = getCustomCoverForSong(song);
  if (!custom) {
    showToast('Bài hát chưa có ảnh bìa tùy chỉnh');
    updateCustomCoverButton();
    return;
  }
  var key = songCustomCoverKey(song);
  if (key && customCoverMap[key]) {
    delete customCoverMap[key];
    saveCustomCoverMap();
  }
  delete playlistCoverCache[custom];
  delete song.customCover;
  if (key) {
    for (var i = 0; i < playQueue.length; i++) {
      if (songCustomCoverKey(playQueue[i]) === key) delete playQueue[i].customCover;
    }
  }
  if (key && currentLocalSong && songCustomCoverKey(currentLocalSong) === key) delete currentLocalSong.customCover;
  if (currentIdx >= 0 && playQueue[currentIdx] && playQueue[currentIdx].cover) loadCoverFromUrl(coverUrlWithSize(playQueue[currentIdx].cover, 400));
  else loadCoverFromUrl('');
  safeRenderQueuePanel('custom-cover-clear', { scrollCurrent: miniQueueOpen });
  safeShelfRebuild('custom-cover-clear');
  updateCustomCoverButton();
  showToast('Đã khôi phục ảnh bìa mặc định');
}
function readCustomLyricMap() {
  try {
    var raw = JSON.parse(localStorage.getItem(CUSTOM_LYRIC_STORE_KEY) || '{}') || {};
    var out = {};
    Object.keys(raw).forEach(function (key) {
      var item = raw[key];
      if (typeof item === 'string') out[key] = { text: item, updatedAt: 0 };
      else if (item && typeof item.text === 'string') out[key] = { text: item.text, updatedAt: item.updatedAt || 0 };
    });
    return out;
  } catch (e) {
    return {};
  }
}
function saveCustomLyricMap() {
  try {
    localStorage.setItem(CUSTOM_LYRIC_STORE_KEY, JSON.stringify(customLyricMap || {}));
    return true;
  } catch (e) {
    console.warn('custom lyric save failed:', e);
    return false;
  }
}
function readCustomLyricPrefs() {
  try { return JSON.parse(localStorage.getItem(CUSTOM_LYRIC_PREF_STORE_KEY) || '{}') || {}; }
  catch (e) { return {}; }
}
function saveCustomLyricPrefs() {
  try { localStorage.setItem(CUSTOM_LYRIC_PREF_STORE_KEY, JSON.stringify(customLyricPrefs || {})); } catch (e) { }
}
function songCustomLyricKey(song) {
  return songCustomCoverKey(song);
}
function currentLyricSong() {
  if (currentIdx >= 0 && playQueue[currentIdx]) return playQueue[currentIdx];
  return currentLocalSong || null;
}
function getCustomLyricEntry(song) {
  var key = songCustomLyricKey(song);
  return key && customLyricMap[key] ? customLyricMap[key] : null;
}
function hasCustomLyricForSong(song) {
  var entry = getCustomLyricEntry(song);
  return !!(entry && String(entry.text || '').trim());
}
function cloneLyricLine(line) {
  var copy = Object.assign({}, line || {});
  if (line && Array.isArray(line.words)) copy.words = line.words.map(function (w) { return Object.assign({}, w); });
  return copy;
}
function cloneLyricLines(lines) {
  return (Array.isArray(lines) ? lines : []).map(cloneLyricLine);
}
function lyricLineSignaturePart(line) {
  line = line || {};
  var words = Array.isArray(line.words) ? line.words : [];
  var firstWord = words[0] || {};
  var lastWord = words[words.length - 1] || {};
  return [
    Math.round((Number(line.t) || 0) * 1000),
    Math.round((Number(line.duration) || 0) * 1000),
    String(line.text || ''),
    line.fallback ? 1 : 0,
    String(line.source || ''),
    words.length,
    Math.round((Number(firstWord.t) || 0) * 1000),
    Math.round((Number(firstWord.d) || 0) * 1000),
    Math.round((Number(lastWord.t) || 0) * 1000),
    Math.round((Number(lastWord.d) || 0) * 1000),
    String(line.translation || '')
  ].join('\u001f');
}
function lyricLinesSignature(lines) {
  return (Array.isArray(lines) ? lines : []).map(lyricLineSignaturePart).join('\u001e');
}
function currentAppliedLyricRenderSignature() {
  var song = typeof currentLyricSong === 'function' ? currentLyricSong() : null;
  var songKey = songCustomLyricKey(song) || (song && (song.provider || song.source || '') + ':' + (song.id || song.mid || song.hash || song.name || '')) || '';
  return [
    songKey,
    lyricSourceMode || 'original',
    lyricsHasNativeKaraoke ? 1 : 0,
    lyricsTimingSource || '',
    lyricsTranslationSource || '',
    lyricLinesSignature(lyricsLines),
    lyricLinesSignature(lyricsTranslationLines)
  ].join('\u001d');
}
function preparedLyricStateForApply(lines, hasNativeKaraoke, timingSource, translationLines, translationSource) {
  var nextLines = Array.isArray(lines) ? lines : [];
  var nextTranslations = Array.isArray(translationLines) ? translationLines : [];
  var nextTiming = timingSource || 'fallback';
  var nextTranslationSource = translationSource || (nextTranslations.length ? 'translation' : 'none');
  if (!nextLines.length) nextLines = withLyricFallback([]);
  if (nextLines.length && nextLines[0].fallback) nextTiming = 'fallback';
  return {
    lines: nextLines,
    hasNativeKaraoke: !!hasNativeKaraoke,
    timingSource: nextTiming,
    translationLines: nextTranslations,
    translationSource: nextTranslationSource,
    signature: lyricStateRenderSignature(nextLines, hasNativeKaraoke, nextTiming, nextTranslations, nextTranslationSource)
  };
}
function lyricStateRenderSignature(lines, hasNativeKaraoke, timingSource, translationLines, translationSource) {
  var song = typeof currentLyricSong === 'function' ? currentLyricSong() : null;
  var songKey = songCustomLyricKey(song) || (song && (song.provider || song.source || '') + ':' + (song.id || song.mid || song.hash || song.name || '')) || '';
  return [
    songKey,
    lyricSourceMode || 'original',
    hasNativeKaraoke ? 1 : 0,
    timingSource || '',
    translationSource || '',
    lyricLinesSignature(lines),
    lyricLinesSignature(translationLines)
  ].join('\u001d');
}
function skipSameLyricStateRender(prepared, renderOptions, reason) {
  if (!renderOptions || !renderOptions.preserveSame || !prepared || !prepared.signature) return false;
  if (prepared.signature !== currentAppliedLyricRenderSignature()) return false;
  if (typeof markStageLyricsPlaybackResume === 'function') markStageLyricsPlaybackResume(renderOptions.reason || reason || 'same-lyrics-state');
  return true;
}
function setOriginalLyricsState(lines, hasNativeKaraoke, timingSource, translationLines, translationSource) {
  originalLyricsState = {
    lines: cloneLyricLines(lines || []),
    hasNativeKaraoke: !!hasNativeKaraoke,
    timingSource: timingSource || 'fallback',
    translationLines: cloneLyricLines(translationLines || []),
    translationSource: translationSource || 'none'
  };
}
function applyLyricsState(lines, hasNativeKaraoke, timingSource, translationLines, translationSource, renderOptions) {
  var prepared = preparedLyricStateForApply(lines, hasNativeKaraoke, timingSource, translationLines, translationSource);
  if (skipSameLyricStateRender(prepared, renderOptions, 'applyLyricsState')) {
    updateCustomLyricControls();
    return;
  }
  lyricsHasNativeKaraoke = prepared.hasNativeKaraoke;
  lyricsTimingSource = prepared.timingSource;
  lyricsTranslationLines = cloneLyricLines(prepared.translationLines);
  lyricsTranslationSource = prepared.translationSource;
  lyricsLines = cloneLyricLines(prepared.lines);
  renderLyrics(renderOptions || {});
  updateCustomLyricControls();
}
function applyOriginalLyricsState(renderOptions) {
  lyricSourceMode = 'original';
  applyLyricsState(originalLyricsState.lines, originalLyricsState.hasNativeKaraoke, originalLyricsState.timingSource, originalLyricsState.translationLines, originalLyricsState.translationSource, renderOptions);
}
function parseCustomLyricText(text) {
  var raw = String(text || '').trim();
  if (!raw) return [];
  var lrcLines = parseLyricText(raw);
  if (lrcLines.length && !lrcLines.every(function (line) { return isNoLyricText(line.text); })) {
    return lrcLines.map(function (line) {
      var copy = cloneLyricLine(line);
      copy.source = 'custom-lrc';
      return copy;
    });
  }
  var rows = raw.split(/\r?\n/).map(function (line) { return line.trim(); }).filter(function (line) { return line && !isNoLyricText(line); });
  if (!rows.length) return [];
  var duration = audio && isFinite(audio.duration) && audio.duration > 8 ? audio.duration : 0;
  var gap = duration ? Math.max(2.8, Math.min(7.2, duration / Math.max(1, rows.length))) : 4.8;
  return finalizeLyricLineDurations(rows.map(function (line, i) {
    return { t: i * gap, duration: gap, text: line, source: 'custom-text', charCount: Math.max(1, line.length) };
  }));
}
function applyCustomLyricState(song, silent, renderOptions) {
  song = song || currentLyricSong();
  var entry = getCustomLyricEntry(song);
  if (!entry || !String(entry.text || '').trim()) {
    if (!silent) openCustomLyricModal();
    updateCustomLyricControls();
    return false;
  }
  var lines = parseCustomLyricText(entry.text);
  if (!lines.length) {
    if (!silent) showToast('Nội dung lời tùy chỉnh đang trống');
    updateCustomLyricControls();
    return false;
  }
  lyricSourceMode = 'custom';
  var prepared = preparedLyricStateForApply(lines, false, lines[0] && lines[0].source === 'custom-lrc' ? 'custom-lrc' : 'custom-text', [], 'none');
  if (skipSameLyricStateRender(prepared, renderOptions, 'applyCustomLyricState')) {
    updateCustomLyricControls();
    return true;
  }
  lyricsHasNativeKaraoke = prepared.hasNativeKaraoke;
  lyricsTimingSource = prepared.timingSource;
  lyricsTranslationLines = cloneLyricLines(prepared.translationLines);
  lyricsTranslationSource = prepared.translationSource;
  lyricsLines = cloneLyricLines(prepared.lines);
  renderLyrics(renderOptions || {});
  updateCustomLyricControls();
  return true;
}
function preferredLyricSourceForSong(song) {
  var key = songCustomLyricKey(song);
  var hasCustom = hasCustomLyricForSong(song);
  if (!hasCustom) return 'original';
  var pref = key ? customLyricPrefs[key] : '';
  if (pref === 'custom') return 'custom';
  if (pref === 'original') return 'original';
  return originalLyricsState.timingSource === 'fallback' ? 'custom' : 'original';
}
function applyPreferredLyricsForCurrent(silent) {
  var song = currentLyricSong();
  var renderOptions = { preserveSame: true, reason: 'applyPreferredLyricsForCurrent' };
  if (preferredLyricSourceForSong(song) === 'custom' && applyCustomLyricState(song, true, renderOptions)) return;
  applyOriginalLyricsState(renderOptions);
  if (!silent) updateCustomLyricControls();
}
function setLyricSourceMode(mode, silent) {
  var song = currentLyricSong();
  var key = songCustomLyricKey(song);
  mode = mode === 'custom' ? 'custom' : 'original';
  if (mode === 'custom') {
    if (!applyCustomLyricState(song, true)) {
      if (!silent) openCustomLyricModal();
      return false;
    }
    if (!silent) openCustomLyricModal();
  } else {
    applyOriginalLyricsState();
  }
  if (key) {
    customLyricPrefs[key] = mode;
    saveCustomLyricPrefs();
  }
  if (!silent) showToast(mode === 'custom' ? 'Đã chuyển sang lời tùy chỉnh' : 'Đã chuyển sang lời gốc');
  updateCustomLyricControls();
  return true;
}
function updateCustomLyricControls() {
  var song = currentLyricSong();
  var hasCustom = hasCustomLyricForSong(song);
  var originalBtn = document.getElementById('lyric-source-original');
  var customBtn = document.getElementById('lyric-source-custom');
  if (originalBtn) {
    originalBtn.classList.toggle('active', lyricSourceMode !== 'custom');
    originalBtn.title = 'Dùng lời từ LRCLIB hoặc tệp cục bộ';
  }
  if (customBtn) {
    customBtn.classList.toggle('active', lyricSourceMode === 'custom');
    customBtn.classList.toggle('has-custom', hasCustom);
    customBtn.title = hasCustom ? 'Mở và chỉnh sửa lời tùy chỉnh' : 'Thêm lời tùy chỉnh';
  }
}
function updateLyricDisplayModeControls() {
  var mode = normalizeLyricDisplayMode(fx && fx.lyricDisplayMode);
  document.querySelectorAll('#lyric-display-mode-seg button').forEach(function (btn) {
    btn.classList.toggle('active', btn.dataset.mode === mode);
  });
}
function updateLyricTranslationModeControls() {
  var mode = normalizeLyricTranslationMode(fx && fx.lyricTranslationMode);
  document.querySelectorAll('#lyric-translation-mode-seg button').forEach(function (btn) {
    btn.classList.toggle('active', btn.dataset.translation === mode);
  });
}
function updateLyricMotionStyleControls() {
  var style = normalizeLyricMotionStyle(fx && fx.lyricMotionStyle);
  var seg = document.getElementById('lyric-motion-style-seg');
  if (seg) seg.classList.toggle('glitch-selected', style === 'glitch');
  document.querySelectorAll('#lyric-motion-style-seg button').forEach(function (btn) {
    btn.classList.toggle('active', btn.dataset.motion === style);
  });
  updateLyricGlitchControls();
}
function updateLyricGlitchControls() {
  var style = normalizeLyricMotionStyle(fx && fx.lyricMotionStyle);
  var panel = document.getElementById('lyric-glitch-controls');
  if (panel) panel.classList.toggle('show', style === 'glitch');
  var bindBtn = document.getElementById('lyric-glitch-camera-bind');
  if (bindBtn) {
    bindBtn.classList.toggle('active', !!(fx && fx.lyricGlitchCameraBind));
    bindBtn.textContent = fx && fx.lyricGlitchCameraBind ? 'Đang đồng bộ glitch theo trống' : 'Đồng bộ glitch theo trống';
  }
}
function toggleLyricGlitchCameraBind() {
  fx.lyricGlitchCameraBind = !fx.lyricGlitchCameraBind;
  updateLyricGlitchControls();
  refreshStageLyricDisplayMode();
  saveLyricLayout({ user: true, reason: 'lyricGlitchCameraBind' });
  showToast(fx.lyricGlitchCameraBind ? 'Đã bật hiệu ứng glitch lời theo nhịp trống' : 'Đã tắt đồng bộ glitch theo nhịp trống');
}
function refreshStageLyricDisplayMode() {
  refreshCurrentLyricStyle();
}
function refreshStageLyricVisualOptions() {
  refreshStageLyricDisplayMode();
  pushDesktopLyricsState(true);
}
function setLyricDisplayMode(mode) {
  fx.lyricDisplayMode = normalizeLyricDisplayMode(mode);
  updateLyricDisplayModeControls();
  refreshStageLyricDisplayMode();
  saveLyricLayout({ user: true, reason: 'lyricDisplayMode' });
  showToast('Đã chuyển chế độ số dòng lời');
}
function setLyricTranslationMode(mode) {
  fx.lyricTranslationMode = normalizeLyricTranslationMode(mode);
  updateLyricTranslationModeControls();
  refreshStageLyricDisplayMode();
  saveLyricLayout({ user: true, reason: 'lyricTranslationMode' });
  showToast('Đã chuyển chế độ hiển thị bản dịch');
}
function setLyricMotionStyle(style) {
  fx.lyricMotionStyle = normalizeLyricMotionStyle(style);
  updateLyricMotionStyleControls();
  refreshStageLyricDisplayMode();
  saveLyricLayout({ user: true, reason: 'lyricMotionStyle' });
  showToast('Đã đổi kiểu chuyển động lời');
}
function setCustomLyricStatus(text, tone) {
  var el = document.getElementById('custom-lyric-status');
  if (!el) return;
  el.textContent = text || '';
  el.classList.toggle('good', tone === 'good');
  el.classList.toggle('fail', tone === 'fail');
}
function openCustomLyricModal() {
  var song = currentLyricSong();
  if (!song) {
    showToast('Hãy phát hoặc chọn một bài hát trước');
    return;
  }
  if (immersiveMode) setImmersiveMode(false);
  var entry = getCustomLyricEntry(song);
  var title = document.getElementById('custom-lyric-title');
  var sub = document.getElementById('custom-lyric-sub');
  var input = document.getElementById('custom-lyric-input');
  if (title) title.textContent = song.name || 'Bài hát hiện tại';
  if (sub) sub.textContent = (song.artist || (song.type === 'podcast' ? 'Podcast' : '')) + (entry ? ' · Đã lưu lời tùy chỉnh' : ' · Dán LRC hoặc nhập từng dòng');
  if (input) input.value = entry ? (entry.text || '') : '';
  setCustomLyricStatus(entry ? 'Đã nạp lời tùy chỉnh cục bộ' : 'Mẹo: Có mốc thời gian [00:12.00] sẽ đồng bộ chính xác; văn bản thuần sẽ tự dàn đều', entry ? 'good' : '');
  openGsapModal(document.getElementById('custom-lyric-modal'));
  setTimeout(function () { if (input) input.focus(); }, 120);
}
function closeCustomLyricModal() {
  closeGsapModal(document.getElementById('custom-lyric-modal'));
}
function saveCustomLyricForCurrent() {
  var song = currentLyricSong();
  var key = songCustomLyricKey(song);
  var input = document.getElementById('custom-lyric-input');
  var text = input ? String(input.value || '').trim() : '';
  if (!song || !key) {
    setCustomLyricStatus('Vui lòng phát hoặc chọn một bài hát trước', 'fail');
    showToast('Hãy phát hoặc chọn một bài hát trước');
    return;
  }
  if (!text) {
    setCustomLyricStatus('Vui lòng nhập nội dung lời bài hát', 'fail');
    return;
  }
  var lines = parseCustomLyricText(text);
  if (!lines.length) {
    setCustomLyricStatus('Không nhận diện được dòng lời hợp lệ nào', 'fail');
    return;
  }
  customLyricMap[key] = { text: text, updatedAt: Date.now() };
  customLyricPrefs[key] = 'custom';
  var saved = saveCustomLyricMap();
  saveCustomLyricPrefs();
  applyCustomLyricState(song, true);
  setCustomLyricStatus(saved ? ('Đã lưu ' + lines.length + ' dòng và chuyển sang lời tùy chỉnh') : 'Đã áp dụng nhưng bộ nhớ trình duyệt đầy', saved ? 'good' : 'fail');
  showToast(saved ? 'Đã lưu lời tùy chỉnh' : 'Đã áp dụng lời tùy chỉnh');
  setTimeout(function () { closeCustomLyricModal(); }, 520);
}
function deleteCustomLyricForCurrent() {
  var song = currentLyricSong();
  var key = songCustomLyricKey(song);
  if (!song || !key) {
    setCustomLyricStatus('Vui lòng phát hoặc chọn một bài hát trước', 'fail');
    return;
  }
  if (!customLyricMap[key]) {
    setCustomLyricStatus('Bài hát hiện tại chưa có lời tùy chỉnh', 'fail');
    return;
  }
  delete customLyricMap[key];
  delete customLyricPrefs[key];
  saveCustomLyricMap();
  saveCustomLyricPrefs();
  applyOriginalLyricsState();
  var input = document.getElementById('custom-lyric-input');
  if (input) input.value = '';
  setCustomLyricStatus('Đã xóa và khôi phục lời gốc', 'good');
  showToast('Đã khôi phục lời gốc');
}
var LOCAL_LIKED_SONGS_STORE_KEY = 'mineradio-local-liked-songs-v1';
var LOCAL_FAVORITES_PLAYLIST_NAME = 'Bài hát yêu thích';
var SONG_ACCOUNT_ACTION_ADAPTERS = {
  spotify: {
    provider: 'spotify',
    label: 'Spotify',
    like: true,
    collect: true,
    createPlaylist: true,
    likeCheckUrl: '/api/spotify/song/like/check',
    likeCheckParam: 'ids',
    likeUrl: '/api/spotify/song/like',
    playlistAddUrl: '/api/spotify/playlist/add-song',
    playlistCreateUrl: '/api/spotify/playlist/create',
    playlistTracksUrl: '/api/spotify/playlist/tracks'
  }
};
function readLocalLikedSongs() {
  try {
    var raw = localStorage.getItem(LOCAL_LIKED_SONGS_STORE_KEY);
    var parsed = raw ? JSON.parse(raw) : {};
    return parsed && typeof parsed === 'object' && !Array.isArray(parsed) ? parsed : {};
  } catch (e) {
    return {};
  }
}
function writeLocalLikedSongs(map) {
  try {
    localStorage.setItem(LOCAL_LIKED_SONGS_STORE_KEY, JSON.stringify(map || {}));
    return true;
  } catch (e) {
    return false;
  }
}
function syncLocalLikedSongsIntoState() {
  var stored = readLocalLikedSongs();
  Object.keys(stored).forEach(function (k) {
    if (stored[k]) likedSongMap[k] = true;
  });
}
function songAccountProvider(song) {
  if (!song || song.type === 'local' || song.type === 'podcast' || song.source === 'podcast') return 'local';
  if (typeof songProviderKey === 'function') return songProviderKey(song);
  var p = String(song.provider || song.source || song.type || '').toLowerCase();
  if (p === 'spotify' || song.spotifyId || song.spotifyUri) return 'spotify';
  if (p === 'soundcloud') return 'soundcloud';
  if (p === 'nct') return 'nct';
  return 'ytmusic';
}
function songAccountAdapter(songOrProvider) {
  var provider = typeof songOrProvider === 'string' ? songOrProvider : songAccountProvider(songOrProvider);
  return SONG_ACCOUNT_ACTION_ADAPTERS[provider] || null;
}
function songAccountIdentityValues(song, provider) {
  song = song || {};
  provider = provider || songAccountProvider(song);
  var raw = [];
  if (provider === 'spotify') {
    raw = [song.spotifyId, song.providerSongId, song.id];
    var uri = String(song.spotifyUri || song.uri || '');
    if (/^spotify:track:/i.test(uri)) raw.push(uri.split(':').pop());
  } else if (provider === 'local') {
    raw = [song.localKey, song.id, (song.name || song.title || '') + '|' + (song.artist || '')];
  } else {
    raw = [song.id, song.providerSongId, song.url, (song.name || song.title || '') + '|' + (song.artist || '')];
  }
  var seen = Object.create(null);
  return raw.map(function (value) {
    return String(value == null ? '' : value).trim();
  }).filter(function (value) {
    if (!value || seen[value]) return false;
    seen[value] = true;
    return true;
  });
}
function songAccountId(song, provider) {
  return songAccountIdentityValues(song, provider)[0] || '';
}
function songAccountStateKey(song) {
  var provider = songAccountProvider(song);
  var id = songAccountId(song, provider);
  return provider && id ? (provider + ':' + id) : '';
}
function playlistAccountProvider(playlist) {
  var provider = String(playlist && (playlist.provider || playlist.source) || '').toLowerCase();
  return /^(mineradio|ytmusic|soundcloud|nct|spotify|local)$/.test(provider) ? provider : 'ytmusic';
}
function songAccountLoginStatus(provider) {
  if (provider === 'spotify') return spotifyLoginStatus || {};
  return { loggedIn: false };
}
function isSongAccountLoggedIn(provider) {
  var status = songAccountLoginStatus(provider);
  return !!status.loggedIn;
}
function songAccountUnsupportedMessage(provider, action) {
  var adapter = songAccountAdapter(provider);
  if (provider === 'local') return 'Tệp cục bộ chưa hỗ trợ đồng bộ ' + (action === 'collect' ? 'vào danh sách phát từ xa' : 'lên tài khoản');
  return (adapter && adapter.label || 'Nền tảng hiện tại') + ' chưa hỗ trợ thao tác này';
}
function isCloudSong(song) {
  return !!(song && songAccountProvider(song) !== 'local');
}
function isSongLiked(song) {
  var key = songAccountStateKey(song);
  if (!key) return false;
  if (likedSongMap[key]) return true;
  var stored = readLocalLikedSongs();
  return !!stored[key];
}
function ensureLoggedInForAction(provider) {
  provider = provider || 'spotify';
  if (isSongAccountLoggedIn(provider)) return true;
  var adapter = songAccountAdapter(provider);
  showToast('Kết nối ' + (adapter && adapter.label || 'Spotify') + ' để đồng bộ với tài khoản');
  showLoginModal({ provider: provider });
  return false;
}
function updateLikeButtons(song) {
  song = song || currentCoverSong();
  var liked = isSongLiked(song);
  var stateKey = songAccountStateKey(song);
  var busy = !!(stateKey && likeBusyMap[stateKey]);
  var btn = document.getElementById('heart-btn');
  if (btn) {
    btn.classList.toggle('liked', liked);
    btn.classList.toggle('busy', busy);
    btn.title = liked ? 'Bỏ yêu thích' : 'Yêu thích';
  }
  var collectBtn = document.getElementById('collect-btn');
  if (collectBtn) collectBtn.classList.toggle('busy', collectBusy);
}
function heartIconSvg() {
  return '<svg class="heart-svg" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 21.45c-.32 0-.62-.12-.86-.34l-1.23-1.12C5.54 16.03 2.25 13.05 2.25 8.9 2.25 5.48 4.88 2.9 8.28 2.9c1.7 0 3.35.72 4.52 1.96C13.97 3.62 15.62 2.9 17.32 2.9c3.4 0 6.03 2.58 6.03 6 0 4.15-3.29 7.13-7.66 11.09l-1.23 1.12c-.24.22-.54.34-.86.34z"/></svg>';
}
function playlistPlusIconSvg() {
  return '<svg width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h10"/><path d="M4 11h10"/><path d="M4 16h7"/><path d="M18 14v6"/><path d="M15 17h6"/></svg>';
}
function artistCollectTrayIconSvg() {
  return '<svg fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v9"/><path d="M7.5 9.5h9"/><path d="M4.5 12.5v6h15v-6"/></svg>';
}
function artistNextPlusIconSvg() {
  return '<svg fill="none" stroke="currentColor" stroke-width="2.25" stroke-linecap="round" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5.5v13"/><path d="M5.5 12h13"/></svg>';
}
function songActionHtml(kind, source, index, song) {
  var liked = isSongLiked(song);
  if (kind === 'like') {
    return '<button class="song-action-btn' + (liked ? ' liked' : '') + '" title="' + (liked ? 'Bỏ yêu thích' : 'Yêu thích') + '" onclick="event.stopPropagation();toggleLike' + source + '(' + index + ')">' + heartIconSvg() + '</button>';
  }
  return '<button class="song-action-btn" title="Lưu vào danh sách phát" onclick="event.stopPropagation();collect' + source + '(' + index + ')">' + playlistPlusIconSvg() + '</button>';
}
function syncLikeStatusForSongs(songs) {
  syncLocalLikedSongsIntoState();
  if (!songs || !songs.length) return;
  var groups = Object.create(null);
  songs.forEach(function (song) {
    var provider = songAccountProvider(song);
    var adapter = songAccountAdapter(provider);
    var id = songAccountId(song, provider);
    if (!adapter || !adapter.like || !adapter.likeCheckUrl || !id || !isSongAccountLoggedIn(provider)) return;
    if (!groups[provider]) groups[provider] = { adapter: adapter, ids: [], seen: Object.create(null) };
    if (groups[provider].seen[id]) return;
    groups[provider].seen[id] = true;
    groups[provider].ids.push(id);
  });
  var providers = Object.keys(groups);
  if (!providers.length) {
    updateLikeButtons();
    return;
  }
  var token = ++likeStatusToken;
  var requests = [];
  providers.forEach(function (provider) {
    var group = groups[provider];
    var batchSize = 40;
    for (var offset = 0; offset < group.ids.length; offset += batchSize) {
      (function (batchIds) {
        var url = group.adapter.likeCheckUrl + '?' + group.adapter.likeCheckParam + '=' + encodeURIComponent(batchIds.join(','));
        requests.push(apiJson(url).then(function (r) {
          if (token < likeStatusToken - 3 || !r || !r.liked) return;
          var responseLiked = r.liked || {};
          batchIds.forEach(function (id) {
            var responseId = String(id);
            var liked = responseLiked[responseId];
            if (liked == null) liked = responseLiked[id];
            if (liked == null) return;
            likedSongMap[provider + ':' + responseId] = !!liked;
          });
        }).catch(function (err) {
          console.warn(provider + ' like check failed:', err);
        }));
      })(group.ids.slice(offset, offset + batchSize));
    }
  });
  Promise.all(requests).then(function () {
    if (token < likeStatusToken - 3) return;
    safeRenderQueuePanel('like-status-sync', { scrollCurrent: miniQueueOpen });
    if ($results && $results.classList.contains('show')) refreshSearchResultActionStates();
    updateLikeButtons();
  });
}
function syncLikeStatusForSong(song) {
  syncLocalLikedSongsIntoState();
  var adapter = songAccountAdapter(song);
  if (!adapter || !adapter.like) { updateLikeButtons(song); return; }
  syncLikeStatusForSongs([song]);
}
function isLikedPlaylistContext(id, title, meta) {
  var rawId = String(id || '');
  var idParts = rawId.match(/^(mineradio|ytmusic|soundcloud|nct|spotify):(.*)$/);
  var provider = idParts ? idParts[1] : playlistAccountProvider(meta);
  var sid = idParts ? idParts[2] : rawId;
  var text = String(title || (meta && meta.name) || '').trim();
  var hit = userPlaylists.find(function (pl) {
    return playlistAccountProvider(pl) === provider && String(pl.id || '') === sid;
  });
  if (hit) {
    if (Number(hit.specialType || 0) === 5) return true;
    text = text || hit.name || '';
  }
  return /yêu thích|bài hát yêu thích|liked/i.test(text);
}
function markSongsLiked(songs, liked) {
  (songs || []).forEach(function (song) {
    var key = songAccountStateKey(song);
    if (key) likedSongMap[key] = !!liked;
  });
}
function refreshSearchResultActionStates() {
  if (!playlist || !$results || !$results.children.length) return;
  Array.prototype.forEach.call($results.querySelectorAll('[data-like-index]'), function (btn) {
    var i = Number(btn.getAttribute('data-like-index'));
    var song = playlist[i];
    var liked = isSongLiked(song);
    btn.classList.toggle('liked', liked);
    btn.title = liked ? 'Bỏ yêu thích' : 'Yêu thích';
  });
}
async function syncTrackWithLocalFavoritesBuiltInPlaylist(song, liked) {
  if (!song || typeof builtInPlaylistApiAvailable !== 'function' || !builtInPlaylistApiAvailable()) return false;
  try {
    if ((!builtInPlaylists || !builtInPlaylists.length) && typeof refreshBuiltInPlaylists === 'function') {
      await refreshBuiltInPlaylists(false);
    }
    var fav = (builtInPlaylists || []).find(function (pl) {
      return pl && String(pl.name || '').trim() === LOCAL_FAVORITES_PLAYLIST_NAME;
    });
    if (liked) {
      var pid = fav && fav.id ? String(fav.id) : '';
      if (!pid) {
        var created = await window.desktopWindow.createBuiltInPlaylist(LOCAL_FAVORITES_PLAYLIST_NAME);
        var createdPl = created && (created.playlist || created);
        pid = createdPl && createdPl.id ? String(createdPl.id) : '';
        if (!pid && typeof refreshBuiltInPlaylists === 'function') {
          await refreshBuiltInPlaylists(true);
          var refetched = (builtInPlaylists || []).find(function (pl) {
            return pl && String(pl.name || '').trim() === LOCAL_FAVORITES_PLAYLIST_NAME;
          });
          if (refetched) pid = String(refetched.id || '');
        }
      }
      if (pid) {
        await window.desktopWindow.addBuiltInPlaylistTrack(pid, song);
      }
    } else if (fav && fav.id && typeof window.desktopWindow.readBuiltInPlaylist === 'function') {
      var targetKey = songAccountStateKey(song);
      var matchedIndices = [];
      var offset = 0;
      var pageLimit = 100;
      while (true) {
        var detail = await window.desktopWindow.readBuiltInPlaylist(fav.id, { offset: offset, limit: pageLimit });
        var tracks = (detail && detail.tracks) || [];
        for (var i = 0; i < tracks.length; i++) {
          if (songAccountStateKey(tracks[i]) === targetKey) {
            matchedIndices.push(offset + i);
          }
        }
        var nextOffset = detail && detail.nextOffset != null ? Number(detail.nextOffset) : (offset + tracks.length);
        if (!detail || !detail.hasMore || !tracks.length || nextOffset <= offset) break;
        offset = nextOffset;
      }
      for (var m = matchedIndices.length - 1; m >= 0; m--) {
        await window.desktopWindow.removeBuiltInPlaylistTrack(fav.id, matchedIndices[m]);
      }
    }
    if (typeof refreshBuiltInPlaylists === 'function') await refreshBuiltInPlaylists(true);
    if (typeof safeShelfRebuild === 'function') safeShelfRebuild('local-favorites-sync', true);
    return true;
  } catch (e) {
    console.warn('[LocalFavoritesBuiltIn]', e);
    return false;
  }
}
async function toggleLikeSong(song) {
  if (!song) return;
  var provider = songAccountProvider(song);
  var id = songAccountId(song, provider);
  var stateKey = songAccountStateKey(song);
  if (!id || !stateKey) {
    showToast('Không thể xác định bài hát để lưu yêu thích');
    return;
  }
  if (likeBusyMap[stateKey]) return;
  var currentlyLiked = isSongLiked(song);
  var next = !currentlyLiked;
  likeBusyMap[stateKey] = true;
  likedSongMap[stateKey] = next;
  var localMap = readLocalLikedSongs();
  if (next) {
    localMap[stateKey] = {
      id: song.id || id,
      provider: provider,
      name: song.name || song.title || '',
      artist: song.artist || '',
      album: song.album || '',
      cover: song.cover || '',
      duration: song.duration || 0,
      likedAt: Date.now()
    };
  } else {
    delete localMap[stateKey];
  }
  writeLocalLikedSongs(localMap);
  updateLikeButtons(song);
  safeRenderQueuePanel('like-toggle-optimistic', { scrollCurrent: miniQueueOpen });
  refreshSearchResultActionStates();
  try {
    await syncTrackWithLocalFavoritesBuiltInPlaylist(song, next);
    if ((typeof builtInPlaylistApiAvailable !== 'function' || !builtInPlaylistApiAvailable()) && typeof rebuildUserPlaylistsFromCatalog === 'function') {
      rebuildUserPlaylistsFromCatalog({ reason: 'local-favorites-sync' });
    }
    var adapter = songAccountAdapter(provider);
    if (adapter && adapter.like && adapter.likeUrl && isSongAccountLoggedIn(provider)) {
      var r = await apiJson(adapter.likeUrl, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ id: id, like: next, song: song })
      });
      if (r && (r.error || r.success === false)) throw new Error(r.error || r.message || 'LIKE_FAILED');
      if (r && r.liked != null) likedSongMap[stateKey] = !!r.liked;
    }
    showToast(next ? 'Đã thêm vào Bài hát yêu thích' : 'Đã xóa khỏi Bài hát yêu thích');
  } catch (err) {
    var errorText = String(err && err.message || '');
    if (/SCOPE|PERMISSION/i.test(errorText)) {
      showToast('Đã lưu cục bộ · Spotify thiếu quyền ghi danh sách yêu thích');
    } else if (/LOGIN_REQUIRED|AUTH_REQUIRED/i.test(errorText)) {
      showToast('Đã lưu cục bộ · Phiên đăng nhập Spotify đã hết hạn');
    } else {
      showToast(next ? 'Đã thêm vào Bài hát yêu thích' : 'Đã xóa khỏi Bài hát yêu thích');
    }
  } finally {
    delete likeBusyMap[stateKey];
    updateLikeButtons(song);
    safeRenderQueuePanel('like-toggle-final', { scrollCurrent: miniQueueOpen });
    refreshSearchResultActionStates();
  }
}
syncLocalLikedSongsIntoState();
function toggleLikeCurrent() { toggleLikeSong(currentCoverSong()); }
function toggleLikeSearchResult(i) { if (playlist[i]) toggleLikeSong(playlist[i]); }
function toggleLikeQueueIndex(i) { if (playQueue[i]) toggleLikeSong(playQueue[i]); }
function toggleLikeDetailSong(song) { toggleLikeSong(song); }
function openCollectModal(song) {
  if (!song) return;
  collectTargetSong = song;
  renderCollectModal();
  openGsapModal(document.getElementById('collect-modal'));
  var provider = songAccountProvider(song);
  var refresh = isSongAccountLoggedIn(provider) && typeof refreshUserPlaylists === 'function'
    ? refreshUserPlaylists(true)
    : (typeof refreshBuiltInPlaylists === 'function' ? refreshBuiltInPlaylists(true) : Promise.resolve());
  Promise.resolve(refresh).then(function () { renderCollectModal(); }).catch(function () { renderCollectModal(); });
}
function openCollectModalForCurrent() { openCollectModal(currentCoverSong()); }
function collectSearchResult(i) { if (playlist[i]) openCollectModal(playlist[i]); }
function collectQueueIndex(i) { if (playQueue[i]) openCollectModal(playQueue[i]); }
function collectDetailSong(song) { openCollectModal(song); }
function closeCollectModal() {
  closeGsapModal(document.getElementById('collect-modal'), function () {
    collectTargetSong = null;
    var input = document.getElementById('collect-new-name');
    if (input) input.value = '';
  });
}
function renderCollectModal() {
  var current = document.getElementById('collect-current');
  var list = document.getElementById('collect-list');
  if (!current || !list) return;
  var song = collectTargetSong || {};
  var cover = songCoverSrc(song, 80);
  var safeCover = cover ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(cover) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(cover).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(cover) : String(cover)).replace(/"/g, '&quot;'))) : '';
  current.innerHTML = (safeCover ? '<img src="' + safeCover + '" alt="">' : '<div class="cover-placeholder"></div>') +
    '<div style="min-width:0"><div class="collect-title">' + escHtml(song.name || 'Bài hát hiện tại') + '</div><div class="collect-sub">' + escHtml(song.artist || '') + '</div></div>';
  var provider = songAccountProvider(song);
  var adapter = songAccountAdapter(provider);
  var localRows = (builtInPlaylists || []).map(function (pl) {
    var thumb = pl.cover ? coverUrlWithSize(pl.cover, 80) : '';
    var safeThumb = thumb ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(thumb) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(thumb).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(thumb) : String(thumb)).replace(/"/g, '&quot;'))) : '';
    return '<div class="collect-item" data-collect-key="builtin:' + escHtml(String(pl.id || '')) + '" onclick="addCollectTargetToBuiltInPlaylist(this.getAttribute(\'data-built-in-pid\'))" data-built-in-pid="' + escHtml(String(pl.id || '')) + '">' +
      (safeThumb ? '<img src="' + safeThumb + '" alt="">' : '<div class="cover-placeholder built-in">MR</div>') +
      '<div style="min-width:0"><div class="collect-title">' + escHtml(pl.name || '') + '</div><div class="collect-sub">' + (pl.trackCount || 0) + ' bài · Trộn mọi nền tảng</div></div>' +
      '</div>';
  }).join('');
  var html = '<div class="collect-section-title"><span>Danh sách tích hợp Mineradio</span><small>Lưu cục bộ trên máy, không cần tài khoản</small></div>' +
    (localRows || '<div class="collect-empty compact">Chưa có danh sách phát tích hợp, nhập tên ở trên để tạo mới</div>');
  var canWritePlatform = !!(adapter && adapter.collect && adapter.playlistAddUrl && isSongAccountLoggedIn(provider));
  if (canWritePlatform) {
    var mine = userPlaylists.filter(function (pl) {
      return playlistAccountProvider(pl) === provider && !pl.subscribed && !pl.virtual;
    });
    if (mine.length) {
      html += '<div class="collect-section-title secondary"><span>Đồng bộ vào ' + escHtml(adapter.label) + '</span><small>Lưu vào tài khoản nền tảng</small></div>' + mine.map(function (pl) {
        var thumb = pl.cover ? coverUrlWithSize(pl.cover, 80) : '';
        var safeThumb = thumb ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(thumb) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(thumb).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(thumb) : String(thumb)).replace(/"/g, '&quot;'))) : '';
        return '<div class="collect-item" data-collect-key="platform:' + escHtml(String(pl.id || '')) + '" data-collect-pid="' + escHtml(String(pl.id || '')) + '" onclick="addCollectTargetToPlaylist(this.getAttribute(\'data-collect-pid\'))">' +
          (safeThumb ? '<img src="' + safeThumb + '" alt="">' : '<div class="cover-placeholder"></div>') +
          '<div style="min-width:0"><div class="collect-title">' + escHtml(pl.name || '') + '</div><div class="collect-sub">' + (pl.trackCount || 0) + ' bài</div></div>' +
          '</div>';
      }).join('');
    }
  }
  list.innerHTML = html;
  if (window.gsap) animateListItems(list, '.collect-item', { x: 0, y: 6, stagger: 0.012, duration: 0.18, limit: 18 });
}
function setCollectBusyPid(pid, busy, kind) {
  var list = document.getElementById('collect-list');
  if (!list) return;
  var key = (kind || 'platform') + ':' + String(pid);
  list.querySelectorAll('.collect-item').forEach(function (item) {
    item.classList.toggle('busy', !!busy && item.getAttribute('data-collect-key') === key);
  });
}
async function createPlaylistFromCollect() {
  var input = document.getElementById('collect-new-name');
  var name = input ? input.value.trim() : '';
  if (!name) { showToast('Vui lòng nhập tên danh sách phát'); return; }
  try {
    var created = await createBuiltInPlaylist(name, collectTargetSong);
    if (!created) return;
    if (input) input.value = '';
    closeCollectModal();
  } catch (err) {
    console.warn('[BuiltInPlaylistCreateCollect]', err);
    showToast('Tạo danh sách phát thất bại');
  }
}
async function addCollectTargetToBuiltInPlaylist(pid) {
  if (collectBusy || !collectTargetSong || !pid) return;
  collectBusy = true;
  setCollectBusyPid(pid, true, 'builtin');
  try {
    var added = await addTrackToBuiltInPlaylist(pid, collectTargetSong);
    if (added) closeCollectModal();
  } catch (err) {
    console.warn('[BuiltInPlaylistCollect]', err);
    showToast('Thêm vào danh sách phát thất bại');
  } finally {
    collectBusy = false;
    setCollectBusyPid(pid, false, 'builtin');
  }
}
function collectResultMessage(r) {
  if (!r) return 'Lưu vào danh sách phát thất bại';
  var msg = r.error || r.message || r.msg || '';
  if (/LOGIN_REQUIRED|AUTH_REQUIRED/i.test(String(msg))) return 'Phiên đăng nhập đã hết hạn, vui lòng kết nối lại';
  if (/SCOPE|PERMISSION/i.test(String(msg))) return 'Thiếu quyền ghi danh sách phát, vui lòng cấp quyền lại';
  if (/exist|already/i.test(String(msg))) return 'Bài hát đã có trong danh sách phát';
  return msg ? ('Lưu thất bại: ' + msg) : 'Lưu vào danh sách phát thất bại';
}
function playlistTracksPageUrl(adapter, pid, offset, limit) {
  var url = adapter.playlistTracksUrl + '?id=' + encodeURIComponent(pid);
  if (limit) url += '&limit=' + encodeURIComponent(String(limit));
  if (offset) url += '&offset=' + encodeURIComponent(String(offset));
  return url;
}
function playlistContainsAccountSong(tracks, song, provider) {
  var expected = songAccountIdentityValues(song, provider);
  if (!expected.length) return false;
  var expectedSet = Object.create(null);
  expected.forEach(function (id) { expectedSet[id] = true; });
  return (tracks || []).some(function (track) {
    return songAccountIdentityValues(track, provider).some(function (id) { return !!expectedSet[id]; });
  });
}
async function verifySongInPlaylist(pid, song) {
  var provider = songAccountProvider(song);
  var adapter = songAccountAdapter(provider);
  if (!pid || !adapter || !adapter.playlistTracksUrl || !songAccountId(song, provider)) return false;
  var pageLimit = 50;
  for (var attempt = 0; attempt < 3; attempt++) {
    if (attempt) {
      await new Promise(function (resolve) { setTimeout(resolve, attempt === 1 ? 360 : 820); });
    }
    try {
      var detail = await apiJson(playlistTracksPageUrl(adapter, pid, 0, pageLimit));
      var tracks = (detail && detail.tracks) || [];
      if (playlistContainsAccountSong(tracks, song, provider)) return true;
      var total = Math.max(0, Number(detail && (detail.total || (detail.playlist && detail.playlist.trackCount))) || 0);
      var lastOffset = total > pageLimit ? Math.max(0, total - pageLimit) : 0;
      if (lastOffset) {
        var lastPage = await apiJson(playlistTracksPageUrl(adapter, pid, lastOffset, pageLimit));
        if (playlistContainsAccountSong((lastPage && lastPage.tracks) || [], song, provider)) return true;
      }
    } catch (e) {
      console.warn(provider + ' collect verify failed:', e);
    }
  }
  return false;
}
async function addCollectTargetToPlaylist(pid) {
  if (collectBusy || !collectTargetSong || !pid) return;
  var targetSong = collectTargetSong;
  var provider = songAccountProvider(targetSong);
  var adapter = songAccountAdapter(provider);
  if (!adapter || !adapter.collect || !adapter.playlistAddUrl) {
    showToast(songAccountUnsupportedMessage(provider, 'collect'));
    return;
  }
  if (!ensureLoggedInForAction(provider)) return;
  collectBusy = true;
  setCollectBusyPid(pid, true);
  updateLikeButtons();
  showToast('Đang lưu vào danh sách phát...');
  try {
    var songId = songAccountId(targetSong, provider);
    if (!songId) throw new Error('Bài hát thiếu mã định danh ' + adapter.label);
    var r = await apiJson(adapter.playlistAddUrl, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pid: pid, id: songId, song: targetSong })
    });
    if (!r || r.error || r.success === false) throw new Error(collectResultMessage(r));
    showToast('Đã lưu vào danh sách phát');
    closeCollectModal();
    refreshUserPlaylists(true);
    setTimeout(function () {
      verifySongInPlaylist(pid, targetSong).then(function (ok) {
        if (!ok) console.warn(provider + ' collect submitted but verify did not find song yet:', pid, songId);
      });
    }, 900);
  } catch (err) {
    showToast(err && err.message ? err.message : 'Lưu vào danh sách phát thất bại');
  } finally {
    collectBusy = false;
    setCollectBusyPid(pid, false);
    updateLikeButtons();
  }
}
function cloneSong(song) { return hydrateCustomCover(Object.assign({}, song)); }
function avatarSrc(url) {
  if (!url) return '';
  return coverProxySrc(url, true);
}

// ============================================================
//  Tìm kiếm
