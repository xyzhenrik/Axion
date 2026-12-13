//! AutoFill of saved addresses and payment cards into web forms: the pure part.
//!
//! Page → browser: the injected script (`formfill.js`) describes the page's address and card
//! fields and reports where the user is; [`parse`] turns those console messages
//! (prefix [`PREFIX`], carrying a per-run nonce) into [`Event`]s, [`classify`] decides what each
//! field is (the `autocomplete` token first, then the field's name, id, label and placeholder in
//! English and German) and [`groups`] collects the fields of one form and section (billing,
//! shipping) into something that can be filled as a whole.
//!
//! Browser → page: [`address_values`] and [`card_values`] give, per field, the values to try
//! (select options are matched against all of them), already in the shape the field wants
//! (expiry as `MM/YY` or two selects, a phone number that fits `maxlength`, a country as name or
//! ISO code); [`fill_script`] is the call that puts them into the page.
//!
//! Which fields may be filled when is decided by [`check`] and [`needs_verification`], pure
//! functions of the page address and the settings, so the rules can be tested without a
//! browser. Messages can be forged by any script in the page, so they only ever lead to a
//! suggestion the user has to pick; nothing is logged here (values are secrets).

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use zeroize::Zeroizing;

use crate::{Address, Card};

/// Console messages starting with this come from the AutoFill script.
pub const PREFIX: &str = "\u{1}axion:ff:";

const SCRIPT: &str = include_str!("formfill.js");

/// Whether a console message belongs to AutoFill (it may hold addresses: never log it).
pub fn is_message(console_message: &str) -> bool {
    console_message.starts_with(PREFIX)
}

/// The script injected into every document. `nonce` is the secret of this run (messages carry
/// it, `fill` needs it); `debounce_ms` is `autofill.scan_debounce_ms`.
pub fn page_script(nonce: &str, debounce_ms: u32) -> String {
    let nonce: String = nonce.chars().filter(char::is_ascii_alphanumeric).collect();
    SCRIPT.replace("__AXION_FF_NONCE__", &nonce).replace("__AXION_FF_DEBOUNCE__", &debounce_ms.to_string())
}

// --- What a field is -----------------------------------------------------------------------

/// Addresses or cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Address,
    Card,
}

/// What a field takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Name,
    GivenName,
    FamilyName,
    Email,
    /// The whole number.
    Tel,
    /// Without the country code.
    TelNational,
    TelCountryCode,
    /// The street with the house number.
    Street,
    /// The street without the house number (the number has a field of its own).
    StreetName,
    HouseNumber,
    /// Apartment, c/o.
    Line2,
    City,
    Region,
    Zip,
    /// A country: a list of countries or a code.
    Country,
    /// A country as text.
    CountryName,
    Organization,
    CardName,
    CardNumber,
    /// "MM/YY" in one field.
    CardExp,
    CardExpMonth,
    CardExpYear,
    CardCsc,
    CardType,
}

impl Kind {
    pub fn category(self) -> Category {
        match self {
            Kind::CardName
            | Kind::CardNumber
            | Kind::CardExp
            | Kind::CardExpMonth
            | Kind::CardExpYear
            | Kind::CardCsc
            | Kind::CardType => Category::Card,
            _ => Category::Address,
        }
    }

    /// Fields that hold card secrets: the number and the security code.
    pub fn is_secret(self) -> bool {
        matches!(self, Kind::CardNumber | Kind::CardCsc)
    }
}

/// Billing, shipping or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Default,
    Shipping,
    Billing,
}

/// What element a field is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Input,
    Select,
    Textarea,
}

/// One field as the page described it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The page's id of the field (the index to give `fill`).
    pub index: usize,
    pub tag: Tag,
    /// The input's `type` ("select", "textarea" for the others).
    pub input_type: String,
    pub name: String,
    pub id: String,
    pub label: String,
    pub placeholder: String,
    pub autocomplete: String,
    pub inputmode: String,
    pub max_length: Option<u32>,
    /// The form (or root) the field belongs to.
    pub group: i32,
    /// A list's number of options and its first few labels.
    pub option_count: usize,
    pub options: Vec<String>,
    /// The value, only in submit reports.
    pub value: Zeroizing<String>,
    /// The visible text of the chosen option (lists), only in submit reports.
    pub value_text: Zeroizing<String>,
}

impl Field {
    /// A text input (tests, and the wire format's default).
    pub fn input(index: usize, name: &str) -> Self {
        Self {
            index,
            tag: Tag::Input,
            input_type: "text".into(),
            name: name.into(),
            id: String::new(),
            label: String::new(),
            placeholder: String::new(),
            autocomplete: String::new(),
            inputmode: String::new(),
            max_length: None,
            group: 0,
            option_count: 0,
            options: Vec::new(),
            value: Zeroizing::new(String::new()),
            value_text: Zeroizing::new(String::new()),
        }
    }
}

/// A field with what it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classified {
    pub field: Field,
    pub kind: Kind,
    pub section: Section,
    /// The `autocomplete` token said so (not a guess from the name).
    pub explicit: bool,
}

fn rx(pattern: &str) -> Regex {
    // Invariant: the patterns are the literals below, all compiled by the unit tests.
    Regex::new(&format!("(?i){pattern}")).unwrap_or_else(|e| panic!("bad pattern {pattern}: {e}"))
}

macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| rx($pattern));)*
    };
}

patterns! {
    NOT_A_FIELD = r"user ?name|login|log in|sign ?in|benutzer|search|suche|query|captcha|coupon|promo|voucher|gutschein|rabatt|discount|otp|one.?time|verification code|2fa|token|iban|bic\b|swift|vat|ust.?id|tax|steuer";
    CARD_NUMBER = r"(card|cc|credit|kredit|karten|debit)\s?(number|num|no|nr|nummer)\b|cc ?num|card ?number|kartennummer|\bpan\b|kreditkarte$|^card$";
    CARD_CSC = r"cvc|cvv|csc|cid\b|security code|sicherheits ?(code|nummer)|pr[uü]f ?(ziffer|nummer)|card verification|kartenpr[uü]f";
    CARD_EXP_MONTH = r"(exp\w*|ablauf\w*|g[uü]ltig\w*|valid\w*)\W+(month|monat|mm)\b|exp ?month|\bmonat\b|\bmonth\b";
    CARD_EXP_YEAR = r"(exp\w*|ablauf\w*|g[uü]ltig\w*|valid\w*)\W+(year|jahr|yy|yyyy)\b|exp ?year|\bjahr\b|\byear\b";
    CARD_EXP = r"expir|exp ?date|expiry|ablauf|g[uü]ltig (bis|thru)|valid (thru|until|through)|mm ?/ ?yy|mm ?- ?yy|mm ?yy|mm/jj|mm ?/ ?jj";
    CARD_NAME = r"name on (the )?card|card ?holder|karten ?inhaber|name auf der karte|inhaber|cc ?name|card ?name|name of (the )?card";
    CARD_TYPE = r"card ?type|kartentyp|kartenart|cc ?type|payment ?(method|type)|zahlungsart";
    EMAIL = r"e ?mail|email|mailadresse";
    TEL = r"phone|telefon|mobil|handy|\btel\b|rufnummer|\bfon\b|cell";
    ZIP = r"\bzip|postal|post ?code|postcode|\bplz\b|postleitzahl|\bpost ?no";
    CITY = r"\bcity\b|\btown\b|\bstadt\b|\bort\b|ortschaft|wohnort|locality|\bplace\b|\bcommune\b";
    REGION = r"\bstate\b|province|\bregion\b|bundesland|county|kanton|prefecture|\bprovinz\b";
    COUNTRY = r"country|\bland\b|\bnation\b|\bpays\b|\bpa[ií]s\b";
    STREET_WITH_NUMBER = r"stra(ß|ss)e\s*(und|&|\+|/|,)\s*(haus)?\s*(nr|nummer|number)|street\s*(and|&|\+|/)\s*(house)?\s*(no|number|nr)";
    HOUSE_NUMBER = r"house ?(no|number|nr)|hausnummer|haus ?nr|hnr\b|street ?(no|number|nr)|stra(ß|ss)en ?nr|\bnummer\b|building ?number";
    LINE2 = r"address ?(line)? ?(2|two)|addr ?(line)? ?2|line ?2|street ?2|adresszusatz|adress ?zusatz|zusatz|\bc/o\b|care of|apartment|\bapt\b|suite|\bunit\b|\bflat\b|stockwerk|etage|address ?3";
    STREET = r"street|address|addr\b|adresse|stra(ß|ss)e|anschrift|line ?1|\bstr\b|strasse";
    ORGANIZATION = r"company|organi[sz]ation|firma|unternehmen|business|employer|arbeitgeber";
    GIVEN_NAME = r"first ?name|given ?name|vorname|forename|\bfname\b|pr[eé]nom|\bfirst\b|christian name";
    FAMILY_NAME = r"last ?name|family ?name|surname|nachname|familienname|\blname\b|\blast\b|\bnom\b";
    NAME = r"\bname\b|full ?name|your name|ihr name|vollst[aä]ndiger name|\bnom\b";
    BILLING = r"billing|invoice|rechnung|bill to|\bbill\b";
    SHIPPING = r"shipping|delivery|deliver|versand|lieferung|lieferadresse|liefer|ship to|dispatch";
    COMBINED_EXP = r"\bmm ?[/\-. ] ?(yy|yyyy|jj|jjjj)\b|\bmmyy\b|\bmm ?/ ?yy";
    PLACEHOLDER_DATE = r"(m+)\s*([/\-. ]?)\s*([ymj]+)";
}

/// What an `autocomplete` token means.
fn token_kind(token: &str) -> Option<Kind> {
    Some(match token {
        "name" => Kind::Name,
        "given-name" | "additional-name" => Kind::GivenName,
        "family-name" => Kind::FamilyName,
        "email" => Kind::Email,
        "tel" => Kind::Tel,
        "tel-national" | "tel-local" => Kind::TelNational,
        "tel-country-code" => Kind::TelCountryCode,
        "street-address" | "address-line1" => Kind::Street,
        "address-line2" | "address-line3" => Kind::Line2,
        "address-level2" => Kind::City,
        "address-level1" => Kind::Region,
        "postal-code" => Kind::Zip,
        "country" => Kind::Country,
        "country-name" => Kind::CountryName,
        "organization" => Kind::Organization,
        "cc-name" | "cc-given-name" | "cc-family-name" => Kind::CardName,
        "cc-number" => Kind::CardNumber,
        "cc-exp" => Kind::CardExp,
        "cc-exp-month" => Kind::CardExpMonth,
        "cc-exp-year" => Kind::CardExpYear,
        "cc-csc" => Kind::CardCsc,
        "cc-type" => Kind::CardType,
        _ => return None,
    })
}

/// A field's identifying words: name, id, label and placeholder, camelCase and separators
/// turned into spaces, lower case.
fn words(field: &Field) -> String {
    let mut out = String::new();
    for part in [&field.name, &field.id, &field.label, &field.placeholder] {
        let mut prev_lower = false;
        for c in part.chars() {
            if c.is_uppercase() && prev_lower {
                out.push(' ');
            }
            prev_lower = c.is_lowercase() || c.is_ascii_digit();
            out.push(if matches!(c, '_' | '-' | '.' | '[' | ']' | ':' | '(' | ')' | '*') {
                ' '
            } else {
                c.to_ascii_lowercase()
            });
        }
        out.push(' ');
    }
    let mut collapsed = String::with_capacity(out.len());
    for w in out.split_whitespace() {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(w);
    }
    collapsed
}

/// The section and field token of an `autocomplete` attribute.
fn parse_autocomplete(value: &str) -> (Section, Option<Kind>, bool) {
    let mut section = Section::Default;
    let mut kind = None;
    let mut off = false;
    for token in value.split_whitespace().map(str::to_ascii_lowercase) {
        match token.as_str() {
            "shipping" => section = Section::Shipping,
            "billing" => section = Section::Billing,
            "off" | "false" | "nope" => off = true,
            t => {
                if let Some(k) = token_kind(t) {
                    kind = Some(k);
                }
            }
        }
    }
    (section, kind, off)
}

/// What kinds a list (`<select>`) can take: countries, regions, expiry parts and card types.
fn list_kind(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Country
            | Kind::CountryName
            | Kind::Region
            | Kind::CardExp
            | Kind::CardExpMonth
            | Kind::CardExpYear
            | Kind::CardType
            | Kind::Tel
            | Kind::TelCountryCode
    )
}

fn heuristic(field: &Field, text: &str) -> Option<Kind> {
    let t = field.input_type.as_str();
    let is_list = field.tag == Tag::Select;
    if NOT_A_FIELD.is_match(text) && !EMAIL.is_match(text) && !CARD_NUMBER.is_match(text) {
        return None;
    }
    // Cards first: "card name" is not a person's name, "card number" no address.
    if CARD_CSC.is_match(text) {
        return Some(Kind::CardCsc);
    }
    if CARD_NUMBER.is_match(text) {
        return Some(Kind::CardNumber);
    }
    if CARD_NAME.is_match(text) {
        return Some(Kind::CardName);
    }
    if CARD_TYPE.is_match(text) && is_list {
        return Some(Kind::CardType);
    }
    let card_context = ["card", "karte", "cc ", "exp", "ablauf", "g\u{fc}ltig", "gultig", "valid"]
        .iter()
        .any(|w| text.contains(w));
    // One field that takes "MM / YY" (a placeholder says so), whatever else its words are.
    if !is_list && COMBINED_EXP.is_match(text) {
        return Some(Kind::CardExp);
    }
    if CARD_EXP_MONTH.is_match(text) && card_context {
        return Some(Kind::CardExpMonth);
    }
    if CARD_EXP_YEAR.is_match(text) && card_context {
        return Some(Kind::CardExpYear);
    }
    if CARD_EXP.is_match(text) {
        return Some(Kind::CardExp);
    }
    if t == "email" || EMAIL.is_match(text) {
        return Some(Kind::Email);
    }
    if ZIP.is_match(text) {
        return Some(Kind::Zip);
    }
    if REGION.is_match(text) && !COUNTRY.is_match(text) {
        return Some(Kind::Region);
    }
    if COUNTRY.is_match(text) {
        return Some(if is_list { Kind::Country } else { Kind::CountryName });
    }
    if t == "tel" || TEL.is_match(text) {
        return Some(Kind::Tel);
    }
    if CITY.is_match(text) {
        return Some(Kind::City);
    }
    if STREET_WITH_NUMBER.is_match(text) {
        return Some(Kind::Street);
    }
    if HOUSE_NUMBER.is_match(text) {
        return Some(Kind::HouseNumber);
    }
    if LINE2.is_match(text) {
        return Some(Kind::Line2);
    }
    if STREET.is_match(text) {
        return Some(Kind::Street);
    }
    if ORGANIZATION.is_match(text) {
        return Some(Kind::Organization);
    }
    if GIVEN_NAME.is_match(text) {
        return Some(Kind::GivenName);
    }
    if FAMILY_NAME.is_match(text) {
        return Some(Kind::FamilyName);
    }
    if NAME.is_match(text) {
        return Some(Kind::Name);
    }
    None
}

/// What `field` takes (`None`: not an address or card field, or one that must not be filled).
pub fn classify(field: &Field) -> Option<Classified> {
    let (mut section, token, off) = parse_autocomplete(&field.autocomplete);
    let text = words(field);
    let ty = field.input_type.as_str();
    // Never a password, never a field that holds something else.
    if matches!(ty, "password" | "hidden" | "checkbox" | "radio" | "file" | "submit" | "button") {
        return None;
    }
    if field.autocomplete.split_whitespace().any(|t| {
        matches!(
            t.to_ascii_lowercase().as_str(),
            "username" | "current-password" | "new-password" | "one-time-code" | "webauthn" | "cc-csc-token"
        )
    }) {
        return None;
    }
    let (kind, explicit) = match token {
        Some(k) => (k, true),
        None => (heuristic(field, &text)?, false),
    };
    // `autocomplete=off` does not stop a guess from a clear name, but a lone "name" guess on
    // such a field is not trusted.
    if off && !explicit && matches!(kind, Kind::Name | Kind::City | Kind::Region) {
        return None;
    }
    // What can go where.
    match field.tag {
        Tag::Select if !list_kind(kind) => return None,
        Tag::Textarea if !matches!(kind, Kind::Street | Kind::StreetName | Kind::Line2) => return None,
        _ => {}
    }
    if section == Section::Default {
        if BILLING.is_match(&text) {
            section = Section::Billing;
        } else if SHIPPING.is_match(&text) {
            section = Section::Shipping;
        }
    }
    // A card holder's name in a "name" field of a card form is settled by the group.
    Some(Classified { field: field.clone(), kind, section, explicit })
}

/// The fields of one form and section that are filled together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub category: Category,
    pub section: Section,
    pub form: i32,
    pub fields: Vec<Classified>,
}

impl Group {
    pub fn has(&self, kind: Kind) -> bool {
        self.fields.iter().any(|f| f.kind == kind)
    }

    pub fn field_of(&self, index: usize) -> Option<&Classified> {
        self.fields.iter().find(|f| f.field.index == index)
    }

    /// Whether the group has a field only a card number can fill (its secrets).
    pub fn has_secrets(&self) -> bool {
        self.fields.iter().any(|f| f.kind.is_secret())
    }
}

/// Classifies the page's fields and groups them by form, section and category. A group needs
/// enough fields to be worth offering: an address form has at least two kinds of address
/// field, a card form a card number or two kinds of card field. In a form with a card number a
/// plain "name" field is the card holder's.
pub fn groups(fields: &[Field]) -> Vec<Group> {
    let mut classified: Vec<Classified> = fields.iter().filter_map(classify).collect();
    // Lists of months and years in a form with a card number are its expiry, whatever they say.
    let in_card_form =
        |g: i32, c: &[Classified]| c.iter().any(|f| f.kind == Kind::CardNumber && f.field.group == g);
    let mut extra = Vec::new();
    for f in fields {
        if f.tag != Tag::Select
            || classified.iter().any(|c| c.field.index == f.index)
            || !in_card_form(f.group, &classified)
        {
            continue;
        }
        let text = words(f);
        let months = f.option_count == 12 || f.option_count == 13;
        let kind = if months && (text.contains("month") || text.contains("monat") || text.contains("mm")) {
            Kind::CardExpMonth
        } else if text.contains("year") || text.contains("jahr") || text.contains("yy") {
            Kind::CardExpYear
        } else if months {
            Kind::CardExpMonth
        } else {
            continue;
        };
        extra.push(Classified { field: f.clone(), kind, section: Section::Default, explicit: false });
    }
    classified.extend(extra);
    classified.sort_by_key(|c| c.field.index);
    // A form that asks for a card number: its "name" is the name on the card unless it has
    // address fields of its own (then the first name field is the person's).
    let card_forms: Vec<i32> =
        classified.iter().filter(|c| c.kind == Kind::CardNumber).map(|c| c.field.group).collect();
    for c in &mut classified {
        if c.kind == Kind::Name && !c.explicit && card_forms.contains(&c.field.group) {
            let text = words(&c.field);
            if text.contains("card") || text.contains("karte") {
                c.kind = Kind::CardName;
            }
        }
    }
    let mut out: Vec<Group> = Vec::new();
    for c in classified {
        let category = c.kind.category();
        match out
            .iter_mut()
            .find(|g| g.form == c.field.group && g.category == category && g.section == c.section)
        {
            Some(g) => g.fields.push(c),
            None => out.push(Group { category, section: c.section, form: c.field.group, fields: vec![c] }),
        }
    }
    // A section guessed from one label ("Rechnungsadresse" over a form whose other fields say
    // nothing) does not split a form: a part too small to be a form of its own joins the
    // unnamed part, else the biggest one.
    let mut i = 0;
    while i < out.len() {
        let (form, category) = (out[i].form, out[i].category);
        let same: Vec<usize> =
            (0..out.len()).filter(|&n| out[n].form == form && out[n].category == category).collect();
        let small = same.iter().copied().find(|&n| same.len() > 1 && kinds_of(&out[n]) < 2);
        let Some(small) = small else {
            i += 1;
            continue;
        };
        let target = same
            .iter()
            .copied()
            .filter(|&n| n != small)
            .find(|&n| out[n].section == Section::Default)
            .or_else(|| same.iter().copied().filter(|&n| n != small).max_by_key(|&n| out[n].fields.len()));
        let Some(target) = target else {
            i += 1;
            continue;
        };
        let moved = std::mem::take(&mut out[small].fields);
        out[target].fields.extend(moved);
        out[target].fields.sort_by_key(|c| c.field.index);
        out.remove(small);
        i = 0;
    }
    out.retain(|g| match g.category {
        Category::Address => kinds_of(g) >= 2,
        Category::Card => g.has(Kind::CardNumber) || kinds_of(g) >= 2,
    });
    out
}

/// How many different kinds of field a group has.
fn kinds_of(g: &Group) -> usize {
    let mut kinds: Vec<Kind> = g.fields.iter().map(|f| f.kind).collect();
    kinds.sort_by_key(|k| *k as u8);
    kinds.dedup();
    kinds.len()
}

/// The group a field belongs to and the field.
pub fn locate(groups: &[Group], index: usize) -> Option<(&Group, &Classified)> {
    groups.iter().find_map(|g| g.field_of(index).map(|f| (g, f)))
}

// --- Values --------------------------------------------------------------------------------

/// Letters of `text` as a comparison key: lower case, diacritics and punctuation gone.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => out.push('a'),
            'ö' => out.push('o'),
            'ü' => out.push('u'),
            'ß' => out.push_str("ss"),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'á' | 'à' | 'â' | 'å' => out.push('a'),
            'í' | 'ì' | 'î' | 'ï' => out.push('i'),
            'ó' | 'ò' | 'ô' => out.push('o'),
            'ú' | 'ù' | 'û' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            c if c.is_alphanumeric() => out.push(c),
            c if c.is_whitespace() && !out.ends_with(' ') && !out.is_empty() => out.push(' '),
            _ => {}
        }
    }
    out.trim_end().to_owned()
}

const NAME_PARTICLES: &[&str] = &[
    "von", "van", "de", "der", "den", "di", "da", "du", "la", "le", "zu", "zur", "bin", "al", "el", "ter",
    "ten", "dos", "das",
];

/// "Dr. Max von Muster" as given name "Dr. Max" and family name "von Muster".
pub fn split_name(full: &str) -> (String, String) {
    let parts: Vec<&str> = full.split_whitespace().collect();
    match parts.len() {
        0 => (String::new(), String::new()),
        1 => (parts[0].to_owned(), String::new()),
        n => {
            let mut at = n - 1;
            while at > 1 && NAME_PARTICLES.contains(&parts[at - 1].to_lowercase().as_str()) {
                at -= 1;
            }
            (parts[..at].join(" "), parts[at..].join(" "))
        }
    }
}

static TRAILING_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^(.*?\D)[\s,]+(\d+\s?[a-z]?(?:\s?[-/]\s?\d+\s?[a-z]?)?)$"));
static LEADING_NUMBER: LazyLock<Regex> = LazyLock::new(|| rx(r"^(\d+\s?[a-z]?)[\s,]+(\D.*)$"));

/// "Musterweg 12a" as ("Musterweg", "12a"); "12 Main Street" as ("Main Street", "12"). A street
/// without a number comes back whole with an empty number.
pub fn split_street(street: &str) -> (String, String) {
    let s = street.trim();
    if let Some(c) = TRAILING_NUMBER.captures(s) {
        return (c[1].trim().trim_end_matches(',').to_owned(), c[2].trim().to_owned());
    }
    if let Some(c) = LEADING_NUMBER.captures(s) {
        return (c[2].trim().to_owned(), c[1].trim().to_owned());
    }
    (s.to_owned(), String::new())
}

/// (ISO 3166 alpha-2, alpha-3, English name, German name) of the countries the fill knows.
const COUNTRIES: &[(&str, &str, &str, &str)] = &[
    ("DE", "DEU", "Germany", "Deutschland"),
    ("AT", "AUT", "Austria", "Österreich"),
    ("CH", "CHE", "Switzerland", "Schweiz"),
    ("LI", "LIE", "Liechtenstein", "Liechtenstein"),
    ("LU", "LUX", "Luxembourg", "Luxemburg"),
    ("NL", "NLD", "Netherlands", "Niederlande"),
    ("BE", "BEL", "Belgium", "Belgien"),
    ("FR", "FRA", "France", "Frankreich"),
    ("IT", "ITA", "Italy", "Italien"),
    ("ES", "ESP", "Spain", "Spanien"),
    ("PT", "PRT", "Portugal", "Portugal"),
    ("GB", "GBR", "United Kingdom", "Vereinigtes Königreich"),
    ("IE", "IRL", "Ireland", "Irland"),
    ("DK", "DNK", "Denmark", "Dänemark"),
    ("SE", "SWE", "Sweden", "Schweden"),
    ("NO", "NOR", "Norway", "Norwegen"),
    ("FI", "FIN", "Finland", "Finnland"),
    ("IS", "ISL", "Iceland", "Island"),
    ("PL", "POL", "Poland", "Polen"),
    ("CZ", "CZE", "Czech Republic", "Tschechien"),
    ("SK", "SVK", "Slovakia", "Slowakei"),
    ("HU", "HUN", "Hungary", "Ungarn"),
    ("SI", "SVN", "Slovenia", "Slowenien"),
    ("HR", "HRV", "Croatia", "Kroatien"),
    ("RO", "ROU", "Romania", "Rumänien"),
    ("BG", "BGR", "Bulgaria", "Bulgarien"),
    ("GR", "GRC", "Greece", "Griechenland"),
    ("TR", "TUR", "Turkey", "Türkei"),
    ("RU", "RUS", "Russia", "Russland"),
    ("UA", "UKR", "Ukraine", "Ukraine"),
    ("EE", "EST", "Estonia", "Estland"),
    ("LV", "LVA", "Latvia", "Lettland"),
    ("LT", "LTU", "Lithuania", "Litauen"),
    ("US", "USA", "United States", "Vereinigte Staaten"),
    ("CA", "CAN", "Canada", "Kanada"),
    ("MX", "MEX", "Mexico", "Mexiko"),
    ("BR", "BRA", "Brazil", "Brasilien"),
    ("AR", "ARG", "Argentina", "Argentinien"),
    ("AU", "AUS", "Australia", "Australien"),
    ("NZ", "NZL", "New Zealand", "Neuseeland"),
    ("JP", "JPN", "Japan", "Japan"),
    ("CN", "CHN", "China", "China"),
    ("IN", "IND", "India", "Indien"),
    ("KR", "KOR", "South Korea", "Südkorea"),
    ("ZA", "ZAF", "South Africa", "Südafrika"),
    ("IL", "ISR", "Israel", "Israel"),
    ("AE", "ARE", "United Arab Emirates", "Vereinigte Arabische Emirate"),
];

/// Names a country goes by besides its list entry.
const COUNTRY_ALIASES: &[(&str, &str)] = &[
    ("uk", "GB"),
    ("great britain", "GB"),
    ("england", "GB"),
    ("united states of america", "US"),
    ("usa", "US"),
    ("u s a", "US"),
    ("us", "US"),
    ("vereinigte staaten von amerika", "US"),
    ("holland", "NL"),
    ("the netherlands", "NL"),
    ("czechia", "CZ"),
    ("tschechische republik", "CZ"),
    ("osterreich", "AT"),
    ("turkiye", "TR"),
    ("republic of korea", "KR"),
    ("russian federation", "RU"),
];

/// The list entry of a country given by name (either language), alias or ISO code.
pub fn country(text: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    let key = fold(text);
    if key.is_empty() {
        return None;
    }
    let by = |iso: &str| COUNTRIES.iter().find(|c| c.0 == iso);
    COUNTRIES
        .iter()
        .find(|c| fold(c.0) == key || fold(c.1) == key || fold(c.2) == key || fold(c.3) == key)
        .or_else(|| COUNTRY_ALIASES.iter().find(|(alias, _)| *alias == key).and_then(|(_, iso)| by(iso)))
}

/// The values to try for a country list (every spelling) or, for text, the one to type.
fn country_values(stored: &str, kind: Kind, is_list: bool) -> Vec<String> {
    let Some(c) = country(stored) else { return vec![stored.to_owned()] };
    if is_list {
        let mut all = vec![stored.to_owned(), c.2.to_owned(), c.3.to_owned(), c.0.to_owned(), c.1.to_owned()];
        all.dedup();
        all
    } else if kind == Kind::Country {
        vec![c.0.to_owned()]
    } else {
        vec![stored.to_owned()]
    }
}

/// International dial codes the fill can take apart (longest first matters, see [`dial_code`]).
const DIAL_CODES: &[(&str, &str)] = &[
    ("1", "US"),
    ("7", "RU"),
    ("20", "EG"),
    ("27", "ZA"),
    ("30", "GR"),
    ("31", "NL"),
    ("32", "BE"),
    ("33", "FR"),
    ("34", "ES"),
    ("36", "HU"),
    ("39", "IT"),
    ("40", "RO"),
    ("41", "CH"),
    ("43", "AT"),
    ("44", "GB"),
    ("45", "DK"),
    ("46", "SE"),
    ("47", "NO"),
    ("48", "PL"),
    ("49", "DE"),
    ("52", "MX"),
    ("54", "AR"),
    ("55", "BR"),
    ("61", "AU"),
    ("64", "NZ"),
    ("81", "JP"),
    ("82", "KR"),
    ("86", "CN"),
    ("90", "TR"),
    ("91", "IN"),
    ("351", "PT"),
    ("352", "LU"),
    ("353", "IE"),
    ("354", "IS"),
    ("358", "FI"),
    ("370", "LT"),
    ("371", "LV"),
    ("372", "EE"),
    ("380", "UA"),
    ("385", "HR"),
    ("386", "SI"),
    ("420", "CZ"),
    ("421", "SK"),
    ("423", "LI"),
    ("971", "AE"),
    ("972", "IL"),
];

/// A phone number as (country code, the rest in digits): "+49 30 1234" is ("49", "301234").
/// `None` for a number without `+` or `00` prefix or with a code that is not known.
pub fn dial_code(phone: &str) -> Option<(&'static str, String)> {
    let trimmed = phone.trim();
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    let international = if trimmed.starts_with('+') { digits.as_str() } else { digits.strip_prefix("00")? };
    DIAL_CODES
        .iter()
        .filter(|(code, _)| international.starts_with(code))
        .max_by_key(|(code, _)| code.len())
        .map(|(code, _)| (*code, international[code.len()..].to_owned()))
}

/// How a phone number is written into `field`: as saved if it fits, else compact; a field for
/// the national number gets it with a trunk "0".
pub fn format_phone(stored: &str, kind: Kind, field: &Field) -> Option<String> {
    let stored = stored.trim();
    if stored.is_empty() {
        return None;
    }
    let max = field.max_length.map(|m| m as usize);
    let fits = |s: &str| max.is_none_or(|m| s.chars().count() <= m);
    match kind {
        Kind::TelCountryCode => {
            let (code, _) = dial_code(stored)?;
            Some(if max.is_none_or(|m| m > code.len()) { format!("+{code}") } else { code.to_owned() })
        }
        Kind::TelNational => {
            let digits: String = stored.chars().filter(char::is_ascii_digit).collect();
            let national = match dial_code(stored) {
                Some(("1", rest)) => rest,
                Some((_, rest)) => format!("0{rest}"),
                None => digits,
            };
            fits(&national).then_some(national)
        }
        _ => {
            if fits(stored) && !digits_only(field) {
                return Some(stored.to_owned());
            }
            let compact: String =
                stored.chars().filter(|c| c.is_ascii_digit() || (*c == '+' && !digits_only(field))).collect();
            if fits(&compact) {
                return Some(compact);
            }
            // Too long for the field: without the country code (as the number is dialled at home).
            let (code, rest) = dial_code(stored)?;
            let national = if code == "1" { rest } else { format!("0{rest}") };
            fits(&national).then_some(national)
        }
    }
}

/// A field that takes digits only (a number input, a numeric keypad).
fn digits_only(field: &Field) -> bool {
    field.input_type == "number" || field.inputmode == "numeric" || field.inputmode == "decimal"
}

/// "12/30", "12/2030", "1230" and "12-30" as (month, four-digit year).
pub fn parse_expiry(text: &str) -> Option<(u8, u16)> {
    let parts: Vec<&str> = text.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).collect();
    let (m, y) = match parts.as_slice() {
        [m, y] => ((*m).to_owned(), (*y).to_owned()),
        [one] if one.len() == 4 || one.len() == 6 => (one[..2].to_owned(), one[2..].to_owned()),
        _ => return None,
    };
    let month: u8 = m.parse().ok()?;
    let year: u16 = y.parse().ok()?;
    let year = match y.len() {
        2 => 2000 + year,
        4 => year,
        _ => return None,
    };
    ((1..=12).contains(&month) && year >= 2000).then_some((month, year))
}

/// The expiry as one field wants it: from the placeholder ("MM / YY", "MM/YYYY", "MMYY") or
/// the field's length, "MM/YY" by default.
pub fn format_expiry(month: u8, year: u16, field: &Field) -> String {
    let yy = format!("{:02}", year % 100);
    let yyyy = format!("{year:04}");
    let mm = format!("{month:02}");
    if let Some(c) = PLACEHOLDER_DATE.captures(&field.placeholder) {
        let sep = c.get(2).map_or("", |m| m.as_str());
        let spaced = field.placeholder.contains(" / ") || field.placeholder.contains(" - ");
        let year_part = if c[3].len() >= 4 { &yyyy } else { &yy };
        let sep = match (sep, spaced) {
            ("", _) => String::new(),
            (s, true) => format!(" {s} "),
            (s, false) => s.to_owned(),
        };
        return format!("{mm}{sep}{year_part}");
    }
    match field.max_length {
        Some(4) => format!("{mm}{yy}"),
        Some(6) => format!("{mm}{yyyy}"),
        Some(7) => format!("{mm}/{yyyy}"),
        _ => format!("{mm}/{yy}"),
    }
}

const MONTHS_EN: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTHS_EN_FULL: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_DE: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

/// The values to try for the expiry month: "03", "3" and its names (for lists).
fn month_values(month: u8, field: &Field) -> Vec<String> {
    let i = usize::from(month.clamp(1, 12)) - 1;
    if field.tag == Tag::Select {
        vec![
            format!("{month:02}"),
            month.to_string(),
            MONTHS_EN[i].to_owned(),
            MONTHS_EN_FULL[i].to_owned(),
            MONTHS_DE[i].to_owned(),
        ]
    } else if field.max_length == Some(1) {
        vec![month.to_string()]
    } else {
        vec![format!("{month:02}")]
    }
}

/// The values to try for the expiry year: four digits and two digits (lists try both).
fn year_values(year: u16, field: &Field) -> Vec<String> {
    let (yyyy, yy) = (format!("{year:04}"), format!("{:02}", year % 100));
    let two = field.max_length == Some(2)
        || PLACEHOLDER_DATE.is_match(&field.placeholder)
            && !field.placeholder.to_lowercase().contains("yyy")
            && field.placeholder.to_lowercase().contains("yy");
    match (field.tag, two) {
        (Tag::Select, _) => vec![yyyy, yy],
        (_, true) => vec![yy],
        _ => vec![yyyy],
    }
}

/// The brand of a card number, from its leading digits.
pub fn brand(number: &str) -> Option<&'static str> {
    let d: String = number.chars().filter(char::is_ascii_digit).collect();
    let p = |n: usize| d.get(..n).and_then(|s| s.parse::<u32>().ok());
    let first = p(1)?;
    Some(match () {
        _ if first == 4 => "Visa",
        _ if p(2).is_some_and(|v| (51..=55).contains(&v))
            || p(4).is_some_and(|v| (2221..=2720).contains(&v)) =>
        {
            "Mastercard"
        }
        _ if p(2).is_some_and(|v| v == 34 || v == 37) => "American Express",
        _ if p(4) == Some(6011) || p(2) == Some(65) || p(3).is_some_and(|v| (644..=649).contains(&v)) => {
            "Discover"
        }
        _ if p(4).is_some_and(|v| (3528..=3589).contains(&v)) => "JCB",
        _ if p(2) == Some(62) => "UnionPay",
        _ if p(3).is_some_and(|v| (300..=305).contains(&v)) || p(2).is_some_and(|v| v == 36 || v == 38) => {
            "Diners Club"
        }
        _ if p(2).is_some_and(|v| v == 50 || (56..=69).contains(&v)) => "Maestro",
        _ => return None,
    })
}

/// Spellings of a brand that a list of card types may use.
fn brand_values(brand: &str) -> Vec<String> {
    let all: &[&str] = match brand {
        "Visa" => &["Visa", "visa", "VISA"],
        "Mastercard" => &["Mastercard", "MasterCard", "master", "mc", "eurocard"],
        "American Express" => &["American Express", "Amex", "amex", "AMEX"],
        "Discover" => &["Discover", "discover"],
        "JCB" => &["JCB", "jcb"],
        "UnionPay" => &["UnionPay", "unionpay", "China UnionPay"],
        "Diners Club" => &["Diners Club", "Diners", "diners"],
        _ => &["Maestro", "maestro"],
    };
    all.iter().map(|s| (*s).to_owned()).collect()
}

/// A card number of 12 to 19 digits that passes the Luhn check.
pub fn plausible_card_number(number: &str) -> bool {
    let digits: Vec<u32> = number.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(12..=19).contains(&digits.len())
        || number.chars().any(|c| !(c.is_ascii_digit() || c == ' ' || c == '-'))
    {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                *d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

fn card_number_value(number: &str, field: &Field) -> String {
    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
    let grouped =
        field.placeholder.contains(' ') || field.max_length.is_some_and(|m| m as usize > digits.len());
    if !grouped {
        return digits;
    }
    let sizes: &[usize] =
        if brand(&digits) == Some("American Express") { &[4, 6, 5] } else { &[4, 4, 4, 4, 4] };
    let mut out = String::new();
    let mut at = 0;
    for size in sizes {
        if at >= digits.len() {
            break;
        }
        let end = (at + size).min(digits.len());
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&digits[at..end]);
        at = end;
    }
    out
}

/// A value to fill: the candidates for a field, best first.
pub type Fill = Vec<(usize, Vec<String>)>;

/// The values of an address for the fields of `group`.
pub fn address_values(a: &Address, group: &Group) -> Fill {
    let (given, family) = split_name(&a.name);
    let has_number_field = group.has(Kind::HouseNumber);
    let (street_name, number) = split_street(&a.street);
    let mut out: Fill = Vec::new();
    for c in &group.fields {
        let f = &c.field;
        let list = f.tag == Tag::Select;
        let values: Vec<String> = match c.kind {
            Kind::Name => vec![a.name.clone()],
            Kind::GivenName => vec![given.clone()],
            Kind::FamilyName => vec![family.clone()],
            Kind::Email => vec![a.email.clone()],
            Kind::Tel | Kind::TelNational | Kind::TelCountryCode => {
                format_phone(&a.phone, c.kind, f).into_iter().collect()
            }
            Kind::Street if has_number_field && !number.is_empty() => vec![street_name.clone()],
            Kind::Street | Kind::StreetName => vec![a.street.clone()],
            Kind::HouseNumber => vec![number.clone()],
            Kind::City => vec![a.city.clone()],
            Kind::Zip => vec![a.zip.clone()],
            Kind::Country | Kind::CountryName => country_values(&a.country, c.kind, list),
            Kind::Line2 | Kind::Region | Kind::Organization => Vec::new(),
            _ => Vec::new(),
        };
        let values: Vec<String> = values.into_iter().filter(|v| !v.trim().is_empty()).collect();
        if !values.is_empty() {
            out.push((f.index, values));
        }
    }
    out
}

/// The values of a card for the fields of `group`. The security code is only included if the
/// card has one stored (the vault never asks for it) and `with_code` is set.
pub fn card_values(c: &Card, group: &Group, with_code: bool) -> Fill {
    let expiry = parse_expiry(&c.expiry);
    let mut out: Fill = Vec::new();
    for field in &group.fields {
        let f = &field.field;
        let values: Vec<String> = match field.kind {
            Kind::CardName => vec![c.cardholder.clone()],
            Kind::CardNumber => vec![card_number_value(&c.number, f)],
            Kind::CardExp => match (expiry, f.tag) {
                (Some((m, y)), Tag::Select) => {
                    vec![
                        format!("{m:02}/{:02}", y % 100),
                        format!("{m:02}/{y}"),
                        format!("{m:02} / {:02}", y % 100),
                    ]
                }
                (Some((m, y)), _) => vec![format_expiry(m, y, f)],
                _ => Vec::new(),
            },
            Kind::CardExpMonth => expiry.map(|(m, _)| month_values(m, f)).unwrap_or_default(),
            Kind::CardExpYear => expiry.map(|(_, y)| year_values(y, f)).unwrap_or_default(),
            Kind::CardCsc if with_code && !c.cvc.trim().is_empty() => vec![c.cvc.trim().to_owned()],
            Kind::CardType => brand(&c.number).map(brand_values).unwrap_or_default(),
            _ => Vec::new(),
        };
        let values: Vec<String> = values.into_iter().filter(|v| !v.trim().is_empty()).collect();
        if !values.is_empty() {
            out.push((f.index, values));
        }
    }
    out
}

/// The text of the focused field's kind in an address, for matching what the user typed.
pub fn address_value_of(a: &Address, kind: Kind) -> String {
    let (given, family) = split_name(&a.name);
    match kind {
        Kind::Name => a.name.clone(),
        Kind::GivenName => given,
        Kind::FamilyName => family,
        Kind::Email => a.email.clone(),
        Kind::Tel | Kind::TelNational | Kind::TelCountryCode => a.phone.clone(),
        Kind::Street | Kind::StreetName => a.street.clone(),
        Kind::HouseNumber => split_street(&a.street).1,
        Kind::City => a.city.clone(),
        Kind::Zip => a.zip.clone(),
        Kind::Country | Kind::CountryName => a.country.clone(),
        _ => String::new(),
    }
}

/// Orders addresses for a field: with something typed, those whose value for that field starts
/// with it come first, then those that contain it; without, all stay in the given order.
/// Returns the indices into `addresses` (non-matching ones dropped when something was typed).
pub fn rank_addresses(addresses: &[&Address], kind: Kind, typed: &str) -> Vec<usize> {
    let typed = fold(typed);
    if typed.is_empty() || matches!(kind, Kind::Country | Kind::CountryName | Kind::Region) {
        return (0..addresses.len()).collect();
    }
    let mut scored: Vec<(u8, usize)> = addresses
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let value = fold(&address_value_of(a, kind));
            if value.starts_with(&typed) {
                Some((0, i))
            } else if value.split(' ').any(|w| w.starts_with(&typed)) {
                Some((1, i))
            } else if value.contains(&typed) && typed.len() >= 3 {
                Some((2, i))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by_key(|(score, i)| (*score, *i));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// Orders cards for a field: a card holder's name filters by what was typed, the other fields
/// show all cards in the given order.
pub fn rank_cards(cards: &[&Card], kind: Kind, typed: &str) -> Vec<usize> {
    let typed = fold(typed);
    if typed.is_empty() || kind != Kind::CardName {
        return (0..cards.len()).collect();
    }
    cards
        .iter()
        .enumerate()
        .filter(|(_, c)| fold(&c.cardholder).starts_with(&typed))
        .map(|(i, _)| i)
        .collect()
}

/// "•••• 4242 · 12/30" style second line of a card suggestion (never the whole number).
pub fn card_subtitle(c: &Card) -> String {
    let digits: String = c.number.chars().filter(char::is_ascii_digit).collect();
    let last = &digits[digits.len().saturating_sub(4)..];
    let mut parts = Vec::new();
    if !last.is_empty() {
        parts.push(format!("•••• {last}"));
    }
    if let Some((m, y)) = parse_expiry(&c.expiry) {
        parts.push(format!("{m:02}/{:02}", y % 100));
    }
    parts.join(" · ")
}

/// The first line of a card suggestion: its name, else its brand, else the holder.
pub fn card_title(c: &Card) -> String {
    let label = c.label.trim();
    if !label.is_empty() {
        return label.to_owned();
    }
    match brand(&c.number) {
        Some(b) => b.to_owned(),
        None if !c.cardholder.trim().is_empty() => c.cardholder.trim().to_owned(),
        None => axion_i18n::tr("Card").to_owned(),
    }
}

/// The first line of an address suggestion: the name (else the street).
pub fn address_title(a: &Address) -> String {
    let name = a.name.trim();
    if name.is_empty() { a.street.trim().to_owned() } else { name.to_owned() }
}

/// The second line of an address suggestion: street and city.
pub fn address_subtitle(a: &Address) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if !a.name.trim().is_empty() && !a.street.trim().is_empty() {
        parts.push(a.street.trim());
    }
    if !a.city.trim().is_empty() {
        parts.push(a.city.trim());
    }
    parts.join(", ")
}

// --- The rules -----------------------------------------------------------------------------

/// The settings that decide whether something may be filled.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    pub addresses: bool,
    pub cards: bool,
    pub allow_insecure: bool,
    pub sites_off: Vec<String>,
}

/// Why nothing is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The toggle for this category is off.
    Disabled,
    /// AutoFill is off for this site.
    SiteOff,
    /// A page that is not HTTPS (cards; addresses too, unless allowed).
    Insecure,
    /// The vault is locked.
    Locked,
    /// The field is in a frame of another origin.
    ForeignFrame,
}

/// The page's host without port, lower case.
fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok()?.host_str().map(|h| h.trim_start_matches("www.").to_ascii_lowercase())
}

/// Whether `url` is a page whose forms may be filled: HTTPS, or a local address (localhost,
/// 127.0.0.1, ::1, `*.localhost`) which is as good as secure.
pub fn secure_page(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    match u.scheme() {
        "https" => true,
        "http" => match u.host() {
            Some(url::Host::Domain(d)) => {
                let d = d.to_ascii_lowercase();
                d == "localhost" || d.ends_with(".localhost")
            }
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        },
        _ => false,
    }
}

/// The origin (scheme, host, port) of `url`.
pub fn origin_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| u.origin().ascii_serialization())
}

/// Whether a field in the frame at `frame_origin` may be filled on the page `top_url`: only a
/// frame of the page's own origin, or one the user listed.
pub fn frame_may_fill(top_url: &str, frame_origin: &str, allowed: &[String]) -> bool {
    let Some(top) = origin_of(top_url) else { return false };
    let frame = frame_origin.trim_end_matches('/');
    !frame.is_empty() && (frame == top || allowed.iter().any(|a| a.trim_end_matches('/') == frame))
}

/// Whether AutoFill of `category` is allowed on `page_url` right now.
pub fn check(
    policy: &Policy,
    page_url: &str,
    category: Category,
    vault_unlocked: bool,
) -> Result<(), Refusal> {
    let on = match category {
        Category::Address => policy.addresses,
        Category::Card => policy.cards,
    };
    if !on {
        return Err(Refusal::Disabled);
    }
    if let Some(host) = host_of(page_url)
        && policy.sites_off.iter().any(|s| {
            let s = s.trim().trim_start_matches("www.").to_ascii_lowercase();
            !s.is_empty() && (host == s || host.ends_with(&format!(".{s}")))
        })
    {
        return Err(Refusal::SiteOff);
    }
    if !secure_page(page_url) && !(policy.allow_insecure && category == Category::Address) {
        return Err(Refusal::Insecure);
    }
    if !vault_unlocked {
        return Err(Refusal::Locked);
    }
    Ok(())
}

/// Whether using the card needs the account password right now: the settings ask for it every
/// time and the group has a field with a secret.
pub fn needs_verification(each_time: bool, group: &Group) -> bool {
    each_time && group.category == Category::Card && group.has_secrets()
}

// --- Page reports --------------------------------------------------------------------------

/// What the page reported.
pub enum Event {
    /// The page's fields (after a change).
    Scan { fields: Vec<Field>, frames: u32 },
    /// The user is in field `index` (`why`: focus, input, click). `rect` is the field's box in
    /// CSS px of the page's viewport; `typed` what is typed (never for card secrets).
    Field { index: usize, rect: [f32; 4], typed: Option<String>, empty: bool },
    /// The user left the fields or the page scrolled.
    Dismiss,
    /// The user is in a card frame of another origin.
    Frame { rect: [f32; 4], origin: String },
    /// A form was submitted with these values.
    Submit { seq: u32, fields: Vec<Field> },
    /// The submitted form `seq` is gone from the page (or not).
    After { seq: u32, gone: bool },
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Event::Scan { .. } => "Scan",
            Event::Field { .. } => "Field",
            Event::Dismiss => "Dismiss",
            Event::Frame { .. } => "Frame",
            Event::Submit { .. } => "Submit",
            Event::After { .. } => "After",
        })
    }
}

#[derive(Deserialize)]
struct Wire {
    e: String,
    #[serde(default)]
    n: String,
    #[serde(default)]
    i: usize,
    #[serde(default)]
    s: u32,
    #[serde(default)]
    r: Vec<f32>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    em: bool,
    #[serde(default)]
    gone: bool,
    #[serde(default)]
    frames: u32,
    #[serde(default)]
    o: String,
    #[serde(default)]
    fields: Vec<WireField>,
}

#[derive(Deserialize)]
struct WireField {
    i: usize,
    #[serde(default)]
    g: i32,
    #[serde(default)]
    k: String,
    #[serde(default)]
    t: String,
    #[serde(default)]
    n: String,
    #[serde(default)]
    d: String,
    #[serde(default)]
    l: String,
    #[serde(default)]
    p: String,
    #[serde(default)]
    a: String,
    #[serde(default)]
    im: String,
    #[serde(default)]
    m: Option<u32>,
    #[serde(default)]
    c: usize,
    #[serde(default)]
    o: Vec<String>,
    #[serde(default)]
    v: String,
    #[serde(default)]
    x: String,
}

impl WireField {
    fn into_field(self) -> Field {
        Field {
            index: self.i,
            tag: match self.k.as_str() {
                "select" => Tag::Select,
                "textarea" => Tag::Textarea,
                _ => Tag::Input,
            },
            input_type: self.t,
            name: self.n,
            id: self.d,
            label: self.l,
            placeholder: self.p,
            autocomplete: self.a,
            inputmode: self.im,
            max_length: self.m,
            group: self.g,
            option_count: self.c,
            options: self.o,
            value: Zeroizing::new(self.v),
            value_text: Zeroizing::new(self.x),
        }
    }
}

/// Parses a report (`None` for other messages, malformed ones and ones with the wrong nonce).
pub fn parse(console_message: &str, nonce: &str) -> Option<Event> {
    let json = Zeroizing::new(console_message.strip_prefix(PREFIX)?.to_owned());
    let wire: Wire = serde_json::from_str(&json).ok()?;
    let nonce: String = nonce.chars().filter(char::is_ascii_alphanumeric).collect();
    if wire.n != nonce {
        return None;
    }
    let rect = |r: &[f32]| -> Option<[f32; 4]> {
        match r {
            [x, y, w, h] if [x, y, w, h].iter().all(|v| v.is_finite()) => {
                Some([*x, *y, w.max(0.0), h.max(0.0)])
            }
            _ => None,
        }
    };
    let fields = |list: Vec<WireField>| -> Vec<Field> {
        list.into_iter().take(300).map(WireField::into_field).collect()
    };
    match wire.e.as_str() {
        "scan" => Some(Event::Scan { fields: fields(wire.fields), frames: wire.frames }),
        "field" => Some(Event::Field {
            index: wire.i,
            rect: rect(&wire.r)?,
            typed: wire.q.map(Zeroizing::new).map(|q| q.chars().take(40).collect()),
            empty: wire.em,
        }),
        "dismiss" => Some(Event::Dismiss),
        "frame" => Some(Event::Frame { rect: rect(&wire.r)?, origin: wire.o }),
        "submit" => Some(Event::Submit { seq: wire.s, fields: fields(wire.fields) }),
        "after" => Some(Event::After { seq: wire.s, gone: wire.gone }),
        _ => None,
    }
}

/// The script that puts `values` into the page: `nonce` is the run's secret, `highlight_ms` how
/// long the filled fields are tinted (0: not at all). The script holds secrets: the caller
/// hands it to the engine and drops it (zeroized) at once.
pub fn fill_script(nonce: &str, values: &Fill, highlight_ms: u32) -> Option<Zeroizing<String>> {
    let nonce: String = nonce.chars().filter(char::is_ascii_alphanumeric).collect();
    let items = Zeroizing::new(serde_json::to_string(values).ok()?);
    // `</script` cannot matter in a script run by the engine, but U+2028/9 are line ends in old
    // engines: JSON keeps them literal.
    let items = Zeroizing::new(items.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029"));
    Some(Zeroizing::new(format!(
        "window.__axionFF&&window.__axionFF.fill('{nonce}',{},{highlight_ms});",
        *items
    )))
}

// --- Saving --------------------------------------------------------------------------------

/// An address the user entered in a form.
#[derive(Clone, PartialEq, Eq)]
pub struct AddressCandidate(pub Address);

/// A card the user entered in a form: never with the security code.
#[derive(Clone, PartialEq, Eq)]
pub struct CardCandidate(pub Card);

impl std::fmt::Debug for AddressCandidate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AddressCandidate")
    }
}
impl std::fmt::Debug for CardCandidate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CardCandidate")
    }
}

/// What a submitted form holds worth saving.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Candidates {
    pub address: Option<AddressCandidate>,
    pub card: Option<CardCandidate>,
}

fn value_of(g: &Group, kind: Kind) -> String {
    g.fields
        .iter()
        .find(|f| f.kind == kind)
        .map(|f| {
            let text = if f.field.tag == Tag::Select && !f.field.value_text.trim().is_empty() {
                &f.field.value_text
            } else {
                &f.field.value
            };
            text.trim().to_owned()
        })
        .unwrap_or_default()
}

/// The address a group holds, if it is a whole one (street plus city or postcode).
fn address_of(g: &Group) -> Option<Address> {
    let mut name = value_of(g, Kind::Name);
    if name.is_empty() {
        name = [value_of(g, Kind::GivenName), value_of(g, Kind::FamilyName)]
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
    }
    let mut street = value_of(g, Kind::Street);
    let number = value_of(g, Kind::HouseNumber);
    if !number.is_empty() && !street.is_empty() {
        // The country decides the order: "12 Main Street" or "Hauptstraße 12".
        let number_first = country(&value_of(g, Kind::Country))
            .or_else(|| country(&value_of(g, Kind::CountryName)))
            .is_some_and(|c| matches!(c.0, "US" | "CA" | "GB" | "IE" | "AU" | "NZ"));
        street = if number_first { format!("{number} {street}") } else { format!("{street} {number}") };
    }
    let a = Address {
        name,
        street,
        city: value_of(g, Kind::City),
        zip: value_of(g, Kind::Zip),
        country: {
            let c = value_of(g, Kind::Country);
            if c.is_empty() { value_of(g, Kind::CountryName) } else { c }
        },
        email: value_of(g, Kind::Email),
        phone: value_of(g, Kind::Tel),
    };
    (!a.street.is_empty() && (!a.city.is_empty() || !a.zip.is_empty())).then_some(a)
}

/// The card a group holds: a plausible number, an expiry, the holder; never the code.
fn card_of(g: &Group) -> Option<Card> {
    let number = value_of(g, Kind::CardNumber);
    if !plausible_card_number(&number) {
        return None;
    }
    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
    let expiry = match parse_expiry(&value_of(g, Kind::CardExp)) {
        Some(e) => Some(e),
        None => {
            let (m, y) = (value_of(g, Kind::CardExpMonth), value_of(g, Kind::CardExpYear));
            parse_expiry(&format!("{m}/{y}"))
        }
    };
    let (month, year) = expiry?;
    Some(Card {
        label: String::new(),
        cardholder: value_of(g, Kind::CardName),
        number: digits,
        expiry: format!("{month:02}/{:02}", year % 100),
        cvc: String::new(),
    })
}

/// What to offer to save from a submitted form's fields.
pub fn candidates(fields: &[Field]) -> Candidates {
    let groups = groups(fields);
    let address = groups
        .iter()
        .filter(|g| g.category == Category::Address)
        // A billing address is the one that goes with a card; shipping comes next.
        .filter_map(|g| address_of(g).map(|a| (g.section == Section::Shipping, a)))
        .min_by_key(|(shipping, _)| !shipping)
        .map(|(_, a)| AddressCandidate(a));
    let card = groups.iter().filter(|g| g.category == Category::Card).find_map(card_of).map(CardCandidate);
    Candidates { address, card }
}

/// How a submitted entry relates to the saved ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Existing {
    /// Nothing like it is saved.
    New,
    /// Saved already, nothing new in it.
    Same,
    /// The saved entry with this id is the same person's or card but differs.
    Update(String),
}

fn same(a: &str, b: &str) -> bool {
    fold(a) == fold(b)
}

/// Whether `new` says nothing `old` doesn't: every non-empty field of it is `old`'s.
fn covered(old: &Address, new: &Address) -> bool {
    [
        (&old.name, &new.name),
        (&old.street, &new.street),
        (&old.city, &new.city),
        (&old.zip, &new.zip),
        (&old.country, &new.country),
        (&old.email, &new.email),
    ]
    .iter()
    .all(|(o, n)| n.trim().is_empty() || same(o, n))
        && (new.phone.trim().is_empty()
            || old.phone.chars().filter(char::is_ascii_digit).collect::<String>()
                == new.phone.chars().filter(char::is_ascii_digit).collect::<String>())
}

/// Matches a submitted address with the saved ones `(id, address)`: the same street and postcode
/// (or the same name and postcode) is the same address, changed or not.
pub fn match_address(saved: &[(String, &Address)], new: &Address) -> Existing {
    for (id, old) in saved {
        if covered(old, new) {
            return Existing::Same;
        }
        let zip = same(&old.zip, &new.zip) || new.zip.trim().is_empty() || old.zip.trim().is_empty();
        let street = !new.street.trim().is_empty() && same(&old.street, &new.street);
        let person = !new.name.trim().is_empty() && same(&old.name, &new.name);
        if zip && (street || (person && same(&old.city, &new.city))) {
            return Existing::Update(id.clone());
        }
    }
    Existing::New
}

/// Matches a submitted card with the saved ones by its number.
pub fn match_card(saved: &[(String, &Card)], new: &Card) -> Existing {
    let digits = |c: &Card| c.number.chars().filter(char::is_ascii_digit).collect::<String>();
    let wanted = digits(new);
    for (id, old) in saved {
        if digits(old) == wanted {
            let holder = new.cardholder.trim().is_empty() || same(&old.cardholder, &new.cardholder);
            let expiry = parse_expiry(&old.expiry) == parse_expiry(&new.expiry);
            return if holder && expiry { Existing::Same } else { Existing::Update(id.clone()) };
        }
    }
    Existing::New
}

#[cfg(test)]
mod tests;
