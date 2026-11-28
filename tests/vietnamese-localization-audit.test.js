'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const appRoot = path.resolve(__dirname, '..');

const TEXT_EXTENSIONS = new Set(['.js', '.html', '.css', '.json', '.nsh', '.md', '.txt', '.svg']);
const EXCLUDED_DIRS = new Set(['vendor', 'node_modules', '.git', 'dist', 'dist-internal-beta']);

function collectAuditFiles() {
  const files = [];
  const walk = (dir) => {
    if (!fs.existsSync(dir)) return;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (EXCLUDED_DIRS.has(entry.name)) continue;
      const fullPath = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        walk(fullPath);
      } else if (TEXT_EXTENSIONS.has(path.extname(entry.name).toLowerCase())) {
        files.push(fullPath);
      }
    }
  };

  walk(path.join(appRoot, 'public'));
  walk(path.join(appRoot, 'desktop'));
  walk(path.join(appRoot, 'cuefield'));

  const buildDir = path.join(appRoot, 'build');
  if (fs.existsSync(buildDir)) {
    for (const entry of fs.readdirSync(buildDir, { withFileTypes: true })) {
      if (entry.isFile() && entry.name.endsWith('.nsh')) {
        files.push(path.join(buildDir, entry.name));
      }
    }
  }

  for (const rootFile of [
    'server.js',
    'ytmusic-api.js',
    'soundcloud-api.js',
    'nct-api.js',
    'lrclib-api.js',
    'providers-registry.js',
    'spotify-api.js',
    'package.json',
    'electron-builder.internal-beta.json',
  ]) {
    const fullPath = path.join(appRoot, rootFile);
    if (fs.existsSync(fullPath)) files.push(fullPath);
  }

  return [...new Set(files)].sort();
}

function isCjkCodePoint(codePoint) {
  return (codePoint >= 0x3400 && codePoint <= 0x9fff)
    || (codePoint >= 0xf900 && codePoint <= 0xfaff)
    || (codePoint >= 0x20000 && codePoint <= 0x2ebef);
}

function isAllowlistedLocaleCjkFile(relPath) {
  return relPath === 'public/locales/ja.json' || relPath === 'public/locales/zh.json';
}

function isAllowlistedCjkRegexLine(relPath, line) {
  if (isAllowlistedLocaleCjkFile(relPath)) return true;
  // Known legitimate CJK Unicode detection regexes
  if (relPath === 'cuefield/lyric-link.js' && /\\u3400-\\u9fff/.test(line)) return true;
  if (relPath === 'public/js/modules/02-visual/14-stage-lyrics-rendering.js' && /\[\\u3400-\\u9fff/.test(line)) return true;
  if (relPath === 'public/js/modules/06-lyrics/00-lyrics-fetch-parse.js' && /\[\\u3400-\\u9fff/.test(line)) return true;
  if (relPath === 'public/js/modules/01-scene/02-beat-camera-runtime.js'
    && /^\s*if\s*\(\/\(\?:\\u65e5\\u843d\\u5927\\u9053\|sunsetboulevard\)\/\.test\(label\)\)/.test(line)) {
    return true;
  }
  if (relPath === 'desktop/wallpaper-engine-library.js'
    && /^\s*const\s+(?:AUDIO_PROPERTY_HINT|AUDIO_STANDALONE_LABEL|AUDIO_VISUAL_HINT|AUDIO_DECIBEL_HINT|AUDIO_OFF_OPTION_HINT|MUTE_PROPERTY_HINT)\s*=\s*\//.test(line)) {
    return true;
  }
  // Any explicit regex character-class range ending/containing [\u3400-\u9fff]
  if (/\/[^/\n]*\[[^\]]*\\u3400-\\u9fff[^\]]*\][^/\n]*\//.test(line)) return true;
  return false;
}

test('zero Chinese UI strings, entities, or unallowlisted CJK escapes remain in app code', () => {
  const files = collectAuditFiles();
  assert.ok(files.length > 50, `expected >50 audited files, got ${files.length}`);

  const literalViolations = [];
  const entityViolations = [];
  const escapeViolations = [];

  for (const filePath of files) {
    const relPath = path.relative(appRoot, filePath).replace(/\\/g, '/');
    const lines = fs.readFileSync(filePath, 'utf8').split(/\r?\n/);

    lines.forEach((line, index) => {
      const lineNumber = index + 1;
      const allowlisted = isAllowlistedCjkRegexLine(relPath, line);

      // 1. Literal Chinese/CJK ideographs
      if (/[\u3400-\u9fff\uf900-\ufaff]/.test(line) && !allowlisted) {
        literalViolations.push(`${relPath}:${lineNumber}: ${line.trim().slice(0, 120)}`);
      }

      // 2. HTML numeric character references in CJK range (&#12345; or &#x4e00;)
      for (const match of line.matchAll(/&#(x[0-9a-f]+|\d+);/gi)) {
        const raw = match[1];
        const code = raw[0] === 'x' || raw[0] === 'X'
          ? parseInt(raw.slice(1), 16)
          : parseInt(raw, 10);
        if (isCjkCodePoint(code)) {
          entityViolations.push(`${relPath}:${lineNumber}: ${match[0]}`);
        }
      }

      // 3. Unicode escapes (\uXXXX or \u{XXXXX}) in CJK range outside allowlisted regex lines
      if (!allowlisted) {
        for (const match of line.matchAll(/\\u(?:\{([0-9a-f]+)\}|([0-9a-f]{4}))/gi)) {
          const hex = match[1] || match[2];
          const code = parseInt(hex, 16);
          if (isCjkCodePoint(code)) {
            escapeViolations.push(`${relPath}:${lineNumber}: ${match[0]} in ${line.trim().slice(0, 100)}`);
          }
        }
      }
    });
  }

  assert.deepEqual(literalViolations, [], `Unexpected Chinese literal strings:\n${literalViolations.join('\n')}`);
  assert.deepEqual(entityViolations, [], `Unexpected Chinese HTML entities:\n${entityViolations.join('\n')}`);
  assert.deepEqual(escapeViolations, [], `Unexpected CJK Unicode escapes:\n${escapeViolations.join('\n')}`);
});

test('HTML entry documents declare Vietnamese <html lang="vi">', () => {
  for (const relPath of ['public/index.html', 'public/desktop-lyrics.html', 'desktop/startup.html']) {
    const content = fs.readFileSync(path.join(appRoot, relPath), 'utf8');
    assert.match(content, /<html\b[^>]*\blang=["']vi["'][^>]*>/i, `${relPath} must declare <html lang="vi">`);
  }
});
