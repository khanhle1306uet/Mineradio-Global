function pauseCurrentAudioForTrackSwitch() {
  playToggleBusy = false;
  if (!audio) return;
  try {
    audioFadeSerial++;
    clearAudioFadeTimers();
    audio.onended = null;
    audio.pause();
  } catch (e) { }
  playing = false;
  setPlayIcon(false);
  syncPlaybackStateFromAudioEvent('track-switch');
}

function syncPlaybackStateFromAudioEvent(reason) {
  if (typeof updatePlaybackResumePauseMarker === 'function') updatePlaybackResumePauseMarker(reason);
  var isPlaying = !!(audio && audio.src && !audio.paused && !audio.ended);
  playing = isPlaying;
  setPlayIcon(isPlaying);
  if (!isPlaying) hideLoading();
  if (reason === 'play' || reason === 'playing') {
    switchPlaybackVisualToEmily();
    if (typeof markStageLyricsPlaybackResume === 'function') markStageLyricsPlaybackResume(reason);
  }
  forcePlaybackControlsInteractive();
}

function isPlaybackRecursionError(err) {
  var msg = String((err && err.message) || err || '');
  return err instanceof RangeError || /maximum call stack size exceeded/i.test(msg);
}

function safePlaybackStep(label, fn) {
  try {
    return fn();
  } catch (err) {
    console.warn('[PlaybackSetupStep]', label, err);
    return null;
  }
}

function playbackFailureNoticeFromError(err) {
  if (typeof playbackRestrictionNotice !== 'function') return null;
  var msg = String(err && err.message ? err.message : (err || '')).trim();
  if (!msg) return null;
  var lower = msg.toLowerCase();
  var category = '';
  if (/vip_required|paid_required|trial_only|need_vip|only_vip|member|vip/.test(lower)) category = 'vip_required';
  else if (/401|403|login_required|auth|cookie|credential|unauthorized|forbidden/.test(lower)) category = 'login_required';
  else if (/copyright|not playable|unavailable/.test(lower)) category = 'copyright_unavailable';
  else if (/url.*empty|no url|no supported source/.test(lower)) category = 'url_unavailable';
  if (!category) return null;
  var song = playQueue && currentIdx >= 0 && currentIdx < playQueue.length ? playQueue[currentIdx] : null;
  return playbackRestrictionNotice(song, { reason: category, message: msg });
}

function playbackFailureToastText(err) {
  var contextualNotice = playbackFailureNoticeFromError(err);
  if (contextualNotice) return contextualNotice.title + ': ' + contextualNotice.body;
  if (isPlaybackRecursionError(err)) return 'Lỗi chuẩn bị phát nhạc, trình phát vẫn sẵn sàng thao tác';
  var msg = String(err && err.message ? err.message : (err || '')).trim();
  var lower = msg.toLowerCase();
  if (/notallowederror|play\(\) failed|user gesture|autoplay/.test(lower)) return 'Phát thất bại: Trình duyệt chặn tự động phát, vui lòng nhấn nút Phát';
  if (/notsupportederror|no supported source|decode|media_err_decode/.test(lower)) return 'Phát thất bại: Định dạng âm thanh không hỗ trợ hoặc lỗi giải mã, hãy thử đổi nguồn';
  if (/notfounderror|setSinkId|sink|output device|audio output/.test(lower)) return 'Phát thất bại: Thiết bị đầu ra hiện tại không khả dụng, hãy chuyển về mặc định hệ thống';
  if (/aborterror|aborted|interrupted/.test(lower)) return 'Quá trình phát đã bị ngắt bởi thao tác chuyển bài mới';
  if (/network|failed to fetch|timeout|econnreset|etimedout|err_connection|http 5|502|503|504/.test(lower)) return 'Phát thất bại: Kết nối mạng tới máy chủ âm thanh bị quá hạn';
  if (/401|403|login_required|auth|cookie|credential|unauthorized|forbidden/.test(lower)) return 'Phát thất bại: Cần xác thực hoặc làm mới kết nối nền tảng';
  if (/vip_required|paid_required|trial_only|need_vip|only_vip|member/.test(lower)) return 'Phát thất bại: Bài hát bị giới hạn quyền truy cập trên nền tảng này';
  if (/copyright|unavailable|not playable|url.*empty|no url/.test(lower)) return 'Phát thất bại: Nền tảng không trả về luồng phát hợp lệ, hãy thử đổi nguồn';
  return 'Phát thất bại: ' + (msg || 'Lỗi không xác định, vui lòng thử đổi nguồn');
}
function scheduleAudioResumePosition(media, seconds, token) {
  seconds = Math.max(0, Number(seconds) || 0);
  if (!media || seconds < 0.35) return;
  var applied = false;
  function applyResume() {
    if (applied || token !== trackSwitchToken || !media) return;
    var duration = Number(media.duration) || 0;
    var target = duration > 0 ? Math.min(seconds, Math.max(0, duration - 0.45)) : seconds;
    try {
      media.currentTime = target;
      applied = true;
      if (typeof syncBeatMapPlaybackCursor === 'function') syncBeatMapPlaybackCursor(target, true);
      if (typeof syncPodcastDjMapCursor === 'function') syncPodcastDjMapCursor(target, true);
      updatePlaybackProgressUi();
    } catch (e) { }
  }
  media.addEventListener('loadedmetadata', applyResume, { once: true });
  media.addEventListener('canplay', applyResume, { once: true });
  setTimeout(applyResume, 520);
  applyResume();
}
