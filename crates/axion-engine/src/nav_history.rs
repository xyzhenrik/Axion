//! What an unloaded (discarded) tab keeps of its page, and how it gets it back: the
//! back/forward list, the scroll position, the zoom and (opt-in, memory only) the form contents.
//!
//! # Why a list held by Axion
//!
//! Chromium has no way to give a new page a back/forward list from outside: CEF only reads
//! the list (`CefBrowserHost::GetNavigationEntries`), the DevTools protocol has no
//! `setNavigationHistory`, and Chrome's own session restore uses internal serialized entries
//! CEF does not expose. The tab hand-off of older versions rebuilt the list by loading every
//! entry again and then going back: that loads (and runs) each page of the list once more,
//! costs memory and network right when the tab is shown, and stalls on any page that never
//! finishes loading. Faking entries with `history.pushState` would leave entries whose
//! document is not theirs.
//!
//! So a restored tab loads only the entry it showed. The entries before and after it stay
//! with Axion ([`RestoredHistory`]): while Chromium's own list can go back (or forward) it
//! does; at its first (last) entry, Back (Forward) loads Axion's next entry, and once that
//! page has committed, Chromium's list is cut to that one entry (`Page.resetNavigationHistory`)
//! and the pages it held move to Axion's list on the other side. The whole list (Axion's part,
//! then Chromium's, then Axion's again) is always the one the tab had, in order. What is not
//! kept: the per-entry state of entries that left Chromium's list (their scroll position,
//! their back/forward cache).

/// One entry of a back/forward list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavEntry {
    pub url: String,
    pub title: String,
}

/// A whole back/forward list: oldest first, `current` indexes the entry shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavHistory {
    pub entries: Vec<NavEntry>,
    pub current: usize,
}

impl NavHistory {
    /// `None` for an empty list; `current` is clamped into it.
    pub fn new(entries: Vec<NavEntry>, current: usize) -> Option<Self> {
        if entries.is_empty() {
            return None;
        }
        let current = current.min(entries.len() - 1);
        Some(Self { entries, current })
    }

    pub fn current_entry(&self) -> Option<&NavEntry> {
        self.entries.get(self.current)
    }

    /// Keeps at most `max` entries (at least the current one): the entries farthest from the
    /// current one go first, older ones before newer ones at the same distance.
    pub fn limit(&mut self, max: usize) {
        let max = max.max(1);
        while self.entries.len() > max {
            let before = self.current;
            let after = self.entries.len() - 1 - self.current;
            if before >= after && before > 0 {
                self.entries.remove(0);
                self.current -= 1;
            } else {
                self.entries.pop();
            }
        }
    }

    /// Only the entries a page can be loaded from again (web, file and Axion's own pages); a
    /// list that keeps none but the current entry is no list.
    pub fn without_unloadable(mut self) -> Option<Self> {
        let current = self.entries.get(self.current)?.clone();
        let mut index = 0;
        let mut kept = Vec::with_capacity(self.entries.len());
        for (i, e) in self.entries.drain(..).enumerate() {
            if i == self.current {
                index = kept.len();
                kept.push(e);
            } else if loadable(&e.url) {
                kept.push(e);
            }
        }
        debug_assert_eq!(kept.get(index), Some(&current));
        Self::new(kept, index)
    }
}

/// Whether an entry can be loaded again by its address alone.
fn loadable(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    !lower.is_empty()
        && !["javascript:", "data:", "blob:", "about:", "chrome-error:", "view-source:"]
            .iter()
            .any(|s| lower.starts_with(s))
}

/// What a discarded tab keeps of its page (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoreOptions {
    /// Keep the back/forward list.
    pub history: bool,
    /// At most this many entries of it.
    pub max_entries: usize,
    /// Keep the scroll position of the page shown.
    pub scroll: bool,
    /// Keep what was typed into the page's forms (memory only; never passwords, card numbers
    /// or one-time codes).
    pub forms: bool,
    /// Keep the zoom of the page.
    pub zoom: bool,
}

impl Default for RestoreOptions {
    fn default() -> Self {
        Self { history: true, max_entries: 50, scroll: true, forms: false, zoom: true }
    }
}

/// How a page of the main frame committed (see [`commit_kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commit {
    /// A new entry (a link, a typed address, a form): the forward entries go.
    New,
    /// A move within Chromium's list, a reload, or a redirect that replaced the entry.
    Kept,
}

/// What a commit of Chromium's transition type `raw` (`cef_transition_type_t`) does to the list.
pub fn commit_kind(raw: u32) -> Commit {
    const SOURCE_MASK: u32 = 0xFF;
    const RELOAD: u32 = 8;
    const FORWARD_BACK: u32 = 0x0100_0000;
    const CLIENT_REDIRECT: u32 = 0x4000_0000;
    if raw & FORWARD_BACK != 0 || raw & SOURCE_MASK == RELOAD || raw & CLIENT_REDIRECT != 0 {
        Commit::Kept
    } else {
        Commit::New
    }
}

/// A step of a restored tab that waits for its page to commit.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    /// The restored page itself.
    Restore,
    /// Back to Axion's nearest entry; `page` is Chromium's list when it started (all of it
    /// at or after the current entry).
    Back { page: Vec<NavEntry> },
    /// Forward to Axion's nearest entry; `page` is Chromium's list (all of it at or before
    /// the current entry).
    Forward { page: Vec<NavEntry> },
}

/// The part of a restored tab's back/forward list that Chromium's list does not hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoredHistory {
    /// Before Chromium's first entry, oldest first.
    back: Vec<NavEntry>,
    /// After Chromium's last entry, nearest first.
    forward: Vec<NavEntry>,
    pending: Option<Pending>,
}

impl RestoredHistory {
    /// The list of a tab that loads `history`'s current entry, and that address.
    pub fn restore(history: &NavHistory) -> Option<(Self, String)> {
        let url = history.current_entry()?.url.clone();
        let restored = Self {
            back: history.entries[..history.current].to_vec(),
            forward: history.entries[history.current + 1..].to_vec(),
            pending: Some(Pending::Restore),
        };
        Some((restored, url))
    }

    pub fn has_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn has_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Back at Chromium's first entry (`page` is Chromium's list): the address to load, or
    /// `None` when there is nothing before it or a step is still on its way.
    pub fn step_back(&mut self, page: &[NavEntry]) -> Option<String> {
        if self.pending.is_some() {
            return None;
        }
        let url = self.back.last()?.url.clone();
        self.pending = Some(Pending::Back { page: page.to_vec() });
        Some(url)
    }

    /// Forward at Chromium's last entry (see [`Self::step_back`]).
    pub fn step_forward(&mut self, page: &[NavEntry]) -> Option<String> {
        if self.pending.is_some() {
            return None;
        }
        let url = self.forward.first()?.url.clone();
        self.pending = Some(Pending::Forward { page: page.to_vec() });
        Some(url)
    }

    /// A page of the main frame committed. Returns whether Chromium's list is to be cut to
    /// that page (a step of ours arrived: the pages Chromium held moved to our list).
    pub fn committed(&mut self, kind: Commit) -> bool {
        match self.pending.take() {
            Some(Pending::Restore) => false,
            Some(Pending::Back { page }) => {
                self.back.pop();
                self.forward.splice(0..0, page);
                true
            }
            Some(Pending::Forward { page }) => {
                if !self.forward.is_empty() {
                    self.forward.remove(0);
                }
                self.back.extend(page);
                true
            }
            None => {
                if kind == Commit::New {
                    // A new page: like Chromium's own forward entries, ours go.
                    self.forward.clear();
                }
                false
            }
        }
    }

    /// Loading stopped: a step whose page never committed (stopped, refused) is dropped.
    pub fn load_ended(&mut self) {
        self.pending = None;
    }

    /// The tab's whole list, given Chromium's list and its current index.
    pub fn whole(&self, page: &[NavEntry], current: usize) -> Option<NavHistory> {
        let mut entries = self.back.clone();
        let current = entries.len() + current.min(page.len().saturating_sub(1));
        entries.extend_from_slice(page);
        entries.extend_from_slice(&self.forward);
        NavHistory::new(entries, current)
    }
}

/// The console message prefix of a scroll report (see [`scroll_probe_script`]).
pub(crate) const SCROLL_REPORT: &str = "\u{1}axion-restore:scroll:";
/// The console message prefix of a form report (see [`form_probe_script`]).
pub(crate) const FORM_REPORT: &str = "\u{1}axion-restore:form:";
/// Form reports larger than this are dropped (bytes).
pub(crate) const MAX_FORM_REPORT: usize = 256 * 1024;
/// Fields a form report holds at most.
const MAX_FIELDS: usize = 200;

/// Reports the page's scroll position, tagged with `nonce`.
pub(crate) fn scroll_probe_script(nonce: &str) -> String {
    format!(
        "console.debug('{SCROLL_REPORT}{nonce}:' + Math.round(window.scrollX) + ',' + Math.round(window.scrollY));"
    )
}

/// Reads a scroll report (without its prefix).
pub(crate) fn parse_scroll_report(report: &str, nonce: &str) -> Option<(f64, f64)> {
    let (x, y) = report.strip_prefix(nonce)?.strip_prefix(':')?.split_once(',')?;
    let (x, y): (f64, f64) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

/// Scrolls the page back to where it was.
pub(crate) fn scroll_script(x: f64, y: f64) -> String {
    format!("window.scrollTo({{left: {x:.0}, top: {y:.0}, behavior: 'instant'}});")
}

/// Reports the form fields the user changed (their value differs from the page's own):
/// `[index, tag, name, id, value]` each, `index` into the page's `input, textarea, select`.
/// Never password, hidden or file fields, nor fields for card data or one-time codes.
pub(crate) fn form_probe_script(nonce: &str) -> String {
    format!(
        "(function(){{try{{var out=[];var els=document.querySelectorAll('input,textarea,select');\
         var skip=['password','hidden','file','submit','button','reset','image'];\
         for(var i=0;i<els.length&&out.length<{MAX_FIELDS};i++){{var e=els[i];\
         var t=(e.type||'').toLowerCase();if(e.tagName==='INPUT'&&skip.indexOf(t)>=0)continue;\
         var ac=(e.getAttribute('autocomplete')||'').toLowerCase();\
         if(/cc-|one-time-code|password/.test(ac))continue;var v;\
         if(t==='checkbox'||t==='radio'){{if(e.checked===e.defaultChecked)continue;v=!!e.checked;}}\
         else if(e.tagName==='SELECT'){{var d=-1;for(var j=0;j<e.options.length;j++)\
         {{if(e.options[j].defaultSelected){{d=j;break;}}}}if(e.selectedIndex===d||(d<0&&e.selectedIndex===0))continue;\
         v=String(e.value);}}else{{if(e.value===e.defaultValue)continue;v=String(e.value);}}\
         out.push([i,e.tagName,e.name||'',e.id||'',v]);}}\
         if(out.length)console.debug('{FORM_REPORT}{nonce}:'+JSON.stringify(out));}}catch(_){{}}}})();"
    )
}

/// One field of a form report.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FormField {
    index: u64,
    tag: String,
    name: String,
    id: String,
    value: serde_json::Value,
}

/// Reads a form report (without its prefix): `None` unless it is one of ours and well formed.
pub(crate) fn parse_form_report(report: &str, nonce: &str) -> Option<Vec<FormField>> {
    if report.len() > MAX_FORM_REPORT {
        return None;
    }
    let json = report.strip_prefix(nonce)?.strip_prefix(':')?;
    let rows: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    let fields: Vec<FormField> = rows
        .into_iter()
        .take(MAX_FIELDS)
        .filter_map(|row| {
            let row = row.as_array()?;
            let [index, tag, name, id, value] = row.as_slice() else { return None };
            let value = match value {
                serde_json::Value::Bool(_) | serde_json::Value::String(_) => value.clone(),
                _ => return None,
            };
            Some(FormField {
                index: index.as_u64()?,
                tag: tag.as_str()?.to_owned(),
                name: name.as_str()?.to_owned(),
                id: id.as_str()?.to_owned(),
                value,
            })
        })
        .collect();
    (!fields.is_empty()).then_some(fields)
}

/// Puts the reported values back into the page's fields; a field whose tag, name or id
/// differs from the report's (the page changed) is left alone.
pub(crate) fn form_restore_script(fields: &[FormField]) -> String {
    let rows: Vec<serde_json::Value> =
        fields.iter().map(|f| serde_json::json!([f.index, f.tag, f.name, f.id, f.value])).collect();
    // serde_json's output is a valid JavaScript literal (it escapes U+2028 and U+2029 only
    // since ES2019 made them legal in strings, which every engine Chromium ships has).
    let data = serde_json::Value::Array(rows).to_string();
    format!(
        "(function(d){{try{{var els=document.querySelectorAll('input,textarea,select');\
         d.forEach(function(r){{var e=els[r[0]];if(!e||e.tagName!==r[1]||(e.name||'')!==r[2]\
         ||(e.id||'')!==r[3])return;if(typeof r[4]==='boolean'){{e.checked=r[4];}}else{{e.value=r[4];}}\
         e.dispatchEvent(new Event('input',{{bubbles:true}}));\
         e.dispatchEvent(new Event('change',{{bubbles:true}}));}});}}catch(_){{}}}})({data});"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(url: &str) -> NavEntry {
        NavEntry { url: url.into(), title: format!("t {url}") }
    }

    fn urls(h: &NavHistory) -> Vec<&str> {
        h.entries.iter().map(|e| e.url.as_str()).collect()
    }

    #[test]
    fn a_list_is_clamped_and_never_empty() {
        assert_eq!(NavHistory::new(Vec::new(), 0), None);
        let h = NavHistory::new(vec![e("a"), e("b")], 9).unwrap();
        assert_eq!(h.current, 1);
        assert_eq!(h.current_entry().unwrap().url, "b");
    }

    #[test]
    fn limiting_drops_the_farthest_entries_first() {
        let mut h = NavHistory::new(vec![e("1"), e("2"), e("3"), e("4"), e("5"), e("6")], 4).unwrap();
        h.limit(3);
        assert_eq!(urls(&h), ["4", "5", "6"]);
        assert_eq!(h.current_entry().unwrap().url, "5");
        let mut h = NavHistory::new(vec![e("1"), e("2"), e("3")], 0).unwrap();
        h.limit(0);
        assert_eq!(urls(&h), ["1"]);
        assert_eq!(h.current, 0);
    }

    #[test]
    fn unloadable_entries_are_dropped_but_never_the_current_one() {
        let h = NavHistory::new(vec![e("https://a/"), e("data:text/html,x"), e("about:blank")], 2).unwrap();
        let h = h.without_unloadable().unwrap();
        assert_eq!(urls(&h), ["https://a/", "about:blank"]);
        assert_eq!(h.current, 1);
    }

    #[test]
    fn transitions_tell_new_pages_from_moves_and_reloads() {
        assert_eq!(commit_kind(0), Commit::New);
        assert_eq!(commit_kind(1 | 0x0200_0000), Commit::New);
        assert_eq!(commit_kind(0x0100_0000), Commit::Kept);
        assert_eq!(commit_kind(8), Commit::Kept);
        assert_eq!(commit_kind(0x4000_0000), Commit::Kept);
    }

    /// Chromium's list as a test keeps it: entries and the current index.
    struct Chromium {
        list: Vec<NavEntry>,
        current: usize,
    }

    impl Chromium {
        fn load(&mut self, url: &str) {
            self.list.truncate(self.current + 1);
            self.list.push(e(url));
            self.current = self.list.len() - 1;
        }
        fn reset(&mut self) {
            self.list = vec![self.list[self.current].clone()];
            self.current = 0;
        }
    }

    /// Back as the engine does it: Chromium's own step, else ours.
    fn back(r: &mut RestoredHistory, c: &mut Chromium) {
        if c.current > 0 {
            c.current -= 1;
            assert!(!r.committed(Commit::Kept));
        } else if let Some(url) = r.step_back(&c.list) {
            c.load(&url);
            if r.committed(Commit::New) {
                c.reset();
            }
        }
    }

    fn forward(r: &mut RestoredHistory, c: &mut Chromium) {
        if c.current + 1 < c.list.len() {
            c.current += 1;
            assert!(!r.committed(Commit::Kept));
        } else if let Some(url) = r.step_forward(&c.list) {
            c.load(&url);
            if r.committed(Commit::New) {
                c.reset();
            }
        }
    }

    fn start(entries: &[&str], current: usize) -> (RestoredHistory, Chromium) {
        let h = NavHistory::new(entries.iter().map(|u| e(u)).collect(), current).unwrap();
        let (mut r, url) = RestoredHistory::restore(&h).unwrap();
        assert_eq!(url, entries[current]);
        let c = Chromium { list: vec![e(&url)], current: 0 };
        assert!(!r.committed(Commit::New), "the restored page itself keeps the list");
        (r, c)
    }

    fn whole(r: &RestoredHistory, c: &Chromium) -> (Vec<String>, usize) {
        let h = r.whole(&c.list, c.current).unwrap();
        (h.entries.iter().map(|e| e.url.clone()).collect(), h.current)
    }

    #[test]
    fn back_and_forward_walk_the_saved_list() {
        let (mut r, mut c) = start(&["a", "b", "c", "d"], 2);
        assert!(r.has_back() && r.has_forward());
        assert_eq!(whole(&r, &c), (vec!["a".into(), "b".into(), "c".into(), "d".into()], 2));
        back(&mut r, &mut c);
        assert_eq!(c.list, [e("b")]);
        assert_eq!(whole(&r, &c).1, 1);
        back(&mut r, &mut c);
        assert_eq!(c.list, [e("a")]);
        assert!(!r.has_back());
        back(&mut r, &mut c);
        assert_eq!(c.list, [e("a")], "nothing before the first entry");
        forward(&mut r, &mut c);
        forward(&mut r, &mut c);
        forward(&mut r, &mut c);
        assert_eq!(c.list, [e("d")]);
        assert!(!r.has_forward());
        assert_eq!(whole(&r, &c), (vec!["a".into(), "b".into(), "c".into(), "d".into()], 3));
    }

    #[test]
    fn pages_chromium_holds_move_to_our_list_in_order() {
        let (mut r, mut c) = start(&["a", "b", "c"], 1);
        // New pages after the restored one: Chromium's own list grows and our forward goes.
        c.load("x");
        assert!(!r.committed(Commit::New));
        assert!(!r.has_forward());
        c.load("y");
        r.committed(Commit::New);
        assert_eq!(whole(&r, &c), (vec!["a".into(), "b".into(), "x".into(), "y".into()], 3));
        // Back through Chromium's list, then into ours: its pages become our forward list.
        back(&mut r, &mut c);
        back(&mut r, &mut c);
        assert_eq!(c.current, 0);
        back(&mut r, &mut c);
        assert_eq!(c.list, [e("a")]);
        assert_eq!(whole(&r, &c), (vec!["a".into(), "b".into(), "x".into(), "y".into()], 0));
        forward(&mut r, &mut c);
        forward(&mut r, &mut c);
        forward(&mut r, &mut c);
        assert_eq!(whole(&r, &c), (vec!["a".into(), "b".into(), "x".into(), "y".into()], 3));
    }

    #[test]
    fn a_new_page_in_the_middle_drops_every_forward_entry() {
        let (mut r, mut c) = start(&["a", "b", "c", "d"], 3);
        back(&mut r, &mut c);
        back(&mut r, &mut c);
        assert_eq!(c.list, [e("b")]);
        c.load("n");
        r.committed(Commit::New);
        assert_eq!(whole(&r, &c), (vec!["a".into(), "b".into(), "n".into()], 2));
        assert!(!r.has_forward());
    }

    #[test]
    fn a_step_that_never_commits_changes_nothing() {
        let (mut r, c) = start(&["a", "b"], 1);
        assert_eq!(r.step_back(&c.list).as_deref(), Some("a"));
        assert_eq!(r.step_back(&c.list), None, "one step at a time");
        r.load_ended();
        assert_eq!(whole(&r, &c), (vec!["a".into(), "b".into()], 1));
        assert!(r.has_back());
    }

    #[test]
    fn a_one_entry_list_holds_nothing_once_loaded() {
        let (r, _) = start(&["a"], 0);
        assert_eq!(r, RestoredHistory::default());
    }

    #[test]
    fn scroll_reports_need_the_nonce() {
        let script = scroll_probe_script("n1");
        assert!(script.contains(SCROLL_REPORT) && script.contains("n1:"));
        assert_eq!(parse_scroll_report("n1:10,2400", "n1"), Some((10.0, 2400.0)));
        assert_eq!(parse_scroll_report("n2:10,2400", "n1"), None);
        assert_eq!(parse_scroll_report("n1:NaN,1", "n1"), None);
        assert!(scroll_script(0.0, 2400.0).contains("top: 2400"));
    }

    #[test]
    fn form_reports_are_checked_and_written_back_as_data() {
        assert!(form_probe_script("n").contains("password"));
        let report =
            r#"n:[[0,"INPUT","q","","hello"],[3,"INPUT","ok","",true],[1,"X","","",{"a":1}],"junk"]"#;
        let fields = parse_form_report(report, "n").unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(parse_form_report(report, "other"), None);
        assert_eq!(parse_form_report("n:[]", "n"), None);
        let evil = r#"n:[[0,"INPUT","q","","</script>');alert(1)//"]]"#;
        let script = form_restore_script(&parse_form_report(evil, "n").unwrap());
        assert!(script.contains(r#""</script>');alert(1)//""#), "the value stays a JSON string");
    }
}
