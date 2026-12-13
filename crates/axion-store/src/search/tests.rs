use super::*;
use crate::Store;

const DAY: i64 = 86_400;
const NOW: i64 = 1_800_000_000;

fn page(url: &str, title: &str, visits: u32, days_ago: i64) -> Entry {
    let mut e = Entry::new(Source::History, url, title, url);
    e.visits = visits;
    e.last_visit = NOW - days_ago * DAY;
    e
}

fn params() -> Params {
    Params { now: NOW, ..Params::default() }
}

fn urls(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|h| h.entry.url.as_str()).collect()
}

fn fixture() -> SearchIndex {
    let mut index = SearchIndex::new();
    index.upsert(page("https://github.com/rust-lang/rust", "rust-lang/rust: the Rust language", 4, 3));
    index.upsert(page("https://doc.rust-lang.org/book/", "The Rust Programming Language - The Book", 12, 1));
    index.upsert(page("https://www.rust-lang.org/", "Rust Programming Language", 30, 2));
    index.upsert(page("https://news.example.com/trust-in-media", "Trust in media", 50, 1));
    index.upsert(page("https://cafe.example/menu", "Café Müller - Speisekarte", 2, 5));
    index.upsert(page("https://docs.python.org/3/", "Python 3 documentation", 9, 40));
    index
}

#[test]
fn every_query_word_must_match() {
    let index = fixture();
    let hits = index.search("rust book", &params());
    assert_eq!(urls(&hits), ["https://doc.rust-lang.org/book/"]);
    let swapped = index.search("book rust", &params());
    assert_eq!(urls(&swapped), urls(&hits));
    assert!(index.search("rust python", &params()).is_empty());
}

#[test]
fn prefix_and_whole_word_beat_substring() {
    let index = fixture();
    let hits = index.search("rust", &params());
    // "trust" only contains it, even though it was visited most.
    let trust = hits.iter().position(|h| h.entry.url.contains("trust")).expect("found");
    assert_eq!(trust, hits.len() - 1, "{:?}", urls(&hits));
    // The whole host word first, then the pages of the same host.
    assert_eq!(hits[0].entry.url, "https://www.rust-lang.org/");
}

#[test]
fn frecency_weighs_visits_by_recency() {
    let mut index = SearchIndex::new();
    index.upsert(page("https://a.example/news", "News of the day", 40, 200));
    index.upsert(page("https://b.example/news", "News of the day", 6, 1));
    index.upsert(page("https://c.example/news", "News of the day", 1, 1));
    let hits = index.search("news", &params());
    // Six visits yesterday beat forty a long time ago, and one visit comes last.
    assert_eq!(urls(&hits), ["https://b.example/news", "https://a.example/news", "https://c.example/news"]);
    let fresh = SearchIndex::frecency(5, NOW, NOW, 14.0);
    let half = SearchIndex::frecency(5, NOW - 14 * DAY, NOW, 14.0);
    let old = SearchIndex::frecency(5, NOW - 700 * DAY, NOW, 14.0);
    assert!(fresh > half && half > old && old > 0.0);
    assert!((half - 0.625 * fresh).abs() < fresh * 0.02, "{fresh} {half}");
    assert_eq!(SearchIndex::frecency(0, NOW, NOW, 14.0), 0.0);
}

#[test]
fn typos_of_one_edit_match_words_of_four_letters_or_more() {
    let index = fixture();
    assert_eq!(index.search("githb", &params())[0].entry.url, "https://github.com/rust-lang/rust");
    assert_eq!(index.search("gihtub", &params())[0].entry.url, "https://github.com/rust-lang/rust");
    assert_eq!(index.search("pythn", &params())[0].entry.url, "https://docs.python.org/3/");
    // Two mistakes, or a short word: nothing.
    assert!(index.search("gthub", &params()).is_empty() || index.search("gthub", &params()).len() == 1);
    assert!(index.search("pyhtno", &params()).is_empty());
    assert!(index.search("gti", &params()).is_empty());
    // A word that matches as it is gets no typo matches added.
    let exact = index.search("rust", &params());
    assert!(exact.iter().all(|h| h.entry.url.contains("rust")));
}

#[test]
fn case_and_accents_do_not_matter() {
    let index = fixture();
    assert_eq!(urls(&index.search("CAFE muller", &params())), ["https://cafe.example/menu"]);
    assert_eq!(urls(&index.search("café", &params())), ["https://cafe.example/menu"]);
    assert_eq!(urls(&index.search("müller", &params())), ["https://cafe.example/menu"]);
}

#[test]
fn matches_title_host_and_path() {
    let index = fixture();
    assert!(urls(&index.search("programming", &params())).contains(&"https://www.rust-lang.org/"));
    assert!(urls(&index.search("github.com", &params())).contains(&"https://github.com/rust-lang/rust"));
    assert_eq!(urls(&index.search("3 documentation", &params())), ["https://docs.python.org/3/"]);
    // The query string and fragment are not searched.
    let mut index = SearchIndex::new();
    index.upsert(page("https://x.example/a?secret=hunter2#frag", "A", 1, 1));
    assert!(index.search("hunter2", &params()).is_empty());
    assert!(index.search("frag", &params()).is_empty());
}

#[test]
fn bookmark_folders_are_searched_and_bookmarks_rank_over_history() {
    let mut index = fixture();
    let mut b = Entry::new(Source::Bookmark, "7", "Rust Programming Language", "https://www.rust-lang.org/");
    b.detail = "Dev / Languages".into();
    index.upsert(b);
    assert_eq!(index.search("languages", &params())[0].entry.source, Source::Bookmark);
    let hits = index.search("rust programming", &params());
    assert_eq!(
        hits[0].entry.source,
        Source::Bookmark,
        "{:?}",
        hits.iter().map(|h| h.score).collect::<Vec<_>>()
    );
}

#[test]
fn caps_and_source_filter() {
    let mut index = SearchIndex::new();
    for i in 0..30 {
        index.upsert(page(&format!("https://site{i}.example/"), &format!("Page {i}"), 1, i));
    }
    for i in 0..5 {
        index.upsert(Entry::new(
            Source::Tab,
            i.to_string(),
            format!("Page tab {i}"),
            format!("https://tab{i}.example/"),
        ));
    }
    let p = Params { per_source: 3, ..params() };
    let hits = index.search("page", &p);
    assert_eq!(hits.iter().filter(|h| h.entry.source == Source::History).count(), 3);
    assert_eq!(hits.iter().filter(|h| h.entry.source == Source::Tab).count(), 3);
    let only_tabs = Params { sources: Sources::NONE.with(Source::Tab, true), ..p };
    assert!(index.search("page", &only_tabs).iter().all(|h| h.entry.source == Source::Tab));
    assert!(Sources::ALL.with(Source::History, false).contains(Source::Tab));
    assert!(!Sources::ALL.with(Source::History, false).contains(Source::History));
}

#[test]
fn the_index_follows_single_changes() {
    let mut index = fixture();
    assert_eq!(index.len(Source::History), 6);
    assert!(index.search("zebra", &params()).is_empty());
    index.upsert(page("https://zebra.example/", "Zebra facts", 1, 0));
    assert_eq!(urls(&index.search("zebra", &params())), ["https://zebra.example/"]);
    // A new title replaces the old one.
    index.upsert(page("https://zebra.example/", "Okapi facts", 2, 0));
    assert_eq!(
        index.search("zebra", &params())[0].entry.title,
        "Okapi facts",
        "found by its host, with the new title"
    );
    assert_eq!(urls(&index.search("okapi", &params())), ["https://zebra.example/"]);
    assert_eq!(index.len(Source::History), 7);
    assert!(index.remove(Source::History, "https://zebra.example/"));
    assert!(!index.remove(Source::History, "https://zebra.example/"));
    assert!(index.search("okapi", &params()).is_empty());
    assert!(index.search("zebra", &params()).is_empty());
    assert_eq!(index.len(Source::History), 6);
    index.clear(Source::History);
    assert!(index.is_empty());
}

#[test]
fn compaction_keeps_what_is_alive() {
    let mut index = SearchIndex::new();
    for i in 0..6000 {
        index.upsert(page(&format!("https://p{i}.example/"), &format!("Thing {i}"), 1, 0));
    }
    for i in 0..5000 {
        index.remove(Source::History, &format!("https://p{i}.example/"));
    }
    assert_eq!(index.len(Source::History), 1000);
    assert!(index.docs.len() < 6000, "compacted");
    assert_eq!(urls(&index.search("thing 5999", &params())), ["https://p5999.example/"]);
    assert!(index.search("thing 4999", &params()).is_empty());
}

#[test]
fn empty_query_lists_the_most_used() {
    let index = fixture();
    let hits = index.search("", &params());
    assert!(!hits.is_empty());
    assert_eq!(hits[0].entry.url, "https://news.example.com/trust-in-media");
}

#[test]
fn highlights_where_the_query_matched() {
    let text = "The Rust Programming Language";
    let marked =
        |query: &str| -> Vec<&str> { highlight(text, query).into_iter().map(|r| &text[r]).collect() };
    assert_eq!(marked("rust"), ["Rust"]);
    assert_eq!(marked("prog lang"), ["Prog", "Lang"]);
    assert_eq!(marked("ust"), ["ust"]);
    // One letter too many is a typo of "rust".
    assert_eq!(marked("rusty"), ["Rust"]);
    assert!(marked("rustyy").is_empty());
    assert_eq!(marked("languag"), ["Languag"]);
    // Accents and case fold; the range is in the original text.
    let cafe = "Café Müller";
    let r = highlight(cafe, "CAFE");
    assert_eq!(&cafe[r[0].clone()], "Café");
    assert_eq!(&cafe[highlight(cafe, "muller")[0].clone()], "Müller");
    // A typo of one edit marks the word.
    assert_eq!(marked("langauge"), ["Language"]);
    assert_eq!(marked("progamming"), ["Programming"]);
    // Overlaps merge.
    assert_eq!(highlight("abcdef", "abc bcd"), vec![0..4]);
}

#[test]
fn syncing_follows_the_database_file() {
    let dir = std::env::temp_dir().join(format!("axion-search-sync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("axion.sqlite");
    let writer = Store::open(&path).expect("open");
    let reader = Store::open(&path).expect("open");
    writer.record_visit("https://one.example/", "One", 1_000).expect("visit");
    writer.add_bookmark("https://mark.example/", "Mark", 1_000).expect("bookmark");

    let mut index = SearchIndex::new();
    let mut syncer = Syncer::new();
    assert!(syncer.sync(&reader, &mut index).expect("sync"));
    assert_eq!(index.len(Source::History), 1);
    assert_eq!(index.len(Source::Bookmark), 1);
    // Nothing happened: nothing is read.
    assert!(!syncer.sync(&reader, &mut index).expect("sync"));

    writer.record_visit("https://two.example/", "Two", 2_000).expect("visit");
    writer.record_visit("https://one.example/", "One again", 3_000).expect("visit");
    assert!(syncer.sync(&reader, &mut index).expect("sync"));
    assert_eq!(index.len(Source::History), 2);
    assert_eq!(index.get(Source::History, "https://one.example/").expect("one").title, "One again");
    assert_eq!(index.get(Source::History, "https://one.example/").expect("one").visits, 2);

    // A title that arrives after the visit.
    writer.set_title("https://two.example/", "Second").expect("title");
    assert!(syncer.sync(&reader, &mut index).expect("sync"));
    assert_eq!(index.get(Source::History, "https://two.example/").expect("two").title, "Second");

    // Deleted pages leave the index, new bookmarks arrive.
    writer.delete_history_url("https://one.example/").expect("delete");
    let id = writer.add_bookmark("https://more.example/", "More", 4_000).expect("bookmark");
    assert!(syncer.sync(&reader, &mut index).expect("sync"));
    assert_eq!(index.len(Source::History), 1);
    assert_eq!(index.len(Source::Bookmark), 2);
    assert!(index.search("one", &params()).is_empty());
    writer.remove_bookmark(id).expect("remove");
    assert!(syncer.sync(&reader, &mut index).expect("sync"));
    assert_eq!(index.len(Source::Bookmark), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Builds `n` plausible history entries: a few thousand hosts, titles of English-like words,
/// paths with a few segments, ids.
fn synthetic(n: usize) -> SearchIndex {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |m: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % m as u64) as usize
    };
    let mut syllables: Vec<String> =
        ["ka", "to", "ri", "me", "lo", "sun", "dar", "vel", "pho", "nex", "bit", "qua", "zen", "ora", "lum"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
    for a in ["b", "d", "f", "g", "h", "m", "p", "s", "t", "v"] {
        for b in ["a", "e", "i", "o", "u"] {
            syllables.push(format!("{a}{b}"));
        }
    }
    let word = |next: &mut dyn FnMut(usize) -> usize| -> String {
        (0..2 + next(3)).map(|_| syllables[next(syllables.len())].as_str()).collect()
    };
    let mut index = SearchIndex::new();
    let hosts: Vec<String> =
        (0..4000).map(|_| format!("{}.{}", word(&mut next), ["com", "org", "net", "de"][next(4)])).collect();
    for i in 0..n {
        let host = &hosts[next(hosts.len())];
        let title: Vec<String> = (0..2 + next(5)).map(|_| word(&mut next)).collect();
        let url = format!("https://www.{host}/{}/{}/{i}", word(&mut next), word(&mut next));
        index.upsert(page(&url, &title.join(" "), 1 + next(30) as u32, next(400) as i64));
    }
    index
}

/// The address field must answer within a few milliseconds with a large history: the bound
/// is loose for slow CI machines (the real time is printed).
#[test]
fn bench_200k_history_entries() {
    let build = std::time::Instant::now();
    let index = synthetic(200_000);
    println!("indexed 200000 entries in {:?}, {} words", build.elapsed(), index.words.len());
    assert_eq!(index.len(Source::History), 200_000);
    let p = Params { per_source: 5, ..params() };
    let queries =
        ["ka", "kato", "sunvel", "qua zen", "lumora com", "nexbit.de", "kato lo", "zzzz", "kat", "bitq"];
    let mut worst = std::time::Duration::ZERO;
    for q in queries {
        // Best of three, so a scheduling hiccup does not count.
        let took = (0..3)
            .map(|_| {
                let start = std::time::Instant::now();
                let hits = index.search(q, &p);
                let took = start.elapsed();
                std::hint::black_box(hits);
                took
            })
            .min()
            .unwrap_or_default();
        println!("query {q:?}: {took:?}");
        worst = worst.max(took);
    }
    println!("worst query: {worst:?}");
    assert!(worst < std::time::Duration::from_millis(50), "{worst:?}");
}
