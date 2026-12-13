#!/usr/bin/env python3
"""A tiny WebAuthn relying party for testing Axion's passkeys on `localhost` (an RP ID of
`localhost` is allowed over plain http). Not for real use.

    python3 -I tools/webauthn-rp/rp.py [port] [state.json]

Then open http://localhost:<port>/?do=<scenario>&user=<name>. Scenarios:
  probe       call create() and get() with minimal options and report what happens
  register    create a discoverable passkey (attestation "none"), verify it, store it
  login       sign in with a stored passkey (discoverable: empty allowCredentials)
  login-allow sign in naming the stored credential ids in allowCredentials
  wrongrp     create() with rp.id "example.com" (must fail with SecurityError)
  security-key create() with authenticatorAttachment "cross-platform" (a hardware key)
  conditional get() with mediation "conditional" and an autocomplete="username webauthn" field

Every result goes to stdout as one `RESULT {...}` JSON line and into the page title.
Verification is real where it matters: clientDataJSON type/challenge/origin, rpIdHash, the
user-present flag, the ES256 signature over authData || SHA-256(clientDataJSON) against the
public key stored at registration, and a growing signCount.
"""

import base64
import hashlib
import json
import os
import struct
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec

RP_ID = "localhost"
CREDS = {}  # credential id (b64url) -> {"user", "x", "y", "sign_count"}
CHALLENGES = {}  # challenge -> user name (registration) or None


def b64u(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def unb64u(text):
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def cbor(data, i=0):
    """Decodes one CBOR item at `i`; returns (value, next index)."""
    head = data[i]
    major, info = head >> 5, head & 31
    i += 1
    if info < 24:
        arg = info
    elif info == 24:
        arg, i = data[i], i + 1
    elif info == 25:
        arg, i = struct.unpack(">H", data[i:i + 2])[0], i + 2
    elif info == 26:
        arg, i = struct.unpack(">I", data[i:i + 4])[0], i + 4
    elif info == 27:
        arg, i = struct.unpack(">Q", data[i:i + 8])[0], i + 8
    else:
        raise ValueError("indefinite CBOR is not supported")
    if major == 0:
        return arg, i
    if major == 1:
        return -1 - arg, i
    if major == 2:
        return bytes(data[i:i + arg]), i + arg
    if major == 3:
        return data[i:i + arg].decode(), i + arg
    if major == 4:
        out = []
        for _ in range(arg):
            v, i = cbor(data, i)
            out.append(v)
        return out, i
    if major == 5:
        out = {}
        for _ in range(arg):
            k, i = cbor(data, i)
            v, i = cbor(data, i)
            out[k] = v
        return out, i
    if major == 7:
        return {20: False, 21: True, 22: None}.get(arg, arg), i
    raise ValueError("unsupported CBOR")


def parse_auth_data(auth):
    rp_hash, flags, count = auth[:32], auth[32], struct.unpack(">I", auth[33:37])[0]
    out = {"rp_hash": rp_hash, "flags": flags, "sign_count": count}
    if flags & 0x40:
        aaguid = auth[37:53]
        n = struct.unpack(">H", auth[53:55])[0]
        cred_id = auth[55:55 + n]
        key, _ = cbor(auth, 55 + n)
        out.update(aaguid=aaguid.hex(), cred_id=cred_id, cose=key)
    return out


def check_client_data(raw, kind, origin):
    cd = json.loads(raw)
    if cd.get("type") != kind:
        raise ValueError(f"clientData type {cd.get('type')!r}")
    if cd.get("challenge") not in CHALLENGES:
        raise ValueError("unknown challenge")
    user = CHALLENGES.pop(cd["challenge"])
    if cd.get("origin") != origin:
        raise ValueError(f"origin {cd.get('origin')!r} != {origin!r}")
    return user


def flags_text(flags):
    names = [(0x01, "UP"), (0x04, "UV"), (0x08, "BE"), (0x10, "BS"), (0x40, "AT"), (0x80, "ED")]
    return ",".join(n for bit, n in names if flags & bit)


PAGE = r"""<!doctype html><meta charset=utf-8><title>webauthn rp</title>
<style>body{font:16px sans-serif;margin:2em}pre{white-space:pre-wrap}</style>
<h1>WebAuthn test RP</h1>
<form id=f><input id=username name=username autocomplete="username webauthn" placeholder="user"></form>
<pre id=out></pre>
<script>
const out = document.getElementById('out');
const q = new URLSearchParams(location.search);
const scenario = q.get('do') || 'probe';
const user = q.get('user') || 'alice';
const enc = (b) => btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g,'-').replace(/\//g,'_').replace(/=+$/,'');
const dec = (s) => Uint8Array.from(atob(s.replace(/-/g,'+').replace(/_/g,'/') + '==='.slice((s.length+3)%4)), c => c.charCodeAt(0));
async function post(path, body) {
  const r = await fetch(path, {method: 'POST', body: JSON.stringify(body)});
  return r.json();
}
async function report(result) {
  result.scenario = scenario;
  out.textContent += JSON.stringify(result, null, 1) + '\n';
  document.title = 'RESULT ' + (result.ok ? 'ok' : 'fail') + ' ' + scenario;
  await post('/log', result);
}
function err(e) { return {name: e && e.name, message: e && e.message}; }
async function timed(label, promise, ms) {
  const t0 = performance.now();
  let timer;
  const hang = new Promise((res) => { timer = setTimeout(() => res({hang: true}), ms); });
  try {
    const v = await Promise.race([promise.then((v) => ({value: v}), (e) => ({error: err(e)})), hang]);
    v.ms = Math.round(performance.now() - t0);
    return v;
  } finally { clearTimeout(timer); }
}
async function register(attachment, rpId) {
  const o = await post('/reg/options', {user, attachment, rpId});
  const pk = {
    challenge: dec(o.challenge), rp: o.rp, user: {id: dec(o.user.id), name: o.user.name, displayName: o.user.displayName},
    pubKeyCredParams: [{type: 'public-key', alg: -7}, {type: 'public-key', alg: -257}],
    authenticatorSelection: o.authenticatorSelection, attestation: 'none', timeout: 20000,
    excludeCredentials: o.exclude.map((id) => ({type: 'public-key', id: dec(id)})),
  };
  const r = await timed('create', navigator.credentials.create({publicKey: pk}), 25000);
  if (!r.value) return Object.assign({ok: false, step: 'create'}, r);
  const c = r.value;
  const v = await post('/reg/verify', {
    id: c.id, rawId: enc(c.rawId), type: c.type, attachment: c.authenticatorAttachment,
    clientDataJSON: enc(c.response.clientDataJSON), attestationObject: enc(c.response.attestationObject),
    transports: c.response.getTransports ? c.response.getTransports() : [],
  });
  return Object.assign({ms: r.ms}, v);
}
async function login(allow, mediation) {
  const o = await post('/login/options', {allow});
  const pk = {challenge: dec(o.challenge), rpId: o.rpId, userVerification: 'preferred', timeout: 20000,
    allowCredentials: o.allow.map((id) => ({type: 'public-key', id: dec(id)}))};
  const opts = {publicKey: pk};
  if (mediation) opts.mediation = mediation;
  const r = await timed('get', navigator.credentials.get(opts), mediation ? 60000 : 25000);
  if (!r.value) return Object.assign({ok: false, step: 'get'}, r);
  const c = r.value;
  const v = await post('/login/verify', {
    id: c.id, attachment: c.authenticatorAttachment,
    clientDataJSON: enc(c.response.clientDataJSON), authenticatorData: enc(c.response.authenticatorData),
    signature: enc(c.response.signature), userHandle: c.response.userHandle ? enc(c.response.userHandle) : null,
  });
  return Object.assign({ms: r.ms}, v);
}
async function probe() {
  const result = {ok: true, secure: window.isSecureContext};
  result.hasPKC = typeof PublicKeyCredential;
  try { result.uvpaa = await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable(); } catch (e) { result.uvpaa = err(e); }
  try { result.conditional = await PublicKeyCredential.isConditionalMediationAvailable(); } catch (e) { result.conditional = err(e); }
  try { result.caps = await PublicKeyCredential.getClientCapabilities(); } catch (e) { result.caps = err(e); }
  const o = await post('/reg/options', {user: 'probe'});
  const pk = {challenge: dec(o.challenge), rp: o.rp, user: {id: dec(o.user.id), name: 'probe', displayName: 'Probe'},
    pubKeyCredParams: [{type: 'public-key', alg: -7}], timeout: 8000};
  result.create = await timed('create', navigator.credentials.create({publicKey: pk}), 15000);
  const g = await post('/login/options', {allow: false});
  result.get = await timed('get', navigator.credentials.get({publicKey: {challenge: dec(g.challenge), rpId: 'localhost', timeout: 8000}}), 15000);
  return result;
}
async function main() {
  try {
    if (scenario === 'probe') return report(await probe());
    if (scenario === 'register') return report(await register(q.get('attachment') || 'platform'));
    if (scenario === 'security-key') return report(await register('cross-platform'));
    if (scenario === 'security-key-then-login') {
      // The request left to Chromium ends at its timeout; the page can ask again after it.
      const first = await register('cross-platform');
      const second = await login(false);
      return report(Object.assign(second, {first_error: first.error, first_ms: first.ms}));
    }
    if (scenario === 'login') return report(await login(false));
    if (scenario === 'login-allow') return report(await login(true));
    if (scenario === 'wrongrp') {
      const r = await register('platform', 'example.com');
      return report(Object.assign(r, {ok: !r.ok && r.error && r.error.name === 'SecurityError', expected: 'SecurityError'}));
    }
    if (scenario === 'conditional') {
      const avail = await PublicKeyCredential.isConditionalMediationAvailable();
      out.textContent += 'conditional available: ' + avail + '\n';
      // Focused before the request starts (a test window has no keyboard focus, so a focus
      // change later would not reach the page as a real event).
      if (q.get('focus')) document.getElementById('username').focus();
      const p = login(false, 'conditional');
      return report(Object.assign({available: avail}, await p));
    }
  } catch (e) { return report({ok: false, error: err(e)}); }
}
main();
</script>
"""


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def origin(self):
        return f"http://localhost:{self.server.server_port}"

    def reply(self, code, body, kind="application/json"):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path.startswith("/state"):
            return self.reply(200, {k: {"user": v["user"], "sign_count": v["sign_count"]} for k, v in CREDS.items()})
        if self.path == "/" or self.path.startswith("/?"):
            return self.reply(200, PAGE.encode(), "text/html; charset=utf-8")
        self.reply(404, {"error": "not found"})

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        try:
            out = getattr(self, "post_" + self.path.strip("/").replace("/", "_"))(body)
        except Exception as e:  # report every failure to the page
            out = {"ok": False, "error": {"name": type(e).__name__, "message": str(e)}}
        self.reply(200, out)

    def post_log(self, body):
        print("RESULT " + json.dumps(body, sort_keys=True), flush=True)
        return {}

    def post_reg_options(self, body):
        challenge = b64u(os.urandom(32))
        user = body.get("user", "alice")
        CHALLENGES[challenge] = user
        selection = {"residentKey": "required", "requireResidentKey": True, "userVerification": "preferred"}
        if body.get("attachment"):
            selection["authenticatorAttachment"] = body["attachment"]
        return {
            "challenge": challenge,
            "rp": {"id": body.get("rpId") or RP_ID, "name": "Axion Test RP"},
            "user": {"id": b64u(hashlib.sha256(user.encode()).digest()[:16]), "name": user, "displayName": user.title()},
            "authenticatorSelection": selection,
            "exclude": [k for k, v in CREDS.items() if v["user"] == user],
        }

    def post_reg_verify(self, body):
        user = check_client_data(unb64u(body["clientDataJSON"]), "webauthn.create", self.origin())
        att, _ = cbor(unb64u(body["attestationObject"]))
        auth = parse_auth_data(att["authData"])
        if auth["rp_hash"] != hashlib.sha256(RP_ID.encode()).digest():
            raise ValueError("rpIdHash mismatch")
        if not auth["flags"] & 0x01:
            raise ValueError("user not present")
        if "cose" not in auth or auth["cose"].get(3) != -7:
            raise ValueError("expected an ES256 credential key")
        cred_id = b64u(auth["cred_id"])
        if cred_id != body["rawId"]:
            raise ValueError("credential id mismatch")
        CREDS[cred_id] = {"user": user, "x": auth["cose"][-2], "y": auth["cose"][-3], "sign_count": auth["sign_count"]}
        save()
        return {"ok": True, "credential": cred_id, "fmt": att.get("fmt"), "aaguid": auth["aaguid"],
                "flags": flags_text(auth["flags"]), "sign_count": auth["sign_count"],
                "attachment": body.get("attachment"), "transports": body.get("transports")}

    def post_login_options(self, body):
        challenge = b64u(os.urandom(32))
        CHALLENGES[challenge] = None
        return {"challenge": challenge, "rpId": RP_ID, "allow": list(CREDS) if body.get("allow") else []}

    def post_login_verify(self, body):
        cred = CREDS.get(body["id"])
        if not cred:
            raise ValueError("unknown credential")
        raw_cd = unb64u(body["clientDataJSON"])
        check_client_data(raw_cd, "webauthn.get", self.origin())
        auth_raw = unb64u(body["authenticatorData"])
        auth = parse_auth_data(auth_raw)
        if auth["rp_hash"] != hashlib.sha256(RP_ID.encode()).digest():
            raise ValueError("rpIdHash mismatch")
        if not auth["flags"] & 0x01:
            raise ValueError("user not present")
        x, y = int.from_bytes(cred["x"], "big"), int.from_bytes(cred["y"], "big")
        key = ec.EllipticCurvePublicNumbers(x, y, ec.SECP256R1()).public_key()
        try:
            key.verify(unb64u(body["signature"]), auth_raw + hashlib.sha256(raw_cd).digest(), ec.ECDSA(hashes.SHA256()))
        except InvalidSignature:
            raise ValueError("bad signature")
        before = cred["sign_count"]
        if (auth["sign_count"] or before) and auth["sign_count"] <= before:
            raise ValueError(f"signCount did not grow ({before} -> {auth['sign_count']})")
        cred["sign_count"] = auth["sign_count"]
        save()
        return {"ok": True, "credential": body["id"], "signature": "valid", "sign_count_before": before,
                "sign_count": auth["sign_count"], "flags": flags_text(auth["flags"]),
                "attachment": body.get("attachment"), "user_handle": body.get("userHandle")}


STATE = None  # optional file the credentials are kept in (second argument)


def save():
    if STATE:
        data = {k: dict(v, x=v["x"].hex(), y=v["y"].hex()) for k, v in CREDS.items()}
        with open(STATE, "w") as f:
            json.dump(data, f)


def load():
    if STATE and os.path.exists(STATE):
        with open(STATE) as f:
            for k, v in json.load(f).items():
                CREDS[k] = dict(v, x=bytes.fromhex(v["x"]), y=bytes.fromhex(v["y"]))


def main():
    global STATE
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 0
    STATE = sys.argv[2] if len(sys.argv) > 2 else None
    load()
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"LISTENING http://localhost:{server.server_port}/", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
