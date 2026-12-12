// Runs the bridge's MediaSource recorder against stand-in MediaSource / SourceBuffer classes.
// Usage: node recorder_hook.js <path to bridge.js>. Exits non-zero when something is wrong.
'use strict';
const fs = require('fs');
const assert = require('assert');

const source = fs.readFileSync(process.argv[2], 'utf8');
const from = source.indexOf('// The recorder:');
const to = source.indexOf('  var play = HTMLMediaElement');
assert(from > 0 && to > from, 'the recorder block is in the bridge');

class SourceBuffer { appendBuffer(data) { this.appended = (this.appended || 0) + 1; } }
class MediaSource { addSourceBuffer(mime) { return new SourceBuffer(); } }
const sent = [];
const posted = [];
const child = { postMessage(m) { posted.push(m); } };
const children = new Map([[child, []]]);
const window = { MediaSource, SourceBuffer };
const make = new Function('window', 'MediaSource', 'SourceBuffer', 'log', 'MARK', 'FRAME', 'SECRET', 'children',
  source.slice(from, to) + '\nreturn { setRecording };');
const MARK = '\u0001axion:';
const { setRecording } = make(window, MediaSource, SourceBuffer, (line) => sent.push(line), MARK, 'frm1', 'sec', children);

const messages = () => sent.splice(0).map((l) => {
  assert(l.startsWith(MARK));
  const m = JSON.parse(l.slice(MARK.length));
  assert.strictEqual(m.t, 'rec');
  return { sb: m.sb, mime: m.mime, k: m.k, bytes: Buffer.from(m.d, 'base64') };
});

const ms = new MediaSource();
const video = ms.addSourceBuffer('video/mp4; codecs="avc1.42c00a"');
const audio = ms.addSourceBuffer('audio/mp4; codecs="mp4a.40.2"');

// Before recording: nothing is sent, but the first append of each buffer is remembered.
video.appendBuffer(new Uint8Array([1, 1, 1]));
audio.appendBuffer(new Uint8Array([2, 2]).buffer);
video.appendBuffer(new Uint8Array([9, 9, 9, 9]));
assert.strictEqual(sent.length, 0);

// Recording starts mid-stream: the remembered init comes first, then the data.
setRecording(true);
assert.deepStrictEqual(posted.pop(), { s: 'sec', k: 'cmd', cmd: { id: '*', action: 'record', value: true } });
video.appendBuffer(new Uint8Array([5, 5]));
video.appendBuffer(new Uint8Array([6]));
audio.appendBuffer(new Uint8Array([7, 7, 7]));
const got = messages();
assert.deepStrictEqual(got.map((m) => [m.sb, m.k, [...m.bytes]]), [
  [0, 'init', [1, 1, 1]], [0, 'data', [5, 5]], [0, 'data', [6]],
  [1, 'init', [2, 2]], [1, 'data', [7, 7, 7]],
]);
assert.strictEqual(got[0].mime, 'video/mp4; codecs="avc1.42c00a"');
assert(video.appended === 4 && audio.appended === 2, 'the page still gets every append');

// A big append is cut into pieces that join to the original, in order.
const big = new Uint8Array(1_000_000).map((_, i) => i % 251);
video.appendBuffer(big.subarray(10)); // a view with an offset
const pieces = messages();
assert(pieces.length >= 3 && pieces.every((p) => p.k === 'data'));
assert.deepStrictEqual(Buffer.concat(pieces.map((p) => p.bytes)), Buffer.from(big.subarray(10)));

// Stopped: silent again. Started again: the init is sent once more first.
setRecording(false);
video.appendBuffer(new Uint8Array([4]));
assert.strictEqual(sent.length, 0);
setRecording(true);
video.appendBuffer(new Uint8Array([8]));
assert.deepStrictEqual(messages().map((m) => [m.k, [...m.bytes]]), [['init', [1, 1, 1]], ['data', [8]]]);
console.log('recorder ok');
