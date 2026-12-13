//! AutoFill of addresses and cards in the window: what the page script reports is parsed and
//! handed to `crate::autofill`; the suggestions are put under the page's field (its box in CSS
//! px becomes window px with the tab's zoom and the page's origin), keys go to them first while
//! they are open, and a choice runs the fill script in the page.

use axion_vault::formfill::{self, Category as FillCategory};

use super::screens::autofill::PopupView;
use super::*;
use crate::autofill::{Env, PromptView, Reaction};

impl Browser {
    /// What `formfill.js` reported. Only the tab in front counts, and not while its private tabs
    /// are locked.
    pub(super) fn formfill_message(&mut self, view: ViewId, message: &str) {
        if Some(view) != self.active_view() || self.is_locked() {
            return;
        }
        let Some(event) = self.autofill.parse(message) else {
            tracing::debug!("autofill report ignored");
            return;
        };
        // The kind of report only (the Debug of an event shows no values).
        tracing::debug!(?event, "autofill report");
        let Some((url, private)) = self.tabs.active().map(|t| (t.url.clone(), t.private)) else { return };
        // Private browsing saves nothing new.
        if private && matches!(event, formfill::Event::Submit { .. }) {
            return;
        }
        let passwords = self.passwords.borrow();
        let env = Env { config: &self.config, url: &url, vault: passwords.vault() };
        self.autofill.page_event(&env, view, event);
        drop(passwords);
        self.kit.invalidate();
    }

    /// A tab's page changed.
    pub(super) fn autofill_navigated(&mut self, view: ViewId, url: &str) {
        self.autofill.navigated(&self.config, view, url);
    }

    /// The suggestions as the kit shows them, placed in the window.
    pub(crate) fn autofill_popup_view(&self) -> Option<PopupView> {
        let p = self.autofill.popup.as_ref()?;
        let tab = self.tabs.active().filter(|t| t.view == p.view)?;
        let factor = 1.2_f32.powf(tab.zoom as f32);
        let origin = self.page_rect().origin;
        let [x, y, w, h] = p.rect;
        Some(PopupView {
            anchor: [origin.x + x * factor, origin.y + y * factor, w * factor, h * factor],
            category: p.category,
            rows: p.rows.clone(),
            selected: p.selected,
            note: p.note,
        })
    }

    pub(crate) fn autofill_prompt_view(&self) -> Option<PromptView> {
        let url = self.tabs.active().map(|t| t.url.clone()).unwrap_or_default();
        let passwords = self.passwords.borrow();
        let env = Env { config: &self.config, url: &url, vault: passwords.vault() };
        self.autofill.prompt_view(&env)
    }

    pub(super) fn autofill_choose(&mut self, i: usize) {
        let Some(url) = self.tabs.active().map(|t| t.url.clone()) else { return };
        let passwords = self.passwords.borrow();
        let env = Env { config: &self.config, url: &url, vault: passwords.vault() };
        let reaction = self.autofill.choose(&env, i);
        drop(passwords);
        self.autofill_reaction(reaction);
    }

    pub(super) fn autofill_verify(&mut self) {
        let Some(url) = self.tabs.active().map(|t| t.url.clone()) else { return };
        let passwords = self.passwords.borrow();
        let env = Env { config: &self.config, url: &url, vault: passwords.vault() };
        let reaction = self.autofill.verify(&env);
        drop(passwords);
        self.autofill_reaction(reaction);
    }

    pub(super) fn autofill_save(&mut self) {
        let mut passwords = self.passwords.borrow_mut();
        let Some(vault) = passwords.vault_mut() else { return };
        let reaction = self.autofill.accept(vault);
        drop(passwords);
        self.autofill_reaction(reaction);
    }

    /// "Not Now", the close button, Esc: the prompt or, else, the suggestions go.
    pub(super) fn autofill_dismiss(&mut self) {
        if self.autofill.has_prompt() {
            self.autofill.dismiss_prompt();
        } else {
            self.autofill.popup = None;
        }
    }

    pub(super) fn autofill_never(&mut self) {
        let reaction = self.autofill.never_for_site();
        self.autofill_reaction(reaction);
    }

    fn autofill_reaction(&mut self, reaction: Reaction) {
        match reaction {
            Reaction::Nothing | Reaction::Saved => {}
            // The script holds secrets: it is dropped (zeroized) as soon as the engine has it.
            Reaction::Fill { view, script } => self.engine.run_script(view, &script, false),
            Reaction::OpenPasswords => self.open_passwords(),
            Reaction::Manage(category) => {
                self.open_passwords();
                self.passwords_panel.show_category(match category {
                    FillCategory::Address => crate::passwords_panel::Category::Addresses,
                    FillCategory::Card => crate::passwords_panel::Category::Cards,
                });
            }
            Reaction::NeverFor(host) => {
                let sites = &mut self.config.autofill.sites_off;
                if !sites.iter().any(|s| s.eq_ignore_ascii_case(&host)) {
                    sites.push(host);
                    self.config_dirty_since.get_or_insert(Instant::now());
                }
            }
        }
    }

    /// Keys while the suggestions are open: Down and Up move the highlight, Return takes the
    /// highlighted row, Esc closes. Everything else goes on to the page (typing narrows the
    /// list). Returns whether the key was taken.
    pub(super) fn autofill_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        if self.autofill.popup.is_none() || self.modifiers.ctrl || self.modifiers.alt || self.modifiers.logo {
            return false;
        }
        let Some(Key::Named(name)) = input::key(event) else { return false };
        let Some(popup) = self.autofill.popup.as_mut() else { return false };
        match name.as_str() {
            "Escape" => self.autofill.popup = None,
            "Down" => popup.step(1),
            "Up" => popup.step(-1),
            "Enter" => match popup.selected {
                Some(i) => self.autofill_choose(i),
                None => return false,
            },
            _ => return false,
        }
        self.kit.invalidate();
        true
    }

    /// Every frame: suggestions and prompts belong to the tab in front; editing the address
    /// puts the suggestions away.
    pub(super) fn autofill_follow(&mut self) {
        let active = self.active_view();
        self.autofill.follow(active);
        if self.address_editing() {
            self.autofill.popup = None;
        }
        self.autofill.update(&self.config);
    }

    /// The vault was locked: nothing sensitive stays on screen.
    pub(super) fn autofill_locked(&mut self) {
        self.autofill.locked();
    }

    /// Capture aids (`--open=autofill-test,autofill-focus:ID,autofill-pick:N,…`): they drive the
    /// suggestions of a throwaway profile's test vault without the pointer.
    pub(super) fn autofill_aid(&mut self, what: &str) -> bool {
        let throwaway = std::env::var_os("AXION_PROFILE_DIR").is_some();
        match what {
            "autofill-test" if throwaway => {
                self.passwords.borrow_mut().seed_test_data();
                let mut passwords = self.passwords.borrow_mut();
                if let Some(vault) = passwords.vault_mut() {
                    let _ = vault.add(axion_vault::ItemData::Address(axion_vault::Address {
                        name: "Erika Mustermann".into(),
                        street: "Musterstraße 12a".into(),
                        city: "Beispielstadt".into(),
                        zip: "12345".into(),
                        country: "Germany".into(),
                        email: "erika.mustermann@example.com".into(),
                        phone: "+49 30 1234567".into(),
                    }));
                    let _ = vault.add(axion_vault::ItemData::Card(axion_vault::Card {
                        label: "Test Mastercard".into(),
                        cardholder: "Erika Mustermann".into(),
                        number: "5555 5555 5555 4444".into(),
                        expiry: "03/31".into(),
                        cvc: String::new(),
                    }));
                }
            }
            "autofill-down" => {
                if let Some(p) = self.autofill.popup.as_mut() {
                    p.step(1);
                }
            }
            "autofill-enter" => {
                if let Some(i) = self.autofill.popup.as_ref().and_then(|p| p.selected) {
                    self.autofill_choose(i);
                }
            }
            "autofill-verify" if throwaway => {
                self.autofill.set_password(crate::passwords::TEST_PASSWORD);
                self.autofill_verify();
            }
            "autofill-save" => self.autofill_save(),
            "autofill-never" => self.autofill_never(),
            other => {
                let id = |text: &str| serde_json::to_string(text).unwrap_or_default();
                let Some(view) = self.active_view() else { return false };
                self.engine.set_focus(view, true);
                if let Some(field) = other.strip_prefix("autofill-focus:") {
                    // A focus the page script takes for the user's: the engine raises it.
                    // "inner.ID": a field of the page's same-origin frame.
                    let script = match field.strip_prefix("inner.") {
                        Some(inner) => format!(
                            "document.querySelector('iframe').contentDocument.getElementById({}).focus();",
                            id(inner)
                        ),
                        None => format!("document.getElementById({}).focus();", id(field)),
                    };
                    self.engine.run_script(view, &script, false);
                } else if let Some(form) = other.strip_prefix("autofill-submit:") {
                    self.engine.run_script(
                        view,
                        &format!("document.getElementById({}).requestSubmit();", id(form)),
                        false,
                    );
                } else if let Some(n) = other.strip_prefix("autofill-pick:") {
                    if let Ok(n) = n.parse::<usize>() {
                        self.autofill_choose(n);
                    }
                } else {
                    return false;
                }
            }
        }
        true
    }
}
