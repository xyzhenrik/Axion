// Runs ctrlwheel.js against a stand-in window: node ctrlwheel_test.js <path to ctrlwheel.js>.
'use strict';
const fs = require('fs');
const vm = require('vm');
const assert = require('assert');

const source = fs.readFileSync(process.argv[2], 'utf8');
const listeners = { capture: [], bubble: [] };
const messages = [];
const timers = [];
const window = {};
const sandbox = {
  window,
  console: { debug: (m) => messages.push(m) },
  Math,
  Object,
  setTimeout: (fn) => timers.push(fn),
  addEventListener: (type, fn, options) => {
    assert.strictEqual(type, 'wheel');
    assert.strictEqual(options.passive, true, 'the listeners must be passive');
    (options.capture ? listeners.capture : listeners.bubble).push(fn);
  },
};
vm.createContext(sandbox);
vm.runInContext(source, sandbox);
vm.runInContext(source, sandbox); // a second run does nothing
assert.strictEqual(listeners.capture.length, 1);
assert.strictEqual(listeners.bubble.length, 1);

// One wheel event on its way: capture, the page's handlers, bubble.
function wheel(props, pageHandler, stopBubble) {
  const event = Object.assign({ isTrusted: true, ctrlKey: true, defaultPrevented: false }, props);
  listeners.capture.forEach((fn) => fn(event));
  if (pageHandler) pageHandler(event);
  if (!stopBubble) listeners.bubble.forEach((fn) => fn(event));
  while (timers.length) timers.shift()();
}

const parse = (m) => {
  assert.ok(m.startsWith('\u0001axion:ctrlwheel:'), m);
  const [frame, seq, used, dy] = m.slice('\u0001axion:ctrlwheel:'.length).split(':');
  return { frame, seq: Number(seq), used, dy: Number(dy) };
};

// Normal content: nobody prevents it.
wheel({ deltaY: -100 }, null);
assert.strictEqual(messages.length, 1);
assert.strictEqual(parse(messages[0]).used, '0');
assert.strictEqual(parse(messages[0]).dy, -100);

// A chart that zooms its own scale and prevents the browser's zoom.
wheel({ deltaY: -200 }, (e) => { e.defaultPrevented = true; });
assert.strictEqual(messages.length, 2);
assert.strictEqual(parse(messages[1]).used, '1');
assert.strictEqual(parse(messages[1]).dy, -200, 'a merged event reports the sum');

// The page stopped the bubbling: the timer still reports, with the page's say.
wheel({}, (e) => { e.defaultPrevented = true; }, true);
assert.strictEqual(messages.length, 3);
assert.strictEqual(parse(messages[2]).used, '1');

// Without Ctrl, or not from the user: nothing.
wheel({ ctrlKey: false }, null);
wheel({ isTrusted: false }, null);
assert.strictEqual(messages.length, 3);

// Numbers rise by one, within the same frame.
const seqs = messages.map((m) => parse(m));
assert.deepStrictEqual(seqs.map((s) => s.seq), [1, 2, 3]);
assert.strictEqual(new Set(seqs.map((s) => s.frame)).size, 1);
// One report per event, even though two listeners and a timer saw it.
console.log('ok');
