//! Cosmetic filtering per frame, for frontends that apply it with a script of their own (the
//! Apple apps; the desktop uses [`Shields::page_script`]).
//!
//! The engine hands out, per frame address, the selectors to hide, the procedural filters
//! (`:has-text()`, `:upward()`, ...) with their actions, the scriptlets to inject, and the
//! exceptions that generic hiding must honour. Generic hiding is lazy: the page's script
//! collects the classes and ids in use and asks [`Shields::generic_selectors`] for the selectors
//! that matter for exactly those.

use std::collections::HashSet;

use crate::{Level, Shields, read, wrap_scriptlets};

/// What the cosmetic filters say about one frame. Lists are sorted, so equal input gives equal
/// output (the engine's sets have no order).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameResources {
    /// CSS selectors to hide (`display: none !important`).
    pub hide_selectors: Vec<String>,
    /// JSON-encoded procedural filters, each `{"selector": [{"type", "arg"}...], "action"?}`.
    pub procedural_actions: Vec<String>,
    /// Class and id selectors generic hiding must not hide (pass them back to
    /// [`Shields::generic_selectors`]).
    pub exceptions: Vec<String>,
    /// Scriptlets, ready to run in the page's own world (already in their wrapper).
    pub injected_script: String,
    /// Generic hiding is off for this frame (a `$generichide` exception). Never set on
    /// Aggressive, which hides generically everywhere.
    pub generichide: bool,
}

impl FrameResources {
    /// Nothing to hide and nothing to inject (generic hiding may still apply).
    pub fn is_empty(&self) -> bool {
        self.hide_selectors.is_empty()
            && self.procedural_actions.is_empty()
            && self.injected_script.is_empty()
    }
}

fn sorted(set: HashSet<String>) -> Vec<String> {
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort_unstable();
    list
}

impl Shields {
    /// The cosmetic resources of the frame at `frame_url` (the tab's top-level page is
    /// `page_url`, whose site decides the level). `None` when Shields is off for the page or
    /// `shields.hide_ad_elements` is off.
    pub fn frame_resources(&self, frame_url: &str, page_url: &str) -> Option<FrameResources> {
        let level_url = if page_url.is_empty() { frame_url } else { page_url };
        let level = self.level(level_url);
        if level == Level::Off || !read(&self.settings).hide_ad_elements {
            return None;
        }
        let found = self.engines().network.url_cosmetic_resources(frame_url);
        Some(FrameResources {
            hide_selectors: sorted(found.hide_selectors),
            procedural_actions: sorted(found.procedural_actions),
            exceptions: sorted(found.exceptions),
            injected_script: if found.injected_script.is_empty() {
                String::new()
            } else {
                wrap_scriptlets(&found.injected_script)
            },
            // Aggressive ignores the sites' `$generichide` opt-outs.
            generichide: found.generichide && level != Level::Aggressive,
        })
    }

    /// The generic hide selectors that matter for a frame with these `classes` and `ids` in
    /// use, minus the frame's `exceptions` (from [`Shields::frame_resources`]). Empty when
    /// Shields or hiding is off for the page.
    pub fn generic_selectors(
        &self,
        page_url: &str,
        classes: &[String],
        ids: &[String],
        exceptions: &[String],
    ) -> Vec<String> {
        if self.level(page_url) == Level::Off || !read(&self.settings).hide_ad_elements {
            return Vec::new();
        }
        let exceptions: HashSet<String> = exceptions.iter().cloned().collect();
        let mut out = self.engines().network.hidden_class_id_selectors(classes, ids, &exceptions);
        out.sort_unstable();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    const RULES: &str = "##.banner-ad\n\
        news.site##.ad-slot\n\
        news.site##.promo:has-text(Sponsored)\n\
        news.site##+js(set-constant, adsBlocked, true)\n\
        quiet.site#@#.banner-ad\n\
        @@||nogeneric.site^$generichide\n";

    fn shields() -> std::sync::Arc<Shields> {
        Shields::with_rules(RULES, Settings::default())
    }

    #[test]
    fn a_frame_gets_its_selectors_procedural_filters_and_scriptlets() {
        let s = shields();
        let page = "https://news.site/story";
        let found = s.frame_resources(page, page).expect("on");
        assert!(found.hide_selectors.contains(&".ad-slot".to_owned()), "{found:?}");
        assert_eq!(found.procedural_actions.len(), 1, "{found:?}");
        assert!(found.procedural_actions[0].contains("has-text"), "{found:?}");
        assert!(found.injected_script.starts_with("try{(function(){const scriptletGlobals"), "{found:?}");
        assert!(found.injected_script.contains("adsBlocked"));
        assert!(!found.generichide);
        // A site without rules of its own has nothing specific.
        let other = s.frame_resources("https://other.org/", "https://other.org/").expect("on");
        assert!(other.is_empty(), "{other:?}");
    }

    #[test]
    fn generic_hiding_is_lazy_and_honours_exceptions() {
        let s = shields();
        let page = "https://news.site/story";
        let classes = vec!["banner-ad".to_owned(), "article".to_owned()];
        assert_eq!(s.generic_selectors(page, &classes, &[], &[]), vec![".banner-ad".to_owned()]);
        let quiet = "https://quiet.site/";
        let found = s.frame_resources(quiet, quiet).expect("on");
        assert!(found.exceptions.contains(&".banner-ad".to_owned()), "{found:?}");
        assert!(s.generic_selectors(quiet, &classes, &[], &found.exceptions).is_empty());
        assert!(s.generic_selectors(page, &[], &[], &[]).is_empty());
    }

    #[test]
    fn levels_and_settings_switch_it_off_and_aggressive_ignores_generichide() {
        let s = shields();
        let page = "https://nogeneric.site/";
        assert!(s.frame_resources(page, page).expect("on").generichide);
        s.set_site_level("nogeneric.site", Some(Level::Aggressive));
        assert!(!s.frame_resources(page, page).expect("on").generichide);
        s.set_site_level("nogeneric.site", Some(Level::Off));
        assert!(s.frame_resources(page, page).is_none());
        assert!(s.generic_selectors(page, &["banner-ad".to_owned()], &[], &[]).is_empty());
        let hidden_off =
            Shields::with_rules(RULES, Settings { hide_ad_elements: false, ..Settings::default() });
        assert!(hidden_off.frame_resources("https://news.site/", "https://news.site/").is_none());
    }

    #[test]
    fn a_frame_of_another_site_is_third_party_to_the_page() {
        let s = shields();
        s.set_site_level("embed.example", Some(Level::Off));
        // The page decides the level, the frame's address decides the rules.
        let found = s.frame_resources("https://news.site/embed", "https://other.org/").expect("on");
        assert!(found.hide_selectors.contains(&".ad-slot".to_owned()));
        assert!(s.frame_resources("https://news.site/embed", "https://embed.example/").is_none());
    }
}
