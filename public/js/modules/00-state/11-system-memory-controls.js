var MEMORY_REDUCT_MASK_BITS = {
  workingSet: 1,
  modifiedList: 4,
  standbyList: 8,
  standbyLow: 16
};
var MEMORY_REDUCT_MASK_DEFAULT = 29;
var memorySnapshotTimer = 0;
var memoryLastSnapshotAt = 0;
var memoryLastStatusPayload = null;
var MEMORY_SAFE_REVISION = 3;

function normalizeMemorySystemMask(mask) {
  var value = Math.round(Number(mask) || MEMORY_REDUCT_MASK_DEFAULT) & MEMORY_REDUCT_MASK_DEFAULT;
  return value > 0 ? value : MEMORY_REDUCT_MASK_DEFAULT;
}

function ensureMemoryFxDefaults() {
  if (!fx) return;
  if (fx.memoryAutoTrimApp !== false) fx.memoryAutoTrimApp = true;
  if (fx.memoryAutoTrimOnBackground !== false) fx.memoryAutoTrimOnBackground = true;
  if (fx.memorySafetyRevision !== MEMORY_SAFE_REVISION) {
    fx.memorySafetyRevision = MEMORY_SAFE_REVISION;
  }
  fx.memoryAutoSystemTrim = fx.memoryAutoSystemTrim === true;
  fx.memorySystemAutoElevate = fx.memorySystemAutoElevate === true;
  fx.memorySystemIntervalMin = clampRange(Math.round(fx.memorySystemIntervalMin == null ? fxDefaults.memorySystemIntervalMin : Number(fx.memorySystemIntervalMin)), 5, 180);
  fx.memorySystemThresholdPercent = clampRange(Math.round(fx.memorySystemThresholdPercent == null ? fxDefaults.memorySystemThresholdPercent : Number(fx.memorySystemThresholdPercent)), 50, 98);
  fx.memorySystemMask = normalizeMemorySystemMask(fx.memorySystemMask == null ? fxDefaults.memorySystemMask : fx.memorySystemMask);
}

function memoryAutoConfigPayload(runNow) {
  ensureMemoryFxDefaults();
  return {
    appTrimEnabled: !(fx && fx.memoryAutoTrimApp === false),
    backgroundTrimEnabled: !(fx && fx.memoryAutoTrimOnBackground === false),
    enabled: !!(fx && fx.memoryAutoSystemTrim && fx.memoryAutoTrimOnBackground !== false),
    mask: normalizeMemorySystemMask(fx && fx.memorySystemMask),
    intervalMin: Math.max(5, Math.round(Number(fx && fx.memorySystemIntervalMin) || 30)),
    thresholdPercent: Math.max(50, Math.min(98, Math.round(Number(fx && fx.memorySystemThresholdPercent) || 78))),
    autoElevate: !!(fx && fx.memorySystemAutoElevate),
    runNow: runNow === true
  };
}

function rememberMemoryStatusPayload(payload) {
  if (!payload) return;
  if (payload.snapshot || Object.prototype.hasOwnProperty.call(payload, 'systemPurgeAvailable')) {
    memoryLastStatusPayload = Object.assign({}, memoryLastStatusPayload || {}, payload);
    return;
  }
  if (memoryLastStatusPayload) {
    memoryLastStatusPayload.auto = payload.state || payload.auto || memoryLastStatusPayload.auto;
  }
}

function configureMemoryReductFromFx(reason, runNow) {
  if (!window.desktopWindow || typeof window.desktopWindow.configureMemoryReduct !== 'function') return Promise.resolve(null);
  return window.desktopWindow.configureMemoryReduct(memoryAutoConfigPayload(runNow)).then(function (payload) {
    rememberMemoryStatusPayload(payload);
    updateMemoryControls();
    return payload;
  }).catch(function (error) {
    updateMemoryStatusText('Cấu hình Mem Reduct thất bại: ' + String(error && error.message || error || ''));
    return null;
  });
}

function memoryFormatSnapshot(snapshot) {
  if (!snapshot) return 'Đang đọc bộ nhớ hệ thống...';
  var total = Math.round(Number(snapshot.totalMB) || 0);
  var used = Math.round(Number(snapshot.usedMB) || 0);
  var free = Math.round(Number(snapshot.freeMB) || 0);
  var percent = Math.round(Number(snapshot.usedPercent) || 0);
  var proc = snapshot.process || {};
  var rss = Math.round(Number(proc.rssMB) || 0);
  return 'RAM hệ thống: ' + used + ' / ' + total + ' MB (' + percent + '%) · Trống ' + free + ' MB';
}

function updateMemoryDashboardUi(snapshot, elevated) {
  var barFill = document.getElementById('memory-ram-bar-fill');
  var appBadge = document.getElementById('memory-app-ram-badge');
  var subEl = document.getElementById('memory-status-sub');
  if (snapshot) {
    var percent = clampRange(Math.round(Number(snapshot.usedPercent) || 0), 0, 100);
    if (barFill) {
      barFill.style.width = percent + '%';
      barFill.classList.toggle('is-warn', percent >= 76 && percent < 88);
      barFill.classList.toggle('is-high', percent >= 88);
    }
    var proc = snapshot.process || {};
    var rss = Math.round(Number(proc.rssMB) || 0);
    var procCount = Number(proc.processCount) || 0;
    if (appBadge) {
      var text = 'Ứng dụng: ' + rss + ' MB';
      if (procCount > 1) text += ' (' + procCount + ' tiến trình)';
      if (elevated) text += ' · Admin';
      appBadge.textContent = text;
    }
    if (subEl && Number(proc.webviewMB) > 0) {
      var hostMb = Math.round(Number(proc.hostMB) || 0);
      var webviewMb = Math.round(Number(proc.webviewMB) || 0);
      subEl.textContent = 'Host Rust: ' + hostMb + ' MB · WebView2 (Render & GPU): ' + webviewMb + ' MB';
    }
  }
}

function updateMemoryStatusText(text) {
  var chip = document.getElementById('memory-status-chip');
  if (chip) chip.textContent = text || 'Đang đọc bộ nhớ hệ thống...';
}

function refreshMemorySnapshot(force) {
  if (!window.desktopWindow || typeof window.desktopWindow.getMemorySnapshot !== 'function') {
    updateMemoryStatusText('Chỉ bản Desktop mới theo dõi chi tiết RAM tiến trình');
    return Promise.resolve(null);
  }
  var now = performance.now();
  if (!force && now - memoryLastSnapshotAt < 5000 && memoryLastStatusPayload) {
    return Promise.resolve(memoryLastStatusPayload);
  }
  memoryLastSnapshotAt = now;
  return window.desktopWindow.getMemorySnapshot().then(function (payload) {
    if (payload) rememberMemoryStatusPayload(payload);
    else memoryLastStatusPayload = null;
    var status = payload && payload.ok ? memoryFormatSnapshot(payload.snapshot) : 'Đọc bộ nhớ hệ thống thất bại';
    updateMemoryStatusText(status);
    if (payload && payload.ok && payload.snapshot) {
      updateMemoryDashboardUi(payload.snapshot, !!payload.elevated);
    }
    updateMemoryControls();
    return payload;
  }).catch(function (error) {
    updateMemoryStatusText('Đọc bộ nhớ hệ thống thất bại: ' + String(error && error.message || error || ''));
    return null;
  });
}

function updateMemoryControls() {
  ensureMemoryFxDefaults();
  [
    ['memoryAutoTrimApp', 't-memoryAutoTrimApp'],
    ['memoryAutoTrimOnBackground', 't-memoryAutoTrimOnBackground'],
    ['memoryAutoSystemTrim', 't-memoryAutoSystemTrim'],
    ['memorySystemAutoElevate', 't-memorySystemAutoElevate']
  ].forEach(function (pair) {
    var el = document.getElementById(pair[1]);
    if (el) el.classList.toggle('on', !!fx[pair[0]]);
  });
  var systemAvailable = !memoryLastStatusPayload || memoryLastStatusPayload.systemPurgeAvailable !== false;
  ['t-memoryAutoSystemTrim', 't-memorySystemAutoElevate'].forEach(function (id) {
    var el = document.getElementById(id);
    if (!el) return;
    el.classList.remove('dev-locked');
    el.setAttribute('aria-disabled', 'false');
    el.title = systemAvailable
      ? 'Mem Reduct tự động chạy khi thu nhỏ/ẩn cửa sổ và RAM vượt ngưỡng đã chọn.'
      : 'Chưa xác nhận quyền dọn bộ nhớ cấp hệ thống; chế độ nén tiến trình trình phát vẫn hoạt động.';
  });
  document.querySelectorAll('#memory-mask-seg [data-memory-mask]').forEach(function (btn) {
    var bit = MEMORY_REDUCT_MASK_BITS[btn.getAttribute('data-memory-mask')] || 0;
    btn.classList.toggle('active', !!(normalizeMemorySystemMask(fx.memorySystemMask) & bit));
  });
  var maskSeg = document.getElementById('memory-mask-seg');
  if (maskSeg) maskSeg.classList.remove('dev-locked');
  document.querySelectorAll('.memory-action-row button').forEach(function (btn, index) {
    if (index === 1) {
      btn.disabled = !systemAvailable;
      btn.classList.toggle('dev-locked', !systemAvailable);
      btn.title = systemAvailable
        ? 'Giải phóng bộ nhớ hệ thống thủ công (tự bỏ qua khi cửa sổ đang hiện để tránh giật hình).'
        : 'Chưa hỗ trợ dọn cấp hệ thống; nén bộ nhớ trình phát vẫn khả dụng.';
    } else if (index > 1) {
      btn.disabled = !systemAvailable;
      btn.classList.toggle('dev-locked', !systemAvailable);
      btn.title = systemAvailable
        ? 'Giải phóng triệt để Standby List bằng quyền Quản trị viên (hãy thu nhỏ cửa sổ trước khi chạy).'
        : 'Chưa hỗ trợ dọn cấp hệ thống; nén bộ nhớ trình phát vẫn khả dụng.';
    }
  });
  setRange('fx-memory-interval', fx.memorySystemIntervalMin);
  setRange('fx-memory-threshold', fx.memorySystemThresholdPercent);
  if (!memoryLastStatusPayload && !memorySnapshotTimer) {
    memorySnapshotTimer = setTimeout(function () {
      memorySnapshotTimer = 0;
      refreshMemorySnapshot(false);
    }, 300);
  }
}

function toggleMemoryMaskPart(part) {
  ensureMemoryFxDefaults();
  var bit = MEMORY_REDUCT_MASK_BITS[part] || 0;
  if (!bit) return;
  var next = normalizeMemorySystemMask(fx.memorySystemMask) ^ bit;
  fx.memorySystemMask = normalizeMemorySystemMask(next);
  saveLyricLayout({ user: true, reason: 'memorySystemMask' });
  updateMemoryControls();
  configureMemoryReductFromFx('mask', false);
}

function runAppMemoryTrim(reason) {
  if (typeof trimRuntimeCaches === 'function') {
    trimRuntimeCaches('manual-trim', true);
  }
  if (!window.desktopWindow || typeof window.desktopWindow.trimAppMemory !== 'function') {
    showToast('Đã giải phóng bộ nhớ đệm đồ họa');
    return;
  }
  updateMemoryStatusText('Đang tối ưu RAM cho Mineradio & WebView2...');
  window.desktopWindow.trimAppMemory({ reason: reason || 'manual' }).then(function (payload) {
    if (payload && payload.ok && payload.after) {
      var freed = Number(payload.freedMB) || 0;
      updateMemoryDashboardUi(payload.after, false);
      updateMemoryStatusText(memoryFormatSnapshot(payload.after));
      showToast(freed > 0 ? ('Đã tối ưu RAM · Giải phóng ' + freed + ' MB') : 'Đã nén tập làm việc trình phát');
    } else if (payload && payload.skipped && payload.reason === 'foreground-visible') {
      updateMemoryStatusText('Bỏ qua khi đang hiển thị; sẽ tự nén khi thu nhỏ/ẩn');
    } else {
      updateMemoryStatusText('Nén bộ nhớ trình phát chưa hoàn tất');
    }
    refreshMemorySnapshot(true);
  }).catch(function (error) {
    updateMemoryStatusText('Nén bộ nhớ trình phát thất bại: ' + String(error && error.message || error || ''));
  });
}

function runSystemMemoryPurge(autoElevate) {
  ensureMemoryFxDefaults();
  if (!window.desktopWindow || typeof window.desktopWindow.purgeSystemMemory !== 'function') {
    showToast('Chỉ bản Desktop mới hỗ trợ giải phóng bộ nhớ hệ thống');
    return;
  }
  updateMemoryStatusText(autoElevate ? 'Đang yêu cầu quyền quản trị để giải phóng bộ nhớ (bỏ qua khi cửa sổ đang hiện)...' : 'Đang thử giải phóng bộ nhớ hệ thống (bỏ qua khi cửa sổ đang hiện)...');
  window.desktopWindow.purgeSystemMemory({
    mask: normalizeMemorySystemMask(fx && fx.memorySystemMask),
    autoElevate: !!autoElevate,
    manual: true
  }).then(function (payload) {
    rememberMemoryStatusPayload(payload);
    var result = payload && payload.result;
    if (result && result.skipped && result.reason === 'foreground-visible') {
      updateMemoryStatusText('Không giải phóng khi đang hiển thị; hãy thu nhỏ/ẩn trước để tránh giật lag');
      showToast('Đã bỏ qua khi cửa sổ đang hiện, hãy thu nhỏ rồi thử lại');
    } else if (result && result.ok) {
      updateMemoryStatusText('Giải phóng hoàn tất, đã thu hồi khoảng ' + (result.freedMB || 0) + ' MB' + (result.partial ? ' (một phần quyền)' : ''));
      showToast('Đã giải phóng bộ nhớ hệ thống');
    } else if (result && result.needAdmin) {
      updateMemoryStatusText(autoElevate ? 'Giải phóng nâng quyền chưa hoàn tất: có thể bị từ chối quyền quản trị hoặc hệ thống chặn' : 'Quyền hiện tại chỉ giải phóng được một phần; có thể thu nhỏ và dùng quyền quản trị');
      showToast(autoElevate ? 'Giải phóng nâng quyền chưa hoàn tất' : 'Đã bỏ qua phần cần quyền quản trị');
    } else {
      updateMemoryStatusText('Giải phóng chưa hoàn tất: ' + String(result && result.message || payload && payload.error || ''));
    }
    refreshMemorySnapshot(true);
  }).catch(function (error) {
    updateMemoryStatusText('Giải phóng bộ nhớ hệ thống thất bại: ' + String(error && error.message || error || ''));
  });
}

function bindSystemMemoryControls() {
  document.querySelectorAll('#memory-mask-seg [data-memory-mask]').forEach(function (btn) {
    if (btn._mineradioMemoryBound) return;
    btn._mineradioMemoryBound = true;
    btn.addEventListener('click', function () {
      toggleMemoryMaskPart(btn.getAttribute('data-memory-mask'));
    });
  });
  [
    ['fx-memory-interval', 'memorySystemIntervalMin', 5, 180],
    ['fx-memory-threshold', 'memorySystemThresholdPercent', 50, 98]
  ].forEach(function (item) {
    if (typeof ensureFxSliderResetButton === 'function') ensureFxSliderResetButton(item[0], item[1]);
    var input = document.getElementById(item[0]);
    if (!input || input._mineradioMemoryBound) return;
    input._mineradioMemoryBound = true;
    input.addEventListener('input', function () {
      fx[item[1]] = clampRange(Math.round(Number(input.value) || fxDefaults[item[1]]), item[2], item[3]);
      setRange(item[0], fx[item[1]]);
      saveLyricLayout({ user: true, reason: item[1] });
      configureMemoryReductFromFx('slider', false);
    });
  });
  refreshMemorySnapshot(false);
  configureMemoryReductFromFx('bind', false);
  if (!window._mineradioMemoryPollTimer) {
    window._mineradioMemoryPollTimer = setInterval(function () {
      var panel = document.getElementById('fx-panel');
      if (!panel) return;
      if (!(panel.classList.contains('show') || panel.classList.contains('peek'))) return;
      if (panel.getAttribute('data-active-tab') !== 'system') return;
      refreshMemorySnapshot(true);
    }, 8000);
  }
}

if (document.readyState === 'loading') {
  window.addEventListener('DOMContentLoaded', function () {
    setTimeout(bindSystemMemoryControls, 0);
  });
} else {
  setTimeout(bindSystemMemoryControls, 0);
}
