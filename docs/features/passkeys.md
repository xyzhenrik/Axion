# Passkeys (WebAuthn)

Axion is a platform authenticator for WebAuthn: sites can create passkeys and sign in with them.
The passkeys live in the password vault on this device. Hardware security keys do not work yet.

## Spike: what CEF 156 does on its own (2026-12-13)

Tested in our CEF build (CEF 156.0.14, Chromium 156.0.8078.48, Alloy-style browsers, off-screen
rendering) against a local relying party, `tools/webauthn-rp/rp.py`, on `http://localhost` (an
RP ID of `localhost` is allowed over plain HTTP; the page is a secure context).

| Call | Result before this work |
|---|---|
| `PublicKeyCredential` | present, `isSecureContext` true |
| `isUserVerifyingPlatformAuthenticatorAvailable()` | `false` |
| `isConditionalMediationAvailable()` | `true` (Chromium says so; nothing would ever be offered) |
| `getClientCapabilities()` | `passkeyPlatformAuthenticator: true`, `hybridTransport: true`, `userVerifyingPlatformAuthenticator: false`, `conditionalGet: true` |
| `navigator.credentials.create({publicKey})`, `timeout: 8000` | **hangs**: no result after 15 s, the timeout is not honoured, no UI, nothing logged |
| a second `get()` on the same page afterwards | `OperationError: A request is already pending.` at once: one hung request blocks every later WebAuthn call of the page until it reloads |

Chrome's WebAuthn UI (the "Use your security key" sheets, PIN entry, account chooser) is tied to a
Chrome browser window; Alloy-style off-screen browsers have none, so the request waits for a
dialog that never comes. CEF's public API has no hook for it: no `webauthn`, `authenticator` or
`fido` handler in `include/` (only colour, pack resource and string ids). No command-line switch
changes this.

The DevTools `WebAuthn` domain does work, through `CefBrowserHost::ExecuteDevToolsMethod` (and
the remote debugging port, used for the spike with `tools`-free Node):

| Step | Result |
|---|---|
| `WebAuthn.enable {enableUI: false}`, no authenticator | `create()` ends with NotAllowedError after its timeout (6 s) |
| `addVirtualAuthenticator` (ctap2, internal, resident keys, UV), `automaticPresenceSimulation: false` | `create()` NotAllowedError after the timeout: without simulated presence the request is never answered, and there is no command to "press" it later |
| `setAutomaticPresenceSimulation(true)` | `create()` succeeds in 1 ms, `authenticatorAttachment: "platform"` |
| `getCredentials` | `credentialId`, `rpId`, **`privateKey` (PKCS#8, base64)**, `userHandle`, `signCount`, `backupEligibility`, `backupState`, `userName`, `userDisplayName` |
| `get()` | succeeds; `signCount` 1 → 2 |
| events | `WebAuthn.credentialAdded` / `credentialAsserted` fire, carrying the private key |
| credential read from one authenticator, `addCredential` into a new one (after `disable`/`enable`) | `get()` signs with it, counter continues |
| `WebAuthn.disable` | removes the authenticators; requests go to Chromium's own stack again (and hang again) |
| `execute_dev_tools_method` answers | can arrive **synchronously**, before the call returns its message id |

Facts that shaped the design:

- The private key can be taken out and put back: the vault can own the credentials, and the
  authenticator only needs to hold one for the length of a ceremony.
- "We decide when to answer" cannot be done with `automaticPresenceSimulation: false`. Instead the
  authenticator does not exist until the user said yes; it is created with presence simulated
  and removed right after.
- Chromium still checks everything itself while the virtual authenticator is in place: the RP ID
  against the origin (SecurityError, also trying the related-origins `.well-known/webauthn` of
  the claimed RP ID), page focus for `create()` ("The operation is not allowed at this time
  because the page does not have focus", seen for background tabs), `excludeCredentials`
  (InvalidStateError), timeouts and AbortSignal.
- Attestation: the virtual authenticator's credentials carry AAGUID
  `01020304-0506-0708-0102-030405060708` and, with `attestation: "none"` (the default and what
  nearly all passkey sites ask for), `fmt: "none"`.

Hardware security keys (USB HID FIDO2, NFC): with the virtual authenticator off, a request with
`authenticatorAttachment: "cross-platform"` goes to Chromium's real stack and hangs the same way
(no UI). No FIDO device was attached during the spike (no HID report descriptor with the FIDO
usage page `0xF1D0` under `/sys/class/hidraw`), so whether touching a key would complete such a
request without the UI is **untested**. A PIN prompt cannot be added from outside: CEF exposes no
hook for the CTAP PIN or "touch your key" steps. Aborting the hung request (AbortSignal) does end
it and frees the page for its next request (tested).

## Design

**Bridge** (`crates/axion-app/src/passkeys/bridge.js`, injected into every frame as the document
starts, like the other page scripts). It replaces `CredentialsContainer.prototype.create/get`
(with native-looking `name` and `toString`). Calls without `publicKey` go to the original
untouched. For `publicKey` it reports the request to the browser (RP ID, origin, top frame or
not, user name and id, allow/exclude credential ids and transports, user verification,
attachment, conditional, timeout; never the challenge) and waits for the verdict:

- `proceed`: the authenticator is ready; the **original API runs with the page's own options**
  (same object, same `this`, same AbortSignal), so Chromium does all checks and builds the
  response. The page gets exactly what Chromium returns; errors pass through unchanged. The
  browser then hears `done` (the credential id only).
- `deny`: NotAllowedError with Chromium's own message (what a cancelled request looks like).
- `busy`: OperationError "A request is already pending."
- `pass`: Chromium's own stack, ended with NotAllowedError after the site's timeout (or
  `passkeys.passthrough_timeout_s`), so a request Axion cannot serve never blocks the page.
- `wait`: a conditional request stays pending.

Aborting while the prompt is up rejects with the signal's reason and tells the browser
(`cancel`). Cross-origin frames are not handled (they go to Chromium, which applies the
`publickey-credentials-*` permissions policy). `isUserVerifyingPlatformAuthenticatorAvailable()`,
`isConditionalMediationAvailable()` and `getClientCapabilities()` report a platform
authenticator in the top frame and same-origin frames. Answers come back as a script the browser
runs in the top frame (`window[<per-run key>].answer(id, verdict)`); same-origin frames use the
top frame's answer object.

**Browser** (`crates/axion-app/src/passkeys/`): `request.rs` parses and classifies,
`mod.rs` is the ceremony state machine, `browser/passkeys.rs` the glue,
`browser/screens/passkey_prompt.rs` the prompt, `passkeys_panel.rs` the Passwords category.

1. Classify (`request::classify`): Settings off, a reported origin that is not the tab's origin
   (a cross-origin frame, or a page lying), an insecure origin, an RP ID that is not the origin's
   host or a parent of it below the public suffix, or `authenticatorAttachment: "cross-platform"`
   → `pass`. A `get()` that only names credentials Axion doesn't have, all with transports
   `usb`/`nfc`/`ble`/`smart-card` → `pass`.
2. Ask: "Create a passkey?" (user name · RP; private windows warn and make "Not Now" the
   default) or "Sign in to <rp> with a passkey?" with the site's passkeys as rows (only those
   in `allowCredentials` when it is given). The account password field is user verification
   (`passkeys.require_unlock`, default on; it is always asked while the vault is locked and when
   the site requires UV). A locked vault is unlocked right there. "No passkey for this site" when
   there is none. At most `max_prompts_per_minute` prompts per tab; unanswered prompts close
   after `prompt_timeout_s` as Cancel.
3. One ceremony at a time across all tabs (queued after "yes"): two authenticators holding the
   same passkey would sign with the same counter (seen in a test, the RP rejected it).
4. `WebAuthn.enable {enableUI: false}`, `addVirtualAuthenticator` (ctap2_1, internal, resident
   keys, `hasUserVerification`/`isUserVerified` = the password was entered in this ceremony,
   presence simulated), `addCredential` for the one picked passkey (sign-in) or for the site's
   own passkeys named in `excludeCredentials` (creation, so InvalidStateError works), then
   `proceed`.
5. On `done` (ok): `getCredentials`; a new credential of the RP is stored in the vault (private
   key, credential id, RP ID, user handle, names, counter, backup flags), a used one gets the
   new counter and its last-use time. Then `WebAuthn.disable` removes the authenticator and
   whatever it held. A failure, an abort, a navigation or a timeout also end in `disable`.

**Engine**: `Engine::devtools_call(view, method, params_json) -> id` with the answer as
`EngineEvent::DevToolsResult` (`crates/axion-engine/src/cef/devtools_call.rs`); answers that
arrive during the call are kept until its id is known. DevTools events are not forwarded (the
WebAuthn ones carry private keys). The browser never logs DevTools results.

**Vault** (`crates/axion-vault/src/passkey.rs`): a `passkeys` table, one record per passkey,
XChaCha20-Poly1305 under the vault key with `passkey:<id>` as associated data (records cannot be
swapped with each other or with items). Decrypted only while unlocked, wiped on lock and on drop
(`Zeroize`), re-encrypted with the items on a password change. A new passkey replaces the one of
the same RP and user handle (as an authenticator does). Not in the portable export.

## Security decisions

- The vault decides which RP a request may use: the tab's own origin and an RP ID valid for it.
  A page lying about its origin or RP ID gets `pass` and Chromium's SecurityError; it can never
  make Axion load another site's passkey. Even if it could, Chromium checks the RP ID against
  the real frame before signing.
- Only the one passkey the user picked is ever in the authenticator, only for one ceremony.
- The page never sees anything it would not get from WebAuthn anyway; the bridge holds no
  secrets. A page can call the answer function itself, but `proceed` without a ceremony only
  reaches Chromium's stack, where no authenticator exists (NotAllowedError at the timeout).
- The private key passes through the DevTools protocol as base64 (Chromium's API requires it)
  and through CEF's message copies, which Axion cannot wipe; on Axion's side the JSON strings
  are zeroized after use and never logged.
- `focus` events from the page only count when `isTrusted` (a page cannot pop the passkey list by
  dispatching events); the list prompt is rate-limited as well.
- Private windows: saving is not the default ("Not Now"); `passkeys.save_in_private = true`
  saves without the warning.

## Settings (`[passkeys]`)

| Key | Default | |
|---|---|---|
| `enabled` | `true` | Axion's authenticator; off: pages see Chromium's own WebAuthn (which hangs) |
| `save_in_private` | `false` | private windows save without the warning |
| `require_unlock` | `true` | the account password for every ceremony |
| `offer_in_fields` | `true` | conditional UI in `autocomplete="… webauthn"` fields |
| `max_prompts_per_minute` | `6` | per tab |
| `prompt_timeout_s` | `120` | an unanswered prompt closes as Cancel |
| `passthrough_timeout_s` | `60` | cap for requests left to Chromium |

Settings › Passwords › Passkeys has the first four.

## Evidence (2026-12-13, local RP, throwaway profile, `AXION_WEBAUTHN_ANSWER`)

`AXION_WEBAUTHN_ANSWER=allow|deny` (throwaway profiles only) answers every prompt (allow: with
the test account password and the first passkey). The RP verifies clientDataJSON
(type, challenge, origin), the rpIdHash, the user-present flag and, at sign-in, the ES256
signature over `authenticatorData || SHA-256(clientDataJSON)` with the public key from
registration, and that the counter grows.

| Run | Result |
|---|---|
| register alice | ok: `fmt: none`, flags UP,UV,AT, `authenticatorAttachment: platform`, transports `internal`, counter 1; vault lists it |
| sign in (discoverable, empty `allowCredentials`) | signature valid, counter 1 → 2, flags UP,UV |
| sign in naming the credential in `allowCredentials` | valid, 2 → 3 |
| sign in, answer deny | NotAllowedError (page gets it in 3 ms) |
| register alice again (RP excludes her credential) | InvalidStateError from Chromium |
| `rp.id: "example.com"` on localhost (wrong RP) | passed to Chromium: SecurityError |
| `authenticatorAttachment: "cross-platform"`, then sign in on the same page | NotAllowedError after the site's 20 s timeout, then the sign-in works (3 → 4) |
| conditional mediation, focused `autocomplete="username webauthn"` field | the list opens, sign-in valid (4 → 5) |

Passwords › Passkeys shows the passkey (site, user name, display name, created, last used) with
Delete. Unit tests: vault record round trip, password change, swap detection, zeroize, listing
(`axion-vault`), request parsing and classification, the ceremony state machine against a
stand-in authenticator (`axion-app passkeys::`), the bridge in Node with a fake DOM and fake
WebAuthn API (`bridge_test.js`), and the prompt's layout and messages.

## Limitations

- **Security keys** (USB/NFC/BLE FIDO2) do not work: Chromium's stack has no UI in Axion and CEF
  exposes no PIN or touch hooks. Such requests end at their timeout with NotAllowedError.
  Whether a key touch would complete one without the UI is untested (no key available).
- **Phones (hybrid/caBLE)**: not offered.
- Passkeys are device-bound: not exported, not synced (BE/BS flags false). A restore from an
  Axion export does not bring them back.
- Attestation: the virtual authenticator's test AAGUID; sites that require a known
  authenticator model (enterprise attestation, AAGUID allow lists) will refuse it. `direct`
  attestation is not supported in a meaningful way.
- Related origins (an RP ID of another site allowed by its `.well-known/webauthn`) go to
  Chromium (`pass`) and do not work.
- Background tabs: Chromium refuses `create()` without page focus, as in Chrome.
- Cross-origin iframes (`publickey-credentials-get` permission policy, e.g. embedded sign-in) are
  left to Chromium and do not work.
- The conditional list is a prompt under the address field, not a dropdown at the field.
- The prompt shows only for the active tab; a background tab's request waits until its tab is
  shown or the prompt times out.
- Extensions (PRF, largeBlob, credBlob, credProps) are whatever Chromium's virtual authenticator
  does; untested.
- Real sites were not tried (by rule: no passkeys on real accounts from test runs).
