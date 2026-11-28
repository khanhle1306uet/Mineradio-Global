'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const test = require('node:test');

const root = path.resolve(__dirname, '..');
const serverSource = fs.readFileSync(path.join(root, 'server.js'), 'utf8');
const uiSource = fs.readFileSync(path.join(root, 'public/js/modules/08-account/00-update-preview.js'), 'utf8');
const releaseUrl = 'https://example.invalid/releases/v2.2.0';
const oldUrl = 'https://example.invalid/retired-download';
const pages = [
  { label: 'Liên kết mới 1', url: 'https://example.invalid/current-first' },
  { label: 'Liên kết mới 2', url: 'https://example.invalid/current-second' },
];
const notice = 'Bản cập nhật này đã thay đổi địa chỉ phân phối, vui lòng dùng liên kết mới; đường dẫn cũ không còn được bảo trì.';

function rendererHarness() {
  const nodes = {
    'update-list': { innerHTML: '' },
    'update-hero-main': { textContent: '' },
    'update-footnote': { textContent: '' },
  };
  const opened = [];
  const context = vm.createContext({
    URL,
    updatePreviewState: { currentVersion: '2.1.0', selectedDownloadPageIndex: 0 },
    document: {
      getElementById: id => nodes[id] || null,
      querySelector: () => null,
      querySelectorAll: () => [],
    },
    window: { desktopWindow: { openUpdatePage: async url => { opened.push(url); return { ok: true }; } } },
    escHtml: text => String(text).replace(/</g, '&lt;').replace(/>/g, '&gt;'),
    showToast() {},
    setTimeout: () => 1,
  });
  vm.runInContext(uiSource, context);
  return { context, nodes, opened };
}

test('renderer rejects non-HTTPS download pages while normalizing valid HTTPS pages', () => {
  const { context } = rendererHarness();
  const normalized = context.normalizeUpdateDownloadPages([
    { label: 'An toàn 1', url: 'https://example.invalid/one' },
    { label: 'Không an toàn', url: 'http://example.invalid/insecure' },
    { label: 'Javascript', url: 'javascript:alert(1)' },
    { label: 'Trùng lặp', url: 'https://example.invalid/one' },
    { label: 'An toàn 2', url: 'https://example.invalid/two' },
  ]);
  assert.deepEqual(JSON.parse(JSON.stringify(normalized)), [
    { label: 'An toàn 1', url: 'https://example.invalid/one' },
    { label: 'An toàn 2', url: 'https://example.invalid/two' },
  ]);
});

test('explicit empty or unsafe page list retires legacy sources while legacy single-page responses stay compatible', () => {
  const { context } = rendererHarness();
  for (const downloadPages of [[], [{ url: 'http://example.invalid/unsafe' }]]) {
    context.applyLatestUpdateInfo({
      latestVersion: '2.2.0',
      updateAvailable: true,
      release: { htmlUrl: releaseUrl, downloadPages, externalUrl: oldUrl },
    });
    assert.equal(context.currentUpdateDownloadPages().length, 0);
    assert.equal(context.updatePreviewState.externalUrl, '');
    assert.equal(context.updatePreviewState.downloadPageUrl, releaseUrl);
    assert.equal(context.currentUpdatePageUrl(), releaseUrl);
  }
  context.applyLatestUpdateInfo({
    latestVersion: '2.2.0',
    updateAvailable: true,
    release: { htmlUrl: releaseUrl, externalUrl: oldUrl },
  });
  assert.equal(context.currentUpdateDownloadPages().length, 1);
  assert.equal(context.currentUpdatePageUrl(), oldUrl);
});

test('renderer replaces three old sources with two latest sources and opens only the selected new page', async () => {
  const { context, nodes, opened } = rendererHarness();
  context.applyLatestUpdateInfo({ updateAvailable: true, release: {
    htmlUrl: releaseUrl, downloadPages: [0, 1, 2].map(index => ({ url: oldUrl + '/' + index })), notes: ['Thông báo cũ'],
  } });
  context.updatePreviewState.selectedDownloadPageIndex = 2;
  context.applyLatestUpdateInfo({ latestVersion: '2.2.0', updateAvailable: true, release: {
    htmlUrl: releaseUrl, downloadPages: pages, externalUrl: oldUrl, downloadPageUrl: oldUrl,
    summary: notice, notes: [notice],
  } });
  assert.equal(context.currentUpdateDownloadPages().length, 2);
  assert.equal(context.updatePreviewState.selectedDownloadPageIndex, 0);
  assert.equal(context.currentUpdatePageUrl(), pages[0].url);
  assert.equal(context.currentUpdatePageUrl(1), pages[1].url);
  assert.equal(context.updatePreviewState.externalUrl, pages[0].url);
  assert.equal(context.updatePreviewState.downloadPageUrl, pages[0].url);
  assert.equal(nodes['update-hero-main'].textContent, notice);
  assert.match(nodes['update-list'].innerHTML, /Bản cập nhật này đã thay đổi địa chỉ phân phối/);
  assert.doesNotMatch(nodes['update-list'].innerHTML, /Thông báo cũ/);
  assert.match(nodes['update-footnote'].textContent, /Ứng dụng không tự tải hoặc vá cục bộ/);
  await context.openUpdateDownloadSource(1);
  assert.deepEqual(opened, [pages[1].url]);
});

test('renderer clears retired sources and previous notes when the next payload omits the announcement', () => {
  const { context, nodes } = rendererHarness();
  context.applyLatestUpdateInfo({ updateAvailable: true, release: { downloadPages: pages, notes: ['Thông báo cũ'] } });
  context.applyLatestUpdateInfo({ updateAvailable: true, release: {
    htmlUrl: releaseUrl, downloadPages: [], externalUrl: oldUrl, downloadPageUrl: oldUrl,
  } });
  assert.equal(context.currentUpdateDownloadPages().length, 0);
  assert.equal(context.currentUpdatePageUrl(), releaseUrl);
  assert.equal(context.updatePreviewState.externalUrl, '');
  assert.equal(context.updatePreviewState.notes.length, 0);
  assert.doesNotMatch(nodes['update-list'].innerHTML, /Thông báo cũ/);
});

test('renderer honors disabled update metadata from the localized server', () => {
  const { context } = rendererHarness();
  context.applyLatestUpdateInfo({
    currentVersion: '2.2.0',
    latestVersion: '2.2.0',
    updateAvailable: false,
    disabled: true,
    configured: false,
    message: 'Chế độ tự động cập nhật từ repo gốc đã tắt.',
  });
  assert.equal(context.updatePreviewState.updateAvailable, false);
  assert.equal(context.updatePreviewState.preview, false);
  assert.match(serverSource, /disabled:\s*true/);
});
