'use strict';

(function initMineradioI18n(globalScope) {
  var win = globalScope || (typeof window !== 'undefined' ? window : globalThis);
  var STORAGE_KEY = 'mineradio.lang';
  var CHANNEL_NAME = 'mineradio-i18n';
  var SUPPORTED_PREFS = ['auto', 'en', 'vi', 'ja', 'ko', 'zh', 'es'];
  var SUPPORTED_LOCALES = ['en', 'vi', 'ja', 'ko', 'zh', 'es'];

  var SKIP_TAGS = {
    SCRIPT: 1,
    STYLE: 1,
    NOSCRIPT: 1,
    TEMPLATE: 1,
    CODE: 1,
    PRE: 1,
    CANVAS: 1,
    SVG: 1
  };

  var SKIP_SELECTOR = [
    'script',
    'style',
    'noscript',
    'template',
    'code',
    'pre',
    'canvas',
    'svg',
    '[data-i18n-skip]',
    '#time-display',
    '#time-cur',
    '#time-dur',
    '#daily-review-time',
    '#progress-wrap',
    '#progress-bar',
    '.sr-title',
    '.sr-artist',
    '.home-tile-title',
    '.home-tile-sub',
    '.pl-song-name',
    '.pl-song-artist',
    '#thumb-title',
    '#thumb-artist',
    '#ultra-lite-title',
    '#ultra-lite-artist',
    '#ultra-lite-lyric-prev',
    '#ultra-lite-lyric-active',
    '#ultra-lite-lyric-trans',
    '#ultra-lite-lyric-next',
    '#ultra-lite-lyric-next2',
    '.lyric-preview-box',
    '#stage-lyrics',
    '.mini-queue-name',
    '.mini-queue-sub',
    '.qi-name',
    '.qi-sub',
    '.pl-detail-row-title',
    '.pl-detail-row-artist',
    '.control-title-text',
    '.control-artist',
    '.home-discovery-song-name',
    '.home-discovery-song-artist',
    '.search-result-title',
    '.search-result-meta'
  ].join(',');

  // Embedded minimal core fallback for offline / file: protocol (English + Vietnamese only; zero CJK)
  var EMBEDDED_FALLBACKS = {
    en: {
      meta: { code: 'en', name: 'English', nativeName: 'English' },
      lang: {
        label: 'Language',
        auto: 'Auto (System)',
        en: 'English',
        vi: 'Vietnamese',
        ja: 'Japanese',
        ko: 'Korean',
        zh: 'Chinese (Simplified)',
        es: 'Spanish'
      },
      window: {
        controls: 'Window controls',
        guide: 'View user guide',
        updateAvailable: 'New version available',
        diyOn: 'Enable DIY customization mode',
        diyOff: 'Disable DIY customization mode',
        minimize: 'Minimize',
        maximize: 'Fullscreen',
        restore: 'Windowed',
        close: 'Close'
      },
      search: {
        placeholder: 'Search songs, artists...',
        modeAll: 'All',
        history: 'Search History',
        clearHistory: 'Clear all'
      },
      home: {
        continueTitle: 'Continue playing',
        libraryTitle: 'Music library',
        dailyMixTitle: "Today's picks",
        recentTitle: 'Recently played'
      },
      fx: {
        title: 'Visual FX Console',
        resetAll: 'Restore defaults',
        tabs: {
          home: 'Basic',
          interface: 'Interface',
          lyrics: 'Lyrics',
          motion: 'Effects',
          shelf: '3D Shelf',
          system: 'Settings'
        }
      },
      queue: {
        title: 'Playlist / Queue',
        tabQueue: 'Queue',
        tabPlaylists: 'My Playlists',
        tabPodcasts: 'My Podcasts'
      },
      player: {
        prev: 'Previous track',
        playPause: 'Play / Pause',
        next: 'Next track',
        lyrics: 'Lyrics',
        volume: 'Volume / Mute',
        fullscreen: 'Fullscreen (F)'
      },
      account: {
        sourcesAndAccount: 'Music Sources & Account',
        accountInfo: 'Account Info',
        disconnectSpotify: 'Disconnect Spotify'
      },
      common: {
        on: 'On',
        off: 'Off',
        auto: 'Auto',
        default: 'Default',
        save: 'Save',
        cancel: 'Cancel',
        close: 'Close',
        delete: 'Delete',
        apply: 'Apply',
        reset: 'Reset',
        done: 'Done'
      },
      phrases: {
        'Ngôn ngữ': 'Language',
        'Tự động (Hệ thống)': 'Auto (System)',
        'Tự động': 'Auto',
        'Tiếng Anh': 'English',
        'Tiếng Việt': 'Vietnamese',
        'Tiếng Nhật': 'Japanese',
        'Tiếng Hàn': 'Korean',
        'Tiếng Trung': 'Chinese (Simplified)',
        'Tiếng Tây Ban Nha': 'Spanish',
        'Điều khiển cửa sổ': 'Window controls',
        'Xem hướng dẫn sử dụng': 'View user guide',
        'Có phiên bản mới': 'New version available',
        'Bật chế độ tùy biến DIY': 'Enable DIY customization mode',
        'Tắt chế độ tùy biến DIY': 'Disable DIY customization mode',
        'Thu nhỏ': 'Minimize',
        'Toàn màn hình': 'Fullscreen',
        'Đóng': 'Close',
        'Nhấn để bắt đầu': 'Click to start',
        'Tìm bài hát, nghệ sĩ...': 'Search songs, artists...',
        'Tất cả': 'All',
        'Lịch sử tìm kiếm': 'Search History',
        'Xóa tất cả': 'Clear all',
        'Tiếp tục phát': 'Continue playing',
        'Thư viện nhạc': 'Music library',
        'Gợi ý hôm nay': "Today's picks",
        'Nghe gần đây': 'Recently played',
        'Bảng điều khiển hiệu ứng': 'Visual FX Console',
        'Playlist / Hàng đợi': 'Playlist / Queue',
        'Hàng đợi': 'Queue',
        'Playlist của tôi': 'My Playlists',
        'Podcast của tôi': 'My Podcasts',
        'Nguồn nhạc & Tài khoản': 'Music Sources & Account',
        'Thông tin tài khoản': 'Account Info',
        'Phát / Tạm dừng': 'Play / Pause',
        'Bài trước': 'Previous track',
        'Bài tiếp theo': 'Next track',
        'Lời bài hát': 'Lyrics',
        'Khôi phục mặc định': 'Restore defaults',
        'Cài đặt': 'Settings',
        'Mở khóa bằng chuột giữa': 'Middle-click to unlock',
        'Khóa bằng chuột giữa': 'Middle-click to lock',
        'Đóng lời bài hát desktop': 'Close desktop lyrics'
      }
    },
    vi: {
      meta: { code: 'vi', name: 'Vietnamese', nativeName: 'Tiếng Việt' },
      lang: {
        label: 'Ngôn ngữ',
        auto: 'Tự động (Hệ thống)',
        en: 'Tiếng Anh',
        vi: 'Tiếng Việt',
        ja: 'Tiếng Nhật',
        ko: 'Tiếng Hàn',
        zh: 'Tiếng Trung',
        es: 'Tiếng Tây Ban Nha'
      },
      phrases: {
        'Ngôn ngữ': 'Ngôn ngữ',
        'Tự động (Hệ thống)': 'Tự động (Hệ thống)',
        'Tự động': 'Tự động',
        'Tiếng Anh': 'Tiếng Anh',
        'Tiếng Việt': 'Tiếng Việt',
        'Tiếng Nhật': 'Tiếng Nhật',
        'Tiếng Hàn': 'Tiếng Hàn',
        'Tiếng Trung': 'Tiếng Trung',
        'Tiếng Tây Ban Nha': 'Tiếng Tây Ban Nha',
        'Tìm bài hát, nghệ sĩ...': 'Tìm bài hát, nghệ sĩ...',
        'Tiếp tục phát': 'Tiếp tục phát',
        'Thư viện nhạc': 'Thư viện nhạc',
        'Gợi ý hôm nay': 'Gợi ý hôm nay',
        'Nghe gần đây': 'Nghe gần đây',
        'Bảng điều khiển hiệu ứng': 'Bảng điều khiển hiệu ứng',
        'Playlist / Hàng đợi': 'Playlist / Hàng đợi',
        'Mở khóa bằng chuột giữa': 'Mở khóa bằng chuột giữa',
        'Khóa bằng chuột giữa': 'Khóa bằng chuột giữa',
        'Đóng lời bài hát desktop': 'Đóng lời bài hát desktop'
      }
    }
  };

  var localeCache = Object.create(null);
  var localeSource = Object.create(null);
  var normalizedPhraseIndexCache = Object.create(null);
  var reversePhraseMap = Object.create(null);
  var broadcastChannel = null;
  var pendingTargets = typeof Set === 'function' ? new Set() : null;
  var pendingTargetList = [];
  var mutationObserver = null;
  var debounceTimer = null;
  var isApplying = false;

  function isSupportedPreference(value) {
    return SUPPORTED_PREFS.indexOf(value) >= 0;
  }

  function isSupportedLocale(value) {
    return SUPPORTED_LOCALES.indexOf(value) >= 0;
  }

  function normalizePreference(value) {
    var clean = String(value == null ? '' : value).trim().toLowerCase();
    return isSupportedPreference(clean) ? clean : 'auto';
  }

  function detectBrowserLanguage() {
    var nav = win.navigator || (typeof navigator !== 'undefined' ? navigator : null);
    var raw = '';
    if (nav) {
      if (nav.language) raw = String(nav.language);
      else if (Array.isArray(nav.languages) && nav.languages.length) raw = String(nav.languages[0] || '');
    }
    var lower = raw.trim().toLowerCase();
    if (/^vi(?:-|_|@|$)/.test(lower)) return 'vi';
    if (/^ja(?:-|_|@|$)/.test(lower)) return 'ja';
    if (/^ko(?:-|_|@|$)/.test(lower)) return 'ko';
    if (/^zh(?:-|_|@|$)/.test(lower)) return 'zh';
    if (/^es(?:-|_|@|$)/.test(lower)) return 'es';
    return 'en';
  }

  function readStoredPreference() {
    try {
      var store = win.localStorage || (typeof localStorage !== 'undefined' ? localStorage : null);
      if (!store) return 'auto';
      return normalizePreference(store.getItem(STORAGE_KEY));
    } catch (_) {
      return 'auto';
    }
  }

  function writeStoredPreference(pref) {
    try {
      var store = win.localStorage || (typeof localStorage !== 'undefined' ? localStorage : null);
      if (store) store.setItem(STORAGE_KEY, pref);
    } catch (_) {}
  }

  function getAppLanguagePreference() {
    return readStoredPreference();
  }

  function getAppLanguage() {
    var pref = readStoredPreference();
    if (pref !== 'auto' && isSupportedLocale(pref)) return pref;
    return detectBrowserLanguage();
  }

  function collapseSpaces(text) {
    return String(text == null ? '' : text).replace(/\s+/g, ' ').trim();
  }

  function indexLocalePhrases(lang, dict) {
    if (!dict || typeof dict !== 'object') return;
    var phrases = dict.phrases;
    if (!phrases || typeof phrases !== 'object') return;
    var normIndex = Object.create(null);
    var keys = Object.keys(phrases);
    for (var i = 0; i < keys.length; i += 1) {
      var origKey = keys[i];
      var translated = phrases[origKey];
      var normKey = collapseSpaces(origKey);
      if (normKey && normIndex[normKey] === undefined) {
        normIndex[normKey] = translated;
      }
      if (typeof translated === 'string' && translated) {
        if (reversePhraseMap[translated] === undefined) {
          reversePhraseMap[translated] = origKey;
        }
        var normTranslated = collapseSpaces(translated);
        if (normTranslated && reversePhraseMap[normTranslated] === undefined) {
          reversePhraseMap[normTranslated] = origKey;
        }
      }
    }
    normalizedPhraseIndexCache[lang] = normIndex;
  }

  function registerLocale(lang, data, sourceKind) {
    if (!isSupportedLocale(lang) || !data || typeof data !== 'object') return null;
    localeCache[lang] = data;
    localeSource[lang] = sourceKind || 'loaded';
    indexLocalePhrases(lang, data);
    return data;
  }

  function canFetchLocalesSync() {
    try {
      var loc = win.location || (typeof location !== 'undefined' ? location : null);
      return !!(loc && /^https?:$/i.test(String(loc.protocol || '')));
    } catch (_) {
      return false;
    }
  }

  function getXhrConstructor() {
    if (typeof win.XMLHttpRequest === 'function') return win.XMLHttpRequest;
    if (typeof XMLHttpRequest === 'function') return XMLHttpRequest;
    return null;
  }

  function fetchLocaleSync(lang) {
    if (!isSupportedLocale(lang)) return null;
    if (!canFetchLocalesSync()) return null;
    var XhrCtor = getXhrConstructor();
    if (!XhrCtor) return null;
    try {
      var xhr = new XhrCtor();
      xhr.open('GET', '/locales/' + lang + '.json', false);
      xhr.send(null);
      if ((xhr.status >= 200 && xhr.status < 300) || (xhr.status === 0 && xhr.responseText)) {
        var parsed = JSON.parse(xhr.responseText);
        if (parsed && typeof parsed === 'object') {
          return registerLocale(lang, parsed, 'remote');
        }
      }
    } catch (_) {}
    return null;
  }

  function ensureLocaleLoaded(lang) {
    if (!isSupportedLocale(lang)) lang = 'en';
    if (localeCache[lang] && (localeSource[lang] !== 'embedded' || !canFetchLocalesSync())) {
      return localeCache[lang];
    }
    var loaded = fetchLocaleSync(lang);
    if (loaded) return loaded;
    if (localeCache[lang]) return localeCache[lang];
    if (EMBEDDED_FALLBACKS[lang]) {
      return registerLocale(lang, EMBEDDED_FALLBACKS[lang], 'embedded');
    }
    if (localeCache.en) return localeCache.en;
    return registerLocale('en', EMBEDDED_FALLBACKS.en, 'embedded');
  }

  function getActiveDict() {
    var lang = getAppLanguage();
    return ensureLocaleLoaded(lang);
  }

  function lookupKeyPath(obj, key) {
    if (!obj || typeof obj !== 'object' || !key) return undefined;
    if (Object.prototype.hasOwnProperty.call(obj, key)) return obj[key];
    var parts = String(key).split('.');
    var cur = obj;
    for (var i = 0; i < parts.length; i += 1) {
      if (!cur || typeof cur !== 'object' || !Object.prototype.hasOwnProperty.call(cur, parts[i])) {
        return undefined;
      }
      cur = cur[parts[i]];
    }
    return cur;
  }

  function interpolate(template, vars) {
    var out = String(template);
    if (!vars || typeof vars !== 'object') return out;
    return out.replace(/\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}|\{\s*([a-zA-Z0-9_.-]+)\s*\}/g, function (match, doubleKey, singleKey) {
      var k = doubleKey || singleKey;
      if (Object.prototype.hasOwnProperty.call(vars, k) && vars[k] !== undefined && vars[k] !== null) {
        return String(vars[k]);
      }
      return match;
    });
  }

  function t(key, vars, fallback) {
    var safeKey = String(key == null ? '' : key);
    if (!safeKey) return '';
    var localVars = vars;
    var localFallback = fallback;
    if (typeof vars === 'string' && fallback === undefined) {
      localFallback = vars;
      localVars = null;
    }

    var activeLang = getAppLanguage();
    var candidates = [activeLang];
    if (candidates.indexOf('en') < 0) candidates.push('en');
    if (candidates.indexOf('vi') < 0) candidates.push('vi');

    for (var i = 0; i < candidates.length; i += 1) {
      var cLang = candidates[i];
      var dict = localeCache[cLang] || (cLang === activeLang ? ensureLocaleLoaded(cLang) : EMBEDDED_FALLBACKS[cLang]);
      var found = lookupKeyPath(dict, safeKey);
      if (typeof found === 'string') {
        return interpolate(found, localVars);
      }
    }

    if (typeof localFallback === 'string') {
      return interpolate(localFallback, localVars);
    }
    return safeKey;
  }

  function lookupPhraseInLocale(lang, text) {
    var dict = ensureLocaleLoaded(lang);
    if (!dict || !dict.phrases) return undefined;
    if (Object.prototype.hasOwnProperty.call(dict.phrases, text)) {
      return dict.phrases[text];
    }
    var norm = collapseSpaces(text);
    var normIndex = normalizedPhraseIndexCache[lang];
    if (norm && normIndex && Object.prototype.hasOwnProperty.call(normIndex, norm)) {
      return normIndex[norm];
    }
    return undefined;
  }

  function translateUiText(text) {
    if (text == null) return '';
    var str = String(text);
    if (!str) return '';

    var leadingMatch = str.match(/^\s*/);
    var trailingMatch = str.match(/\s*$/);
    var leading = leadingMatch ? leadingMatch[0] : '';
    var trailing = trailingMatch ? trailingMatch[0] : '';
    var core = str.slice(leading.length, str.length - trailing.length);
    if (!core) return str;

    var lang = getAppLanguage();
    var direct = lookupPhraseInLocale(lang, core);
    if (typeof direct === 'string') {
      return leading + direct + trailing;
    }

    var sourceKey = reversePhraseMap[core];
    if (sourceKey === undefined) {
      sourceKey = reversePhraseMap[collapseSpaces(core)];
    }
    if (typeof sourceKey === 'string') {
      var mapped = lookupPhraseInLocale(lang, sourceKey);
      if (typeof mapped === 'string') {
        return leading + mapped + trailing;
      }
      if (lang === 'vi') {
        return leading + sourceKey + trailing;
      }
    }

    return str;
  }

  function getDoc(root) {
    if (root && root.nodeType === 9) return root;
    if (root && root.ownerDocument) return root.ownerDocument;
    if (win.document) return win.document;
    if (typeof document !== 'undefined') return document;
    return null;
  }

  function matchesSelfSkip(el) {
    if (!el || el.nodeType !== 1) return false;
    if (SKIP_TAGS[el.tagName]) return true;
    if (typeof el.hasAttribute === 'function' && el.hasAttribute('data-i18n-skip')) return true;
    if (typeof el.matches === 'function') {
      try {
        if (el.matches(SKIP_SELECTOR)) return true;
      } catch (_) {}
    }
    return false;
  }

  function isSkippableElement(el) {
    if (!el || el.nodeType !== 1) return false;
    if (matchesSelfSkip(el)) return true;
    if (typeof el.closest === 'function') {
      try {
        if (el.closest(SKIP_SELECTOR)) return true;
      } catch (_) {}
    }
    return false;
  }

  var LANG_CODE_BADGES = {
    auto: 'AUTO',
    vi: 'VI',
    en: 'EN',
    ja: 'JA',
    ko: 'KO',
    zh: 'ZH',
    es: 'ES'
  };
  var activeLangDropdown = null;
  var langDropdownGlobalBound = false;

  function createSvgEl(doc, tag, attrs) {
    var node = doc.createElementNS('http://www.w3.org/2000/svg', tag);
    if (attrs) {
      for (var key in attrs) {
        if (Object.prototype.hasOwnProperty.call(attrs, key)) {
          node.setAttribute(key, attrs[key]);
        }
      }
    }
    return node;
  }

  function closeActiveLangDropdown(restoreFocus) {
    if (!activeLangDropdown) return;
    var dd = activeLangDropdown;
    activeLangDropdown = null;
    dd.root.classList.remove('open');
    dd.menu.classList.remove('open');
    dd.trigger.setAttribute('aria-expanded', 'false');
    dd.menu.setAttribute('aria-hidden', 'true');
    if (restoreFocus && typeof dd.trigger.focus === 'function') {
      dd.trigger.focus();
    }
  }

  function positionLangDropdownMenu(dd) {
    if (!dd || !dd.trigger || !dd.menu || typeof dd.trigger.getBoundingClientRect !== 'function') return;
    var rect = dd.trigger.getBoundingClientRect();
    var vw = win.innerWidth || 1280;
    var vh = win.innerHeight || 720;
    var menuW = Math.max(dd.menu.offsetWidth || 196, Math.round(rect.width), 196);
    var menuH = dd.menu.offsetHeight || 260;
    var left = rect.right - menuW;
    if (left < 8) left = 8;
    if (left + menuW > vw - 8) left = Math.max(8, vw - menuW - 8);
    var spaceBelow = vh - rect.bottom - 10;
    var spaceAbove = rect.top - 10;
    var openUp = spaceBelow < menuH && spaceAbove > spaceBelow;
    var top = openUp ? Math.max(8, rect.top - menuH - 6) : Math.min(vh - menuH - 8, rect.bottom + 6);
    dd.menu.style.minWidth = Math.max(196, Math.round(rect.width)) + 'px';
    dd.menu.style.left = Math.round(left) + 'px';
    dd.menu.style.top = Math.round(top) + 'px';
    dd.menu.classList.toggle('open-up', openUp);
  }

  function openLangDropdown(dd) {
    if (!dd) return;
    if (activeLangDropdown === dd) {
      closeActiveLangDropdown(false);
      return;
    }
    closeActiveLangDropdown(false);
    activeLangDropdown = dd;
    positionLangDropdownMenu(dd);
    dd.root.classList.add('open');
    dd.menu.classList.add('open');
    dd.trigger.setAttribute('aria-expanded', 'true');
    dd.menu.setAttribute('aria-hidden', 'false');
  }

  function bindGlobalLangDropdownEvents(doc) {
    if (langDropdownGlobalBound || !doc || typeof doc.addEventListener !== 'function') return;
    langDropdownGlobalBound = true;
    doc.addEventListener('pointerdown', function (ev) {
      if (!activeLangDropdown) return;
      var target = ev.target;
      if (target && (activeLangDropdown.root.contains(target) || activeLangDropdown.menu.contains(target))) return;
      closeActiveLangDropdown(false);
    }, true);
    doc.addEventListener('keydown', function (ev) {
      if (!activeLangDropdown) return;
      var dd = activeLangDropdown;
      if (ev.key === 'Escape') {
        ev.preventDefault();
        closeActiveLangDropdown(true);
        return;
      }
      if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') {
        ev.preventDefault();
        var items = dd.optionButtons;
        if (!items || !items.length) return;
        var idx = -1;
        for (var i = 0; i < items.length; i += 1) {
          if (doc.activeElement === items[i]) { idx = i; break; }
        }
        if (idx === -1) {
          for (var j = 0; j < items.length; j += 1) {
            if (items[j].classList.contains('active')) { idx = j; break; }
          }
        }
        var next = ev.key === 'ArrowDown'
          ? (idx + 1) % items.length
          : (idx <= 0 ? items.length - 1 : idx - 1);
        if (typeof items[next].focus === 'function') items[next].focus();
      }
    });
    if (typeof win.addEventListener === 'function') {
      win.addEventListener('resize', function () {
        if (activeLangDropdown) positionLangDropdownMenu(activeLangDropdown);
      });
      win.addEventListener('blur', function () {
        closeActiveLangDropdown(false);
      });
    }
    doc.addEventListener('scroll', function (ev) {
      if (!activeLangDropdown) return;
      if (ev.target && activeLangDropdown.menu.contains(ev.target)) return;
      closeActiveLangDropdown(false);
    }, true);
  }

  function ensureCustomLanguageDropdown(el, doc) {
    if (!el || !doc || typeof doc.createElement !== 'function' || !el.parentNode || typeof el.parentNode.insertBefore !== 'function' || !doc.body) {
      return null;
    }
    if (el.__langDropdown) return el.__langDropdown;

    var variant = el.id === 'fx-lang-select' ? 'fx' : 'titlebar';
    var root = doc.createElement('div');
    root.className = 'lang-dropdown';
    root.setAttribute('data-variant', variant);
    root.setAttribute('data-i18n-skip', '1');

    var trigger = doc.createElement('button');
    trigger.type = 'button';
    trigger.className = 'lang-dropdown-trigger';
    trigger.setAttribute('aria-haspopup', 'listbox');
    trigger.setAttribute('aria-expanded', 'false');
    if (el.getAttribute('aria-label')) trigger.setAttribute('aria-label', el.getAttribute('aria-label'));
    if (el.getAttribute('title')) trigger.setAttribute('title', el.getAttribute('title'));

    var globeSvg = createSvgEl(doc, 'svg', {
      class: 'lang-dropdown-globe',
      width: '13',
      height: '13',
      viewBox: '0 0 24 24',
      fill: 'none',
      stroke: 'currentColor',
      'stroke-width': '1.85',
      'stroke-linecap': 'round',
      'stroke-linejoin': 'round',
      'aria-hidden': 'true'
    });
    globeSvg.appendChild(createSvgEl(doc, 'circle', { cx: '12', cy: '12', r: '9.2' }));
    globeSvg.appendChild(createSvgEl(doc, 'path', { d: 'M3.3 12h17.4' }));
    globeSvg.appendChild(createSvgEl(doc, 'path', { d: 'M12 2.8a13.5 13.5 0 0 1 0 18.4 13.5 13.5 0 0 1 0-18.4z' }));

    var currentSpan = doc.createElement('span');
    currentSpan.className = 'lang-dropdown-current';

    var chevronSvg = createSvgEl(doc, 'svg', {
      class: 'lang-dropdown-chevron',
      width: '12',
      height: '12',
      viewBox: '0 0 24 24',
      fill: 'none',
      stroke: 'currentColor',
      'stroke-width': '2.1',
      'stroke-linecap': 'round',
      'stroke-linejoin': 'round',
      'aria-hidden': 'true'
    });
    chevronSvg.appendChild(createSvgEl(doc, 'path', { d: 'm6 9 6 6 6-6' }));

    trigger.appendChild(globeSvg);
    trigger.appendChild(currentSpan);
    trigger.appendChild(chevronSvg);
    root.appendChild(trigger);

    var menu = doc.createElement('div');
    menu.className = 'lang-dropdown-menu';
    menu.setAttribute('role', 'listbox');
    menu.setAttribute('aria-hidden', 'true');
    menu.setAttribute('data-variant', variant);
    menu.setAttribute('data-i18n-skip', '1');

    var dd = {
      select: el,
      root: root,
      trigger: trigger,
      currentSpan: currentSpan,
      menu: menu,
      optionButtons: []
    };

    var children = el.childNodes || [];
    for (var i = 0; i < children.length; i += 1) {
      var opt = children[i];
      if (!opt || opt.nodeType !== 1 || String(opt.tagName || '').toUpperCase() !== 'OPTION') continue;
      var val = opt.getAttribute('value') || opt.value || '';
      var btn = doc.createElement('button');
      btn.type = 'button';
      btn.className = 'lang-dropdown-option';
      btn.setAttribute('role', 'option');
      btn.setAttribute('data-value', val);
      btn.setAttribute('aria-selected', 'false');

      var codeSpan = doc.createElement('span');
      codeSpan.className = 'lang-dropdown-code';
      codeSpan.textContent = LANG_CODE_BADGES[val] || String(val || '').toUpperCase();

      var labelSpan = doc.createElement('span');
      labelSpan.className = 'lang-dropdown-label';
      labelSpan.textContent = opt.textContent || val;

      var checkSvg = createSvgEl(doc, 'svg', {
        class: 'lang-dropdown-check',
        width: '13',
        height: '13',
        viewBox: '0 0 24 24',
        fill: 'none',
        stroke: 'currentColor',
        'stroke-width': '2.4',
        'stroke-linecap': 'round',
        'stroke-linejoin': 'round',
        'aria-hidden': 'true'
      });
      checkSvg.appendChild(createSvgEl(doc, 'path', { d: 'M20 6 9 17l-5-5' }));

      btn.appendChild(codeSpan);
      btn.appendChild(labelSpan);
      btn.appendChild(checkSvg);
      (function (optionValue) {
        btn.addEventListener('click', function (ev) {
          ev.stopPropagation();
          closeActiveLangDropdown(false);
          setAppLanguage(optionValue);
        });
      })(val);

      menu.appendChild(btn);
      dd.optionButtons.push(btn);
    }

    trigger.addEventListener('click', function (ev) {
      ev.stopPropagation();
      openLangDropdown(dd);
    });
    trigger.addEventListener('keydown', function (ev) {
      if (ev.key === 'ArrowDown' || ev.key === 'Enter' || ev.key === ' ') {
        ev.preventDefault();
        if (activeLangDropdown !== dd) openLangDropdown(dd);
        if (dd.optionButtons.length && typeof dd.optionButtons[0].focus === 'function') {
          dd.optionButtons[0].focus();
        }
      }
    });

    el.classList.add('lang-select-native');
    el.setAttribute('tabindex', '-1');
    el.setAttribute('aria-hidden', 'true');
    el.parentNode.insertBefore(root, el);
    doc.body.appendChild(menu);
    bindGlobalLangDropdownEvents(doc);

    el.__langDropdown = dd;
    return dd;
  }

  function syncCustomLanguageDropdown(el, pref) {
    var doc = el && el.ownerDocument ? el.ownerDocument : (typeof document !== 'undefined' ? document : null);
    var dd = ensureCustomLanguageDropdown(el, doc);
    if (!dd) return;
    if (el.getAttribute('title')) dd.trigger.setAttribute('title', el.getAttribute('title'));
    if (el.getAttribute('aria-label')) dd.trigger.setAttribute('aria-label', el.getAttribute('aria-label'));

    var currentLabel = '';
    for (var i = 0; i < dd.optionButtons.length; i += 1) {
      var btn = dd.optionButtons[i];
      var val = btn.getAttribute('data-value');
      var label = t('lang.' + val);
      var resolvedLabel = (label && label !== 'lang.' + val) ? label : (btn.querySelector('.lang-dropdown-label').textContent || val);
      var labelEl = btn.querySelector('.lang-dropdown-label');
      if (labelEl && labelEl.textContent !== resolvedLabel) {
        labelEl.textContent = resolvedLabel;
      }
      var isActive = val === pref;
      btn.classList.toggle('active', isActive);
      btn.setAttribute('aria-selected', isActive ? 'true' : 'false');
      if (isActive) currentLabel = resolvedLabel;
    }
    if (!currentLabel && dd.optionButtons.length) {
      var firstLabel = dd.optionButtons[0].querySelector('.lang-dropdown-label');
      currentLabel = firstLabel ? firstLabel.textContent : pref;
    }
    dd.currentSpan.textContent = currentLabel;
  }

  function syncLanguageSelectElement(el, pref) {
    if (!el) return;
    if (el.childNodes && el.childNodes.length) {
      for (var i = 0; i < el.childNodes.length; i += 1) {
        var opt = el.childNodes[i];
        if (!opt || opt.nodeType !== 1 || String(opt.tagName || '').toUpperCase() !== 'OPTION') continue;
        var val = typeof opt.getAttribute === 'function' ? opt.getAttribute('value') : opt.value;
        if (val && isSupportedPreference(val)) {
          var label = t('lang.' + val);
          if (label && label !== 'lang.' + val && opt.textContent !== label) {
            opt.textContent = label;
          }
        }
      }
    }
    if (el.value !== pref) el.value = pref;
    if (!el.__i18nChangeBound && typeof el.addEventListener === 'function') {
      el.__i18nChangeBound = true;
      el.addEventListener('change', function () {
        setAppLanguage(el.value);
      });
    }
    syncCustomLanguageDropdown(el, pref);
  }

  function syncLanguageSelectors(doc) {
    if (!doc || typeof doc.getElementById !== 'function') return;
    var pref = getAppLanguagePreference();
    syncLanguageSelectElement(doc.getElementById('lang-select'), pref);
    syncLanguageSelectElement(doc.getElementById('fx-lang-select'), pref);
  }

  function parseVarsAttribute(el) {
    if (!el || typeof el.getAttribute !== 'function') return null;
    var raw = el.getAttribute('data-i18n-vars');
    if (!raw) return null;
    try {
      var parsed = JSON.parse(raw);
      return parsed && typeof parsed === 'object' ? parsed : null;
    } catch (_) {
      return null;
    }
  }

  function applyExplicitI18nAttributes(el, skipChecked) {
    if (!el || el.nodeType !== 1 || (!skipChecked && isSkippableElement(el))) return;
    if (typeof el.hasAttribute !== 'function') return;
    var hasAny = el.hasAttribute('data-i18n')
      || el.hasAttribute('data-i18n-placeholder')
      || el.hasAttribute('data-i18n-title')
      || el.hasAttribute('data-i18n-aria-label');
    if (!hasAny) return;
    var vars = parseVarsAttribute(el);

    var keyText = el.getAttribute('data-i18n');
    if (keyText) {
      if (el._i18nOrigText === undefined) el._i18nOrigText = el.textContent;
      var translatedText = t(keyText, vars, el._i18nOrigText);
      if (el.textContent !== translatedText) el.textContent = translatedText;
    }

    var keyPlaceholder = el.getAttribute('data-i18n-placeholder');
    if (keyPlaceholder) {
      if (el._i18nOrigPlaceholder === undefined) el._i18nOrigPlaceholder = el.getAttribute('placeholder') || '';
      var translatedPh = t(keyPlaceholder, vars, el._i18nOrigPlaceholder);
      if (el.getAttribute('placeholder') !== translatedPh) el.setAttribute('placeholder', translatedPh);
    }

    var keyTitle = el.getAttribute('data-i18n-title');
    if (keyTitle) {
      if (el._i18nOrigTitle === undefined) el._i18nOrigTitle = el.getAttribute('title') || '';
      var translatedTitle = t(keyTitle, vars, el._i18nOrigTitle);
      if (el.getAttribute('title') !== translatedTitle) el.setAttribute('title', translatedTitle);
    }

    var keyAria = el.getAttribute('data-i18n-aria-label');
    if (keyAria) {
      if (el._i18nOrigAriaLabel === undefined) el._i18nOrigAriaLabel = el.getAttribute('aria-label') || '';
      var translatedAria = t(keyAria, vars, el._i18nOrigAriaLabel);
      if (el.getAttribute('aria-label') !== translatedAria) el.setAttribute('aria-label', translatedAria);
    }
  }

  function applyAttributePhrase(el, attrName, origProp, lastProp, explicitAttr) {
    if (!el || typeof el.hasAttribute !== 'function' || !el.hasAttribute(attrName)) return;
    if (explicitAttr && el.hasAttribute(explicitAttr)) return;
    var current = el.getAttribute(attrName);
    if (!current || !current.trim()) return;
    if (el[origProp] === undefined || current !== el[lastProp]) {
      el[origProp] = current;
    }
    var nextVal = translateUiText(el[origProp]);
    if (nextVal !== current) {
      el.setAttribute(attrName, nextVal);
    }
    el[lastProp] = nextVal;
  }

  function applyPhraseAttributes(el, skipChecked) {
    if (!el || el.nodeType !== 1 || (!skipChecked && isSkippableElement(el))) return;
    applyAttributePhrase(el, 'placeholder', '_i18nOrigPlaceholder', '_i18nLastPlaceholder', 'data-i18n-placeholder');
    applyAttributePhrase(el, 'title', '_i18nOrigTitle', '_i18nLastTitle', 'data-i18n-title');
    applyAttributePhrase(el, 'aria-label', '_i18nOrigAriaLabel', '_i18nLastAriaLabel', 'data-i18n-aria-label');
  }

  function shouldSkipTextNode(node) {
    var parent = node && node.parentNode;
    if (!parent || parent.nodeType !== 1) return true;
    if (typeof parent.hasAttribute === 'function' && parent.hasAttribute('data-i18n')) return true;
    return isSkippableElement(parent);
  }

  function applyTextNodeTranslation(node, skipChecked) {
    if (!node || node.nodeType !== 3) return;
    if (!skipChecked && shouldSkipTextNode(node)) return;
    var raw = node.nodeValue;
    if (!raw || !raw.trim() || /^[\d\s:./\-+%#()]*$/.test(raw)) return;
    var parent = node.parentNode;
    if (skipChecked && parent && parent.nodeType === 1 && typeof parent.hasAttribute === 'function' && parent.hasAttribute('data-i18n')) {
      return;
    }
    if (node._i18nOrigText === undefined || raw !== node._i18nLastApplied) {
      node._i18nOrigText = raw;
      if (parent && parent.nodeType === 1 && parent.childNodes && parent.childNodes.length === 1) {
        parent._i18nOrigText = raw;
      }
    }
    var nextText = translateUiText(node._i18nOrigText);
    if (nextText !== raw) {
      node.nodeValue = nextText;
    }
    node._i18nLastApplied = nextText;
  }

  function walkAndTranslateSubtree(rootNode) {
    if (!rootNode) return;
    if (rootNode.nodeType === 3) {
      applyTextNodeTranslation(rootNode, true);
      return;
    }
    if (rootNode.nodeType !== 1) return;
    if (matchesSelfSkip(rootNode)) return;

    applyExplicitI18nAttributes(rootNode, true);
    applyPhraseAttributes(rootNode, true);

    var child = rootNode.firstChild;
    while (child) {
      var next = child.nextSibling;
      walkAndTranslateSubtree(child);
      child = next;
    }
  }

  function walkAndTranslate(rootNode) {
    if (!rootNode) return;
    if (rootNode.nodeType === 9) {
      rootNode = rootNode.body || rootNode.documentElement;
    }
    if (!rootNode) return;

    if (rootNode.nodeType === 3) {
      applyTextNodeTranslation(rootNode, false);
      return;
    }

    if (rootNode.nodeType !== 1) return;
    if (isSkippableElement(rootNode)) return;

    walkAndTranslateSubtree(rootNode);
  }

  function applyAppI18n(root, opts) {
    opts = opts || {};
    var doc = getDoc(root);
    var activeLang = getAppLanguage();
    ensureLocaleLoaded(activeLang);

    if (!opts.skipDocLang && doc && doc.documentElement) {
      doc.documentElement.lang = activeLang;
    }

    var target = root || (doc && (doc.body || doc.documentElement));
    if (!target) return;

    var prevApplying = isApplying;
    isApplying = true;
    try {
      walkAndTranslate(target);
      if (!opts.skipSelectorSync) {
        syncLanguageSelectors(doc);
      }
    } finally {
      isApplying = prevApplying;
      if (mutationObserver && typeof mutationObserver.takeRecords === 'function') {
        mutationObserver.takeRecords();
      }
    }
  }

  function setupBroadcastChannel() {
    if (broadcastChannel) return broadcastChannel;
    var BcCtor = win.BroadcastChannel || (typeof BroadcastChannel === 'function' ? BroadcastChannel : null);
    if (!BcCtor) return null;
    try {
      broadcastChannel = new BcCtor(CHANNEL_NAME);
      if (typeof broadcastChannel.addEventListener === 'function') {
        broadcastChannel.addEventListener('message', handleBroadcastMessage);
      } else {
        broadcastChannel.onmessage = handleBroadcastMessage;
      }
    } catch (_) {
      broadcastChannel = null;
    }
    return broadcastChannel;
  }

  function handleBroadcastMessage(event) {
    var data = event && event.data;
    if (!data || data.type !== 'language-change') return;
    var incomingPref = normalizePreference(data.preference);
    var currentPref = getAppLanguagePreference();
    var currentLang = getAppLanguage();
    if (incomingPref === currentPref && data.lang === currentLang) return;
    applyLanguageChange(incomingPref, { silent: true, broadcast: false });
  }

  function postLanguageBroadcast(pref, activeLang) {
    var ch = setupBroadcastChannel();
    if (!ch || typeof ch.postMessage !== 'function') return;
    try {
      ch.postMessage({
        type: 'language-change',
        preference: pref,
        lang: activeLang
      });
    } catch (_) {}
  }

  function dispatchLanguageChangeEvent(pref, activeLang) {
    if (typeof win.dispatchEvent !== 'function') return;
    var EventCtor = win.CustomEvent || (typeof CustomEvent === 'function' ? CustomEvent : null);
    if (!EventCtor) return;
    try {
      win.dispatchEvent(new EventCtor('mineradio:languagechange', {
        detail: { preference: pref, lang: activeLang }
      }));
    } catch (_) {}
  }

  function applyLanguageChange(lang, opts) {
    opts = opts || {};
    var pref = normalizePreference(lang);
    writeStoredPreference(pref);

    var activeLang = getAppLanguage();
    if (canFetchLocalesSync() && !localeCache.vi) {
      ensureLocaleLoaded('vi');
    }
    ensureLocaleLoaded(activeLang);

    var doc = getDoc();
    if (doc) {
      applyAppI18n(doc.body || doc.documentElement);
    }

    if (opts.broadcast !== false) {
      postLanguageBroadcast(pref, activeLang);
    }
    dispatchLanguageChangeEvent(pref, activeLang);

    if (!opts.silent && typeof win.showToast === 'function') {
      var langLabel = t('lang.' + (pref === 'auto' ? 'auto' : activeLang), activeLang);
      win.showToast(t('lang.label', 'Language') + ': ' + langLabel);
    }
    return activeLang;
  }

  function setAppLanguage(lang, silent) {
    return applyLanguageChange(lang, { silent: !!silent, broadcast: true });
  }

  function queueMutationTarget(node) {
    if (!node) return;
    if (pendingTargets) pendingTargets.add(node);
    else if (pendingTargetList.indexOf(node) < 0) pendingTargetList.push(node);
  }

  function takePendingTargets() {
    var items;
    if (pendingTargets) {
      items = Array.from(pendingTargets);
      pendingTargets.clear();
    } else {
      items = pendingTargetList.slice();
      pendingTargetList.length = 0;
    }
    return items;
  }

  function flushPendingMutations() {
    debounceTimer = null;
    var targets = takePendingTargets();
    if (!targets.length) return;
    for (var i = 0; i < targets.length; i += 1) {
      var node = targets[i];
      if (!node || node.isConnected === false) continue;
      if (node.nodeType === 3) {
        if (!shouldSkipTextNode(node)) {
          var prevApplying = isApplying;
          isApplying = true;
          try {
            applyTextNodeTranslation(node, true);
          } finally {
            isApplying = prevApplying;
            if (mutationObserver && typeof mutationObserver.takeRecords === 'function') {
              mutationObserver.takeRecords();
            }
          }
        }
      } else if (node.nodeType === 1) {
        applyAppI18n(node, { skipDocLang: true, skipSelectorSync: true });
      }
    }
  }

  function scheduleDebouncedApply() {
    if (debounceTimer) return;
    debounceTimer = setTimeout(flushPendingMutations, 50);
  }

  function attachMutationObserver() {
    var doc = getDoc();
    if (!doc || !doc.body || mutationObserver) return;
    var MoCtor = win.MutationObserver || (typeof MutationObserver === 'function' ? MutationObserver : null);
    if (!MoCtor) return;
    mutationObserver = new MoCtor(function (mutations) {
      if (isApplying) return;
      var queued = false;
      for (var i = 0; i < mutations.length; i += 1) {
        var m = mutations[i];
        if (m.type === 'childList') {
          var parentEl = m.target;
          if (!parentEl || parentEl.nodeType !== 1 || isSkippableElement(parentEl)) continue;
          var added = m.addedNodes;
          if (!added || !added.length) continue;
          for (var j = 0; j < added.length; j += 1) {
            var child = added[j];
            if (!child) continue;
            if (child.nodeType === 1) {
              if (!matchesSelfSkip(child)) {
                queueMutationTarget(child);
                queued = true;
              }
            } else if (child.nodeType === 3) {
              var txt = child.nodeValue;
              if (txt && txt.trim() && !/^[\d\s:./\-+%#()]*$/.test(txt)) {
                queueMutationTarget(child);
                queued = true;
              }
            }
          }
        } else if (m.type === 'characterData') {
          var textNode = m.target;
          if (!textNode || textNode.nodeType !== 3) continue;
          if (textNode.nodeValue === textNode._i18nLastApplied) continue;
          var rawText = textNode.nodeValue;
          if (!rawText || !rawText.trim() || /^[\d\s:./\-+%#()]*$/.test(rawText)) continue;
          if (!shouldSkipTextNode(textNode)) {
            queueMutationTarget(textNode);
            queued = true;
          }
        } else if (m.type === 'attributes') {
          var attrEl = m.target;
          if (!attrEl || attrEl.nodeType !== 1 || isSkippableElement(attrEl)) continue;
          var attrName = m.attributeName;
          var attrVal = typeof attrEl.getAttribute === 'function' ? attrEl.getAttribute(attrName) : '';
          if (!attrVal || !attrVal.trim()) continue;
          if (attrName === 'title' && attrVal === attrEl._i18nLastTitle) continue;
          if (attrName === 'placeholder' && attrVal === attrEl._i18nLastPlaceholder) continue;
          if (attrName === 'aria-label' && attrVal === attrEl._i18nLastAriaLabel) continue;
          queueMutationTarget(attrEl);
          queued = true;
        }
      }
      if (queued) scheduleDebouncedApply();
    });
    mutationObserver.observe(doc.body, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ['placeholder', 'title', 'aria-label']
    });
  }

  function bindRuntimeListeners() {
    var doc = getDoc();
    setupBroadcastChannel();

    if (typeof win.addEventListener === 'function') {
      win.addEventListener('storage', function (e) {
        if (!e || e.key !== STORAGE_KEY) return;
        applyLanguageChange(e.newValue || 'auto', { silent: true, broadcast: false });
      });
    }

    function onDomReady() {
      var readyDoc = getDoc();
      if (readyDoc) {
        applyAppI18n(readyDoc.body || readyDoc.documentElement);
      }
      attachMutationObserver();
    }

    if (doc) {
      if (doc.readyState === 'loading' && typeof doc.addEventListener === 'function') {
        doc.addEventListener('DOMContentLoaded', onDomReady);
      } else {
        onDomReady();
      }
    }
  }

  // Initial synchronous bootstrap
  registerLocale('en', EMBEDDED_FALLBACKS.en, 'embedded');
  registerLocale('vi', EMBEDDED_FALLBACKS.vi, 'embedded');
  if (canFetchLocalesSync()) {
    ensureLocaleLoaded('vi');
  }
  var initialLang = getAppLanguage();
  ensureLocaleLoaded(initialLang);

  var api = {
    STORAGE_KEY: STORAGE_KEY,
    CHANNEL_NAME: CHANNEL_NAME,
    SUPPORTED_LANGS: SUPPORTED_PREFS.slice(),
    SUPPORTED_LOCALES: SUPPORTED_LOCALES.slice(),
    detectBrowserLanguage: detectBrowserLanguage,
    getAppLanguage: getAppLanguage,
    getAppLanguagePreference: getAppLanguagePreference,
    setAppLanguage: setAppLanguage,
    t: t,
    translateUiText: translateUiText,
    applyAppI18n: applyAppI18n,
    registerLocale: registerLocale,
    getLoadedLocale: function (lang) { return localeCache[lang] || null; },
    clearCache: function () {
      localeCache = Object.create(null);
      localeSource = Object.create(null);
      normalizedPhraseIndexCache = Object.create(null);
      reversePhraseMap = Object.create(null);
      registerLocale('en', EMBEDDED_FALLBACKS.en, 'embedded');
      registerLocale('vi', EMBEDDED_FALLBACKS.vi, 'embedded');
    }
  };

  win.MR_I18N = api;
  win.I18N_SUPPORTED_LANGS = SUPPORTED_PREFS.slice();
  win.getAppLanguage = getAppLanguage;
  win.getAppLanguagePreference = getAppLanguagePreference;
  win.setAppLanguage = setAppLanguage;
  win.t = t;
  win.translateUiText = translateUiText;
  win.applyAppI18n = applyAppI18n;

  bindRuntimeListeners();
})(typeof window !== 'undefined' ? window : globalThis);
