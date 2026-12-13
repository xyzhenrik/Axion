//! AutoFill of saved addresses and payment cards: the state behind the suggestions under a web
//! field and the prompts that offer to save a submitted address or card (the kit draws both:
//! `browser/screens/autofill.rs`; `browser/autofill.rs` wires them to the window and the engine).
//!
//! The page script (`axion_vault::formfill`) only describes fields and says where the user is.
//! What is suggested is built here from the vault; the page gets values only for the fields of
//! one form and only after the user clicked a suggestion (a card's number and security code
//! only after the account password was entered again, unless the settings say otherwise).
//! Values are zeroized when dropped and never logged.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use axion_config::Config;
use axion_engine::ViewId;
use axion_i18n::tr;
use axion_vault::formfill::{self, Category, Event, Existing, Field, Fill, Group, Kind, Policy, Refusal};
use axion_vault::{Address, Card, ItemData, Vault};
use zeroize::Zeroizing;

/// What the browser has to do after an event.
pub enum Reaction {
    Nothing,
    /// Run this script in the view's top frame (it holds the values: drop it right after).
    Fill {
        view: ViewId,
        script: Zeroizing<String>,
    },
    /// Open the Passwords panel (to unlock).
    OpenPasswords,
    /// Open the Passwords panel at this section.
    Manage(Category),
    /// "Never for this site": the host goes onto `autofill.sites_off`.
    NeverFor(String),
    /// A new entry was saved or updated (the browser may refresh what shows the vault).
    Saved,
}

/// The fields the page described and their groups, for one tab.
struct PageForms {
    /// The page this is about (its address without the fragment).
    page: String,
    groups: Vec<Group>,
}

/// A row of the suggestions: a saved address or card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub subtitle: String,
}

/// Why the suggestions have no rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// The vault is locked: the one row opens Passwords.
    Locked,
    /// A card field on a page that is not secure.
    Insecure,
    /// A card field in a frame of another origin.
    Frame,
}

/// The suggestions under a field.
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub view: ViewId,
    /// The focused field.
    pub field: usize,
    pub kind: Kind,
    pub category: Category,
    /// The field's box in CSS px of the page's viewport.
    pub rect: [f32; 4],
    pub rows: Vec<Row>,
    pub note: Option<Note>,
    /// The keyboard's row: the rows, then "Manage…" (or the locked popup's one row).
    pub selected: Option<usize>,
    page: String,
}

impl Popup {
    /// Rows the keyboard and the pointer can pick: the suggestions and the last row (Manage, or
    /// Unlock). A note without rows has only the last row.
    pub fn entries(&self) -> usize {
        self.rows.len() + usize::from(self.has_last_row())
    }

    pub fn has_last_row(&self) -> bool {
        self.note != Some(Note::Insecure)
    }

    /// Moves the keyboard's highlight (wrapping, starting from none).
    pub fn step(&mut self, delta: isize) {
        let n = self.entries() as isize;
        if n == 0 {
            return;
        }
        self.selected = Some(match self.selected {
            None if delta > 0 => 0,
            None => (n - 1) as usize,
            Some(i) => (i as isize + delta).rem_euclid(n) as usize,
        });
    }
}

/// What the prompt under the address field is about.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptView {
    /// "Save address?" / "Save card?": what, and whether it updates an entry.
    Save { host: String, card: bool, title: String, line: String, update: bool },
    /// The account password, asked again before a card's number goes into the page.
    Verify { host: String, line: String, error: Option<String>, revealed: bool },
}

/// A submitted entry waiting for the user's answer.
struct Offer {
    entry: Entry,
    existing: Existing,
}

enum Entry {
    Address(Address),
    Card(Card),
}

enum Prompt {
    Save {
        view: ViewId,
        url: String,
        offer: Offer,
        /// What else the form had (a card after an address).
        rest: Vec<Offer>,
    },
    Verify {
        view: ViewId,
        url: String,
        page: String,
        id: String,
        group: Group,
        error: Option<String>,
        revealed: bool,
        focus: bool,
    },
}

/// A submit waiting for the page to show it worked (it navigated, or the form went away).
struct Pending {
    view: ViewId,
    url: String,
    seq: u32,
    offers: Vec<Offer>,
    at: Instant,
}

/// Everything about AutoFill that is not window code.
pub struct Autofill {
    views: HashMap<ViewId, PageForms>,
    pub popup: Option<Popup>,
    prompt: Option<Prompt>,
    /// What is typed in the verify prompt's password field.
    password: Zeroizing<String>,
    pending: Option<Pending>,
}

/// What the logic needs from the browser.
pub struct Env<'a> {
    pub config: &'a Config,
    /// The tab's address.
    pub url: &'a str,
    pub vault: Option<&'a Vault>,
}

impl Env<'_> {
    fn unlocked(&self) -> bool {
        self.vault.is_some_and(Vault::is_unlocked)
    }
}

/// The settings as the rules take them.
pub fn policy(config: &Config) -> Policy {
    let a = &config.autofill;
    Policy {
        addresses: a.addresses,
        cards: a.cards,
        allow_insecure: a.allow_insecure,
        sites_off: a.sites_off.clone(),
    }
}

/// A page's identity for "did the tab navigate": its address without the fragment.
fn page_key(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_owned()
}

/// The per-run secret: page messages carry it, `fill` needs it. The same for the whole run, as
/// the page script is built before the window exists.
pub fn nonce() -> &'static str {
    static NONCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NONCE.get_or_init(make_nonce)
}

/// The script injected into every document.
pub fn page_script(config: &Config) -> String {
    formfill::page_script(nonce(), config.autofill.scan_debounce_ms)
}

fn make_nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    let state = std::hash::RandomState::new();
    let mut out = String::new();
    for round in 0..3u8 {
        let mut h = state.build_hasher();
        h.write_u8(round);
        h.write_u128(
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()),
        );
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl Default for Autofill {
    fn default() -> Self {
        Self::new()
    }
}

impl Autofill {
    /// `view` moves to another window (`to`): its forms go with it, and so do a "Save?" or
    /// verify prompt waiting for its answer and a submit waiting to be confirmed (they show
    /// there); an open fill popup closes (it hangs off a field of the page in this window).
    pub fn move_view(&mut self, view: ViewId, to: &mut Self) {
        if let Some(forms) = self.views.remove(&view) {
            to.views.insert(view, forms);
        }
        if self.popup.as_ref().is_some_and(|p| p.view == view) {
            self.popup = None;
        }
        let prompt_of_view = |p: &Prompt| match p {
            Prompt::Save { view: v, .. } | Prompt::Verify { view: v, .. } => *v == view,
        };
        if self.prompt.as_ref().is_some_and(prompt_of_view) {
            let prompt = self.prompt.take();
            if to.prompt.is_none() {
                to.prompt = prompt;
                to.password = std::mem::take(&mut self.password);
            }
        }
        if self.pending.as_ref().is_some_and(|p| p.view == view) && to.pending.is_none() {
            to.pending = self.pending.take();
        }
    }

    pub fn new() -> Self {
        Self {
            views: HashMap::new(),
            popup: None,
            prompt: None,
            password: Zeroizing::new(String::new()),
            pending: None,
        }
    }

    pub fn is_message(message: &str) -> bool {
        formfill::is_message(message)
    }

    /// A page report (`None`: forged, malformed or not ours).
    pub fn parse(&self, message: &str) -> Option<Event> {
        formfill::parse(message, nonce())
    }

    /// Suggestions and prompts of a tab that is no longer in front go.
    pub fn follow(&mut self, active: Option<ViewId>) {
        if self.popup.as_ref().is_some_and(|p| Some(p.view) != active) {
            self.popup = None;
        }
        if matches!(&self.prompt, Some(Prompt::Save { view, .. } | Prompt::Verify { view, .. }) if Some(*view) != active)
        {
            self.close_prompt();
        }
    }

    /// A tab's page changed: its fields and suggestions are gone; a submitted form that was
    /// waiting for this is offered for saving.
    pub fn navigated(&mut self, config: &Config, view: ViewId, url: &str) {
        let key = page_key(url);
        if self.views.get(&view).is_some_and(|f| f.page != key) {
            self.views.remove(&view);
        }
        if self.popup.as_ref().is_some_and(|p| p.view == view && p.page != key) {
            self.popup = None;
        }
        if matches!(&self.prompt, Some(Prompt::Verify { view: v, page, .. }) if *v == view && *page != key) {
            self.close_prompt();
        }
        let window = Duration::from_secs_f32(config.autofill.save_offer_seconds.max(0.0));
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.view == view && page_key(&p.url) != key && p.at.elapsed() <= window)
        {
            self.promote();
        }
    }

    /// Per frame: a submit that waited too long is dropped.
    pub fn update(&mut self, config: &Config) {
        let window = Duration::from_secs_f32(config.autofill.save_offer_seconds.max(0.0));
        if self.pending.as_ref().is_some_and(|p| p.at.elapsed() > window) {
            self.pending = None;
        }
    }

    /// The vault was locked: nothing sensitive stays on screen.
    pub fn locked(&mut self) {
        self.popup = None;
        self.pending = None;
        self.close_prompt();
    }

    // --- Page reports ------------------------------------------------------------------

    /// What the page reported. Only called for the tab in front.
    pub fn page_event(&mut self, env: &Env<'_>, view: ViewId, event: Event) {
        match event {
            Event::Scan { fields, .. } => {
                let groups = formfill::groups(&fields);
                tracing::debug!(fields = fields.len(), groups = groups.len(), "autofill scan");
                if groups.is_empty() {
                    self.views.remove(&view);
                } else {
                    self.views.insert(view, PageForms { page: page_key(env.url), groups });
                }
                // The fields changed under an open list: its field may be gone.
                if let Some(p) = &self.popup
                    && p.view == view
                    && !self.views.get(&view).is_some_and(|f| formfill::locate(&f.groups, p.field).is_some())
                {
                    self.popup = None;
                }
            }
            Event::Field { index, rect, typed, empty } => {
                self.on_field(env, view, index, rect, typed.as_deref(), empty)
            }
            Event::Dismiss => {
                if self.popup.as_ref().is_some_and(|p| p.view == view) {
                    self.popup = None;
                }
            }
            Event::Frame { rect, origin } => self.on_frame(env, view, rect, &origin),
            Event::Submit { seq, fields } => self.on_submit(env, view, seq, &fields),
            Event::After { seq, gone } => {
                if gone && self.pending.as_ref().is_some_and(|p| p.view == view && p.seq == seq) {
                    self.promote();
                }
            }
        }
    }

    fn on_field(
        &mut self,
        env: &Env<'_>,
        view: ViewId,
        index: usize,
        rect: [f32; 4],
        typed: Option<&str>,
        empty: bool,
    ) {
        self.popup = None;
        let Some(forms) = self.views.get(&view).filter(|f| f.page == page_key(env.url)) else { return };
        let Some((group, field)) = formfill::locate(&forms.groups, index) else { return };
        let (category, kind) = (group.category, field.kind);
        // A card's number or code already typed: nothing to suggest.
        if kind.is_secret() && !empty {
            return;
        }
        let page = forms.page.clone();
        let mut popup = Popup {
            view,
            field: index,
            kind,
            category,
            rect,
            rows: Vec::new(),
            note: None,
            selected: None,
            page,
        };
        match formfill::check(&policy(env.config), env.url, category, env.unlocked()) {
            Ok(()) => {
                popup.rows = suggestions(env, category, kind, typed.unwrap_or(""));
                if popup.rows.is_empty() {
                    return;
                }
            }
            Err(Refusal::Locked) if env.vault.is_some_and(Vault::is_set_up) => {
                popup.note = Some(Note::Locked)
            }
            Err(Refusal::Insecure)
                if category == Category::Card && env.vault.is_some_and(Vault::is_unlocked) =>
            {
                popup.note = Some(Note::Insecure);
            }
            Err(_) => return,
        }
        self.popup = Some(popup);
    }

    /// The user is in a card frame of another origin: it cannot be filled; say so.
    fn on_frame(&mut self, env: &Env<'_>, view: ViewId, rect: [f32; 4], origin: &str) {
        self.popup = None;
        let allowed = formfill::frame_may_fill(env.url, origin, &[]);
        let has_cards = env.vault.is_some_and(|v| {
            v.is_unlocked() && v.items().iter().any(|i| matches!(i.data, ItemData::Card(_)))
        });
        if allowed
            || !has_cards
            || formfill::check(&policy(env.config), env.url, Category::Card, true).is_err()
        {
            return;
        }
        self.popup = Some(Popup {
            view,
            field: usize::MAX,
            kind: Kind::CardNumber,
            category: Category::Card,
            rect,
            rows: Vec::new(),
            note: Some(Note::Frame),
            selected: None,
            page: page_key(env.url),
        });
    }

    fn on_submit(&mut self, env: &Env<'_>, view: ViewId, seq: u32, fields: &[Field]) {
        let a = &env.config.autofill;
        if !a.offer_to_save || !env.unlocked() {
            return;
        }
        let policy = policy(env.config);
        let found = formfill::candidates(fields);
        let Some(vault) = env.vault else { return };
        let mut offers = Vec::new();
        if let Some(c) = found.address
            && formfill::check(&policy, env.url, Category::Address, true).is_ok()
        {
            let saved: Vec<(String, &Address)> = vault
                .items()
                .iter()
                .filter_map(
                    |i| if let ItemData::Address(a) = &i.data { Some((i.id.clone(), a)) } else { None },
                )
                .collect();
            let existing = formfill::match_address(&saved, &c.0);
            if existing != Existing::Same {
                offers.push(Offer { entry: Entry::Address(c.0.clone()), existing });
            }
        }
        if let Some(c) = found.card
            && formfill::check(&policy, env.url, Category::Card, true).is_ok()
        {
            let saved: Vec<(String, &Card)> = vault
                .items()
                .iter()
                .filter_map(|i| if let ItemData::Card(c) = &i.data { Some((i.id.clone(), c)) } else { None })
                .collect();
            let existing = formfill::match_card(&saved, &c.0);
            if existing != Existing::Same {
                offers.push(Offer { entry: Entry::Card(c.0.clone()), existing });
            }
        }
        if offers.is_empty() {
            return;
        }
        self.pending = Some(Pending { view, url: env.url.to_owned(), seq, offers, at: Instant::now() });
    }

    /// The waiting submit worked: show its first offer.
    fn promote(&mut self) {
        let Some(mut p) = self.pending.take() else { return };
        if p.offers.is_empty() || self.prompt.is_some() {
            return;
        }
        let offer = p.offers.remove(0);
        self.popup = None;
        self.password = Zeroizing::new(String::new());
        self.prompt = Some(Prompt::Save { view: p.view, url: p.url, offer, rest: p.offers });
    }

    // --- Choosing -----------------------------------------------------------------------

    /// The user picked entry `i` of the suggestions (a row, or the last row).
    pub fn choose(&mut self, env: &Env<'_>, i: usize) -> Reaction {
        let Some(popup) = self.popup.take() else { return Reaction::Nothing };
        if i >= popup.entries() {
            return Reaction::Nothing;
        }
        if i == popup.rows.len() {
            return if popup.note == Some(Note::Locked) {
                Reaction::OpenPasswords
            } else {
                Reaction::Manage(popup.category)
            };
        }
        let Some(row) = popup.rows.get(i) else { return Reaction::Nothing };
        // Everything is checked again: the page may have changed, the vault been locked.
        let Some(forms) =
            self.views.get(&popup.view).filter(|f| f.page == page_key(env.url) && f.page == popup.page)
        else {
            return Reaction::Nothing;
        };
        let Some((group, _)) = formfill::locate(&forms.groups, popup.field) else { return Reaction::Nothing };
        if formfill::check(&policy(env.config), env.url, group.category, env.unlocked()).is_err() {
            return Reaction::Nothing;
        }
        let group = group.clone();
        if formfill::needs_verification(env.config.autofill.card_requires_unlock_each_time, &group) {
            self.password = Zeroizing::new(String::new());
            self.prompt = Some(Prompt::Verify {
                view: popup.view,
                url: env.url.to_owned(),
                page: popup.page.clone(),
                id: row.id.clone(),
                group,
                error: None,
                revealed: false,
                focus: true,
            });
            return Reaction::Nothing;
        }
        self.fill(env, popup.view, &row.id, &group)
    }

    /// The values of entry `id` for `group`, as a script for the page.
    fn fill(&self, env: &Env<'_>, view: ViewId, id: &str, group: &Group) -> Reaction {
        let Some(item) = env.vault.and_then(|v| v.get(id)) else { return Reaction::Nothing };
        let values: Fill = match (&item.data, group.category) {
            (ItemData::Address(a), Category::Address) => formfill::address_values(a, group),
            (ItemData::Card(c), Category::Card) => formfill::card_values(c, group, true),
            _ => return Reaction::Nothing,
        };
        let highlight =
            if env.config.autofill.highlight_filled { env.config.autofill.highlight_ms } else { 0 };
        match formfill::fill_script(nonce(), &values, highlight) {
            Some(script) => Reaction::Fill { view, script },
            None => Reaction::Nothing,
        }
    }

    // --- The prompts -----------------------------------------------------------------

    pub fn prompt_view(&self, env: &Env<'_>) -> Option<PromptView> {
        Some(match self.prompt.as_ref()? {
            Prompt::Save { url, offer, .. } => {
                let (card, title, line) = match &offer.entry {
                    Entry::Address(a) => {
                        let update = matches!(offer.existing, Existing::Update(_));
                        (
                            false,
                            if update { tr("Update address?") } else { tr("Save address?") }.to_owned(),
                            [formfill::address_title(a), formfill::address_subtitle(a)]
                                .iter()
                                .filter(|s| !s.is_empty())
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(" · "),
                        )
                    }
                    Entry::Card(c) => {
                        let update = matches!(offer.existing, Existing::Update(_));
                        let brand = formfill::brand(&c.number).unwrap_or(tr("Card"));
                        (
                            true,
                            if update { tr("Update card?") } else { tr("Save card?") }.to_owned(),
                            format!("{brand} {}", formfill::card_subtitle(c)),
                        )
                    }
                };
                PromptView::Save {
                    host: axion_vault::site::display_host(url),
                    card,
                    title,
                    line,
                    update: matches!(offer.existing, Existing::Update(_)),
                }
            }
            Prompt::Verify { url, id, error, revealed, .. } => PromptView::Verify {
                host: axion_vault::site::display_host(url),
                line: env
                    .vault
                    .and_then(|v| v.get(id))
                    .map(|i| match &i.data {
                        ItemData::Card(c) => {
                            format!("{} · {}", formfill::card_title(c), formfill::card_subtitle(c))
                        }
                        _ => String::new(),
                    })
                    .unwrap_or_default(),
                error: error.clone(),
                revealed: *revealed,
            },
        })
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    pub fn set_password(&mut self, text: &str) {
        if *self.password != *text {
            self.password = Zeroizing::new(text.to_owned());
        }
    }

    /// Whether the verify prompt's field has yet to take the keyboard.
    pub fn wants_focus(&self) -> bool {
        matches!(&self.prompt, Some(Prompt::Verify { focus: true, .. }))
    }

    pub fn focused(&mut self) {
        if let Some(Prompt::Verify { focus, .. }) = &mut self.prompt {
            *focus = false;
        }
    }

    pub fn toggle_reveal(&mut self) {
        if let Some(Prompt::Verify { revealed, .. }) = &mut self.prompt {
            *revealed = !*revealed;
        }
    }

    fn close_prompt(&mut self) {
        self.prompt = None;
        self.password = Zeroizing::new(String::new());
    }

    /// "Not Now", the close button, Esc.
    pub fn dismiss_prompt(&mut self) {
        match self.prompt.take() {
            // The next thing the form had is offered.
            Some(Prompt::Save { view, url, mut rest, .. }) if !rest.is_empty() => {
                let offer = rest.remove(0);
                self.prompt = Some(Prompt::Save { view, url, offer, rest });
            }
            _ => self.close_prompt(),
        }
    }

    /// "Never for This Site".
    pub fn never_for_site(&mut self) -> Reaction {
        let url = match self.prompt.take() {
            Some(Prompt::Save { url, .. } | Prompt::Verify { url, .. }) => url,
            None => return Reaction::Nothing,
        };
        self.close_prompt();
        self.pending = None;
        match axion_vault::site::display_host(&url) {
            host if host.is_empty() => Reaction::Nothing,
            host => Reaction::NeverFor(host),
        }
    }

    /// "Save" / "Update": the offer goes into the vault.
    pub fn accept(&mut self, vault: &mut Vault) -> Reaction {
        let Some(Prompt::Save { view, url, offer, mut rest }) = self.prompt.take() else {
            return Reaction::Nothing;
        };
        let result = match (offer.entry, offer.existing) {
            (Entry::Address(a), Existing::Update(id)) => match vault.get(&id).map(|i| i.data.clone()) {
                Some(ItemData::Address(mut old)) => {
                    merge_address(&mut old, a);
                    vault.update(&id, ItemData::Address(old))
                }
                _ => vault.add(ItemData::Address(a)).map(|_| ()),
            },
            (Entry::Address(a), _) => vault.add(ItemData::Address(a)).map(|_| ()),
            (Entry::Card(c), Existing::Update(id)) => match vault.get(&id).map(|i| i.data.clone()) {
                Some(ItemData::Card(mut old)) => {
                    old.number = c.number.clone();
                    old.expiry = c.expiry.clone();
                    if !c.cardholder.trim().is_empty() {
                        old.cardholder = c.cardholder.clone();
                    }
                    vault.update(&id, ItemData::Card(old))
                }
                _ => vault.add(ItemData::Card(c)).map(|_| ()),
            },
            (Entry::Card(c), _) => vault.add(ItemData::Card(c)).map(|_| ()),
        };
        if let Err(e) = result {
            tracing::error!("saving to the vault failed: {e}");
        } else {
            tracing::info!(site = %axion_vault::site::display_host(&url), "autofill entry saved");
        }
        if !rest.is_empty() {
            let offer = rest.remove(0);
            self.prompt = Some(Prompt::Save { view, url, offer, rest });
        }
        self.password = Zeroizing::new(String::new());
        Reaction::Saved
    }

    /// The verify prompt's password was entered: the card goes into the page if it is right.
    pub fn verify(&mut self, env: &Env<'_>) -> Reaction {
        let Some(Prompt::Verify { view, url, page, id, group, .. }) = &self.prompt else {
            return Reaction::Nothing;
        };
        let (view, url, page, id, group) = (*view, url.clone(), page.clone(), id.clone(), group.clone());
        let password = std::mem::take(&mut self.password);
        let Some(vault) = env.vault else { return Reaction::Nothing };
        match vault.verify(&password) {
            Ok(()) => {}
            Err(e) => {
                if let Some(Prompt::Verify { error, focus, .. }) = &mut self.prompt {
                    *error = Some(crate::passwords::describe(&e));
                    *focus = true;
                }
                return Reaction::Nothing;
            }
        }
        self.close_prompt();
        // The tab may have moved on while the password was typed.
        let fresh =
            page_key(&url) == page_key(env.url) && self.views.get(&view).is_some_and(|f| f.page == page);
        if !fresh || formfill::check(&policy(env.config), env.url, Category::Card, env.unlocked()).is_err() {
            return Reaction::Nothing;
        }
        self.fill(env, view, &id, &group)
    }

    pub fn has_prompt(&self) -> bool {
        self.prompt.is_some()
    }
}

/// An updated address: what the form had replaces what was saved, saved details the form did
/// not ask for stay.
fn merge_address(old: &mut Address, new: Address) {
    for (o, n) in [
        (&mut old.name, new.name),
        (&mut old.street, new.street),
        (&mut old.city, new.city),
        (&mut old.zip, new.zip),
        (&mut old.country, new.country),
        (&mut old.email, new.email),
        (&mut old.phone, new.phone),
    ] {
        if !n.trim().is_empty() {
            *o = n;
        }
    }
}

/// The saved entries for a field: newest first, matched against what was typed, at most
/// `autofill.max_suggestions`.
fn suggestions(env: &Env<'_>, category: Category, kind: Kind, typed: &str) -> Vec<Row> {
    let Some(vault) = env.vault else { return Vec::new() };
    let mut items: Vec<&axion_vault::Item> = vault
        .items()
        .iter()
        .filter(|i| match category {
            Category::Address => matches!(i.data, ItemData::Address(_)),
            Category::Card => matches!(i.data, ItemData::Card(_)),
        })
        .collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.modified));
    let limit = env.config.autofill.max_suggestions.max(1) as usize;
    match category {
        Category::Address => {
            let list: Vec<&Address> = items
                .iter()
                .filter_map(|i| if let ItemData::Address(a) = &i.data { Some(a) } else { None })
                .collect();
            formfill::rank_addresses(&list, kind, typed)
                .into_iter()
                .take(limit)
                .map(|n| Row {
                    id: items[n].id.clone(),
                    title: formfill::address_title(list[n]),
                    subtitle: formfill::address_subtitle(list[n]),
                })
                .collect()
        }
        Category::Card => {
            let list: Vec<&Card> = items
                .iter()
                .filter_map(|i| if let ItemData::Card(c) = &i.data { Some(c) } else { None })
                .collect();
            formfill::rank_cards(&list, kind, typed)
                .into_iter()
                .take(limit)
                .map(|n| Row {
                    id: items[n].id.clone(),
                    title: formfill::card_title(list[n]),
                    subtitle: formfill::card_subtitle(list[n]),
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests;
