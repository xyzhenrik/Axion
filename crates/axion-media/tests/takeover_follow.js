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

const make = new Function('document', 'media', 'takeoverRules', 'COVER', 'relayout', 'isPreview', 'isCall',
  'var takeover = null;\n' + source.slice(from, to) +
  '\nreturn { setTakeover: setTakeover, followTakeover: followTakeover, current: function () { return takeover; } };');
const t = make(document, media, () => '', 'position:fixed', () => {}, () => false, () => false);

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

// A video outside the fullscreen player (a muted tile elsewhere on the page) is never taken.
ad.isConnected = true; ad.paused = false; ad.ended = false;
t.setTakeover(ad, true);
ad.paused = true; ad.ended = true;
const tile = new Element('VIDEO', body);
tile.paused = false;
media.add(tile);
t.followTakeover();
assert.strictEqual(t.current().el, ad, 'only videos of the fullscreen player');
console.log('ok');
