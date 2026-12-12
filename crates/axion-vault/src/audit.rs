//! Password security recommendations (Passwords › Security): weak, reused and commonly used
//! passwords. Everything is computed here, on the unlocked items in memory; no password (nor a
//! hash of one) ever leaves the device or is written anywhere.

use std::collections::HashMap;

use crate::item::{Item, ItemData};

/// What is wrong with a login's password.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Issues {
    /// Too short, or too simple for its length.
    pub weak: bool,
    /// Other saved logins (of other sites) use the same password.
    pub reused: bool,
    /// One of the passwords attackers try first (a short built-in list).
    pub common: bool,
}

impl Issues {
    pub fn any(self) -> bool {
        self.weak || self.reused || self.common
    }
}

/// When a password counts as weak (`passwords.weak_length` / `strong_length`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Shorter than this: weak.
    pub weak_length: usize,
    /// Shorter than this: weak unless it mixes three kinds of characters.
    pub strong_length: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self { weak_length: 8, strong_length: 12 }
    }
}

/// Passwords from the top of public lists of the most used ones (lower case). A password on it
/// can be guessed in a few tries whatever its length.
const COMMON: &[&str] = &[
    "123456",
    "123456789",
    "12345678",
    "12345",
    "1234567",
    "1234567890",
    "123123",
    "000000",
    "111111",
    "654321",
    "666666",
    "121212",
    "112233",
    "123321",
    "password",
    "password1",
    "password123",
    "passwort",
    "qwerty",
    "qwertz",
    "qwerty123",
    "qwertyuiop",
    "1q2w3e4r",
    "1qaz2wsx",
    "abc123",
    "iloveyou",
    "admin",
    "welcome",
    "monkey",
    "dragon",
    "letmein",
    "football",
    "baseball",
    "sunshine",
    "princess",
    "master",
    "shadow",
    "superman",
    "trustno1",
    "hallo",
    "hallo123",
    "geheim",
    "schatz",
    "login",
    "starwars",
    "asdfgh",
    "asdfghjkl",
    "zaq12wsx",
    "michael",
    "secret",
];

/// Whether `password` is weak under `policy`.
pub fn is_weak(password: &str, policy: Policy) -> bool {
    let length = password.chars().count();
    if length < policy.weak_length {
        return true;
    }
    if length >= policy.strong_length {
        return false;
    }
    let kinds = [
        password.chars().any(|c| c.is_lowercase()),
        password.chars().any(|c| c.is_uppercase()),
        password.chars().any(|c| c.is_ascii_digit()),
        password.chars().any(|c| !c.is_alphanumeric()),
    ];
    kinds.iter().filter(|&&k| k).count() < 3
}

/// Whether `password` is on the list of the most used ones.
pub fn is_common(password: &str) -> bool {
    let lower = password.to_lowercase();
    COMMON.contains(&lower.as_str())
}

/// The issues of every login with any, by item id. Items without a password are skipped.
pub fn audit(items: &[Item], policy: Policy) -> HashMap<String, Issues> {
    // Logins per password: reuse is the same password saved for more than one site.
    let mut by_password: HashMap<&str, Vec<String>> = HashMap::new();
    for item in items {
        if let ItemData::Login(l) = &item.data
            && !l.password.is_empty()
        {
            let site =
                crate::site::registrable(&l.site).unwrap_or_else(|| crate::site::display_host(&l.site));
            by_password.entry(l.password.as_str()).or_default().push(site);
        }
    }
    let mut out = HashMap::new();
    for item in items {
        let ItemData::Login(l) = &item.data else { continue };
        if l.password.is_empty() {
            continue;
        }
        let sites = by_password.get(l.password.as_str()).map_or(&[][..], Vec::as_slice);
        let reused = sites.iter().any(|s| *s != sites[0]);
        let issues = Issues { weak: is_weak(&l.password, policy), reused, common: is_common(&l.password) };
        if issues.any() {
            out.insert(item.id.clone(), issues);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Login;

    fn login(id: &str, site: &str, password: &str) -> Item {
        Item {
            id: id.into(),
            data: ItemData::Login(Login {
                site: site.into(),
                username: "me".into(),
                password: password.into(),
                notes: String::new(),
            }),
            created: 0,
            modified: 0,
        }
    }

    #[test]
    fn weak_short_and_simple_passwords() {
        let policy = Policy::default();
        assert!(is_weak("abc", policy));
        assert!(is_weak("abcdefghij", policy), "one kind of character, under 12");
        assert!(!is_weak("Abcdefgh1j", policy), "three kinds");
        assert!(!is_weak("abcdefghijklmnop", policy), "long enough");
    }

    #[test]
    fn reuse_across_sites_and_common_passwords() {
        let items = [
            login("a", "https://a.example.com", "Same-Pass-123"),
            login("b", "https://b.example.org", "Same-Pass-123"),
            login("c", "https://login.example.com", "Other-Pass-456"),
            login("d", "https://www.example.com", "Other-Pass-456"),
            login("e", "https://e.example.net", "Password1"),
            login("f", "https://f.example.net", "Strong-And-Unique-789"),
        ];
        let issues = audit(&items, Policy::default());
        assert!(issues["a"].reused && issues["b"].reused);
        // The same site under two hosts is not reuse.
        assert!(!issues.contains_key("c") && !issues.contains_key("d"));
        assert!(issues["e"].common);
        assert!(!issues.contains_key("f"));
    }
}
