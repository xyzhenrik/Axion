//! Passkeys (`[passkeys]`): Axion's own platform authenticator for WebAuthn, its passkeys kept
//! in the password vault (Settings › Passwords).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Passkeys {
    /// Sites can create passkeys and sign in with them (Axion asks every time). Off: pages see
    /// Chromium's own WebAuthn, which has no authenticator in Axion yet.
    pub enabled: bool,
    /// Passkeys created in private windows are saved without asking. Off (the default): the
    /// prompt says the passkey would outlive the private window and "Not Now" is the default.
    pub save_in_private: bool,
    /// Every passkey creation and sign-in asks for the account password (user verification).
    /// Off: while the vault is unlocked a click is enough, unless the site requires user
    /// verification.
    pub require_unlock: bool,
    /// Offer passkeys when a page asks for them in its sign-in field (conditional mediation:
    /// the list opens when a field marked `autocomplete="… webauthn"` is focused).
    pub offer_in_fields: bool,
    /// A page can bring up the passkey prompt at most this often per minute; further requests
    /// are refused (NotAllowedError) without asking.
    pub max_prompts_per_minute: u32,
    /// A prompt nobody answers is closed after this long, as "Cancel" (seconds; the site's own
    /// timeout also ends it).
    pub prompt_timeout_s: u32,
    /// Requests Axion leaves to Chromium (security keys, cross-origin frames) end after the
    /// site's timeout, capped at this (seconds): Chromium shows no security key prompt in Axion
    /// and would otherwise wait forever.
    pub passthrough_timeout_s: u32,
}

impl Default for Passkeys {
    fn default() -> Self {
        Self {
            enabled: true,
            save_in_private: false,
            require_unlock: true,
            offer_in_fields: true,
            max_prompts_per_minute: 6,
            prompt_timeout_s: 120,
            passthrough_timeout_s: 60,
        }
    }
}
