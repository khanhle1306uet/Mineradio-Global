function fallbackHomeTiles() {
  return [
    { kind: 'search', title: 'Tìm một bài hát', sub: 'YouTube Music · SoundCloud · NCT', query: '' },
    { kind: 'local', title: 'Nhập nhạc cục bộ', sub: 'Hỗ trợ trực quan hóa âm thanh' },
    { kind: 'podcastSearch', title: 'Khám phá Podcast', sub: 'Radio / Kênh nói chuyện' },
    { kind: 'guide', title: 'Xem sân khấu thị giác', sub: 'Hạt ánh sáng / Lời bài hát / Bìa đĩa' },
    { kind: 'login', title: 'Kết nối Spotify', sub: 'Đồng bộ thư viện & danh sách phát' },
  ];
}
function homeTileCover(item) {
  if (!item) return '';
  if (item.kind === 'song') return songCoverSrc(item.song, 220);
  return item.cover ? coverUrlWithSize(item.cover, 220) : '';
}
function homeToneForItem(item, index) {
  if (!item) return 'daily';
  if (item.kind === 'recent') return 'search';
  if (item.kind === 'profile') return 'local';
  if (item.tone) return item.tone;
  if (item.kind === 'song') return index % 2 ? 'search' : 'daily';
  if (item.kind === 'playlist') return 'playlist';
  if (item.kind === 'podcast' || item.kind === 'podcastSearch') return 'podcast';
  if (item.kind === 'local') return 'local';
  if (item.kind === 'guide') return 'guide';
  if (item.kind === 'login') return 'library';
  if (item.kind === 'search') return 'search';
  return ['daily', 'playlist', 'local', 'guide', 'search'][index % 5];
}
function renderHomeMosaic(items) {
  var cells = document.querySelectorAll('#home-mosaic .home-mosaic-cell');
  if (!cells.length) return;
  var covers = [];
  (items || []).forEach(function (item) {
    var cover = homeTileCover(item);
    if (cover) covers.push(cover);
  });
  for (var i = 0; i < cells.length; i++) {
    var src = covers[i] || covers[(i + 1) % Math.max(1, covers.length)] || '';
    cells[i].style.backgroundImage = src ? 'url("' + cssImageUrl(src) + '")' : '';
    cells[i].classList.toggle('has-cover', !!src);
    cells[i].classList.toggle('home-skeleton', !src && homeDiscoverState.loading);
  }
}
function renderHomeTiles() {
  var row = document.getElementById('home-tile-row');
  var title = document.getElementById('home-rail-title');
  var note = document.getElementById('home-rail-note');
  if (!row) return;
  var tiles = [];
  var summary = homeListenSummary();
  if (summary.recent && tiles.length < 5) {
    tiles.push({ kind: 'recent', title: summary.recent.name || 'Nghe tiếp', sub: summary.recent.artist || summary.recent.source || '', cover: summary.recent.cover, record: summary.recent });
  }
  if (summary.topArtist && tiles.length < 5) {
    tiles.push({ kind: 'profile', title: summary.topArtist.name, sub: 'Nghệ sĩ hay nghe · ' + summary.topArtist.plays + ' lần', query: summary.topArtist.name });
  }
  homeDiscoverState.songs.slice(0, Math.max(0, 4 - tiles.length)).forEach(function (song, i) {
    tiles.push({ kind: 'song', index: i, song: song, title: song.name || 'Gợi ý hôm nay', sub: song.artist || songSourceLabel(song) });
  });
  homeDiscoverState.playlists.slice(0, Math.max(0, 5 - tiles.length)).forEach(function (pl, i) {
    tiles.push({ kind: 'playlist', index: i, title: pl.name || 'Danh sách gợi ý', sub: (pl.trackCount ? pl.trackCount + ' bài' : 'Danh sách phát') + (pl.playCount ? ' · ' + compactHomeCount(pl.playCount) + ' lượt nghe' : ''), cover: pl.cover });
  });
  if (tiles.length < 5) {
    homeDiscoverState.podcasts.slice(0, 5 - tiles.length).forEach(function (p, i) {
      tiles.push({ kind: 'podcast', index: i, title: p.name || 'Podcast nổi bật', sub: p.djName || p.category || 'Podcast', cover: p.cover });
    });
  }
  if (!tiles.length) tiles = fallbackHomeTiles();
  tiles = tiles.slice(0, 5);
  if (title) title.textContent = summary.recent ? 'Nghe tiếp' : 'Khám phá & Danh sách gợi ý';
  if (note) {
    var liveNote = homeDiscoverState.updatedAt ? 'Vừa cập nhật · Nhấn để phát ngay' : 'Nhấn để phát ngay';
    note.textContent = homeDiscoverState.loading ? 'Đang tải gợi ý trực tiếp' : (homeDiscoverState.error ? 'Đang dùng dữ liệu ngoại tuyến' : liveNote);
  }
  row.innerHTML = tiles.map(function (item, i) {
    var cover = homeTileCover(item);
    var tone = homeToneForItem(item, i);
    var coverClass = 'home-tile-cover' + (cover ? ' has-cover' : '');
    return '<button class="home-tile' + (!cover && homeDiscoverState.loading ? ' home-skeleton' : '') + '" data-home-tone="' + escHtml(tone) + '" type="button" onclick="handleHomeTileClick(' + i + ')">' +
      '<div class="' + coverClass + '" style="' + (cover ? 'background-image:url(&quot;' + escHtml(cssImageUrl(cover)) + '&quot;)' : '') + '"></div>' +
      '<div class="home-tile-title">' + escHtml(item.title || '') + '</div>' +
      '<div class="home-tile-sub">' + escHtml(item.sub || '') + '</div>' +
      '</button>';
  }).join('');
  row._homeTiles = tiles;
  renderHomeMosaic(tiles);
}
function renderHomeDiscover() {
  var sub = document.getElementById('home-subtitle');
  var weatherTitle = document.getElementById('home-weather-title');
  var weatherKicker = document.getElementById('home-weather-kicker');
  var weatherMeta = document.getElementById('home-weather-meta');
  if (weatherTitle) weatherTitle.textContent = 'Thư viện nhạc của bạn';
  if (weatherKicker) weatherKicker.textContent = 'Mineradio · Khám phá trực tiếp';
  if (sub) {
    sub.textContent = 'Bắt đầu ngay với thịnh hành toàn cầu (YouTube Music, SoundCloud, Audius, Deezer, JioSaavn, NCT), Radio FM và nhạc cục bộ.';
  }
  if (weatherMeta) {
    var meta = ['YouTube Music', 'SoundCloud', 'Audius', 'Deezer', 'JioSaavn', 'Radio FM'];
    weatherMeta.innerHTML = meta.map(function (text) { return '<span class="home-weather-pill">' + escHtml(text) + '</span>'; }).join('');
  }
  var daily = homeDiscoverState.songs[0] || null;
  var cardSongB = homeDiscoverState.songs[1] || null;
  var cardSongC = homeDiscoverState.songs[2] || null;
  var playlistItem = homeDiscoverState.playlists[0] || null;
  var podcastItem = homeDiscoverState.podcasts[0] || null;
  var summary = homeListenSummary();
  var weatherCardTitle = document.getElementById('home-weather-card-title');
  var weatherCardSub = document.getElementById('home-weather-card-sub');
  var dailyTitle = document.getElementById('home-daily-title');
  var dailySub = document.getElementById('home-daily-sub');
  var privateTitle = document.getElementById('home-private-title');
  var privateSub = document.getElementById('home-private-sub');
  var continueTitle = document.getElementById('home-continue-title');
  var continueSub = document.getElementById('home-continue-sub');
  var profileTitle = document.getElementById('home-profile-title');
  var profileSub = document.getElementById('home-profile-sub');
  var libTitle = document.getElementById('home-library-title');
  var libSub = document.getElementById('home-library-sub');
  if (weatherCardTitle) weatherCardTitle.textContent = 'Danh sách của tôi';
  if (weatherCardSub) {
    weatherCardSub.textContent = playlistItem ? (((playlistItem.trackCount || 0) ? playlistItem.trackCount + ' bài · ' : '') + (playlistItem.creator || 'Mở thư viện bên trái')) : 'Mở thư viện bên trái';
  }
  if (continueTitle) continueTitle.textContent = summary.recent ? summary.recent.name : 'Nghe tiếp';
  if (continueSub) continueSub.textContent = summary.recent ? (summary.recent.artist || summary.recent.source || 'Nghe gần đây') : 'Bài hát nghe gần đây sẽ hiện ở đây';
  if (profileTitle) profileTitle.textContent = summary.topArtist ? summary.topArtist.name : (summary.topSong ? summary.topSong.name : 'Hồ sơ nghe nhạc');
  if (profileSub) profileSub.textContent = summary.topArtist ? ('Nghệ sĩ hay nghe · ' + summary.topArtist.plays + ' lần') : (summary.totalPlays ? summary.totalPlays + ' lượt phát hoàn chỉnh' : 'Nghe vài bài để tạo hồ sơ');
  if (dailyTitle) dailyTitle.textContent = daily ? daily.name : 'Gợi ý hôm nay';
  if (dailySub) dailySub.textContent = daily ? ((daily.artist || songSourceLabel(daily) || 'Thịnh hành hôm nay') + ' · Nhấn để phát ngay') : 'Nhạc thịnh hành YouTube Music & NCT';
  if (privateTitle) privateTitle.textContent = cardSongB ? cardSongB.name : 'Tuyển chọn cá nhân';
  if (privateSub) privateSub.textContent = cardSongB ? (cardSongB.artist || songSourceLabel(cardSongB) || 'Bài hát gợi ý') : (homeDiscoverState.songs.length + ' bài · Thịnh hành đa nền tảng');
  if (libTitle) libTitle.textContent = cardSongC ? cardSongC.name : (summary.topArtist ? summary.topArtist.name : 'Khám phá thêm');
  if (libSub) libSub.textContent = cardSongC ? (cardSongC.artist || songSourceLabel(cardSongC) || 'Bài hát gợi ý') : (summary.topArtist ? ('Nghệ sĩ yêu thích · ' + summary.topArtist.plays + ' lần') : 'Khám phá bảng xếp hạng các nền tảng');
  setHomeArt('home-weather-art', (userPlaylists[0] && userPlaylists[0].cover) || (playlistItem && playlistItem.cover) || daily && daily.cover, 280);
  setHomeArt('home-daily-art', daily && daily.cover, 280);
  setHomeArt('home-private-art', cardSongB && cardSongB.cover || daily && daily.cover || summary.recent && summary.recent.cover || playlistItem && playlistItem.cover, 280);
  setHomeArt('home-continue-art', summary.recent && summary.recent.cover || playlistItem && playlistItem.cover, 280);
  setHomeArt('home-profile-art', summary.topSong && summary.topSong.cover || podcastItem && podcastItem.cover, 280);
  setHomeArt('home-library-art', cardSongC && cardSongC.cover || summary.topSong && summary.topSong.cover || summary.recent && summary.recent.cover || podcastItem && podcastItem.cover, 280);
  renderHomeTiles();
}
async function loadHomeDiscover(force) {
  if (homeDiscoverState.loading) return;
  if (homeDiscoverState.loaded && !force) return;
  var token = ++homeDiscoverToken;
  homeDiscoverState.loading = true;
  homeDiscoverState.error = '';
  renderHomeDiscover();
  try {
    var data = await apiJson('/api/discover/home?t=' + Date.now());
    if (token !== homeDiscoverToken) return;
    homeDiscoverState.loggedIn = true;
    homeDiscoverState.guestReady = true;
    homeDiscoverState.mode = (data && data.mode) || 'live';
    homeDiscoverState.songs = (data && data.dailySongs || []).map(cloneSong);
    homeDiscoverState.playlists = (data && data.playlists && data.playlists.length) ? data.playlists : userPlaylists.slice(0, 10);
    homeDiscoverState.podcasts = data && data.podcasts || [];
    homeDiscoverState.radioStations = (data && data.radioStations || []).map(cloneSong);
    homeDiscoverState.charts = (data && data.charts) || { ytmusic: [], nct: [], soundcloud: [], audius: [], deezer: [], jiosaavn: [], radio: [] };
    homeDiscoverState.updatedAt = Number(data && data.updatedAt) || Date.now();
    homeDiscoverState.loaded = true;
    if (typeof renderHomeDashboard === 'function') renderHomeDashboard();
  } catch (e) {
    console.warn('home discover failed:', e);
    if (token === homeDiscoverToken) homeDiscoverState.error = 'DISCOVER_FAILED';
  } finally {
    if (token === homeDiscoverToken) {
      homeDiscoverState.loading = false;
      renderHomeDiscover();
      if (typeof renderHomeDashboard === 'function') renderHomeDashboard();
    }
  }
}
