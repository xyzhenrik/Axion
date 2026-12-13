use super::*;

#[test]
fn redirects_resolve_like_a_browsers() {
    let base = "https://cdn.example/v/a/index.m3u8?t=1";
    assert_eq!(resolve(base, "https://other.example/x"), "https://other.example/x");
    assert_eq!(resolve(base, "//other.example/x"), "https://other.example/x");
    assert_eq!(resolve(base, "/root.mp4"), "https://cdn.example/root.mp4");
    assert_eq!(resolve(base, "seg1.ts"), "https://cdn.example/v/a/seg1.ts");
    assert_eq!(resolve("https://h.example", "x"), "https://h.example/x");
}

fn ctx(extra: &[(&str, &str)], captured: bool) -> Context {
    Context {
        extra: extra.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        captured,
        cookies_allowed: true,
        manager: None,
    }
}

fn find(h: &[(String, String)], n: &str) -> Option<String> {
    h.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.clone())
}

#[test]
fn the_proxys_headers_follow_the_pages_request() {
    // Nothing known of the page's request: a player on the referer's page sends its Origin.
    let h = request_headers("https://embed.example/e/1", Some("bytes=0-"), &ctx(&[], false));
    assert_eq!(find(&h, "referer").as_deref(), Some("https://embed.example/e/1"));
    assert_eq!(find(&h, "origin").as_deref(), Some("https://embed.example"));
    assert_eq!(find(&h, "range").as_deref(), Some("bytes=0-"));
    // The request was seen and had no Origin (a `<video>` element): none is made up.
    let h = request_headers("https://embed.example/e/1", None, &ctx(&[("Accept", "*/*")], true));
    assert_eq!(find(&h, "origin"), None);
    // It had one: sent as it was.
    let h = request_headers("https://e/", None, &ctx(&[("Origin", "https://embed.example")], true));
    assert_eq!(find(&h, "origin").as_deref(), Some("https://embed.example"));
    // The view's own range wins over a captured one.
    let h = request_headers("https://e/", Some("bytes=9-"), &ctx(&[("Range", "bytes=0-")], true));
    assert_eq!(h.iter().filter(|(k, _)| k.eq_ignore_ascii_case("range")).count(), 1);
    assert_eq!(find(&h, "range").as_deref(), Some("bytes=9-"));
}
