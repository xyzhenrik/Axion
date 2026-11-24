// Axion Passwords: describes the page's sign-in fields to the browser. Runs in the top frame
// only, so cross-site iframes are never looked at. It decides nothing: the browser classifies
// the fields (axion-vault formparse, a port of Chromium's form parser) and judges whether a
// sign-in worked. It never reads a password before the user submits, and it never fills
// anything: filling is a separate script the browser runs after the user picked a login.
(function () {
  if (window !== window.top || window.__axionPasswords) return;
  window.__axionPasswords = true;
  var PREFIX = '\u0001axion:vault:';
  var SETTLE = __SETTLE_MS__;
  // Taken now, before the page's own scripts could replace it.
  var log = console.log.bind(console);
  function post(message) {
    try { log(PREFIX + JSON.stringify(message)); } catch (e) {}
  }

  var typedIn = new WeakSet();       // fields the user typed into
  var HIDDEN_USER = /user|login|mail|account|ident|member|benutzer|konto/i;

  function visible(el) {
    if (el.disabled) return false;
    var r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    var s = getComputedStyle(el);
    return s.visibility !== 'hidden' && s.display !== 'none' && s.opacity !== '0';
  }
  function labelOf(el) {
    var parts = [el.placeholder || '', el.getAttribute('aria-label') || ''];
    try {
      var labels = el.labels;
      for (var i = 0; labels && i < labels.length && i < 2; i++) parts.push(labels[i].textContent || '');
    } catch (e) {}
    return parts.join(' ').replace(/\s+/g, ' ').trim().slice(0, 100);
  }
  // One <input> as a plain description (null: not a field the parser cares about).
  function describe(el, index, withValue, groups) {
    var t = (el.type || 'text').toLowerCase();
    if (t === 'password') el.__axionWasPassword = true;
    else if (el.__axionWasPassword && (t === 'text' || t === 'email')) t = 'password';
    var name = el.name || '', id = el.id || '';
    if (t === 'hidden') {
      if (!withValue || !HIDDEN_USER.test(name + ' ' + id) || !el.value) return null;
    } else if (['text', 'email', 'tel', 'url', 'search', 'number', 'password'].indexOf(t) < 0) {
      return null;
    }
    var g = el.form ? Array.prototype.indexOf.call(document.forms, el.form) : -1;
    var d = {
      i: index, t: t, n: name, d: id, l: t === 'hidden' ? '' : labelOf(el),
      a: el.getAttribute('autocomplete') || '', f: t !== 'hidden' && visible(el),
      r: !!el.readOnly, y: typedIn.has(el), u: !!el.__axionFilled, g: g
    };
    if (el.maxLength > 0) d.m = el.maxLength;
    if (withValue) d.v = el.value;
    return d;
  }
  // Every field of the page (scope null) or of one form / the formless rest (scope 'none').
  function collect(scope, withValue) {
    var all = document.querySelectorAll('input'), out = [];
    for (var i = 0; i < all.length && i < 300; i++) {
      var el = all[i];
      if (scope === 'none' ? el.form : (scope && el.form !== scope)) continue;
      var d = describe(el, i, withValue);
      if (d) out.push(d);
    }
    return out;
  }
  function errorShown() {
    var pw = document.querySelectorAll('input[type=password][aria-invalid=true], input[aria-invalid=true]');
    for (var i = 0; i < pw.length; i++) if (visible(pw[i])) return true;
    var alerts = document.querySelectorAll('[role=alert], [aria-live=assertive]');
    var bad = /incorrect|wrong|invalid|failed|try again|not (correct|match|recogni[sz]ed|found)|falsch|ungültig|fehlgeschlagen|nicht korrekt|erneut versuchen|incorrecto|erron/i;
    for (var j = 0; j < alerts.length; j++) {
      if (alerts[j].textContent && bad.test(alerts[j].textContent) && visible(alerts[j])) return true;
    }
    return false;
  }

  // The page's fields, whenever they change (names, types, visibility; never values).
  var lastSignature = null;
  function scan() {
    var fields = collect(null, false);
    var signature = JSON.stringify(fields);
    if (signature === lastSignature) return;
    lastSignature = signature;
    post({ e: 'scan', fields: fields });
  }

  // --- A submission: the user pressed Enter or a button, or the form's submit fired ---------
  var seq = 0, armedAt = 0, pending = 0, checkTimer = 0;
  var last = '', lastAt = 0;
  function submitted(scope) {
    var fields = collect(scope, true);
    var key = JSON.stringify(fields);
    var now = Date.now();
    if (key === last && now - lastAt < 1500) return;
    last = key;
    lastAt = now;
    seq++;
    armedAt = now;
    post({ e: 'submit', s: seq, fields: fields });
    scheduleCheck(seq);
  }
  // After the request(s) the submit started are done and the page had time to react: is a
  // sign-in form still there? (Only for the latest submit.)
  function scheduleCheck(n) {
    clearTimeout(checkTimer);
    var waited = 0;
    (function poll() {
      if (n !== seq) return;
      if (pending > 0 && waited < SETTLE * 10) {
        waited += 100;
        checkTimer = setTimeout(poll, 100);
        return;
      }
      checkTimer = setTimeout(function () {
        if (n !== seq) return;
        var pws = document.querySelectorAll('input[type=password]'), form = false, cleared = true;
        for (var i = 0; i < pws.length; i++) {
          if (!visible(pws[i])) continue;
          form = true;
          if (pws[i].value) cleared = false;
        }
        post({ e: 'after', s: n, form: form, cleared: cleared, invalid: errorShown() });
      }, SETTLE);
    })();
  }

  var NOT_SUBMIT = /show|hide|reveal|toggle|visib|eye|anzeigen|verbergen|zeigen|generate|suggest/i;
  document.addEventListener('submit', function (ev) {
    if (!ev.isTrusted || !ev.target || !ev.target.querySelector) return;
    submitted(ev.target);
  }, true);
  // Sites that sign in from script: Enter in a field, or a click on a button.
  document.addEventListener('keydown', function (ev) {
    var t = ev.target;
    if (!ev.isTrusted || ev.key !== 'Enter' || !t || t.tagName !== 'INPUT') return;
    submitted(t.form || 'none');
  }, true);
  document.addEventListener('click', function (ev) {
    if (!ev.isTrusted || !ev.target || !ev.target.closest) return;
    var button = ev.target.closest('button, input[type=submit], input[type=button], [role=button]');
    if (!button) return;
    var text = (button.getAttribute('aria-label') || '') + ' ' + (button.id || '') + ' ' + (button.className && button.className.baseVal === undefined ? button.className : '') + ' ' + (button.name || '') + ' ' + (button.title || '');
    if (button.hasAttribute('aria-pressed') || NOT_SUBMIT.test(text)) return;
    submitted(button.form || (button.closest('form') || 'none'));
  }, true);

  // The user focused or typed into a field: the browser matches the index against the sign-in
  // fields it classified (typing into one means the fill offer is no longer wanted).
  var focusAt = 0;
  document.addEventListener('focusin', function (ev) {
    var t = ev.target, now = Date.now();
    if (!ev.isTrusted || !t || t.tagName !== 'INPUT' || now - focusAt < 500) return;
    focusAt = now;
    post({ e: 'focus', i: Array.prototype.indexOf.call(document.querySelectorAll('input'), t) });
  }, true);
  document.addEventListener('input', function (ev) {
    var t = ev.target;
    if (!ev.isTrusted || !t || t.tagName !== 'INPUT') return;
    if (typedIn.has(t)) return;
    typedIn.add(t);
    post({ e: 'typing', i: Array.prototype.indexOf.call(document.querySelectorAll('input'), t) });
  }, true);

  // Requests a submit starts (sign-in over fetch / XHR, no navigation): their status tells
  // a rejected login from an accepted one. Only non-GET requests within a few seconds of a
  // user submit are looked at, and the page still gets its own response untouched.
  function armed() { return armedAt && Date.now() - armedAt < 10000; }
  function finished(status) { pending = Math.max(0, pending - 1); post({ e: 'net', s: seq, c: status }); }
  try {
    var realFetch = window.fetch;
    if (realFetch) {
      window.fetch = function (input, init) {
        var method = (init && init.method) || (input && input.method) || 'GET';
        var track = armed() && String(method).toUpperCase() !== 'GET';
        if (track) pending++;
        var result = realFetch.apply(this, arguments);
        if (track) result.then(function (r) { finished(r.status); }, function () { finished(0); });
        return result;
      };
    }
    var proto = XMLHttpRequest.prototype, realOpen = proto.open, realSend = proto.send;
    proto.open = function (method) { this.__axionMethod = String(method).toUpperCase(); return realOpen.apply(this, arguments); };
    proto.send = function () {
      if (armed() && this.__axionMethod && this.__axionMethod !== 'GET') {
        pending++;
        this.addEventListener('loadend', function () { finished(this.status); });
      }
      return realSend.apply(this, arguments);
    };
  } catch (e) {}

  var timer = 0;
  function later() {
    if (!timer) timer = setTimeout(function () { timer = 0; scan(); }, 400);
  }
  function start() {
    scan();
    try {
      new MutationObserver(later).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['type', 'style', 'class', 'hidden'] });
    } catch (e) {}
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();
  window.addEventListener('pageshow', function () { lastSignature = null; scan(); });
})();
