'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const appRoot = path.resolve(__dirname, '..');

function read(relativePath) {
  return fs.readFileSync(path.join(appRoot, relativePath), 'utf8');
}

const serverText = read('server.js');
const updateUiText = read('public/js/modules/08-account/00-update-preview.js');
const htmlText = read('public/index.html');
const packageData = JSON.parse(read('package.json'));

test('release update metadata disables upstream auto-update and keeps UI hooks intact', () => {
  assert.equal(packageData.version, '3.0.0');
  assert.equal(packageData.mineradio.update.disabled, true);
  assert.equal(packageData.mineradio.update.provider, 'none');
  assert.equal(packageData.mineradio.update.preview, false);
  assert.match(serverText, /pn === '\/api\/update\/latest'/);
  assert.match(serverText, /disabled:\s*true/);
  assert.match(htmlText, /id="update-modal-version"[^>]*>v3\.0\.0</);
  assert.match(htmlText, /id="update-download-sources"/);
});

test('removed local update routes stay disabled and their workers stay absent', () => {
  assert.match(serverText, /pn === '\/api\/update\/download'/);
  assert.match(serverText, /pn === '\/api\/update\/patch'/);
  assert.match(serverText, /error:\s*'UPDATE_EXTERNAL_ONLY'/);
  assert.match(serverText, /\},\s*410\);/);
  assert.doesNotMatch(serverText, /startUpdateDownloadJob/);
  assert.doesNotMatch(serverText, /startUpdatePatchJob/);
  assert.doesNotMatch(serverText, /updateDownloadJobs/);
  assert.doesNotMatch(serverText, /PATCH_ALLOWED/);
  assert.doesNotMatch(serverText, /UPDATE_DOWNLOAD_DIR/);
  assert.doesNotMatch(serverText, /pickPatchAsset/);
});

test('renderer opens only HTTPS external pages without local installer or patch calls', () => {
  assert.match(updateUiText, /desktopWindow\.openUpdatePage\(target\)/);
  assert.match(updateUiText, /new URL\(raw\)\.protocol === 'https:'/);
  assert.match(updateUiText, /function openUpdateDownloadSource\(index\)/);
  assert.match(updateUiText, /Array\.isArray\(release\.downloadPages\)/);
  assert.match(updateUiText, /Array\.isArray\(data\.downloadPages\)/);
  assert.match(updateUiText, /explicitPages === null/);
  assert.match(updateUiText, /update-download-source/);
  assert.match(updateUiText, /Ứng dụng không tự tải hoặc vá cục bộ/);
  assert.doesNotMatch(updateUiText, /\/api\/update\/download/);
  assert.doesNotMatch(updateUiText, /\/api\/update\/patch/);
  assert.doesNotMatch(updateUiText, /openUpdateInstaller/);
});
