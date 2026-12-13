use super::*;

// --- Fixtures: HTML snippets of typical checkouts, read into the fields the page script would
// report (attributes, the label of `for=`, the form the field is in).

fn attrs(tag: &str) -> Vec<(String, String)> {
    let re = Regex::new(r#"([\w-]+)\s*=\s*"([^"]*)""#).unwrap();
    re.captures_iter(tag).map(|c| (c[1].to_owned(), c[2].to_owned())).collect()
}

fn fields_from_html(html: &str) -> Vec<Field> {
    let tag_re = Regex::new(r"(?is)<(input|select|textarea)\b([^>]*)>").unwrap();
    let label_re = Regex::new(r#"(?is)<label[^>]*for="([^"]*)"[^>]*>(.*?)</label>"#).unwrap();
    let labels: Vec<(String, String)> =
        label_re.captures_iter(html).map(|c| (c[1].to_owned(), c[2].trim().to_owned())).collect();
    let mut out = Vec::new();
    for c in tag_re.captures_iter(html) {
        let whole = c.get(0).unwrap();
        let at = whole.start();
        // The form: how many `<form` opened before, minus the closed ones.
        let opened = html[..at].matches("<form").count() as i32;
        let closed = html[..at].matches("</form>").count() as i32;
        let form = if opened > closed { opened - 1 } else { -1 };
        let a = attrs(&c[2]);
        let get = |k: &str| a.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let id = get("id");
        let tag = match &c[1].to_lowercase()[..] {
            "select" => Tag::Select,
            "textarea" => Tag::Textarea,
            _ => Tag::Input,
        };
        let mut f = Field::input(out.len(), &get("name"));
        f.tag = tag;
        f.input_type = match tag {
            Tag::Select => "select".into(),
            Tag::Textarea => "textarea".into(),
            Tag::Input => {
                if get("type").is_empty() {
                    "text".into()
                } else {
                    get("type")
                }
            }
        };
        f.id = id.clone();
        f.placeholder = get("placeholder");
        f.autocomplete = get("autocomplete");
        f.inputmode = get("inputmode");
        f.max_length = get("maxlength").parse().ok();
        f.label = labels
            .iter()
            .find(|(l, _)| *l == id && !id.is_empty())
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        f.group = form;
        if tag == Tag::Select {
            let rest = &html[whole.end()..];
            let body = &rest[..rest.find("</select>").unwrap_or(rest.len())];
            f.option_count = body.matches("<option").count();
        }
        out.push(f);
    }
    out
}

fn kinds(html: &str) -> Vec<(String, Kind, Section)> {
    let fields = fields_from_html(html);
    fields.iter().filter_map(classify).map(|c| (c.field.name.clone(), c.kind, c.section)).collect()
}

const SHOPIFY: &str = r#"
<form id="checkout">
  <input type="email" name="checkout[email]" id="checkout_email" autocomplete="shipping email">
  <label for="f1">First name</label><input name="checkout[shipping_address][first_name]" id="f1" autocomplete="shipping given-name">
  <label for="f2">Last name</label><input name="checkout[shipping_address][last_name]" id="f2" autocomplete="shipping family-name">
  <label for="f3">Address</label><input name="checkout[shipping_address][address1]" id="f3" autocomplete="shipping address-line1">
  <label for="f4">Apartment, suite, etc. (optional)</label><input name="checkout[shipping_address][address2]" id="f4" autocomplete="shipping address-line2">
  <label for="f5">City</label><input name="checkout[shipping_address][city]" id="f5" autocomplete="shipping address-level2">
  <label for="f6">Country/Region</label><select name="checkout[shipping_address][country]" id="f6" autocomplete="shipping country"><option>Germany</option><option>France</option></select>
  <label for="f7">Postal code</label><input name="checkout[shipping_address][zip]" id="f7" autocomplete="shipping postal-code">
  <label for="f8">Phone</label><input type="tel" name="checkout[shipping_address][phone]" id="f8" autocomplete="shipping tel">
  <input name="checkout[billing_address][first_name]" autocomplete="billing given-name">
  <input name="checkout[billing_address][last_name]" autocomplete="billing family-name">
  <input name="checkout[billing_address][address1]" autocomplete="billing address-line1">
  <input name="checkout[billing_address][city]" autocomplete="billing address-level2">
  <input name="checkout[billing_address][zip]" autocomplete="billing postal-code">
</form>"#;

const GERMAN: &str = r#"
<form>
  <label for="a">Vorname</label><input name="vn" id="a">
  <label for="b">Nachname</label><input name="nn" id="b">
  <label for="c">Straße und Hausnummer</label><input name="s" id="c">
  <label for="d">PLZ</label><input name="p" id="d" maxlength="5">
  <label for="e">Ort</label><input name="o" id="e">
  <label for="f">Land</label><select name="l" id="f"><option>Deutschland</option><option>Österreich</option></select>
  <label for="g">E-Mail-Adresse</label><input type="email" name="m" id="g">
  <label for="h">Telefon</label><input type="tel" name="t" id="h">
  <label for="i">Adresszusatz</label><input name="z" id="i">
</form>"#;

const GERMAN_SPLIT_STREET: &str = r#"
<form>
  <input name="strasse" placeholder="Straße">
  <input name="hausnummer" placeholder="Hausnummer">
  <input name="plz" placeholder="PLZ">
  <input name="ort" placeholder="Ort">
</form>"#;

const STRIPE_STYLE: &str = r#"
<form>
  <input name="cardnumber" placeholder="1234 1234 1234 1234" inputmode="numeric">
  <input name="exp-date" placeholder="MM / YY">
  <input name="cvc" placeholder="CVC" inputmode="numeric">
  <input name="postal" placeholder="12345">
</form>"#;

const CARD_SPLIT: &str = r#"
<form>
  <label for="n">Name on card</label><input id="n" name="holder">
  <label for="c">Card number</label><input id="c" name="number">
  <label for="m">Expiration month</label><select id="m" name="exp_m"><option>01</option><option>02</option><option>03</option><option>04</option><option>05</option><option>06</option><option>07</option><option>08</option><option>09</option><option>10</option><option>11</option><option>12</option></select>
  <label for="y">Expiration year</label><select id="y" name="exp_y"><option>2026</option><option>2027</option><option>2030</option></select>
  <label for="s">Security code</label><input id="s" name="cvv" maxlength="4">
</form>"#;

fn kind_of(list: &[(String, Kind, Section)], name: &str) -> Kind {
    list.iter().find(|(n, _, _)| n == name).unwrap_or_else(|| panic!("{name} not classified: {list:?}")).1
}

#[test]
fn autocomplete_tokens_win() {
    let cases = [
        ("name", Kind::Name),
        ("given-name", Kind::GivenName),
        ("family-name", Kind::FamilyName),
        ("email", Kind::Email),
        ("tel", Kind::Tel),
        ("tel-national", Kind::TelNational),
        ("street-address", Kind::Street),
        ("address-line1", Kind::Street),
        ("address-line2", Kind::Line2),
        ("address-level1", Kind::Region),
        ("address-level2", Kind::City),
        ("postal-code", Kind::Zip),
        ("country", Kind::Country),
        ("country-name", Kind::CountryName),
        ("organization", Kind::Organization),
        ("cc-name", Kind::CardName),
        ("cc-number", Kind::CardNumber),
        ("cc-exp", Kind::CardExp),
        ("cc-exp-month", Kind::CardExpMonth),
        ("cc-exp-year", Kind::CardExpYear),
        ("cc-csc", Kind::CardCsc),
    ];
    for (token, kind) in cases {
        // A name that points elsewhere does not matter.
        let mut f = Field::input(0, "xyz123");
        f.autocomplete = token.to_owned();
        let c = classify(&f).unwrap_or_else(|| panic!("{token}"));
        assert_eq!((c.kind, c.explicit), (kind, true), "{token}");
    }
    let mut f = Field::input(0, "x");
    f.autocomplete = "section-blue billing street-address".into();
    let c = classify(&f).unwrap();
    assert_eq!((c.kind, c.section), (Kind::Street, Section::Billing));
}

#[test]
fn passwords_and_other_secrets_are_never_fields() {
    let mut f = Field::input(0, "card_number");
    f.input_type = "password".into();
    assert!(classify(&f).is_none(), "a password-type field is never touched");
    for token in ["current-password", "new-password", "one-time-code", "username"] {
        let mut f = Field::input(0, "name");
        f.autocomplete = token.into();
        assert!(classify(&f).is_none(), "{token}");
    }
    for name in ["username", "login_name", "search", "coupon_code", "promo-code", "captcha"] {
        assert!(classify(&Field::input(0, name)).is_none(), "{name}");
    }
    let mut hidden = Field::input(0, "email");
    hidden.input_type = "hidden".into();
    assert!(classify(&hidden).is_none());
}

#[test]
fn a_shopify_checkout_has_a_shipping_and_a_billing_group() {
    let fields = fields_from_html(SHOPIFY);
    let groups = groups(&fields);
    let shipping: Vec<_> = groups.iter().filter(|g| g.section == Section::Shipping).collect();
    let billing: Vec<_> = groups.iter().filter(|g| g.section == Section::Billing).collect();
    assert_eq!((shipping.len(), billing.len()), (1, 1), "{groups:?}");
    let shipping = shipping[0];
    for k in [
        Kind::Email,
        Kind::GivenName,
        Kind::FamilyName,
        Kind::Street,
        Kind::Line2,
        Kind::City,
        Kind::Country,
        Kind::Zip,
        Kind::Tel,
    ] {
        assert!(shipping.has(k), "shipping lacks {k:?}");
    }
    assert!(billing[0].has(Kind::GivenName) && billing[0].has(Kind::Zip) && !billing[0].has(Kind::Email));
    assert!(shipping.fields.iter().all(|f| f.field.group == 0));
}

#[test]
fn a_german_form_is_read_by_its_labels() {
    let k = kinds(GERMAN);
    assert_eq!(kind_of(&k, "vn"), Kind::GivenName);
    assert_eq!(kind_of(&k, "nn"), Kind::FamilyName);
    assert_eq!(kind_of(&k, "s"), Kind::Street, "\"Straße und Hausnummer\" is one field");
    assert_eq!(kind_of(&k, "p"), Kind::Zip);
    assert_eq!(kind_of(&k, "o"), Kind::City);
    // "fullname" is a whole name, not a last name that ends in "lname".
    let mut full = Field::input(0, "fullname");
    full.label = "Vollständiger Name".into();
    assert_eq!(classify(&full).map(|c| c.kind), Some(Kind::Name));
    for (name, kind) in
        [("fname", Kind::GivenName), ("lname", Kind::FamilyName), ("billing_fname", Kind::GivenName)]
    {
        assert_eq!(classify(&Field::input(0, name)).map(|c| c.kind), Some(kind), "{name}");
    }
    assert_eq!(kind_of(&k, "l"), Kind::Country);
    assert_eq!(kind_of(&k, "m"), Kind::Email);
    assert_eq!(kind_of(&k, "t"), Kind::Tel);
    assert_eq!(kind_of(&k, "z"), Kind::Line2);
    let split = kinds(GERMAN_SPLIT_STREET);
    assert_eq!(kind_of(&split, "strasse"), Kind::Street);
    assert_eq!(kind_of(&split, "hausnummer"), Kind::HouseNumber);
    assert_eq!(kind_of(&split, "plz"), Kind::Zip);
    assert_eq!(kind_of(&split, "ort"), Kind::City);
}

#[test]
fn stripe_style_and_split_card_fields() {
    let k = kinds(STRIPE_STYLE);
    assert_eq!(kind_of(&k, "cardnumber"), Kind::CardNumber);
    assert_eq!(kind_of(&k, "exp-date"), Kind::CardExp);
    assert_eq!(kind_of(&k, "cvc"), Kind::CardCsc);
    assert_eq!(kind_of(&k, "postal"), Kind::Zip);
    // A German label and an "MM / YY" placeholder: one expiry field, not a month field.
    let mut exp = Field::input(0, "exp-date");
    exp.label = "Ablaufdatum".into();
    exp.placeholder = "MM / YY".into();
    assert_eq!(classify(&exp).map(|c| c.kind), Some(Kind::CardExp));
    exp.placeholder = "MM".into();
    exp.name = "exp-month".into();
    assert_eq!(classify(&exp).map(|c| c.kind), Some(Kind::CardExpMonth));
    let split = kinds(CARD_SPLIT);
    assert_eq!(kind_of(&split, "holder"), Kind::CardName);
    assert_eq!(kind_of(&split, "number"), Kind::CardNumber);
    assert_eq!(kind_of(&split, "exp_m"), Kind::CardExpMonth);
    assert_eq!(kind_of(&split, "exp_y"), Kind::CardExpYear);
    assert_eq!(kind_of(&split, "cvv"), Kind::CardCsc);
    let g = groups(&fields_from_html(CARD_SPLIT));
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].category, Category::Card);
    assert!(g[0].has_secrets());
}

#[test]
fn a_section_guessed_from_one_label_does_not_split_a_form() {
    let html = r#"<form><label for="z">Postleitzahl (Rechnungsadresse)</label><input id="z" name="zip">
        <label for="c">Stadt</label><input id="c" name="stadt"></form>"#;
    let g = groups(&fields_from_html(html));
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0].fields.len(), 2);
    // Two real sections stay two.
    let g = groups(&fields_from_html(SHOPIFY));
    assert_eq!(g.len(), 2);
}

#[test]
fn a_birthday_select_and_a_lone_email_are_not_card_or_address_forms() {
    let html = r#"<form><select name="month"><option>1</option><option>2</option><option>3</option><option>4</option><option>5</option><option>6</option><option>7</option><option>8</option><option>9</option><option>10</option><option>11</option><option>12</option></select>
        <input name="email" type="email"></form>"#;
    assert!(groups(&fields_from_html(html)).is_empty());
    // An unnamed month and year list in a card form is its expiry.
    let html = r#"<form><input name="cardnumber"><select name="a"><option>1</option><option>2</option><option>3</option><option>4</option><option>5</option><option>6</option><option>7</option><option>8</option><option>9</option><option>10</option><option>11</option><option>12</option></select>
        <select name="year"><option>2027</option><option>2028</option></select></form>"#;
    let g = groups(&fields_from_html(html));
    assert!(g[0].has(Kind::CardExpMonth) && g[0].has(Kind::CardExpYear), "{g:?}");
}

#[test]
fn names_and_streets_split() {
    assert_eq!(split_name("Test User"), ("Test".into(), "User".into()));
    assert_eq!(split_name("Max von Muster"), ("Max".into(), "von Muster".into()));
    assert_eq!(split_name("Anna Maria Beispiel"), ("Anna Maria".into(), "Beispiel".into()));
    assert_eq!(split_name("Cher"), ("Cher".into(), String::new()));
    assert_eq!(split_street("Musterweg 12a"), ("Musterweg".into(), "12a".into()));
    assert_eq!(split_street("Hauptstraße 5-7"), ("Hauptstraße".into(), "5-7".into()));
    assert_eq!(split_street("1 Example Street"), ("Example Street".into(), "1".into()));
    assert_eq!(split_street("Am Markt"), ("Am Markt".into(), String::new()));
}

fn sample_address() -> Address {
    Address {
        name: "Test User".into(),
        street: "Musterweg 12a".into(),
        city: "Testhausen".into(),
        zip: "12345".into(),
        country: "Deutschland".into(),
        email: "test.user@example.com".into(),
        phone: "+49 30 1234567".into(),
    }
}

fn values_of(fill: &Fill, index: usize) -> Vec<String> {
    fill.iter().find(|(i, _)| *i == index).map(|(_, v)| v.clone()).unwrap_or_default()
}

#[test]
fn an_address_is_filled_into_a_german_form() {
    let fields = fields_from_html(GERMAN);
    let g = &groups(&fields)[0];
    let fill = address_values(&sample_address(), g);
    assert_eq!(values_of(&fill, 0), ["Test"]);
    assert_eq!(values_of(&fill, 1), ["User"]);
    assert_eq!(values_of(&fill, 2), ["Musterweg 12a"], "street and number in one field");
    assert_eq!(values_of(&fill, 3), ["12345"]);
    assert_eq!(values_of(&fill, 4), ["Testhausen"]);
    // A list of countries gets every spelling to match against.
    let country = values_of(&fill, 5);
    assert!(
        country.contains(&"Deutschland".into())
            && country.contains(&"Germany".into())
            && country.contains(&"DE".into())
    );
    assert_eq!(values_of(&fill, 6), ["test.user@example.com"]);
    assert_eq!(values_of(&fill, 7), ["+49 30 1234567"]);
    assert!(values_of(&fill, 8).is_empty(), "no second address line is saved");
    // A separate house number field takes the number.
    let split = fields_from_html(GERMAN_SPLIT_STREET);
    let g = &groups(&split)[0];
    let fill = address_values(&sample_address(), g);
    assert_eq!(values_of(&fill, 0), ["Musterweg"]);
    assert_eq!(values_of(&fill, 1), ["12a"]);
}

#[test]
fn countries_are_found_by_every_spelling() {
    for name in ["Germany", "Deutschland", "DE", "deu", "germany "] {
        assert_eq!(country(name).map(|c| c.0), Some("DE"), "{name}");
    }
    assert_eq!(country("U.S.A.").map(|c| c.0), Some("US"));
    assert_eq!(country("Österreich").map(|c| c.0), Some("AT"));
    assert_eq!(country("Osterreich").map(|c| c.0), Some("AT"));
    assert!(country("Exampleland").is_none());
    assert_eq!(country_values("Germany", Kind::Country, false), ["DE"], "a code field gets the ISO code");
    assert_eq!(country_values("Germany", Kind::CountryName, false), ["Germany"]);
    assert_eq!(country_values("Exampleland", Kind::Country, true), ["Exampleland"]);
}

#[test]
fn phone_numbers_take_the_shape_of_the_field() {
    let field = |max: Option<u32>, ty: &str| {
        let mut f = Field::input(0, "t");
        f.max_length = max;
        f.input_type = ty.into();
        f
    };
    let p = "+49 30 1234567";
    assert_eq!(format_phone(p, Kind::Tel, &field(None, "tel")).as_deref(), Some("+49 30 1234567"));
    assert_eq!(format_phone(p, Kind::Tel, &field(Some(13), "tel")).as_deref(), Some("+49301234567"));
    assert_eq!(format_phone(p, Kind::Tel, &field(Some(11), "tel")).as_deref(), Some("0301234567"));
    assert_eq!(format_phone(p, Kind::Tel, &field(None, "number")).as_deref(), Some("49301234567"));
    assert_eq!(format_phone(p, Kind::TelNational, &field(None, "tel")).as_deref(), Some("0301234567"));
    assert_eq!(format_phone(p, Kind::TelCountryCode, &field(None, "tel")).as_deref(), Some("+49"));
    assert_eq!(
        format_phone("+1 555 0100", Kind::TelNational, &field(None, "tel")).as_deref(),
        Some("5550100")
    );
    assert_eq!(format_phone("", Kind::Tel, &field(None, "tel")), None);
    assert_eq!(dial_code("0049 30 1"), Some(("49", "301".into())));
    assert_eq!(dial_code("030 1234"), None);
    assert_eq!(dial_code("+351 21 000"), Some(("351", "21000".into())));
}

#[test]
fn expiry_is_parsed_and_formatted_for_the_field() {
    for text in ["12/30", "12/2030", "1230", "12-30", "12 / 30", "122030"] {
        assert_eq!(parse_expiry(text), Some((12, 2030)), "{text}");
    }
    for bad in ["", "13/30", "00/30", "12", "1/2/3", "ab"] {
        assert_eq!(parse_expiry(bad), None, "{bad}");
    }
    let field = |placeholder: &str, max: Option<u32>| {
        let mut f = Field::input(0, "exp");
        f.placeholder = placeholder.into();
        f.max_length = max;
        f
    };
    assert_eq!(format_expiry(3, 2030, &field("", None)), "03/30");
    assert_eq!(format_expiry(3, 2030, &field("MM/YY", None)), "03/30");
    assert_eq!(format_expiry(3, 2030, &field("MM / YY", Some(7))), "03 / 30");
    assert_eq!(format_expiry(3, 2030, &field("MM/YYYY", None)), "03/2030");
    assert_eq!(format_expiry(3, 2030, &field("MM-YY", None)), "03-30");
    assert_eq!(format_expiry(3, 2030, &field("MMYY", None)), "0330");
    assert_eq!(format_expiry(3, 2030, &field("", Some(4))), "0330");
    assert_eq!(format_expiry(3, 2030, &field("", Some(7))), "03/2030");
    assert_eq!(format_expiry(3, 2030, &field("", Some(6))), "032030");
}

fn sample_card() -> Card {
    Card {
        label: "Test Visa".into(),
        cardholder: "Test User".into(),
        number: "4242 4242 4242 4242".into(),
        expiry: "07/29".into(),
        cvc: String::new(),
    }
}

#[test]
fn a_card_is_filled_into_split_expiry_fields() {
    let fields = fields_from_html(CARD_SPLIT);
    let g = &groups(&fields)[0];
    let fill = card_values(&sample_card(), g, true);
    assert_eq!(values_of(&fill, 0), ["Test User"]);
    assert_eq!(values_of(&fill, 1), ["4242424242424242"]);
    let month = values_of(&fill, 2);
    assert_eq!((month[0].as_str(), month[1].as_str()), ("07", "7"));
    assert!(month.contains(&"July".into()) && month.contains(&"Juli".into()));
    assert_eq!(values_of(&fill, 3), ["2029", "29"]);
    assert!(values_of(&fill, 4).is_empty(), "no security code is stored: none is filled");
    let mut with_code = sample_card();
    with_code.cvc = "123".into();
    assert_eq!(values_of(&card_values(&with_code, g, true), 4), ["123"]);
    assert!(values_of(&card_values(&with_code, g, false), 4).is_empty(), "the caller can hold it back");
    // One expiry field takes the shape its placeholder asks for.
    let g = &groups(&fields_from_html(STRIPE_STYLE))[0];
    let fill = card_values(&sample_card(), g, false);
    assert_eq!(values_of(&fill, 0), ["4242 4242 4242 4242"], "its placeholder has the groups");
    assert_eq!(values_of(&fill, 1), ["07 / 29"]);
}

#[test]
fn brands_and_numbers() {
    for (n, b) in [
        ("4242424242424242", "Visa"),
        ("5555555555554444", "Mastercard"),
        ("2223003122003222", "Mastercard"),
        ("378282246310005", "American Express"),
        ("6011111111111117", "Discover"),
        ("3530111333300000", "JCB"),
        ("30569309025904", "Diners Club"),
    ] {
        assert_eq!(brand(n), Some(b), "{n}");
        assert!(plausible_card_number(n), "{n}");
    }
    assert!(!plausible_card_number("4242424242424241"), "Luhn");
    assert!(!plausible_card_number("1234"), "too short");
    assert!(!plausible_card_number("4242 4242 4242 42ab"));
    assert_eq!(card_subtitle(&sample_card()), "•••• 4242 · 07/29");
    assert_eq!(card_title(&sample_card()), "Test Visa");
    let anon = Card { number: "4242424242424242".into(), ..Card::default() };
    assert_eq!(card_title(&anon), "Visa");
    assert!(!card_subtitle(&sample_card()).contains("4242 4242"), "never the whole number");
}

#[test]
fn suggestions_are_matched_and_ranked() {
    let a = Address {
        name: "Anna Beispiel".into(),
        street: "Hauptstraße 1".into(),
        city: "Bonn".into(),
        zip: "53111".into(),
        ..Address::default()
    };
    let b = Address {
        name: "Bernd Beispiel".into(),
        street: "Nebenweg 2".into(),
        city: "Berlin".into(),
        zip: "10115".into(),
        ..Address::default()
    };
    let c = Address {
        name: "Clara Zufall".into(),
        street: "Am Beispielplatz 3".into(),
        city: "Köln".into(),
        zip: "50667".into(),
        ..Address::default()
    };
    let all = [&a, &b, &c];
    assert_eq!(rank_addresses(&all, Kind::Name, ""), [0, 1, 2], "nothing typed: all, in the given order");
    assert_eq!(rank_addresses(&all, Kind::Name, "an"), [0]);
    assert_eq!(
        rank_addresses(&all, Kind::Name, "BEI"),
        [0, 1],
        "a word of the value counts, and case does not"
    );
    assert_eq!(rank_addresses(&all, Kind::City, "ber"), [1]);
    assert_eq!(rank_addresses(&all, Kind::City, "koln"), [2], "diacritics do not matter");
    assert_eq!(rank_addresses(&all, Kind::Zip, "5"), [0, 2]);
    assert_eq!(rank_addresses(&all, Kind::Street, "haupt"), [0]);
    assert!(rank_addresses(&all, Kind::Name, "zzz").is_empty());
    assert_eq!(rank_addresses(&all, Kind::Country, "x"), [0, 1, 2], "lists do not filter");
    let c1 = Card { cardholder: "Test User".into(), ..sample_card() };
    let c2 = Card { cardholder: "Other Holder".into(), ..sample_card() };
    assert_eq!(rank_cards(&[&c1, &c2], Kind::CardNumber, "42"), [0, 1], "the number is never matched");
    assert_eq!(rank_cards(&[&c1, &c2], Kind::CardName, "oth"), [1]);
}

fn policy() -> Policy {
    Policy { addresses: true, cards: true, allow_insecure: false, sites_off: vec!["shop.example".into()] }
}

#[test]
fn the_security_rules() {
    let p = policy();
    // Secure pages.
    assert!(secure_page("https://example.com/checkout"));
    for url in ["http://localhost:8080/", "http://127.0.0.1:8765/x", "http://[::1]/", "http://app.localhost/"]
    {
        assert!(secure_page(url), "{url}");
    }
    for url in [
        "http://example.com/",
        "http://192.168.0.2/",
        "ftp://example.com",
        "about:blank",
        "file:///x",
        "https:///",
    ] {
        assert!(!secure_page(url), "{url}");
    }
    assert_eq!(check(&p, "https://example.com/", Category::Card, true), Ok(()));
    // Not HTTPS: refused, cards always, addresses unless the user allowed it.
    assert_eq!(check(&p, "http://example.com/", Category::Card, true), Err(Refusal::Insecure));
    assert_eq!(check(&p, "http://example.com/", Category::Address, true), Err(Refusal::Insecure));
    let lax = Policy { allow_insecure: true, ..policy() };
    assert_eq!(check(&lax, "http://example.com/", Category::Address, true), Ok(()));
    assert_eq!(
        check(&lax, "http://example.com/", Category::Card, true),
        Err(Refusal::Insecure),
        "never cards over HTTP"
    );
    // A locked vault fills nothing.
    assert_eq!(check(&p, "https://example.com/", Category::Card, false), Err(Refusal::Locked));
    assert_eq!(check(&p, "https://example.com/", Category::Address, false), Err(Refusal::Locked));
    // The toggles and the sites list (subdomains and www included).
    let off = Policy { cards: false, ..policy() };
    assert_eq!(check(&off, "https://example.com/", Category::Card, true), Err(Refusal::Disabled));
    assert_eq!(check(&off, "https://example.com/", Category::Address, true), Ok(()));
    assert_eq!(check(&p, "https://shop.example/", Category::Address, true), Err(Refusal::SiteOff));
    assert_eq!(check(&p, "https://www.shop.example/x", Category::Address, true), Err(Refusal::SiteOff));
    assert_eq!(check(&p, "https://pay.shop.example/x", Category::Card, true), Err(Refusal::SiteOff));
    assert_eq!(check(&p, "https://notshop.example/", Category::Address, true), Ok(()));
}

#[test]
fn only_the_pages_own_frames_are_filled() {
    let top = "https://shop.example/checkout";
    assert!(frame_may_fill(top, "https://shop.example", &[]));
    assert!(!frame_may_fill(top, "https://js.stripe.com", &[]), "a payment frame is not the page");
    assert!(!frame_may_fill(top, "http://shop.example", &[]), "scheme counts");
    assert!(!frame_may_fill(top, "https://shop.example:8443", &[]), "port counts");
    assert!(!frame_may_fill(top, "https://pay.shop.example", &[]), "a subdomain is another origin");
    assert!(
        frame_may_fill(top, "https://js.stripe.com", &["https://js.stripe.com".into()]),
        "unless the user listed it"
    );
    assert!(!frame_may_fill(top, "", &[]));
    assert!(!frame_may_fill("about:blank", "https://shop.example", &[]));
}

#[test]
fn only_card_secrets_ask_for_the_password() {
    let cards = groups(&fields_from_html(CARD_SPLIT));
    let addresses = groups(&fields_from_html(GERMAN));
    assert!(needs_verification(true, &cards[0]));
    assert!(!needs_verification(false, &cards[0]), "the setting turns it off");
    assert!(!needs_verification(true, &addresses[0]));
    // A card form without number and code (only name and expiry) holds no secret.
    let html =
        r#"<form><input name="cc-name" autocomplete="cc-name"><input name="e" autocomplete="cc-exp"></form>"#;
    let g = groups(&fields_from_html(html));
    assert!(!needs_verification(true, &g[0]));
}

const NONCE: &str = "abc123";

fn msg(json: &str) -> String {
    format!("{PREFIX}{json}")
}

#[test]
fn reports_are_parsed_and_must_carry_the_nonce() {
    let scan = msg(
        r#"{"e":"scan","n":"abc123","frames":1,"fields":[{"i":0,"g":2,"k":"input","t":"text","n":"zip","l":"PLZ","m":5},{"i":1,"k":"select","t":"select","n":"land","c":3,"o":["A","B"]}]}"#,
    );
    let Some(Event::Scan { fields, frames }) = parse(&scan, NONCE) else { panic!() };
    assert_eq!((fields.len(), frames), (2, 1));
    assert_eq!(
        (fields[0].group, fields[0].max_length, fields[1].tag, fields[1].option_count),
        (2, Some(5), Tag::Select, 3)
    );
    let field = msg(r#"{"e":"field","n":"abc123","i":3,"r":[10,20,200,30],"q":"Te","em":false,"w":"input"}"#);
    let Some(Event::Field { index, rect, typed, empty }) = parse(&field, NONCE) else { panic!() };
    assert_eq!((index, rect, typed.as_deref(), empty), (3, [10.0, 20.0, 200.0, 30.0], Some("Te"), false));
    assert!(matches!(parse(&msg(r#"{"e":"dismiss","n":"abc123"}"#), NONCE), Some(Event::Dismiss)));
    assert!(matches!(
        parse(&msg(r#"{"e":"after","n":"abc123","s":4,"gone":true}"#), NONCE),
        Some(Event::After { seq: 4, gone: true })
    ));
    // Forged: no or wrong nonce, no rect, other prefix, not JSON.
    assert!(parse(&msg(r#"{"e":"field","i":3,"r":[1,2,3,4]}"#), NONCE).is_none());
    assert!(parse(&msg(r#"{"e":"field","n":"nope","i":3,"r":[1,2,3,4]}"#), NONCE).is_none());
    assert!(parse(&msg(r#"{"e":"field","n":"abc123","i":3}"#), NONCE).is_none());
    assert!(parse("\u{1}axion:vault:{}", NONCE).is_none() && !is_message("\u{1}axion:vault:{}"));
    assert!(parse(&msg("nope"), NONCE).is_none());
    assert!(is_message(&field));
    assert!(!format!("{:?}", parse(&field, NONCE).unwrap()).contains("Te"), "debug shows no content");
}

fn submit_fields(list: &[(&str, &str, &str)]) -> Vec<Field> {
    list.iter()
        .enumerate()
        .map(|(i, (name, autocomplete, value))| {
            let mut f = Field::input(i, name);
            f.autocomplete = (*autocomplete).to_owned();
            f.value = Zeroizing::new((*value).to_owned());
            f
        })
        .collect()
}

#[test]
fn a_submitted_address_and_card_become_candidates() {
    let fields = submit_fields(&[
        ("name", "name", "Test User"),
        ("street", "street-address", "Musterweg 12a"),
        ("city", "address-level2", "Testhausen"),
        ("zip", "postal-code", "12345"),
        ("country", "country", "DE"),
        ("email", "email", "test.user@example.com"),
        ("cc", "cc-number", "4242 4242 4242 4242"),
        ("exp", "cc-exp", "07 / 29"),
        ("holder", "cc-name", "Test User"),
        ("cvc", "cc-csc", "123"),
    ]);
    let c = candidates(&fields);
    let a = c.address.unwrap().0;
    assert_eq!(
        (a.name.as_str(), a.street.as_str(), a.city.as_str(), a.zip.as_str()),
        ("Test User", "Musterweg 12a", "Testhausen", "12345")
    );
    assert_eq!(a.country, "DE");
    let card = c.card.unwrap().0;
    assert_eq!(
        (card.number.as_str(), card.expiry.as_str(), card.cardholder.as_str()),
        ("4242424242424242", "07/29", "Test User")
    );
    assert!(card.cvc.is_empty(), "the security code is never taken");
    assert!(!format!("{:?}", candidates(&fields)).contains("4242"), "debug shows no content");
}

#[test]
fn what_is_not_worth_saving_is_not_offered() {
    // A contact form: name and email, no address.
    assert_eq!(
        candidates(&submit_fields(&[("name", "name", "Test User"), ("email", "email", "t@example.com")])),
        Candidates::default()
    );
    // A card number that fails the check, or without an expiry.
    let bad = submit_fields(&[("cc", "cc-number", "4242 4242 4242 4241"), ("exp", "cc-exp", "07/29")]);
    assert!(candidates(&bad).card.is_none());
    let no_expiry =
        submit_fields(&[("cc", "cc-number", "4242 4242 4242 4242"), ("holder", "cc-name", "Test User")]);
    assert!(candidates(&no_expiry).card.is_none());
    // Separate expiry fields work, a house number is joined to the street by the country's habit.
    let split = submit_fields(&[
        ("cc", "cc-number", "5555555555554444"),
        ("m", "cc-exp-month", "3"),
        ("y", "cc-exp-year", "2031"),
        ("street", "address-line1", "Hauptstraße"),
        ("nr", "", "7"),
        ("zip", "postal-code", "10115"),
        ("city", "address-level2", "Berlin"),
    ]);
    let c = candidates(&split);
    assert_eq!(c.card.unwrap().0.expiry, "03/31");
    let mut with_number = split.clone();
    with_number[4].name = "hausnummer".into();
    assert_eq!(candidates(&with_number).address.unwrap().0.street, "Hauptstraße 7");
}

#[test]
fn saved_entries_are_matched() {
    let saved = sample_address();
    let list = [("a1".to_owned(), &saved)];
    assert_eq!(match_address(&list, &saved), Existing::Same);
    let mut subset = saved.clone();
    subset.phone = String::new();
    subset.country = String::new();
    assert_eq!(match_address(&list, &subset), Existing::Same, "nothing new in it");
    let mut moved_phone = saved.clone();
    moved_phone.phone = "+49 30 999".into();
    assert_eq!(match_address(&list, &moved_phone), Existing::Update("a1".into()));
    let mut other_city = saved.clone();
    other_city.city = "Anderswo".into();
    assert_eq!(match_address(&list, &other_city), Existing::Update("a1".into()), "same street and zip");
    let other = Address {
        name: "Someone Else".into(),
        street: "Anderer Weg 1".into(),
        city: "Ort".into(),
        zip: "99999".into(),
        ..Address::default()
    };
    assert_eq!(match_address(&list, &other), Existing::New);
    assert_eq!(match_address(&[], &saved), Existing::New);

    let card = sample_card();
    let cards = [("c1".to_owned(), &card)];
    let mut same = card.clone();
    same.number = "4242424242424242".into();
    assert_eq!(match_card(&cards, &same), Existing::Same);
    let mut renewed = same.clone();
    renewed.expiry = "07/31".into();
    assert_eq!(match_card(&cards, &renewed), Existing::Update("c1".into()));
    let other = Card { number: "5555555555554444".into(), ..same };
    assert_eq!(match_card(&cards, &other), Existing::New);
}

#[test]
fn the_fill_script_carries_values_safely() {
    let fill: Fill = vec![(3, vec!["a\"b'</script>\u{2028}".into(), "x".into()]), (7, vec!["4242".into()])];
    let script = fill_script("ab-12", &fill, 1500).unwrap();
    assert!(script.starts_with("window.__axionFF&&window.__axionFF.fill('ab12',["));
    assert!(script.ends_with(",1500);"));
    assert!(
        script.contains(&format!("a\\\"b'</script>{}", "\\u2028")),
        "values are JSON-escaped: {}",
        *script
    );
    assert!(!script.contains('\u{2028}'));
    let page = page_script("n0nce-1", 250);
    assert!(page.contains("var NONCE = 'n0nce1'") && page.contains("var DEBOUNCE = 250;"));
    assert!(!page.contains("__AXION_FF"));
}

#[test]
fn the_page_script_is_cautious() {
    // The properties the security rules rely on, kept as a check against edits.
    let js = page_script("x", 300);
    assert!(js.contains("window !== window.top"), "top frame only");
    assert!(js.contains("SKIP_TYPES = /^(hidden|password"), "no password or hidden field");
    assert!(js.contains("function usable"), "invisible fields (honeypots) are left alone");
    assert!(js.contains("isTrusted"), "only the user's own events count");
    assert!(js.contains("nonce !== NONCE"), "fill needs the run's secret");
    assert!(js.contains("fingerprint(el) !== metas[i]"), "the field must still be the classified one");
}
