//! `axion://warning/`: the Safe Browsing interstitial. A full page, in the same style as Axion's
//! other pages with a red tone, shown instead of a page that is on a list of phishing, malware
//! or unwanted-software sites (or, gently, of a deceptive address). What it shows travels in its
//! own address (see `axion_safebrowsing::page`); its buttons post `back`, `proceed` and `report`.
//! Nothing is sent anywhere: "Report a false positive" opens the list's issue tracker in a tab.

use axion_i18n::tr;

pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("Safe Browsing")),
        // Headlines and explanations, per kind.
        s("title_phishing", tr("Deceptive site ahead")),
        s(
            "body_phishing",
            tr(
                "Attackers on {host} may trick you into doing something dangerous, like entering your password or credit card number. The site is on a list of known phishing sites.",
            ),
        ),
        s("title_malware", tr("Malware site ahead")),
        s(
            "body_malware",
            tr(
                "{host} is on a list of sites that spread malware. Programs from it can harm your computer or steal your information.",
            ),
        ),
        s("title_unwanted", tr("Unwanted software ahead")),
        s(
            "body_unwanted",
            tr(
                "{host} is on a list of sites that push unwanted software. It may change your settings or slow your computer down without telling you.",
            ),
        ),
        s("title_deceptive", tr("This address may be deceptive")),
        s(
            "body_deceptive",
            tr(
                "This address starts with \"{matched}\", but that is only a user name: the page you would open is on {host}.",
            ),
        ),
        s("title_lookalike", tr("This address looks like another site")),
        s(
            "body_lookalike",
            tr(
                "The name {host} is written to look like another site. Check the address before you enter anything.",
            ),
        ),
        s(
            "body_lookalike_site",
            tr(
                "The name {host} is written to look like {matched}. Check the address before you enter anything.",
            ),
        ),
        // Buttons.
        s("Back to safety", tr("Back to safety")),
        s("Details", tr("Details")),
        s("Hide details", tr("Hide details")),
        s("Visit this site anyway", tr("Visit this site anyway")),
        s("Continue anyway", tr("Continue anyway")),
        s("Report a false positive", tr("Report a false positive")),
        s("Cancel", tr("Cancel")),
        s("Visit {host}", tr("Visit {host}")),
        s("Always allow this site", tr("Always allow this site")),
        s(
            "confirm_visit",
            tr("Only continue if you trust {host}. It may steal your information or harm your computer."),
        ),
        // Details.
        s("Address", tr("Address")),
        s("Matched entry", tr("Matched entry")),
        s("List", tr("List")),
        s("List updated", tr("List updated")),
        s("Why is this blocked?", tr("Why is this blocked?")),
        s(
            "why_list",
            tr(
                "The address is on a Safe Browsing list stored on this computer. Axion compares addresses with the list here; the address was not sent anywhere.",
            ),
        ),
        s(
            "why_heuristic",
            tr(
                "This is a check Axion makes on the address itself, without any list. Nothing was sent anywhere.",
            ),
        ),
    ]
}
