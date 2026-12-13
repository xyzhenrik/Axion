// Axion AutoFill for addresses and payment cards: describes the page's address and card fields
// to the browser, reports where the user is (which field, where it is on screen), reports a
// submitted form, and, only when the browser calls `fill` after the user picked a suggestion,
// puts values into the fields it names.
//
// It decides nothing: the browser classifies the fields (axion-vault formfill) and draws the
// suggestions itself. It never reads a password field, never describes a hidden or invisible
// field (honeypots), and never looks into cross-origin frames: it runs in the top frame and
// reaches same-origin frames and open shadow roots through the DOM. It never reports what is
// typed into a card field.
//
// `__AXION_FF_NONCE__` is a secret of this run: messages carry it (a page cannot fake a field
// report by guessing) and `fill` needs it. It only occurs in the closure below, never in a
// function that is reachable from the page. `__AXION_FF_DEBOUNCE__` is how long a changed page
// waits before its fields are looked at again (ms).
(function () {
  'use strict';
  if (window !== window.top || window.__axionFF) return;
  var PREFIX = '\u0001axion:ff:';
  var NONCE = '__AXION_FF_NONCE__';
  var DEBOUNCE = __AXION_FF_DEBOUNCE__;
  // Taken now, before the page's own scripts could replace it.
  var report = console.debug.bind(console);
  var MAX_FIELDS = 200, MAX_NODES = 6000;

  function send(message) {
    message.n = NONCE;
    try { report(PREFIX + JSON.stringify(message)); } catch (e) { /* nothing to report */ }
  }

  var els = [];        // the fields of the last scan; a field's id is its index here
  var metas = [];      // what each one looked like then
  var docs = new WeakSet();   // documents that have our listeners
  var payFrames = [];  // cross-origin frames that look like card forms: { el, origin }

  var SKIP_TYPES = /^(hidden|password|submit|button|reset|image|checkbox|radio|file|range|color|date|datetime-local|month|week|time)$/;
  var PAY_FRAME = /stripe|adyen|braintree|paypal|checkout|payment|secure\.|card|hosted|recurly|worldpay|square|mollie|klarna|computop|payone|nexi|datatrans|zahlung|karte/i;
  var SENSITIVE = /card|cc[-_ ]?(num|exp|cvc|cvv|csc)|cvv|cvc|csc|cid\b|iban|kredit|karten|pan\b|expir|ablauf|g[uü]ltig/i;

  // --- Which fields count -------------------------------------------------------------------
  function usable(el) {
    try {
      if (el.disabled || el.readOnly) return false;
      var doc = el.ownerDocument, win = doc && doc.defaultView;
      if (!win || !el.isConnected) return false;
      var r = el.getBoundingClientRect();
      if (r.width < 8 || r.height < 8) return false;
      var s = win.getComputedStyle(el);
      if (s.visibility !== 'visible' || s.display === 'none' || parseFloat(s.opacity) < 0.05) return false;
      if (el.checkVisibility && !el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return false;
      // Parked far outside the document (the classic honeypot).
      if (r.right + win.pageXOffset <= 0 || r.bottom + win.pageYOffset <= 0) return false;
      if (r.left + win.pageXOffset > 20000 || r.top + win.pageYOffset > 400000) return false;
      var hidden = el.closest && el.closest('[aria-hidden="true"], [hidden]');
      if (hidden) return false;
      return true;
    } catch (e) { return false; }
  }

  function wanted(el) {
    var tag = el.tagName;
    if (tag === 'SELECT') return !el.multiple;
    if (tag === 'TEXTAREA') return true;
    if (tag !== 'INPUT') return false;
    var t = (el.type || 'text').toLowerCase();
    return !SKIP_TYPES.test(t) && t !== 'search' && t !== 'url';
  }

  function collect(root, out, state) {
    var all;
    try { all = root.querySelectorAll('input, select, textarea'); } catch (e) { return; }
    for (var i = 0; i < all.length && out.length < MAX_FIELDS; i++) {
      var el = all[i];
      if (wanted(el) && usable(el)) out.push(el);
    }
    // Open shadow roots and same-origin frames.
    var nodes;
    try { nodes = root.querySelectorAll('*'); } catch (e) { return; }
    for (var j = 0; j < nodes.length && state.nodes++ < MAX_NODES; j++) {
      var n = nodes[j];
      if (n.shadowRoot) collect(n.shadowRoot, out, state);
      if (n.tagName === 'IFRAME' || n.tagName === 'FRAME') {
        var inner = null;
        try { inner = n.contentDocument; } catch (e) { inner = null; }
        if (inner && inner.documentElement) {
          watchDocument(inner);
          collect(inner, out, state);
        } else if (n.isConnected && (PAY_FRAME.test((n.src || '') + ' ' + (n.name || '') + ' ' + (n.title || '')))
                   && visibleBox(n)) {
          var origin = '';
          try { origin = new URL(n.src, location.href).origin; } catch (e) { origin = ''; }
          payFrames.push({ el: n, origin: origin });
        }
      }
    }
  }

  function visibleBox(el) {
    var r = el.getBoundingClientRect();
    if (r.width < 8 || r.height < 8) return false;
    var s = getComputedStyle(el);
    return s.visibility === 'visible' && s.display !== 'none' && parseFloat(s.opacity) >= 0.05;
  }

  // --- Describing a field -------------------------------------------------------------------
  function clean(text, max) {
    return String(text || '').replace(/\s+/g, ' ').trim().slice(0, max || 100);
  }
  function labelOf(el) {
    var parts = [el.getAttribute('aria-label') || ''];
    try {
      var labels = el.labels;
      for (var i = 0; labels && i < labels.length && i < 2; i++) parts.push(labels[i].textContent || '');
    } catch (e) { /* no labels */ }
    var by = el.getAttribute('aria-labelledby');
    if (by) {
      var doc = el.getRootNode();
      by.split(/\s+/).slice(0, 3).forEach(function (id) {
        var l = doc.getElementById ? doc.getElementById(id) : null;
        if (l) parts.push(l.textContent || '');
      });
    }
    parts.push(el.title || '');
    return clean(parts.join(' '), 100);
  }
  function sensitive(el) {
    var a = (el.getAttribute('autocomplete') || '').toLowerCase();
    if (/(^|\s)cc-/.test(a) && !/cc-name/.test(a)) return true;
    return SENSITIVE.test((el.name || '') + ' ' + (el.id || '') + ' ' + labelOf(el) + ' ' + (el.placeholder || ''));
  }

  var groupIds = new Map();
  function groupOf(el) {
    var key = el.form || el.getRootNode();
    if (!groupIds.has(key)) groupIds.set(key, groupIds.size);
    return groupIds.get(key);
  }

  function describe(el, index) {
    var tag = el.tagName.toLowerCase();
    var d = {
      i: index, g: groupOf(el), k: tag,
      t: tag === 'input' ? (el.type || 'text').toLowerCase() : tag,
      n: clean(el.name, 80), d: clean(el.id, 80), l: labelOf(el), p: clean(el.placeholder, 60),
      a: clean(el.getAttribute('autocomplete'), 80), im: clean(el.getAttribute('inputmode'), 12)
    };
    if (el.maxLength > 0 && el.maxLength < 1000) d.m = el.maxLength;
    if (tag === 'select') {
      d.c = el.options.length;
      var sample = [];
      for (var i = 0; i < el.options.length && i < 14; i++) sample.push(clean(el.options[i].text, 24));
      d.o = sample;
    }
    return d;
  }

  function fingerprint(el) {
    return [el.tagName, el.type, el.name, el.id, el.getAttribute('autocomplete')].join('|');
  }

  // The field's box in the top frame's viewport (CSS px): same-origin frames above it add
  // their own offsets.
  function box(el) {
    var r = el.getBoundingClientRect();
    var x = r.left, y = r.top, win = el.ownerDocument.defaultView;
    while (win && win !== win.top) {
      var frame = null;
      try { frame = win.frameElement; } catch (e) { frame = null; }
      if (!frame) break;
      var f = frame.getBoundingClientRect();
      x += f.left + frame.clientLeft;
      y += f.top + frame.clientTop;
      win = win.parent;
    }
    return { x: x, y: y, w: r.width, h: r.height };
  }

  // --- Scanning -----------------------------------------------------------------------------
  var lastSignature = null;
  function scan(force) {
    if (document.hidden && !force) return;
    var found = [];
    payFrames = [];
    groupIds = new Map();
    collect(document, found, { nodes: 0 });
    els = found;
    metas = found.map(fingerprint);
    var fields = found.map(describe);
    var frames = payFrames.slice(0, 4).map(function (f) { return { o: f.origin }; });
    var signature = JSON.stringify([fields, frames]);
    if (signature === lastSignature) return;
    lastSignature = signature;
    send({ e: 'scan', fields: fields, frames: frames.length });
    watchFrames();
  }

  var timer = 0;
  function later() {
    if (!timer) timer = setTimeout(function () { timer = 0; scan(false); }, DEBOUNCE);
  }

  function watchDocument(doc) {
    if (docs.has(doc)) return;
    docs.add(doc);
    try {
      doc.addEventListener('focusin', onFocus, true);
      doc.addEventListener('input', onInput, true);
      doc.addEventListener('click', onClick, true);
      doc.addEventListener('mousedown', onMouseDown, true);
      doc.addEventListener('submit', onSubmit, true);
      doc.addEventListener('keydown', onKey, true);
      if (doc !== document) {
        new MutationObserver(later).observe(doc.documentElement, observed);
        // A frame that loads later brings its own fields.
        var win = doc.defaultView;
        if (win) win.addEventListener('load', later);
      }
    } catch (e) { /* a frame we may not touch */ }
  }
  var observed = { childList: true, subtree: true, attributes: true, attributeFilter: ['type', 'style', 'class', 'hidden', 'disabled'] };

  // --- Where the user is --------------------------------------------------------------------
  var shown = false;   // the browser may be showing suggestions for a field of ours
  function indexOf(t) {
    var i = els.indexOf(t);
    if (i < 0 && t && wanted(t) && usable(t)) { scan(true); i = els.indexOf(t); }
    return i;
  }
  function realTarget(ev) {
    var path = ev.composedPath ? ev.composedPath() : [ev.target];
    return path.length ? path[0] : ev.target;
  }
  function query(el, i) {
    var empty = !el.value;
    var m = { e: 'field', i: i, em: empty };
    var b = box(el);
    m.r = [b.x, b.y, b.w, b.h];
    if (!sensitive(el) && el.tagName !== 'SELECT') m.q = String(el.value || '').slice(0, 40);
    return m;
  }
  function onFocus(ev) {
    if (!ev.isTrusted) return;
    var t = realTarget(ev);
    if (!t || !t.tagName) return;
    var i = indexOf(t);
    if (i < 0) { dismiss(); return; }
    shown = true;
    var m = query(t, i);
    m.w = 'focus';
    send(m);
  }
  function onInput(ev) {
    if (!ev.isTrusted) return;
    var t = realTarget(ev), i = indexOf(t);
    if (i < 0) return;
    shown = true;
    var m = query(t, i);
    m.w = 'input';
    send(m);
  }
  // A click into the field that already has the focus (suggestions were put away) asks again.
  function onClick(ev) {
    if (!ev.isTrusted) return;
    var t = realTarget(ev), i = indexOf(t);
    if (i >= 0) {
      shown = true;
      var m = query(t, i);
      m.w = 'click';
      send(m);
      return;
    }
    buttonClick(ev);
  }
  function onMouseDown(ev) {
    if (!ev.isTrusted) return;
    var t = realTarget(ev);
    if (els.indexOf(t) < 0) dismiss();
  }
  function onKey(ev) {
    if (!ev.isTrusted || ev.key !== 'Enter') return;
    var t = realTarget(ev);
    if (t && t.tagName === 'INPUT' && els.indexOf(t) >= 0) submitted(t.form || 'none');
  }
  function dismiss() {
    if (!shown) return;
    shown = false;
    send({ e: 'dismiss' });
  }
  window.addEventListener('scroll', dismiss, true);
  window.addEventListener('resize', dismiss);
  window.addEventListener('pagehide', dismiss);

  // Card forms in another origin's frame: the browser cannot fill them, but says so.
  var lastFrame = null;
  function watchFrames() {
    if (!payFrames.length || watchFrames.on) return;
    watchFrames.on = true;
    setInterval(function () {
      var active = document.activeElement, hit = null;
      for (var i = 0; i < payFrames.length; i++) if (payFrames[i].el === active) hit = payFrames[i];
      var el = hit ? hit.el : null;
      if (el === lastFrame) return;
      lastFrame = el;
      if (!hit) { dismiss(); return; }
      var b = hit.el.getBoundingClientRect();
      shown = true;
      send({ e: 'frame', r: [b.left, b.top, b.width, Math.min(b.height, 48)], o: hit.origin });
    }, 300);
  }

  // --- A submission -------------------------------------------------------------------------
  var seq = 0, last = '', lastAt = 0;
  var NOT_SUBMIT = /show|hide|reveal|toggle|visib|eye|anzeigen|verbergen|zeigen|generate|suggest|menu|cart|warenkorb/i;
  function submitted(scope) {
    var list = [], fields = [];
    for (var i = 0; i < els.length; i++) {
      var el = els[i];
      if (scope === 'none' ? el.form : (scope && el.form !== scope)) continue;
      if (!el.isConnected || !el.value) continue;
      var d = describe(el, i);
      d.v = String(el.value).slice(0, 200);
      if (el.tagName === 'SELECT' && el.selectedIndex >= 0) d.x = clean(el.options[el.selectedIndex].text, 60);
      fields.push(d);
      list.push(el);
    }
    if (fields.length < 2) return;
    var key = JSON.stringify(fields);
    var now = Date.now();
    if (key === last && now - lastAt < 1500) return;
    last = key;
    lastAt = now;
    seq++;
    var n = seq;
    send({ e: 'submit', s: n, fields: fields });
    // Did the form go away (an SPA step, a confirmation) without the page navigating?
    setTimeout(function () {
      if (n !== seq) return;
      var gone = list.every(function (el) { return !el.isConnected || !usable(el); });
      send({ e: 'after', s: n, gone: gone });
    }, Math.max(DEBOUNCE * 4, 1200));
  }
  function onSubmit(ev) {
    if (!ev.isTrusted || !ev.target || !ev.target.querySelector) return;
    submitted(ev.target);
  }
  function buttonClick(ev) {
    var t = realTarget(ev);
    if (!t || !t.closest) return;
    var button = t.closest('button, input[type=submit], input[type=button], [role=button]');
    if (!button) return;
    var text = (button.getAttribute('aria-label') || '') + ' ' + (button.id || '') + ' ' + (button.name || '') + ' ' + (button.title || '');
    if (button.hasAttribute('aria-pressed') || NOT_SUBMIT.test(text)) return;
    submitted(button.form || (button.closest('form') || 'none'));
  }

  // --- Filling (the browser calls this after the user picked a suggestion) ------------------
  function norm(text) {
    return String(text || '').toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/\s+/g, ' ').trim();
  }
  function matchOption(el, cands) {
    var opts = el.options, c, i;
    for (c = 0; c < cands.length; c++) {          // value, exactly
      var v = norm(cands[c]);
      if (!v) continue;
      for (i = 0; i < opts.length; i++) if (!opts[i].disabled && norm(opts[i].value) === v) return i;
    }
    for (c = 0; c < cands.length; c++) {          // visible text, exactly
      var t = norm(cands[c]);
      if (!t) continue;
      for (i = 0; i < opts.length; i++) if (!opts[i].disabled && norm(opts[i].text) === t) return i;
    }
    for (c = 0; c < cands.length; c++) {          // "Germany (Deutschland)", "12 - December"
      var p = norm(cands[c]);
      if (p.length < 3) continue;
      for (i = 0; i < opts.length; i++) {
        var o = norm(opts[i].text);
        if (!opts[i].disabled && o && (o.indexOf(p + ' ') === 0 || o.indexOf(p + ' (') === 0 || o.indexOf(p + ',') === 0)) return i;
      }
    }
    return -1;
  }
  function setValue(el, cands) {
    var win = el.ownerDocument.defaultView;
    if (el.tagName === 'SELECT') {
      var idx = matchOption(el, cands);
      if (idx < 0) return false;
      el.selectedIndex = idx;
    } else {
      var proto = el.tagName === 'TEXTAREA' ? win.HTMLTextAreaElement.prototype : win.HTMLInputElement.prototype;
      var setter = Object.getOwnPropertyDescriptor(proto, 'value').set;
      // The prototype's setter: a framework that wraps the instance's `value` (React) does not
      // see the change as its own and so handles the input event as typing.
      setter.call(el, cands[0]);
    }
    el.dispatchEvent(new win.Event('input', { bubbles: true, composed: true }));
    el.dispatchEvent(new win.Event('change', { bubbles: true }));
    return true;
  }
  function tint(el, ms) {
    var style = el.style, old = style.getPropertyValue('background-color'), prio = style.getPropertyPriority('background-color');
    var oldTransition = style.getPropertyValue('transition');
    style.setProperty('background-color', 'rgba(125, 170, 255, 0.28)', 'important');
    setTimeout(function () {
      if (old) style.setProperty('background-color', old, prio); else style.removeProperty('background-color');
      if (oldTransition) style.setProperty('transition', oldTransition); else style.removeProperty('transition');
    }, ms);
  }
  var api = {};
  Object.defineProperty(api, 'fill', {
    value: function (nonce, items, highlightMs) {
      if (nonce !== NONCE || !items) return 0;
      var done = 0;
      for (var k = 0; k < items.length; k++) {
        var i = items[k][0], cands = items[k][1];
        var el = els[i];
        // The field must still be the one the browser classified, and still be one the user sees.
        if (!el || !cands || !cands.length || fingerprint(el) !== metas[i] || !wanted(el) || !usable(el)) continue;
        if (setValue(el, cands)) {
          done++;
          if (highlightMs > 0) tint(el, highlightMs);
        }
      }
      return done;
    }
  });
  Object.defineProperty(window, '__axionFF', { value: api });

  function start() {
    watchDocument(document);
    scan(true);
    try { new MutationObserver(later).observe(document.documentElement, observed); } catch (e) { /* none */ }
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();
  window.addEventListener('pageshow', function () { lastSignature = null; scan(true); });
  document.addEventListener('visibilitychange', later);
})();
