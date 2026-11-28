var playlistPanelDetailState = { key: '', loading: false, loadingMore: false, playlist: null, tracks: [], token: 0, total: 0, nextOffset: 0, hasMore: false, scrollTop: 0, controller: null, warmTimer: 0, renderLimit: PLAYLIST_DETAIL_INITIAL_RENDER, error: '', message: '' };
function queueVirtualSpacerHtml(height) {
  height = Math.max(0, Math.round(Number(height) || 0));
  return height ? '<div class="queue-virtual-spacer" aria-hidden="true" style="height:' + height + 'px"></div>' : '';
}
function queuePanelVirtualWindow(list, scroller, total, selfScroll, forceIndex) {
  total = Math.max(0, Number(total) || 0);
  if (!total) return { start: 0, end: 0, top: 0, bottom: 0 };
  var rowStep = QUEUE_VIRTUAL_ROW_STEP;
  var viewport = Math.max(rowStep * 4, Number(scroller && scroller.clientHeight) || rowStep * 9);
  var visibleRows = Math.max(4, Math.ceil(viewport / rowStep));
  var start = 0;
  if (forceIndex != null && forceIndex >= 0 && forceIndex < total) {
    start = Math.max(0, Math.floor(forceIndex - visibleRows * 0.42) - QUEUE_VIRTUAL_OVERSCAN);
  } else if (selfScroll) {
    start = Math.max(0, Math.floor((Number(scroller && scroller.scrollTop) || 0) / rowStep) - QUEUE_VIRTUAL_OVERSCAN);
  } else if (list && scroller && list.getBoundingClientRect && scroller.getBoundingClientRect) {
    var listRect = list.getBoundingClientRect();
    var scrollerRect = scroller.getBoundingClientRect();
    var visibleTop = Math.max(0, scrollerRect.top - listRect.top);
    start = Math.max(0, Math.floor(visibleTop / rowStep) - QUEUE_VIRTUAL_OVERSCAN);
  }
  var maxRows = visibleRows + QUEUE_VIRTUAL_OVERSCAN * 2;
  var end = Math.min(total, start + maxRows);
  start = Math.max(0, Math.min(start, Math.max(0, total - maxRows)));
  end = Math.min(total, Math.max(end, start + maxRows));
  return { start: start, end: end, top: start * rowStep, bottom: Math.max(0, total - end) * rowStep };
}
function scheduleQueuePanelVirtualRender() {
  if (queuePanelVirtualState.raf) return;
  queuePanelVirtualState.raf = requestAnimationFrame(function () {
    queuePanelVirtualState.raf = 0;
    if (miniQueueOpen) renderMiniQueuePanel({ animate: false, scrollCurrent: false });
    if (queueViewTab === 'queue' && isPlaylistPanelVisibleForRender()) {
      renderQueuePanel({ animate: false, scrollCurrent: false });
    }
  });
}
function maybeRequestPlaylistQueuePageFromScroller(scroller) {
  if (!scroller || typeof requestPlaylistQueueHydrationForBrowse !== 'function') return false;
  if (scroller.scrollTop + scroller.clientHeight < scroller.scrollHeight - QUEUE_VIRTUAL_ROW_STEP * 6) return false;
  return requestPlaylistQueueHydrationForBrowse();
}
function queuePanelItemKey(song, fallback) {
  try {
    if (typeof queueItemKey === 'function') return queueItemKey(song) || fallback;
  } catch (e) { }
  return song && (song.id || song.mid || song.localKey || song.name) || fallback;
}
function queuePanelListKey() {
  var total = playQueue && playQueue.length || 0;
  if (!total) return '0';
  return [
    total,
    queuePanelItemKey(playQueue[0], 'first'),
    queuePanelItemKey(playQueue[Math.max(0, total - 1)], 'last')
  ].join('|');
}
function resetQueuePanelRenderLimit() {
  queuePanelRenderLimit = QUEUE_PANEL_BATCH_SIZE;
  queuePanelRenderKey = queuePanelListKey();
}
function queuePanelVisibleLimit(total) {
  total = Math.max(0, Number(total) || 0);
  if (!total) {
    queuePanelRenderLimit = QUEUE_PANEL_BATCH_SIZE;
    queuePanelRenderKey = '0';
    return 0;
  }
  var key = queuePanelListKey();
  if (key !== queuePanelRenderKey) {
    queuePanelRenderKey = key;
    queuePanelRenderLimit = QUEUE_PANEL_BATCH_SIZE;
  }
  var base = Math.max(QUEUE_PANEL_BATCH_SIZE, queuePanelRenderLimit || QUEUE_PANEL_BATCH_SIZE);
  if (currentIdx >= 0 && currentIdx < total) {
    base = Math.max(base, Math.ceil((currentIdx + 1) / QUEUE_PANEL_BATCH_SIZE) * QUEUE_PANEL_BATCH_SIZE);
  }
  queuePanelRenderLimit = Math.min(total, base);
  return queuePanelRenderLimit;
}
function growQueuePanelRenderLimit(amount) {
  if (!playQueue.length) return false;
  var total = playQueue.length;
  var current = queuePanelVisibleLimit(total);
  var next = Math.min(total, current + (amount || QUEUE_PANEL_BATCH_SIZE));
  if (next <= current) return false;
  var panel = document.getElementById('playlist-panel');
  var keepTop = panel ? panel.scrollTop : 0;
  var miniList = document.getElementById('mini-queue-list');
  var keepMiniTop = miniList ? miniList.scrollTop : 0;
  queuePanelRenderLimit = next;
  renderQueuePanel({ animate: true, scrollCurrent: false });
  if (panel) panel.scrollTop = keepTop;
  if (miniList) {
    miniList = document.getElementById('mini-queue-list');
    if (miniList) miniList.scrollTop = keepMiniTop;
  }
  return true;
}
function maybeGrowQueuePanelRenderLimit() {
  var panel = document.getElementById('playlist-panel');
  if (!panel || queueViewTab !== 'queue' || !playQueue.length) return;
  if (queuePanelVisibleLimit(playQueue.length) >= playQueue.length) return;
  if (panel.scrollTop + panel.clientHeight >= panel.scrollHeight - 220) growQueuePanelRenderLimit();
}
function bindMiniQueueLazyRender() {
  var list = document.getElementById('mini-queue-list');
  if (!list || miniQueueLazyBound) return;
  miniQueueLazyBound = true;
  list.addEventListener('scroll', function () {
    if (!miniQueueOpen) return;
    scheduleQueuePanelVirtualRender();
    maybeRequestPlaylistQueuePageFromScroller(list);
  }, { passive: true });
}
function normalizePlaylistProvider(provider) {
  var p = String(provider || '').trim().toLowerCase();
  if (p === 'mineradio') return 'mineradio';
  if (p === 'ytmusic' || p === 'youtube' || p === 'youtube-music') return 'ytmusic';
  if (p === 'soundcloud' || p === 'sc') return 'soundcloud';
  if (p === 'nct' || p === 'nhaccuatui') return 'nct';
  if (p === 'spotify') return 'spotify';
  if (p === 'local') return 'local';
  return 'ytmusic';
}
function playlistProviderLabel(provider) {
  provider = normalizePlaylistProvider(provider);
  if (provider === 'mineradio') return 'MR';
  if (provider === 'soundcloud') return 'SC';
  if (provider === 'nct') return 'NCT';
  if (provider === 'spotify') return 'SP';
  if (provider === 'local') return 'Local';
  return 'YT';
}
function playlistProviderName(provider) {
  provider = normalizePlaylistProvider(provider);
  if (provider === 'mineradio') return 'Danh sách tích hợp Mineradio';
  if (provider === 'soundcloud') return 'SoundCloud';
  if (provider === 'nct') return 'NhacCuaTui';
  if (provider === 'spotify') return 'Spotify';
  if (provider === 'local') return 'Nhạc cục bộ';
  return 'YouTube Music';
}
function playlistPanelKey(provider, id) {
  provider = normalizePlaylistProvider(provider);
  return provider + ':' + String(id || '');
}
function playlistPanelProviderId(provider, id) {
  provider = normalizePlaylistProvider(provider);
  var raw = String(id || '');
  if (!raw) return '';
  if (raw.indexOf(provider + ':') === 0) return raw;
  return provider + ':' + raw;
}
function playlistCardPriority(pl) {
  if (!pl) return 10;
  if (pl.virtual || String(pl.id || '') === 'spotify-liked' || Number(pl.specialType || 0) === 5) return 0;
  return 1;
}
function prioritizePlaylistGroupItems(items) {
  return (items || []).map(function (pl, idx) {
    return { pl: pl, idx: idx, priority: playlistCardPriority(pl) };
  }).sort(function (a, b) {
    if (a.priority !== b.priority) return a.priority - b.priority;
    return a.idx - b.idx;
  }).map(function (entry) { return entry.pl; });
}
function playlistPanelNoticeHtml(text, isError) {
  text = String(text || '').trim();
  if (!text) text = 'Danh sách phát chưa có bài hát nào phát được';
  return '<div style="text-align:center;padding:14px 10px;color:' + (isError ? 'rgba(255,180,160,.82)' : 'rgba(255,255,255,.30)') + ';font-size:11.5px;line-height:1.55">' + escHtml(text) + '</div>';
}
function playlistPanelDetailRowsHtml(options) {
  options = options || {};
  var st = playlistPanelDetailState;
  var tracks = st.tracks || [];
  if (st.loading && !tracks.length) {
    return '<div class="pl-detail-row pl-detail-loading-row"><span class="queue-hydration-spinner spinning"></span><div style="flex:1;min-width:0"><div class="pl-detail-row-title">Đang tải lô bài hát đầu tiên</div><div class="pl-detail-row-artist">Tải xong sẽ có thể duyệt và phát ngay</div></div></div>';
  }
  if (!tracks.length) return playlistPanelNoticeHtml(st.message || st.error || '', !!st.error);
  var viewport = Math.max(280, Number(options.viewport) || Math.min(620, Math.round((window.innerHeight || 800) * 0.72)));
  var localScrollTop = Math.max(0, Number(options.scrollTop) || 0);
  var start = Math.max(0, Math.floor(localScrollTop / PLAYLIST_DETAIL_ROW_STEP) - PLAYLIST_DETAIL_VIRTUAL_OVERSCAN);
  var maxRows = Math.ceil(viewport / PLAYLIST_DETAIL_ROW_STEP) + PLAYLIST_DETAIL_VIRTUAL_OVERSCAN * 2;
  var end = Math.min(tracks.length, start + maxRows);
  start = Math.max(0, Math.min(start, Math.max(0, tracks.length - maxRows)));
  end = Math.min(tracks.length, Math.max(end, start + maxRows));
  var rows = '<div class="pl-detail-virtual-spacer" aria-hidden="true" style="height:' + (start * PLAYLIST_DETAIL_ROW_STEP) + 'px"></div>';
  rows += tracks.slice(start, end).map(function (song, localIndex) {
    var i = start + localIndex;
    var thumb = songCoverSrc(song, 60);
    var safeThumb = thumb ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(thumb) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(thumb).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(thumb) : String(thumb)).replace(/"/g, '&quot;'))) : '';
    var imgTag = safeThumb ? '<img src="' + safeThumb + '" alt="" loading="lazy" decoding="async" onerror="this.style.opacity=0.2">' : '<div style="width:34px;height:34px;border-radius:7px;background:rgba(255,255,255,.06);flex:0 0 auto"></div>';
    var removeButton = normalizePlaylistProvider((st.key || '').split(':')[0]) === 'mineradio'
      ? '<button type="button" class="pl-detail-remove" data-pl-detail-remove="' + i + '" title="Xóa khỏi danh sách phát" aria-label="Xóa khỏi danh sách phát">×</button>'
      : '';
    return '<div class="pl-detail-row" data-pl-detail-row="' + i + '">' +
      imgTag +
      '<div style="flex:1;min-width:0"><div class="pl-detail-row-title">' + escHtml(song.name || '') + '</div>' +
      '<button type="button" class="pl-detail-row-artist" data-pl-detail-artist="' + i + '">' + escHtml(song.artist || 'Nghệ sĩ chưa rõ') + '</button></div>' + removeButton +
      '</div>';
  }).join('');
  rows += '<div class="pl-detail-virtual-spacer" aria-hidden="true" style="height:' + (Math.max(0, tracks.length - end) * PLAYLIST_DETAIL_ROW_STEP) + 'px"></div>';
  if (st.error) {
    rows += '<div class="pl-detail-progress">Tải tiếp bài hát thất bại, hãy mở lại danh sách phát để thử lại</div>';
  } else if (st.hasMore || st.loadingMore) {
    rows += '<div class="pl-detail-progress"><span class="queue-hydration-spinner' + (st.loadingMore ? ' spinning' : '') + '"></span><span>' +
      (st.loadingMore ? 'Đang tải trước các bài tiếp theo ' : 'Cuộn tiếp để tải thêm ') + tracks.length + (st.total ? '/' + st.total : '') + '</span></div>';
  } else if (tracks.length > PLAYLIST_DETAIL_INITIAL_RENDER) {
    rows += '<div class="pl-detail-progress">Đã tải toàn bộ ' + tracks.length + ' bài</div>';
  }
  return rows;
}
var PLAYLIST_REORDER_STORE_KEY = 'mineradio-playlist-reorder-v1';
function playlistReorderKey(pl) {
  if (!pl) return '';
  return playlistPanelKey(normalizePlaylistProvider(pl.provider), pl.id);
}
function readPlaylistReorderKeys() {
  try {
    var raw = localStorage.getItem(PLAYLIST_REORDER_STORE_KEY);
    var keys = raw ? JSON.parse(raw) : [];
    return Array.isArray(keys) ? keys.filter(Boolean) : [];
  } catch (e) {
    return [];
  }
}
function savePlaylistReorderKeys() {
  try {
    localStorage.setItem(PLAYLIST_REORDER_STORE_KEY, JSON.stringify(userPlaylists.map(playlistReorderKey).filter(Boolean)));
  } catch (e) { }
}
function applyUserPlaylistOrder() {
  if (!userPlaylists || !userPlaylists.length) return false;
  var keys = readPlaylistReorderKeys();
  if (!keys.length) return false;
  var rank = {};
  keys.forEach(function (key, idx) {
    if (rank[key] == null) rank[key] = idx;
  });
  userPlaylists = userPlaylists.map(function (pl, idx) {
    return { pl: pl, idx: idx, rank: rank[playlistReorderKey(pl)] };
  }).sort(function (a, b) {
    var ar = a.rank;
    var br = b.rank;
    var ah = ar != null;
    var bh = br != null;
    if (ah && bh) return ar - br;
    if (ah) return -1;
    if (bh) return 1;
    return a.idx - b.idx;
  }).map(function (entry) { return entry.pl; });
  return true;
}
function moveUserPlaylistIndex(fromIdx, toIdx, opts) {
  opts = opts || {};
  fromIdx = Math.round(Number(fromIdx));
  toIdx = Math.round(Number(toIdx));
  if (!userPlaylists || !userPlaylists.length) return false;
  if (!isFinite(fromIdx) || !isFinite(toIdx)) return false;
  if (fromIdx < 0 || fromIdx >= userPlaylists.length) return false;
  toIdx = Math.max(0, Math.min(userPlaylists.length - 1, toIdx));
  if (fromIdx === toIdx) return false;
  var item = userPlaylists.splice(fromIdx, 1)[0];
  userPlaylists.splice(toIdx, 0, item);
  playlistCatalogRevision += 1;
  savePlaylistReorderKeys();
  if (opts.renderPanel !== false) renderUserPlaylistsList({ animate: false });
  if (opts.rebuildShelf !== false) safeShelfRebuild('playlist-reorder', true);
  return true;
}
function playlistTracksEndpoint(provider, id, params) {
  provider = normalizePlaylistProvider(provider);
  var query = 'id=' + encodeURIComponent(id);
  if (params) {
    Object.keys(params).forEach(function (key) {
      if (params[key] == null || params[key] === '') return;
      query += '&' + encodeURIComponent(key) + '=' + encodeURIComponent(params[key]);
    });
  }
  if (provider === 'spotify') return '/api/spotify/playlist/tracks?' + query;
  return '/api/playlist/tracks?provider=' + encodeURIComponent(provider) + '&' + query;
}
function webFallbackPlaylistTracksPage(id, params) {
  id = String(id || '');
  params = params || {};
  var offset = Math.max(0, Math.floor(Number(params.offset) || 0));
  var limit = Math.max(1, Math.min(500, Math.floor(Number(params.limit) || 96)));
  var favId = typeof WEB_LOCAL_FAVORITES_PLAYLIST_ID !== 'undefined' ? WEB_LOCAL_FAVORITES_PLAYLIST_ID : 'web-local-favorites';
  if (id === favId) {
    var favTracks = typeof readWebLocalFavoritesTracks === 'function' ? readWebLocalFavoritesTracks() : [];
    var favSlice = favTracks.slice(offset, offset + limit);
    var favNext = offset + favSlice.length;
    return Promise.resolve({
      ok: true,
      playlist: { id: id, provider: 'mineradio', webLocalFavorites: true, name: 'Bài hát yêu thích (Cục bộ)', trackCount: favTracks.length, cover: (favTracks[0] && favTracks[0].cover) || '' },
      tracks: favSlice,
      total: favTracks.length,
      nextOffset: favNext,
      hasMore: favNext < favTracks.length
    });
  }
  var importedList = typeof readWebImportedPlaylists === 'function' ? readWebImportedPlaylists() : [];
  var found = importedList.find(function (pl) { return pl && String(pl.id) === id; });
  if (!found) {
    return Promise.resolve({ ok: false, playlist: null, tracks: [], total: 0, nextOffset: 0, hasMore: false, error: 'WEB_PLAYLIST_NOT_FOUND' });
  }
  var tracks = Array.isArray(found.tracks) ? found.tracks : [];
  var slice = tracks.slice(offset, offset + limit);
  var nextOffset = offset + slice.length;
  return Promise.resolve({
    ok: true,
    playlist: { id: id, provider: 'mineradio', webImported: true, name: found.name, trackCount: tracks.length, cover: found.cover || (tracks[0] && tracks[0].cover) || '' },
    tracks: slice,
    total: tracks.length,
    nextOffset: nextOffset,
    hasMore: nextOffset < tracks.length
  });
}
function fetchPlaylistTracksPage(provider, id, params, requestOptions) {
  provider = normalizePlaylistProvider(provider);
  if (provider === 'mineradio') {
    if (typeof builtInPlaylistApiAvailable === 'function' && builtInPlaylistApiAvailable()) {
      return builtInPlaylistTracksPage(id, params || {});
    }
    return webFallbackPlaylistTracksPage(id, params || {});
  }
  return apiJson(playlistTracksEndpoint(provider, id, params), requestOptions || {});
}
function playlistPanelDetailHtml(pl, provider, detailWindow) {
  provider = normalizePlaylistProvider(provider);
  var key = playlistPanelKey(provider, pl && pl.id);
  if (playlistPanelDetailState.key !== key) return '';
  var tracks = playlistPanelDetailState.tracks || [];
  var loading = playlistPanelDetailState.loading;
  var cover = pl && pl.cover ? pl.cover : '';
  var safeCover = cover ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(cover) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(cover).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(cover) : String(cover)).replace(/"/g, '&quot;'))) : '';
  var img = safeCover ? '<img class="pl-detail-cover" src="' + safeCover + '" alt="" decoding="async" onerror="this.style.opacity=0.2">' : '<div class="pl-detail-cover"></div>';
  var expectedTotal = Math.max(tracks.length, Number(playlistPanelDetailState.total) || Number(pl.trackCount) || 0);
  var rows = playlistPanelDetailRowsHtml(detailWindow);
  var canUncollect = !!(pl && pl.subscribed && !pl.virtual && provider === 'spotify');
  var collectionButton = canUncollect
    ? '<button class="fx-mini-btn ghost pl-detail-top-btn" type="button" data-pl-detail-collection="0">Bỏ lưu</button>'
    : '';
  var builtInActions = (provider === 'mineradio' && !(pl && pl.webLocalFavorites))
    ? '<button class="fx-mini-btn ghost pl-detail-top-btn" type="button" data-pl-detail-rename="1">Đổi tên</button><button class="fx-mini-btn ghost pl-detail-top-btn danger" type="button" data-pl-detail-delete="1">Xóa</button>'
    : '';
  var topButton = provider === 'mineradio' ? '' : '<button class="fx-mini-btn ghost pl-detail-top-btn" type="button" data-pl-detail-top="1">Về đầu</button>';
  return '<div class="pl-inline-detail" data-pl-detail="' + escHtml(key) + '" style="height:' + playlistPanelDetailShellHeight() + 'px">' +
    '<div class="pl-detail-sticky">' +
    '<div class="pl-detail-head">' + img + '<div style="flex:1;min-width:0"><div class="pl-detail-title">' + escHtml(pl.name || 'Chi tiết danh sách phát') + '</div><div class="pl-detail-sub">' + escHtml((expectedTotal || tracks.length || 0) + ' bài · ' + (pl.creator || playlistProviderName(provider))) + '</div></div><div class="pl-detail-count">' + (loading && !tracks.length ? 'Đang tải' : (tracks.length + (expectedTotal > tracks.length ? '/' + expectedTotal : ''))) + '</div></div>' +
    '<div class="pl-detail-actions"><button class="pl-detail-play" type="button" data-pl-detail-play="' + escHtml(key) + '"><svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z"/></svg>Phát danh sách</button>' + collectionButton + builtInActions + topButton + '</div>' +
    '</div>' +
    '<div class="pl-detail-list" data-pl-detail-scroll="' + escHtml(key) + '">' + rows + '</div>' +
    '</div>';
}
function renderPlaylistPanelDetailState() {
  renderUserPlaylistsList();
}
function scrollPlaylistPanelToTop() {
  var panel = document.getElementById('playlist-panel');
  if (!panel) return;
  try { panel.scrollTo({ top: 0, behavior: 'smooth' }); }
  catch (e) { panel.scrollTop = 0; }
}
function scrollPlaylistPanelDetailIntoView(key) {
  var panel = document.getElementById('playlist-panel');
  if (!panel || !key) return;
  requestAnimationFrame(function () {
    var detail = null;
    Array.prototype.some.call(panel.querySelectorAll('[data-pl-detail]'), function (node) {
      if (node.getAttribute('data-pl-detail') === key) {
        detail = node;
        return true;
      }
      return false;
    });
    if (!detail) return;
    var anchor = detail.previousElementSibling || detail;
    var toolbar = panel.querySelector('.queue-toolbar');
    var safeOffset = 126;
    if (toolbar) {
      var toolbarTop = 82;
      try { toolbarTop = parseFloat(getComputedStyle(toolbar).top) || toolbarTop; } catch (e) { }
      safeOffset = Math.max(safeOffset, toolbarTop + toolbar.offsetHeight + 12);
    }
    var top = Math.max(0, anchor.offsetTop - safeOffset);
    try { panel.scrollTo({ top: top, behavior: 'smooth' }); }
    catch (e) { panel.scrollTop = top; }
  });
}
function cancelPlaylistPanelDetailRequest() {
  if (playlistPanelDetailState.warmTimer) clearTimeout(playlistPanelDetailState.warmTimer);
  playlistPanelDetailState.warmTimer = 0;
  if (playlistPanelDetailState.controller) {
    try { playlistPanelDetailState.controller.abort(); } catch (e) { }
  }
  playlistPanelDetailState.controller = null;
}
function appendPlaylistPanelDetailTracks(target, incoming) {
  var seen = Object.create(null);
  (target || []).forEach(function (song, index) { seen[queuePanelItemKey(song, 'old:' + index)] = true; });
  var added = 0;
  (incoming || []).forEach(function (song, index) {
    var key = queuePanelItemKey(song, 'new:' + index);
    if (!song || seen[key]) return;
    seen[key] = true;
    target.push(song);
    added += 1;
  });
  return added;
}
function renderPlaylistPanelDetailRows() {
  if (!playlistPanelDetailState.key) return;
  renderUserPlaylistsList({ animate: false, preserveScroll: true });
}
function bindPlaylistPanelDetailScroller() {
  // Chi tiết danh sách phát dùng chung trục cuộn với #playlist-panel.
}
async function loadMorePlaylistPanelDetailTracks(reason) {
  var st = playlistPanelDetailState;
  if (!st.key || st.loadingMore || (reason !== 'initial' && !st.hasMore)) return false;
  var parts = st.key.split(':');
  var provider = normalizePlaylistProvider(parts[0]);
  var pid = parts.slice(1).join(':');
  var offset = reason === 'initial' ? 0 : Math.max(0, Number(st.nextOffset) || st.tracks.length);
  var token = st.token;
  var controller = window.AbortController ? new AbortController() : null;
  var timer = controller ? setTimeout(function () { controller.abort(); }, 12000) : 0;
  st.controller = controller;
  st.loadingMore = reason !== 'initial';
  if (st.loadingMore) renderPlaylistPanelDetailRows();
  try {
    var r = await fetchPlaylistTracksPage(provider, pid, { limit: PLAYLIST_DETAIL_BATCH_SIZE, offset: offset }, controller ? { signal: controller.signal } : { timeoutMs: 12000 });
    if (playlistPanelDetailState.token !== token || playlistPanelDetailState.key !== st.key) return false;
    var rawTracks = r && r.tracks || [];
    if (r && r.error && !rawTracks.length) throw new Error(r.message || r.error);
    var mapped = rawTracks.map(cloneSong);
    var added = appendPlaylistPanelDetailTracks(st.tracks, mapped);
    var responseTotal = Number(r && (r.total || (r.playlist && r.playlist.trackCount))) || 0;
    st.total = Math.max(st.total || 0, responseTotal, st.tracks.length);
    st.nextOffset = Math.max(offset + rawTracks.length, Number(r && r.nextOffset) || 0);
    st.hasMore = !!(r && r.hasMore);
    if (!rawTracks.length || (!added && st.nextOffset <= offset)) st.hasMore = false;
    st.loading = false;
    st.loadingMore = false;
    st.error = (r && r.error) || '';
    st.message = (r && (r.message || r.warning)) || '';
    if (r && r.playlist) st.playlist = Object.assign({}, st.playlist || {}, r.playlist);
    if (reason === 'initial') {
      renderPlaylistPanelDetailState();
      scrollPlaylistPanelDetailIntoView(st.key);
      if (st.hasMore) {
        st.warmTimer = setTimeout(function () {
          st.warmTimer = 0;
          if (playlistPanelDetailState.token === token && playlistPanelDetailState.key === st.key) loadMorePlaylistPanelDetailTracks('warm');
        }, 320);
      }
    } else {
      renderPlaylistPanelDetailRows();
    }
    return added > 0;
  } catch (e) {
    if (playlistPanelDetailState.token !== token || (e && e.name === 'AbortError')) return false;
    console.warn('[PlaylistPanelDetailPage]', pid, reason, e);
    st.loading = false;
    st.loadingMore = false;
    st.hasMore = false;
    st.error = 'PLAYLIST_DETAIL_PAGE_FAILED';
    st.message = st.tracks.length ? 'Tải tiếp bài hát thất bại, cuộn tiếp để thử lại' : 'Không thể tải chi tiết danh sách phát, vui lòng thử lại sau';
    if (reason === 'initial') renderPlaylistPanelDetailState();
    else renderPlaylistPanelDetailRows();
    return false;
  } finally {
    if (timer) clearTimeout(timer);
    if (playlistPanelDetailState.token === token && playlistPanelDetailState.controller === controller) playlistPanelDetailState.controller = null;
  }
}
async function openPlaylistPanelDetail(provider, pid, title) {
  if (!pid) return;
  provider = normalizePlaylistProvider(provider);
  var key = playlistPanelKey(provider, pid);
  var pl = userPlaylists.find(function (item) { return playlistPanelKey(normalizePlaylistProvider(item.provider), item.id) === key; }) || { id: pid, provider: provider, name: title || 'Chi tiết danh sách phát' };
  if (playlistPanelDetailState.key === key) {
    cancelPlaylistPanelDetailRequest();
    playlistPanelDetailState.key = '';
    playlistPanelDetailState.tracks = [];
    playlistPanelDetailState.playlist = null;
    playlistPanelDetailState.renderLimit = PLAYLIST_DETAIL_INITIAL_RENDER;
    playlistPanelDetailState.error = '';
    playlistPanelDetailState.message = '';
    renderPlaylistPanelDetailState();
    return;
  }
  cancelPlaylistPanelDetailRequest();
  var token = ++playlistPanelDetailState.token;
  playlistPanelDetailState = { key: key, loading: true, loadingMore: false, playlist: pl, tracks: [], token: token, total: Number(pl.trackCount) || 0, nextOffset: 0, hasMore: true, scrollTop: 0, controller: null, warmTimer: 0, renderLimit: PLAYLIST_DETAIL_INITIAL_RENDER, error: '', message: '' };
  renderPlaylistPanelDetailState();
  scrollPlaylistPanelDetailIntoView(key);
  await loadMorePlaylistPanelDetailTracks('initial');
}
function playPlaylistPanelDetail() {
  var st = playlistPanelDetailState;
  if (!st || !st.key) return;
  var parts = st.key.split(':');
  var provider = normalizePlaylistProvider(parts[0]);
  var pid = parts.slice(1).join(':');
  loadPlaylistIntoQueueById(playlistPanelProviderId(provider, pid), true, st.playlist && st.playlist.name || '');
}
async function togglePlaylistPanelCollection(collected) {
  var state = playlistPanelDetailState;
  if (!state || !state.key || !state.playlist) return;
  var parts = state.key.split(':');
  var provider = normalizePlaylistProvider(parts[0]);
  var id = parts.slice(1).join(':');
  var endpoint = provider === 'spotify' ? '/api/spotify/playlist/collect' : '';
  if (!endpoint) {
    showToast(playlistProviderName(provider) + ' chưa hỗ trợ đồng bộ lưu danh sách phát');
    return;
  }
  try {
    var result = await apiJson(endpoint, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        id: id,
        playlistId: id,
        subscribed: !!collected,
        collected: !!collected,
        spotifyUri: state.playlist.spotifyUri || '',
      })
    });
    if (!result || result.error || result.success === false) throw new Error(result && (result.message || result.error) || 'PLAYLIST_COLLECTION_FAILED');
    showToast(collected ? 'Đã lưu danh sách phát' : 'Đã bỏ lưu danh sách phát');
    cancelPlaylistPanelDetailRequest();
    playlistPanelDetailState.key = '';
    playlistPanelDetailState.tracks = [];
    playlistPanelDetailState.playlist = null;
    await refreshUserPlaylists(true);
    renderPlaylistPanelDetailState();
  } catch (err) {
    showToast(/SCOPE|PERMISSION/i.test(String(err && err.message || ''))
      ? 'Vui lòng cấp quyền lại trước khi thay đổi danh sách phát đã lưu'
      : 'Thao tác lưu danh sách phát thất bại');
  }
}
function playPlaylistPanelDetailTrack(index) {
  var tracks = playlistPanelDetailState.tracks || [];
  if (!tracks[index]) return;
  var parts = playlistPanelDetailState.key.split(':');
  var provider = normalizePlaylistProvider(parts[0]);
  var pid = parts.slice(1).join(':');
  loadPlaylistIntoQueueById(playlistPanelProviderId(provider, pid), true, playlistPanelDetailState.playlist && playlistPanelDetailState.playlist.name || '', {
    seedTracks: tracks,
    startIndex: index,
    total: playlistPanelDetailState.total,
    nextOffset: playlistPanelDetailState.nextOffset,
    hasMore: playlistPanelDetailState.hasMore,
    preserveHomeState: true
  });
}
function openPlaylistPanelDetailArtist(index) {
  var song = playlistPanelDetailState.tracks && playlistPanelDetailState.tracks[index];
  if (song) openArtistDetailForSong(song);
}
function growPlaylistPanelDetailRenderLimit(amount) {
  return loadMorePlaylistPanelDetailTracks('manual');
}
function maybeGrowPlaylistPanelDetailRenderLimit() {
  var panel = document.getElementById('playlist-panel');
  var detail = panel && panel.querySelector('.pl-inline-detail[data-pl-detail]');
  if (!panel || !detail || !playlistPanelDetailState.hasMore || playlistPanelDetailState.loadingMore) return;
  var panelRect = panel.getBoundingClientRect();
  var detailRect = detail.getBoundingClientRect();
  if (detailRect.bottom <= panelRect.bottom + PLAYLIST_DETAIL_ROW_STEP * 8) loadMorePlaylistPanelDetailTracks('scroll');
}
function resetPlaylistPanelRenderLimit() {
  playlistPanelRenderLimit = PLAYLIST_PANEL_BATCH_SIZE;
}
var playlistPanelVirtualCache = { revision: -1, detailKey: '', detailSig: '', entries: [], offsets: [0], totalHeight: 0, raf: 0 };
function playlistPanelDetailShellHeight() {
  var st = playlistPanelDetailState || {};
  var rows = Math.max(st.loading && !(st.tracks && st.tracks.length) ? 1 : 0, st.tracks && st.tracks.length || 0);
  var noticeHeight = rows ? 0 : 74;
  var footerHeight = st.error || st.hasMore || st.loadingMore || rows > PLAYLIST_DETAIL_INITIAL_RENDER ? PLAYLIST_DETAIL_OUTER_FOOTER_HEIGHT : 12;
  return PLAYLIST_DETAIL_OUTER_CHROME_HEIGHT + rows * PLAYLIST_DETAIL_ROW_STEP + noticeHeight + footerHeight;
}
function playlistPanelGroupKey(pl) {
  return normalizePlaylistProvider(pl && pl.provider);
}
function playlistPanelBuildVirtualEntries() {
  var detailSig = [
    playlistPanelDetailState.key || '',
    playlistPanelDetailState.loading ? 1 : 0,
    playlistPanelDetailState.loadingMore ? 1 : 0,
    playlistPanelDetailState.tracks && playlistPanelDetailState.tracks.length || 0,
    playlistPanelDetailState.total || 0,
    playlistPanelDetailState.hasMore ? 1 : 0,
    playlistPanelDetailState.error || ''
  ].join('|');
  if (playlistPanelVirtualCache.revision === playlistCatalogRevision &&
      playlistPanelVirtualCache.detailKey === playlistPanelDetailState.key &&
      playlistPanelVirtualCache.detailSig === detailSig) return playlistPanelVirtualCache;
  var labels = {
    mineradio: 'Danh sách tích hợp Mineradio',
    spotify: 'Danh sách phát Spotify',
    ytmusic: 'YouTube Music',
    soundcloud: 'SoundCloud',
    nct: 'NhacCuaTui',
    local: 'Nhạc cục bộ'
  };
  var order = ['mineradio', 'spotify', 'ytmusic', 'soundcloud', 'nct', 'local'];
  var groups = { mineradio: [], spotify: [], ytmusic: [], soundcloud: [], nct: [], local: [] };
  userPlaylists.forEach(function (pl, sourceIndex) {
    var key = playlistPanelGroupKey(pl);
    if (!groups[key]) groups[key] = [];
    groups[key].push({ pl: pl, sourceIndex: sourceIndex });
  });
  var entries = [];
  order.forEach(function (key) {
    var items = (groups[key] || []).sort(function (a, b) {
      var priority = playlistCardPriority(a.pl) - playlistCardPriority(b.pl);
      return priority || (a.sourceIndex - b.sourceIndex);
    });
    if (!items.length) return;
    entries.push({ type: 'label', key: key, label: labels[key] || key, height: 31 });
    items.forEach(function (entry) {
      entries.push({ type: 'card', pl: entry.pl, sourceIndex: entry.sourceIndex, height: 69 });
      var cardKey = playlistPanelKey(normalizePlaylistProvider(entry.pl.provider), entry.pl.id);
      if (playlistPanelDetailState.key === cardKey) {
        entries.push({ type: 'detail', pl: entry.pl, provider: normalizePlaylistProvider(entry.pl.provider), height: playlistPanelDetailShellHeight() });
      }
    });
  });
  var offsets = [0];
  entries.forEach(function (entry) { offsets.push(offsets[offsets.length - 1] + entry.height); });
  playlistPanelVirtualCache = {
    revision: playlistCatalogRevision,
    detailKey: playlistPanelDetailState.key,
    detailSig: detailSig,
    entries: entries,
    offsets: offsets,
    totalHeight: offsets[offsets.length - 1] || 0,
    raf: playlistPanelVirtualCache.raf || 0
  };
  return playlistPanelVirtualCache;
}
function playlistPanelOffsetIndex(offsets, value) {
  var lo = 0, hi = Math.max(0, offsets.length - 1);
  while (lo < hi) {
    var mid = Math.floor((lo + hi + 1) / 2);
    if (offsets[mid] <= value) lo = mid;
    else hi = mid - 1;
  }
  return Math.max(0, Math.min(offsets.length - 2, lo));
}
function playlistCatalogFooterHtml() {
  var state = playlistCatalogSyncState || {};
  var providerStates = state.providers || {};
  var totals = Object.keys(providerStates).reduce(function (acc, key) {
    var item = providerStates[key] || {};
    acc.loaded += Number(item.loaded) || 0;
    acc.total += Math.max(Number(item.total) || 0, Number(item.loaded) || 0);
    if (item.hasMore || item.loading) acc.pending = true;
    return acc;
  }, { loaded: 0, total: 0, pending: !!state.loading });
  if (!totals.pending && !state.error) return '';
  var label = state.error
    ? ('Một số danh sách phát tải thất bại · Đã hiển thị ' + userPlaylists.length)
    : ('Đang tải danh sách phát ở nền · ' + totals.loaded + (totals.total ? '/' + totals.total : ''));
  return '<div class="playlist-catalog-status"><span class="queue-hydration-spinner spinning"></span><span>' + label + '</span></div>';
}
function schedulePlaylistPanelVirtualRender() {
  if (playlistPanelVirtualCache.raf) return;
  playlistPanelVirtualCache.raf = requestAnimationFrame(function () {
    playlistPanelVirtualCache.raf = 0;
    if (queueViewTab !== 'playlists') return;
    renderUserPlaylistsList({ animate: false, preserveScroll: true });
  });
}
function bindPlaylistPanelLazyRender() {
  var panel = document.getElementById('playlist-panel');
  bindMiniQueueLazyRender();
  if (!panel || playlistPanelLazyBound) return;
  playlistPanelLazyBound = true;
  panel.addEventListener('scroll', function () {
    if (queueViewTab === 'queue') {
      scheduleQueuePanelVirtualRender();
      maybeRequestPlaylistQueuePageFromScroller(panel);
    }
    if (queueViewTab === 'playlists') {
      schedulePlaylistPanelVirtualRender();
      maybeGrowPlaylistPanelDetailRenderLimit();
    }
  }, { passive: true });
}
function renderUserPlaylistsList(opts) {
  opts = opts || {};
  var $pl = document.getElementById('pl-list');
  var seq = ++playlistRenderSeq;
  if (!userPlaylists.length) {
    $pl.innerHTML = playlistCatalogSyncState && playlistCatalogSyncState.loading
      ? miniQueueSkeleton() + playlistCatalogFooterHtml()
      : '<div style="text-align:center;padding:24px 0;color:rgba(255,255,255,.32);font-size:11.5px">Chưa có danh sách phát nào</div>';
    return;
  }
  var panel = document.getElementById('playlist-panel');
  var keepTop = panel ? panel.scrollTop : 0;
  function playlistCardHtml(pl, sourceIndex) {
    var provider = normalizePlaylistProvider(pl.provider);
    var providerLabel = playlistProviderLabel(provider);
    var thumb = pl.cover ? pl.cover : '';
    var safeThumb = thumb ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(thumb) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(thumb).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(thumb) : String(thumb)).replace(/"/g, '&quot;'))) : '';
    var imgTag = safeThumb ? '<img src="' + safeThumb + '" alt="" loading="lazy" decoding="async" onerror="this.style.opacity=0.2">' : (provider === 'mineradio' ? '<div class="pl-built-in-placeholder">MR</div>' : '<div style="width:44px;height:44px;border-radius:8px;background:rgba(255,255,255,.06);flex-shrink:0"></div>');
    var key = playlistPanelKey(provider, pl.id);
    var isExpanded = playlistPanelDetailState.key === key;
    var expanded = isExpanded ? ' expanded' : '';
    return '<div class="pl-card' + expanded + '" aria-expanded="' + (isExpanded ? 'true' : 'false') + '" data-playlist-provider="' + provider + '" data-playlist-id="' + escHtml(String(pl.id || '')) + '" data-playlist-title="' + escHtml(pl.name || '') + '" data-playlist-index="' + sourceIndex + '">' +
      imgTag +
      '<div style="flex:1;min-width:0"><div class="pl-name">' + escHtml(pl.name) + '<span class="tag-source ' + provider + '" style="margin-left:6px;vertical-align:1px">' + providerLabel + '</span></div><div class="pl-sub">' + pl.trackCount + ' bài · ' + escHtml(pl.creator || '') + '</div></div>' +
      '</div>';
  }
  var cache = playlistPanelBuildVirtualEntries();
  var listRect = $pl.getBoundingClientRect();
  var panelRect = panel && panel.getBoundingClientRect ? panel.getBoundingClientRect() : { top: 0 };
  var visibleTop = panel ? Math.max(0, panelRect.top - listRect.top) : 0;
  var viewport = Math.max(420, Number(panel && panel.clientHeight) || 620);
  var start = playlistPanelOffsetIndex(cache.offsets, Math.max(0, visibleTop - PLAYLIST_CARD_VIRTUAL_OVERSCAN_PX));
  var end = Math.min(cache.entries.length, playlistPanelOffsetIndex(cache.offsets, visibleTop + viewport + PLAYLIST_CARD_VIRTUAL_OVERSCAN_PX) + 1);
  var topHeight = cache.offsets[start] || 0;
  var bottomHeight = Math.max(0, cache.totalHeight - (cache.offsets[end] || cache.totalHeight));
  var html = '<div class="playlist-virtual-spacer" aria-hidden="true" style="height:' + Math.round(topHeight) + 'px"></div>';
  for (var entryIndex = start; entryIndex < end; entryIndex++) {
    var entry = cache.entries[entryIndex];
    if (entry.type === 'label') html += '<div class="pl-section-label">' + entry.label + '</div>';
    else if (entry.type === 'card') html += playlistCardHtml(entry.pl, entry.sourceIndex);
    else if (entry.type === 'detail') {
      var entryTop = cache.offsets[entryIndex] || 0;
      var detailRowScrollTop = Math.max(0, visibleTop - entryTop - PLAYLIST_DETAIL_OUTER_CHROME_HEIGHT);
      html += playlistPanelDetailHtml(entry.pl, entry.provider, { scrollTop: detailRowScrollTop, viewport: viewport });
    }
  }
  html += '<div class="playlist-virtual-spacer" aria-hidden="true" style="height:' + Math.round(bottomHeight) + 'px"></div>' + playlistCatalogFooterHtml();
  $pl.innerHTML = html;
  if (panel && opts.preserveScroll) panel.scrollTop = keepTop;
  bindPlaylistPanelDetailScroller();
  if (typeof requestNextPlaylistCatalogPage === 'function' && end >= cache.entries.length - 8) requestNextPlaylistCatalogPage('panel-near-end');
  if (opts.animate && seq === playlistRenderSeq) animateVisiblePanelList($pl, '.pl-card', document.getElementById('playlist-panel'));
}
function renderMyPodcastCollections(opts) {
  opts = opts || {};
  var $pod = document.getElementById('podcast-list');
  if (!$pod) return;
  var items = myPodcastCollections || [];
  if (!items.length) {
    $pod.innerHTML = '<div style="text-align:center;padding:14px 0;color:rgba(255,255,255,.32);font-size:11.5px">Tìm kiếm Podcast ở khung tìm kiếm để phát ngay</div>';
    return;
  }
  $pod.innerHTML = items.map(function (pc) {
    var thumb = pc.cover ? coverUrlWithSize(pc.cover, 88) : '';
    var safeThumb = thumb ? (typeof safeImgSrcAttr === 'function' ? safeImgSrcAttr(thumb) : (/^(?:javascript|vbscript):|^data:text\/html/i.test(String(thumb).trim()) ? '' : (typeof escHtml === 'function' ? escHtml(thumb) : String(thumb)).replace(/"/g, '&quot;'))) : '';
    var imgTag = safeThumb ? '<img src="' + safeThumb + '" alt="" loading="lazy" decoding="async" onerror="this.style.opacity=0.2">' : '<div style="width:44px;height:44px;border-radius:8px;background:rgba(0,245,212,.07);flex-shrink:0"></div>';
    return '<div class="pl-card podcast-card" data-podcast-key="' + escHtml(pc.key || '') + '" data-podcast-title="' + escHtml(pc.title || '') + '">' +
      imgTag +
      '<div style="flex:1;min-width:0"><div class="pl-name">' + escHtml(pc.title || '') + '</div><div class="pl-sub">' + (pc.count || 0) + ' mục · ' + escHtml(pc.sub || '') + '</div></div>' +
      '</div>';
  }).join('');
  if (opts.animate) animateVisiblePanelList($pod, '.pl-card', document.getElementById('playlist-panel'));
}
async function importPublicPlaylistFromUrl(overrideUrl) {
  var input = document.getElementById('import-playlist-url-input');
  var btn = document.getElementById('import-playlist-url-btn');
  var url = String(overrideUrl != null ? overrideUrl : (input ? input.value : '') || '').trim();
  if (!url) {
    showToast('Vui lòng dán liên kết danh sách phát YouTube, SoundCloud hoặc NhacCuaTui');
    if (input) input.focus();
    return false;
  }
  if (btn) btn.disabled = true;
  if (typeof showLoading === 'function') showLoading();
  try {
    var r = await apiJson('/api/playlist/import', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: url }),
      timeoutMs: 25000
    });
    if (!r || !r.ok || !Array.isArray(r.tracks) || !r.tracks.length) {
      showToast((r && (r.message || r.error)) || 'Không thể nhập danh sách phát từ liên kết này');
      return false;
    }
    var playlistInfo = r.playlist || {};
    var sourceProvider = r.provider || playlistInfo.provider || 'ytmusic';
    var title = String(playlistInfo.name || '').trim() || ('Danh sách nhập · ' + playlistProviderName(sourceProvider));
    var tracks = r.tracks.map(cloneSong);
    if (typeof builtInPlaylistApiAvailable === 'function' && builtInPlaylistApiAvailable()) {
      var created = await window.desktopWindow.createBuiltInPlaylist(title);
      if (!created || !created.ok || !created.playlist || !created.playlist.id) {
        var createErr = (created && (created.message || created.error)) || '';
        if (createErr && typeof builtInPlaylistErrorMessage === 'function') {
          createErr = builtInPlaylistErrorMessage(created, createErr);
        }
        showToast(createErr || 'Không thể tạo playlist mới (có thể đã đạt giới hạn).');
        return false;
      }
      var createdId = String(created.playlist.id);
      var addedCount = 0;
      for (var i = 0; i < tracks.length; i++) {
        var addRes = await window.desktopWindow.addBuiltInPlaylistTrack(createdId, tracks[i]);
        if (addRes && addRes.ok) addedCount++;
      }
      if (typeof refreshBuiltInPlaylists === 'function') await refreshBuiltInPlaylists(true);
      if (typeof safeSwitchPlaylistTab === 'function') safeSwitchPlaylistTab('playlists', 'import-playlist-url');
      if (typeof safeShelfRebuild === 'function') safeShelfRebuild('import-playlist-url', true);
      if (typeof forcePlaybackControlsInteractive === 'function') forcePlaybackControlsInteractive();
      if (input && overrideUrl == null) input.value = '';
      var countLabel = addedCount === tracks.length ? (addedCount + ' bài') : (addedCount + '/' + tracks.length + ' bài');
      showToast('Đã nhập "' + title + '" (' + countLabel + ') vào danh sách phát');
      return true;
    }
    var savedWeb = typeof saveWebImportedPlaylist === 'function'
      ? saveWebImportedPlaylist({
        name: title,
        creator: playlistInfo.creator || playlistProviderName(sourceProvider),
        cover: playlistInfo.cover || (tracks[0] && tracks[0].cover) || '',
        sourceProvider: sourceProvider,
        sourceUrl: url,
        tracks: tracks
      })
      : null;
    if (savedWeb && typeof rebuildUserPlaylistsFromCatalog === 'function') {
      rebuildUserPlaylistsFromCatalog({ animate: true, reason: 'import-playlist-url' });
    }
    playQueue = tracks;
    currentIdx = 0;
    if (typeof cancelPlaylistQueueHydration === 'function') cancelPlaylistQueueHydration('import-playlist-url');
    if (typeof safeRenderQueuePanel === 'function') safeRenderQueuePanel('import-playlist-url', { animate: true, scrollCurrent: true });
    if (typeof safeSwitchPlaylistTab === 'function') safeSwitchPlaylistTab(savedWeb ? 'playlists' : 'queue', 'import-playlist-url');
    if (typeof safeShelfRebuild === 'function') safeShelfRebuild('import-playlist-url', true);
    if (typeof forcePlaybackControlsInteractive === 'function') forcePlaybackControlsInteractive();
    if (typeof playQueueAt === 'function') await playQueueAt(0);
    if (input && overrideUrl == null) input.value = '';
    showToast(savedWeb
      ? ('Đã lưu "' + title + '" (' + tracks.length + ' bài) vào danh sách phát và bắt đầu phát')
      : ('Đã tải "' + title + '" (' + tracks.length + ' bài) vào hàng đợi'));
    return true;
  } catch (e) {
    console.warn('[ImportPlaylistUrl]', e);
    showToast('Nhập danh sách phát thất bại, vui lòng kiểm tra liên kết');
    return false;
  } finally {
    if (btn) btn.disabled = false;
    if (typeof hideLoading === 'function') hideLoading();
  }
}
(function bindImportPlaylistUrlInput() {
  var input = document.getElementById('import-playlist-url-input');
  if (!input || input.dataset.importUrlBound === '1') return;
  input.dataset.importUrlBound = '1';
  input.addEventListener('keydown', function (e) {
    if (e.key === 'Enter') {
      e.preventDefault();
      importPublicPlaylistFromUrl();
    }
  });
})();
document.getElementById('pl-list').addEventListener('click', function (e) {
  var loadMore = e.target && e.target.closest ? e.target.closest('[data-pl-load-more]') : null;
  if (loadMore) {
    e.preventDefault();
    e.stopPropagation();
    growPlaylistPanelRenderLimit();
    return;
  }
  var detailLoadMore = e.target && e.target.closest ? e.target.closest('[data-pl-detail-load-more]') : null;
  if (detailLoadMore) {
    e.preventDefault();
    e.stopPropagation();
    growPlaylistPanelDetailRenderLimit();
    return;
  }
  var detailTop = e.target && e.target.closest ? e.target.closest('[data-pl-detail-top]') : null;
  if (detailTop) {
    e.preventDefault();
    e.stopPropagation();
    scrollPlaylistPanelToTop();
    return;
  }
  var playDetail = e.target && e.target.closest ? e.target.closest('[data-pl-detail-play]') : null;
  if (playDetail) {
    e.preventDefault();
    e.stopPropagation();
    playPlaylistPanelDetail();
    return;
  }
  var collection = e.target && e.target.closest ? e.target.closest('[data-pl-detail-collection]') : null;
  if (collection) {
    e.preventDefault();
    e.stopPropagation();
    togglePlaylistPanelCollection(collection.getAttribute('data-pl-detail-collection') === '1');
    return;
  }
  var rename = e.target && e.target.closest ? e.target.closest('[data-pl-detail-rename]') : null;
  if (rename) {
    e.preventDefault();
    e.stopPropagation();
    if (playlistPanelDetailState.playlist) {
      if (typeof builtInPlaylistApiAvailable === 'function' && builtInPlaylistApiAvailable()) {
        renameBuiltInPlaylist(playlistPanelDetailState.playlist.id, playlistPanelDetailState.playlist.name);
      } else if (playlistPanelDetailState.playlist.webImported && typeof readWebImportedPlaylists === 'function' && typeof writeWebImportedPlaylists === 'function') {
        var nextName = window.prompt('Đổi tên playlist', String(playlistPanelDetailState.playlist.name || ''));
        if (nextName != null && String(nextName).trim()) {
          var webList = readWebImportedPlaylists();
          var targetPl = webList.find(function (item) { return item && String(item.id) === String(playlistPanelDetailState.playlist.id); });
          if (targetPl) {
            targetPl.name = String(nextName).trim();
            writeWebImportedPlaylists(webList);
            playlistPanelDetailState.playlist.name = targetPl.name;
            if (typeof rebuildUserPlaylistsFromCatalog === 'function') rebuildUserPlaylistsFromCatalog({ preserveScroll: true });
            showToast('Đã đổi tên playlist');
          }
        }
      }
    }
    return;
  }
  var removePlaylist = e.target && e.target.closest ? e.target.closest('[data-pl-detail-delete]') : null;
  if (removePlaylist) {
    e.preventDefault();
    e.stopPropagation();
    if (playlistPanelDetailState.playlist) {
      if (typeof builtInPlaylistApiAvailable === 'function' && builtInPlaylistApiAvailable()) {
        deleteBuiltInPlaylist(playlistPanelDetailState.playlist.id, playlistPanelDetailState.playlist.name);
      } else if (playlistPanelDetailState.playlist.webImported && typeof readWebImportedPlaylists === 'function' && typeof writeWebImportedPlaylists === 'function') {
        if (window.confirm('Xóa playlist "' + String(playlistPanelDetailState.playlist.name || 'Chưa đặt tên') + '"?')) {
          var remaining = readWebImportedPlaylists().filter(function (item) { return item && String(item.id) !== String(playlistPanelDetailState.playlist.id); });
          writeWebImportedPlaylists(remaining);
          cancelPlaylistPanelDetailRequest();
          playlistPanelDetailState.key = '';
          playlistPanelDetailState.tracks = [];
          playlistPanelDetailState.playlist = null;
          if (typeof rebuildUserPlaylistsFromCatalog === 'function') rebuildUserPlaylistsFromCatalog({ preserveScroll: true });
          showToast('Đã xóa playlist');
        }
      }
    }
    return;
  }
  var removeTrack = e.target && e.target.closest ? e.target.closest('[data-pl-detail-remove]') : null;
  if (removeTrack) {
    e.preventDefault();
    e.stopPropagation();
    var detailParts = String(playlistPanelDetailState.key || '').split(':');
    var detailPid = detailParts.slice(1).join(':');
    var removeIdx = Number(removeTrack.getAttribute('data-pl-detail-remove'));
    if (normalizePlaylistProvider(detailParts[0]) === 'mineradio') {
      if (typeof builtInPlaylistApiAvailable === 'function' && builtInPlaylistApiAvailable()) {
        removeTrackFromBuiltInPlaylist(detailPid, removeIdx);
      } else {
        var favId = typeof WEB_LOCAL_FAVORITES_PLAYLIST_ID !== 'undefined' ? WEB_LOCAL_FAVORITES_PLAYLIST_ID : 'web-local-favorites';
        if (detailPid === favId) {
          var favSong = playlistPanelDetailState.tracks && playlistPanelDetailState.tracks[removeIdx];
          if (favSong && typeof toggleLikeSong === 'function') {
            Promise.resolve(toggleLikeSong(favSong)).then(function () {
              if (playlistPanelDetailState.key === 'mineradio:' + favId) {
                playlistPanelDetailState.tracks.splice(removeIdx, 1);
                playlistPanelDetailState.total = Math.max(0, playlistPanelDetailState.tracks.length);
                playlistPanelDetailState.nextOffset = playlistPanelDetailState.tracks.length;
                if (typeof rebuildUserPlaylistsFromCatalog === 'function') rebuildUserPlaylistsFromCatalog({ preserveScroll: true });
              }
            });
          }
        } else if (typeof readWebImportedPlaylists === 'function' && typeof writeWebImportedPlaylists === 'function') {
          var importedItems = readWebImportedPlaylists();
          var targetImported = importedItems.find(function (item) { return item && String(item.id) === detailPid; });
          if (targetImported && Array.isArray(targetImported.tracks) && removeIdx >= 0 && removeIdx < targetImported.tracks.length) {
            targetImported.tracks.splice(removeIdx, 1);
            writeWebImportedPlaylists(importedItems);
            playlistPanelDetailState.tracks.splice(removeIdx, 1);
            playlistPanelDetailState.total = Math.max(0, playlistPanelDetailState.tracks.length);
            playlistPanelDetailState.nextOffset = playlistPanelDetailState.tracks.length;
            if (typeof rebuildUserPlaylistsFromCatalog === 'function') rebuildUserPlaylistsFromCatalog({ preserveScroll: true });
            showToast('Đã xóa khỏi playlist');
          }
        }
      }
    }
    return;
  }
  var artist = e.target && e.target.closest ? e.target.closest('[data-pl-detail-artist]') : null;
  if (artist) {
    e.preventDefault();
    e.stopPropagation();
    openPlaylistPanelDetailArtist(Number(artist.getAttribute('data-pl-detail-artist')));
    return;
  }
  var row = e.target && e.target.closest ? e.target.closest('[data-pl-detail-row]') : null;
  if (row) {
    e.preventDefault();
    e.stopPropagation();
    playPlaylistPanelDetailTrack(Number(row.getAttribute('data-pl-detail-row')));
    return;
  }
  var card = e.target && e.target.closest ? e.target.closest('.pl-card') : null;
  if (!card) return;
  var provider = card.getAttribute('data-playlist-provider') || 'ytmusic';
  var pid = card.getAttribute('data-playlist-id') || '';
  openPlaylistPanelDetail(provider, pid, card.getAttribute('data-playlist-title') || '');
});
