'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const source = fs.readFileSync(path.resolve(__dirname, '..', 'server.js'), 'utf8');

function namedFunctionSource(text, name) {
  const declaration = new RegExp(`(?:async\\s+)?function\\s+${name}\\s*\\(`).exec(text);
  if (!declaration) return '';
  const bodyStart = text.indexOf('{', declaration.index + declaration[0].length);
  if (bodyStart < 0) return '';
  let depth = 0;
  let quote = '';
  let escaped = false;
  for (let index = bodyStart; index < text.length; index += 1) {
    const character = text[index];
    if (quote) {
      if (escaped) escaped = false;
      else if (character === '\\') escaped = true;
      else if (character === quote) quote = '';
      continue;
    }
    if (character === '"' || character === "'" || character === '`') {
      quote = character;
      continue;
    }
    if (character === '{') depth += 1;
    if (character === '}') {
      depth -= 1;
      if (depth === 0) return text.slice(declaration.index, index + 1);
    }
  }
  return '';
}

test('interleaveUniqueTracks preserves valid tracks from ytmusic, nct, and soundcloud', () => {
  const interleaveSource = namedFunctionSource(source, 'interleaveUniqueTracks');
  assert.ok(interleaveSource, 'expected interleaveUniqueTracks()');
  const interleave = vm.runInNewContext(`(${interleaveSource})`, {
    Set,
  });
  const yt = Array.from({ length: 15 }, (_, index) => ({ provider: 'ytmusic', id: `yt-${index + 1}`, name: `YT ${index + 1}`, artist: `A${index}` }));
  const nct = Array.from({ length: 15 }, (_, index) => ({ provider: 'nct', id: `nct-${index + 1}`, name: `NCT ${index + 1}`, artist: `B${index}` }));
  const sc = Array.from({ length: 15 }, (_, index) => ({ provider: 'soundcloud', id: `sc-${index + 1}`, name: `SC ${index + 1}`, artist: `C${index}` }));
  const merged = interleave([yt, nct, sc], 36);
  assert.equal(merged.length, 36);
  assert.ok(merged.some(s => s.provider === 'ytmusic'));
  assert.ok(merged.some(s => s.provider === 'nct'));
  assert.ok(merged.some(s => s.provider === 'soundcloud'));
});

test('discover home aggregates ytmusic, nct, and soundcloud without requiring login', () => {
  const discoverSource = namedFunctionSource(source, 'handleDiscoverHome');
  assert.ok(discoverSource, 'expected handleDiscoverHome()');
  assert.match(discoverSource, /ytmusic\.getYtMusicHome/);
  assert.match(discoverSource, /nct\.getNctCharts/);
  assert.match(discoverSource, /soundcloud\.getSoundCloudCharts/);
  assert.match(discoverSource, /interleaveUniqueTracks\(\[ytTracks,\s*nctTracks,\s*scTracks\]/);
  assert.match(discoverSource, /dailySongTotal:\s*dailySongs\.length/);
  assert.match(discoverSource, /dailySongsComplete:\s*true/);
  assert.match(discoverSource, /guestReady:\s*true/);
  assert.doesNotMatch(discoverSource, /\bdj_hot\s*\(/);
});
