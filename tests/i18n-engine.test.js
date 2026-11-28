'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const appRoot = path.resolve(__dirname, '..');
const localesDir = path.join(appRoot, 'public', 'locales');
const i18nModulePath = path.join(appRoot, 'public', 'js', 'modules', '00-state', '00a-i18n.js');
const SUPPORTED_LOCALES = ['en', 'vi', 'ja', 'ko', 'zh', 'es'];

function flattenLeafPaths(obj, prefix = []) {
  const paths = [];
  for (const [k, v] of Object.entries(obj)) {
    const next = [...prefix, k];
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      paths.push(...flattenLeafPaths(v, next));
    } else {
      paths.push(next);
    }
  }
  return paths.sort((a, b) => a.join('\0').localeCompare(b.join('\0')));
}

function getAtPath(obj, segments) {
  let cur = obj;
  for (const s of segments) cur = cur[s];
  return cur;
}

function createMockDom() {
  class MockNode {
    constructor(nodeType) {
      this.nodeType = nodeType;
      this.parentNode = null;
      this.childNodes = [];
    }
    get firstChild() { return this.childNodes[0] || null; }
    get nextSibling() {
      if (!this.parentNode) return null;
      const idx = this.parentNode.childNodes.indexOf(this);
      return idx >= 0 && idx + 1 < this.parentNode.childNodes.length ? this.parentNode.childNodes[idx + 1] : null;
    }
    appendChild(child) {
      child.parentNode = this;
      this.childNodes.push(child);
      return child;
    }
  }

  class MockText extends MockNode {
    constructor(text) {
      super(3);
      this.nodeValue = String(text);
    }
  }

  class MockElement extends MockNode {
    constructor(tagName, attrs = {}) {
      super(1);
      this.tagName = String(tagName).toUpperCase();
      this.attributes = Object.create(null);
      this.classListSet = new Set();
      this.listeners = Object.create(null);
      this.id = '';
      this.value = '';
      for (const [k, v] of Object.entries(attrs)) {
        this.setAttribute(k, v);
      }
    }
    get ownerDocument() { return doc; }
    get className() { return [...this.classListSet].join(' '); }
    setAttribute(name, value) {
      const strVal = String(value);
      this.attributes[name] = strVal;
      if (name === 'id') this.id = strVal;
      if (name === 'value') this.value = strVal;
      if (name === 'class') {
        this.classListSet = new Set(strVal.split(/\s+/).filter(Boolean));
      }
    }
    getAttribute(name) {
      return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null;
    }
    hasAttribute(name) {
      return Object.prototype.hasOwnProperty.call(this.attributes, name);
    }
    get textContent() {
      return this.childNodes.map((c) => (c.nodeType === 3 ? c.nodeValue : c.textContent)).join('');
    }
    set textContent(val) {
      this.childNodes = [];
      if (val !== '' && val != null) {
        this.appendChild(new MockText(String(val)));
      }
    }
    addEventListener(type, fn) {
      if (!this.listeners[type]) this.listeners[type] = [];
      this.listeners[type].push(fn);
    }
    matches(selectorList) {
      const parts = String(selectorList).split(',').map((s) => s.trim()).filter(Boolean);
      return parts.some((sel) => {
        if (sel.startsWith('#')) return this.id === sel.slice(1);
        if (sel.startsWith('.')) return this.classListSet.has(sel.slice(1));
        if (sel.startsWith('[') && sel.endsWith(']')) {
          return this.hasAttribute(sel.slice(1, -1));
        }
        return this.tagName === sel.toUpperCase();
      });
    }
    closest(selectorList) {
      let cur = this;
      while (cur && cur.nodeType === 1) {
        if (cur.matches(selectorList)) return cur;
        cur = cur.parentNode;
      }
      return null;
    }
  }

  function findById(node, id) {
    if (!node || node.nodeType !== 1) return null;
    if (node.id === id) return node;
    for (const c of node.childNodes) {
      const hit = findById(c, id);
      if (hit) return hit;
    }
    return null;
  }

  const html = new MockElement('html', { lang: 'vi' });
  const body = new MockElement('body');
  html.appendChild(body);

  const doc = {
    nodeType: 9,
    readyState: 'complete',
    documentElement: html,
    body,
    listeners: Object.create(null),
    createElement(tag, attrs) { return new MockElement(tag, attrs); },
    createTextNode(text) { return new MockText(text); },
    getElementById(id) { return findById(html, id); },
    addEventListener(type, fn) {
      if (!this.listeners[type]) this.listeners[type] = [];
      this.listeners[type].push(fn);
    }
  };

  return { doc, MockElement, MockText };
}

function loadI18nInVm(options = {}) {
  const source = fs.readFileSync(i18nModulePath, 'utf8');
  const store = Object.create(null);
  if (options.initialLangPref) store['mineradio.lang'] = options.initialLangPref;
  const broadcastSent = [];
  const { doc, MockElement, MockText } = createMockDom();
  if (options.setupDom) options.setupDom(doc, MockElement, MockText);

  class MockXMLHttpRequest {
    open(method, url, asyncFlag) {
      this._url = url;
      this._async = asyncFlag;
    }
    send() {
      if (options.offline) {
        this.status = 0;
        this.responseText = '';
        throw new Error('OFFLINE');
      }
      const m = /^\/locales\/([a-z]{2})\.json$/i.exec(String(this._url || ''));
      if (!m) {
        this.status = 404;
        this.responseText = '';
        return;
      }
      const fp = path.join(localesDir, `${m[1].toLowerCase()}.json`);
      if (!fs.existsSync(fp)) {
        this.status = 404;
        this.responseText = '';
        return;
      }
      this.status = 200;
      this.responseText = fs.readFileSync(fp, 'utf8');
    }
  }

  class MockBroadcastChannel {
    constructor(name) {
      this.name = name;
      this._listeners = [];
    }
    addEventListener(type, fn) {
      if (type === 'message') this._listeners.push(fn);
    }
    postMessage(data) {
      broadcastSent.push({ channel: this.name, data });
    }
  }

  const sandbox = {
    console,
    setTimeout,
    clearTimeout,
    JSON,
    Object,
    Array,
    String,
    Math,
    document: doc,
    navigator: {
      language: options.navigatorLanguage !== undefined ? options.navigatorLanguage : 'en-US',
      languages: options.navigatorLanguages || [options.navigatorLanguage || 'en-US']
    },
    location: { protocol: options.protocol || 'http:' },
    localStorage: {
      getItem(k) { return Object.prototype.hasOwnProperty.call(store, k) ? store[k] : null; },
      setItem(k, v) { store[k] = String(v); },
      removeItem(k) { delete store[k]; }
    },
    XMLHttpRequest: MockXMLHttpRequest,
    BroadcastChannel: MockBroadcastChannel,
    MutationObserver: class MockMutationObserver {
      observe() {}
      takeRecords() { return []; }
      disconnect() {}
    },
    CustomEvent: class MockCustomEvent {
      constructor(type, init) {
        this.type = type;
        this.detail = init && init.detail;
      }
    },
    window: null
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.listeners = [];
  sandbox.addEventListener = (t, fn) => { sandbox.listeners.push({ t, fn }); };
  sandbox.dispatchEvent = () => {};

  vm.runInNewContext(source, sandbox, { filename: i18nModulePath });
  return { window: sandbox, document: doc, store, broadcastSent };
}

test('all 6 locale JSON files are valid, non-empty, and maintain 100% key and phrases parity', () => {
  const parsed = {};
  for (const lang of SUPPORTED_LOCALES) {
    const filePath = path.join(localesDir, `${lang}.json`);
    assert.ok(fs.existsSync(filePath), `Missing locale file: ${filePath}`);
    const raw = fs.readFileSync(filePath, 'utf8');
    parsed[lang] = JSON.parse(raw);
    assert.equal(parsed[lang].meta.code, lang);
    assert.ok(parsed[lang].phrases && typeof parsed[lang].phrases === 'object');
    assert.ok(Object.keys(parsed[lang].phrases).length >= 500, `Expected rich phrases map in ${lang}.json`);
  }

  const basePaths = flattenLeafPaths(parsed.en);
  const baseKeyLabels = basePaths.map((p) => p.join('.'));
  const basePhrases = Object.keys(parsed.en.phrases).sort();

  for (const lang of SUPPORTED_LOCALES) {
    const paths = flattenLeafPaths(parsed[lang]);
    assert.deepEqual(paths.map((p) => p.join('.')), baseKeyLabels, `Key mismatch in ${lang}.json`);
    const phraseKeys = Object.keys(parsed[lang].phrases).sort();
    assert.deepEqual(phraseKeys, basePhrases, `Phrases key mismatch in ${lang}.json`);

    for (const segments of paths) {
      const cur = getAtPath(parsed[lang], segments);
      assert.equal(typeof cur, 'string', `Expected string value for ${lang}.${segments.join('.')}`);
      assert.ok(cur.trim().length > 0, `Empty translation for ${lang}.${segments.join('.')}`);
    }
  }
});

test('auto-detection maps navigator.language accurately with English default for unknown locales', () => {
  const cases = [
    ['en-US', 'en'],
    ['en-GB', 'en'],
    ['vi-VN', 'vi'],
    ['vi', 'vi'],
    ['ja-JP', 'ja'],
    ['ja', 'ja'],
    ['ko-KR', 'ko'],
    ['ko', 'ko'],
    ['zh-CN', 'zh'],
    ['zh-TW', 'zh'],
    ['es-MX', 'es'],
    ['es-ES', 'es'],
    ['fr-FR', 'en'],
    ['de-DE', 'en'],
    ['', 'en']
  ];

  for (const [navLang, expected] of cases) {
    const env = loadI18nInVm({ navigatorLanguage: navLang });
    assert.equal(env.window.getAppLanguagePreference(), 'auto');
    assert.equal(env.window.getAppLanguage(), expected, `Expected ${navLang} -> ${expected}`);
    assert.equal(env.document.documentElement.lang, expected);
  }
});

test('t() resolves hierarchical keys, interpolates variables, and handles fallback cleanly', () => {
  const env = loadI18nInVm({ navigatorLanguage: 'en-US' });
  const { t, setAppLanguage } = env.window;

  assert.equal(t('search.placeholder'), 'Search songs, artists...');
  assert.equal(t('missing.key', { n: 3 }, 'Fallback {n} items'), 'Fallback 3 items');
  assert.equal(t('missing.only'), 'missing.only');

  env.window.MR_I18N.registerLocale('en', Object.assign({}, env.window.MR_I18N.getLoadedLocale('en'), {
    greeting: 'Hello {name}, {{count}} tracks'
  }));
  assert.equal(t('greeting', { name: 'Khanh', count: 12 }), 'Hello Khanh, 12 tracks');

  setAppLanguage('vi', true);
  assert.equal(t('search.placeholder'), 'Tìm bài hát, nghệ sĩ...');
  setAppLanguage('ja', true);
  assert.equal(t('fx.tabs.lyrics'), '歌詞');
  setAppLanguage('ko', true);
  assert.equal(t('fx.tabs.lyrics'), '가사');
  setAppLanguage('zh', true);
  assert.equal(t('fx.tabs.lyrics'), '歌词');
  setAppLanguage('es', true);
  assert.equal(t('fx.tabs.lyrics'), 'Letras');
});

test('offline/file: protocol falls back gracefully to embedded en/vi strings', () => {
  const env = loadI18nInVm({ protocol: 'file:', offline: true, navigatorLanguage: 'en-US' });
  assert.equal(env.window.getAppLanguage(), 'en');
  assert.equal(env.window.t('search.placeholder'), 'Search songs, artists...');
  assert.equal(env.window.translateUiText('Tìm bài hát, nghệ sĩ...'), 'Search songs, artists...');
  env.window.setAppLanguage('vi', true);
  assert.equal(env.window.translateUiText('Search songs, artists...'), 'Tìm bài hát, nghệ sĩ...');
});

test('lossless multi-switch (en -> ja -> ko -> vi -> es) preserves originals and skips track metadata', () => {
  let refs = {};
  const env = loadI18nInVm({
    navigatorLanguage: 'en-US',
    setupDom(doc, MockElement) {
      const body = doc.body;

      const searchInput = new MockElement('input', {
        id: 'search-input',
        placeholder: 'Tìm bài hát, nghệ sĩ...'
      });
      const homeBtn = new MockElement('button', {
        id: 'home-btn',
        title: 'Về trang chủ',
        'aria-label': 'Về trang chủ'
      });
      homeBtn.textContent = 'Tiếp tục phát';

      const explicitKeyEl = new MockElement('span', { 'data-i18n': 'fx.title' });
      explicitKeyEl.textContent = 'Bảng điều khiển hiệu ứng';

      const explicitAttrEl = new MockElement('input', {
        'data-i18n-placeholder': 'search.placeholderSpotify',
        'data-i18n-title': 'window.minimize',
        'data-i18n-aria-label': 'window.close'
      });

      const songTitle = new MockElement('div', { class: 'sr-title' });
      songTitle.textContent = 'Tắt'; // intentionally matches a real Vietnamese UI word to verify skipping!
      const artistName = new MockElement('div', { id: 'thumb-artist' });
      artistName.textContent = 'Hàng đợi';
      const skipContainer = new MockElement('div', { 'data-i18n-skip': '1' });
      const skipChild = new MockElement('span');
      skipChild.textContent = 'Tiếp tục phát';
      skipContainer.appendChild(skipChild);
      const scriptEl = new MockElement('script');
      scriptEl.textContent = 'Tiếp tục phát';

      const langSelect = new MockElement('select', { id: 'lang-select' });
      const fxLangSelect = new MockElement('select', { id: 'fx-lang-select' });
      for (const code of ['auto', 'en', 'vi', 'ja', 'ko', 'zh', 'es']) {
        const o1 = new MockElement('option', { value: code });
        o1.textContent = code;
        langSelect.appendChild(o1);
        const o2 = new MockElement('option', { value: code });
        o2.textContent = code;
        fxLangSelect.appendChild(o2);
      }

      body.appendChild(searchInput);
      body.appendChild(homeBtn);
      body.appendChild(explicitKeyEl);
      body.appendChild(explicitAttrEl);
      body.appendChild(songTitle);
      body.appendChild(artistName);
      body.appendChild(skipContainer);
      body.appendChild(scriptEl);
      body.appendChild(langSelect);
      body.appendChild(fxLangSelect);

      refs = {
        searchInput,
        homeBtn,
        explicitKeyEl,
        explicitAttrEl,
        songTitle,
        artistName,
        skipChild,
        scriptEl,
        langSelect,
        fxLangSelect
      };
    }
  });

  const { setAppLanguage, getAppLanguage, getAppLanguagePreference } = env.window;
  const jaDict = JSON.parse(fs.readFileSync(path.join(localesDir, 'ja.json'), 'utf8'));
  const koDict = JSON.parse(fs.readFileSync(path.join(localesDir, 'ko.json'), 'utf8'));
  const viDict = JSON.parse(fs.readFileSync(path.join(localesDir, 'vi.json'), 'utf8'));
  const esDict = JSON.parse(fs.readFileSync(path.join(localesDir, 'es.json'), 'utf8'));

  // Initial state: auto -> en
  assert.equal(getAppLanguage(), 'en');
  assert.equal(getAppLanguagePreference(), 'auto');
  assert.equal(refs.searchInput.getAttribute('placeholder'), 'Search songs, artists...');
  assert.equal(refs.homeBtn.textContent, 'Continue playing');
  assert.equal(refs.homeBtn.getAttribute('title'), 'Back to Home');
  assert.equal(refs.homeBtn.getAttribute('aria-label'), 'Back to Home');
  assert.equal(refs.explicitKeyEl.textContent, 'Visual FX Console');
  assert.equal(refs.langSelect.value, 'auto');
  assert.equal(refs.fxLangSelect.value, 'auto');

  // Originals preserved
  assert.equal(refs.homeBtn._i18nOrigText, 'Tiếp tục phát');
  assert.equal(refs.homeBtn._i18nOrigTitle, 'Về trang chủ');
  assert.equal(refs.searchInput._i18nOrigPlaceholder, 'Tìm bài hát, nghệ sĩ...');

  // Skipped metadata/containers remain untouched
  assert.equal(refs.songTitle.textContent, 'Tắt');
  assert.equal(refs.artistName.textContent, 'Hàng đợi');
  assert.equal(refs.skipChild.textContent, 'Tiếp tục phát');
  assert.equal(refs.scriptEl.textContent, 'Tiếp tục phát');

  // Switch en -> ja -> ko -> vi -> es
  const sequence = [
    ['ja', jaDict],
    ['ko', koDict],
    ['vi', viDict],
    ['es', esDict]
  ];

  for (const [lang, dict] of sequence) {
    setAppLanguage(lang, false);
    assert.equal(getAppLanguage(), lang);
    assert.equal(getAppLanguagePreference(), lang);
    assert.equal(env.store['mineradio.lang'], lang);
    assert.equal(env.document.documentElement.lang, lang);
    assert.equal(refs.langSelect.value, lang);
    assert.equal(refs.fxLangSelect.value, lang);

    assert.equal(refs.searchInput.getAttribute('placeholder'), dict.phrases['Tìm bài hát, nghệ sĩ...']);
    assert.equal(refs.homeBtn.textContent, dict.phrases['Tiếp tục phát']);
    assert.equal(refs.homeBtn.getAttribute('title'), dict.phrases['Về trang chủ']);
    assert.equal(refs.homeBtn.getAttribute('aria-label'), dict.phrases['Về trang chủ']);
    assert.equal(refs.explicitKeyEl.textContent, dict.fx.title);
    assert.equal(refs.explicitAttrEl.getAttribute('placeholder'), dict.search.placeholderSpotify);
    assert.equal(refs.explicitAttrEl.getAttribute('title'), dict.window.minimize);
    assert.equal(refs.explicitAttrEl.getAttribute('aria-label'), dict.window.close);

    // Track metadata remains untouched through every switch
    assert.equal(refs.songTitle.textContent, 'Tắt');
    assert.equal(refs.artistName.textContent, 'Hàng đợi');
    assert.equal(refs.skipChild.textContent, 'Tiếp tục phát');
  }

  // BroadcastChannel emitted language changes
  assert.ok(env.broadcastSent.length >= 4);
  const lastBroadcast = JSON.parse(JSON.stringify(env.broadcastSent[env.broadcastSent.length - 1]));
  assert.equal(lastBroadcast.channel, 'mineradio-i18n');
  assert.deepEqual(lastBroadcast.data, {
    type: 'language-change',
    preference: 'es',
    lang: 'es'
  });
});

test('MutationObserver batches only mutated targets and ignores #time-display, #progress-bar, canvas, and svg', async () => {
  let moCallback = null;
  let refs = {};
  const source = fs.readFileSync(i18nModulePath, 'utf8');
  const { doc, MockElement, MockText } = createMockDom();
  const timeDisplay = new MockElement('div', { id: 'time-display' });
  timeDisplay.textContent = '0:01 / 3:45';
  const progressBar = new MockElement('div', { id: 'progress-bar' });
  const canvasEl = new MockElement('canvas');
  const dynamicBtn = new MockElement('button');
  dynamicBtn.textContent = 'Tiếp tục phát';
  doc.body.appendChild(timeDisplay);
  doc.body.appendChild(progressBar);
  doc.body.appendChild(canvasEl);
  doc.body.appendChild(dynamicBtn);
  refs = { timeDisplay, progressBar, canvasEl, dynamicBtn };

  const store = Object.create(null);
  class MockXMLHttpRequest {
    open(_m, url) { this._url = url; }
    send() {
      const m = /^\/locales\/([a-z]{2})\.json$/i.exec(String(this._url || ''));
      const fp = m && path.join(localesDir, `${m[1].toLowerCase()}.json`);
      if (!fp || !fs.existsSync(fp)) { this.status = 404; this.responseText = ''; return; }
      this.status = 200;
      this.responseText = fs.readFileSync(fp, 'utf8');
    }
  }
  const sandbox = {
    console, setTimeout, clearTimeout, JSON, Object, Array, String, Math, Set,
    document: doc,
    navigator: { language: 'en-US', languages: ['en-US'] },
    location: { protocol: 'http:' },
    localStorage: {
      getItem(k) { return Object.prototype.hasOwnProperty.call(store, k) ? store[k] : null; },
      setItem(k, v) { store[k] = String(v); }
    },
    XMLHttpRequest: MockXMLHttpRequest,
    MutationObserver: class {
      constructor(cb) { moCallback = cb; }
      observe() {}
      takeRecords() { return []; }
      disconnect() {}
    },
    window: null
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.addEventListener = () => {};
  sandbox.dispatchEvent = () => {};

  vm.runInNewContext(source, sandbox, { filename: i18nModulePath });
  assert.equal(typeof moCallback, 'function');
  assert.equal(refs.dynamicBtn.textContent, 'Continue playing');

  // Simulate #time-display tick + #progress-bar style + canvas childList (all must be ignored)
  let walkCount = 0;
  const origMatches = refs.dynamicBtn.matches.bind(refs.dynamicBtn);
  refs.dynamicBtn.matches = (...args) => { walkCount += 1; return origMatches(...args); };

  refs.timeDisplay.firstChild.nodeValue = '0:02 / 3:45';
  moCallback([
    { type: 'characterData', target: refs.timeDisplay.firstChild },
    { type: 'childList', target: refs.progressBar, addedNodes: [new MockElement('div')] },
    { type: 'childList', target: refs.canvasEl, addedNodes: [new MockText('noise')] }
  ]);
  await new Promise((r) => setTimeout(r, 80));
  assert.equal(walkCount, 0, 'Timer/progress/canvas mutations must not trigger DOM walk');

  // Now simulate adding a dynamic toast/button in document.body -> only the added node translates
  const newModalBtn = new MockElement('button');
  newModalBtn.textContent = 'Đóng';
  doc.body.appendChild(newModalBtn);
  moCallback([{ type: 'childList', target: doc.body, addedNodes: [newModalBtn] }]);
  await new Promise((r) => setTimeout(r, 80));
  assert.equal(newModalBtn.textContent, 'Close');
  assert.equal(walkCount, 0, 'Targeted mutation flush must not re-walk unrelated siblings');
});
