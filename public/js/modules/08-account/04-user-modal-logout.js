// ============================================================
//  Hộp thoại thông tin tài khoản Spotify & ngắt kết nối
// ============================================================
function loggedProviderCount() {
  return hasPlatformLogin('spotify') ? 1 : 0;
}

function updateUserModalUi() {
  activeAccountProvider = 'spotify';
  var st = platformStatus('spotify') || {};
  var meta = platformMeta('spotify');
  var chip = document.getElementById('account-provider-chip');
  var avatar = document.getElementById('user-modal-avatar');
  var name = document.getElementById('user-modal-name');
  var vipEl = document.getElementById('user-modal-vip');
  var hint = document.getElementById('account-hint');
  var logoutBtn = document.getElementById('account-logout-btn');
  var addSpotify = document.getElementById('account-add-spotify');
  if (chip) {
    chip.className = 'account-provider-chip spotify';
    chip.innerHTML = '<span class="account-source-dot spotify"></span><span>' + meta.label + '</span>';
  }
  if (avatar) avatar.src = providerAvatarSrc('spotify', st);
  if (name) name.textContent = (st && st.nickname) || meta.label;
  if (vipEl) {
    var spProduct = st && st.product === 'premium'
      ? 'Spotify Premium'
      : (st && st.product ? ('Spotify ' + String(st.product).toUpperCase()) : 'Gói Spotify');
    vipEl.textContent = 'ID: ' + ((st && st.userId) || '-') + '  /  ' + spProduct + '  /  Đồng bộ playlist & Liked Songs';
    vipEl.style.color = hasProviderVip('spotify', st) ? 'rgba(30,215,96,0.86)' : 'rgba(30,215,96,0.65)';
  }
  var spBtn = document.getElementById('user-provider-spotify');
  if (spBtn) spBtn.classList.toggle('active', true);
  if (addSpotify) addSpotify.textContent = hasPlatformLogin('spotify') ? 'Cài đặt / Ủy quyền lại Spotify' : 'Kết nối Spotify';
  if (logoutBtn) logoutBtn.textContent = 'Ngắt kết nối Spotify';
  if (hint) hint.textContent = 'YouTube Music, SoundCloud, NhacCuaTui và LRCLIB đã sẵn sàng không cần đăng nhập.';
}

function showUserModal() {
  if (!hasAnyPlatformLogin()) return showLoginModal({ provider: 'spotify' });
  updateUserModalUi();
  openGsapModal(document.getElementById('user-modal'));
}

function closeUserModal() {
  closeGsapModal(document.getElementById('user-modal'));
}

function setActiveAccountProvider(provider) {
  provider = normalizeAccountProviderKey(provider);
  if (!hasPlatformLogin(provider)) {
    openProviderLogin(provider);
    return;
  }
  activeAccountProvider = provider;
  dualAccountMode = false;
  renderUserBtn();
  updateUserModalUi();
}

function openProviderLogin(provider) {
  closeUserModal();
  loginProvider = 'spotify';
  showLoginModal({ provider: 'spotify' });
}

async function logoutActiveAccount() {
  return doLogout();
}

async function doLogout() {
  try { await apiJson('/api/spotify/logout'); } catch (e) { }
  try {
    if (window.desktopWindow && typeof window.desktopWindow.clearSpotifyMusicLogin === 'function') {
      await window.desktopWindow.clearSpotifyMusicLogin();
    }
  } catch (e) { }
  spotifyLoginStatus = normalizeSpotifyLoginStatus(null);
  spotifyLoginWasLoggedIn = false;
  spotifyPlaylists = [];
  userPlaylists = (builtInPlaylists || []).slice();
  playlistCatalogRevision += 1;
  dualAccountMode = false;
  activeAccountProvider = 'spotify';
  closeCollectModal();
  if (typeof syncLocalLikedSongsIntoState === 'function') syncLocalLikedSongsIntoState();
  updateLikeButtons();
  safeRenderQueuePanel('spotify-logout', { scrollCurrent: miniQueueOpen });
  renderUserBtn();
  safeShelfRebuild('spotify-logout');
  closeUserModal();
  showToast('Đã ngắt kết nối Spotify');
}
