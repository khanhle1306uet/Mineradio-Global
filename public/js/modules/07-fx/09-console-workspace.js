'use strict';

var FX_CONSOLE_TABS = [
  { key: 'home', label: 'Cơ bản' },
  { key: 'interface', label: 'Giao diện' },
  { key: 'lyrics', label: 'Lời bài hát' },
  { key: 'motion', label: 'Hiệu ứng' },
  { key: 'shelf', label: 'Kệ 3D' },
  { key: 'system', label: 'Cài đặt' }
];

function fxConsoleItem(ref, title, aliases, history, opts) {
  opts = opts || {};
  return {
    ref: ref,
    title: title,
    aliases: aliases || '',
    history: history !== false,
    desc: opts.desc || '',
    showLabel: opts.showLabel
  };
}

var FX_CONSOLE_LAYOUT = [
  {
    key: 'home',
    groups: [
      { key: 'presets', title: 'Preset thị giác', hint: 'Chọn phong cách tổng thể trước, rồi tinh chỉnh chi tiết', open: true, items: [
        fxConsoleItem('preset-grid', 'Preset thị giác', 'phong cách cảnh emily chiêu hồn địa hình âm vực ngân hà đĩa than hành tinh ống cuộn hư không vòng thánh nhật thực màn mưa neon đàn bướm chiết quang nở rộ biển sâu Eclipse Halo Neon Drizzle Prism Flock Abyssal Bloom')
      ] },
      { key: 'archives', title: 'Bản lưu người dùng', hint: 'Lưu, áp dụng và chia sẻ toàn bộ bộ thông số thị giác', items: [
        fxConsoleItem('user-archive-grid', 'Bản lưu người dùng', 'phương án ảnh chụp mã preset áp dụng khôi phục')
      ] },
      { key: 'reset', title: 'Khôi phục & Sắp xếp', hint: 'Khôi phục toàn bộ thông số mặc định', items: [
        fxConsoleItem({ selector: '.fx-actions' }, 'Khôi phục mặc định', 'đặt lại tất cả mặc định')
      ] }
    ]
  },
  {
    key: 'interface',
    groups: [
      { key: 'background', title: 'Phương tiện nền', hint: 'Màu sắc, ảnh bìa, ảnh, video và Wallpaper Engine', open: true, items: [
        fxConsoleItem('bg-color-picker', 'Màu nền', 'màu đơn lấy màu bìa'),
        fxConsoleItem('bg-media-preview', 'Phương tiện nền', 'ảnh bìa ảnh video tải lên cắt xóa', false),
        fxConsoleItem('wallpaper-engine-value', 'Wallpaper Engine', 'thư viện hình nền nhận diện nhập khôi phục nền gốc', false),
        fxConsoleItem('fx-bgopacity', 'Độ mờ nền', 'cường độ nền'),
        fxConsoleItem('fx-bgcropx', 'Cắt trái / phải', 'vị trí ngang nền'),
        fxConsoleItem('fx-bgcropy', 'Cắt trên / dưới', 'vị trí dọc nền'),
        fxConsoleItem('fx-bgzoom', 'Thu phóng cắt', 'phóng to thu nhỏ nền')
      ] },
      { key: 'colors', title: 'Phối màu giao diện', hint: 'Màu nhấn giao diện, màu chủ đạo thị giác và màu biểu tượng', items: [
        fxConsoleItem('ui-accent-picker', 'Màu nhấn giao diện', 'màu chủ đề màu nhấn'),
        fxConsoleItem('visual-tint-picker', 'Màu chủ đạo thị giác', 'màu chính hạt lấy màu bìa'),
        fxConsoleItem('home-accent-picker', 'Màu nền Trang chủ', 'màu trang chủ'),
        fxConsoleItem('home-icon-picker', 'Biểu tượng Trang chủ', 'màu icon trang chủ'),
        fxConsoleItem('visual-icon-picker', 'Biểu tượng thị giác', 'màu icon bảng điều khiển')
      ] },
      { key: 'glass', title: 'Kính mờ & Cột trái', hint: 'Chất liệu kính cửa sổ và độ mượt khi mở thanh playlist', items: [
        fxConsoleItem('fx-windowbgopacity', 'Độ mờ nền cửa sổ', 'độ trong suốt cửa sổ'),
        fxConsoleItem('fx-bgglassopacity', 'Độ mờ kính mờ', 'kính làm mờ nền'),
        fxConsoleItem('fx-glassaberration', 'Sắc sai kính bảng điều khiển', 'tán sắc RGB chất liệu kính'),
        fxConsoleItem('fx-playlistblur', 'Làm mờ cột trái', 'cột playlist độ mờ'),
        fxConsoleItem('fx-playlistdensity', 'Độ che cột trái', 'cột playlist mật độ trong suốt'),
        fxConsoleItem('fx-playlistopen', 'Mở cột trái', 'tốc độ mở giây'),
        fxConsoleItem('fx-playlistclose', 'Thu cột trái', 'tốc độ đóng giây')
      ] }
    ]
  },
  {
    key: 'lyrics',
    groups: [
      { key: 'display', title: 'Hiển thị & Dịch thuật', hint: 'Nguồn lời bài hát, số dòng và bản dịch song ngữ', open: true, items: [
        fxConsoleItem('lyric-source-seg', 'Nguồn lời bài hát', 'lời gốc lời tùy chỉnh', false),
        fxConsoleItem('lyric-display-mode-seg', 'Số dòng lời', '1 dòng 2 dòng 3 dòng đắm chìm tùy chỉnh'),
        fxConsoleItem('fx-lyriccustomlines', 'Số dòng hiển thị', 'tùy chỉnh số dòng lời'),
        fxConsoleItem('lyric-translation-mode-seg', 'Dịch song ngữ', 'bản dịch hiện tại 2 dòng nhiều dòng tắt'),
        fxConsoleItem('fx-lyrictranslationgap', 'Khoảng cách bản dịch', 'khoảng cách dịch'),
        fxConsoleItem('fx-lyrictranslationscale', 'Cỡ chữ bản dịch', 'kích thước dịch'),
        fxConsoleItem('fx-lyrictranslationopacity', 'Độ mờ bản dịch', 'độ trong suốt dịch')
      ] },
      { key: 'colors', title: 'Màu sắc & Ánh sáng', hint: 'Chữ, tô sáng, hào quang và độ rõ trên nền sáng', items: [
        fxConsoleItem('lyric-color-grid', 'Màu lời bài hát', 'màu chữ lấy màu bìa'),
        fxConsoleItem('lyric-color-picker', 'Màu lời tùy chỉnh', 'bảng màu chữ'),
        fxConsoleItem('lyric-highlight-picker', 'Tô sáng hát theo', 'màu tô sáng từng chữ'),
        fxConsoleItem('lyric-glow-picker', 'Màu hào quang lời', 'hào quang quầng sáng màu'),
        fxConsoleItem({ selector: '.lyric-glow-effect-row' }, 'Công tắc hào quang lời', 'hào quang lớp sau theo trống'),
        fxConsoleItem('fx-lyricglow', 'Cường độ hào quang', 'cường độ quầng sáng lời'),
        fxConsoleItem('fx-lyricbgadapt', 'Né sáng nền sáng', 'nền sáng độ đọc tự giảm chói'),
        fxConsoleItem('t-lyricGlow', 'Hào quang lời', 'công tắc hào quang sau'),
        fxConsoleItem('t-lyricGlowBeat', 'Hào quang theo trống', 'hào quang lời theo nhịp'),
        fxConsoleItem('t-lyricGlowParticles', 'Hạt sáng lời', 'hạt sáng đốm sáng lời')
      ] },
      { key: 'type', title: 'Phông chữ & Bố cục', hint: 'Phông chữ, độ đậm, kích thước, vị trí và góc nghiêng', items: [
        fxConsoleItem('lyric-texture-quality-seg', 'Độ nét lời bài hát', 'độ phân giải texture 1x 2x 3x 4x tiêu chuẩn HD siêu nét cực nét máy yếu VRAM phóng to rõ'),
        fxConsoleItem('lyric-font-grid', 'Phông chữ lời', 'Không chân Có chân Serif Gothic Monospace tải phông'),
        fxConsoleItem('fx-lyricspacing', 'Giãn cách chữ', 'khoảng cách chữ'),
        fxConsoleItem('fx-lyriclineheight', 'Giãn cách dòng', 'khoảng cách dòng lời'),
        fxConsoleItem('fx-lyricweight', 'Độ đậm chữ', 'nét dày mảnh'),
        fxConsoleItem('fx-lyricscale', 'Kích thước lời', 'cỡ chữ thu phóng'),
        fxConsoleItem('fx-lyricx', 'Vị trí ngang', 'lời theo chiều ngang'),
        fxConsoleItem('fx-lyricy', 'Vị trí dọc', 'lời theo chiều dọc độ cao'),
        fxConsoleItem('fx-lyricz', 'Độ sâu trước/sau', 'lời gần xa Z'),
        fxConsoleItem('fx-lyrictiltx', 'Xoay lên / xuống', 'ngẩng cúi lời'),
        fxConsoleItem('fx-lyrictilty', 'Xoay trái / phải', 'xoay ngang lời')
      ] },
      { key: 'motion', title: 'Chuyển động lời', hint: 'Cảm giác cuộn, lớp ngữ cảnh trên/dưới và hiệu ứng nhiễu', items: [
        fxConsoleItem('lyric-motion-style-seg', 'Chuyển động lời', 'trôi nổi mượt mà kính tia sáng nhiễu glitch'),
        fxConsoleItem('lyric-glitch-controls', 'Chi tiết nhiễu', 'cường độ nhiễu cắt lớp tán sắc tốc độ kích hoạt rung trống'),
        fxConsoleItem('fx-lyriccontextopacity', 'Độ rõ câu trên/dưới', 'độ mờ ngữ cảnh'),
        fxConsoleItem('fx-lyriccontextspread', 'Khoảng cách câu trên/dưới', 'khoảng cách ngữ cảnh'),
        fxConsoleItem('fx-lyricedgefade', 'Làm mờ viền', 'mờ dần mép lời'),
        fxConsoleItem('fx-lyricmotionsoftness', 'Độ mượt chuyển động', 'cuộn lời mượt mà giảm chấn'),
        fxConsoleItem('t-lyricVerticalFloat', 'Trôi lên xuống lời', 'trôi nổi chiều dọc'),
        fxConsoleItem('t-lyricCameraLock', 'Gắn lời theo camera', 'theo góc máy khóa'),
        fxConsoleItem('t-lyricPauseHold', 'Giữ lời khi tạm dừng', 'tạm dừng không ẩn')
      ] },
      { key: 'desktop', title: 'Lời màn hình nền', hint: 'Bật/tắt lớp desktop, vị trí, độ mờ và tốc độ khung hình', items: [
        fxConsoleItem('t-desktopLyrics', 'Lời màn hình nền', 'lời nổi toàn màn hình'),
        fxConsoleItem('t-desktopLyricsClickThrough', 'Khóa lời màn hình nền', 'xuyên chuột tránh chạm nhầm'),
        fxConsoleItem('t-desktopLyricsCinema', 'Rung điện ảnh lời desktop', 'lời desktop nhịp trống'),
        fxConsoleItem('t-desktopLyricsHighlight', 'Tô sáng theo tiến trình desktop', 'tô sáng từng chữ desktop'),
        fxConsoleItem('fx-desktoplyricssize', 'Cỡ lời màn hình nền', 'cỡ chữ desktop'),
        fxConsoleItem('fx-desktoplyricsopacity', 'Độ mờ lời màn hình nền', 'độ trong suốt lời desktop'),
        fxConsoleItem('fx-desktoplyricsy', 'Độ cao lời màn hình nền', 'vị trí desktop'),
        fxConsoleItem('desktop-lyrics-fps-seg', 'FPS lời màn hình nền', '24 30 60 120 không giới hạn FPS')
      ] }
    ]
  },
  {
    key: 'motion',
    groups: [
      { key: 'base', title: 'Hình ảnh cơ bản', hint: 'Nhịp điệu tổng thể, độ sâu trường ảnh, bìa và camera điện ảnh', open: true, items: [
        fxConsoleItem('fx-intensity', 'Cường độ nhịp', 'phản hồi âm nhạc nhịp điệu'),
        fxConsoleItem('fx-depth', 'Độ sâu trường ảnh', 'nổi khối độ sâu'),
        fxConsoleItem('fx-coverres', 'Độ nét ảnh bìa', 'số lượng hạt độ phân giải'),
        fxConsoleItem('fx-cineshake', 'Camera điện ảnh', 'rung máy cường độ'),
        fxConsoleItem('t-cinema', 'Công tắc camera điện ảnh', 'camera động')
      ] },
      { key: 'particles', title: 'Hạt & Ánh sáng', hint: 'Kích thước hạt, chuyển động, độ xoắn và tỏa sáng', items: [
        fxConsoleItem('t-float', 'Lớp hạt lơ lửng', 'hạt trôi nổi'),
        fxConsoleItem('t-bloom', 'Hào quang hạt', 'quầng sáng hạt'),
        fxConsoleItem('t-edge', 'Viền sáng đường nét', 'ánh sáng viền'),
        fxConsoleItem('t-backgroundStarRiver', 'Dải ngân hà nền', 'bầu trời sao nền hạt'),
        fxConsoleItem('fx-point', 'Kích thước hạt', 'cỡ điểm'),
        fxConsoleItem('fx-speed', 'Tốc độ chuyển động', 'tốc độ hạt'),
        fxConsoleItem('fx-twist', 'Độ xoắn hạt', 'xoay vặn xoắn'),
        fxConsoleItem('fx-color', 'Độ căng màu sắc', 'màu hạt bão hòa'),
        fxConsoleItem('fx-bloom', 'Cường độ tỏa sáng', 'hào quang bloom'),
        fxConsoleItem('fx-scatter', 'Độ phân tán', 'hạt tản ra'),
        fxConsoleItem('fx-bgfade', 'Làm tối nền', 'nén nền độ tối')
      ] },
      { key: 'sonic-terrain', title: 'Địa Hình Âm Vực', hint: 'Hình thái mặt đất, màu sắc và vị trí không gian', items: [
        fxConsoleItem('fx-sonicamp', 'Độ nhấp nhô mặt đất', 'biên độ âm vực'),
        fxConsoleItem('fx-sonicspeed', 'Tốc độ nhấp nhô', 'chuyển động địa hình'),
        fxConsoleItem('fx-sonicdensity', 'Mật độ địa hình', 'mật độ lưới'),
        fxConsoleItem('fx-sonicrange', 'Phạm vi mặt đất', 'kích thước địa hình'),
        fxConsoleItem('fx-soniclower', 'Né lời bài hát', 'hạ thấp địa hình'),
        fxConsoleItem('fx-sonicdepth', 'Độ xa gần mặt đất', 'độ sâu địa hình'),
        fxConsoleItem('fx-sonicautorotate', 'Tự xoay địa hình', 'tốc độ xoay'),
        fxConsoleItem('sonic-ground-base-picker', 'Vùng tối địa hình', 'màu đáy âm vực'),
        fxConsoleItem('sonic-ground-cool-picker', 'Đỉnh sắc lạnh', 'màu lạnh âm vực'),
        fxConsoleItem('sonic-ground-warm-picker', 'Đỉnh sắc ấm', 'màu ấm âm vực'),
        fxConsoleItem('sonic-ground-accent-picker', 'Điểm sáng gợn sóng', 'màu nhấn âm vực'),
        fxConsoleItem('fx-sonicglow', 'Cường độ sáng âm vực', 'hào quang địa hình')
      ] },
      { key: 'sonic-audio', title: 'Phản hồi phổ tần', hint: 'Phát hiện Kick, dải tần số và trọng số từng dải', items: [
        fxConsoleItem('t-sonicAudioMonitorEnabled', 'Phổ tần thời gian thực', 'phân tích âm thanh công tắc phổ'),
        fxConsoleItem('t-sonicAudioAutoTrack', 'Kick tự động', 'tự động bám nhịp trống'),
        fxConsoleItem('sonic-audio-monitor-toggle', 'Bảng phổ tần', 'bộ theo dõi âm thanh'),
        fxConsoleItem('fx-sonicaudiosensitivity', 'Độ nhạy Kick', 'độ nhạy trống'),
        fxConsoleItem('fx-sonicaudiobandstart', 'Điểm đầu dải', 'điểm đầu phổ tần'),
        fxConsoleItem('fx-sonicaudiobandend', 'Điểm cuối dải', 'điểm cuối phổ tần'),
        fxConsoleItem('fx-sonicaudiothreshold', 'Ngưỡng kích hoạt', 'ngưỡng phổ tần'),
        fxConsoleItem('fx-sonicaudiopulse', 'Lực kích hoạt', 'xung phổ tần'),
        fxConsoleItem('fx-sonicsubbass', 'Siêu trầm trung tâm', 'Sub Bass'),
        fxConsoleItem('fx-sonicbass', 'Độ nặng âm trầm', 'Bass'),
        fxConsoleItem('fx-soniclowmid', 'Sóng trôi chậm', 'Low Mid'),
        fxConsoleItem('fx-sonicmid', 'Luồng định hướng', 'Mid'),
        fxConsoleItem('fx-sonichighmid', 'Đỉnh nhọn', 'High Mid'),
        fxConsoleItem('fx-sonicpresence', 'Kích hoạt lóe sáng', 'Presence'),
        fxConsoleItem('fx-sonicbrilliance', 'Viền lấp lánh nhẹ', 'Brilliance'),
        fxConsoleItem('fx-sonicair', 'Hạt không khí', 'Air tần số cao')
      ] },
      { key: 'sonic-blocks', title: 'Khối Âm Vực', hint: 'Số lượng, kích thước và tốc độ khối lơ lửng', items: [
        fxConsoleItem('t-sonicGroundFloatingEnabled', 'Khối lơ lửng', 'công tắc khối âm vực'),
        fxConsoleItem('fx-sonicfloatcount', 'Số lượng khối', 'số lượng lơ lửng'),
        fxConsoleItem('fx-sonicfloatintensity', 'Cường độ khối', 'cường độ lơ lửng'),
        fxConsoleItem('fx-sonicfloatmin', 'Cỡ khối tối thiểu', 'kích thước nhỏ nhất'),
        fxConsoleItem('fx-sonicfloatmax', 'Cỡ khối tối đa', 'kích thước lớn nhất'),
        fxConsoleItem('fx-sonicfloatspeed', 'Tốc độ khối', 'tốc độ lơ lửng')
      ] },
      { key: 'sonic-we', title: 'Địa Hình Âm Vực · WE', hint: 'Phản hồi và phối màu địa hình phái sinh Wallpaper Engine', items: [
        fxConsoleItem('fx-sonicwegain', 'Nén tín hiệu vào', 'WE độ lợi đầu vào'),
        fxConsoleItem('fx-sonicweaudio', 'Phản hồi âm thanh', 'WE cường độ âm thanh'),
        fxConsoleItem('fx-sonicwerange', 'Phạm vi phản hồi', 'WE phạm vi'),
        fxConsoleItem('fx-sonicwepeak', 'Điểm sáng trung tâm', 'WE đỉnh'),
        fxConsoleItem('sonic-workshop-cover-picker', 'Màu chủ đề WE', 'chủ đề lấy màu bìa'),
        fxConsoleItem('sonic-workshop-base-picker', 'Màu nền địa hình', 'WE màu đáy'),
        fxConsoleItem('sonic-workshop-warm-picker', 'Khối sắc ấm', 'WE màu ấm'),
        fxConsoleItem('sonic-workshop-cool-picker', 'Ánh sáng tầng trên', 'WE màu lạnh'),
        fxConsoleItem('sonic-workshop-ripple-picker', 'Vùng sáng gợn sóng', 'WE gợn sóng'),
        fxConsoleItem('sonic-workshop-peak-picker', 'Điểm sáng đỉnh', 'WE điểm sáng'),
        fxConsoleItem('sonic-workshop-theme-seg', 'Chủ đề WE', 'San hô Biển sâu Xanh băng Xanh ngọc Tối giản')
      ] }
    ]
  },
  {
    key: 'shelf',
    groups: [
      { key: 'display', title: 'Cách hiển thị', hint: 'Chế độ, góc máy, trạng thái thường trú và nguồn nội dung', open: true, items: [
        fxConsoleItem('shelf-seg', 'Kệ playlist 3D', 'tắt thanh bên sân khấu'),
        fxConsoleItem('shelf-camera-seg', 'Camera kệ 3D', 'camera động camera tĩnh'),
        fxConsoleItem('shelf-presence-seg', 'Hiển thị kệ 3D', 'tự động ẩn luôn hiển thị'),
        fxConsoleItem('t-shelfShowPodcasts', 'Hiện playlist podcast', '3D podcast'),
        fxConsoleItem('t-shelfMergeCollections', 'Gộp playlist yêu thích', 'playlist của tôi yêu thích cuộn liên tục')
      ] },
      { key: 'look', title: 'Giao diện & Vị trí', hint: 'Màu sắc, kích thước, vị trí và độ mờ kệ playlist', items: [
        fxConsoleItem('shelf-accent-picker', 'Màu kệ playlist', 'màu nhấn 3D'),
        fxConsoleItem('fx-shelfsize', 'Kích thước kệ 3D', 'thu phóng 3D'),
        fxConsoleItem('fx-shelfx', 'Vị trí ngang', 'kệ ngang'),
        fxConsoleItem('fx-shelfy', 'Vị trí dọc', 'kệ dọc'),
        fxConsoleItem('fx-shelfz', 'Độ sâu trước/sau', 'kệ gần xa'),
        fxConsoleItem('fx-shelfangle', 'Góc nghiêng bên', 'xoay kệ'),
        fxConsoleItem('fx-shelfopacity', 'Độ mờ tổng thể', 'độ trong suốt kệ'),
        fxConsoleItem('fx-shelfbgalpha', 'Độ mờ nền thẻ', 'nền kệ')
      ] },
      { key: 'detail-position', title: 'Vị trí trang chi tiết', hint: 'Vị trí, tỷ lệ, góc độ và giãn dòng trang chi tiết', items: [
        fxConsoleItem('fx-shelfdetailx', 'Chi tiết ngang', 'trang chi tiết ngang'),
        fxConsoleItem('fx-shelfdetaily', 'Chi tiết dọc', 'trang chi tiết dọc'),
        fxConsoleItem('fx-shelfdetailz', 'Chi tiết sâu', 'trang chi tiết độ sâu'),
        fxConsoleItem('fx-shelfdetailscale', 'Kích thước chi tiết', 'thu phóng trang chi tiết'),
        fxConsoleItem('fx-shelfdetailanglex', 'Góc ngẩng chi tiết', 'góc lên xuống trang chi tiết'),
        fxConsoleItem('fx-shelfdetailangley', 'Xoay ngang chi tiết', 'góc trái phải trang chi tiết'),
        fxConsoleItem('fx-shelfdetailrowgap', 'Giãn dòng chi tiết', 'khoảng cách dòng bài hát')
      ] },
      { key: 'detail-motion', title: 'Hiệu ứng trang chi tiết', hint: 'Cảm giác mở rộng, đóng lại và hiệu ứng vào dòng bài hát', items: [
        fxConsoleItem('fx-shelfdetailopen', 'Giây mở rộng', 'tốc độ mở chi tiết'),
        fxConsoleItem('fx-shelfdetailclose', 'Giây đóng lại', 'tốc độ đóng chi tiết'),
        fxConsoleItem('fx-shelfdetailrowtime', 'Giây dòng vào', 'hiệu ứng dòng bài hát'),
        fxConsoleItem('fx-shelfdetailintro', 'Dịch chuyển khi mở', 'dịch chuyển vào chi tiết'),
        fxConsoleItem('fx-shelfdetailparallax', 'Thị sai khi rê chuột', 'thị sai chi tiết')
      ] },
      { key: 'summon', title: 'Hiệu ứng gọi kệ 3D', hint: 'Tốc độ gọi ra, thu lại và camera của toàn bộ kệ playlist', items: [
        fxConsoleItem('fx-shelfsummonopen', 'Giây gọi lên', 'tốc độ mở kệ'),
        fxConsoleItem('fx-shelfsummonclose', 'Giây thu lại', 'tốc độ đóng kệ'),
        fxConsoleItem('fx-shelfsummonslide', 'Dịch chuyển gọi lên', 'trượt vào kệ'),
        fxConsoleItem('fx-shelfsummonstagger', 'Độ lệch tầng thẻ', 'độ trễ thẻ'),
        fxConsoleItem('fx-shelfsummonscale', 'Thu phóng gọi lên', 'thu phóng thẻ'),
        fxConsoleItem('fx-shelfsummonparallax', 'Thị sai gọi lên', 'thị sai thẻ'),
        fxConsoleItem('fx-shelfcamenter', 'Tốc độ camera vào', 'camera kệ vào'),
        fxConsoleItem('fx-shelfcamexit', 'Tốc độ camera rời', 'camera kệ ra')
      ] },
      { key: 'camera', title: 'Tương tác camera', hint: 'Công tắc chạm cử chỉ qua camera', items: [
        fxConsoleItem('cam-seg', 'Tương tác camera', 'tắt cử chỉ chạm'),
        fxConsoleItem('gesture-settings-card', 'Cử chỉ phát nhạc', 'phát tạm dừng bài trước bài tiếp âm lượng thích lời bài hát vệt sáng tay độ nhạy')
      ] }
    ]
  },
  {
    key: 'system',
    groups: [
      { key: 'graphics', title: 'Chế độ 2D / 3D & Hiệu năng', hint: 'Chuyển nhanh 2D Siêu nhẹ, mức đồ họa 3D và giới hạn FPS', open: true, items: [
        fxConsoleItem('ultra-lite-mode-seg', 'Chế độ hiển thị', '2D 3D siêu nhẹ ultra lite webgl tắt 3D giảm GPU giảm RAM', true, { desc: '2D Siêu nhẹ tắt WebGL 3D để giảm tối đa RAM & GPU' }),
        fxConsoleItem('performance-quality-seg', 'Mức đồ họa 3D', 'thấp trung bình cao siêu cao chất lượng kết xuất', true, { desc: 'Độ nét hạt, độ phân giải WebGL & kính khúc xạ' }),
        fxConsoleItem('foreground-fps-seg', 'Giới hạn FPS', 'FPS theo màn hình đồng bộ dọc VSync tần số quét cao tiết kiệm 45 60 75 90 120', true, { desc: 'Chọn 60 FPS để mát máy & giảm tải GPU' }),
        fxConsoleItem('performance-background-seg', 'Khi thu nhỏ / chạy nền', 'tối ưu tự động duy trì chạy dừng giải phóng', true, { desc: 'Tự dừng 3D giúp tiết kiệm RAM & pin' }),
        fxConsoleItem('t-liveBackgroundKeep', 'Giữ 3D khi livestream', 'thu nhỏ vẫn kết xuất'),
        fxConsoleItem('t-lyricLiveViewportFit', 'Khung biên lời thời gian thực', 'từng khung hình chiếu lời dài lề màn hình hiệu năng'),
        fxConsoleItem('t-lyricContextHighQuality', 'Texture HD câu trên/dưới', 'lời HD nạp trước GPU VRAM'),
        fxConsoleItem('t-lyricBackdropAdapt', 'Né sáng nền toàn cục', 'lời nền sáng độ đọc động'),
        fxConsoleItem('t-coverBackdropAdapt', 'Né sáng hạt bìa', 'hạt nền sáng GPU shader')
      ] },
      { key: 'memory', title: 'RAM & Tối ưu bộ nhớ', hint: 'Theo dõi RAM thực tế và giải phóng nhanh bộ nhớ WebView2', open: true, items: [
        fxConsoleItem('memory-dashboard-card', 'Trạng thái RAM & Tối ưu nhanh', 'RAM bộ nhớ WebView2 Mem Reduct tối ưu nén trình phát', false, { showLabel: false }),
        fxConsoleItem('t-memoryAutoTrimApp', 'Tự động nén trình phát', 'bộ nhớ nén WebView2'),
        fxConsoleItem('t-memoryAutoTrimOnBackground', 'Nén khi xuống nền', 'thu nhỏ bộ nhớ'),
        fxConsoleItem('memory-advanced-details', 'Tùy chỉnh Mem Reduct nâng cao', 'Mem Reduct working set modified standby ngưỡng RAM chu kỳ dọn quyền quản trị UAC', false, { showLabel: false })
      ] },
      { key: 'general', title: 'Cài đặt chung & Khởi động', hint: 'Ngôn ngữ, hành vi đóng cửa sổ, tự phát và phím tắt', open: true, items: [
        fxConsoleItem('fx-lang-row', 'Ngôn ngữ giao diện', 'language i18n auto english tiếng việt nhật hàn trung tây ban nha', false, { showLabel: false }),
        fxConsoleItem('close-behavior-seg', 'Khi nhấn nút đóng (×)', 'thoát hẳn khay hệ thống nền', true, { desc: 'Thoát hẳn hoặc chạy ẩn dưới khay hệ thống' }),
        fxConsoleItem('t-startupAutoplay', 'Tự động phát khi mở', 'mở phần mềm phát tiếp'),
        fxConsoleItem('t-startupFastSkip', 'Bỏ qua màn hình chờ', 'khởi động nhanh'),
        fxConsoleItem('startup-resume-mode-seg', 'Khi mở lại ứng dụng', 'theo tiến độ cũ phát lại từ đầu', true, { desc: 'Tiếp tục đoạn đang nghe hay phát lại từ đầu' }),
        fxConsoleItem('fx-hotkeys-row', 'Phím tắt điều khiển', 'phím tắt hotkey toàn cục bàn phím', false, { showLabel: false })
      ] },
      { key: 'output', title: 'Đầu ra âm thanh', hint: 'Thiết bị xuất âm thanh và bảng định tuyến', items: [
        fxConsoleItem('audio-output-panel', 'Thiết bị xuất âm thanh', 'card âm thanh tai nghe loa định tuyến', false, { showLabel: false })
      ] },
      { key: 'cache', title: 'Bộ nhớ đệm & Lưu trữ', hint: 'Thư mục bộ đệm thống nhất, dung lượng và các đường dẫn', items: [
        fxConsoleItem('cache-storage-panel', 'Bộ đệm cục bộ', 'đường dẫn bộ đệm thư mục bộ đệm dung lượng lời bìa âm thanh cập nhật', false, { showLabel: false })
      ] },
      { key: 'experimental', title: 'Tính năng thử nghiệm', hint: 'Các tính năng chưa mở rộng hoặc cần dùng thận trọng', items: [
        fxConsoleItem('t-wallpaperMode', 'Chế độ toàn màn hình nền desktop', 'Mineradio đầy đủ vào lớp desktop Ctrl Shift M chuyển lớp thao tác hiệu lực trong phiên này', false)
      ] }
    ]
  }
];

var fxConsoleRegistry = [];
var fxConsoleGroups = {};

function fxConsoleResolveBlock(ref) {
  var el = null;
  if (typeof ref === 'string') el = document.getElementById(ref);
  else if (ref && ref.element) el = ref.element;
  else if (ref && ref.selector) el = document.querySelector('#fx-panel ' + ref.selector) || document.querySelector(ref.selector);
  if (!el) return null;
  var selector = '.fx-slider,.lyric-color-row,.lyric-color-grid,.fx-seg,.preset-grid,.user-archive-grid,.fx-font-grid,.fx-toggle,.lyric-glitch-controls,.lyric-glow-effect-row,.sonic-audio-monitor,.audio-output-section,.cache-storage-panel,.memory-dashboard-card,.memory-status-chip,.memory-status-sub,.memory-action-row,.fx-sub-details,.fx-lang-row,.fx-hotkeys-row,.fx-actions';
  if (el.matches && el.matches(selector)) return el;
  return el.closest ? (el.closest(selector) || el) : el;
}

function fxConsoleMakeToolbar(panel) {
  var toolbar = document.createElement('div');
  toolbar.className = 'fx-console-toolbar';
  toolbar.id = 'fx-console-toolbar';
  toolbar.innerHTML =
    '<div class="fx-console-search-row" role="search">' +
    '<span class="fx-console-search-icon" aria-hidden="true">⌕</span>' +
    '<input id="fx-console-search" class="fx-console-search" type="search" autocomplete="off" spellcheck="false" aria-label="Tìm tính năng bảng điều khiển thị giác" aria-controls="fx-console-search-results" aria-expanded="false" placeholder="Tìm tính năng, vd: hạt, bộ đệm, lời">' +
    '<button id="fx-console-undo" class="fx-console-tool-btn" type="button" disabled aria-label="Hoàn tác bước trước" title="Hoàn tác bước trước">↶<span>Hoàn tác</span></button>' +
    '<button id="fx-console-history-toggle" class="fx-console-tool-btn" type="button" aria-label="Thao tác gần đây" aria-controls="fx-console-history" aria-haspopup="true" aria-expanded="false" title="Thao tác gần đây">◷<span>Lịch sử</span></button>' +
    '</div>' +
    '<div id="fx-console-search-results" class="fx-console-popover fx-console-search-results" hidden></div>' +
    '<div id="fx-panel-tabs" class="fx-panel-tabs" role="tablist" aria-label="Danh mục bảng điều khiển thị giác"></div>' +
    '<div id="fx-console-history" class="fx-console-popover fx-console-history-popover" hidden></div>';
  var tabs = toolbar.querySelector('#fx-panel-tabs');
  FX_CONSOLE_TABS.forEach(function (meta) {
    var btn = document.createElement('button');
    btn.type = 'button';
    btn.id = 'fx-console-tab-' + meta.key;
    btn.setAttribute('role', 'tab');
    btn.setAttribute('data-fx-tab', meta.key);
    btn.setAttribute('aria-controls', 'fx-console-page-' + meta.key);
    btn.setAttribute('aria-selected', 'false');
    btn.setAttribute('tabindex', '-1');
    btn.textContent = meta.label;
    tabs.appendChild(btn);
  });
  panel.appendChild(toolbar);
  return toolbar;
}

function fxConsoleMakeGroup(page, tabMeta, groupMeta) {
  var fold = document.createElement('section');
  fold.className = 'fx-fold fx-console-group' + (groupMeta.open ? ' open' : '');
  fold.setAttribute('data-fx-console-group', groupMeta.key);
  fold.setAttribute('data-fx-console-tab', tabMeta.key);
  var groupId = 'fx-console-' + tabMeta.key + '-' + groupMeta.key;
  var head = document.createElement('button');
  head.type = 'button';
  head.id = groupId + '-head';
  head.className = 'fx-fold-head fx-console-group-head';
  head.setAttribute('aria-expanded', groupMeta.open ? 'true' : 'false');
  head.setAttribute('aria-controls', groupId + '-body');
  var title = document.createElement('span');
  title.className = 'fx-fold-title';
  var strong = document.createElement('strong');
  strong.textContent = groupMeta.title;
  var small = document.createElement('small');
  small.textContent = groupMeta.hint || '';
  title.appendChild(strong);
  title.appendChild(small);
  var arrow = document.createElement('span');
  arrow.className = 'arrow';
  arrow.textContent = '▶';
  head.appendChild(title);
  head.appendChild(arrow);
  var body = document.createElement('div');
  body.id = groupId + '-body';
  body.className = 'fx-fold-body fx-console-group-body';
  fold.setAttribute('aria-labelledby', head.id);
  head.addEventListener('click', function () {
    var open = !fold.classList.contains('open');
    fold.classList.toggle('open', open);
    head.setAttribute('aria-expanded', open ? 'true' : 'false');
    if (typeof repositionFxFloatingPanels === 'function') repositionFxFloatingPanels();
  });
  fold.appendChild(head);
  fold.appendChild(body);
  page.appendChild(fold);
  fxConsoleGroups[tabMeta.key + ':' + groupMeta.key] = fold;
  return body;
}

function fxConsoleShouldRenderHeading(node, item) {
  if (!node || !item || !item.title) return false;
  if (item.showLabel === false) return false;
  if (item.showLabel === true) return true;
  if (node.classList && (node.classList.contains('fx-seg') || node.classList.contains('fx-font-grid') || node.classList.contains('lyric-color-grid'))) {
    return true;
  }
  return false;
}

function fxConsoleAppendItem(body, tabMeta, groupMeta, item, state) {
  var node = fxConsoleResolveBlock(item.ref);
  if (!node) {
    console.warn('[FxConsole] control missing:', item.title, item.ref);
    return;
  }
  var existing = null;
  for (var i = 0; i < fxConsoleRegistry.length; i++) {
    if (fxConsoleRegistry[i].element === node) { existing = fxConsoleRegistry[i]; break; }
  }
  if (existing) {
    existing.aliases += ' ' + item.aliases;
    return;
  }
  if (node.classList.contains('fx-toggle')) {
    if (!state.toggleGrid) {
      state.toggleGrid = document.createElement('div');
      state.toggleGrid.className = 'fx-toggle-grid fx-console-toggle-grid';
      body.appendChild(state.toggleGrid);
    }
    state.toggleGrid.appendChild(node);
  } else {
    state.toggleGrid = null;
    if (fxConsoleShouldRenderHeading(node, item)) {
      var heading = document.createElement('div');
      heading.className = 'fx-control-heading';
      if (node.id) heading.setAttribute('data-fx-heading-for', node.id);
      if (node.classList && node.classList.contains('fx-sonic-hidden')) heading.classList.add('fx-sonic-hidden');
      var titleSpan = document.createElement('span');
      titleSpan.textContent = item.title;
      heading.appendChild(titleSpan);
      if (item.desc) {
        var descEl = document.createElement('small');
        descEl.textContent = item.desc;
        heading.appendChild(descEl);
      }
      body.appendChild(heading);
    }
    body.appendChild(node);
  }
  var entry = {
    id: 'fx-console-entry-' + (fxConsoleRegistry.length + 1),
    title: item.title,
    aliases: item.aliases || '',
    tab: tabMeta.key,
    tabLabel: tabMeta.label,
    group: groupMeta.key,
    groupLabel: groupMeta.title,
    history: item.history !== false,
    element: node
  };
  node.setAttribute('data-fx-console-entry', entry.id);
  node.setAttribute('data-fx-console-tab', entry.tab);
  node.setAttribute('data-fx-console-group', entry.group);
  node.setAttribute('data-fx-console-title', entry.title);
  node.setAttribute('data-fx-console-history', entry.history ? 'on' : 'off');
  fxConsoleRegistry.push(entry);
}

function fxConsoleFindUnclassifiedControls(roots) {
  var blockSelector = '.fx-slider,.lyric-color-row,.lyric-color-grid,.fx-seg,.preset-grid,.user-archive-grid,.fx-font-grid,.fx-toggle,.lyric-glitch-controls,.lyric-glow-effect-row,.sonic-audio-monitor,.audio-output-section,.cache-storage-panel,.memory-dashboard-card,.memory-status-chip,.memory-status-sub,.memory-action-row,.fx-sub-details,.fx-lang-row,.fx-hotkeys-row,.fx-actions';
  var blocks = [];
  roots.forEach(function (root) {
    if (!root || !root.isConnected) return;
    if (root.matches && root.matches('input:not([type="hidden"]),select,textarea,button') && !root.closest('[data-fx-console-entry],.fx-console-toolbar,.fx-fold-head,.fx-advanced-head')) {
      blocks.push(root);
    }
    root.querySelectorAll('input:not([type="hidden"]),select,textarea,button').forEach(function (control) {
      if (control.closest('.fx-console-toolbar') || control.closest('[data-fx-console-entry]')) return;
      if (control.closest('.fx-fold-head,.fx-advanced-head')) return;
      var block = control.matches && control.matches(blockSelector) ? control : (control.closest ? control.closest(blockSelector) : null);
      if (!block) block = control;
      if (blocks.indexOf(block) < 0) blocks.push(block);
    });
  });
  return blocks;
}

function organizeFxConsoleWorkspace() {
  var panel = document.getElementById('fx-panel');
  if (!panel) return;
  if (panel._fxConsoleWorkspaceOrganized) {
    setFxPanelTab(fxPanelTab);
    return;
  }
  var head = panel.querySelector('.fx-head');
  var oldRoots = Array.prototype.slice.call(panel.children).filter(function (node) { return node !== head; });
  fxConsoleRegistry = [];
  fxConsoleGroups = {};
  var oldTabs = document.getElementById('fx-panel-tabs');
  if (oldTabs && oldTabs.parentNode) oldTabs.parentNode.removeChild(oldTabs);
  var toolbar = fxConsoleMakeToolbar(panel);
  var pages = {};
  FX_CONSOLE_TABS.forEach(function (meta) {
    var page = document.createElement('div');
    page.id = 'fx-console-page-' + meta.key;
    page.className = 'fx-tab-page';
    page.setAttribute('data-fx-page', meta.key);
    page.setAttribute('role', 'tabpanel');
    page.setAttribute('aria-labelledby', 'fx-console-tab-' + meta.key);
    page.setAttribute('aria-hidden', 'true');
    panel.appendChild(page);
    pages[meta.key] = page;
  });
  FX_CONSOLE_LAYOUT.forEach(function (tabLayout) {
    var tabMeta = null;
    FX_CONSOLE_TABS.some(function (meta) {
      if (meta.key === tabLayout.key) { tabMeta = meta; return true; }
      return false;
    });
    if (!tabMeta || !pages[tabMeta.key]) return;
    tabLayout.groups.forEach(function (groupMeta) {
      var body = fxConsoleMakeGroup(pages[tabMeta.key], tabMeta, groupMeta);
      var state = { toggleGrid: null };
      groupMeta.items.forEach(function (item) {
        fxConsoleAppendItem(body, tabMeta, groupMeta, item, state);
      });
    });
  });
  var residual = fxConsoleFindUnclassifiedControls(oldRoots);
  if (residual.length) {
    var fallbackMeta = { key: 'other', title: 'Cài đặt khác', hint: 'Các mục tương thích chưa được phân nhóm rõ ràng' };
    var fallbackBody = fxConsoleMakeGroup(pages.system, { key: 'system', label: 'Hệ thống' }, fallbackMeta);
    residual.forEach(function (node, index) {
      fxConsoleAppendItem(fallbackBody, { key: 'system', label: 'Hệ thống' }, fallbackMeta, {
        ref: { element: node },
        title: String(node.textContent || 'Cài đặt tương thích').trim().slice(0, 40) || 'Cài đặt tương thích',
        aliases: 'khác tương thích',
        history: true
      }, { toggleGrid: null });
    });
    console.warn('[FxConsole] residual controls:', residual.length);
  }
  oldRoots.forEach(function (node) {
    if (node && node.isConnected && node.parentNode === panel && node !== toolbar && !node.classList.contains('fx-tab-page')) node.remove();
  });
  toolbar.querySelector('#fx-panel-tabs').addEventListener('click', function (e) {
    var btn = e.target && e.target.closest ? e.target.closest('[data-fx-tab]') : null;
    if (!btn) return;
    setFxPanelTab(btn.getAttribute('data-fx-tab'));
    if (typeof closeFxConsolePopovers === 'function') closeFxConsolePopovers();
  });
  toolbar.querySelector('#fx-panel-tabs').addEventListener('keydown', function (e) {
    if (!/^(ArrowLeft|ArrowRight|Home|End)$/.test(e.key)) return;
    var buttons = Array.prototype.slice.call(toolbar.querySelectorAll('[data-fx-tab]'));
    var current = buttons.indexOf(document.activeElement);
    if (current < 0) return;
    e.preventDefault();
    var next = e.key === 'Home' ? 0 : (e.key === 'End' ? buttons.length - 1 : (current + (e.key === 'ArrowRight' ? 1 : -1) + buttons.length) % buttons.length);
    buttons[next].focus();
    setFxPanelTab(buttons[next].getAttribute('data-fx-tab'));
  });
  panel._fxConsoleWorkspaceOrganized = true;
  panel.setAttribute('data-console-layout', 'task-first-v2');
  setFxPanelTab(fxPanelTab);
}

function fxConsoleEntryForElement(element) {
  var node = element && element.closest ? element.closest('[data-fx-console-entry]') : null;
  if (!node) return null;
  var id = node.getAttribute('data-fx-console-entry');
  for (var i = 0; i < fxConsoleRegistry.length; i++) {
    if (fxConsoleRegistry[i].id === id) return fxConsoleRegistry[i];
  }
  return null;
}

function fxConsoleNormalizeSearch(value) {
  return String(value || '').toLowerCase().replace(/[\s\-_./]+/g, '');
}

function fxConsoleCurrentValue(entry) {
  if (!entry || !entry.element) return '';
  var el = entry.element;
  var range = el.matches && el.matches('input[type="range"]') ? el : el.querySelector && el.querySelector('input[type="range"]');
  if (range) {
    var output = range.parentElement && range.parentElement.querySelector('output');
    return output && output.textContent ? output.textContent : range.value;
  }
  var color = el.matches && el.matches('input[type="color"]') ? el : el.querySelector && el.querySelector('input[type="color"]');
  if (color) return String(color.value || '').toUpperCase();
  if (el.classList && el.classList.contains('fx-toggle')) return el.classList.contains('on') ? 'Đang bật' : 'Đang tắt';
  var active = el.querySelector && el.querySelector('.active');
  if (active && active.textContent) return active.textContent.trim();
  return '';
}

function closeFxConsolePopovers() {
  var results = document.getElementById('fx-console-search-results');
  var history = document.getElementById('fx-console-history');
  var historyBtn = document.getElementById('fx-console-history-toggle');
  var search = document.getElementById('fx-console-search');
  if (results) results.hidden = true;
  if (history) history.hidden = true;
  if (historyBtn) historyBtn.setAttribute('aria-expanded', 'false');
  if (search) search.setAttribute('aria-expanded', 'false');
}

var fxConsoleSearchHitDelayTimer = 0;
var fxConsoleSearchHitClearTimer = 0;
function fxConsoleFocusEntry(entry) {
  if (!entry || !entry.element) return;
  setFxPanelTab(entry.tab);
  var group = fxConsoleGroups[entry.tab + ':' + entry.group];
  if (group) {
    group.classList.add('open');
    var head = group.querySelector('.fx-console-group-head');
    if (head) head.setAttribute('aria-expanded', 'true');
  }
  closeFxConsolePopovers();
  requestAnimationFrame(function () {
    var reduceMotion = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    entry.element.scrollIntoView({ block: 'center', behavior: reduceMotion ? 'auto' : 'smooth' });
    var focusTarget = entry.element.matches && entry.element.matches('input,button,select,textarea,[tabindex]')
      ? entry.element
      : (entry.element.querySelector && entry.element.querySelector('input:not([type="hidden"]),button,select,textarea,[tabindex]'));
    if (!focusTarget && group) focusTarget = group.querySelector('.fx-console-group-head');
    if (focusTarget && focusTarget.focus) focusTarget.focus({ preventScroll: true });
    if (fxConsoleSearchHitDelayTimer) clearTimeout(fxConsoleSearchHitDelayTimer);
    if (fxConsoleSearchHitClearTimer) clearTimeout(fxConsoleSearchHitClearTimer);
    document.querySelectorAll('#fx-panel .fx-search-hit').forEach(function (node) { node.classList.remove('fx-search-hit'); });
    fxConsoleSearchHitDelayTimer = setTimeout(function () {
      fxConsoleSearchHitDelayTimer = 0;
      if (!entry.element || !entry.element.isConnected) return;
      entry.element.classList.remove('fx-search-hit');
      void entry.element.offsetWidth;
      entry.element.classList.add('fx-search-hit');
      fxConsoleSearchHitClearTimer = setTimeout(function () {
        fxConsoleSearchHitClearTimer = 0;
        if (entry.element) entry.element.classList.remove('fx-search-hit');
      }, reduceMotion ? 1100 : 1650);
    }, reduceMotion ? 0 : 220);
  });
}

function renderFxConsoleSearchResults(query) {
  var results = document.getElementById('fx-console-search-results');
  var history = document.getElementById('fx-console-history');
  var historyBtn = document.getElementById('fx-console-history-toggle');
  var search = document.getElementById('fx-console-search');
  if (!results) return;
  var needle = fxConsoleNormalizeSearch(query);
  results.innerHTML = '';
  if (!needle) {
    results.hidden = true;
    if (search) search.setAttribute('aria-expanded', 'false');
    return;
  }
  if (history) history.hidden = true;
  if (historyBtn) historyBtn.setAttribute('aria-expanded', 'false');
  var matches = fxConsoleRegistry.filter(function (entry) {
    var text = [entry.title, entry.aliases, entry.tabLabel, entry.groupLabel, entry.element && entry.element.textContent].join(' ');
    return fxConsoleNormalizeSearch(text).indexOf(needle) >= 0;
  }).slice(0, 18);
  if (!matches.length) {
    var empty = document.createElement('div');
    empty.className = 'fx-console-empty';
    empty.textContent = 'Không tìm thấy "' + String(query || '').trim().slice(0, 30) + '"';
    results.appendChild(empty);
  } else {
    matches.forEach(function (entry) {
      var btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'fx-console-search-result';
      var main = document.createElement('span');
      main.className = 'fx-console-result-main';
      var title = document.createElement('strong');
      title.textContent = entry.title;
      var crumb = document.createElement('small');
      crumb.className = 'fx-console-breadcrumb';
      crumb.textContent = entry.tabLabel + ' › ' + entry.groupLabel;
      main.appendChild(title);
      main.appendChild(crumb);
      var value = document.createElement('b');
      value.textContent = fxConsoleCurrentValue(entry);
      btn.appendChild(main);
      btn.appendChild(value);
      btn.addEventListener('click', function () { fxConsoleFocusEntry(entry); });
      results.appendChild(btn);
    });
  }
  results.hidden = false;
  if (search) search.setAttribute('aria-expanded', 'true');
}

var fxConsoleHistory = [];
var fxConsoleHistoryTxn = null;
var fxConsoleHistoryApplying = false;
var FX_CONSOLE_HISTORY_LIMIT = 40;

function captureFxConsoleState() {
  var snapshot = null;
  if (typeof captureFxArchiveSnapshot === 'function') snapshot = captureFxArchiveSnapshot();
  if (!snapshot) {
    var raw = { visualPresetSchema: typeof VISUAL_PRESET_SCHEMA !== 'undefined' ? VISUAL_PRESET_SCHEMA : 2 };
    Object.keys(fx || {}).forEach(function (key) { raw[key] = fx[key]; });
    snapshot = typeof normalizeFxArchiveSnapshot === 'function' ? normalizeFxArchiveSnapshot(raw) : Object.assign({}, raw);
  }
  return {
    fx: snapshot || {},
    closeBehavior: typeof closeBehaviorPreference !== 'undefined' ? closeBehaviorPreference : null,
    startupResumeMode: typeof startupResumeModePreference !== 'undefined' ? startupResumeModePreference : null,
    startupAutoplay: typeof startupAutoplayPreference !== 'undefined' ? !!startupAutoplayPreference : null,
    startupFastSkip: typeof startupFastSkipPreference !== 'undefined' ? !!startupFastSkipPreference : null
  };
}

var FX_CONSOLE_PREF_KEYS = ['closeBehavior', 'startupResumeMode', 'startupAutoplay', 'startupFastSkip'];
var FX_CONSOLE_EXCLUDED_FX_KEYS = { backgroundAlbumCover: true };

function fxConsoleValueEqual(a, b) {
  return JSON.stringify(a) === JSON.stringify(b);
}

function fxConsoleChangedKeys(before, after) {
  var changed = { fx: [], prefs: [] };
  var keys = {};
  Object.keys(before && before.fx || {}).forEach(function (key) { keys[key] = true; });
  Object.keys(after && after.fx || {}).forEach(function (key) { keys[key] = true; });
  Object.keys(keys).forEach(function (key) {
    if (!FX_CONSOLE_EXCLUDED_FX_KEYS[key] && !fxConsoleValueEqual(before.fx[key], after.fx[key])) changed.fx.push(key);
  });
  FX_CONSOLE_PREF_KEYS.forEach(function (key) {
    if (!fxConsoleValueEqual(before && before[key], after && after[key])) changed.prefs.push(key);
  });
  return changed;
}

function fxConsoleChangesEmpty(changes) {
  return !changes || (!changes.fx.length && !changes.prefs.length);
}

function fxConsoleStateEqual(a, b) {
  if (!a || !b) return false;
  return fxConsoleChangesEmpty(fxConsoleChangedKeys(a, b));
}

function fxConsoleFormatHistoryValue(value) {
  if (value === true) return 'Bật';
  if (value === false) return 'Tắt';
  if (typeof value === 'number') return Math.abs(value - Math.round(value)) < 0.0001 ? String(Math.round(value)) : String(Math.round(value * 100) / 100);
  if (value == null) return 'Không';
  return String(value);
}

function fxConsoleHistoryDetail(before, after, changes) {
  var changed = [];
  changes = changes || fxConsoleChangedKeys(before, after);
  changes.fx.forEach(function (key) {
    changed.push([before.fx[key], after.fx[key]]);
  });
  changes.prefs.forEach(function (key) {
    changed.push([before[key], after[key]]);
  });
  if (!changed.length) return '';
  if (changed.length > 1) return changed.length + ' thông số';
  return fxConsoleFormatHistoryValue(changed[0][0]) + ' → ' + fxConsoleFormatHistoryValue(changed[0][1]);
}

function fxConsoleHistoryControlLabel(entry, target) {
  var label = entry ? entry.title : 'Cài đặt thị giác';
  var button = target && target.closest ? target.closest('button') : null;
  if (button && button.textContent && !button.classList.contains('fx-reset-one')) {
    var text = button.textContent.replace(/\s+/g, ' ').trim();
    if (text && text !== label && text.length < 22) label += ' · ' + text;
  }
  return label;
}

function pushFxConsoleHistory(label, controlKey, before, after, mergeable, adapter) {
  var changes = fxConsoleChangedKeys(before, after);
  if (fxConsoleHistoryApplying || fxConsoleChangesEmpty(changes)) return;
  var now = Date.now();
  var last = fxConsoleHistory[fxConsoleHistory.length - 1];
  if (mergeable && last && last.controlKey === controlKey && now - last.time < 650) {
    last.after = after;
    last.changes = fxConsoleChangedKeys(last.before, last.after);
    last.time = now;
    last.detail = fxConsoleHistoryDetail(last.before, last.after, last.changes);
    if (adapter) {
      last.adapter = last.adapter || adapter;
      last.adapter.afterValue = adapter.afterValue;
    }
    if (fxConsoleChangesEmpty(last.changes)) fxConsoleHistory.pop();
  } else {
    fxConsoleHistory.push({
      label: label,
      controlKey: controlKey,
      before: before,
      after: after,
      changes: changes,
      adapter: adapter || null,
      time: now,
      detail: fxConsoleHistoryDetail(before, after, changes)
    });
    if (fxConsoleHistory.length > FX_CONSOLE_HISTORY_LIMIT) fxConsoleHistory.shift();
  }
  renderFxConsoleHistory();
}

function fxConsoleMergeChanges(records) {
  var merged = { fx: [], prefs: [] };
  var fxSeen = {};
  var prefSeen = {};
  (records || []).forEach(function (record) {
    var changes = record && record.changes || fxConsoleChangedKeys(record.before, record.after);
    changes.fx.forEach(function (key) { if (!fxSeen[key]) { fxSeen[key] = true; merged.fx.push(key); } });
    changes.prefs.forEach(function (key) { if (!prefSeen[key]) { prefSeen[key] = true; merged.prefs.push(key); } });
  });
  return merged;
}

function fxConsoleStateMatchesChanges(current, target, changes) {
  if (!current || !target) return false;
  for (var i = 0; i < changes.fx.length; i++) {
    var fxKey = changes.fx[i];
    if (!fxConsoleValueEqual(current.fx[fxKey], target.fx[fxKey])) return false;
  }
  for (var j = 0; j < changes.prefs.length; j++) {
    var prefKey = changes.prefs[j];
    if (!fxConsoleValueEqual(current[prefKey], target[prefKey])) return false;
  }
  return true;
}

function fxConsoleTryApplyInputAdapter(record, targetState, changes) {
  var adapter = record && record.adapter;
  if (!adapter || adapter.kind !== 'input' || changes.prefs.length) return false;
  var control = document.getElementById(adapter.controlId);
  if (!control || !control.matches('input[type="range"],input[type="color"]')) return false;
  control.value = adapter.beforeValue;
  control.dispatchEvent(new Event('input', { bubbles: true }));
  control.dispatchEvent(new Event('change', { bubbles: true }));
  return fxConsoleStateMatchesChanges(captureFxConsoleState(), targetState, changes);
}

function fxConsoleApplyPreferences(state, changes) {
  if (changes.prefs.indexOf('closeBehavior') >= 0 && state.closeBehavior != null && typeof setCloseBehaviorPreference === 'function') {
    setCloseBehaviorPreference(state.closeBehavior, { toast: false });
  }
  if (changes.prefs.indexOf('startupResumeMode') >= 0 && state.startupResumeMode != null && typeof setStartupResumeModePreference === 'function') {
    setStartupResumeModePreference(state.startupResumeMode, { toast: false });
  }
  if (changes.prefs.indexOf('startupAutoplay') >= 0 && state.startupAutoplay != null && typeof startupAutoplayPreference !== 'undefined' && startupAutoplayPreference !== state.startupAutoplay && typeof toggleStartupAutoplay === 'function') {
    toggleStartupAutoplay();
  }
  if (changes.prefs.indexOf('startupFastSkip') >= 0 && state.startupFastSkip != null && typeof startupFastSkipPreference !== 'undefined' && startupFastSkipPreference !== state.startupFastSkip && typeof toggleStartupFastSkip === 'function') {
    toggleStartupFastSkip();
  }
}

function fxConsoleApplyState(state, label, records, allowAdapter) {
  if (!state || fxConsoleHistoryApplying) return false;
  records = records || [];
  var changes = fxConsoleMergeChanges(records);
  if (fxConsoleChangesEmpty(changes)) return false;
  fxConsoleHistoryApplying = true;
  try {
    var applied = allowAdapter && records.length === 1 && fxConsoleTryApplyInputAdapter(records[0], state, changes);
    if (!applied && changes.fx.length) {
      var current = captureFxConsoleState();
      var merged = Object.assign({}, current.fx);
      changes.fx.forEach(function (key) { merged[key] = state.fx[key]; });
      if (typeof applyFxArchiveSnapshot !== 'function' || !applyFxArchiveSnapshot(merged)) throw new Error('Khôi phục trạng thái thị giác thất bại');
    }
    fxConsoleApplyPreferences(state, changes);
    if (typeof configureMemoryReductFromFx === 'function') configureMemoryReductFromFx('history-undo', false);
    if (typeof saveLyricLayout === 'function') saveLyricLayout({ user: true, reason: 'consoleHistoryUndo' });
    if (typeof showToast === 'function') showToast('Đã hoàn tác: ' + label);
    return true;
  } catch (error) {
    console.error('[FxConsole] history rollback failed', error);
    if (typeof showToast === 'function') showToast('Hoàn tác thất bại, vui lòng thử lại');
    return false;
  } finally {
    setTimeout(function () {
      fxConsoleHistoryApplying = false;
      renderFxConsoleHistory();
    }, 0);
  }
}

function undoFxConsoleHistory() {
  if (!fxConsoleHistory.length || fxConsoleHistoryApplying) return;
  var record = fxConsoleHistory[fxConsoleHistory.length - 1];
  if (!fxConsoleApplyState(record.before, record.label, [record], true)) return;
  fxConsoleHistory.pop();
  renderFxConsoleHistory();
}

function rollbackFxConsoleHistoryTo(index) {
  index = Math.max(0, Math.min(fxConsoleHistory.length - 1, Number(index) || 0));
  var record = fxConsoleHistory[index];
  var records = fxConsoleHistory.slice(index);
  if (!record || !fxConsoleApplyState(record.before, record.label, records, false)) return;
  fxConsoleHistory.length = index;
  renderFxConsoleHistory();
}

function renderFxConsoleHistory() {
  var undo = document.getElementById('fx-console-undo');
  var pop = document.getElementById('fx-console-history');
  if (undo) undo.disabled = !fxConsoleHistory.length || fxConsoleHistoryApplying;
  if (!pop) return;
  pop.innerHTML = '';
  var head = document.createElement('div');
  head.className = 'fx-console-popover-head';
  head.innerHTML = '<strong>Thao tác gần đây</strong><small>Phiên hiện tại · Tối đa 40 mục</small>';
  pop.appendChild(head);
  if (!fxConsoleHistory.length) {
    var empty = document.createElement('div');
    empty.className = 'fx-console-empty';
    empty.textContent = 'Sau khi điều chỉnh cài đặt, lịch sử có thể hoàn tác sẽ xuất hiện tại đây';
    pop.appendChild(empty);
    return;
  }
  for (var i = fxConsoleHistory.length - 1; i >= 0; i--) {
    (function (index) {
      var record = fxConsoleHistory[index];
      var row = document.createElement('div');
      row.className = 'fx-console-history-item';
      var text = document.createElement('span');
      var title = document.createElement('strong');
      title.textContent = record.label;
      var meta = document.createElement('small');
      var d = new Date(record.time);
      meta.textContent = [String(d.getHours()).padStart(2, '0'), String(d.getMinutes()).padStart(2, '0'), String(d.getSeconds()).padStart(2, '0')].join(':') + (record.detail ? ' · ' + record.detail : '');
      text.appendChild(title);
      text.appendChild(meta);
      var btn = document.createElement('button');
      btn.type = 'button';
      btn.textContent = index === fxConsoleHistory.length - 1 ? 'Hoàn tác' : 'Hoàn tác về trước mục này';
      btn.addEventListener('click', function () {
        if (index === fxConsoleHistory.length - 1) undoFxConsoleHistory();
        else rollbackFxConsoleHistoryTo(index);
      });
      row.appendChild(text);
      row.appendChild(btn);
      pop.appendChild(row);
    })(i);
  }
}

function fxConsoleClickIsReversible(target, entry) {
  if (!target || !entry || !entry.history) return false;
  if (target.closest('.fx-console-toolbar,.fx-console-group-head')) return false;
  if (target.matches('input[type="range"],input[type="color"]')) return false;
  if (target.closest('#audio-output-panel,#cache-storage-panel,#memory-dashboard-card,#memory-advanced-details > summary,#fx-lang-row,.lang-dropdown,#fx-hotkeys-row,.memory-action-row,.bg-media-row,.wallpaper-engine-row')) return false;
  var archive = target.closest('#user-archive-grid');
  if (archive) {
    var archiveBtn = target.closest('button');
    return !!(archiveBtn && archiveBtn.textContent.trim() === 'Áp dụng');
  }
  return !!target.closest('button,.fx-toggle,.fx-seg,.lyric-color-row,.fx-font-grid,.preset-card,.fx-actions');
}

function fxConsoleBeginRangeTxn(target) {
  if (fxConsoleHistoryApplying || !target) return;
  var entry = fxConsoleEntryForElement(target);
  if (!entry || !entry.history) return;
  var input = target.matches && target.matches('input[type="range"],input[type="color"]') ? target : target.closest('input[type="range"],input[type="color"]');
  if (!input) return;
  if (fxConsoleHistoryTxn && fxConsoleHistoryTxn.control === input) return;
  fxConsoleHistoryTxn = {
    control: input,
    entry: entry,
    before: captureFxConsoleState(),
    beforeValue: input.value,
    label: entry.title,
    key: input.id || entry.id
  };
}

function fxConsoleCommitRangeTxn(target) {
  if (!fxConsoleHistoryTxn || fxConsoleHistoryApplying) return;
  if (target && fxConsoleHistoryTxn.control !== target && !(target.closest && target.closest('#color-lab-pop'))) return;
  var txn = fxConsoleHistoryTxn;
  fxConsoleHistoryTxn = null;
  pushFxConsoleHistory(txn.label, txn.key, txn.before, captureFxConsoleState(), true, {
    kind: 'input',
    controlId: txn.control.id,
    beforeValue: txn.beforeValue,
    afterValue: txn.control.value
  });
}

function fxConsoleRegisterHotkeySearchEntry() {
  var hotkey = document.getElementById('hotkey-settings-btn');
  if (!hotkey || hotkey.getAttribute('data-fx-console-entry')) return;
  var entry = {
    id: 'fx-console-entry-' + (fxConsoleRegistry.length + 1),
    title: 'Cài đặt phím tắt',
    aliases: 'phím tắt phím tắt trong app phím tắt toàn cục bàn phím',
    tab: 'system',
    tabLabel: 'Cài đặt',
    group: 'general',
    groupLabel: 'Cài đặt chung & Khởi động',
    history: false,
    element: hotkey
  };
  hotkey.setAttribute('data-fx-console-entry', entry.id);
  hotkey.setAttribute('data-fx-console-history', 'off');
  fxConsoleRegistry.push(entry);
}

function initFxConsoleSearchAndHistory() {
  var panel = document.getElementById('fx-panel');
  var search = document.getElementById('fx-console-search');
  if (!panel || !search || panel._fxConsoleSearchHistoryBound) return;
  panel._fxConsoleSearchHistoryBound = true;
  fxConsoleRegisterHotkeySearchEntry();
  search.addEventListener('input', function () { renderFxConsoleSearchResults(search.value); });
  search.addEventListener('focus', function () { if (search.value) renderFxConsoleSearchResults(search.value); });
  search.addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      search.value = '';
      renderFxConsoleSearchResults('');
      search.blur();
    } else if (e.key === 'Enter') {
      var first = document.querySelector('#fx-console-search-results .fx-console-search-result');
      if (first) { e.preventDefault(); first.click(); }
    }
  });
  var undo = document.getElementById('fx-console-undo');
  if (undo) undo.addEventListener('click', undoFxConsoleHistory);
  var historyBtn = document.getElementById('fx-console-history-toggle');
  var historyPop = document.getElementById('fx-console-history');
  if (historyBtn && historyPop) historyBtn.addEventListener('click', function () {
    var open = historyPop.hidden;
    closeFxConsolePopovers();
    historyPop.hidden = !open;
    historyBtn.setAttribute('aria-expanded', open ? 'true' : 'false');
  });
  panel.addEventListener('pointerdown', function (e) {
    if (e.target && e.target.matches && e.target.matches('input[type="range"],input[type="color"]')) fxConsoleBeginRangeTxn(e.target);
  }, true);
  panel.addEventListener('focusin', function (e) {
    if (e.target && e.target.matches && e.target.matches('input[type="range"],input[type="color"]')) fxConsoleBeginRangeTxn(e.target);
  }, true);
  panel.addEventListener('keydown', function (e) {
    if (e.target && e.target.matches && e.target.matches('input[type="range"]')) fxConsoleBeginRangeTxn(e.target);
  }, true);
  panel.addEventListener('change', function (e) {
    if (!e.target || !e.target.matches || !e.target.matches('input[type="range"],input[type="color"]')) return;
    queueMicrotask(function () { fxConsoleCommitRangeTxn(e.target); });
  }, true);
  panel.addEventListener('focusout', function (e) {
    if (!fxConsoleHistoryTxn || fxConsoleHistoryTxn.control !== e.target) return;
    queueMicrotask(function () { fxConsoleCommitRangeTxn(e.target); });
  }, true);
  panel.addEventListener('click', function (e) {
    if (fxConsoleHistoryApplying) return;
    var entry = fxConsoleEntryForElement(e.target);
    if (!fxConsoleClickIsReversible(e.target, entry)) return;
    var before = captureFxConsoleState();
    var label = fxConsoleHistoryControlLabel(entry, e.target);
    var key = entry.id + ':' + label;
    // The console listens in capture phase, while many controls still use
    // inline/bubble click handlers. Defer to the next task so the target
    // handler has committed its value before the "after" snapshot is read.
    setTimeout(function () {
      pushFxConsoleHistory(label, key, before, captureFxConsoleState(), false);
    }, 0);
  }, true);
  document.addEventListener('pointerdown', function (e) {
    if (!e.target || !e.target.closest || !e.target.closest('#color-lab-pop')) return;
    if (!fxConsoleHistoryTxn && typeof colorLabState !== 'undefined' && colorLabState && colorLabState.picker) fxConsoleBeginRangeTxn(colorLabState.picker);
  }, true);
  document.addEventListener('pointerup', function (e) {
    if (!fxConsoleHistoryTxn) return;
    if (e.target && e.target.closest && e.target.closest('#color-lab-pop button')) return;
    var colorTxn = fxConsoleHistoryTxn.control.matches('input[type="color"]');
    if (colorTxn && (!e.target || !e.target.closest || !e.target.closest('#color-lab-pop'))) return;
    queueMicrotask(function () { fxConsoleCommitRangeTxn(colorTxn ? e.target : null); });
  }, true);
  document.addEventListener('pointercancel', function () {
    if (fxConsoleHistoryTxn) queueMicrotask(function () { fxConsoleCommitRangeTxn(null); });
  }, true);
  document.addEventListener('click', function (e) {
    if (!fxConsoleHistoryTxn || !e.target || !e.target.closest || !e.target.closest('#color-lab-pop')) return;
    queueMicrotask(function () { fxConsoleCommitRangeTxn(e.target); });
  }, true);
  document.addEventListener('change', function (e) {
    if (!fxConsoleHistoryTxn || !e.target || !e.target.closest || !e.target.closest('#color-lab-pop')) return;
    queueMicrotask(function () { fxConsoleCommitRangeTxn(e.target); });
  }, true);
  document.addEventListener('pointerdown', function (e) {
    if (!e.target || !e.target.closest || e.target.closest('#fx-console-toolbar,#color-lab-pop')) return;
    closeFxConsolePopovers();
  }, true);
  document.addEventListener('keydown', function (e) {
    if (e.key !== 'Escape') return;
    var results = document.getElementById('fx-console-search-results');
    var history = document.getElementById('fx-console-history');
    if ((!results || results.hidden) && (!history || history.hidden)) return;
    closeFxConsolePopovers();
    if (document.activeElement && document.activeElement.closest && document.activeElement.closest('.fx-console-popover')) search.focus();
  }, true);
  window.addEventListener('blur', function () {
    if (fxConsoleHistoryTxn) fxConsoleCommitRangeTxn(null);
  });
  renderFxConsoleHistory();
}

window.undoFxConsoleHistory = undoFxConsoleHistory;
window.rollbackFxConsoleHistoryTo = rollbackFxConsoleHistoryTo;
