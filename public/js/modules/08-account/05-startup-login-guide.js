// ============================================================
//  Không tự bật hộp thoại đăng nhập khi khởi động
//  (YouTube Music, SoundCloud, NhacCuaTui và LRCLIB chạy trực tiếp)
// ============================================================
var startupLoginGuideShown = true;
var loginGuideAnimating = false;
var loginGuideRaf = null;

function runLoginGuideParticles(done) {
  if (done) setTimeout(done, 0);
}

function maybeRunStartupLoginGuide() {
  startupLoginGuideShown = true;
  return false;
}
