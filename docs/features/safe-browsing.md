# Safe Browsing

Axion warns before a page that is on a list of known **phishing**, **malware** or
**unwanted-software** sites, and refuses downloads from them. It needs no Google API key and **no
address ever leaves the computer**.

## Design

Google's Safe Browsing "Lookup" and "Update" APIs need a key and tell Google (directly or through
hash prefixes) what you visit. Axion does the opposite: the *lists come to the device*, the
matching happens on the device.

1. **Lists.** Plain-text files with one host or URL per line, downloaded in the background
   (`safe_browsing.update_hours`, default 24, and "Update now" in Settings) with the same
   mechanism as Shields' filter lists: a worker thread, a size cap, atomic cache writes, the cached
   copy stays in use when a download fails, a `downloaded.stamp` and an inline status row in
   Settings (`UpdateStatus`). Downloading a whole list says nothing about what you browse.
2. **Compact tables.** Each list is parsed once and stored as two sorted tables of 64-bit hashes
   (hosts, and `host[:port]/path[?query]` keys for URL-level entries): 8 bytes an entry, in
   `<profile>/safe-browsing/<hash>.sbl` (magic, version, kind, fetched time, counts, tables,
   checksum; atomic write; a wrong version or a damaged file just means "download again"). The
   list's text is not kept. A 64-bit hash makes a false positive about 1 in 10^13 per list lookup;
   a collision could only warn about a page, never hide one.
3. **Matching.** A lookup normalises the address (lower case, punycode, no trailing dot, default
   ports dropped), then tests the **host and each parent domain down to the registrable domain**
   (public-suffix aware: an entry for `blogspot.com` is not reached from every blog, and
   `bad.example.com` does not list `example.com` or `good.example.com`) and the URL keys (a path
   entry matches with any query, a query entry only with that query). That is a handful of binary
   searches: about a microsecond at 400,000 entries, no allocation per entry, no locks held while
   searching. It is safe on Chromium's IO thread (it only reads an `Arc<Matcher>`).
4. **Memory.** `safe_browsing.max_memory_mb` (default 32) caps the tables of all lists together;
   lists are loaded in order and one that does not fit is left out (Settings says so).
5. **Loading** happens on a worker thread at start; until it is done nothing is matched (fail
   open), and the cache load takes milliseconds.

The code is the crate `axion-safebrowsing` (no UI or rendering dependency). The engine asks it
through `axion_engine::RequestPolicy`: the browser wraps its policy in `SafePolicy`
(`axion-app/src/safe_browsing.rs`), which asks Safe Browsing first and leaves everything else to
Shields.

### What is checked

| Request | Check | On a hit |
|---|---|---|
| top-level navigation (typed, clicked, redirected) | list hit, then the heuristics | **warning page** (`axion://warning/`) in place of the page; the site is never contacted |
| iframe (`safe_browsing.check_subframes`) | list hit, any kind | request blocked |
| other resources (same switch) | list hit of a **malware** list | request blocked |
| download (`RequestPolicy::check_download`) | the file's address (before and after redirects) and the page it was linked from (malware lists) | download cancelled before a byte is saved; the Downloads sheet lists it as "Blocked: known malware source" |
| favicons | the page and the icon address | not fetched (the engine fetches them outside the policy) |

Private tabs are protected equally.

### The warning page

A full page in Axion's own style (red for list hits, amber for the heuristics) served by the
internal pages (`axion://warning/?k=KIND&u=ADDRESS&m=ENTRY&l=LIST&t=TIME`, the data travels in the
address so every tab has its own). Titles: "Deceptive site ahead" (phishing), "Malware site
ahead", "Unwanted software ahead".

- **Back to safety** (primary): history back, or the home page when the tab opened on the warning.
- **Details**: the address, the matched list entry, the list's name, when it was downloaded, and why
  it is blocked.
- **Visit this site anyway** (small): asks once more ("Only continue if you trust ...") and offers
  **Always allow this site**. Without it the exception lasts until Axion quits; with it the host
  goes to `safe_browsing.exceptions`. In **private tabs** the exception is kept in memory only and
  is dropped when the private tabs are gone, even if "Always" was ticked. Exceptions are per exact
  host. (CLAUDE.md: never weaken a default to fix a site: there is a per-site exception instead.)
- **Report a false positive**: opens the list's issue tracker (`report_url`) in a tab. Nothing is
  sent automatically.

The page's buttons are messages to the browser (`back`, `proceed`, `report`); the browser never
trusts the page for *what* to continue to, it reads the tab's own address again and only accepts
`http(s)` addresses. The engine only lets a page navigate to `axion://warning/` when the request
policy itself redirected there (`Network::policy_redirects`), so a web page cannot show a fake
warning.

The page-info popover shows **"Blocked by Safe Browsing"** with the list's name while an exception
for the page is in force.

### Heuristics (`safe_browsing.heuristics`, default on)

Conservative, list-free, **never a block**: they show the amber page with "Continue anyway" and
no confirmation step.

- **Credentials that look like a host**: `https://paypal.com@evil.example/` (the user-info part
  contains a dotted host-like name that is not the real host).
- **Mixed scripts**: one name label with Latin and Cyrillic or Greek letters.
- **Look-alikes of ~110 well-known sites** (`heuristics::TOP_SITES`): a name that becomes one of
  them when Cyrillic/Greek/accented look-alike letters are replaced by their Latin twins (all-Cyrillic
  `xn--80ak6aa92e.com` for apple.com, `paypál.com`). Honest international names (`bücher.example`,
  `пример.рф`) pass.

## Configuration

```toml
[safe_browsing]
enabled = true           # warn before known bad sites
check_subframes = true   # also frames, and malware hosts for other requests
heuristics = true        # lookalike / deceptive-URL warnings
update_hours = 24
max_memory_mb = 32
exceptions = []          # hosts you chose to visit anyway ("Always allow this site")

[[safe_browsing.lists]]
name = "Phishing.Database"
url = "https://raw.githubusercontent.com/mitchellkrogza/Phishing.Database/master/phishing-domains-ACTIVE.txt"
kind = "phishing"        # phishing | malware | unwanted
enabled = true
report_url = "https://github.com/mitchellkrogza/Phishing.Database/issues"
```

An explicit `[[safe_browsing.lists]]` replaces the default list. Settings › Privacy & Shields ›
Safe Browsing has the switches, the table of lists (on/off, kind, entries, age, Remove, Add), "Update
Now" with its inline status, and the exceptions with Remove.

Accepted list formats (a line each; `#`, `!`, `;`, `//` and `[...]` lines are comments): bare hosts,
`*.host` and `||host^` (a host and its subdomains), hosts-file lines (`0.0.0.0 host`), URLs (a URL
with a path or query matches that address only; one without is a host entry). Lines that are none of
these are skipped and counted; a download without a single usable entry (an error page) is refused
and never replaces a good cached list.

## Sources and licences

| List | Kind | Licence | Notes |
|---|---|---|---|
| [Phishing.Database](https://github.com/mitchellkrogza/Phishing.Database) `phishing-domains-ACTIVE.txt` | phishing | MIT (the repository's licence; redistribution and use are free) | **default**; measured 2026-12-13: 393,209 domains, 10.8 MB |
| abuse.ch URLhaus (`https://urlhaus.abuse.ch/downloads/text_online/`, `.../hostfile/`) | malware | CC0 | **not usable as given: HTTP 410.** Since 21 October 2026 abuse.ch file exports need a (free) Auth-Key, the legacy URLs answer "410 Gone". Axion sends no credentials and has no key field, so URLhaus is not a default. |

Other free feeds (for example Hagezi's lists are GPL-3.0 and are therefore not shipped as
defaults, even though a user may add them) can be added in Settings or `config.toml`. **There is no
malware list in the default set**: only a feed that needs no key and permits redistribution can
be one; see the open decision in the pull request.

Licence statements above are from the projects' own pages as of the audit; they were not verified
by a lawyer.

## Measured (2026-12-13, release build, Phishing.Database)

| | |
|---|---|
| entries | 393,209 hosts |
| download | 10.8 MB, about 0.3 s on the test connection |
| parse | 91 ms (once, in the update thread) |
| cache file / tables in memory | 3.0 MB / 3.0 MB (8 bytes an entry) |
| cache load at start | 2-3 ms |
| lookup (`decide`, with URL parsing) | about 1 µs |
| false hits for 200,000 unrelated hosts | 0 |

(`AXION_SB_BENCH_FILE=list.txt cargo test -p axion-safebrowsing --release -- --ignored bench --nocapture`)

## Tests

Unit tests in the crate (host normalisation, parent-domain matching, list parsing, the cache round
trip and version mismatch, the memory limit, exceptions, heuristics, the decision per context, an
update against a local HTTP server), `tests/lists.rs` with a fixture list, and the app's
settings, request-policy glue and internal-page tests. End to end on local test servers: a list
served from `http://127.0.0.1`, `bad.localhost` and `malware.localhost` as the listed hosts:
warning page, Details, the confirm step, "Visit anyway", a clicked link and an iframe to a listed
host, a redirect to a listed host, the amber page for `http://paypal.com@good.localhost/`.
