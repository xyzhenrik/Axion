// Runs the bridge's takeover (Axion's player covering a fullscreen video) against stand-in DOM
// elements: after a pre-roll that ran in an element of its own, the cover moves to the content
// element once it plays, and a covered element that left the document gives the page back.
// Usage: node takeover_follow.js <path to bridge.js>. Exits non-zero when something is wrong.
'use strict';
const fs = require('fs');
const assert = require('assert');

const source = fs.readFileSync(process.argv[2], 'utf8');
const from = source.indexOf('  function setTakeover(');
const to = source.indexOf('  function apply(el, c)');
assert(from > 0 && to > from, 'the takeover block is in the bridge');

class Element {
  constructor(tag, parent) {
    this.tagName = tag; this.parentNode = parent || null; this.attrs = {}; this.children = [];
    this.style = { cssText: '' }; this.isConnected = true; this.paused = true; this.ended = false; this.nodeType = 1;
    if (parent) parent.children.push(this);
  }
  getAttribute(n) { return n in this.attrs ? this.attrs[n] : null; }
  setAttribute(n, v) { this.attrs[n] = String(v); }
  removeAttribute(n) { delete this.attrs[n]; }
  hasAttribute(n) { return n in this.attrs; }
  getRootNode() { return document; }
  contains(other) { for (let n = other; n; n = n.parentNode) if (n === this) return true; return false; }
}
const html = new Element('HTML');
html.classList = { set: new Set(), add(c) { this.set.add(c); }, remove(c) { this.set.delete(c); }, contains(c) { return this.set.has(c); } };
const document = { documentElement: html, fullscreenElement: null, nodeType: 9, createElement: (t) => new Element(t) };
html.parentNode = document;
const body = new Element('BODY', html);
const container = new Element('DIV', body);
const content = new Element('VIDEO', container);
const adBox = new Element('DIV', container);
const ad = new Element('VIDEO', adBox);
const media = new Set([content, ad]);

const make = new Function('document', 'media', 'takeoverRules', 'COVER', 'relayout', 'isPreview', 'isCall', 'displayed', 'STALL_MS',
  'var takeover = null, followTimer = 0;\n' + source.slice(from, to) +
  '\nreturn { setTakeover: setTakeover, followTakeover: followTakeover, current: function () { return takeover; } };');
const t = make(document, media, () => '', 'position:fixed', () => {}, () => false, () => false, (el) => el.isConnected && !el.displayNone, 1500);

// The page made its player fullscreen; the ad plays and is taken over.
document.fullscreenElement = container;
ad.paused = false;
t.setTakeover(ad, true);
assert.strictEqual(t.current().el, ad);
assert(ad.hasAttribute('data-axion-takeover') && html.classList.contains('axion-takeover'));
// Asking again for the same element changes nothing.
t.setTakeover(ad, true);
assert.strictEqual(t.current().el, ad);

// While the ad plays nothing moves.
t.followTakeover();
assert.strictEqual(t.current().el, ad);

// The ad ended and was hidden; the content element plays: the cover moves to it, the ad is
// restored.
ad.paused = true; ad.ended = true; content.paused = false;
t.followTakeover();
assert.strictEqual(t.current().el, content, 'the cover follows the content');
assert(!ad.hasAttribute('data-axion-takeover'), 'the ad is given back');
assert(content.hasAttribute('data-axion-takeover'));
assert(html.classList.contains('axion-takeover'));

// The browser asking for another element moves the cover too.
t.setTakeover(ad, true);
assert.strictEqual(t.current().el, ad);
assert(!content.hasAttribute('data-axion-takeover'));

// A covered element that left the document with nothing else playing gives the page back
// (else everything stays hidden around a video that is not there).
content.paused = true;
ad.isConnected = false;
t.followTakeover();
assert.strictEqual(t.current(), null, 'released');
assert(!html.classList.contains('axion-takeover'));

// A skipped ad: its container is hidden but the element keeps playing (its sound goes on).
// The cover must not stay on it: it moves to the content, which plays with a picture...
ad.isConnected = true; ad.paused = false; ad.ended = false; ad.displayNone = false;
content.paused = true; content.videoWidth = 0;
t.setTakeover(ad, true);
ad.displayNone = true;
content.paused = false; content.videoWidth = 1280;
t.followTakeover();
assert.strictEqual(t.current().el, content, 'a hidden but playing ad does not keep the cover');
// ...and with nothing else playing yet the page is given back instead of staying black.
t.setTakeover(ad, true);
content.paused = true;
t.followTakeover();
assert.strictEqual(t.current(), null, 'released: a hidden ad is not a picture');
ad.displayNone = false;
// A content element with a picture is preferred to one that has none yet.
const audioOnly = new Element('VIDEO', container);
audioOnly.paused = false; audioOnly.videoWidth = 0; media.add(audioOnly);
content.paused = false; content.videoWidth = 640;
ad.paused = true; ad.ended = true;
t.setTakeover(ad, true);
t.followTakeover();
assert.strictEqual(t.current().el, content, 'the video with a picture wins');
media.delete(audioOnly);
content.paused = true;
t.setTakeover(null, false);

// A video outside the fullscreen player (a muted tile elsewhere on the page) is never taken.
ad.isConnected = true; ad.paused = false; ad.ended = false;
t.setTakeover(ad, true);
ad.paused = true; ad.ended = true;
const tile = new Element('VIDEO', body);
tile.paused = false;
media.add(tile);
t.followTakeover();
assert.strictEqual(t.current().el, ad, 'only videos of the fullscreen player');

// A covered video whose clock stands still while another one plays gives the cover away.
{
  const a = new Element('VIDEO', container), c = new Element('VIDEO', container);
  a.currentTime = 5; a.paused = false; c.paused = false; c.videoWidth = 640;
  media.add(a); media.add(c);
  t.setTakeover(a, true);
  t.followTakeover();
  assert.strictEqual(t.current().el, a, 'a fresh clock is not stuck');
  const realNow = Date.now;
  Date.now = () => realNow() + 2000;
  try { t.followTakeover(); } finally { Date.now = realNow; }
  assert.strictEqual(t.current().el, c, 'the stuck video gives the cover away');
  t.setTakeover(null, false);
  media.delete(a); media.delete(c);
}

// `displayed`: what the page wrote inline hides an element, also where the stylesheet cannot
// be told from our own takeover rules.
{
  const from2 = source.indexOf('  function hiddenInline(');
  const to2 = source.indexOf('  function describe(el)');
  assert(from2 > 0 && to2 > from2, 'displayed is in the bridge');
  const displayed = new Function('getComputedStyle', source.slice(from2, to2) + '\nreturn displayed;')(() => ({ display: 'block' }));
  const root = new Element('DIV'); root.style = {};
  const box = new Element('DIV', root); box.style = {};
  const video = new Element('VIDEO', box); video.style = { cssText: '' };
  video.getClientRects = () => [1];
  assert.strictEqual(displayed(video), true);
  box.style.display = 'none';
  assert.strictEqual(displayed(video), false, 'an ancestor with display:none');
  box.style = { opacity: '0' };
  assert.strictEqual(displayed(video), false, 'an ancestor faded out inline');
  box.style = { visibility: 'hidden' };
  assert.strictEqual(displayed(video), false);
  box.style = {};
  video.style.opacity = '0';
  assert.strictEqual(displayed(video), false, 'the element itself');
  video.style.opacity = '';
  video.isConnected = false;
  assert.strictEqual(displayed(video), false, 'out of the document');
}
console.log('ok');
