// Axion <select> bridge. Injected into every frame. Chromium's own list for a <select> is a
// popup widget that off-screen rendering does not show, so Axion draws the list itself, as glass:
// a press on a (single-choice) <select>, or Space / F4 / Alt+Down on a focused one, is stopped
// here and reported to the browser (a console message the engine swallows) with the options and
// where the control is. The browser calls `__axionSelectChoose(token, index)` in the top frame
// when the user picks an option; frames below relay it with postMessage until the frame that
// owns the token applies it (selectedIndex, then input and change events).
//
// `__AXION_NONCE__` is a secret of this run (a page cannot fake a choice), `__AXION_MAX__` the
// most options reported.
(function () {
  'use strict';
  var KEY = '__axionSelect';
  if (window[KEY]) return;
  Object.defineProperty(window, KEY, { value: true });
  var PREFIX = '\u0001axion:select:';
  var NONCE = '__AXION_NONCE__';
  var MAX = __AXION_MAX__;
  var report = console.debug.bind(console);
  var open = null; // { el, token }
  var counter = 0;

  function send(message) {
    try { report(PREFIX + JSON.stringify(message)); } catch (e) { /* nothing to report */ }
  }

  function selectOf(event) {
    var path = event.composedPath ? event.composedPath() : [event.target];
    for (var i = 0; i < path.length; i++) {
      var n = path[i];
      if (n && n.tagName === 'SELECT') return n;
    }
    return null;
  }

  function single(el) {
    return el && !el.multiple && !(el.size > 1);
  }

  function label(text) {
    return String(text || '').replace(/\s+/g, ' ').trim();
  }

  function options(el) {
    var out = [];
    function option(o, groupDisabled) {
      if (out.length >= MAX || o.hidden) return;
      out.push({ i: o.index, l: label(o.label || o.text), d: !!(o.disabled || groupDisabled) });
    }
    for (var c = el.firstElementChild; c; c = c.nextElementSibling) {
      if (c.tagName === 'OPTION') {
        option(c, false);
      } else if (c.tagName === 'OPTGROUP') {
        if (out.length < MAX) out.push({ g: 1, l: label(c.label), d: !!c.disabled });
        for (var o = c.firstElementChild; o; o = o.nextElementSibling) {
          if (o.tagName === 'OPTION') option(o, c.disabled);
        }
      }
    }
    return out;
  }

  // The control's box in the top frame's viewport (CSS px); `approx` when a frame above cannot
  // be looked into (then the browser uses where the pointer is).
  function box(el) {
    var r = el.getBoundingClientRect();
    var x = r.left, y = r.top, win = window, approx = false;
    while (win !== win.top) {
      var frame = null;
      try { frame = win.frameElement; } catch (e) { frame = null; }
      if (!frame) { approx = true; break; }
      var f = frame.getBoundingClientRect();
      x += f.left + frame.clientLeft;
      y += f.top + frame.clientTop;
      win = win.parent;
    }
    return { x: x, y: y, w: r.width, h: r.height, a: approx };
  }

  function show(el) {
    if (el.disabled) return;
    var token = (++counter).toString(36) + Math.random().toString(36).slice(2, 8);
    open = { el: el, token: token };
    try { el.focus({ preventScroll: true }); } catch (e) { /* not focusable */ }
    var b = box(el);
    send({ e: 'open', t: token, x: b.x, y: b.y, w: b.w, h: b.h, a: b.a, s: el.selectedIndex, o: options(el) });
  }

  function dismiss() {
    if (!open) return;
    send({ e: 'close', t: open.token });
    open = null;
  }

  function apply(token, index) {
    if (!open || open.token !== token) return false;
    var el = open.el;
    open = null;
    var o = el.options[index];
    if (!o || o.disabled || el.disabled) return true;
    var changed = el.selectedIndex !== index;
    el.selectedIndex = index;
    try { el.focus({ preventScroll: true }); } catch (e) { /* not focusable */ }
    if (changed) {
      el.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    }
    return true;
  }

  function relay(token, index) {
    for (var i = 0; i < window.frames.length; i++) {
      try { window.frames[i].postMessage({ axionSelect: NONCE, t: token, i: index }, '*'); } catch (e) { /* gone */ }
    }
  }

  Object.defineProperty(window, '__axionSelectChoose', {
    value: function (token, index) { if (!apply(token, index)) relay(token, index); }
  });

  window.addEventListener('message', function (event) {
    var d = event.data;
    if (!d || d.axionSelect !== NONCE || event.source !== window.parent) return;
    if (!apply(d.t, d.i)) relay(d.t, d.i);
  });

  window.addEventListener('mousedown', function (event) {
    if (!event.isTrusted || event.button !== 0) return;
    var el = selectOf(event);
    if (!el || !single(el)) return;
    event.preventDefault();
    show(el);
  }, true);

  window.addEventListener('keydown', function (event) {
    if (!event.isTrusted) return;
    var el = selectOf(event);
    if (!el || !single(el)) return;
    var k = event.key;
    var opens = k === 'F4' || (k === ' ' && !event.ctrlKey && !event.altKey && !event.metaKey) ||
      ((k === 'ArrowDown' || k === 'ArrowUp') && event.altKey);
    if (!opens) return;
    event.preventDefault();
    event.stopPropagation();
    show(el);
  }, true);

  window.addEventListener('scroll', dismiss, true);
  window.addEventListener('resize', dismiss);
  window.addEventListener('pagehide', dismiss);

  try {
    HTMLSelectElement.prototype.showPicker = function () { if (single(this)) show(this); };
  } catch (e) { /* leave the native one */ }
})();
