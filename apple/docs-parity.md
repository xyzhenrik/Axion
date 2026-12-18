# Apple apps: parity with the Linux browser

What the macOS, iOS and iPadOS apps do compared with the desktop browser. One section per
feature area; only the password manager is written so far. "Core" means the UI-free Rust crates
(`axion-vault`, `axion-ffi`); the rules live there once and both frontends use them.

## Password manager (`axion-vault`, `crates/axion-ffi/src/passwords.rs` and `autofill.rs`)

The vault is the desktop's `vault.sqlite` format. It unlocks with Face ID, Touch ID or the device
passcode (a random 256-bit Keychain secret instead of a master password; user decision), so
there is no master password to set, change or confirm on Apple.

| Feature | Linux | Apple | Notes |
|---|---|---|---|
| Logins: list, search, add, edit, delete, reveal, copy | yes | yes | clipboard clears after `passwords.clear_clipboard_seconds` |
| Secure notes | yes | yes | list, add, edit, delete; text shown on demand, never searched |
| Payment cards | yes | yes | list shows the last four digits; number and security code only after the system asked the user again (`autofill.card_requires_unlock_each_time`) |
| Addresses | yes | yes | list, add, edit, delete |
| AutoFill of logins in pages | yes | yes | isolated `WKContentWorld`, top frame only; offered in a bar (above the keyboard on iOS, top of the page on the Mac) |
| Save Password? / Update Password? | yes | yes | only after the page showed the sign-in worked (the core's `submission::judge`); "Not Now" is remembered (`passwords.decline_memory_seconds`) |
| Two-step sign-ins (user name first) | yes | yes | `passwords.two_step_memory_seconds` |
| Related domains (google.com / youtube.com ...) | yes | yes | `passwords.related_domains` |
| Strong password suggestion in new-password fields | yes (generator) | yes | same generator and `passwords.generator_length` / `generator_symbols`; fills the new and the confirmation field |
| Password generator in the editor | yes | yes | |
| Password check: weak, reused, commonly used | yes | yes | local only; `passwords.weak_length` / `strong_length` |
| Breach lookup | no | no | the desktop has none either |
| Import: CSV (Chrome, Edge, Brave, Firefox, Bitwarden) | yes | yes | logins and Bitwarden notes |
| Import: Axion export | yes | yes | asks for the export's password |
| Export: encrypted Axion export | yes | yes | Apple has no master password, so the user picks a password for the file; the desktop restores it with "Add from an export" |
| Export: plain CSV | no | no | deliberately absent on both: it would write every secret in clear text |
| Per-site AutoFill off (`autofill.sites_off`) | addresses and cards only | no | |
| AutoFill of addresses and cards in pages | yes | **gap** | the core has it (`axion_vault::formfill`); the Apple page script for it is not wired yet. The `autofill.addresses`, `cards`, `allow_insecure`, `highlight_filled` and `offer_to_save` settings do nothing on Apple until then |
| Passkeys | yes | **gap** | the core stores them (`axion_vault::passkey`) but WebKit has its own passkey UI; `passkeys.*` settings do nothing on Apple |
| Field-anchored popup (under the focused field) | yes | **gap** | the page script reports no field rectangles, so the bar sits at the top of the page (Mac) or above the keyboard (iOS) |
| Sign-in request status (fetch / XHR) | yes | no | the page script's request wrappers only see the isolated world's own requests in WebKit; the login check uses the form disappearing and the navigation instead |
| Private tabs | same as normal | same as normal | the Apple apps do not treat private tabs specially for passwords yet |

### How it fits together

- `PageAutofill.swift` (`AutofillController`): one per profile. The page script and the
  `axionVault` message handler live in the isolated world `axion-autofill`
  (`WebKitPageHost`); a message is passed on only from the main frame, from the tab's own
  origin and on an http(s) page (`AutofillMessageGate`, tested).
- `crates/axion-ffi/src/autofill.rs` (`LoginAutofill`): the state machine ported from
  `axion-app/src/passwords.rs` (offers, two-step memory, decline memory, the login check, update
  versus save). Rust-tested; Swift only shows what it returns. A password never travels to the
  page except inside a fill script built after the user chose a login (and never to a login of
  another site).
- A locked vault shows a key button, not a Face ID prompt: nothing asks for the user until they
  tap it.
