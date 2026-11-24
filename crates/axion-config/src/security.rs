//! Page dialogs and connection security (`[security]`): JavaScript dialogs, HTTP logins,
//! certificate errors, HTTPS-first and the privacy request headers.

use serde::{Deserialize, Serialize};

/// How hard Axion pushes for encrypted connections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpsMode {
    /// Typed and linked `http://` addresses load as they are.
    Off,
    /// Typed `http://` addresses (and addresses without a scheme) try `https://` first and fall
    /// back to `http://` when the site has none (a notice says so).
    #[default]
    First,
    /// `http://` is never loaded unless the user confirms on the interstitial page: addresses
    /// are upgraded, a site without HTTPS shows a warning to click through.
    Only,
}

/// Dialogs a page opens, HTTP logins, certificate errors, HTTPS-first, DNT and GPC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Security {
    /// Show `alert()`, `confirm()` and `prompt()` as glass sheets. Off: pages never get an
    /// answer from the user (alerts are dismissed, confirms say no, prompts are cancelled).
    pub js_dialogs: bool,
    /// Ask before a page with unsaved changes is left ("Leave site?"). Off: pages are left
    /// without asking.
    pub beforeunload_prompt: bool,
    /// After a page opened this many dialogs in a row without the user doing anything else, the
    /// sheet offers to stop it showing more (0: never offers).
    pub dialog_flood_after: u32,
    /// Seconds within which dialogs count as "in a row" for [`Security::dialog_flood_after`].
    pub dialog_flood_window_s: u32,
    /// A dialog's message is shown cut at this many characters.
    pub dialog_max_chars: u32,
    /// Ask for the login when a site answers `401 Unauthorized` (Basic, Digest, NTLM).
    pub http_auth_prompt: bool,
    /// Wrong logins are asked again this many times, then the error page is shown.
    pub http_auth_retries: u32,
    /// Show the certificate error interstitial. Off: connections with a certificate error are
    /// refused without a way to continue (Chromium's behaviour without a handler).
    pub certificate_interstitial: bool,
    /// The interstitial offers "Continue anyway" (off: only "Back to safety").
    pub certificate_allow_proceed: bool,
    /// Never offer to continue past a revoked certificate (an expired or wrong-host one is the
    /// user's risk to take, a revoked one is not).
    pub certificate_block_revoked: bool,
    /// Let a site ask for a client certificate (sign-in with a certificate).
    pub client_certificates: bool,
    /// HTTPS-first / HTTPS-only.
    pub https_mode: HttpsMode,
    /// How long `https://` may take before `http://` is tried (HTTPS-first), seconds.
    pub https_fallback_s: u32,
    /// Sites that go to `http://` after a failed upgrade stay on it for this many minutes.
    pub https_fallback_minutes: u32,
    /// Send `DNT: 1` ("Do Not Track").
    pub send_dnt: bool,
    /// Send `Sec-GPC: 1` and set `navigator.globalPrivacyControl` ("Global Privacy Control").
    pub send_gpc: bool,
    /// The page info popover lists a page that loaded insecure content (mixed content) as
    /// "not fully secure".
    pub mixed_content_note: bool,
}

impl Default for Security {
    fn default() -> Self {
        Self {
            js_dialogs: true,
            beforeunload_prompt: true,
            dialog_flood_after: 3,
            dialog_flood_window_s: 10,
            dialog_max_chars: 1200,
            http_auth_prompt: true,
            http_auth_retries: 5,
            certificate_interstitial: true,
            certificate_allow_proceed: true,
            certificate_block_revoked: true,
            client_certificates: true,
            https_mode: HttpsMode::First,
            https_fallback_s: 6,
            https_fallback_minutes: 30,
            send_dnt: false,
            send_gpc: true,
            mixed_content_note: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_toml_keeps_defaults() {
        let s: Security = toml::from_str("https_mode = \"only\"\nsend_dnt = true").unwrap();
        assert_eq!(s.https_mode, HttpsMode::Only);
        assert!(s.send_dnt && s.send_gpc && s.js_dialogs);
    }

    #[test]
    fn unknown_keys_are_refused() {
        assert!(toml::from_str::<Security>("nope = 1").is_err());
    }
}
