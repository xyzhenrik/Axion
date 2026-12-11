//! Private browsing while locked (Safari, iPadOS 26): the page area shows a grey lock,
//! “Private Browsing” is locked and an Unlock button. Unlock brings up an alert that asks for
//! the account password, where Safari asks for Touch ID.
//!
//! This is the state; the kit draws it (`browser/screens/lock.rs`): the cover, an opaque card
//! over the page (nothing of a locked page shows), and the alert. The alert also comes up on its
//! own (no cover) when something needs the private tabs unlocked from the normal tabs (a tab
//! dragged into the private ones).

use axion_compositor::Rect as Frame;
use axion_i18n::tr;

#[derive(Default)]
pub struct LockScreen {
    /// The page area the cover lies on (logical px), while locked.
    cover: Option<Frame>,
    alert_open: bool,
    /// The account whose password unlocks.
    account: String,
    /// What the password field holds.
    password: zeroize::Zeroizing<String>,
    /// Why the last try failed.
    error: Option<String>,
}

impl LockScreen {
    /// Names the account whose password unlocks.
    pub fn set_account(&mut self, name: &str) {
        name.clone_into(&mut self.account);
    }

    pub fn account(&self) -> &str {
        &self.account
    }

    pub fn is_alert_open(&self) -> bool {
        self.alert_open
    }

    /// The cover's place, while locked.
    pub fn cover(&self) -> Option<Frame> {
        self.cover
    }

    /// Shows the locked view in `page` (logical px), or hides it (and its alert).
    pub fn show(&mut self, page: Option<Frame>) {
        self.cover = page;
        if page.is_none() {
            self.close_alert();
        }
    }

    /// Opens the password alert (over the cover, or on its own).
    pub fn open_alert(&mut self) {
        self.alert_open = true;
        self.error = None;
        self.password.clear();
    }

    pub fn close_alert(&mut self) {
        self.alert_open = false;
        self.error = None;
        self.password.clear();
    }

    /// The password typed so far.
    pub fn password(&self) -> &str {
        &self.password
    }

    /// What the kit's field holds now.
    pub fn set_password(&mut self, text: &str) {
        if text != self.password.as_str() {
            self.password.clear();
            self.password.push_str(text);
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn wrong_password(&mut self) {
        self.show_error(tr("Wrong password"));
    }

    /// Shows why unlocking failed (and clears the field).
    pub fn show_error(&mut self, message: &str) {
        self.error = Some(message.to_owned());
        self.password.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alert_forgets_the_password_and_the_error() {
        let mut lock = LockScreen::default();
        lock.show(Some(Frame::new(0.0, 50.0, 800.0, 600.0)));
        lock.open_alert();
        lock.set_password("secret");
        lock.wrong_password();
        assert_eq!(lock.password(), "");
        assert!(lock.error().is_some());
        lock.set_password("again");
        lock.show(None);
        assert!(!lock.is_alert_open() && lock.password().is_empty() && lock.error().is_none());
    }
}
