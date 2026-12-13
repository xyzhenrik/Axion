use std::sync::Arc;

use axion_vault::{KdfParams, MemoryDeviceKey};

use super::*;

const URL: &str = "https://shop.example/checkout";

fn vault(unlocked: bool) -> Vault {
    let mut v = Vault::in_memory(Arc::new(MemoryDeviceKey::random())).expect("vault");
    v.setup_with("test-only-pass", KdfParams::TEST).expect("setup");
    v.add(ItemData::Address(Address {
        name: "Test User".into(),
        street: "Musterweg 12a".into(),
        city: "Testhausen".into(),
        zip: "12345".into(),
        country: "Germany".into(),
        email: "test.user@example.com".into(),
        phone: "+49 30 1234567".into(),
    }))
    .expect("address");
    v.add(ItemData::Address(Address {
        name: "Other Tester".into(),
        street: "Beispielallee 3".into(),
        city: "Probestadt".into(),
        zip: "54321".into(),
        country: "Austria".into(),
        ..Address::default()
    }))
    .expect("address");
    v.add(ItemData::Card(Card {
        label: "Test Visa".into(),
        cardholder: "Test User".into(),
        number: "4242 4242 4242 4242".into(),
        expiry: "07/29".into(),
        cvc: String::new(),
    }))
    .expect("card");
    if !unlocked {
        v.lock();
    }
    v
}

fn field(index: usize, name: &str, autocomplete: &str) -> Field {
    let mut f = Field::input(index, name);
    f.autocomplete = autocomplete.to_owned();
    f
}

/// An address form (fields 0-4) and a card form (5-8) on one page.
fn page() -> Vec<Field> {
    let mut card = vec![
        field(5, "holder", "cc-name"),
        field(6, "number", "cc-number"),
        field(7, "exp", "cc-exp"),
        field(8, "cvc", "cc-csc"),
    ];
    for f in &mut card {
        f.group = 1;
    }
    let mut all = vec![
        field(0, "name", "name"),
        field(1, "street", "street-address"),
        field(2, "city", "address-level2"),
        field(3, "zip", "postal-code"),
        field(4, "email", "email"),
    ];
    all.extend(card);
    all
}

struct Setup {
    af: Autofill,
    config: Config,
    vault: Vault,
    url: String,
}

impl Setup {
    fn new() -> Self {
        let mut s =
            Self { af: Autofill::new(), config: Config::default(), vault: vault(true), url: URL.to_owned() };
        s.scan();
        s
    }

    fn env(&self) -> Env<'_> {
        Env { config: &self.config, url: &self.url, vault: Some(&self.vault) }
    }

    fn scan(&mut self) {
        let env = Env { config: &self.config, url: &self.url, vault: Some(&self.vault) };
        self.af.page_event(&env, VIEW, Event::Scan { fields: page(), frames: 0 });
    }

    fn focus(&mut self, index: usize, typed: Option<&str>, empty: bool) {
        let env = Env { config: &self.config, url: &self.url, vault: Some(&self.vault) };
        let event =
            Event::Field { index, rect: [10.0, 20.0, 200.0, 30.0], typed: typed.map(str::to_owned), empty };
        self.af.page_event(&env, VIEW, event);
    }

    fn rows(&self) -> Vec<String> {
        self.af.popup.as_ref().map(|p| p.rows.iter().map(|r| r.title.clone()).collect()).unwrap_or_default()
    }

    fn verify(&mut self) -> Reaction {
        let env = Env { config: &self.config, url: &self.url, vault: Some(&self.vault) };
        self.af.verify(&env)
    }

    fn choose(&mut self, i: usize) -> Reaction {
        let env = Env { config: &self.config, url: &self.url, vault: Some(&self.vault) };
        self.af.choose(&env, i)
    }
}

const VIEW: ViewId = ViewId(7);

fn script(r: Reaction) -> String {
    match r {
        Reaction::Fill { script, .. } => script.to_string(),
        _ => panic!("no fill"),
    }
}

#[test]
fn focusing_an_address_field_lists_the_saved_addresses() {
    let mut s = Setup::new();
    s.focus(1, Some(""), true);
    assert_eq!(s.rows().len(), 2);
    let p = s.af.popup.as_ref().unwrap();
    assert_eq!((p.category, p.kind, p.note), (Category::Address, Kind::Street, None));
    assert_eq!(p.entries(), 3, "two rows and Manage");
    // Typing narrows the list; nothing matching closes it.
    s.focus(0, Some("oth"), false);
    assert_eq!(s.rows(), ["Other Tester"]);
    s.focus(0, Some("zzz"), false);
    assert!(s.af.popup.is_none());
    // The limit and the order (newest first) come from the settings.
    s.config.autofill.max_suggestions = 1;
    s.focus(0, Some(""), true);
    assert_eq!(s.rows().len(), 1);
}

#[test]
fn the_keyboard_walks_the_rows_and_wraps() {
    let mut s = Setup::new();
    s.focus(0, Some(""), true);
    let p = s.af.popup.as_mut().unwrap();
    assert_eq!(p.selected, None);
    p.step(1);
    assert_eq!(p.selected, Some(0));
    p.step(1);
    p.step(1);
    assert_eq!(p.selected, Some(2), "the last row is Manage");
    p.step(1);
    assert_eq!(p.selected, Some(0));
    p.step(-1);
    assert_eq!(p.selected, Some(2));
    p.selected = None;
    p.step(-1);
    assert_eq!(p.selected, Some(2), "Up from nothing goes to the end");
}

#[test]
fn choosing_an_address_fills_its_form_only() {
    let mut s = Setup::new();
    s.focus(1, Some(""), true);
    let first = s.rows().iter().position(|t| t == "Test User").expect("the row");
    let reaction = s.choose(first);
    let Reaction::Fill { view, ref script } = reaction else { panic!("no fill") };
    assert_eq!(view, VIEW);
    // The page's own secret and every field of the address form, none of the card form.
    assert!(script.contains(&format!("fill('{}'", nonce())));
    for field in 0..5 {
        assert!(script.contains(&format!("[{field},[")), "field {field}: {}", **script);
    }
    assert!(!script.contains("[6,["), "no card field in an address fill");
    assert!(script.contains("Musterweg 12a") && script.contains("test.user@example.com"));
    assert!(script.ends_with(",1500);"), "highlight from the settings");
    assert!(s.af.popup.is_none(), "the list is closed by the choice");
    // Highlight off.
    let mut s = Setup::new();
    s.config.autofill.highlight_filled = false;
    s.focus(1, Some(""), true);
    assert!(script_of(&mut s, 0).ends_with(",0);"));
}

fn script_of(s: &mut Setup, i: usize) -> String {
    script(s.choose(i))
}

#[test]
fn a_card_needs_the_password_each_time() {
    let mut s = Setup::new();
    s.focus(6, Some(""), true);
    assert_eq!(s.rows(), ["Test Visa"]);
    // Choosing does not fill: it asks for the password.
    assert!(matches!(s.choose(0), Reaction::Nothing));
    assert!(s.af.has_prompt());
    let view = s.af.prompt_view(&s.env()).unwrap();
    assert!(matches!(view, PromptView::Verify { error: None, .. }));
    // A wrong password: still asking, with an error, and nothing was filled.
    s.af.set_password("wrong-password");
    assert!(matches!(s.verify(), Reaction::Nothing));
    assert!(s.af.has_prompt() && s.af.wants_focus());
    assert!(matches!(s.af.prompt_view(&s.env()), Some(PromptView::Verify { error: Some(_), .. })));
    assert!(s.af.password().is_empty(), "the typed password is dropped after each try");
    // The right one fills the card's form.
    s.af.set_password("test-only-pass");
    let text = script(s.verify());
    assert!(text.contains("4242424242424242") && text.contains("Test User"));
    assert!(!text.contains("[8,["), "no security code is stored, so none is filled");
    assert!(!s.af.has_prompt() && s.af.password().is_empty());
}

#[test]
fn the_password_can_be_switched_off_but_a_locked_vault_never_fills() {
    let mut s = Setup::new();
    s.config.autofill.card_requires_unlock_each_time = false;
    s.focus(6, Some(""), true);
    assert!(script_of(&mut s, 0).contains("4242424242424242"));
    // The vault locks between the list and the click: nothing is filled.
    let mut s = Setup::new();
    s.config.autofill.card_requires_unlock_each_time = false;
    s.focus(6, Some(""), true);
    s.vault.lock();
    assert!(matches!(s.choose(0), Reaction::Nothing));
}

#[test]
fn a_changed_page_fills_nothing() {
    let mut s = Setup::new();
    s.focus(1, Some(""), true);
    s.url = "https://evil.example/".into();
    assert!(matches!(s.choose(0), Reaction::Nothing), "the suggestions were for another page");
    // The page navigates: the old fields are forgotten.
    let mut s = Setup::new();
    s.focus(1, Some(""), true);
    s.af.navigated(&s.config, VIEW, "https://shop.example/other");
    assert!(s.af.popup.is_none());
    s.url = "https://shop.example/other".into();
    s.focus(1, Some(""), true);
    assert!(s.af.popup.is_none(), "no fields known for the new page until it reports them");
}

#[test]
fn a_locked_vault_offers_to_unlock_and_an_insecure_page_does_not_fill() {
    let mut s = Setup::new();
    s.vault.lock();
    s.focus(1, Some(""), true);
    let p = s.af.popup.as_ref().unwrap();
    assert!(p.rows.is_empty() && p.note == Some(Note::Locked));
    assert!(matches!(s.choose(0), Reaction::OpenPasswords));
    // Not HTTPS: cards show a note and no rows, addresses nothing.
    let mut s = Setup::new();
    s.url = "http://shop.example/checkout".into();
    s.scan();
    s.focus(6, Some(""), true);
    let p = s.af.popup.as_ref().unwrap();
    assert!(p.rows.is_empty() && p.note == Some(Note::Insecure) && !p.has_last_row());
    s.focus(1, Some(""), true);
    assert!(s.af.popup.is_none());
    s.config.autofill.allow_insecure = true;
    s.focus(1, Some(""), true);
    assert_eq!(s.rows().len(), 2, "the user allowed addresses on such pages");
    s.focus(6, Some(""), true);
    assert!(s.af.popup.as_ref().unwrap().rows.is_empty(), "but never cards");
    // Localhost counts as secure.
    let mut s = Setup::new();
    s.url = "http://localhost:8765/form".into();
    s.scan();
    s.focus(6, Some(""), true);
    assert_eq!(s.rows(), ["Test Visa"]);
}

#[test]
fn toggles_and_sites_turn_it_off() {
    let mut s = Setup::new();
    s.config.autofill.addresses = false;
    s.focus(1, Some(""), true);
    assert!(s.af.popup.is_none());
    s.focus(6, Some(""), true);
    assert_eq!(s.rows().len(), 1, "cards are a toggle of their own");
    s.config.autofill.cards = false;
    s.focus(6, Some(""), true);
    assert!(s.af.popup.is_none());
    let mut s = Setup::new();
    s.config.autofill.sites_off = vec!["shop.example".into()];
    s.focus(1, Some(""), true);
    s.focus(6, Some(""), true);
    assert!(s.af.popup.is_none());
}

#[test]
fn a_filled_card_number_field_gets_no_suggestions() {
    let mut s = Setup::new();
    s.focus(6, None, false);
    assert!(s.af.popup.is_none());
    s.focus(5, Some("te"), false);
    assert_eq!(s.rows(), ["Test Visa"], "the holder's name filters but is no secret");
}

#[test]
fn a_card_frame_of_another_origin_cannot_be_filled() {
    let mut s = Setup::new();
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(
        &env,
        VIEW,
        Event::Frame { rect: [0.0, 0.0, 300.0, 40.0], origin: "https://js.stripe.com".into() },
    );
    let p = s.af.popup.as_ref().unwrap();
    assert!(p.rows.is_empty() && p.note == Some(Note::Frame));
    assert!(matches!(s.choose(0), Reaction::Manage(Category::Card)));
    // The page's own origin is no foreign frame (the script would have reached into it).
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(
        &env,
        VIEW,
        Event::Frame { rect: [0.0, 0.0, 300.0, 40.0], origin: "https://shop.example".into() },
    );
    assert!(s.af.popup.is_none());
}

#[test]
fn forged_reports_are_ignored() {
    let af = Autofill::new();
    let good = format!(
        "{}{{\"e\":\"field\",\"n\":\"{}\",\"i\":1,\"r\":[1,2,3,4]}}",
        axion_vault::formfill::PREFIX,
        nonce()
    );
    assert!(af.parse(&good).is_some());
    let forged = good.replace(nonce(), "guess");
    assert!(af.parse(&forged).is_none());
    assert!(Autofill::is_message(&forged));
}

fn submitted() -> Vec<Field> {
    let mut fields = page();
    let values = [
        "New Person",
        "Neue Strasse 5",
        "Neustadt",
        "99999",
        "new.person@example.com",
        "New Person",
        "5555555555554444",
        "03/31",
        "321",
    ];
    for (f, v) in fields.iter_mut().zip(values) {
        f.value = Zeroizing::new(v.to_owned());
    }
    fields
}

#[test]
fn a_submitted_form_is_offered_for_saving_once_it_worked() {
    let mut s = Setup::new();
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: submitted() });
    assert!(!s.af.has_prompt(), "nothing is offered before the page shows the submit worked");
    // The form goes away without a navigation.
    s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: false });
    assert!(!s.af.has_prompt());
    s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: true });
    let Some(PromptView::Save { card, title, update, .. }) = s.af.prompt_view(&s.env()) else { panic!() };
    assert!(!card && !update && title == "Save address?");
    // Not Now moves on to the card of the same form, then it is over.
    s.af.dismiss_prompt();
    let Some(PromptView::Save { card, line, .. }) = s.af.prompt_view(&s.env()) else { panic!() };
    assert!(card && line.contains("4444") && !line.contains("5555 5555"), "{line}");
    s.af.dismiss_prompt();
    assert!(!s.af.has_prompt());
    assert_eq!(s.vault.items().len(), 3, "declining saves nothing");
}

#[test]
fn saving_adds_to_the_vault_and_never_the_security_code() {
    let mut s = Setup::new();
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: submitted() });
    s.af.navigated(&s.config, VIEW, "https://shop.example/thanks");
    assert!(s.af.has_prompt(), "a navigation after the submit shows the offer");
    assert!(matches!(s.af.accept(&mut s.vault), Reaction::Saved));
    assert!(s.af.has_prompt(), "the card follows the address");
    assert!(matches!(s.af.accept(&mut s.vault), Reaction::Saved));
    assert!(!s.af.has_prompt());
    let items = s.vault.items();
    assert_eq!(items.len(), 5);
    let card = items
        .iter()
        .find_map(|i| match &i.data {
            ItemData::Card(c) if c.number.starts_with("5555") => Some(c.clone()),
            _ => None,
        })
        .expect("the new card");
    assert_eq!((card.expiry.as_str(), card.cardholder.as_str()), ("03/31", "New Person"));
    assert!(card.cvc.is_empty(), "the code the form held is not kept");
    assert!(items.iter().any(|i| matches!(&i.data, ItemData::Address(a) if a.zip == "99999")));
}

#[test]
fn what_is_saved_already_is_not_offered_and_an_update_updates() {
    let mut s = Setup::new();
    // The same address again: nothing to offer.
    let mut same = submitted();
    for (f, v) in
        same.iter_mut().zip(["Test User", "Musterweg 12a", "Testhausen", "12345", "test.user@example.com"])
    {
        f.value = Zeroizing::new(v.to_owned());
    }
    same.truncate(5);
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: same });
    s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: true });
    assert!(!s.af.has_prompt());
    // The same street with a new e-mail address: an update.
    let mut changed = page();
    changed.truncate(5);
    for (f, v) in
        changed.iter_mut().zip(["Test User", "Musterweg 12a", "Testhausen", "12345", "changed@example.com"])
    {
        f.value = Zeroizing::new(v.to_owned());
    }
    s.af.page_event(&env, VIEW, Event::Submit { seq: 2, fields: changed });
    s.af.page_event(&env, VIEW, Event::After { seq: 2, gone: true });
    assert!(matches!(s.af.prompt_view(&s.env()), Some(PromptView::Save { update: true, .. })));
    assert!(matches!(s.af.accept(&mut s.vault), Reaction::Saved));
    assert_eq!(s.vault.items().len(), 3, "updated in place");
    assert!(s.vault.items().iter().any(|i| matches!(&i.data, ItemData::Address(a) if a.email == "changed@example.com" && a.phone == "+49 30 1234567")));
}

#[test]
fn saving_respects_the_settings_the_lock_and_never_for_this_site() {
    for configure in [
        |c: &mut Config| c.autofill.offer_to_save = false,
        |c: &mut Config| c.autofill.addresses = false,
        |c: &mut Config| c.autofill.sites_off = vec!["shop.example".into()],
    ] {
        let mut s = Setup::new();
        configure(&mut s.config);
        s.config.autofill.cards = false;
        let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
        s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: submitted() });
        s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: true });
        assert!(!s.af.has_prompt());
    }
    // A locked vault is not asked to save.
    let mut s = Setup::new();
    s.vault.lock();
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: submitted() });
    s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: true });
    assert!(!s.af.has_prompt());
    // Never for this site.
    let mut s = Setup::new();
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: submitted() });
    s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: true });
    let Reaction::NeverFor(host) = s.af.never_for_site() else { panic!() };
    assert_eq!(host, "shop.example");
    assert!(!s.af.has_prompt());
    // Not on an insecure page: no card is offered there.
    let mut s = Setup::new();
    s.url = "http://shop.example/checkout".into();
    s.config.autofill.addresses = false;
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: submitted() });
    s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: true });
    assert!(!s.af.has_prompt());
}

#[test]
fn a_submit_that_waits_too_long_is_forgotten() {
    let mut s = Setup::new();
    s.config.autofill.save_offer_seconds = 0.0;
    let env = Env { config: &s.config, url: &s.url, vault: Some(&s.vault) };
    s.af.page_event(&env, VIEW, Event::Submit { seq: 1, fields: submitted() });
    std::thread::sleep(std::time::Duration::from_millis(5));
    s.af.update(&s.config);
    s.af.page_event(&env, VIEW, Event::After { seq: 1, gone: true });
    assert!(!s.af.has_prompt());
}

#[test]
fn leaving_the_tab_or_locking_puts_everything_away() {
    let mut s = Setup::new();
    s.focus(6, Some(""), true);
    s.choose(0);
    assert!(s.af.has_prompt());
    s.af.follow(Some(ViewId(99)));
    assert!(!s.af.has_prompt());
    s.focus(1, Some(""), true);
    s.af.follow(Some(ViewId(99)));
    assert!(s.af.popup.is_none());
    s.focus(1, Some(""), true);
    s.af.locked();
    assert!(s.af.popup.is_none());
}

#[test]
fn no_values_in_debug_output() {
    let s = Setup::new();
    let fill = format!("{:?}", Event::Scan { fields: submitted(), frames: 0 });
    assert!(!fill.contains("5555") && !fill.contains("New Person"));
    let _ = s;
}
