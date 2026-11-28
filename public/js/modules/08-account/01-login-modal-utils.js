// ============================================================
//  Tiện ích hộp thoại & tài khoản nguồn nhạc
// ============================================================
function openGsapModal(mask) {
  if (!mask) return;
  var panel = mask.querySelector('.modal');
  mask.classList.add('show');
  if (window.gsap) {
    window.gsap.killTweensOf(mask);
    if (panel) window.gsap.killTweensOf(panel);
    window.gsap.set(mask, { display: 'flex', visibility: 'visible' });
    window.gsap.fromTo(mask,
      { autoAlpha: 0 },
      { autoAlpha: 1, duration: 0.38, ease: 'power2.out', overwrite: true }
    );
    if (panel) {
      window.gsap.fromTo(panel,
        { autoAlpha: 0, y: 26, scale: 0.965, filter: 'blur(12px)' },
        { autoAlpha: 1, y: 0, scale: 1, filter: 'blur(0px)', duration: 0.68, ease: 'expo.out', overwrite: true }
      );
    }
  } else {
    mask.style.display = 'flex';
    mask.style.visibility = 'visible';
    mask.style.opacity = '1';
  }
}

function closeGsapModal(mask, afterClose) {
  if (!mask || !mask.classList.contains('show')) {
    if (afterClose) afterClose();
    return;
  }
  var panel = mask.querySelector('.modal');
  function finish() {
    mask.classList.remove('show');
    if (window.gsap) {
      window.gsap.set(mask, { clearProps: 'display,visibility,opacity' });
      if (panel) window.gsap.set(panel, { clearProps: 'opacity,visibility,transform,filter' });
    } else {
      mask.style.display = '';
      mask.style.visibility = '';
      mask.style.opacity = '';
    }
    if (afterClose) afterClose();
  }
  if (window.gsap) {
    window.gsap.killTweensOf(mask);
    if (panel) {
      window.gsap.killTweensOf(panel);
      window.gsap.to(panel, { autoAlpha: 0, y: 18, scale: 0.976, filter: 'blur(8px)', duration: 0.28, ease: 'power2.in', overwrite: true });
    }
    window.gsap.to(mask, { autoAlpha: 0, duration: 0.34, ease: 'power2.inOut', overwrite: true, onComplete: finish });
  } else {
    finish();
  }
}

function bindModalBackdropClose() {
  [
    ['track-detail-modal', closeTrackDetailModal],
    ['login-modal', closeLoginModal],
    ['user-modal', closeUserModal],
    ['audio-output-workflow-modal', closeAudioOutputWorkflowPanel],
    ['custom-lyric-modal', closeCustomLyricModal],
    ['update-modal', closeUpdatePanel]
  ].forEach(function (pair) {
    var mask = document.getElementById(pair[0]);
    var close = pair[1];
    if (!mask || mask.__backdropCloseBound) return;
    mask.__backdropCloseBound = true;
    mask.addEventListener('click', function (e) {
      if (e.target === mask) close();
    });
  });
}

function onUserBtnClick() {
  if (topAccountPillClickSuppressed) {
    topAccountPillClickSuppressed = false;
    return;
  }
  if (hasPlatformLogin('spotify')) {
    showUserModal();
    return;
  }
  showLoginModal({ provider: 'spotify', source: 'top-account' });
}

var ACCOUNT_PROVIDER_KEYS = ['spotify'];
var ACCOUNT_PROVIDER_ORDER_STORE_KEY = 'mineradio-account-provider-order-v2';
var ACCOUNT_PROVIDER_VISIBLE_STORE_KEY = 'mineradio-account-provider-visible-v2';
var topAccountPillDrag = null;
var topAccountPillClickSuppressed = false;

function normalizeAccountProviderKey(provider) {
  provider = String(provider || '').trim().toLowerCase();
  if (provider === 'ytmusic' || provider === 'soundcloud' || provider === 'nct' || provider === 'local' || provider === 'spotify') {
    return provider;
  }
  return 'spotify';
}

function normalizeAccountProviderList(list) {
  var seen = {};
  var out = [];
  (Array.isArray(list) ? list : []).forEach(function (item) {
    var provider = normalizeAccountProviderKey(item);
    if (ACCOUNT_PROVIDER_KEYS.indexOf(provider) < 0 || seen[provider]) return;
    seen[provider] = true;
    out.push(provider);
  });
  ACCOUNT_PROVIDER_KEYS.forEach(function (provider) {
    if (!seen[provider]) out.push(provider);
  });
  return out;
}

function accountProviderOrder() {
  try {
    return normalizeAccountProviderList(JSON.parse(localStorage.getItem(ACCOUNT_PROVIDER_ORDER_STORE_KEY) || '[]'));
  } catch (e) {
    return normalizeAccountProviderList([]);
  }
}

function captureAccountProviderRects(root, selector) {
  var rects = {};
  if (!root || !root.querySelectorAll) return rects;
  Array.prototype.slice.call(root.querySelectorAll(selector)).forEach(function (node) {
    var key = node.getAttribute('data-login-provider') || node.getAttribute('data-account-provider') || node.id || '';
    if (!key) return;
    var rect = node.getBoundingClientRect();
    rects[key] = { left: rect.left, top: rect.top };
  });
  return rects;
}

function animateAccountProviderReorder(root, selector, beforeRects, movingClass) {
  if (!root || !beforeRects || !root.querySelectorAll) return;
  movingClass = movingClass || 'provider-reorder-moving';
  Array.prototype.slice.call(root.querySelectorAll(selector)).forEach(function (node) {
    var key = node.getAttribute('data-login-provider') || node.getAttribute('data-account-provider') || node.id || '';
    var before = key && beforeRects[key];
    if (!before) return;
    var after = node.getBoundingClientRect();
    var dx = before.left - after.left;
    var dy = before.top - after.top;
    if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) return;
    var previousTransition = node.style.transition;
    node.classList.add(movingClass);
    node.style.transition = 'none';
    node.style.transform = 'translate(' + dx + 'px, ' + dy + 'px)';
    void node.offsetWidth;
    requestAnimationFrame(function () {
      node.style.transition = 'transform .26s cubic-bezier(.18, .86, .24, 1), opacity .18s ease, border-color .18s ease, background .18s ease, box-shadow .18s ease';
      node.style.transform = '';
      setTimeout(function () {
        node.classList.remove(movingClass);
        node.style.transition = previousTransition;
        node.style.transform = '';
      }, 280);
    });
  });
}

function saveAccountProviderOrder(order) {
  var topRoot = document.getElementById('user-btn');
  var topRects = captureAccountProviderRects(topRoot, '.top-account-pill[data-account-provider]');
  order = normalizeAccountProviderList(order);
  try { localStorage.setItem(ACCOUNT_PROVIDER_ORDER_STORE_KEY, JSON.stringify(order)); } catch (e) { }
  syncAccountProviderOrderUi();
  if (typeof renderUserBtn === 'function') renderUserBtn();
  animateAccountProviderReorder(topRoot, '.top-account-pill[data-account-provider]', topRects, 'provider-reorder-moving');
  if (typeof scheduleLoginWorkflowEdges === 'function') scheduleLoginWorkflowEdges('provider-order');
  return order;
}

function moveAccountProviderBefore(provider, beforeProvider) {
  provider = normalizeAccountProviderKey(provider);
  beforeProvider = beforeProvider ? normalizeAccountProviderKey(beforeProvider) : '';
  var order = accountProviderOrder().filter(function (item) { return item !== provider; });
  var index = beforeProvider ? order.indexOf(beforeProvider) : -1;
  if (index < 0) order.push(provider);
  else order.splice(index, 0, provider);
  return saveAccountProviderOrder(order);
}

function accountProviderVisibleList() {
  try {
    var parsed = JSON.parse(localStorage.getItem(ACCOUNT_PROVIDER_VISIBLE_STORE_KEY) || '["spotify"]');
    var allowed = {};
    ACCOUNT_PROVIDER_KEYS.forEach(function (key) { allowed[key] = true; });
    return (Array.isArray(parsed) ? parsed : [])
      .map(normalizeAccountProviderKey)
      .filter(function (provider, index, arr) { return allowed[provider] && arr.indexOf(provider) === index; });
  } catch (e) {
    return ['spotify'];
  }
}

function saveAccountProviderVisibleList(list) {
  var allowed = {};
  ACCOUNT_PROVIDER_KEYS.forEach(function (key) { allowed[key] = true; });
  var out = (Array.isArray(list) ? list : [])
    .map(normalizeAccountProviderKey)
    .filter(function (provider, index, arr) { return allowed[provider] && arr.indexOf(provider) === index; });
  try { localStorage.setItem(ACCOUNT_PROVIDER_VISIBLE_STORE_KEY, JSON.stringify(out)); } catch (e) { }
  if (typeof updateLoginProviderUi === 'function') updateLoginProviderUi();
  if (typeof renderUserBtn === 'function') renderUserBtn();
  return out;
}

function isAccountProviderExternallyVisible(provider) {
  provider = normalizeAccountProviderKey(provider);
  return accountProviderVisibleList().indexOf(provider) >= 0;
}

function toggleAccountProviderExternal(provider) {
  provider = normalizeAccountProviderKey(provider);
  var list = accountProviderVisibleList();
  var idx = list.indexOf(provider);
  if (idx >= 0) list.splice(idx, 1);
  else list.push(provider);
  return saveAccountProviderVisibleList(list);
}

function accountProviderExternalRenderList() {
  var selected = accountProviderVisibleList();
  var order = accountProviderOrder();
  return order.filter(function (provider) { return selected.indexOf(provider) >= 0; });
}

function syncAccountProviderOrderUi() {
  var parent = document.getElementById('login-platform-tabs');
  if (parent) {
    var beforeRects = captureAccountProviderRects(parent, '[data-login-provider]');
    accountProviderOrder().forEach(function (provider) {
      var node = document.getElementById('login-provider-' + provider);
      if (node && node.parentNode === parent) parent.appendChild(node);
    });
    animateAccountProviderReorder(parent, '[data-login-provider]', beforeRects, 'provider-reorder-moving');
    if (typeof scheduleLoginWorkflowEdges === 'function') scheduleLoginWorkflowEdges('provider-order-ui');
  }
}

function platformMeta(provider) {
  if (provider === 'soundcloud') return { key: 'soundcloud', short: 'SC', label: 'SoundCloud', app: 'SoundCloud', dot: 'soundcloud' };
  if (provider === 'nct') return { key: 'nct', short: 'NCT', label: 'NhacCuaTui', app: 'NhacCuaTui', dot: 'nct' };
  if (provider === 'spotify') return { key: 'spotify', short: 'SP', label: 'Spotify', app: 'Spotify', dot: 'spotify' };
  if (provider === 'local') return { key: 'local', short: 'LOC', label: 'Nhạc cục bộ', app: 'Nhạc cục bộ', dot: 'local' };
  return { key: 'ytmusic', short: 'YT', label: 'YouTube Music', app: 'YouTube Music', dot: 'ytmusic' };
}

function platformStatus(provider) {
  if (provider === 'spotify') return spotifyLoginStatus;
  if (provider === 'ytmusic' || provider === 'soundcloud' || provider === 'nct' || provider === 'local') {
    return { provider: provider, loggedIn: true, guestReady: true };
  }
  return loginStatus;
}

function providerVipType(provider, status) {
  status = status || platformStatus(provider) || {};
  return Number(status.vipType || status.vip_type || status.vip || status.isVip || status.is_vip || 0) || 0;
}

function providerFlagEnabled(status, keys) {
  status = status || {};
  return (keys || []).some(function (key) {
    var value = status[key];
    if (value === true) return true;
    if (Number(value) > 0) return true;
    var text = String(value || '').trim().toLowerCase();
    return text === 'true' || text === 'yes' || text === 'svip' || text === 'vip' || text === 'premium';
  });
}

function providerVipLevel(provider, status) {
  status = status || platformStatus(provider) || {};
  var raw = String(status.vipLevel || status.vip_level || status.vipLabel || status.vip_label || status.product || '').trim().toLowerCase();
  if (raw === 'svip' || raw === 'supervip' || raw === 'super_vip') return 'svip';
  if (raw === 'vip' || raw === 'premium') return 'vip';
  if (providerFlagEnabled(status, ['isVip', 'is_vip', 'vip']) || providerVipType(provider, status) > 0) return 'vip';
  return 'none';
}

function hasProviderVip(provider, status) {
  return providerVipLevel(provider, status) !== 'none';
}

function hasProviderSvip(provider, status) {
  return providerVipLevel(provider, status) === 'svip';
}

function hasPlatformLogin(provider) {
  if (provider === 'spotify') return !!(spotifyLoginStatus && spotifyLoginStatus.loggedIn);
  return false;
}

function hasAnyPlatformLogin() {
  return hasPlatformLogin('spotify');
}

function firstLoggedProvider() {
  return hasPlatformLogin('spotify') ? 'spotify' : 'spotify';
}

function providerAvatarSrc(provider, status) {
  status = status || platformStatus(provider) || {};
  if (status.avatar) return avatarSrc(status.avatar);
  var meta = platformMeta(provider);
  var fill = provider === 'soundcloud' ? '#ff6a00' : (provider === 'nct' ? '#36b5ff' : (provider === 'spotify' ? '#1ed760' : '#ff4d6d'));
  var bg = provider === 'soundcloud' ? '#1c0f06' : (provider === 'nct' ? '#071722' : (provider === 'spotify' ? '#06140a' : '#180b0f'));
  var svg = '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 96 96"><rect width="96" height="96" rx="48" fill="' + bg + '"/><circle cx="48" cy="48" r="34" fill="' + fill + '" opacity=".16"/><text x="48" y="56" text-anchor="middle" font-family="Arial, sans-serif" font-size="26" font-weight="700" fill="' + fill + '">' + meta.short + '</text></svg>';
  return 'data:image/svg+xml;charset=UTF-8,' + encodeURIComponent(svg);
}

function providerMembershipNeedsSync() {
  return false;
}

function providerVipBadge(provider, status, idAttr, includeNormal) {
  status = status || platformStatus(provider) || {};
  if (!status.loggedIn) return '';
  var level = providerVipLevel(provider, status);
  if (level === 'none' && !includeNormal) return '';
  var id = idAttr ? ' id="' + idAttr + '"' : '';
  var badgeLevel = level === 'none' ? 'normal' : level;
  var cls = 'top-account-vip ' + escHtml(provider || 'spotify') + ' ' + badgeLevel;
  var label = level === 'vip' ? (provider === 'spotify' ? 'Premium' : 'VIP') : 'Miễn phí';
  return '<span' + id + ' class="' + cls + '">' + label + '</span>';
}

function providerAccountIdentity(provider, status) {
  status = status || platformStatus(provider) || {};
  var meta = platformMeta(provider) || {};
  var accountIds = [status.userId, status.uid, status.openId, status.id]
    .map(function (value) { return String(value == null ? '' : value).trim(); })
    .filter(Boolean);
  var profile = status.profile && typeof status.profile === 'object' ? status.profile : {};
  var candidates = [
    status.nickname,
    status.displayName,
    status.display_name,
    status.userName,
    status.username,
    status.name,
    profile.nickname,
    profile.displayName,
    profile.display_name,
    profile.name
  ];
  for (var i = 0; i < candidates.length; i += 1) {
    var nickname = String(candidates[i] == null ? '' : candidates[i]).replace(/\s+/g, ' ').trim();
    if (!nickname || accountIds.indexOf(nickname) !== -1 || /^\d{5,}$/.test(nickname)) continue;
    return nickname;
  }
  return String(meta.label || provider || 'Tài khoản');
}

function renderTopAccountPill(provider, opts) {
  opts = opts || {};
  var st = platformStatus(provider);
  var loggedIn = !!(st && st.loggedIn);
  if (!loggedIn && !opts.force) return '';
  var meta = platformMeta(provider);
  st = st || {};
  var displayName = loggedIn ? providerAccountIdentity(provider, st) : meta.label;
  var vipTag = providerVipBadge(provider, st, '', true);
  return '<span class="top-account-pill ' + (loggedIn ? 'online' : 'offline') + '" data-account-provider="' + escHtml(provider) + '">' +
    '<img src="' + providerAvatarSrc(provider, st) + '" alt="">' +
    '<span class="top-account-name">' + escHtml(displayName) + '</span>' +
    vipTag +
    '</span>';
}

function bindTopAccountPillSorting() {
  var btn = document.getElementById('user-btn');
  if (!btn || btn.__accountPillSortBound) return;
  btn.__accountPillSortBound = true;
  btn.addEventListener('pointerdown', function (e) {
    var pill = e.target && e.target.closest ? e.target.closest('.top-account-pill[data-account-provider]') : null;
    if (!pill || !btn.contains(pill)) return;
    topAccountPillDrag = {
      provider: normalizeAccountProviderKey(pill.getAttribute('data-account-provider') || ''),
      startX: e.clientX,
      startY: e.clientY,
      dragging: false
    };
    try { btn.setPointerCapture(e.pointerId); } catch (_) { }
  });
  btn.addEventListener('pointermove', function (e) {
    if (!topAccountPillDrag) return;
    var dx = e.clientX - topAccountPillDrag.startX;
    var dy = e.clientY - topAccountPillDrag.startY;
    if (!topAccountPillDrag.dragging && Math.sqrt(dx * dx + dy * dy) < 7) return;
    topAccountPillDrag.dragging = true;
    topAccountPillClickSuppressed = true;
    btn.classList.add('pill-sorting');
    var pills = Array.prototype.slice.call(btn.querySelectorAll('.top-account-pill[data-account-provider]'));
    var beforeProvider = '';
    for (var i = 0; i < pills.length; i += 1) {
      var rect = pills[i].getBoundingClientRect();
      if (e.clientY < rect.top + rect.height / 2) {
        beforeProvider = pills[i].getAttribute('data-account-provider') || '';
        break;
      }
    }
    if (beforeProvider === topAccountPillDrag.provider) return;
    moveAccountProviderBefore(topAccountPillDrag.provider, beforeProvider);
    e.preventDefault();
  });
  function finish(e) {
    if (!topAccountPillDrag) return;
    var provider = topAccountPillDrag.provider;
    var dragged = topAccountPillDrag.dragging;
    topAccountPillDrag = null;
    btn.classList.remove('pill-sorting');
    try { btn.releasePointerCapture(e.pointerId); } catch (_) { }
    if (!dragged && provider) loginProvider = provider;
    if (dragged) setTimeout(function () { topAccountPillClickSuppressed = false; }, 120);
  }
  btn.addEventListener('pointerup', finish);
  btn.addEventListener('pointercancel', finish);
}
