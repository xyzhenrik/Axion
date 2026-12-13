// Runs the passkey bridge (bridge.js) against a stand-in window with a fake WebAuthn API and
// plays the browser's side: what the bridge reports, how answers, aborts, errors, conditional
// mediation and cross-origin frames behave.
// Usage: node bridge_test.js <path to bridge.js>. Exits non-zero when something is wrong.
'use strict';
const fs = require('fs');
const vm = require('vm');
const assert = require('assert');

const KEY = '__axpk_test';
const source = fs.readFileSync(process.argv[2], 'utf8').replace(/__KEY__/g, KEY).replace(/__PASS_MS__/g, '200');
const PREFIX = '\u0001axion:passkey:';

// One window (a frame): `parent` is the top window, `crossOrigin` makes it throw on access.
function makeWindow(origin, parent, crossOrigin) {
  const posts = [];
  const calls = [];
  const listeners = {};
  class CredentialsContainer {}
  const results = { create: null, get: null }; // functions (options) => Promise
  CredentialsContainer.prototype.create = function create(o) { calls.push(['create', o, this]); return results.create(o); };
  CredentialsContainer.prototype.get = function get(o) { calls.push(['get', o, this]); return results.get(o); };
  const PublicKeyCredential = function PublicKeyCredential() {};
  PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable = () => Promise.resolve(false);
  PublicKeyCredential.isConditionalMediationAvailable = () => Promise.resolve(false);
  PublicKeyCredential.getClientCapabilities = () => Promise.resolve({ hybridTransport: true, userVerifyingPlatformAuthenticator: false });
  const document = {
    activeElement: null,
    addEventListener: (t, f) => { (listeners[t] = listeners[t] || []).push(f); },
    removeEventListener: (t, f) => { listeners[t] = (listeners[t] || []).filter((g) => g !== f); },
  };
  const win = {
    console: { log: (m) => { if (String(m).startsWith(PREFIX)) posts.push(JSON.parse(String(m).slice(PREFIX.length))); } },
    CredentialsContainer, PublicKeyCredential, document,
    navigator: { credentials: new CredentialsContainer() },
    btoa: (s) => Buffer.from(s, 'binary').toString('base64'),
    crypto: { getRandomValues: (b) => { for (let i = 0; i < b.length; i++) b[i] = (Math.random() * 256) | 0; return b; } },
    ArrayBuffer, Uint8Array, Promise, DOMException, AbortController, JSON, Object, Array, String, Function, TypeError,
    setTimeout, clearTimeout,
  };
  const location = { origin, hostname: new URL(origin).hostname };
  win.window = win;
  if (parent) {
    Object.defineProperty(win, 'top', { get: () => crossOrigin ? { get location() { throw new Error('SecurityError'); } } : parent });
  } else {
    win.top = win;
  }
  win.location = location;
  vm.createContext(win);
  vm.runInContext(source, win);
  return { win, posts, calls, results, listeners, nav: win.navigator.credentials };
}

const tick = () => new Promise((r) => setImmediate(r));
const pk = () => ({ challenge: new Uint8Array([1, 2]), rp: { name: 'Ex' }, user: { id: new Uint8Array([1, 2, 3]), name: 'ada', displayName: 'Ada' }, pubKeyCredParams: [{ type: 'public-key', alg: -7 }] });
const answer = (w, id, verdict) => vm.runInContext(`window['${KEY}'].answer('${id}', '${verdict}')`, w.win);
const cred = { id: 'AQ', rawId: new Uint8Array([1]).buffer };

async function main() {
  // Passwords and other credential types never reach the browser.
  {
    const t = makeWindow('https://example.com');
    t.results.get = () => Promise.resolve('password-cred');
    assert.strictEqual(await t.nav.get({ password: true }), 'password-cred');
    assert.strictEqual(t.posts.length, 0);
  }
  // create: reported with the page's values, waits for the browser, then calls the original
  // with exactly the page's options; the result goes to the page and "done" to the browser.
  {
    const t = makeWindow('https://login.example.com');
    t.results.create = () => Promise.resolve(cred);
    const options = { publicKey: Object.assign(pk(), { excludeCredentials: [{ type: 'public-key', id: new Uint8Array([9, 9]), transports: ['internal'] }], authenticatorSelection: { authenticatorAttachment: 'platform', residentKey: 'required' } }) };
    const p = t.nav.create(options);
    await tick();
    assert.strictEqual(t.calls.length, 0, 'nothing reaches the authenticator before the answer');
    const req = t.posts[0];
    assert.strictEqual(req.op, 'create');
    assert.strictEqual(req.rpId, 'login.example.com', 'rp.id defaults to the host');
    assert.strictEqual(req.origin, 'https://login.example.com');
    assert.strictEqual(req.top, true);
    assert.deepStrictEqual(req.user, { id: 'AQID', name: 'ada', displayName: 'Ada' });
    assert.deepStrictEqual(req.exclude, [{ id: 'CQk', transports: ['internal'] }]);
    assert.strictEqual(req.attachment, 'platform');
    assert(/^[0-9a-f]{24}$/.test(req.id));
    answer(t, req.id, 'proceed');
    assert.strictEqual(await p, cred);
    assert.strictEqual(t.calls[0][1], options, 'the original gets the page\'s own options');
    assert.strictEqual(t.calls[0][2], t.nav, 'and the page\'s `this`');
    assert.deepStrictEqual(t.posts[1], { op: 'done', id: req.id, ok: true, credential: 'AQ' });
    // A second answer for the same request does nothing.
    answer(t, req.id, 'deny');
  }
  // deny: NotAllowedError, as Chromium reports a cancelled request; the original never runs.
  {
    const t = makeWindow('https://example.com');
    const p = t.nav.create({ publicKey: pk() });
    await tick();
    answer(t, t.posts[0].id, 'deny');
    await assert.rejects(p, (e) => e.name === 'NotAllowedError' && /timed out or was not allowed/.test(e.message));
    assert.strictEqual(t.calls.length, 0);
  }
  // busy: OperationError like Chromium's "A request is already pending."
  {
    const t = makeWindow('https://example.com');
    const p = t.nav.get({ publicKey: { challenge: new Uint8Array(1) } });
    await tick();
    answer(t, t.posts[0].id, 'busy');
    await assert.rejects(p, (e) => e.name === 'OperationError');
  }
  // The original's error reaches the page unchanged; the browser hears it failed.
  {
    const t = makeWindow('https://example.com');
    const error = new DOMException('The user attempted to register an authenticator that contains one of the credentials already registered with the relying party.', 'InvalidStateError');
    t.results.create = () => Promise.reject(error);
    const p = t.nav.create({ publicKey: pk() });
    await tick();
    answer(t, t.posts[0].id, 'proceed');
    await assert.rejects(p, (e) => e === error);
    assert.deepStrictEqual(t.posts[1], { op: 'done', id: t.posts[0].id, ok: false, error: 'InvalidStateError' });
  }
  // Aborting while the prompt is up: rejected with the signal's reason, the browser is told.
  {
    const t = makeWindow('https://example.com');
    const ctl = new AbortController();
    const p = t.nav.create({ publicKey: pk(), signal: ctl.signal });
    await tick();
    const reason = new DOMException('gone', 'AbortError');
    ctl.abort(reason);
    await assert.rejects(p, (e) => e === reason);
    assert.deepStrictEqual(t.posts[1], { op: 'cancel', id: t.posts[0].id });
    answer(t, t.posts[0].id, 'proceed');
    await tick();
    assert.strictEqual(t.calls.length, 0, 'a late answer runs nothing');
  }
  // Already aborted: straight to the original (which rejects as Chromium does).
  {
    const t = makeWindow('https://example.com');
    t.results.create = () => Promise.reject(new DOMException('aborted', 'AbortError'));
    const ctl = new AbortController();
    ctl.abort();
    await assert.rejects(t.nav.create({ publicKey: pk(), signal: ctl.signal }), (e) => e.name === 'AbortError');
    assert.strictEqual(t.posts.length, 0);
  }
  // pass: Chromium's own WebAuthn, ended as a timeout when it never answers.
  {
    const t = makeWindow('https://example.com');
    let seen;
    t.results.create = (o) => { seen = o; return new Promise((_, reject) => o.signal.addEventListener('abort', () => reject(new DOMException('x', 'AbortError')))); };
    const p = t.nav.create({ publicKey: Object.assign(pk(), { authenticatorSelection: { authenticatorAttachment: 'cross-platform' } }) });
    await tick();
    answer(t, t.posts[0].id, 'pass');
    await assert.rejects(p, (e) => e.name === 'NotAllowedError');
    assert(seen.signal, 'the original got a signal of the bridge');
  }
  // Conditional mediation: nothing until a webauthn field is focused; then "focus" is
  // reported; after the pick the original runs without `mediation` but with the signal.
  {
    const t = makeWindow('https://example.com');
    t.results.get = () => Promise.resolve(cred);
    const ctl = new AbortController();
    const p = t.nav.get({ publicKey: { challenge: new Uint8Array(1), rpId: 'example.com' }, mediation: 'conditional', signal: ctl.signal });
    await tick();
    const req = t.posts[0];
    assert.strictEqual(req.conditional, true);
    answer(t, req.id, 'wait');
    const plain = { tagName: 'INPUT', getAttribute: () => 'username' };
    const field = { tagName: 'INPUT', getAttribute: () => 'username webauthn', getBoundingClientRect: () => ({ left: 1, top: 2, width: 3, height: 4 }) };
    t.listeners.focusin.forEach((f) => f({ target: plain, isTrusted: true }));
    t.listeners.focusin.forEach((f) => f({ target: field, isTrusted: false }));
    assert.strictEqual(t.posts.length, 1, 'other fields and made-up events say nothing');
    t.listeners.focusin.forEach((f) => f({ target: field, isTrusted: true }));
    assert.deepStrictEqual(t.posts[1], { op: 'focus', id: req.id, rect: [1, 2, 3, 4] });
    answer(t, req.id, 'proceed');
    assert.strictEqual(await p, cred);
    assert.strictEqual(t.calls[0][1].mediation, undefined);
    assert.strictEqual(t.calls[0][1].signal, ctl.signal);
    assert.strictEqual(t.listeners.focusin.length, 0, 'the field watch ends with the request');
  }
  // Conditional request aborted by the page (it wants a modal one now).
  {
    const t = makeWindow('https://example.com');
    const ctl = new AbortController();
    const p = t.nav.get({ publicKey: { challenge: new Uint8Array(1) }, mediation: 'conditional', signal: ctl.signal });
    await tick();
    ctl.abort();
    await assert.rejects(p, (e) => e.name === 'AbortError');
    assert.strictEqual(t.posts[1].op, 'cancel');
    assert.strictEqual(t.listeners.focusin.length, 0);
  }
  // A same-origin frame uses the top frame's bridge; a cross-origin one is left to Chromium.
  {
    const top = makeWindow('https://example.com');
    const same = makeWindow('https://example.com', top.win, false);
    same.results.get = () => Promise.resolve(cred);
    const p = same.nav.get({ publicKey: { challenge: new Uint8Array(1) } });
    await tick();
    assert.strictEqual(same.posts[0].top, false);
    answer(top, same.posts[0].id, 'proceed');
    assert.strictEqual(await p, cred);
    const cross = makeWindow('https://ads.example.net', top.win, true);
    cross.results.get = () => Promise.resolve('chromium');
    assert.strictEqual(await cross.nav.get({ publicKey: { challenge: new Uint8Array(1) } }), 'chromium');
    assert.strictEqual(cross.posts.length, 0, 'cross-origin frames never ask');
    assert.strictEqual(await cross.win.PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable(), false);
  }
  // Feature detection says a platform authenticator is there; wrappers look native.
  {
    const t = makeWindow('https://example.com');
    const P = t.win.PublicKeyCredential;
    assert.strictEqual(await P.isUserVerifyingPlatformAuthenticatorAvailable(), true);
    assert.strictEqual(await P.isConditionalMediationAvailable(), true);
    const caps = await P.getClientCapabilities();
    assert.strictEqual(caps.userVerifyingPlatformAuthenticator, true);
    assert.strictEqual(caps.passkeyPlatformAuthenticator, true);
    assert.strictEqual(caps.hybridTransport, true, 'other capabilities stay');
    assert.strictEqual(t.win.CredentialsContainer.prototype.create.name, 'create');
    assert(/function create/.test(t.win.CredentialsContainer.prototype.create.toString()));
    // Running the bridge twice in a frame changes nothing.
    vm.runInContext(source, t.win);
    const p = t.nav.get({ publicKey: { challenge: new Uint8Array(1) } });
    await tick();
    assert.strictEqual(t.posts.length, 1);
    answer(t, t.posts[0].id, 'deny');
    await assert.rejects(p);
  }
  console.log('passkey bridge: ok');
}

main().catch((e) => { console.error(e); process.exit(1); });
