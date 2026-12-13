//! "Search everything": one in-memory index over what the address field and the Search
//! Everything panel look through - history, bookmarks (with their folder names), the reading
//! list, open tabs, downloads (file names), playlist entries, Settings rows and commands.
//!
//! The index is words, not rows: every title, host and path is split into folded words
//! (lower case, no accents), each distinct word has a posting list of the entries that contain
//! it. A query is split into words that must all match (AND); a query word matches an indexed
//! word as a whole word, as its prefix, inside it, or - when nothing else matches and the word
//! has four letters or more - one typing mistake away. Only the entries behind the best
//! matching words are looked at, so a query is a matter of a few milliseconds with 200 000
//! history entries (see the `bench` test).
//!
//! Ranking = match quality (whole word > prefix > inside > typo; host and title count full,
//! the path less; the first word of a title or host gets a little extra) + frecency (visits
//! weighted by how recently the page was visited, halving every `half_life_days`) + a boost
//! per source (an open tab or a bookmark beats a history entry).
//!
//! The index is kept up to date incrementally: [`SearchIndex::upsert`] and
//! [`SearchIndex::remove`] touch one entry, and [`Syncer`] follows the SQLite file.

use std::collections::{BTreeMap, HashMap};
use std::ops::Bound;
use std::ops::Range;
use std::sync::Arc;

pub mod fold;
mod sync;

pub use sync::Syncer;

use fold::{fold, fold_mapped, one_edit_apart, words};

/// Where an entry comes from; also its section in the results.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Tab,
    Bookmark,
    History,
    ReadingList,
    Download,
    Playlist,
    Setting,
    Command,
}

impl Source {
    pub const ALL: [Source; 8] = [
        Source::Tab,
        Source::Bookmark,
        Source::History,
        Source::ReadingList,
        Source::Download,
        Source::Playlist,
        Source::Setting,
        Source::Command,
    ];

    fn index(self) -> usize {
        self as usize
    }

    /// What an entry of this source gains in the ranking over a history entry.
    fn boost(self) -> f32 {
        match self {
            Source::Tab => 30.0,
            Source::Bookmark => 20.0,
            Source::ReadingList => 8.0,
            Source::Playlist | Source::Download => 4.0,
            Source::Setting | Source::Command => 6.0,
            Source::History => 0.0,
        }
    }
}

/// A set of sources.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sources(u16);

impl Sources {
    pub const NONE: Sources = Sources(0);
    pub const ALL: Sources = Sources(0xff);

    pub fn with(self, source: Source, on: bool) -> Sources {
        let bit = 1 << source.index();
        Sources(if on { self.0 | bit } else { self.0 & !bit })
    }

    pub fn contains(self, source: Source) -> bool {
        self.0 & (1 << source.index()) != 0
    }
}

/// Something to find.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub source: Source,
    /// Unique within its source (history: the address; bookmarks: the id).
    pub key: String,
    pub title: String,
    /// The address it opens (`http(s)` addresses are searched by host and path); other
    /// entries put an identifier the caller understands here.
    pub url: String,
    /// More text to match and to show: a bookmark's folder, a Settings row's pane.
    pub detail: String,
    pub visits: u32,
    /// Unix seconds; 0 when unknown.
    pub last_visit: i64,
    /// A number the caller wants back (a tab's view id, a download's id).
    pub tag: i64,
}

impl Entry {
    pub fn new(
        source: Source,
        key: impl Into<String>,
        title: impl Into<String>,
        url: impl Into<String>,
    ) -> Self {
        Self {
            source,
            key: key.into(),
            title: title.into(),
            url: url.into(),
            detail: String::new(),
            visits: 0,
            last_visit: 0,
            tag: 0,
        }
    }
}

/// How a query is run.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Unix seconds.
    pub now: i64,
    /// Days after which a visit counts half as much.
    pub half_life_days: f32,
    /// At most this many hits per source.
    pub per_source: usize,
    pub sources: Sources,
}

impl Default for Params {
    fn default() -> Self {
        Self { now: 0, half_life_days: 14.0, per_source: 12, sources: Sources::ALL }
    }
}

/// A match.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub entry: Entry,
    pub score: f32,
}

/// Field weights: title, host, path, detail.
const FIELD_WEIGHT: [f32; 4] = [1.0, 1.0, 0.7, 0.8];
const FIELD_TITLE: u8 = 0;
const FIELD_HOST: u8 = 1;
const FIELD_PATH: u8 = 2;
const FIELD_DETAIL: u8 = 3;
/// Set on the first word of a title or host.
const FIRST: u8 = 0x80;
const MAX_WORD_BYTES: usize = 40;
const MAX_WORDS_PER_ENTRY: usize = 28;
const MAX_PATH_WORDS: usize = 6;
const MAX_QUERY_WORDS: usize = 8;
/// Visits at which an entry's visit count stops adding to its rank.
const VISITS_SATURATION: f32 = 500.0;
/// Postings of prefix matches from which the matches inside words are dropped.
const ENOUGH_PREFIX_MATCHES: usize = 2000;

struct Doc {
    entry: Entry,
    /// (field | FIRST, word id).
    words: Box<[(u8, u32)]>,
    alive: bool,
}

/// The index.
#[derive(Default)]
pub struct SearchIndex {
    docs: Vec<Doc>,
    by_key: HashMap<(Source, String), u32>,
    dead: usize,
    counts: [usize; 8],
    /// Sorted, so the words starting with a query word are one range.
    vocab: BTreeMap<Arc<str>, u32>,
    /// Per three bytes: the words containing them (finds words that contain a query word).
    trigrams: HashMap<u32, Vec<u32>>,
    /// Per first byte: the words starting with it (the candidates for a typo).
    by_first: HashMap<u8, Vec<u32>>,
    words: Vec<Arc<str>>,
    /// Per word: the docs containing it (dead ones included until the next compaction).
    postings: Vec<Vec<u32>>,
}

/// The host and path of an `http(s)`-like address (no `www.`, port, query or fragment).
fn url_parts(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if !["http", "https", "ftp", "file"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host.starts_with('[') { host } else { host.split_once(':').map_or(host, |(h, _)| h) };
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = &rest[end..];
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    Some((host, path))
}

impl SearchIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// How many entries of `source` are in it.
    pub fn len(&self, source: Source) -> usize {
        self.counts[source.index()]
    }

    pub fn is_empty(&self) -> bool {
        self.counts.iter().all(|&n| n == 0)
    }

    fn word_id(&mut self, word: &str) -> u32 {
        if let Some(&id) = self.vocab.get(word) {
            return id;
        }
        let id = self.words.len() as u32;
        let shared: Arc<str> = Arc::from(word);
        let bytes = word.as_bytes();
        for (n, w) in bytes.windows(3).enumerate() {
            // Each trigram once per word.
            if bytes.windows(3).take(n).all(|earlier| earlier != w) {
                self.trigrams.entry(trigram(w)).or_default().push(id);
            }
        }
        if let Some(&first) = bytes.first() {
            self.by_first.entry(first).or_default().push(id);
        }
        self.vocab.insert(shared.clone(), id);
        self.words.push(shared);
        self.postings.push(Vec::new());
        id
    }

    /// The (field, word) pairs of an entry, each pair once.
    fn doc_words(&mut self, entry: &Entry) -> Box<[(u8, u32)]> {
        let mut out: Vec<(u8, u32)> = Vec::new();
        let mut add = |index: &mut Self, field: u8, text: &str, limit: usize| {
            let folded = fold(text);
            for (n, w) in words(&folded).take(limit).enumerate() {
                if w.len() > MAX_WORD_BYTES || out.len() >= MAX_WORDS_PER_ENTRY {
                    continue;
                }
                // Long numbers in addresses are ids, not something to look for.
                if field != FIELD_TITLE && w.len() > 4 && w.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                let id = index.word_id(w);
                let tag = if n == 0 { field | FIRST } else { field };
                if !out.iter().any(|&(f, i)| i == id && f & !FIRST == field) {
                    out.push((tag, id));
                }
            }
        };
        add(self, FIELD_TITLE, &entry.title, usize::MAX);
        if let Some((host, path)) = url_parts(&entry.url) {
            add(self, FIELD_HOST, host, usize::MAX);
            add(self, FIELD_PATH, path, MAX_PATH_WORDS);
        }
        add(self, FIELD_DETAIL, &entry.detail, usize::MAX);
        out.into_boxed_slice()
    }

    /// Adds `entry`, or replaces the entry of its source with the same key.
    pub fn upsert(&mut self, entry: Entry) {
        self.remove(entry.source, &entry.key);
        let words = self.doc_words(&entry);
        let id = self.docs.len() as u32;
        for &(_, w) in words.iter() {
            let list = &mut self.postings[w as usize];
            if list.last() != Some(&id) {
                list.push(id);
            }
        }
        self.counts[entry.source.index()] += 1;
        self.by_key.insert((entry.source, entry.key.clone()), id);
        self.docs.push(Doc { entry, words, alive: true });
    }

    /// Removes the entry; returns whether there was one.
    pub fn remove(&mut self, source: Source, key: &str) -> bool {
        let Some(id) = self.by_key.remove(&(source, key.to_owned())) else { return false };
        let doc = &mut self.docs[id as usize];
        doc.alive = false;
        doc.words = Box::default();
        self.counts[source.index()] -= 1;
        self.dead += 1;
        if self.dead > 4096 && self.dead * 3 > self.docs.len() {
            self.compact();
        }
        true
    }

    /// Removes every entry of `source`.
    pub fn clear(&mut self, source: Source) {
        let keys: Vec<String> = self
            .docs
            .iter()
            .filter(|d| d.alive && d.entry.source == source)
            .map(|d| d.entry.key.clone())
            .collect();
        for key in keys {
            self.remove(source, &key);
        }
    }

    /// Replaces everything of `source` by `entries`.
    pub fn replace(&mut self, source: Source, entries: impl IntoIterator<Item = Entry>) {
        self.clear(source);
        for entry in entries {
            self.upsert(entry);
        }
    }

    /// Rebuilds the index without the removed entries.
    fn compact(&mut self) {
        let old = std::mem::take(&mut self.docs);
        *self = Self::default();
        for doc in old.into_iter().filter(|d| d.alive) {
            self.upsert(doc.entry);
        }
    }

    /// The entry of `source` with `key`.
    pub fn get(&self, source: Source, key: &str) -> Option<&Entry> {
        let id = *self.by_key.get(&(source, key.to_owned()))?;
        self.docs.get(id as usize).map(|d| &d.entry)
    }

    /// How well the visits of an entry count: 0..1, the visit count (logarithmic, saturating)
    /// times a decay that halves every `half_life_days` but never drops below a floor (a site
    /// visited a hundred times last year is still more than a stranger).
    pub fn frecency(visits: u32, last_visit: i64, now: i64, half_life_days: f32) -> f32 {
        if visits == 0 {
            return 0.0;
        }
        let weight = ((1.0 + visits as f32).ln() / (1.0 + VISITS_SATURATION).ln()).min(1.0);
        let age_days = ((now - last_visit).max(0) as f32) / 86_400.0;
        let decay = 0.25 + 0.75 * 0.5f32.powf(age_days / half_life_days.max(0.1));
        weight * decay
    }

    /// How well a query word matches an indexed word (0: not at all).
    fn word_quality(token: &str, word: &str) -> f32 {
        if word == token {
            1.0
        } else if word.starts_with(token) {
            0.82 + 0.1 * token.len() as f32 / word.len() as f32
        } else if token.len() >= 2 && word.contains(token) {
            0.4
        } else {
            0.0
        }
    }

    /// The query's words with, for each, how well every indexed word matches it.
    fn tokens(&self, folded_query: &str) -> Vec<Token> {
        let mut tokens: Vec<Token> = Vec::new();
        for text in words(folded_query).take(MAX_QUERY_WORDS) {
            // Whole words and words that start with it: one range of the sorted vocabulary.
            let mut matched: Vec<(u32, f32)> = self
                .vocab
                .range::<str, _>((Bound::Included(text), Bound::Unbounded))
                .take_while(|(w, _)| w.starts_with(text))
                .map(|(w, &id)| (id, Self::word_quality(text, w)))
                .collect();
            let postings_of =
                |m: &[(u32, f32)]| m.iter().map(|&(id, _)| self.postings[id as usize].len()).sum::<usize>();
            let mut postings = postings_of(&matched);
            // Words that only contain it, unless the others already bring plenty of entries.
            if postings < ENOUGH_PREFIX_MATCHES && text.len() >= 3 {
                let lists: Option<Vec<&Vec<u32>>> =
                    text.as_bytes().windows(3).map(|w| self.trigrams.get(&trigram(w))).collect();
                if let Some(rarest) = lists.and_then(|l| l.into_iter().min_by_key(|l| l.len())) {
                    for &id in rarest {
                        let word = &self.words[id as usize];
                        if !word.starts_with(text) && word.contains(text) {
                            matched.push((id, 0.4));
                        }
                    }
                    postings = postings_of(&matched);
                }
            }
            // A typo, when nothing else matches.
            if matched.is_empty()
                && text.chars().count() >= 4
                && let Some(first) = text.as_bytes().first().and_then(|b| self.by_first.get(b))
            {
                for &id in first {
                    if one_edit_apart(text, &self.words[id as usize]) {
                        matched.push((id, 0.38));
                    }
                }
                postings = postings_of(&matched);
            }
            let mut quality = vec![0.0f32; self.words.len()];
            for &(id, q) in &matched {
                quality[id as usize] = q;
            }
            let matched = matched.into_iter().map(|(id, _)| id).collect();
            tokens.push(Token { quality, matched, postings });
        }
        tokens
    }

    /// The best matches of `query` (every word of it must match), at most `per_source` per
    /// source, best first. An empty query lists the most used entries.
    pub fn search(&self, query: &str, params: &Params) -> Vec<Hit> {
        let folded = fold(query);
        let tokens = self.tokens(&folded);
        let k = params.per_source.max(1);
        let mut tops: Vec<Vec<(f32, u32)>> = vec![Vec::new(); Source::ALL.len()];
        let mut consider = |id: u32, doc: &Doc, score: f32| {
            let top = &mut tops[doc.entry.source.index()];
            if top.len() < k || top.last().is_some_and(|l| score > l.0) {
                let at = top.partition_point(|x| x.0 >= score);
                top.insert(at, (score, id));
                top.truncate(k);
            }
        };
        let rank_of = |doc: &Doc| {
            let e = &doc.entry;
            30.0 * Self::frecency(e.visits, e.last_visit, params.now, params.half_life_days)
                + e.source.boost()
        };
        if words(&folded).next().is_none() {
            for (id, doc) in self.docs.iter().enumerate() {
                if doc.alive && params.sources.contains(doc.entry.source) {
                    consider(id as u32, doc, rank_of(doc));
                }
            }
        } else if tokens.iter().all(|t| t.postings > 0) {
            // The rarest word brings the candidates.
            let rarest = tokens.iter().enumerate().min_by_key(|(_, t)| t.postings).map_or(0, |(i, _)| i);
            let mut candidates: Vec<u32> = Vec::with_capacity(tokens[rarest].postings);
            for &word in &tokens[rarest].matched {
                candidates.extend_from_slice(&self.postings[word as usize]);
            }
            candidates.sort_unstable();
            candidates.dedup();
            for id in candidates {
                let doc = &self.docs[id as usize];
                if !doc.alive || !params.sources.contains(doc.entry.source) {
                    continue;
                }
                let mut sum = 0.0;
                let mut all = true;
                for (n, token) in tokens.iter().enumerate() {
                    let mut best = 0.0f32;
                    for &(field, word) in doc.words.iter() {
                        let q = token.quality[word as usize];
                        if q > 0.0 {
                            let mut s = q * FIELD_WEIGHT[usize::from(field & 3)];
                            if n == 0 && field & FIRST != 0 {
                                s += 0.12 * q;
                            }
                            best = best.max(s);
                        }
                    }
                    if best == 0.0 {
                        all = false;
                        break;
                    }
                    sum += best;
                }
                if all {
                    consider(id, doc, 100.0 * sum / tokens.len() as f32 + rank_of(doc));
                }
            }
        }
        let mut hits: Vec<Hit> = tops
            .into_iter()
            .flatten()
            .map(|(score, id)| Hit { entry: self.docs[id as usize].entry.clone(), score })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.entry.key.cmp(&b.entry.key)));
        hits
    }
}

fn trigram(w: &[u8]) -> u32 {
    (u32::from(w[0]) << 16) | (u32::from(w[1]) << 8) | u32::from(w[2])
}

struct Token {
    /// Per indexed word: how well it matches this query word.
    quality: Vec<f32>,
    /// The words that match at all.
    matched: Vec<u32>,
    /// How many postings the matching words have together.
    postings: usize,
}

/// The parts of `text` the `query` matched, as byte ranges of `text` (sorted, not touching):
/// each query word at the start of a word if it occurs there, else where it occurs inside,
/// else the word one typing mistake away.
pub fn highlight(text: &str, query: &str) -> Vec<Range<usize>> {
    let (folded, map) = fold_mapped(text);
    let query = fold(query);
    let mut found: Vec<Range<usize>> = Vec::new();
    for token in words(&query).take(MAX_QUERY_WORDS) {
        let starts_word = |at: usize| !folded[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        let range = folded
            .match_indices(token)
            .map(|(at, _)| at)
            .find(|&at| starts_word(at))
            .or_else(|| folded.find(token).filter(|_| token.len() >= 2))
            .map(|at| at..at + token.len())
            .or_else(|| {
                if token.chars().count() < 4 {
                    return None;
                }
                let mut at = 0;
                for piece in folded.split(|c: char| !c.is_alphanumeric()) {
                    if !piece.is_empty() && one_edit_apart(token, piece) {
                        return Some(at..at + piece.len());
                    }
                    at += piece.len() + 1;
                }
                None
            });
        let Some(r) = range else { continue };
        let start = map[r.start];
        let mut end = map[r.end];
        if r.end > r.start && end == map[r.end - 1] {
            // Ended inside a letter that folds to several (the first "s" of ß).
            end = start.max(map[r.end - 1]) + text[map[r.end - 1]..].chars().next().map_or(0, char::len_utf8);
        }
        found.push(start..end);
    }
    found.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in found {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

#[cfg(test)]
mod tests;
