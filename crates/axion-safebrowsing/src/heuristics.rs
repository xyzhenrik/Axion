//! Local, conservative checks that need no list: addresses made to look like another site.
//! They only ever produce a gentle warning the user can click through, never a block.
//!
//! - **Credentials that look like a host** (`https://paypal.com@evil.example/`): the part
//!   before the `@` is a user name, the real host is after it.
//! - **Mixed scripts**: a name label mixing Latin with Cyrillic or Greek letters (`pаypal`
//!   with a Cyrillic `а`), which no honest site needs.
//! - **Lookalikes of well-known sites**: a name whose letters, with look-alike Cyrillic, Greek
//!   and accented Latin letters replaced by their plain Latin twins, spell one of the
//!   [`TOP_SITES`] while the name itself is not that site.

use url::Url;

/// Well-known sites (mostly the ones phishing pretends to be) that lookalikes are compared
/// with: registrable domains.
pub const TOP_SITES: &[&str] = &[
    "google.com",
    "google.de",
    "youtube.com",
    "facebook.com",
    "messenger.com",
    "instagram.com",
    "whatsapp.com",
    "twitter.com",
    "x.com",
    "linkedin.com",
    "microsoft.com",
    "live.com",
    "outlook.com",
    "office.com",
    "microsoftonline.com",
    "apple.com",
    "icloud.com",
    "amazon.com",
    "amazon.de",
    "amazon.co.uk",
    "paypal.com",
    "paypal.de",
    "ebay.com",
    "ebay.de",
    "netflix.com",
    "spotify.com",
    "github.com",
    "gitlab.com",
    "bitbucket.org",
    "stackoverflow.com",
    "wikipedia.org",
    "yahoo.com",
    "bing.com",
    "duckduckgo.com",
    "reddit.com",
    "twitch.tv",
    "tiktok.com",
    "telegram.org",
    "discord.com",
    "zoom.us",
    "slack.com",
    "atlassian.com",
    "dropbox.com",
    "adobe.com",
    "docusign.com",
    "salesforce.com",
    "cloudflare.com",
    "godaddy.com",
    "wordpress.com",
    "mozilla.org",
    "brave.com",
    "proton.me",
    "protonmail.com",
    "gmail.com",
    "web.de",
    "gmx.net",
    "gmx.de",
    "t-online.de",
    "telekom.de",
    "vodafone.de",
    "o2online.de",
    "ionos.de",
    "dhl.com",
    "dhl.de",
    "ups.com",
    "fedex.com",
    "dpd.de",
    "coinbase.com",
    "binance.com",
    "kraken.com",
    "blockchain.com",
    "metamask.io",
    "bankofamerica.com",
    "chase.com",
    "wellsfargo.com",
    "citi.com",
    "americanexpress.com",
    "capitalone.com",
    "hsbc.com",
    "barclays.co.uk",
    "santander.com",
    "ing.com",
    "ing.de",
    "commerzbank.de",
    "sparkasse.de",
    "postbank.de",
    "deutsche-bank.de",
    "dkb.de",
    "volksbank.de",
    "n26.com",
    "revolut.com",
    "wise.com",
    "booking.com",
    "airbnb.com",
    "uber.com",
    "walmart.com",
    "target.com",
    "bestbuy.com",
    "alibaba.com",
    "aliexpress.com",
    "steampowered.com",
    "epicgames.com",
    "roblox.com",
    "playstation.com",
    "xbox.com",
    "nintendo.com",
    "samsung.com",
];

/// The letter a look-alike character stands for, if it is one.
fn plain_twin(c: char) -> Option<char> {
    Some(match c {
        // Cyrillic
        'а' => 'a',
        'в' => 'b',
        'с' => 'c',
        'ԁ' => 'd',
        'е' => 'e',
        'һ' => 'h',
        'і' => 'i',
        'ј' => 'j',
        'к' => 'k',
        'ӏ' => 'l',
        'м' => 'm',
        'н' => 'h',
        'о' => 'o',
        'р' => 'p',
        'ԛ' => 'q',
        'г' => 'r',
        'ѕ' => 's',
        'т' => 't',
        'ս' => 'u',
        'ѵ' => 'v',
        'ԝ' => 'w',
        'х' => 'x',
        'у' => 'y',
        'ᴢ' => 'z',
        // Greek
        'α' => 'a',
        'β' => 'b',
        'ε' => 'e',
        'ι' => 'i',
        'κ' => 'k',
        'ο' => 'o',
        'ρ' => 'p',
        'τ' => 't',
        'υ' => 'u',
        'ν' => 'v',
        'χ' => 'x',
        'γ' => 'y',
        // Latin with marks, and letters shaped like others
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'š' | 'ś' => 's',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ž' | 'ź' | 'ż' => 'z',
        'ɡ' => 'g',
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
}

fn script_of(c: char) -> Option<Script> {
    match c {
        'a'..='z' | 'A'..='Z' | '\u{00C0}'..='\u{024F}' => Some(Script::Latin),
        '\u{0400}'..='\u{052F}' => Some(Script::Cyrillic),
        '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' => Some(Script::Greek),
        _ => None,
    }
}

/// The text of a host name with the look-alike letters replaced.
fn skeleton(unicode_host: &str) -> String {
    unicode_host.chars().map(|c| plain_twin(c).unwrap_or(c)).collect()
}

/// What a lookalike check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// `user` in `https://user@host/` reads like a host name.
    HostInUserInfo(String),
    /// A label of the name mixes Latin letters with Cyrillic or Greek ones.
    MixedScripts(String),
    /// The name is made to read like this well-known site.
    Lookalike(String),
}

/// Looks at an `http(s)` address. `None`: nothing suspicious.
pub fn check(url: &str) -> Option<Finding> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if let Some(user) = host_in_user_info(&parsed) {
        return Some(Finding::HostInUserInfo(user));
    }
    let host = parsed.host_str()?;
    if host.starts_with('[') {
        return None;
    }
    let (unicode, _) = idna::domain_to_unicode(host);
    if unicode.is_ascii() {
        return None;
    }
    if unicode.split('.').any(mixes_scripts) {
        return Some(Finding::MixedScripts(unicode));
    }
    let plain = skeleton(&unicode);
    if plain != unicode {
        for top in TOP_SITES {
            if plain == *top || plain.strip_suffix(top).is_some_and(|rest| rest.ends_with('.')) {
                return Some(Finding::Lookalike((*top).to_owned()));
            }
        }
    }
    None
}

/// The user name of an address when it reads like a host name (`paypal.com`, with or without a
/// `:password`), and the real host is another.
fn host_in_user_info(url: &Url) -> Option<String> {
    let user = url.username();
    if user.is_empty() {
        return None;
    }
    let user: String = url::form_urlencoded::parse(user.as_bytes()).map(|(k, _)| k.into_owned()).collect();
    let user = if user.is_empty() { url.username().to_owned() } else { user };
    let looks_like_host = user.contains('.')
        && !user.contains(char::is_whitespace)
        && user
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
        && user.split('.').all(|l| !l.is_empty());
    (looks_like_host && url.host_str().is_some_and(|h| !h.eq_ignore_ascii_case(&user))).then_some(user)
}

/// Whether one label has letters of Latin and of Cyrillic or Greek.
fn mixes_scripts(label: &str) -> bool {
    let mut seen: [bool; 3] = [false; 3];
    for s in label.chars().filter_map(script_of) {
        seen[s as usize] = true;
    }
    seen[Script::Latin as usize] && (seen[Script::Cyrillic as usize] || seen[Script::Greek as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_that_look_like_a_host() {
        assert_eq!(
            check("https://paypal.com@evil.example/login"),
            Some(Finding::HostInUserInfo("paypal.com".into()))
        );
        assert_eq!(
            check("http://www.bank.de:secret@evil.example/"),
            Some(Finding::HostInUserInfo("www.bank.de".into()))
        );
        // A plain user name, an e-mail-ish name without a TLD and ordinary pages are fine.
        assert_eq!(check("https://alice@example.com/"), None);
        assert_eq!(check("https://alice:pw@example.com/"), None);
        assert_eq!(check("https://example.com/path@x.y"), None);
        // The "user" is the real host: nothing is hidden.
        assert_eq!(check("https://example.com@example.com/"), None);
    }

    #[test]
    fn mixed_scripts_are_flagged() {
        // Cyrillic 'а' (U+0430) inside a Latin name.
        assert!(matches!(check("https://p\u{0430}ypal.example/"), Some(Finding::MixedScripts(_))));
        // Greek omicron inside Latin.
        assert!(matches!(check("https://g\u{03BF}ogle.example/"), Some(Finding::MixedScripts(_))));
    }

    #[test]
    fn lookalikes_of_known_sites_are_flagged() {
        // Cyrillic letters with a Latin one: mixed scripts.
        assert!(check("https://\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}l.com/").is_some());
        // All Cyrillic: one script, so only the lookalike check catches it (аррӏе.com).
        assert_eq!(check("https://xn--80ak6aa92e.com/"), Some(Finding::Lookalike("apple.com".into())));
        assert_eq!(check("https://paypál.com/"), Some(Finding::Lookalike("paypal.com".into())));
        assert_eq!(check("https://login.paypál.com/"), Some(Finding::Lookalike("paypal.com".into())));
        assert!(check("https://g\u{043E}\u{043E}gle.com/").is_some());
    }

    #[test]
    fn honest_international_names_pass() {
        assert_eq!(check("https://bücher.example/"), None);
        assert_eq!(check("https://пример.рф/"), None);
        assert_eq!(check("https://例え.jp/"), None);
        assert_eq!(check("https://münchen.de/"), None);
        assert_eq!(check("https://www.google.com/"), None);
        assert_eq!(check("ftp://paypal.com@evil.example/"), None);
    }
}
