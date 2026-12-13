// Axion passkeys: tells the browser about a page's WebAuthn requests before they reach the
// authenticator, so it can ask the user and load the right passkey (and only that one) into
// its platform authenticator. Runs in every frame as the document starts.
//
// It only ever handles `publicKey` requests of the top frame and of same-origin frames;
// everything else (passwords, federated, OTP credentials, cross-origin frames) goes to the
// original API untouched. It decides nothing and holds no credentials: the browser answers
// "proceed" (the authenticator is ready: the original API runs with the page's own options,
// so Chromium checks origin, RP ID, permissions policy, timeouts and abort as always),
// "pass" (not ours: the original API runs, e.g. a security key), or "deny" (the user said no:
// NotAllowedError, as Chromium reports a cancelled request).
(function () {
  'use strict';
  var KEY = '__KEY__';
  // Requests left to Chromium end after this (Chromium shows no security key prompt here and
  // would wait forever, blocking the page's later requests).
  var PASS_MS = __PASS_MS__;
  var PREFIX = '\u0001axion:passkey:';
  var w = window;
  if (Object.prototype.hasOwnProperty.call(w, KEY + 'f')) return;
  Object.defineProperty(w, KEY + 'f', { value: true });
  var Container = w.CredentialsContainer;
  var PKC = w.PublicKeyCredential;
  if (!Container || !PKC || !w.navigator.credentials) return; // not a secure context
  var proto = Container.prototype;
  var origCreate = proto.create, origGet = proto.get;
  // Taken now, before the page's own scripts could replace them.
  var log = w.console.log.bind(w.console);
  var stringify = JSON.stringify;
  var hasOwn = Object.prototype.hasOwnProperty;
  var NOT_ALLOWED = 'The operation either timed out or was not allowed. ' +
    'See: https://www.w3.org/TR/webauthn-2/#sctn-privacy-considerations-client.';

  function post(message) {
    try { log(PREFIX + stringify(message)); } catch (e) {}
  }

  // The top frame keeps the requests waiting for an answer; same-origin frames use its.
  function makeBridge() {
    var waiting = {};
    return {
      wait: function (id, resolve) { waiting[id] = resolve; },
      drop: function (id) { delete waiting[id]; },
      answer: function (id, verdict) {
        var resolve = waiting[id];
        if (!resolve) return;
        // A conditional request stays waiting until the user picks a passkey.
        if (verdict === 'wait') return;
        delete waiting[id];
        resolve(verdict);
      }
    };
  }
  if (w === w.top) Object.defineProperty(w, KEY, { value: makeBridge() });
  function bridge() {
    try {
      if (w === w.top) return w[KEY];
      if (w.top.location.origin !== w.location.origin) return null;
      return w.top[KEY] || null;
    } catch (e) {
      return null; // a cross-origin frame: not ours
    }
  }

  function bytes(source) {
    if (source instanceof ArrayBuffer) return new Uint8Array(source);
    if (ArrayBuffer.isView(source)) return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
    throw new TypeError('not a BufferSource');
  }
  function b64url(source) {
    var b = bytes(source), s = '';
    for (var i = 0; i < b.length; i++) s += String.fromCharCode(b[i]);
    return w.btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  }
  function newId() {
    var b = new Uint8Array(12);
    w.crypto.getRandomValues(b);
    var s = '';
    for (var i = 0; i < b.length; i++) s += (b[i] < 16 ? '0' : '') + b[i].toString(16);
    return s;
  }
  function descriptors(list) {
    var out = [];
    for (var i = 0; list && i < list.length && i < 64; i++) {
      var d = list[i];
      out.push({ id: b64url(d.id), transports: Array.isArray(d.transports) ? d.transports.slice(0, 8) : [] });
    }
    return out;
  }
  function text(v, max) { return typeof v === 'string' ? v.slice(0, max) : ''; }
  function describeCreate(pk) {
    var rp = pk.rp || {}, user = pk.user || {}, sel = pk.authenticatorSelection || {};
    return {
      op: 'create',
      origin: w.location.origin,
      top: w === w.top,
      rpId: text(rp.id, 253) || w.location.hostname,
      rpName: text(rp.name, 200),
      user: { id: b64url(user.id), name: text(user.name, 200), displayName: text(user.displayName, 200) },
      exclude: descriptors(pk.excludeCredentials),
      attachment: text(sel.authenticatorAttachment, 32),
      residentKey: text(sel.residentKey, 32) || (sel.requireResidentKey ? 'required' : ''),
      uv: text(sel.userVerification, 32) || 'preferred',
      challenge: !!pk.challenge,
      timeout: typeof pk.timeout === 'number' ? pk.timeout : 0
    };
  }
  function describeGet(pk, conditional) {
    return {
      op: 'get',
      origin: w.location.origin,
      top: w === w.top,
      rpId: text(pk.rpId, 253) || w.location.hostname,
      allow: descriptors(pk.allowCredentials),
      uv: text(pk.userVerification, 32) || 'preferred',
      conditional: conditional,
      challenge: !!pk.challenge,
      timeout: typeof pk.timeout === 'number' ? pk.timeout : 0
    };
  }

  // Asks the browser; resolves with its verdict, rejects if the page aborts first.
  function ask(b, req, signal) {

    return new Promise(function (resolve, reject) {
      function onAbort() {
        b.drop(req.id);
        post({ op: 'cancel', id: req.id });
        reject(signal.reason !== undefined ? signal.reason : new DOMException('The operation was aborted.', 'AbortError'));
      }
      b.wait(req.id, function (verdict) {
        if (signal) signal.removeEventListener('abort', onAbort);
        resolve(verdict);
      });
      if (signal) signal.addEventListener('abort', onAbort);
      post(req);
    });
  }
  // The original call ran: the browser hears how it ended (to store or update the passkey
  // and empty its authenticator); the page gets exactly what Chromium gave.
  function finish(id, promise) {
    return promise.then(function (credential) {
      post({ op: 'done', id: id, ok: true, credential: credential && credential.rawId ? b64url(credential.rawId) : '' });
      return credential;
    }, function (error) {
      post({ op: 'done', id: id, ok: false, error: error && error.name ? String(error.name) : '' });
      throw error;
    });
  }

  // Chromium's own WebAuthn, ended as a timeout (NotAllowedError) after the site's timeout or
  // PASS_MS, whichever is shorter; the page's own abort still works.
  function passThrough(self, options, original) {
    var limit = PASS_MS, t = options.publicKey.timeout, page = options.signal;
    if (typeof t === 'number' && t > 0 && t < limit) limit = t;
    var ctl = new AbortController(), timedOut = false;
    if (page) page.addEventListener('abort', function () { ctl.abort(page.reason); });
    var timer = setTimeout(function () { timedOut = true; ctl.abort(); }, limit);
    var call = {};
    for (var k in options) call[k] = options[k];
    call.signal = ctl.signal;
    return original.call(self, call).then(function (v) {
      clearTimeout(timer);
      return v;
    }, function (e) {
      clearTimeout(timer);
      if (timedOut) throw new DOMException(NOT_ALLOWED, 'NotAllowedError');
      throw e;
    });
  }

  function handle(self, options, original, describe) {
    var pk = options && typeof options === 'object' ? options.publicKey : null;
    if (!pk) return original.call(self, options);
    var b = bridge();
    var signal = options.signal;
    if (signal && signal.aborted) return original.call(self, options);
    if (!b) return passThrough(self, options, original);
    var req;
    try {
      req = describe(pk, options);
    } catch (e) {
      return passThrough(self, options, original); // malformed: Chromium says how
    }
    req.id = newId();
    var conditional = req.conditional === true;
    if (conditional) watchFields(req);
    return ask(b, req, signal).then(function (verdict) {
      if (conditional) unwatchFields(req.id);
      if (verdict === 'deny') throw new DOMException(NOT_ALLOWED, 'NotAllowedError');
      if (verdict === 'busy') throw new DOMException('A request is already pending.', 'OperationError');
      if (verdict !== 'proceed') return passThrough(self, options, original);
      var call = options;
      if (conditional) {
        // The user picked the passkey in Axion's list: the authenticator holds it alone.
        call = {};
        for (var k in options) if (k !== 'mediation') call[k] = options[k];
      }
      return finish(req.id, original.call(self, call));
    }, function (error) {
      if (conditional) unwatchFields(req.id);
      throw error;
    });
  }

  // Conditional mediation: Axion's passkey list comes up when the user focuses a field marked
  // `autocomplete="… webauthn"` while the page waits for a passkey.
  var conditionalIds = [];
  function isPasskeyField(el) {
    if (!el || el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA') return false;
    var tokens = String(el.getAttribute('autocomplete') || '').toLowerCase().split(/\s+/);
    return tokens.indexOf('webauthn') >= 0;
  }
  function onFocus(event) {
    // Only real focus changes: a page cannot bring the list up with a made-up event.
    if (!conditionalIds.length || !event.isTrusted || !isPasskeyField(event.target)) return;
    var r = event.target.getBoundingClientRect ? event.target.getBoundingClientRect() : null;
    post({ op: 'focus', id: conditionalIds[conditionalIds.length - 1], rect: r ? [r.left, r.top, r.width, r.height] : null });
  }
  function watchFields(req) {
    conditionalIds.push(req.id);
    if (conditionalIds.length === 1) w.document.addEventListener('focusin', onFocus, true);
    // Already in the field when the request starts.
    var active = w.document.activeElement;
    if (isPasskeyField(active)) setTimeout(function () { onFocus({ target: active, isTrusted: true }); }, 0);
  }
  function unwatchFields(id) {
    var i = conditionalIds.indexOf(id);
    if (i >= 0) conditionalIds.splice(i, 1);
    if (!conditionalIds.length) w.document.removeEventListener('focusin', onFocus, true);
  }

  // Native-looking replacements (`toString` as the original's).
  function replace(target, name, fn, original) {
    try {
      Object.defineProperty(fn, 'name', { value: name });
      Object.defineProperty(fn, 'toString', { value: function () { return Function.prototype.toString.call(original); } });
      var d = Object.getOwnPropertyDescriptor(target, name) || { writable: true, enumerable: true, configurable: true };
      Object.defineProperty(target, name, { value: fn, writable: d.writable, enumerable: d.enumerable, configurable: d.configurable });
    } catch (e) {}
  }
  replace(proto, 'create', function create(options) {
    return handle(this, options, origCreate, describeCreate);
  }, origCreate);
  replace(proto, 'get', function get(options) {
    return handle(this, options, origGet, function (pk, o) { return describeGet(pk, o.mediation === 'conditional'); });
  }, origGet);

  // Axion's platform authenticator is there (in the top frame and same-origin frames).
  var uvpaa = PKC.isUserVerifyingPlatformAuthenticatorAvailable;
  if (uvpaa) replace(PKC, 'isUserVerifyingPlatformAuthenticatorAvailable', function () {
    return bridge() ? Promise.resolve(true) : uvpaa.call(PKC);
  }, uvpaa);
  var cma = PKC.isConditionalMediationAvailable;
  if (cma) replace(PKC, 'isConditionalMediationAvailable', function () {
    return bridge() ? Promise.resolve(true) : cma.call(PKC);
  }, cma);
  var caps = PKC.getClientCapabilities;
  if (caps) replace(PKC, 'getClientCapabilities', function () {
    return caps.call(PKC).then(function (c) {
      if (!bridge()) return c;
      var out = {};
      for (var k in c) if (hasOwn.call(c, k)) out[k] = c[k];
      out.conditionalGet = true;
      out.passkeyPlatformAuthenticator = true;
      out.userVerifyingPlatformAuthenticator = true;
      return out;
    });
  }, caps);
})();
