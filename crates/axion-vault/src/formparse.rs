//! Sign-in form classification: which field is the user name, the current password, the new
//! password and its confirmation.
//!
//! This is a Rust port of the parts of Chromium's `FormDataParser`
//! (`components/password_manager/core/browser/form_parsing/form_data_parser.cc`) that need no
//! server or model predictions: autocomplete attributes, the password-count rules
//! (`LocateSpecificPasswords`), the OTP / card / SSN exclusions, interactability ranking, the
//! "closest text field before the first password" user name search, the confirmation search
//! and `Sanitize`. The page script only describes the fields ([`Field`]); everything is decided
//! here, so it can be unit-tested with plain structs.
//!
//! Chromium's source is BSD-3-Clause, Copyright 2017 The Chromium Authors; the notice is in
//! `THIRD_PARTY_LICENSES`. Additions of ours, marked `Axion:` below: hidden / show-password
//! fields, a single-user-name (first step) detector and a last-resort user name chain.

use regex::Regex;
use std::sync::LazyLock;

/// What kind of control a field is (the page script maps `input.type`; a password field
/// whose type was switched to text by a "show password" button is still `Password`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Text,
    Email,
    Tel,
    Url,
    Search,
    Number,
    Password,
    /// `type=hidden` (only sent when its name looks like a user name).
    Hidden,
}

impl FieldType {
    /// Chromium's `IsTextInputElement`.
    fn is_text_input(self) -> bool {
        !matches!(self, FieldType::Hidden)
    }
}

/// One `<input>` as the page script describes it.
#[derive(Clone, Debug)]
pub struct Field {
    /// Position among the document's inputs (the fill script finds the element by it).
    pub index: usize,
    pub kind: FieldType,
    pub name: String,
    pub id: String,
    /// Placeholder, `aria-label` and `<label>` text joined.
    pub label: String,
    pub autocomplete: String,
    pub value: String,
    /// Visible and enabled.
    pub focusable: bool,
    pub readonly: bool,
    /// The user typed into it (a trusted `input` event).
    pub typed: bool,
    /// Axion (or the browser) filled it.
    pub autofilled: bool,
    pub max_length: Option<u32>,
}

impl Field {
    #[cfg(test)]
    fn new(kind: FieldType, name: &str) -> Self {
        Self {
            index: 0,
            kind,
            name: name.to_owned(),
            id: String::new(),
            label: String::new(),
            autocomplete: String::new(),
            value: String::new(),
            focusable: true,
            readonly: false,
            typed: false,
            autofilled: false,
            max_length: None,
        }
    }
}

/// Chromium's `Mode`: saving only looks at fields with a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Saving,
    Filling,
}

/// The result: indices into the slice that was parsed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub username: Option<usize>,
    /// The current password (sign-in, or the "old" one of a change-password form).
    pub password: Option<usize>,
    pub new_password: Option<usize>,
    pub confirmation: Option<usize>,
    /// Only found after relaxing constraints: fine for a fallback, not for a prompt of its own.
    pub is_fallback: bool,
    /// How the user name was found.
    pub username_method: Option<UsernameMethod>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsernameMethod {
    Autocomplete,
    /// The closest text field before the password.
    Heuristic,
    /// Axion: a hidden field named like a user name.
    Hidden,
}

/// What a parsed form is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormKind {
    /// One (current) password.
    Login,
    /// Current and new password: change-password.
    Change,
    /// New password (with or without confirmation): sign-up, or a change form that does not
    /// ask for the old one.
    NewPassword,
}

impl Parsed {
    pub fn has_passwords(&self) -> bool {
        self.password.is_some() || self.new_password.is_some()
    }

    pub fn kind(&self) -> Option<FormKind> {
        match (self.password, self.new_password) {
            (Some(_), Some(_)) => Some(FormKind::Change),
            (Some(_), None) => Some(FormKind::Login),
            (None, Some(_)) => Some(FormKind::NewPassword),
            (None, None) => None,
        }
    }
}

// Chromium's constants (password_manager_constants.h, autofill_regex_constants.h).
static OTP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)one.?time|",
        r"(?:\b|_)(?:otp|otc|totp|sms|2fa|mfa)(?:\b|_)|",
        r"(?:otp|otc|totp|sms|2fa|mfa).?(?:code|token|input|val|pin|login|verif|pass|pwd|psw|auth|field)|",
        r"(?:verif(?:y|ication)?|email|phone|text|login|input|txt|user).?(?:otp|otc|totp|sms|2fa|mfa)|",
        r"sms.?otp|mfa.?otp|verif(?:y|ication)?.?code|(?:\b|_)vcode|",
        r"(?:second|two|2).?factor|wfls-token|email_code"
    ))
    .expect("static regex")
});
static SSN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)ssn|social.?security.?(num(ber)?|#)*").expect("static regex"));
static CVC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)verification|card.?identification|security.?code|card.?code|security.?value|security.?number|card.?pin|c-v-v|código de segurança|código de seguridad|karten.?prüfn|(?:cvn|cvv|cvc|csc|cvd|ccv)|\bcid\b|cccid")
        .expect("static regex")
});
/// Axion: names that look like a user name / e-mail / account field.
static USERNAME_LIKE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)user|login|log.?in|e-?mail|account|ident|member|customer|benutzer|nutzer|konto|kennung|uname|signin|sign.?in")
        .expect("static regex")
});
/// Axion: fields that are certainly not a user name or password.
static NOT_CREDENTIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)search|suche|captcha|coupon|promo|zip|postal|postcode|plz|city|address|phone.?number|iban|cvv|cvc")
        .expect("static regex")
});
/// Chromium's `kHiddenValueRe` (`^(\W)\1+$`): one non-alphanumeric symbol repeated, a value
/// the site masked.
fn is_hidden_value(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else { return false };
    let rest = chars.as_str();
    !first.is_alphanumeric() && first != '_' && !rest.is_empty() && rest.chars().all(|c| c == first)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Autocomplete {
    None,
    Username,
    CurrentPassword,
    NewPassword,
    OneTimeCode,
    CreditCard,
}

/// Chromium's `ParseAutocomplete`: the last token (after an optional `webauthn`).
fn parse_autocomplete(attribute: &str) -> Autocomplete {
    let mut tokens: Vec<&str> = attribute.split_whitespace().collect();
    if tokens.last().is_some_and(|t| t.eq_ignore_ascii_case("webauthn")) {
        tokens.pop();
    }
    let Some(last) = tokens.last() else { return Autocomplete::None };
    let last = last.to_ascii_lowercase();
    match last.as_str() {
        "username" => Autocomplete::Username,
        "current-password" => Autocomplete::CurrentPassword,
        "new-password" => Autocomplete::NewPassword,
        "one-time-code" => Autocomplete::OneTimeCode,
        s if s.starts_with("cc-") => Autocomplete::CreditCard,
        _ => Autocomplete::None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Interactability {
    Unlikely,
    Possible,
    Certain,
}

struct Processed<'a> {
    pos: usize,
    field: &'a Field,
    autocomplete: Autocomplete,
    is_password: bool,
    interactability: Interactability,
}

impl Processed<'_> {
    /// Chromium's `MatchesInteractability`.
    fn matches(&self, bar: Interactability) -> bool {
        self.interactability >= bar || (bar == Interactability::Certain && self.field.autofilled)
    }

    fn is_credit_card(&self) -> bool {
        self.autocomplete == Autocomplete::CreditCard
            || CVC.is_match(&self.field.name)
            || CVC.is_match(&self.field.id)
    }

    /// Chromium's `IsNotPasswordField`: CVC, SSN and one-time-code fields.
    fn is_not_password(&self) -> bool {
        self.is_credit_card()
            || self.autocomplete == Autocomplete::OneTimeCode
            || SSN.is_match(&self.field.name)
            || SSN.is_match(&self.field.id)
            || OTP.is_match(&self.field.name)
            || OTP.is_match(&self.field.id)
    }

    fn is_likely_password(&self) -> bool {
        if self.field.readonly && !(self.field.typed || self.field.autofilled) {
            return false;
        }
        !self.is_not_password()
    }
}

fn process<'a>(fields: &'a [Field], mode: Mode) -> Vec<Processed<'a>> {
    let mut out = Vec::new();
    for (pos, field) in fields.iter().enumerate() {
        if !field.kind.is_text_input() {
            continue;
        }
        if mode == Mode::Saving && (field.value.is_empty() || is_hidden_value(&field.value)) {
            continue;
        }
        let interactability = if field.typed {
            Interactability::Certain
        } else if field.focusable {
            Interactability::Possible
        } else {
            Interactability::Unlikely
        };
        out.push(Processed {
            pos,
            field,
            autocomplete: parse_autocomplete(&field.autocomplete),
            is_password: field.kind == FieldType::Password,
            interactability,
        });
    }
    out
}

/// Chromium's `IsProbablyNotUsername`.
fn probably_not_username(value: &str) -> bool {
    value.is_empty() || (value.chars().count() < 3 && value.chars().all(|c| c.is_ascii_digit()))
}

/// Chromium's `GetRelevantPasswords`: the password fields that count, with the fallback.
fn relevant_passwords<'a, 'f>(
    all: &'a [Processed<'f>],
    mode: Mode,
    best: Interactability,
    username: Option<usize>,
    is_fallback: &mut bool,
) -> Vec<&'a Processed<'f>> {
    let mut passwords: Vec<&Processed> = all.iter().filter(|p| p.is_password).collect();
    if passwords.is_empty() {
        return passwords;
    }
    passwords.retain(|p| p.matches(best));
    if mode == Mode::Saving {
        passwords.retain(|p| !p.field.value.is_empty());
    }
    let mut filtered: Vec<&Processed> =
        passwords.iter().copied().filter(|p| p.is_likely_password()).collect();
    if let Some(user) = username {
        filtered.retain(|p| p.pos != user);
    }
    if filtered.is_empty() {
        filtered = passwords;
        *is_fallback = true;
    }
    filtered
}

/// Chromium's `SignificantFields::LocateSpecificPasswords`.
fn locate_passwords(p: &[&Processed], out: &mut Parsed) {
    let v = |i: usize| p[i].field.value.as_str();
    let pos = |i: usize| Some(p[i].pos);
    match p.len() {
        0 => {}
        1 => out.password = pos(0),
        2 => {
            if !v(0).is_empty() && v(0) == v(1) {
                // Two identical passwords: a new one with its confirmation.
                out.new_password = pos(0);
                out.confirmation = pos(1);
            } else {
                // First the old, then the new one (also when both are empty: errs on the side
                // of filling change-password forms).
                out.password = pos(0);
                out.new_password = pos(1);
            }
        }
        _ => {
            if !v(0).is_empty() && v(0) == v(1) && v(0) == v(2) {
                out.password = pos(0);
            } else if v(1) == v(2) {
                out.password = pos(0);
                out.new_password = pos(1);
                out.confirmation = pos(2);
            } else if v(0) == v(1) {
                // Odd, but the duplicates are trusted over the order.
                out.new_password = pos(0);
                out.confirmation = pos(1);
            } else {
                out.password = pos(0);
            }
        }
    }
}

/// Chromium's `FindUsernameFieldBaseHeuristics`: the closest text field before the first
/// password (focusable ones preferred), a stored user name winning.
fn find_username(
    all: &[Processed],
    first_password: usize,
    stored: &[String],
    mode: Mode,
    best: Interactability,
    is_fallback: bool,
) -> Option<usize> {
    let mut focusable = None;
    let mut any = None;
    for p in all.iter().filter(|p| p.pos < first_password).rev() {
        if p.is_password || !p.matches(best) {
            continue;
        }
        if mode == Mode::Saving && probably_not_username(&p.field.value) {
            continue;
        }
        if !is_fallback && p.is_not_password() {
            continue;
        }
        // Axion: a search box or a captcha is no user name.
        if NOT_CREDENTIAL.is_match(&p.field.name) || NOT_CREDENTIAL.is_match(&p.field.id) {
            continue;
        }
        any.get_or_insert(p.pos);
        if p.field.focusable {
            focusable.get_or_insert(p.pos);
        }
        if stored.iter().any(|s| s.to_lowercase() == p.field.value.to_lowercase()) {
            return Some(p.pos);
        }
    }
    focusable.or(any)
}

/// Parses one form (or the formless inputs of a page). `stored` are the user names saved for
/// the site (lower-cased matching), preferred when several fields could be the user name.
pub fn parse(fields: &[Field], mode: Mode, stored: &[String]) -> Parsed {
    const MAX_FIELDS: usize = 200; // Chromium's kMaxParseableFields
    let mut out = Parsed::default();
    if fields.len() > MAX_FIELDS {
        return out;
    }
    let all = process(fields, mode);

    // Autocomplete attributes (`ParseUsingAutocomplete`).
    let mut marked_username = None;
    let mut usernames_found = 0;
    let mut new_by_autocomplete = false;
    let mut ignore_new = false;
    for p in &all {
        match p.autocomplete {
            Autocomplete::Username if !p.is_password => {
                usernames_found += 1;
                marked_username = Some(p.pos);
            }
            Autocomplete::CurrentPassword if p.is_password && out.password.is_none() => {
                out.password = Some(p.pos)
            }
            Autocomplete::NewPassword if p.is_password && !ignore_new => {
                if out.new_password.is_none() {
                    out.new_password = Some(p.pos);
                    new_by_autocomplete = true;
                } else if out.confirmation.is_none() {
                    if mode == Mode::Saving
                        && new_by_autocomplete
                        && out.new_password.is_some_and(|n| fields[n].value != p.field.value)
                    {
                        ignore_new = true;
                        out.new_password = None;
                        continue;
                    }
                    out.confirmation = Some(p.pos);
                }
            }
            _ => {}
        }
    }
    if usernames_found == 1 {
        out.username = marked_username;
        out.username_method = Some(UsernameMethod::Autocomplete);
    }

    // Base heuristics (`ParseUsingBaseHeuristics`).
    if !(out.has_passwords() && out.username.is_some()) {
        let first_password = if !out.has_passwords() {
            let best = all
                .iter()
                .filter(|p| p.is_password && !p.is_not_password())
                .map(|p| p.interactability)
                .max()
                .unwrap_or(Interactability::Unlikely);
            let passwords = relevant_passwords(&all, mode, best, out.username, &mut out.is_fallback);
            locate_passwords(&passwords, &mut out);
            passwords.first().map(|p| p.pos)
        } else {
            all.iter()
                .find(|p| [out.password, out.new_password, out.confirmation].contains(&Some(p.pos)))
                .map(|p| p.pos)
        };
        if out.username.is_none()
            && out.has_passwords()
            && let Some(first) = first_password
        {
            let best = all
                .iter()
                .filter(|p| p.pos < first && !p.is_password && !p.is_not_password())
                .map(|p| p.interactability)
                .max()
                .unwrap_or(Interactability::Unlikely);
            out.username = find_username(&all, first, stored, mode, best, out.is_fallback);
            if out.username.is_some() {
                out.username_method = Some(UsernameMethod::Heuristic);
            }
        }
    }

    // `FindConfirmationPasswordField`: a later field with the new password's value.
    if mode == Mode::Saving
        && let Some(new) = out.new_password
        && out.confirmation.is_none()
        && let Some(at) = all.iter().position(|p| p.pos == new)
    {
        let new = &all[at];
        out.confirmation = all[at + 1..]
            .iter()
            .find(|p| p.matches(new.interactability) && p.field.value == new.field.value)
            .map(|p| p.pos);
    }

    sanitize(&mut out, fields);

    // Axion: no user name yet, but a hidden input named like one (a username-only or
    // prefilled form).
    if out.username.is_none() && out.has_passwords() && mode == Mode::Saving {
        out.username = fields.iter().position(|f| {
            f.kind == FieldType::Hidden
                && (USERNAME_LIKE.is_match(&f.name) || USERNAME_LIKE.is_match(&f.id))
                && !probably_not_username(&f.value)
        });
        if out.username.is_some() {
            out.username_method = Some(UsernameMethod::Hidden);
        }
    }
    out
}

/// Chromium's `SignificantFields::Sanitize`.
fn sanitize(out: &mut Parsed, fields: &[Field]) {
    if out.confirmation.is_some()
        && (out.confirmation == out.new_password || out.confirmation == out.password)
    {
        out.confirmation = None;
    }
    if out.password.is_some() && out.password == out.new_password {
        if out.confirmation.is_some() {
            out.password = None;
        } else {
            out.new_password = None;
        }
    }
    let Some(user) = out.username else { return };
    if fields[user].kind == FieldType::Password
        && (Some(user) == out.password || Some(user) == out.new_password || Some(user) == out.confirmation)
    {
        out.username = None;
    } else if Some(user) == out.password {
        out.password = None;
    } else if Some(user) == out.new_password {
        out.new_password = None;
    } else if Some(user) == out.confirmation {
        out.confirmation = None;
    }
}

/// Axion: the only user-name-like field of a form without a password, i.e. the first step of
/// a two-step sign-in ("Chromium: single username"). Needs an autocomplete hint, a name that
/// looks like a user name, or an e-mail field; search boxes, OTP and card fields never count.
pub fn single_username(fields: &[Field]) -> Option<usize> {
    if fields.iter().any(|f| f.kind == FieldType::Password && f.focusable) {
        return None;
    }
    let all: Vec<Processed> = process(fields, Mode::Filling)
        .into_iter()
        .filter(|p| {
            p.field.focusable && matches!(p.field.kind, FieldType::Text | FieldType::Email | FieldType::Tel)
        })
        .collect();
    if all.len() != 1 {
        return None;
    }
    let p = &all[0];
    if p.is_not_password() || NOT_CREDENTIAL.is_match(&p.field.name) || NOT_CREDENTIAL.is_match(&p.field.id) {
        return None;
    }
    let hint = format!("{} {} {}", p.field.name, p.field.id, p.field.label);
    (p.autocomplete == Autocomplete::Username
        || p.field.kind == FieldType::Email
        || USERNAME_LIKE.is_match(&hint))
    .then_some(p.pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: &str, value: &str) -> Field {
        Field { value: value.to_owned(), ..Field::new(FieldType::Text, name) }
    }
    fn pass(name: &str, value: &str) -> Field {
        Field { value: value.to_owned(), ..Field::new(FieldType::Password, name) }
    }
    fn with_auto(mut f: Field, auto: &str) -> Field {
        f.autocomplete = auto.to_owned();
        f
    }

    #[test]
    fn plain_login() {
        let f = [text("email", "me@example.com"), pass("pw", "hunter22")];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!((p.username, p.password, p.new_password), (Some(0), Some(1), None));
        assert_eq!(p.kind(), Some(FormKind::Login));
    }

    #[test]
    fn username_skips_search_otp_and_picks_closest() {
        let f = [
            text("q_search", "shoes"),
            text("login", "anna"),
            text("otp_code", "123456"),
            pass("pass", "pw-pw-pw"),
        ];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!(p.username, Some(1));
    }

    #[test]
    fn username_found_without_a_telling_name() {
        // The flaky case: nothing in the name says "user".
        let f = [text("field_17", "anna.m"), pass("field_18", "secret-1")];
        assert_eq!(parse(&f, Mode::Saving, &[]).username, Some(0));
    }

    #[test]
    fn stored_username_wins_between_candidates() {
        let f = [text("a", "other"), text("b", "ANNA"), pass("p", "secret-1")];
        assert_eq!(parse(&f, Mode::Saving, &["anna".to_owned()]).username, Some(1));
    }

    #[test]
    fn autocomplete_attributes_decide() {
        let f = [
            text("x", "decoy"),
            with_auto(text("y", "real"), "section-a username webauthn"),
            with_auto(pass("p", "old-pass"), "current-password"),
        ];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!((p.username, p.password), (Some(1), Some(2)));
        assert_eq!(p.username_method, Some(UsernameMethod::Autocomplete));
    }

    #[test]
    fn change_password_old_new_confirm() {
        let f = [pass("old", "old-pass"), pass("new", "new-pass-1"), pass("confirm", "new-pass-1")];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!((p.password, p.new_password, p.confirmation), (Some(0), Some(1), Some(2)));
        assert_eq!(p.kind(), Some(FormKind::Change));
    }

    #[test]
    fn sign_up_new_and_confirmation() {
        let f = [text("email", "me@example.com"), pass("pw", "abc12345"), pass("pw2", "abc12345")];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!(
            (p.username, p.password, p.new_password, p.confirmation),
            (Some(0), None, Some(1), Some(2))
        );
        assert_eq!(p.kind(), Some(FormKind::NewPassword));
    }

    #[test]
    fn two_fields_old_and_new_when_values_differ_or_empty() {
        let f = [pass("a", "one"), pass("b", "two")];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!((p.password, p.new_password), (Some(0), Some(1)));
        let empty = [pass("a", ""), pass("b", "")];
        let p = parse(&empty, Mode::Filling, &[]);
        assert_eq!((p.password, p.new_password), (Some(0), Some(1)));
    }

    #[test]
    fn new_password_autocomplete_with_mismatching_confirmation_is_ignored_when_saving() {
        let f = [with_auto(pass("a", "x1"), "new-password"), with_auto(pass("b", "y2"), "new-password")];
        let p = parse(&f, Mode::Saving, &[]);
        // Falls back to the count rules: old + new.
        assert_eq!((p.password, p.new_password), (Some(0), Some(1)));
    }

    #[test]
    fn card_otp_and_ssn_fields_are_not_passwords() {
        let f = [text("user", "me"), pass("pw", "real-pass"), pass("cvv", "123"), pass("otp", "99")];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!((p.password, p.new_password), (Some(1), None));
    }

    #[test]
    fn saving_ignores_empty_and_masked_values() {
        let f = [text("user", "me"), pass("pw", "real-pass"), pass("pw2", "••••••")];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!((p.password, p.new_password), (Some(1), None));
    }

    #[test]
    fn invisible_password_loses_against_visible_one() {
        let mut hidden = pass("hidden", "x");
        hidden.focusable = false;
        let f = [text("user", "me"), hidden, pass("pw", "real-pass")];
        let p = parse(&f, Mode::Filling, &[]);
        assert_eq!(p.password, Some(2));
    }

    #[test]
    fn show_password_button_keeps_the_field_a_password() {
        // The page script reports a password field switched to type=text as Password.
        let f = [text("user", "me"), pass("pw", "real-pass")];
        assert_eq!(parse(&f, Mode::Saving, &[]).password, Some(1));
    }

    #[test]
    fn hidden_username_field_is_used_as_last_resort() {
        let mut hidden = Field::new(FieldType::Hidden, "username");
        hidden.value = "anna".to_owned();
        let f = [hidden, pass("pw", "real-pass")];
        let p = parse(&f, Mode::Saving, &[]);
        assert_eq!((p.username, p.username_method), (Some(0), Some(UsernameMethod::Hidden)));
    }

    #[test]
    fn username_only_first_step() {
        let f = [with_auto(text("identifier", ""), "username")];
        assert_eq!(single_username(&f), Some(0));
        let email = [Field::new(FieldType::Email, "x")];
        assert_eq!(single_username(&email), Some(0));
        // A search box is not a sign-in.
        let search = [text("search_query", "")];
        assert_eq!(single_username(&search), None);
        // Two text fields: not a user-name-only step.
        let two = [text("login", ""), text("login2", "")];
        assert_eq!(single_username(&two), None);
        // A password field makes it a sign-in form instead.
        let with_pw = [text("login", ""), pass("pw", "")];
        assert_eq!(single_username(&with_pw), None);
        // OTP code field.
        assert_eq!(single_username(&[text("otp_code", "")]), None);
    }

    #[test]
    fn readonly_password_is_skipped_unless_typed() {
        let mut ro = pass("virtual", "1234");
        ro.readonly = true;
        let f = [text("user", "me"), ro.clone(), pass("pw", "real-pass")];
        assert_eq!(parse(&f, Mode::Saving, &[]).password, Some(2));
        ro.typed = true;
        let f = [text("user", "me"), ro];
        assert_eq!(parse(&f, Mode::Saving, &[]).password, Some(1));
    }
}
