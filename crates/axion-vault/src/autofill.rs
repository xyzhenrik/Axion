//! Both directions of autofill. Page → browser: the injected script describes the page's
//! `<input>` fields and, after the user submitted something, their values, as console messages
//! starting with [`PREFIX`]; [`parse`] classifies them with [`crate::formparse`] (a port of
//! Chromium's form parser). Browser → page: [`fill_script`], run in the top frame only after
//! the user picked a login.
//!
//! Messages can be forged by any script in the page, so they only ever lead to an offer the
//! user has to accept; which logins may be filled is decided from the tab's own URL.

use serde::Deserialize;
use zeroize::Zeroizing;

use crate::formparse::{self, Field, FieldType, FormKind, Mode};

/// Console messages starting with this come from the autofill script.
pub const PREFIX: &str = "\u{1}axion:vault:";

const SCRIPT: &str = include_str!("autofill.js");

/// Fallback finding of the fields for the fill script, used when the browser's classification
/// (indices of the page's inputs) no longer fits the page.
const FINDERS: &str = r#"
  function visible(el) {
    if (el.disabled || el.readOnly) return false;
    var r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    var s = getComputedStyle(el);
    return s.visibility !== 'hidden' && s.display !== 'none' && s.opacity !== '0';
  }
  function passwordField() {
    var all = document.querySelectorAll('input[type=password]');
    for (var i = 0; i < all.length; i++) if (visible(all[i])) return all[i];
    return null;
  }
  // The last visible text field before the password (or one marked as the user name).
  function userField(pw) {
    var scope = pw.form || document;
    var inputs = scope.querySelectorAll('input'), user = null;
    for (var i = 0; i < inputs.length && inputs[i] !== pw; i++) {
      var t = (inputs[i].type || 'text').toLowerCase();
      if ((t === 'text' || t === 'email' || t === 'tel') && visible(inputs[i])) user = inputs[i];
    }
    return user || scope.querySelector('input[autocomplete~=username]');
  }
"#;

const FILL: &str = r#"
(function () {
  if (window !== window.top || location.hostname !== __HOST__) return;
  /*FINDERS*/
  var data = __DATA__;
  var setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
  function set(el, value) {
    el.focus();
    setter.call(el, value);
    el.__axionFilled = true;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  }
  // The browser's classification (an index into the page's inputs), checked against the page.
  var inputs = document.querySelectorAll('input');
  function target(index, password) {
    var el = index === null ? null : inputs[index];
    if (!el || el.tagName !== 'INPUT') return null;
    var isPassword = (el.type || '').toLowerCase() === 'password' || !!el.__axionWasPassword;
    return isPassword === password && visible(el) ? el : null;
  }
  var pw = target(data.p, true) || (data.p === null ? null : passwordField());
  var user = target(data.u, false);
  if (!pw) {
    // First step of a two-step sign-in: only the user name.
    if (user && data.user) set(user, data.user);
    return;
  }
  user = user || userField(pw);
  if (user && data.user) set(user, data.user);
  set(pw, data.pass);
})();
"#;

/// The script injected into every document. `settle_ms`: how long a page gets after a
/// submit's requests finished before the script reports whether the sign-in form is still
/// there (`passwords.submit_settle_ms`).
pub fn page_script(settle_ms: u32) -> String {
    SCRIPT.replace("__SETTLE_MS__", &settle_ms.to_string())
}

/// The script for a `WKWebView` (the Apple apps): the same page script, but it reports through
/// the message handler `axionVault` (`window.webkit.messageHandlers`, registered in an isolated
/// content world, so the page can neither read nor forge the messages) instead of the console.
/// Run it in the top frame only (`forMainFrameOnly`); the messages still start with [`PREFIX`]
/// so [`parse`] reads them unchanged. Its `fetch` / `XMLHttpRequest` wrappers only see the
/// isolated world's own requests there, so a submit's HTTP status is never reported and the
/// verdict comes from the form's disappearance and the navigation (`submission::judge`).
pub fn page_script_webkit(settle_ms: u32) -> String {
    page_script(settle_ms).replace(
        "log(PREFIX + JSON.stringify(message));",
        "window.webkit.messageHandlers.axionVault.postMessage(PREFIX + JSON.stringify(message));",
    )
}

/// The new-password fields of the form a scan found: where a strong password may be
/// suggested. `confirmation` is the "repeat" field, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewPasswordFields {
    pub password: usize,
    pub confirmation: Option<usize>,
}

/// The first visible form of a scan message with a new password (sign-up, or change-password).
/// `None` for every other message.
pub fn new_password_fields(console_message: &str, stored: &[String]) -> Option<NewPasswordFields> {
    let json = Zeroizing::new(console_message.strip_prefix(PREFIX)?.to_owned());
    let wire: Wire = serde_json::from_str(&json).ok()?;
    if wire.e != "scan" {
        return None;
    }
    for g in groups(wire.fields) {
        if !g.iter().any(|f| f.kind == FieldType::Password && f.focusable) {
            continue;
        }
        let p = formparse::parse(&g, Mode::Filling, stored);
        if let Some(new) = p.new_password {
            return Some(NewPasswordFields {
                password: g[new].index,
                confirmation: p.confirmation.map(|c| g[c].index),
            });
        }
    }
    None
}

/// The fields of the sign-in form to fill, as indices into the page's `<input>` list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Targets {
    pub username: Option<usize>,
    pub password: Option<usize>,
}

/// A submitted sign-in.
pub struct Submission {
    /// The page's sequence number of this submit (ties the later signals to it).
    pub seq: u32,
    pub kind: FormKind,
    pub username: String,
    /// The password to remember: the new one on change and sign-up forms.
    pub password: Zeroizing<String>,
    /// The current password of a change-password form.
    pub old_password: Option<Zeroizing<String>>,
}

/// What the page reported.
pub enum PageEvent {
    /// A sign-in form is on the page. `fillable`: it has a current password (a sign-up form
    /// with only a new password is no place to offer saved logins).
    Form { targets: Targets, fillable: bool },
    /// The first step of a two-step sign-in is on the page (user name only, no password yet).
    IdentifierForm { targets: Targets },
    /// The user submitted that first step with this user name.
    Identifier { username: String },
    /// No (more) sign-in form.
    NoForm,
    /// The user focused field number `index` (of the page's inputs).
    Focus { index: usize },
    /// The user typed into field number `index`.
    Typing { index: usize },
    /// The user submitted a form with these credentials.
    Submit(Submission),
    /// The page settled after submit `seq`: is a sign-in form still visible, were its password
    /// fields emptied, does it show an error?
    After { seq: u32, form: bool, cleared: bool, invalid: bool },
    /// A request the submit `seq` started finished with this HTTP status (0: failed).
    Net { seq: u32, status: u16 },
}

/// Never shows the password.
impl std::fmt::Debug for PageEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PageEvent::Form { .. } => f.write_str("Form"),
            PageEvent::IdentifierForm { .. } => f.write_str("IdentifierForm"),
            PageEvent::Identifier { .. } => f.write_str("Identifier"),
            PageEvent::NoForm => f.write_str("NoForm"),
            PageEvent::Focus { .. } => f.write_str("Focus"),
            PageEvent::Typing { .. } => f.write_str("Typing"),
            PageEvent::Submit(_) => f.write_str("Submit"),
            PageEvent::After { .. } => f.write_str("After"),
            PageEvent::Net { .. } => f.write_str("Net"),
        }
    }
}

#[derive(Deserialize)]
struct Wire {
    e: String,
    #[serde(default)]
    s: u32,
    #[serde(default)]
    c: u16,
    #[serde(default)]
    i: usize,
    #[serde(default)]
    form: bool,
    #[serde(default)]
    cleared: bool,
    #[serde(default)]
    invalid: bool,
    #[serde(default)]
    fields: Vec<WireField>,
}

#[derive(Deserialize)]
struct WireField {
    i: usize,
    t: String,
    #[serde(default)]
    n: String,
    #[serde(default)]
    d: String,
    #[serde(default)]
    l: String,
    #[serde(default)]
    a: String,
    #[serde(default)]
    v: String,
    #[serde(default)]
    f: bool,
    #[serde(default)]
    r: bool,
    #[serde(default)]
    y: bool,
    #[serde(default)]
    u: bool,
    #[serde(default)]
    m: Option<u32>,
    #[serde(default = "no_group")]
    g: i32,
}

fn no_group() -> i32 {
    -1
}

fn convert(w: WireField) -> (i32, Field) {
    let kind = match w.t.as_str() {
        "password" => FieldType::Password,
        "email" => FieldType::Email,
        "tel" => FieldType::Tel,
        "url" => FieldType::Url,
        "search" => FieldType::Search,
        "number" => FieldType::Number,
        "hidden" => FieldType::Hidden,
        _ => FieldType::Text,
    };
    let field = Field {
        index: w.i,
        kind,
        name: w.n,
        id: w.d,
        label: w.l,
        autocomplete: w.a,
        value: w.v,
        focusable: w.f,
        readonly: w.r,
        typed: w.y,
        autofilled: w.u,
        max_length: w.m,
    };
    (w.g, field)
}

/// The fields grouped by form (`-1`: not in a form), document order kept.
fn groups(fields: Vec<WireField>) -> Vec<Vec<Field>> {
    let mut out: Vec<(i32, Vec<Field>)> = Vec::new();
    for w in fields {
        let (g, field) = convert(w);
        match out.iter_mut().find(|(id, _)| *id == g) {
            Some((_, list)) => list.push(field),
            None => out.push((g, vec![field])),
        }
    }
    out.into_iter().map(|(_, list)| list).collect()
}

/// Whether a console message belongs to autofill (it may hold a password: never log it).
pub fn is_message(console_message: &str) -> bool {
    console_message.starts_with(PREFIX)
}

fn index_of(fields: &[Field], pos: Option<usize>) -> Option<usize> {
    pos.map(|p| fields[p].index)
}

/// The page's sign-in state from a scan: the first form with a visible password field wins, a
/// lone user name field is a first step.
fn classify_scan(groups: &[Vec<Field>], stored: &[String]) -> PageEvent {
    for g in groups {
        if !g.iter().any(|f| f.kind == FieldType::Password && f.focusable) {
            continue;
        }
        let p = formparse::parse(g, Mode::Filling, stored);
        if p.has_passwords() {
            let targets = Targets { username: index_of(g, p.username), password: index_of(g, p.password) };
            return PageEvent::Form { targets, fillable: p.password.is_some() };
        }
    }
    for g in groups {
        if let Some(pos) = formparse::single_username(g) {
            return PageEvent::IdentifierForm {
                targets: Targets { username: Some(g[pos].index), password: None },
            };
        }
    }
    PageEvent::NoForm
}

/// The credentials of a submit: the scope's password fields, or the first step's user name.
fn classify_submit(seq: u32, groups: Vec<Vec<Field>>, stored: &[String]) -> Option<PageEvent> {
    for g in &groups {
        let p = formparse::parse(g, Mode::Saving, stored);
        let Some(kind) = p.kind() else { continue };
        let value = |pos: Option<usize>| pos.map(|p| g[p].value.clone());
        // A confirmation that differs from the new password: the site rejects the form.
        if let (Some(new), Some(confirm)) = (value(p.new_password), value(p.confirmation))
            && new != confirm
        {
            return None;
        }
        let password = Zeroizing::new(value(p.new_password).or(value(p.password))?);
        let old_password = match (p.password, p.new_password) {
            (Some(old), Some(_)) => Some(Zeroizing::new(g[old].value.clone())),
            _ => None,
        };
        let username = value(p.username).unwrap_or_default().trim().to_owned();
        return Some(PageEvent::Submit(Submission { seq, kind, username, password, old_password }));
    }
    // No password: the first step of a two-step sign-in.
    for g in &groups {
        if let Some(pos) = formparse::single_username(g)
            && !g[pos].value.trim().is_empty()
        {
            return Some(PageEvent::Identifier { username: g[pos].value.trim().to_owned() });
        }
    }
    None
}

/// Parses an autofill message (`None` for other or malformed messages). `stored` are the user
/// names saved for the tab's site (they help to pick the user name field).
pub fn parse(console_message: &str, stored: &[String]) -> Option<PageEvent> {
    let json = Zeroizing::new(console_message.strip_prefix(PREFIX)?.to_owned());
    let wire: Wire = serde_json::from_str(&json).ok()?;
    match wire.e.as_str() {
        "scan" => Some(classify_scan(&groups(wire.fields), stored)),
        "submit" => classify_submit(wire.s, groups(wire.fields), stored),
        "after" => Some(PageEvent::After {
            seq: wire.s,
            form: wire.form,
            cleared: wire.cleared,
            invalid: wire.invalid,
        }),
        "net" => Some(PageEvent::Net { seq: wire.s, status: wire.c }),
        "focus" => Some(PageEvent::Focus { index: wire.i }),
        "typing" => Some(PageEvent::Typing { index: wire.i }),
        _ => None,
    }
}

/// The script that fills a login into the page at `page_url`. It does nothing if the top
/// frame has navigated to another host meanwhile. `None` if the URL has no host. `targets`
/// are the fields the browser classified (checked against the page; the script falls back to
/// its own search when they no longer fit).
pub fn fill_script(
    page_url: &str,
    username: &str,
    password: &str,
    targets: Targets,
) -> Option<Zeroizing<String>> {
    let host = url::Url::parse(page_url).ok()?.host_str()?.to_owned();
    let host = serde_json::to_string(&host).ok()?;
    let data = Zeroizing::new(
        serde_json::to_string(&serde_json::json!({
            "user": username, "pass": password, "u": targets.username, "p": targets.password,
        }))
        .ok()?,
    );
    Some(Zeroizing::new(
        FILL.replace("/*FINDERS*/", FINDERS).replace("__HOST__", &host).replace("__DATA__", &data),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(json: &str) -> String {
        format!("{PREFIX}{json}")
    }

    /// An HTML-fixture-like scan: `(index, type, name, autocomplete, visible)`.
    fn scan(fields: &[(usize, &str, &str, &str, bool)]) -> String {
        let list: Vec<_> = fields
            .iter()
            .map(|(i, t, n, a, f)| serde_json::json!({ "i": i, "t": t, "n": n, "a": a, "f": f, "g": 0 }))
            .collect();
        msg(&serde_json::json!({ "e": "scan", "fields": list }).to_string())
    }

    fn submit(seq: u32, fields: &[(usize, &str, &str, &str)]) -> String {
        let list: Vec<_> = fields
            .iter()
            .map(|(i, t, n, v)| serde_json::json!({ "i": i, "t": t, "n": n, "v": v, "f": true, "g": 0 }))
            .collect();
        msg(&serde_json::json!({ "e": "submit", "s": seq, "fields": list }).to_string())
    }

    #[test]
    fn scans() {
        let login = parse(&scan(&[(0, "text", "u", "", true), (1, "password", "p", "", true)]), &[]);
        let Some(PageEvent::Form { targets, fillable }) = login else { panic!() };
        assert_eq!((targets.username, targets.password, fillable), (Some(0), Some(1), true));
        // Sign-up: only a new password with its confirmation: no fill offer.
        let up = parse(
            &scan(&[
                (0, "text", "email", "", true),
                (1, "password", "a", "new-password", true),
                (2, "password", "b", "new-password", true),
            ]),
            &[],
        );
        assert!(matches!(up, Some(PageEvent::Form { fillable: false, .. })));
        // First step of a two-step sign-in.
        let first = parse(&scan(&[(3, "email", "identifier", "username", true)]), &[]);
        assert!(matches!(first, Some(PageEvent::IdentifierForm { targets }) if targets.username == Some(3)));
        // A hidden password (collapsed second step) is not a form yet.
        let hidden = parse(&scan(&[(0, "text", "q", "", true), (1, "password", "p", "", false)]), &[]);
        assert!(matches!(hidden, Some(PageEvent::NoForm)));
        assert!(matches!(parse(&scan(&[]), &[]), Some(PageEvent::NoForm)));
    }

    #[test]
    fn submits() {
        let ok = parse(&submit(4, &[(0, "text", "u", " me "), (1, "password", "p", "test-only-pass")]), &[]);
        let Some(PageEvent::Submit(s)) = &ok else { panic!() };
        assert_eq!(
            (s.seq, s.username.as_str(), s.password.as_str(), s.kind),
            (4, "me", "test-only-pass", FormKind::Login)
        );
        assert!(!format!("{ok:?}").contains("test-only-pass"));
        // Change password: old, new, confirm.
        let change = parse(
            &submit(
                1,
                &[
                    (0, "password", "old", "old-pass-1"),
                    (1, "password", "new", "new-pass-1"),
                    (2, "password", "c", "new-pass-1"),
                ],
            ),
            &[],
        );
        let Some(PageEvent::Submit(s)) = &change else { panic!() };
        assert_eq!(s.kind, FormKind::Change);
        assert_eq!(
            (s.password.as_str(), s.old_password.as_ref().map(|p| p.as_str())),
            ("new-pass-1", Some("old-pass-1"))
        );
        // Two differing password fields read as old + new.
        let bad = parse(&submit(1, &[(0, "password", "a", "x-first"), (1, "password", "b", "x-other")]), &[]);
        assert!(matches!(bad, Some(PageEvent::Submit(_))), "two differing fields read as old + new");
        // First step: user name only.
        let step = parse(&submit(2, &[(0, "email", "identifier", " me@x.com ")]), &[]);
        assert!(matches!(&step, Some(PageEvent::Identifier { username }) if username == "me@x.com"));
        // Nothing to report: an empty form, a search box.
        assert!(parse(&submit(2, &[(0, "email", "identifier", "")]), &[]).is_none());
        assert!(parse(&submit(2, &[(0, "search", "q", "shoes")]), &[]).is_none());
    }

    #[test]
    fn signals() {
        assert!(matches!(
            parse(&msg(r#"{"e":"after","s":3,"form":true,"cleared":true,"invalid":false}"#), &[]),
            Some(PageEvent::After { seq: 3, form: true, cleared: true, invalid: false })
        ));
        assert!(matches!(
            parse(&msg(r#"{"e":"net","s":3,"c":401}"#), &[]),
            Some(PageEvent::Net { seq: 3, status: 401 })
        ));
        assert!(matches!(parse(&msg(r#"{"e":"focus","i":2}"#), &[]), Some(PageEvent::Focus { index: 2 })));
        assert!(matches!(parse(&msg(r#"{"e":"typing","i":2}"#), &[]), Some(PageEvent::Typing { index: 2 })));
        assert!(parse("\u{1}axion:{\"e\":\"form\"}", &[]).is_none() && !is_message("\u{1}axion:{}"));
        assert!(parse(&msg("not json"), &[]).is_none());
    }

    #[test]
    fn new_password_forms_and_the_webkit_script() {
        let up = scan(&[
            (0, "text", "email", "", true),
            (1, "password", "a", "new-password", true),
            (2, "password", "b", "new-password", true),
        ]);
        let fields = new_password_fields(&up, &[]).unwrap();
        assert_eq!((fields.password, fields.confirmation), (1, Some(2)));
        let login = scan(&[(0, "text", "u", "", true), (1, "password", "p", "", true)]);
        assert!(new_password_fields(&login, &[]).is_none());
        assert!(new_password_fields(&submit(1, &[(0, "password", "p", "x")]), &[]).is_none());
        let script = page_script_webkit(800);
        assert!(script.contains("messageHandlers.axionVault.postMessage(PREFIX"));
        assert!(!script.contains("log(PREFIX"), "no console channel left");
        assert!(script.contains("window !== window.top"), "top frame only");
    }

    #[test]
    fn scripts() {
        let page = page_script(800);
        assert!(page.contains("var SETTLE = 800") && !page.contains("__SETTLE_MS__"));
        let targets = Targets { username: Some(0), password: Some(1) };
        let script = fill_script("https://login.example.com/x", "me", "a\"b'</script>", targets).unwrap();
        assert!(script.contains(r#"location.hostname !== "login.example.com""#));
        assert!(script.contains(r#""pass":"a\"b'</script>""#), "values are JSON-escaped");
        assert!(script.contains(r#""p":1"#) && script.contains(r#""u":0"#));
        assert!(fill_script("about:blank", "", "", Targets::default()).is_none());
    }
}
