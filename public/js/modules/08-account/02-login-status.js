// ============================================================
//  Trạng thái nguồn nhạc miễn phí & Spotify OAuth
// ============================================================
async function refreshLoginStatus() {
  try {
    var info = await apiJson('/api/login/status?t=' + Date.now());
    loginStatusChecked = true;
    loginStatusCheckFailed = false;
    loginStatus = info || { loggedIn: false, guestReady: true, mode: 'no-login-required' };
    await refreshSpotifyLoginStatus();
    if (typeof loadHomeDiscover === 'function' && !homeDiscoverState.loaded && !homeDiscoverState.loading) {
      loadHomeDiscover(true);
    }
    if (typeof refreshUserPlaylists === 'function') {
      refreshUserPlaylists(false);
    }
    renderUserBtn();
    return loginStatus;
  } catch (e) {
    console.warn('[LoginStatus]', e);
    loginStatusChecked = true;
    loginStatusCheckFailed = true;
    renderUserBtn();
    return null;
  }
}

// Các hàm giữ tương thích cho 10-shell/05-startup-bindings.js
function refreshQQLoginStatus() { return Promise.resolve(null); }
function refreshKugouLoginStatus() { return Promise.resolve(null); }
function refreshQishuiLoginStatus() { return Promise.resolve(null); }
function startQQLoginStatusAutoRefresh() {}
function startKugouLoginStatusAutoRefresh() {}
function startQishuiLoginStatusAutoRefresh() {}

function normalizeSpotifyLoginStatus(info) {
  var fallback = {
    provider: 'spotify',
    loggedIn: false,
    configured: false,
    oauthConfigured: false,
    oauthMissing: [],
    preview: false,
    nickname: 'Spotify',
    userId: '',
    accountId: '',
    avatar: '',
    product: '',
    membershipKnown: false,
    vipType: 0,
    vipLevel: 'none',
    isVip: false,
    isSvip: false,
    stale: false,
    reauthRequired: false,
    playbackKeyReady: false,
    playbackMode: 'recommend-match',
    tokenConfigured: false,
    tokenFileExists: false,
    credentialsFileExists: false,
    localConfigMissing: false,
    searchReady: false
  };
  var loggedIn = !!(info && info.loggedIn);
  var product = String(info && info.product || '').toLowerCase();
  var isPremium = loggedIn && product === 'premium';
  var capabilities = info && info.capabilities || {};
  return Object.assign({}, fallback, info || {}, {
    provider: 'spotify',
    loggedIn: loggedIn,
    configured: !!(info && (info.configured || loggedIn)),
    oauthConfigured: !!(info && info.oauthConfigured),
    oauthMissing: info && Array.isArray(info.oauthMissing) ? info.oauthMissing : [],
    nickname: info && (info.nickname || info.displayName || info.display_name) || fallback.nickname,
    userId: info && (info.userId || info.id) || '',
    accountId: info && (info.accountId || info.account_id) || '',
    avatar: info && info.avatar || '',
    product: product,
    membershipKnown: !!(info && (info.membershipKnown || product)),
    vipType: isPremium ? 1 : 0,
    vipLevel: isPremium ? 'vip' : 'none',
    isVip: isPremium,
    isSvip: false,
    tokenConfigured: !!(info && info.tokenConfigured),
    tokenFileExists: !!(info && info.tokenFileExists),
    credentialsFileExists: !!(info && info.credentialsFileExists),
    localConfigMissing: !!(info && info.localConfigMissing),
    playbackKeyReady: loggedIn,
    playbackMode: 'recommend-match',
    searchReady: !!(capabilities.search || (info && info.searchReady)),
    stale: !!(info && info.stale),
    reauthRequired: !!(info && info.reauthRequired)
  });
}

async function refreshSpotifyLoginStatus() {
  try {
    var info = await apiJson('/api/spotify/status?t=' + Date.now());
    var prevLogged = !!spotifyLoginStatus.loggedIn;
    spotifyLoginStatus = normalizeSpotifyLoginStatus(info);
    if (!spotifyLoginStatus.loggedIn) {
      if (prevLogged || spotifyLoginWasLoggedIn) {
        showToast(spotifyLoginStatus.stale ? 'Phiên đăng nhập Spotify đã hết hạn' : 'Đã ngắt kết nối Spotify');
      }
      spotifyPlaylists = [];
      userPlaylists = (builtInPlaylists || []).slice();
      playlistCatalogRevision += 1;
    } else if (!userPlaylists.some(function (pl) { return pl && pl.provider === 'spotify'; })) {
      if (typeof refreshUserPlaylists === 'function') refreshUserPlaylists(true);
    }
    spotifyLoginWasLoggedIn = !!spotifyLoginStatus.loggedIn;
    if (!hasPlatformLogin(activeAccountProvider)) activeAccountProvider = firstLoggedProvider();
    renderUserBtn();
    return spotifyLoginStatus;
  } catch (e) {
    console.warn('Kiểm tra trạng thái Spotify thất bại:', e);
    spotifyLoginStatus = normalizeSpotifyLoginStatus(null);
    renderUserBtn();
    return spotifyLoginStatus;
  }
}

function startSpotifyLoginStatusAutoRefresh() {
  if (spotifyLoginAutoRefreshTimer) clearInterval(spotifyLoginAutoRefreshTimer);
  spotifyLoginAutoRefreshTimer = setInterval(function () {
    refreshSpotifyLoginStatus().catch(function (e) { console.warn('Tự động làm mới Spotify thất bại:', e); });
  }, 45000);
}

function renderUserBtn() {
  var btn = document.getElementById('user-btn');
  if (!btn) return;
  var loggedIn = hasAnyPlatformLogin();
  var externalProviders = accountProviderExternalRenderList().filter(function (provider) {
    return hasPlatformLogin(provider);
  });
  if (loggedIn && !externalProviders.length) externalProviders = [firstLoggedProvider()];
  var topRight = document.getElementById('top-right');
  if (topRight) topRight.classList.toggle('account-pill-stack', externalProviders.length > 1);
  btn.classList.remove('multi-account', 'external-account-pills', 'login-eye-avatar', 'logged-in', 'logged-out');
  if (loggedIn) {
    activeAccountProvider = firstLoggedProvider();
    var st = platformStatus(activeAccountProvider);
    btn.classList.add('logged-in', 'multi-account', 'external-account-pills');
    btn.title = providerAccountIdentity(activeAccountProvider, st) + ' · Tài khoản & Nguồn nhạc';
    btn.innerHTML = externalProviders.map(function (provider) {
      return renderTopAccountPill(provider);
    }).join('');
  } else {
    btn.classList.add('logged-out');
    btn.title = 'Nguồn nhạc & Tài khoản';
    btn.innerHTML = '<span class="login-word">Nguồn nhạc</span>';
  }
  if (typeof updateAccountPillGlassDisplacementMap === 'function') {
    requestAnimationFrame(updateAccountPillGlassDisplacementMap);
  }
  bindTopAccountPillSorting();
  if (typeof updateLoginNodeGraphUi === 'function') {
    requestAnimationFrame(updateLoginNodeGraphUi);
  }
  if (typeof updatePlaybackQualityUi === 'function') updatePlaybackQualityUi();
}
