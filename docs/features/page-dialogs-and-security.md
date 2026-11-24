# Page dialogs and connection security

What happens when a page asks you something (an alert, a login, a certificate problem), and how
Axion tells you whether a page was loaded safely. All of it appears as glass sheets (plain cards in
flat mode) over the page; the page waits for your answer.

## JavaScript dialogs

`alert()`, `confirm()` and `prompt()` show a sheet titled "**example.com says**", with the page's
message. **Enter** presses the safe default, **Esc** declines (an alert is just acknowledged). A
page that opens many dialogs in a row (more than `security.dialog_flood_after` within
`security.dialog_flood_window_s` seconds) gets a check row: **Prevent this page from showing more
dialogs**. Ticking it dismisses the page's further dialogs until it navigates.

Dialogs of a background tab wait until you switch to it. A page that navigates away withdraws its
waiting dialogs.

**Leave site?** (`beforeunload`) asks before a page with unsaved changes is left or reloaded:
**Stay** (default) or **Leave**. `security.beforeunload_prompt = false` leaves such pages without
asking, `security.js_dialogs = false` answers alerts, confirms and prompts without showing them.

## HTTP logins

A site that answers `401 Unauthorized` with Basic authentication shows **Sign in to example.com**
with the site's realm, a user name and a password field (with the eye button). A login over plain
HTTP says so. A wrong login is asked again, up to `security.http_auth_retries` times. The login is
kept in memory and sent only to that site (same scheme, host and port) until you quit.

Digest, NTLM and Negotiate logins are not offered yet (the page shows the server's 401 answer).
Passwords are not saved to the vault from this sheet.

## Certificate errors

When a site's certificate cannot be trusted (self-signed, expired, wrong site, weak) the page does
not load and a sheet explains why: **Your connection is not private**. **Back to Safety** is the
default. **Show Details** lists who the certificate is for, who issued it, its validity and its
SHA-256 fingerprint. **Continue to example.com (unsafe)** loads the page anyway; Chromium remembers
that for the session, the lock then shows a red warning and the page info popover says "Certificate
error: you chose to continue". A **revoked** certificate cannot be clicked through
(`security.certificate_block_revoked`); `security.certificate_allow_proceed = false` removes the
button for all errors; `security.certificate_interstitial = false` refuses such connections without
a sheet.

## Client certificates

A site that asks for a client certificate shows **example.com asks for a certificate** with the
certificates of this computer's store to pick from (`security.client_certificates = false` declines
without asking).

## Files: `<input type=file>`

A page's file input opens the desktop's own chooser (the XDG file chooser portal: it looks like every
other app's chooser, also on Wayland and in a sandbox), filtered by the input's `accept` list, with
multiple selection and folder choice where the page asks for them. Without a running portal the
choice is cancelled and the log says so.

## HTTPS-first and HTTPS-only

`security.https_mode`:

| Value | Behaviour |
|---|---|
| `off` | `http://` addresses load as they are. |
| `first` (default) | A page load over `http://` tries `https://` first. A site without HTTPS (connection refused, reset, no answer within `security.https_fallback_s` seconds, TLS mismatch) loads over HTTP and a notice says so; the host stays on HTTP for `security.https_fallback_minutes`. |
| `only` | Same upgrade, but a site without HTTPS shows **This site doesn't support HTTPS** with **Go Back** and **Continue over HTTP**. |

Never upgraded: `localhost`, `*.local`, `*.lan`, IP addresses and single-label names (routers, NAS).
Certificate errors of an upgraded address show the certificate sheet, not the HTTP fallback.

## The lock and the page info popover

The address field shows a lock before the address: closed (secure), open and amber (plain HTTP),
a warning triangle (certificate error you clicked through, or, with
`security.mixed_content_note`, insecure content on a secure page). Click it for the **page info**
popover: how the page was loaded, the certificate (**Certificate**: issued to / by, validity, TLS
version, fingerprint), the permissions you gave or refused the site (**Reset** forgets them) and a
link to **Site Settings** (Settings, Privacy). Chromium itself blocks scripts and upgrades images
loaded over HTTP on HTTPS pages, so the mixed-content row only appears where insecure content was
allowed to load.

## Do Not Track and Global Privacy Control

`security.send_gpc` (on by default) sends `Sec-GPC: 1` with every request and sets
`navigator.globalPrivacyControl` (after the document has started, so scripts that run during
parsing may see it unset). `security.send_dnt` (off) sends `DNT: 1`. Both are in
Settings, Privacy, Connection security.

## Not done yet

- **`<select>` and date pickers.** Chromium draws these as separate popup surfaces
  (`OnPopupShow`/`PET_POPUP`), which Axion's compositor does not yet draw; the keyboard still works.
  Planned: composite the popup bitmap as a layer above the page. Not part of this change.
- **Safe Browsing.** Spike result: Google's service needs an API key and sends visited URL hashes
  to Google (against Axion's privacy stance); the plan is a local phishing/malware list in
  Shields' list engine (`adblock-rust` filter syntax or a hash-prefix list), checked for
  main-frame navigations in `UpgradePolicy::check_request`, with the same interstitial sheet as
  certificate errors. No list is shipped yet, so there is no `safe_browsing` key.
- **Digest/NTLM logins and vault autofill for logins.**
