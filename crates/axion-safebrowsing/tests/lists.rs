//! End to end over the fixture list: parse, cache, load, decide.

use axion_safebrowsing::cache::{Cache, ListData};
use axion_safebrowsing::parse::parse_list;
use axion_safebrowsing::{Action, Context, Kind, ListSpec, SafeBrowsing, Settings, WarningKind};

const FIXTURE: &str = include_str!("fixtures/mixed.txt");

fn spec(name: &str, kind: Kind) -> ListSpec {
    ListSpec {
        name: name.into(),
        url: format!("https://lists.example/{name}"),
        kind,
        enabled: true,
        report_url: String::new(),
    }
}

#[test]
fn a_mixed_list_parses_into_hosts_and_urls() {
    let p = parse_list(FIXTURE);
    // tracker-phish, evil-bank, wildcard-phish, adblock-style, only-a-host.
    assert_eq!(p.hosts.len(), 5);
    assert_eq!(p.urls.len(), 2);
    assert_eq!(p.skipped, 2, "the prose line and the html line");
}

#[test]
fn the_fixture_list_decides_through_the_cache() {
    let dir = std::env::temp_dir().join(format!("axion-sb-fixture-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let spec = spec("Fixture", Kind::Malware);
    Cache::new(dir.clone())
        .write(&spec.url, &ListData { kind: spec.kind, fetched: 5, entries: parse_list(FIXTURE) })
        .unwrap();
    let sb = SafeBrowsing::new_offline(dir.clone(), Settings { lists: vec![spec], ..Settings::default() });
    let main = |url: &str| sb.decide(url, url, Context::MainFrame);
    for url in [
        "https://tracker-phish.example/",
        "https://login.evil-bank.example/",
        "http://x.wildcard-phish.example/a",
        "https://adblock-style.example/",
        "http://203.0.113.9:8080/dropper/setup.exe",
        "https://files.malware.example/a/b.php?id=7",
        "http://only-a-host.example:81/anything",
    ] {
        let Action::Interstitial(w) = main(url) else { panic!("{url} should warn") };
        assert_eq!((w.kind, w.list.as_str()), (WarningKind::Malware, "Fixture"), "{url}");
    }
    for url in [
        "https://localhost/",
        "http://203.0.113.9:8080/dropper/other.exe",
        "http://203.0.113.9/dropper/setup.exe",
        "https://files.malware.example/a/b.php?id=8",
        "https://example.com/",
    ] {
        assert_eq!(main(url), Action::Allow, "{url}");
    }
    std::fs::remove_dir_all(dir).ok();
}

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
        .unwrap_or(0)
}

/// A real list, for numbers: `AXION_SB_BENCH_FILE=/path/list.txt cargo test -p axion-safebrowsing
/// --release -- --ignored bench --nocapture`.
#[test]
#[ignore = "a measurement"]
fn bench() {
    let Ok(path) = std::env::var("AXION_SB_BENCH_FILE") else { return };
    let text = std::fs::read_to_string(&path).unwrap();
    let before = rss_kib();
    let t = std::time::Instant::now();
    let entries = parse_list(&text);
    let parse = t.elapsed();
    let n = entries.len();
    let dir = std::env::temp_dir().join(format!("axion-sb-bench-{}", std::process::id()));
    let spec = spec("Bench", Kind::Phishing);
    let cache = Cache::new(dir.clone());
    cache.write(&spec.url, &ListData { kind: spec.kind, fetched: 1, entries }).unwrap();
    let file = std::fs::metadata(cache.path_of(&spec.url)).unwrap().len();
    let t = std::time::Instant::now();
    let sb = SafeBrowsing::new_offline(dir.clone(), Settings { lists: vec![spec], ..Settings::default() });
    let load = t.elapsed();
    let after_load = rss_kib();
    let probe: Vec<String> =
        (0..200_000).map(|i| format!("https://site{i}.example.com/path/{i}?q=1")).collect();
    let t = std::time::Instant::now();
    let mut hits = 0;
    for url in &probe {
        if sb.decide(url, url, Context::MainFrame) != Action::Allow {
            hits += 1;
        }
    }
    let per = t.elapsed() / probe.len() as u32;
    println!(
        "entries {n}, text {} KiB, cache file {} KiB, parse {parse:?}, cache load {load:?}, RSS delta {} KiB (text + tables), tables {} KiB, lookup {per:?} each ({hits} hits)",
        text.len() / 1024,
        file / 1024,
        after_load.saturating_sub(before),
        sb.matcher().bytes() / 1024,
    );
    std::fs::remove_dir_all(dir).ok();
}
