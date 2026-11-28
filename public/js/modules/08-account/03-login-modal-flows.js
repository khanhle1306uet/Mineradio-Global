// ============================================================
//  Hộp thoại Nguồn nhạc & Kết nối Spotify OAuth PKCE
// ============================================================
var loginRefreshRequestSeq = 0;
var loginWorkflowDrag = null;
var LOGIN_WORKFLOW_PROVIDERS = ['spotify'];
var loginWorkflowPendingProvider = '';
var loginWorkflowVerifiedSession = {};
var loginProviderPointer = null;
var loginProviderClickSuppressed = false;
var loginWorkflowEdgeRenderFrame = 0;
var loginWorkflowEdgeRenderTimers = [];
var SPOTIFY_DEVELOPER_DASHBOARD_URL = 'https://developer.spotify.com/dashboard';
var SPOTIFY_REDIRECT_URI = 'http://127.0.0.1:43879/callback';
var spotifySetupCallbackReady = false;
var spotifySetupDiagnostics = null;
var spotifySetupBusy = false;
var spotifySetupAutoCheckKey = '';

function isLoginRefreshCurrent(provider, seq) {
  return loginProvider === provider && loginRefreshRequestSeq === seq;
}

function normalizeLoginProviderKey() {
  return 'spotify';
}

function loginProviderSupportsCookieMode() {
  return false;
}

function loginProviderOfficialModeText() {
  return { title: 'OAuth', sub: 'Mở trình duyệt Spotify' };
}

function providerHasLiveLogin(provider) {
  provider = normalizeLoginProviderKey(provider);
  if (loginWorkflowVerifiedSession && loginWorkflowVerifiedSession[provider]) return true;
  try { return typeof hasPlatformLogin === 'function' && hasPlatformLogin(provider); } catch (e) { return false; }
}

function loginWorkflowConnectedProviders() {
  return loginWorkflowProviderOrder().filter(providerHasLiveLogin);
}

function loginWorkflowProviderOrder() {
  return LOGIN_WORKFLOW_PROVIDERS.slice();
}

function syncLoginWorkflowConnectionsFromStatus() {
  return loginWorkflowConnectedProviders();
}

function hasLoginWorkflowConnection(provider) {
  provider = normalizeLoginProviderKey(provider);
  return loginWorkflowConnectedProviders().indexOf(provider) >= 0;
}

function markLoginWorkflowConnected(provider) {
  provider = normalizeLoginProviderKey(provider);
  loginWorkflowVerifiedSession[provider] = true;
  if (typeof isAccountProviderExternallyVisible === 'function' && !isAccountProviderExternallyVisible(provider)) {
    var list = accountProviderVisibleList();
    list.push(provider);
    saveAccountProviderVisibleList(list);
  }
}

function setLoginAuthDrawerOpen(open) {
  var drawer = document.getElementById('login-auth-drawer');
  var modal = document.querySelector('#login-modal .dual-login-modal');
  if (modal) modal.classList.toggle('login-details-open', !!open);
  if (drawer) drawer.classList.toggle('show', !!open);
  if (!open) {
    loginWorkflowPendingProvider = '';
  }
}

function markLoginNodeConnecting() {
  var graph = document.getElementById('login-node-graph');
  if (!graph) return;
  graph.classList.remove('connecting');
  void graph.offsetWidth;
  graph.classList.add('connecting');
  setTimeout(function () { graph.classList.remove('connecting'); }, 980);
}

function workflowPointForPort(port, root) {
  if (!port || !root) return null;
  var portRect = port.getBoundingClientRect();
  var rootRect = root.getBoundingClientRect();
  return {
    x: portRect.left + portRect.width / 2 - rootRect.left,
    y: portRect.top + portRect.height / 2 - rootRect.top
  };
}

function workflowPointFromEvent(e, root) {
  if (!e || !root) return null;
  var rootRect = root.getBoundingClientRect();
  return { x: e.clientX - rootRect.left, y: e.clientY - rootRect.top };
}

function workflowPointDistance(a, b) {
  if (!a || !b) return Infinity;
  var dx = a.x - b.x;
  var dy = a.y - b.y;
  return Math.sqrt(dx * dx + dy * dy);
}

function loginWorkflowMrTargetPoint(graph) {
  if (!graph) return null;
  return workflowPointForPort(graph.querySelector('[data-login-mr-target="mr"]'), graph);
}

function loginWorkflowSnapPoint(point, graph) {
  var mr = loginWorkflowMrTargetPoint(graph);
  if (point && mr && workflowPointDistance(point, mr) <= 92) return mr;
  return point;
}

function loginWorkflowNearMr(point, graph) {
  var mr = loginWorkflowMrTargetPoint(graph);
  return !!(point && mr && workflowPointDistance(point, mr) <= 108);
}

function workflowBezierPath(a, b) {
  var gap = Math.abs(b.x - a.x);
  var dx = Math.max(18, Math.min(86, gap * 0.55));
  return 'M ' + a.x.toFixed(1) + ' ' + a.y.toFixed(1) +
    ' C ' + (a.x + dx).toFixed(1) + ' ' + a.y.toFixed(1) +
    ', ' + (b.x - dx).toFixed(1) + ' ' + b.y.toFixed(1) +
    ', ' + b.x.toFixed(1) + ' ' + b.y.toFixed(1);
}

function appendWorkflowPath(svg, from, to, className) {
  if (!svg || !from || !to) return;
  var path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', workflowBezierPath(from, to));
  path.setAttribute('class', className || 'workflow-link');
  svg.appendChild(path);
}

function clearWorkflowSvg(svg) {
  if (!svg) return;
  while (svg.firstChild) svg.removeChild(svg.firstChild);
}

function renderLoginWorkflowEdges(tempPoint) {
  var graph = document.getElementById('login-node-graph');
  var svg = document.getElementById('login-workflow-svg');
  if (!graph || !svg) return;
  var w = Math.max(1, graph.clientWidth || 1);
  var h = Math.max(1, graph.clientHeight || 1);
  svg.setAttribute('viewBox', '0 0 ' + w + ' ' + h);
  clearWorkflowSvg(svg);
  var mrIn = graph.querySelector('[data-login-mr-target="mr"]');
  loginWorkflowConnectedProviders().forEach(function (provider) {
    var providerOut = graph.querySelector('[data-login-provider-output="' + provider + '"]');
    appendWorkflowPath(svg, workflowPointForPort(providerOut, graph), workflowPointForPort(mrIn, graph), 'workflow-link active selected');
  });
  if (loginWorkflowPendingProvider && !providerHasLiveLogin(loginWorkflowPendingProvider)) {
    var pendingOut = graph.querySelector('[data-login-provider-output="' + loginWorkflowPendingProvider + '"]');
    appendWorkflowPath(svg, workflowPointForPort(pendingOut, graph), workflowPointForPort(mrIn, graph), 'workflow-link pending');
  }
  if (loginWorkflowDrag && tempPoint) {
    appendWorkflowPath(svg, workflowPointForPort(loginWorkflowDrag.port, graph), loginWorkflowSnapPoint(tempPoint, graph), 'workflow-link temp');
  }
}

function scheduleLoginWorkflowEdges() {
  if (loginWorkflowEdgeRenderFrame) cancelAnimationFrame(loginWorkflowEdgeRenderFrame);
  loginWorkflowEdgeRenderFrame = requestAnimationFrame(function () {
    loginWorkflowEdgeRenderFrame = 0;
    renderLoginWorkflowEdges();
  });
  loginWorkflowEdgeRenderTimers.forEach(function (timer) { clearTimeout(timer); });
  loginWorkflowEdgeRenderTimers = [];
  [70, 170, 340, 560].forEach(function (delay) {
    loginWorkflowEdgeRenderTimers.push(setTimeout(function () {
      renderLoginWorkflowEdges();
    }, delay));
  });
}

function selectLoginProviderNode() {
  if (loginProviderClickSuppressed) {
    loginProviderClickSuppressed = false;
    return;
  }
  loginProvider = 'spotify';
  setLoginAuthDrawerOpen(true);
  updateLoginProviderUi();
}

function connectLoginProviderToMr() {
  loginProvider = 'spotify';
  loginWorkflowPendingProvider = 'spotify';
  setLoginAuthDrawerOpen(true);
  markLoginNodeConnecting();
  updateLoginProviderUi();
  connectLoginMode('official');
}

function finishLoginWorkflowDrag(e) {
  var graph = document.getElementById('login-node-graph');
  if (!graph || !loginWorkflowDrag) return;
  var target = document.elementFromPoint(e.clientX, e.clientY);
  var port = target && target.closest ? target.closest('.flow-port.in') : null;
  var mrNode = target && target.closest ? target.closest('[data-login-node="mr"]') : null;
  var eventPoint = workflowPointFromEvent(e, graph);
  var nearMr = loginWorkflowNearMr(eventPoint, graph);
  if ((port && graph.contains(port)) || (mrNode && graph.contains(mrNode)) || nearMr) {
    connectLoginProviderToMr();
  }
  loginWorkflowDrag = null;
  graph.classList.remove('dragging-line', 'drop-ready');
  try { graph.releasePointerCapture(e.pointerId); } catch (_) { }
  scheduleLoginWorkflowEdges('wire-finish');
}

function startLoginWorkflowPointerDrag(graph, state, e) {
  loginWorkflowDrag = {
    port: state.port,
    source: 'provider',
    provider: state.provider
  };
  graph.classList.add('dragging-line');
  renderLoginWorkflowEdges(workflowPointFromEvent(e, graph));
}

function finishLoginProviderPointer(e) {
  var graph = document.getElementById('login-node-graph');
  if (loginWorkflowDrag) {
    finishLoginWorkflowDrag(e);
    loginProviderClickSuppressed = true;
    setTimeout(function () { loginProviderClickSuppressed = false; }, 120);
    return;
  }
  loginProviderPointer = null;
  if (graph) graph.classList.remove('sorting-provider');
  try { if (graph) graph.releasePointerCapture(e.pointerId); } catch (_) { }
  loginProviderClickSuppressed = true;
  setTimeout(function () { loginProviderClickSuppressed = false; }, 120);
  scheduleLoginWorkflowEdges('sort-finish');
}

function loginProviderVipLabel(provider, status) {
  if (!status || !status.loggedIn) return '';
  var level = providerVipLevel(provider, status);
  return level === 'vip' ? 'Premium' : 'Đã kết nối';
}

function updateLoginProviderCapsuleStatus(provider, btn) {
  var st = platformStatus(provider) || {};
  var meta = platformMeta(provider);
  var logo = btn.querySelector('.provider-logo');
  if (logo) {
    if (st.loggedIn) {
      logo.classList.add('has-avatar');
      logo.innerHTML = '<img src="' + providerAvatarSrc(provider, st) + '" alt="">';
    } else {
      logo.classList.remove('has-avatar');
      logo.textContent = meta.short;
    }
  }
  var badge = btn.querySelector('.login-provider-state-badge');
  if (!badge) {
    badge = document.createElement('span');
    badge.className = 'login-provider-state-badge';
    btn.appendChild(badge);
  }
  var label = loginProviderVipLabel(provider, st);
  var level = providerVipLevel(provider, st);
  badge.textContent = label;
  badge.className = 'login-provider-state-badge ' + (st.loggedIn ? (level === 'none' ? 'normal' : level) : 'hidden');
}

function bindLoginWorkflowPointerEvents() {
  var graph = document.getElementById('login-node-graph');
  if (!graph || graph._workflowBound) return;
  graph._workflowBound = true;
  graph.addEventListener('pointerdown', function (e) {
    var port = e.target && e.target.closest ? e.target.closest('.flow-port.out') : null;
    if (!port || !graph.contains(port)) return;
    loginProvider = 'spotify';
    loginProviderClickSuppressed = true;
    startLoginWorkflowPointerDrag(graph, { provider: 'spotify', port: port }, e);
    try { graph.setPointerCapture(e.pointerId); } catch (_) { }
    e.preventDefault();
    e.stopPropagation();
  });
  graph.addEventListener('pointermove', function (e) {
    if (!loginWorkflowDrag) return;
    e.preventDefault();
    var point = workflowPointFromEvent(e, graph);
    graph.classList.toggle('drop-ready', loginWorkflowNearMr(point, graph));
    renderLoginWorkflowEdges(point);
  });
  graph.addEventListener('pointerup', finishLoginProviderPointer);
  graph.addEventListener('pointercancel', function (e) {
    loginProviderPointer = null;
    loginWorkflowDrag = null;
    graph.classList.remove('dragging-line', 'drop-ready', 'sorting-provider');
    try { graph.releasePointerCapture(e.pointerId); } catch (_) { }
    scheduleLoginWorkflowEdges('pointer-cancel');
  });
  if (!bindLoginWorkflowPointerEvents._resizeBound) {
    bindLoginWorkflowPointerEvents._resizeBound = true;
    window.addEventListener('resize', function () { scheduleLoginWorkflowEdges('resize'); });
    window.addEventListener('orientationchange', function () { scheduleLoginWorkflowEdges('orientation'); });
  }
}

function updateLoginNodeGraphUi() {
  var graph = document.getElementById('login-node-graph');
  if (graph) graph.setAttribute('data-provider', 'spotify');
  var connected = syncLoginWorkflowConnectionsFromStatus();
  var btn = document.getElementById('login-provider-spotify');
  if (btn) {
    updateLoginProviderCapsuleStatus('spotify', btn);
    btn.classList.toggle('active', true);
    btn.classList.toggle('connected', connected.indexOf('spotify') >= 0);
    btn.classList.toggle('pending', loginWorkflowPendingProvider === 'spotify' && connected.indexOf('spotify') < 0);
  }
  var official = document.getElementById('login-mode-official');
  if (official) {
    var title = official.querySelector('b');
    var sub = official.querySelector('small');
    if (title) title.textContent = 'OAuth';
    if (sub) sub.textContent = 'Mở trình duyệt Spotify';
    official.disabled = false;
    official.classList.add('active');
  }
  var copy = graph && graph.querySelector('.login-node-copy');
  if (copy) {
    var copySub = copy.querySelector('small');
    if (copySub) {
      copySub.textContent = hasLoginWorkflowConnection('spotify')
        ? 'Spotify đã kết nối'
        : (loginWorkflowPendingProvider === 'spotify' ? 'Đang chờ ủy quyền Spotify' : 'Sẵn sàng kết nối Spotify');
    }
  }
  scheduleLoginWorkflowEdges('node-ui');
}

function connectLoginProvider() {
  selectLoginProviderNode('spotify');
}

function selectLoginMode() {
  setLoginAuthDrawerOpen(true);
  updateLoginProviderUi();
}

function startSelectedLoginConnection() {
  setLoginAuthDrawerOpen(true);
  connectLoginMode('official');
}

function connectLoginMode() {
  setLoginAuthDrawerOpen(true);
  markLoginNodeConnecting();
  updateLoginProviderUi();
  scheduleSpotifySetupAutoCheck();
}

function dismissCookieExportPrompt() {
  var prompt = document.getElementById('cookie-export-prompt');
  if (prompt) prompt.classList.remove('show');
}

function confirmCookieExportPrompt() {
  dismissCookieExportPrompt();
}

async function showLoginModal() {
  loginProvider = 'spotify';
  var modal = document.getElementById('login-modal');
  openGsapModal(modal);
  resumeLoginModalAfterGate();
  refreshSpotifyLoginStatus().then(function () {
    updateLoginProviderUi();
  }).catch(function () {});
}

function resumeLoginModalAfterGate() {
  bindLoginWorkflowPointerEvents();
  setLoginAuthDrawerOpen(true);
  updateLoginProviderUi();
  scheduleLoginWorkflowEdges('open');
}

function closeLoginModal() {
  setLoginAuthDrawerOpen(false);
  closeGsapModal(document.getElementById('login-modal'));
}

function setLoginProvider() {
  loginProvider = 'spotify';
  loginRefreshRequestSeq += 1;
  updateLoginProviderUi();
}

function spotifyLoginStatusText(info) {
  info = info || spotifyLoginStatus || {};
  if (info.loggedIn) return 'Đã kết nối Spotify · ' + (info.product === 'premium' ? 'Premium' : (info.product ? String(info.product).toUpperCase() : 'Miễn phí')) + ' · Đồng bộ playlist & Liked Songs';
  if (info.reauthRequired) return 'Phiên ủy quyền Spotify đã hết hạn, vui lòng kết nối lại OAuth';
  if (info.stale) return 'Phiên Spotify đã hết hạn, vui lòng kết nối lại OAuth';
  if (info.localConfigMissing) return 'Chưa kết nối Spotify: dán Spotify Client ID ở bước 01 rồi nhấn Lưu Client ID';
  if (info.oauthConfigured) return 'Đã lưu Spotify Client ID, nhấn "Mở trình duyệt và ủy quyền" để kết nối';
  if (info.configured || info.searchReady) return 'Tìm kiếm Spotify sẵn sàng; đăng nhập để đồng bộ thư viện cá nhân';
  var missing = info.oauthMissing && info.oauthMissing.length ? (' Thiếu: ' + info.oauthMissing.join(', ')) : '';
  return 'Dán Spotify Client ID và thêm Callback URI http://127.0.0.1:43879/callback trong Spotify Dashboard' + missing;
}

async function openSpotifyDeveloperDashboard() {
  try {
    var api = window.desktopWindow;
    if (api && typeof api.openUpdatePage === 'function') await api.openUpdatePage(SPOTIFY_DEVELOPER_DASHBOARD_URL);
    else window.open(SPOTIFY_DEVELOPER_DASHBOARD_URL, '_blank');
  } catch (e) { }
  showToast('Đã mở Spotify Developer Dashboard');
}

async function copySpotifyRedirectUri() {
  var ok = false;
  try {
    var api = window.desktopWindow;
    if (api && typeof api.copyText === 'function') {
      var res = await Promise.resolve(api.copyText(SPOTIFY_REDIRECT_URI));
      ok = !res || res.ok !== false;
    }
  } catch (e) { ok = false; }
  if (!ok && navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
    try {
      await navigator.clipboard.writeText(SPOTIFY_REDIRECT_URI);
      ok = true;
    } catch (e) { ok = false; }
  }
  if (!ok) {
    var helper = document.createElement('textarea');
    helper.value = SPOTIFY_REDIRECT_URI;
    helper.setAttribute('readonly', 'readonly');
    helper.style.position = 'fixed';
    helper.style.left = '-9999px';
    document.body.appendChild(helper);
    helper.select();
    try { ok = document.execCommand('copy'); } catch (e) { ok = false; }
    document.body.removeChild(helper);
  }
  showToast(ok ? 'Đã sao chép Redirect URI của Spotify' : 'Sao chép thất bại, vui lòng sao chép thủ công');
}

function spotifySetupCurrentStep() {
  var configReady = !!(spotifyLoginStatus && spotifyLoginStatus.oauthConfigured);
  var loggedIn = !!(spotifyLoginStatus && spotifyLoginStatus.loggedIn);
  if (!configReady) return 1;
  if (!spotifySetupCallbackReady && !loggedIn) return 2;
  if (!loggedIn) return 3;
  return 4;
}

function setSpotifySetupOverall(message, kind) {
  var node = document.getElementById('spotify-setup-overall');
  if (!node) return;
  node.textContent = message || 'Thực hiện theo từng bước, Mineradio sẽ tự động kiểm tra.';
  node.className = 'spotify-setup-overall' + (kind ? (' ' + kind) : '');
}

function spotifySetupEscapeHtml(value) {
  return String(value == null ? '' : value).replace(/[&<>"']/g, function (char) {
    return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[char];
  });
}

function renderSpotifySetupChecks() {
  var root = document.getElementById('spotify-setup-check-list');
  if (!root) return;
  var checks = spotifySetupDiagnostics && Array.isArray(spotifySetupDiagnostics.checks)
    ? spotifySetupDiagnostics.checks.filter(function (check) {
      return ['profile', 'scopes', 'library', 'playlists'].indexOf(check && check.id) >= 0;
    })
    : [];
  if (!checks.length) {
    root.innerHTML = '<span class="spotify-setup-check">Chờ ủy quyền tài khoản</span><span class="spotify-setup-check">Chờ kiểm tra quyền</span>';
    return;
  }
  root.innerHTML = checks.map(function (check) {
    var title = spotifySetupEscapeHtml(check && check.title || 'API');
    var message = spotifySetupEscapeHtml(check && check.message || '');
    return '<span class="spotify-setup-check ' + (check && check.ok ? 'ok' : 'fail') + '" title="' + message + '">' + title + '</span>';
  }).join('');
}

function renderSpotifySetupWizard() {
  var wizard = document.getElementById('spotify-setup-wizard');
  if (!wizard) return;
  var configReady = !!(spotifyLoginStatus && spotifyLoginStatus.oauthConfigured);
  var loggedIn = !!(spotifyLoginStatus && spotifyLoginStatus.loggedIn);
  var diagnosticsReady = !!(spotifySetupDiagnostics && spotifySetupDiagnostics.ready);
  var currentStep = spotifySetupCurrentStep();
  var completed = {
    1: configReady,
    2: spotifySetupCallbackReady || loggedIn,
    3: loggedIn,
    4: diagnosticsReady
  };
  [1, 2, 3, 4].forEach(function (step) {
    var card = document.getElementById('spotify-setup-step-' + step);
    var progress = document.querySelector('[data-spotify-progress="' + step + '"]');
    var state = document.querySelector('[data-spotify-step-state="' + step + '"]');
    var locked = step > currentStep && !completed[step];
    if (card) {
      card.classList.toggle('is-complete', !!completed[step]);
      card.classList.toggle('is-active', step === currentStep && !completed[step]);
      card.classList.toggle('is-locked', !!locked);
    }
    if (progress) {
      progress.classList.toggle('complete', !!completed[step]);
      progress.classList.toggle('current', step === currentStep && !completed[step]);
    }
    if (state) state.textContent = completed[step] ? 'Đã xong' : (locked ? 'Chờ bước trước' : (spotifySetupBusy ? 'Đang kiểm tra…' : 'Đang thực hiện'));
  });
  var input = document.getElementById('spotify-setup-client-id');
  if (input && !input.value && spotifyLoginStatus && spotifyLoginStatus.clientId) input.value = spotifyLoginStatus.clientId;
  var redirect = document.getElementById('spotify-setup-redirect-uri');
  if (redirect) redirect.textContent = spotifyLoginStatus && spotifyLoginStatus.redirectUri || SPOTIFY_REDIRECT_URI;
  var saveButton = document.getElementById('spotify-setup-save-client');
  var callbackButton = document.getElementById('spotify-setup-check-callback');
  var authButton = document.getElementById('spotify-setup-authorize');
  var diagnoseButton = document.getElementById('spotify-setup-diagnose');
  if (saveButton) saveButton.disabled = spotifySetupBusy || spotifyConfigBusy || spotifyOAuthBusy;
  if (callbackButton) callbackButton.disabled = !configReady || spotifySetupBusy || spotifyOAuthBusy;
  if (authButton) {
    authButton.disabled = !configReady || (!spotifySetupCallbackReady && !loggedIn) || spotifySetupBusy || spotifyOAuthBusy;
    authButton.textContent = spotifyOAuthBusy ? 'Đang chờ trình duyệt ủy quyền…' : (loggedIn ? 'Ủy quyền lại Spotify' : 'Mở trình duyệt và ủy quyền');
  }
  if (diagnoseButton) diagnoseButton.disabled = !loggedIn || spotifySetupBusy || spotifyOAuthBusy;
  renderSpotifySetupChecks();
}

async function saveSpotifySetupClientId() {
  if (spotifySetupBusy || spotifyConfigBusy || spotifyOAuthBusy) return;
  var input = document.getElementById('spotify-setup-client-id');
  var clientId = String(input && input.value || '').replace(/\s+/g, '').trim();
  if (!clientId) {
    setSpotifySetupOverall('Vui lòng dán Client ID từ Spotify Developer Dashboard trước.', 'fail');
    if (input) input.focus();
    return;
  }
  spotifyConfigBusy = true;
  spotifySetupBusy = true;
  setSpotifySetupOverall('Đang lưu và kiểm tra định dạng Client ID…');
  renderSpotifySetupWizard();
  try {
    var info = await apiJson('/api/spotify/config', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ clientId: clientId, redirectUri: SPOTIFY_REDIRECT_URI })
    });
    if (!info || info.ok === false || info.error) throw new Error(info && (info.message || info.error) || 'Lưu Client ID thất bại');
    spotifyLoginStatus = normalizeSpotifyLoginStatus(info);
    spotifySetupCallbackReady = false;
    spotifySetupDiagnostics = null;
    setSpotifySetupOverall('Client ID hợp lệ. Tiếp theo hãy kiểm tra Redirect URI ở bước 02.', 'success');
  } catch (error) {
    setSpotifySetupOverall(error && error.message || 'Lưu Client ID thất bại', 'fail');
  } finally {
    spotifyConfigBusy = false;
    spotifySetupBusy = false;
    updateLoginProviderUi();
  }
}

async function verifySpotifySetupCallback(silent) {
  if (spotifySetupBusy || spotifyOAuthBusy) return false;
  var api = window.desktopWindow;
  if (!api || typeof api.verifySpotifyMusicSetup !== 'function') {
    spotifySetupCallbackReady = false;
    setSpotifySetupOverall('Môi trường hiện tại không hỗ trợ kiểm tra callback cục bộ (cần bản Desktop).', 'fail');
    renderSpotifySetupWizard();
    return false;
  }
  spotifySetupBusy = true;
  if (!silent) setSpotifySetupOverall('Đang kiểm tra cổng và địa chỉ callback cục bộ…');
  renderSpotifySetupWizard();
  try {
    var result = await api.verifySpotifyMusicSetup();
    spotifySetupCallbackReady = !!(result && result.ok && result.callbackReady);
    setSpotifySetupOverall(result && result.message || (spotifySetupCallbackReady ? 'Kiểm tra callback thành công.' : 'Kiểm tra callback thất bại.'), spotifySetupCallbackReady ? 'success' : 'fail');
    return spotifySetupCallbackReady;
  } catch (error) {
    spotifySetupCallbackReady = false;
    setSpotifySetupOverall(error && error.message || 'Kiểm tra callback thất bại.', 'fail');
    return false;
  } finally {
    spotifySetupBusy = false;
    renderSpotifySetupWizard();
  }
}

async function runSpotifySetupDiagnostics() {
  if (spotifySetupBusy) return spotifySetupDiagnostics;
  spotifySetupBusy = true;
  setSpotifySetupOverall('Đang xác minh hồ sơ, quyền truy cập, Liked Songs và playlist…');
  renderSpotifySetupWizard();
  try {
    spotifySetupDiagnostics = await apiJson('/api/spotify/setup/diagnostics?t=' + Date.now());
    var ready = !!(spotifySetupDiagnostics && spotifySetupDiagnostics.ready);
    setSpotifySetupOverall(spotifySetupDiagnostics && spotifySetupDiagnostics.message || (ready ? 'Kết nối Spotify đã thông suốt.' : 'Một số quyền hoặc API chưa đạt.'), ready ? 'success' : 'fail');
    return spotifySetupDiagnostics;
  } catch (error) {
    spotifySetupDiagnostics = { ready: false, checks: [], message: error && error.message || 'Kiểm tra kết nối Spotify thất bại' };
    setSpotifySetupOverall(spotifySetupDiagnostics.message, 'fail');
    return spotifySetupDiagnostics;
  } finally {
    spotifySetupBusy = false;
    renderSpotifySetupWizard();
  }
}

function scheduleSpotifySetupAutoCheck() {
  var key = [spotifyLoginStatus && spotifyLoginStatus.oauthConfigured ? 1 : 0, spotifyLoginStatus && spotifyLoginStatus.loggedIn ? 1 : 0].join(':');
  if (spotifySetupAutoCheckKey === key) return;
  spotifySetupAutoCheckKey = key;
  setTimeout(async function () {
    if (spotifyLoginStatus && spotifyLoginStatus.loggedIn) await runSpotifySetupDiagnostics(false);
  }, 80);
}

function updateLoginProviderUi() {
  var title = document.getElementById('login-modal-title');
  var desc = document.getElementById('login-modal-desc');
  var st = document.getElementById('qr-status');
  var refreshBtn = document.getElementById('refresh-qr-btn');
  var spotifyBtn = document.getElementById('login-provider-spotify');
  var loginDrawer = document.getElementById('login-auth-drawer');
  var loginModalPanel = document.querySelector('#login-modal .dual-login-modal');
  var spotifyWizard = document.getElementById('spotify-setup-wizard');
  var canOpenSpotifyOAuth = !!(window.desktopWindow && typeof window.desktopWindow.openSpotifyMusicLogin === 'function');
  var spotifyBusy = !!(spotifyConfigBusy || spotifyOAuthBusy);

  if (loginDrawer) loginDrawer.classList.add('spotify-mode');
  if (loginModalPanel) loginModalPanel.classList.add('spotify-setup-open');
  if (spotifyWizard) spotifyWizard.setAttribute('aria-hidden', 'false');
  if (spotifyBtn) spotifyBtn.classList.add('active');
  if (title) title.textContent = 'Kết nối Spotify OAuth';
  if (desc) {
    desc.innerHTML = canOpenSpotifyOAuth
      ? 'Dán <b>Spotify Client ID</b> để đồng bộ trạng thái tài khoản, playlist và Liked Songs; phát nhạc tự động khớp từ nguồn sẵn sàng.'
      : 'Môi trường trình duyệt hiện tại không có cầu nối Desktop OAuth; hãy dùng bản Mineradio Desktop để kết nối Spotify.';
  }
  if (st) {
    st.className = 'preview';
    st.textContent = spotifyLoginStatusText();
  }
  if (refreshBtn) {
    refreshBtn.disabled = spotifyBusy || !canOpenSpotifyOAuth;
    refreshBtn.textContent = spotifyConfigBusy ? 'Đang lưu…' : (spotifyOAuthBusy ? 'Đang chờ ủy quyền…' : (spotifyLoginStatus.oauthConfigured ? 'Kết nối Spotify' : 'Lưu & kết nối'));
    refreshBtn.onclick = spotifyLoginStatus.oauthConfigured ? openSpotifyWebLogin : submitSpotifyConfigLogin;
  }
  renderSpotifySetupWizard();
  scheduleSpotifySetupAutoCheck();
  updateLoginNodeGraphUi();
}

function openProviderWebLogin() {
  return openSpotifyWebLogin();
}

async function openSpotifyWebLogin() {
  if (spotifyOAuthBusy) return;
  var api = window.desktopWindow;
  if (!api || !api.isDesktop || typeof api.openSpotifyMusicLogin !== 'function') {
    setSpotifySetupOverall('Môi trường hiện tại không hỗ trợ cầu nối Spotify OAuth cục bộ, hãy mở Mineradio Desktop.', 'fail');
    return;
  }
  if (!spotifyLoginStatus.oauthConfigured && !spotifyLoginStatus.tokenConfigured) {
    var latestStatus = await refreshSpotifyLoginStatus();
    if (!latestStatus.oauthConfigured && !latestStatus.tokenConfigured) {
      updateLoginProviderUi();
      setSpotifySetupOverall('Hãy hoàn thành Bước 01 trước: dán và lưu Spotify Client ID.', 'fail');
      return;
    }
  }
  if (!spotifySetupCallbackReady) {
    var callbackReady = await verifySpotifySetupCallback(false);
    if (!callbackReady) return;
  }
  spotifyOAuthBusy = true;
  updateLoginProviderUi();
  setSpotifySetupOverall('Đã mở trình duyệt hệ thống, vui lòng xác nhận ủy quyền trên Spotify; Mineradio đang chờ phản hồi.');
  var failText = '';
  try {
    var result = await api.openSpotifyMusicLogin();
    if (!result || !result.ok) {
      if (result && result.error === 'SPOTIFY_OAUTH_NOT_CONFIGURED') {
        throw new Error((result.message || 'Vui lòng lưu Spotify Client ID trước') + (result.redirectUri ? (' / Callback URI: ' + result.redirectUri) : ''));
      }
      throw new Error((result && (result.message || result.error)) || 'Ủy quyền Spotify chưa hoàn tất');
    }
    setSpotifySetupOverall('Đã nhận phản hồi ủy quyền, đang xác minh hồ sơ và API…');
    var info = await refreshSpotifyLoginStatus();
    if (!info || !info.loggedIn) throw new Error((info && (info.message || info.error)) || 'Không thể lấy phiên đăng nhập Spotify');
    activeAccountProvider = 'spotify';
    markLoginWorkflowConnected('spotify');
    renderUserBtn();
    if (typeof refreshUserPlaylists === 'function') await refreshUserPlaylists(true);
    if (typeof loadHomeDiscover === 'function') loadHomeDiscover(true);
    spotifyOAuthBusy = false;
    updateLoginProviderUi();
    await runSpotifySetupDiagnostics(true);
    showToast('Đã kết nối Spotify: ' + (info.nickname || info.userId || ''));
  } catch (e) {
    failText = e && e.message ? e.message : 'Kết nối Spotify thất bại';
    setSpotifySetupOverall(failText, 'fail');
  } finally {
    spotifyOAuthBusy = false;
    updateLoginProviderUi();
    if (failText) setSpotifySetupOverall(failText, 'fail');
  }
}

async function submitSpotifyConfigLogin() {
  return saveSpotifySetupClientId();
}

async function submitQQCookieLogin() {
  return submitSpotifyConfigLogin();
}

async function refreshQr() {
  var spotifyInfo = await refreshSpotifyLoginStatus();
  updateLoginProviderUi();
  var spotifyStatus = document.getElementById('qr-status');
  if (spotifyStatus) {
    spotifyStatus.textContent = spotifyLoginStatusText(spotifyInfo);
    spotifyStatus.className = 'preview';
  }
}
