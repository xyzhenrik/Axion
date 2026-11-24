//! What a submitted sign-in leads to: did the login work, and what (if anything) should the
//! password manager offer?
//!
//! Chromium decides in `PasswordFormManager` / `PasswordManager` that a submission succeeded
//! when the sign-in form is gone afterwards (navigation to a page without it, the form
//! disappearing in a single-page app, a successful XHR), and that it failed when the same form
//! is visible again. [`judge`] ports that idea to the signals our page script and the engine
//! give us; [`plan_offer`] decides between "Save password?", "Change Password?" and nothing.
//! Chromium is BSD-3-Clause (see `THIRD_PARTY_LICENSES`).

use std::time::Duration;

use crate::formparse::FormKind;

/// Everything known about a submission so far.
#[derive(Clone, Copy, Debug, Default)]
pub struct Signals {
    /// The tab navigated (also `pushState`) after the submit.
    pub navigated: bool,
    /// The page script's check after the submit settled (no request pending): a sign-in form
    /// was still visible?
    pub form_visible: Option<bool>,
    /// All its password fields were empty again.
    pub cleared: bool,
    /// An error hint: `aria-invalid` on a field, or an alert saying the login is wrong.
    pub invalid_hint: bool,
    /// HTTP status of the request the submit sent (fetch / XHR), if one was seen.
    pub net_status: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The login worked: the credentials may be offered.
    Success,
    /// The login failed (or nothing shows it worked): never offer these credentials.
    Failed,
    /// Not known yet.
    Pending,
}

/// Judges a submission. `waited` is the time since the submit, `window` how long to wait for a
/// signal (`passwords.login_check_seconds`).
pub fn judge(kind: FormKind, s: &Signals, waited: Duration, window: Duration) -> Verdict {
    // A rejected request is the clearest signal there is.
    if s.net_status.is_some_and(|c| c >= 400) {
        return Verdict::Failed;
    }
    if s.invalid_hint {
        return Verdict::Failed;
    }
    match s.form_visible {
        Some(false) => return Verdict::Success,
        Some(true) => {
            // Change-password and sign-up forms may stay on screen after working (a toast, a
            // reset form): then the request must have worked and the fields were emptied.
            let worked = s.net_status.is_some_and(|c| (200..400).contains(&c)) && s.cleared;
            return if kind != FormKind::Login && worked { Verdict::Success } else { Verdict::Failed };
        }
        None => {}
    }
    if waited < window {
        return Verdict::Pending;
    }
    // Nothing showed otherwise: a page that was left for another one worked, a page that did
    // not change at all most likely did not.
    if s.navigated { Verdict::Success } else { Verdict::Failed }
}

/// A login saved in the vault for the site.
#[derive(Clone, Debug)]
pub struct Stored {
    pub id: String,
    pub username: String,
    pub password: String,
}

/// What was submitted.
#[derive(Clone, Debug)]
pub struct Candidate<'a> {
    pub username: &'a str,
    /// The password to remember: the new one on change / sign-up forms.
    pub password: &'a str,
    /// The current password of a change-password form.
    pub old_password: Option<&'a str>,
    pub kind: FormKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Nothing,
    /// "Save password?": a new login.
    Save,
    /// "Change Password?": this stored login gets the new password.
    Update(String),
}

fn same_user(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Decides the offer for a login that succeeded. `stored` are the logins saved for the site
/// (empty when the vault is locked). `declined` is whether the user already said "Not Now" to
/// exactly these credentials.
pub fn plan_offer(c: &Candidate, stored: &[Stored], declined: bool) -> Plan {
    if c.password.is_empty() {
        return Plan::Nothing;
    }
    // The login this submission is about: by user name; failing that (no user name found, or
    // the site shows another name than we stored) by the old password of a change form; or,
    // for a change form without a user name, the site's only login.
    let by_name = (!c.username.is_empty())
        .then(|| stored.iter().find(|s| same_user(&s.username, c.username)))
        .flatten();
    let by_old = || {
        let old = c.old_password.filter(|o| !o.is_empty())?;
        let mut hits = stored.iter().filter(|s| s.password == old);
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    };
    let only =
        || (c.username.is_empty() && c.kind == FormKind::Change && stored.len() == 1).then(|| &stored[0]);
    let target = by_name.or_else(by_old).or_else(only);
    match target {
        Some(t) if t.password == c.password => Plan::Nothing,
        _ if declined => Plan::Nothing,
        Some(t) => Plan::Update(t.id.clone()),
        None => {
            // No user name known: the same password already saved for the site is the same
            // login, whatever it is called.
            if c.username.is_empty() && stored.iter().any(|s| s.password == c.password) {
                Plan::Nothing
            } else {
                Plan::Save
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(4);
    const SOON: Duration = Duration::from_millis(900);

    fn stored(id: &str, user: &str, pass: &str) -> Stored {
        Stored { id: id.to_owned(), username: user.to_owned(), password: pass.to_owned() }
    }
    fn cand<'a>(user: &'a str, pass: &'a str, old: Option<&'a str>, kind: FormKind) -> Candidate<'a> {
        Candidate { username: user, password: pass, old_password: old, kind }
    }

    #[test]
    fn wrong_password_never_offers_anything() {
        // Server-rendered page: navigated, the sign-in form is back.
        let s = Signals { navigated: true, form_visible: Some(true), ..Default::default() };
        assert_eq!(judge(FormKind::Login, &s, SOON, WINDOW), Verdict::Failed);
        // SPA: request returned 401 / 403, form still there, password cleared.
        let s =
            Signals { form_visible: Some(true), cleared: true, net_status: Some(401), ..Default::default() };
        assert_eq!(judge(FormKind::Login, &s, SOON, WINDOW), Verdict::Failed);
        // 200 with an error message in the page (aria-invalid / alert).
        let s = Signals {
            form_visible: Some(false),
            invalid_hint: true,
            net_status: Some(200),
            ..Default::default()
        };
        assert_eq!(judge(FormKind::Login, &s, SOON, WINDOW), Verdict::Failed);
        // A failed request alone is enough, even before the page settled.
        let s = Signals { net_status: Some(422), ..Default::default() };
        assert_eq!(judge(FormKind::Login, &s, Duration::ZERO, WINDOW), Verdict::Failed);
    }

    #[test]
    fn form_still_there_after_a_200_is_a_failed_login_for_sign_in() {
        let s =
            Signals { form_visible: Some(true), cleared: true, net_status: Some(200), ..Default::default() };
        assert_eq!(judge(FormKind::Login, &s, SOON, WINDOW), Verdict::Failed);
        // ... but a change-password form that emptied itself after a 200 worked.
        assert_eq!(judge(FormKind::Change, &s, SOON, WINDOW), Verdict::Success);
        let kept = Signals { cleared: false, ..s };
        assert_eq!(judge(FormKind::Change, &kept, SOON, WINDOW), Verdict::Failed);
    }

    #[test]
    fn success_when_the_form_is_gone() {
        // SPA login without navigation (fetch / XHR).
        let s = Signals { form_visible: Some(false), net_status: Some(200), ..Default::default() };
        assert_eq!(judge(FormKind::Login, &s, SOON, WINDOW), Verdict::Success);
        // Navigation, nothing else heard: success once the window is over, pending before.
        let n = Signals { navigated: true, ..Default::default() };
        assert_eq!(judge(FormKind::Login, &n, SOON, WINDOW), Verdict::Pending);
        assert_eq!(judge(FormKind::Login, &n, WINDOW, WINDOW), Verdict::Success);
        // Nothing happened at all: a click on something else, not a login.
        assert_eq!(judge(FormKind::Login, &Signals::default(), WINDOW, WINDOW), Verdict::Failed);
    }

    #[test]
    fn changed_password_after_success_updates() {
        let s = [stored("1", "Anna", "old-pass")];
        let c = cand("anna", "new-pass", None, FormKind::Login);
        assert_eq!(plan_offer(&c, &s, false), Plan::Update("1".to_owned()));
        // Same password: nothing to do.
        assert_eq!(plan_offer(&cand("anna", "old-pass", None, FormKind::Login), &s, false), Plan::Nothing);
        // Declined exactly this: not again.
        assert_eq!(plan_offer(&c, &s, true), Plan::Nothing);
    }

    #[test]
    fn new_login_is_saved() {
        let s = [stored("1", "anna", "pw")];
        assert_eq!(plan_offer(&cand("bob", "pw2", None, FormKind::Login), &s, false), Plan::Save);
        assert_eq!(plan_offer(&cand("bob", "pw2", None, FormKind::Login), &[], false), Plan::Save);
        assert_eq!(plan_offer(&cand("bob", "pw2", None, FormKind::Login), &[], true), Plan::Nothing);
    }

    #[test]
    fn change_form_without_user_name_finds_the_login_by_its_old_password() {
        let s = [stored("1", "anna", "a-old"), stored("2", "bob", "b-old")];
        let c = cand("", "b-new", Some("b-old"), FormKind::Change);
        assert_eq!(plan_offer(&c, &s, false), Plan::Update("2".to_owned()));
        // Only one login on the site and no old password asked: that one.
        let one = [stored("1", "anna", "a-old")];
        assert_eq!(
            plan_offer(&cand("", "a-new", None, FormKind::Change), &one, false),
            Plan::Update("1".to_owned())
        );
        // The site shows another name than the stored one: the old password still matches.
        let c = cand("anna@example.com", "n", Some("a-old"), FormKind::Change);
        assert_eq!(plan_offer(&c, &one, false), Plan::Update("1".to_owned()));
    }

    #[test]
    fn unrecognised_user_name_does_not_duplicate_a_saved_password() {
        let s = [stored("1", "anna", "same-pass")];
        assert_eq!(plan_offer(&cand("", "same-pass", None, FormKind::Login), &s, false), Plan::Nothing);
        assert_eq!(plan_offer(&cand("", "other", None, FormKind::Login), &s, false), Plan::Save);
    }
}
