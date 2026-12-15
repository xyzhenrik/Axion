//! Export and import of bookmarks and history in standard formats:
//! - bookmarks: Netscape HTML (what every browser reads) and Axion's JSON (which also carries
//!   the reading list);
//! - history: JSON and CSV (`url,title,visit_count,last_visit` with an ISO 8601 UTC time).
//!
//! Files are written to a temporary name and renamed, so a failed export never leaves half a
//! file. History is streamed in both directions (rows are read from or written to the file one
//! at a time and merged in batches), so a history of millions of rows needs no more memory
//! than a batch. What a file adds goes through the same store merge as the importers of other
//! browsers ([`crate::apply`]): bookmarks are deduplicated by URL, history merges visit counts.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use axion_store::{ExportBookmark, NewBookmark, NewHistory, Store};
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::error::{ImportError, Result};
use crate::timefmt;

/// A bookmark file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookmarkFormat {
    /// Netscape bookmark HTML.
    Html,
    Json,
}

/// A history file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryFormat {
    Json,
    Csv,
}

impl BookmarkFormat {
    pub fn extension(self) -> &'static str {
        match self {
            BookmarkFormat::Html => "html",
            BookmarkFormat::Json => "json",
        }
    }
}

impl HistoryFormat {
    pub fn extension(self) -> &'static str {
        match self {
            HistoryFormat::Json => "json",
            HistoryFormat::Csv => "csv",
        }
    }
}

/// The marker of Axion's own bookmark and history JSON.
pub const BOOKMARKS_FORMAT: &str = "axion-bookmarks";
pub const HISTORY_FORMAT: &str = "axion-history";

fn io_error(path: &Path, source: std::io::Error) -> ImportError {
    ImportError::Io { path: path.to_owned(), source }
}

/// Writes through `fill` to a temporary file beside `path`, then renames it into place.
fn write_atomically(path: &Path, fill: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<()> {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    let tmp = path.with_file_name(name);
    let file = File::create(&tmp).map_err(|e| io_error(&tmp, e))?;
    let mut out = BufWriter::new(file);
    let result = fill(&mut out).and_then(|()| out.flush().map_err(|e| io_error(&tmp, e)));
    drop(out);
    match result {
        Ok(()) => std::fs::rename(&tmp, path).map_err(|e| io_error(path, e)),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

// ---- bookmarks out ----

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[derive(Default)]
struct Folder {
    name: String,
    items: Vec<usize>,
    children: Vec<Folder>,
}

fn place<'a>(root: &'a mut Folder, path: &str) -> &'a mut Folder {
    let mut here = root;
    for part in path.split(" / ").map(str::trim).filter(|p| !p.is_empty()) {
        let i = match here.children.iter().position(|c| c.name == part) {
            Some(i) => i,
            None => {
                here.children.push(Folder { name: part.to_owned(), ..Folder::default() });
                here.children.len() - 1
            }
        };
        here = &mut here.children[i];
    }
    here
}

fn write_folder(
    out: &mut impl Write,
    folder: &Folder,
    all: &[ExportBookmark],
    depth: usize,
    toolbar: bool,
) -> std::io::Result<()> {
    let pad = "    ".repeat(depth);
    let mut line = String::new();
    let _ = write!(line, "{pad}<DT><H3 ADD_DATE=\"0\"");
    if toolbar {
        line.push_str(" PERSONAL_TOOLBAR_FOLDER=\"true\"");
    }
    let _ = writeln!(line, ">{}</H3>\n{pad}<DL><p>", escape_html(&folder.name));
    out.write_all(line.as_bytes())?;
    write_children(out, folder, all, depth + 1)?;
    writeln!(out, "{pad}</DL><p>")
}

fn write_children(
    out: &mut impl Write,
    folder: &Folder,
    all: &[ExportBookmark],
    depth: usize,
) -> std::io::Result<()> {
    let pad = "    ".repeat(depth);
    for &i in &folder.items {
        let b = &all[i];
        writeln!(
            out,
            "{pad}<DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>",
            escape_html(&b.url),
            b.created.max(0),
            escape_html(&b.title)
        )?;
    }
    for child in &folder.children {
        write_folder(out, child, all, depth, false)?;
    }
    Ok(())
}

/// Netscape bookmark HTML: top-level bookmarks go in the "Bookmarks Bar" folder (marked as the
/// toolbar), every other folder is a sibling of it, nested as stored.
pub fn write_bookmarks_html(out: &mut impl Write, bookmarks: &[ExportBookmark]) -> std::io::Result<()> {
    let mut bar = Folder { name: "Bookmarks Bar".to_owned(), ..Folder::default() };
    let mut others = Folder::default();
    for (i, b) in bookmarks.iter().enumerate() {
        if b.folder_path.trim().is_empty() {
            bar.items.push(i);
        } else {
            place(&mut others, &b.folder_path).items.push(i);
        }
    }
    out.write_all(
        b"<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<!-- This is an automatically generated file.\n     It will be read and overwritten.\n     DO NOT EDIT! -->\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    )?;
    write_folder(out, &bar, bookmarks, 1, true)?;
    for child in &others.children {
        write_folder(out, child, bookmarks, 1, false)?;
    }
    // Folders only ever hold their own bookmarks; ones with an empty path are on the bar.
    out.write_all(b"</DL><p>\n")
}

/// Axion's bookmark JSON. `reading_list` is `(url, title, added)`.
pub fn write_bookmarks_json(
    out: &mut impl Write,
    bookmarks: &[ExportBookmark],
    reading_list: &[(String, String, i64)],
) -> Result<()> {
    let items: Vec<serde_json::Value> = bookmarks
        .iter()
        .map(|b| {
            let folders: Vec<&str> =
                b.folder_path.split(" / ").map(str::trim).filter(|p| !p.is_empty()).collect();
            serde_json::json!({ "url": b.url, "title": b.title, "folders": folders, "added": b.created })
        })
        .collect();
    let reading: Vec<serde_json::Value> = reading_list
        .iter()
        .map(|(url, title, added)| serde_json::json!({ "url": url, "title": title, "added": added }))
        .collect();
    let doc = serde_json::json!({
        "format": BOOKMARKS_FORMAT,
        "version": 1,
        "bookmarks": items,
        "reading_list": reading,
    });
    serde_json::to_writer_pretty(&mut *out, &doc)?;
    out.write_all(b"\n").map_err(|e| ImportError::Format(e.to_string()))
}

/// Writes every bookmark of `store` to `path` (JSON: and the reading list); returns how many
/// bookmarks.
pub fn export_bookmarks(store: &Store, path: &Path, format: BookmarkFormat) -> Result<usize> {
    let bookmarks = store.export_bookmarks()?;
    // Axion's own format carries the reading list too.
    let reading_list = match format {
        BookmarkFormat::Html => Vec::new(),
        BookmarkFormat::Json => store.export_reading_list()?,
    };
    write_atomically(path, |out| match format {
        BookmarkFormat::Html => write_bookmarks_html(out, &bookmarks).map_err(|e| io_error(path, e)),
        BookmarkFormat::Json => write_bookmarks_json(out, &bookmarks, &reading_list),
    })?;
    Ok(bookmarks.len())
}

// ---- history out ----

fn csv_field(out: &mut String, text: &str) {
    if text.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&text.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(text);
    }
}

/// Writes the most recent `limit` history entries of `store` to `path` (rows are streamed from
/// the database); `progress` gets the count so far every few thousand rows. Returns the count.
pub fn export_history(
    store: &Store,
    path: &Path,
    format: HistoryFormat,
    limit: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<usize> {
    /// A writer that remembers its first failure, so the row callback can just keep going.
    struct Out<'a> {
        out: &'a mut BufWriter<File>,
        failure: Option<std::io::Error>,
    }
    impl Out<'_> {
        fn put(&mut self, bytes: &[u8]) {
            if self.failure.is_none()
                && let Err(e) = self.out.write_all(bytes)
            {
                self.failure = Some(e);
            }
        }
    }
    let mut count = 0usize;
    write_atomically(path, |file| {
        let mut w = Out { out: file, failure: None };
        match format {
            HistoryFormat::Csv => w.put(b"url,title,visit_count,last_visit\n"),
            HistoryFormat::Json => w.put(
                format!("{{\n  \"format\": \"{HISTORY_FORMAT}\",\n  \"version\": 1,\n  \"history\": [")
                    .as_bytes(),
            ),
        }
        store.for_each_history(limit, |e| {
            let mut row = String::new();
            match format {
                HistoryFormat::Csv => {
                    csv_field(&mut row, &e.url);
                    row.push(',');
                    csv_field(&mut row, &e.title);
                    let _ = writeln!(row, ",{},{}", e.visit_count, timefmt::to_iso(e.last_visit));
                }
                HistoryFormat::Json => {
                    let value = serde_json::json!({
                        "url": e.url, "title": e.title, "visit_count": e.visit_count,
                        "last_visit": timefmt::to_iso(e.last_visit), "last_visit_unix": e.last_visit,
                    });
                    row.push_str(if count == 0 { "\n    " } else { ",\n    " });
                    row.push_str(&value.to_string());
                }
            }
            w.put(row.as_bytes());
            count += 1;
            if count.is_multiple_of(5000) {
                progress(count);
            }
            w.failure.is_none()
        })?;
        if matches!(format, HistoryFormat::Json) {
            w.put(if count == 0 { b"]\n}\n" } else { b"\n  ]\n}\n" });
        }
        w.failure.map_or(Ok(()), |e| Err(io_error(path, e)))
    })?;
    progress(count);
    Ok(count)
}

// ---- history in ----

/// How many entries were read and merged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistoryReport {
    pub added: usize,
    pub existing: usize,
    pub skipped: usize,
}

/// Collects rows into batches and merges each into the store.
struct Sink<'a> {
    store: &'a Store,
    batch: Vec<NewHistory>,
    size: usize,
    max: usize,
    seen: usize,
    report: HistoryReport,
    progress: &'a mut dyn FnMut(usize),
    failure: Option<ImportError>,
}

impl Sink<'_> {
    fn push(&mut self, row: NewHistory) {
        if self.seen >= self.max || self.failure.is_some() {
            return;
        }
        self.seen += 1;
        self.batch.push(row);
        if self.batch.len() >= self.size {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        match self.store.merge_history(&self.batch) {
            Ok(c) => {
                self.report.added += c.added;
                self.report.existing += c.existing;
                self.report.skipped += c.skipped;
            }
            Err(e) => self.failure = Some(e.into()),
        }
        self.batch.clear();
        (self.progress)(self.seen);
    }
}

/// Merges a history file (Axion's JSON, a plain JSON list of such rows, or CSV) into `store`,
/// at most `max_items` rows, `batch_size` per transaction; `progress` gets the number of rows
/// read after each batch. The format is told by content.
pub fn import_history_file(
    store: &Store,
    path: &Path,
    max_items: usize,
    batch_size: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<HistoryReport> {
    let file = File::open(path).map_err(|e| io_error(path, e))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let first = loop {
        let buf = reader.fill_buf().map_err(|e| io_error(path, e))?;
        let Some(&b) = buf.first() else { return Ok(HistoryReport::default()) };
        // Skip a byte order mark and leading white space.
        if b.is_ascii_whitespace() || b == 0xEF || b == 0xBB || b == 0xBF {
            reader.consume(1);
        } else {
            break b;
        }
    };
    let mut sink = Sink {
        store,
        batch: Vec::new(),
        size: batch_size.max(1),
        max: max_items,
        seen: 0,
        report: HistoryReport::default(),
        progress,
        failure: None,
    };
    if first == b'{' || first == b'[' {
        read_json_rows(reader, &mut sink)?;
    } else {
        read_csv_rows(reader, &mut sink, path)?;
    }
    sink.flush();
    match sink.failure.take() {
        Some(e) => Err(e),
        None => Ok(sink.report),
    }
}

fn row_from_json(value: &serde_json::Value) -> Option<NewHistory> {
    let url = value.get("url")?.as_str()?.trim().to_owned();
    if url.is_empty() {
        return None;
    }
    let title = value.get("title").and_then(|t| t.as_str()).unwrap_or_default().to_owned();
    let visit_count = value
        .get("visit_count")
        .or_else(|| value.get("visitCount"))
        .and_then(serde_json::Value::as_u64)
        .map_or(1, |n| u32::try_from(n).unwrap_or(u32::MAX));
    let last_visit = value
        .get("last_visit_unix")
        .and_then(serde_json::Value::as_i64)
        .or_else(|| match value.get("last_visit") {
            Some(serde_json::Value::String(s)) => timefmt::from_iso(s),
            Some(serde_json::Value::Number(n)) => n.as_i64().map(crate::text::guess_to_unix),
            _ => None,
        })
        .unwrap_or(0);
    Some(NewHistory { url, title, visit_count, last_visit })
}

/// Feeds each element of a sequence to the sink without collecting them.
struct Rows<'a, 'b>(&'a mut Sink<'b>);

impl<'de> DeserializeSeed<'de> for Rows<'_, '_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Rows<'_, '_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a list of history entries")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<(), A::Error> {
        while let Some(value) = seq.next_element::<serde_json::Value>()? {
            if let Some(row) = row_from_json(&value) {
                self.0.push(row);
            } else {
                self.0.report.skipped += 1;
            }
        }
        Ok(())
    }
}

struct Root<'a, 'b>(&'a mut Sink<'b>);

impl<'de> Visitor<'de> for Root<'_, '_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an Axion history file or a list of history entries")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> std::result::Result<(), A::Error> {
        Rows(self.0).visit_seq(seq)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            if key == "history" || key == "entries" {
                map.next_value_seed(Rows(&mut *self.0))?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for Root<'_, '_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

fn read_json_rows(reader: impl std::io::Read, sink: &mut Sink<'_>) -> Result<()> {
    let mut de = serde_json::Deserializer::from_reader(reader);
    let result = Root(sink).deserialize(&mut de);
    if let Some(e) = sink.failure.take() {
        return Err(e);
    }
    result.map_err(Into::into)
}

/// One CSV record from `reader`: fields split at commas, quotes (`""` for a quote, line
/// breaks allowed inside), `\n` or `\r\n` ends. `None` at the end of the input.
fn csv_record(reader: &mut impl BufRead, path: &Path) -> Result<Option<Vec<String>>> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut line = String::new();
    let mut any = false;
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| io_error(path, e))?;
        if n == 0 {
            if !any {
                return Ok(None);
            }
            break;
        }
        any = true;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' if quoted && chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' if quoted => quoted = false,
                '"' if field.is_empty() => quoted = true,
                ',' if !quoted => fields.push(std::mem::take(&mut field)),
                '\n' | '\r' if !quoted => {}
                c => field.push(c),
            }
        }
        if !quoted {
            break;
        }
    }
    fields.push(field);
    Ok(Some(fields))
}

fn read_csv_rows(mut reader: impl BufRead, sink: &mut Sink<'_>, path: &Path) -> Result<()> {
    let Some(header) = csv_record(&mut reader, path)? else { return Ok(()) };
    let column = |names: &[&str]| {
        header.iter().position(|h| {
            names.iter().any(|n| h.trim().trim_start_matches('\u{feff}').eq_ignore_ascii_case(n))
        })
    };
    let (Some(url), title) = (column(&["url", "address", "uri"]), column(&["title", "name"])) else {
        return Err(ImportError::Format("the CSV has no url column".into()));
    };
    let count = column(&["visit_count", "visits", "visitcount"]);
    let last = column(&["last_visit", "last_visit_time", "lastvisit", "date", "time"]);
    while let Some(record) = csv_record(&mut reader, path)? {
        if sink.failure.is_some() || sink.seen >= sink.max {
            break;
        }
        let get = |i: Option<usize>| i.and_then(|i| record.get(i)).map_or("", |s| s.trim());
        let address = get(Some(url));
        if address.is_empty() {
            if record.iter().any(|f| !f.trim().is_empty()) {
                sink.report.skipped += 1;
            }
            continue;
        }
        sink.push(NewHistory {
            url: address.to_owned(),
            title: record.get(title.unwrap_or(usize::MAX)).cloned().unwrap_or_default(),
            visit_count: get(count).parse().unwrap_or(1),
            last_visit: timefmt::from_iso(get(last)).unwrap_or(0),
        });
    }
    Ok(())
}

// ---- bookmarks in ----

/// Axion's bookmark JSON, if `value` is one.
pub(crate) fn parse_axion_bookmarks(value: &serde_json::Value) -> Option<Vec<crate::ImportBookmark>> {
    if value.get("format")?.as_str()? != BOOKMARKS_FORMAT {
        return None;
    }
    let list = value.get("bookmarks")?.as_array()?;
    Some(
        list.iter()
            .filter_map(|b| {
                let url = crate::text::clean_url(b.get("url")?.as_str()?)?;
                let folders = b
                    .get("folders")
                    .and_then(|f| f.as_array())
                    .map(|f| f.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default();
                Some(crate::ImportBookmark {
                    url,
                    title: b.get("title").and_then(|t| t.as_str()).unwrap_or_default().to_owned(),
                    folders,
                    added: b.get("added").and_then(serde_json::Value::as_i64).unwrap_or(0),
                })
            })
            .collect(),
    )
}

/// The reading list of an Axion bookmark file as `(url, title, added)`.
pub fn reading_list_of(text: &str) -> Vec<(String, String, i64)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    value
        .get("reading_list")
        .and_then(|l| l.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|i| {
                    Some((
                        i.get("url")?.as_str()?.to_owned(),
                        i.get("title").and_then(|t| t.as_str()).unwrap_or_default().to_owned(),
                        i.get("added").and_then(serde_json::Value::as_i64).unwrap_or(0),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Merges bookmarks into `store` in batches of `batch_size`, calling `progress` with the number
/// done; a bookmark whose URL exists is left alone.
pub fn merge_bookmarks(
    store: &Store,
    bookmarks: &[crate::ImportBookmark],
    now: i64,
    batch_size: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<axion_store::ImportCounts> {
    let mut total = axion_store::ImportCounts::default();
    let mut done = 0;
    for chunk in bookmarks.chunks(batch_size.max(1)) {
        let items: Vec<NewBookmark> = chunk
            .iter()
            .map(|b| NewBookmark {
                url: b.url.clone(),
                title: b.title.clone(),
                folder_path: b.folder_path(),
                created: b.added,
            })
            .collect();
        let c = store.import_bookmarks(&items, now)?;
        total.added += c.added;
        total.existing += c.existing;
        total.skipped += c.skipped;
        done += chunk.len();
        progress(done);
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;

    fn bm(url: &str, title: &str, folder: &str, created: i64) -> ExportBookmark {
        ExportBookmark { url: url.into(), title: title.into(), folder_path: folder.into(), created }
    }

    fn html_of(list: &[ExportBookmark]) -> String {
        let mut out = Vec::new();
        write_bookmarks_html(&mut out, list).expect("write");
        String::from_utf8(out).expect("utf8")
    }

    fn sorted(mut v: Vec<(String, String, String, i64)>) -> Vec<(String, String, String, i64)> {
        v.sort();
        v
    }

    fn flat(list: &[crate::ImportBookmark]) -> Vec<(String, String, String, i64)> {
        sorted(list.iter().map(|b| (b.url.clone(), b.title.clone(), b.folder_path(), b.added)).collect())
    }

    fn sample() -> Vec<ExportBookmark> {
        vec![
            bm("https://top.example/?a=1&b=2", "Top & <Bar> \"quoted\" 'single'", "", 1_700_000_000),
            bm("https://a.example/x", "Deep", "Dev / Rust / Crates", 1_700_000_100),
            bm("https://b.example/", "Sibling", "Dev / Go", 1_700_000_200),
            bm("https://c.example/", "Ünïcödé 日本語 \u{1F600}", "Fünf / 日本", 1_700_000_300),
            bm("https://d.example/", "Other", "Reading", 1_700_000_400),
        ]
    }

    #[test]
    fn netscape_html_round_trips_folders_and_special_characters() {
        let html = html_of(&sample());
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        assert!(html.contains("&lt;Bar&gt;") && html.contains("a=1&amp;b=2"));
        let back = crate::parse_bookmarks(&html, &Limits::default()).expect("parse");
        let want: Vec<_> = sample()
            .iter()
            .map(|b| (b.url.clone(), b.title.clone(), b.folder_path.clone(), b.created))
            .collect();
        assert_eq!(flat(&back), sorted(want));
    }

    #[test]
    fn json_round_trips_and_carries_the_reading_list() {
        let mut out = Vec::new();
        write_bookmarks_json(&mut out, &sample(), &[("https://r.example/".into(), "R".into(), 5)])
            .expect("write");
        let text = String::from_utf8(out).expect("utf8");
        let back = crate::parse_bookmarks(&text, &Limits::default()).expect("parse");
        let want: Vec<_> = sample()
            .iter()
            .map(|b| (b.url.clone(), b.title.clone(), b.folder_path.clone(), b.created))
            .collect();
        assert_eq!(flat(&back), sorted(want));
        assert_eq!(reading_list_of(&text), vec![("https://r.example/".to_owned(), "R".to_owned(), 5)]);
    }

    #[test]
    fn deep_nesting_and_a_huge_list_survive() {
        let deep: Vec<String> = (0..40).map(|i| format!("f{i}")).collect();
        let mut list = vec![bm("https://deep.example/", "Deep", &deep.join(" / "), 1)];
        for i in 0..20_000 {
            list.push(bm(
                &format!("https://h{i}.example/p?q={i}"),
                &format!("Title {i}"),
                &format!("Bulk / {}", i % 50),
                1 + i,
            ));
        }
        let html = html_of(&list);
        let back = crate::parse_bookmarks(&html, &Limits::default()).expect("parse");
        assert_eq!(back.len(), list.len());
        assert_eq!(back[0].folders.len(), 40);
    }

    #[test]
    fn store_export_and_import_round_trip_without_duplicates() {
        let a = Store::in_memory().expect("store");
        a.add_bookmark("https://one.example/", "One", 10).expect("add");
        a.import_bookmarks(
            &[NewBookmark {
                url: "https://two.example/".into(),
                title: "Two".into(),
                folder_path: "X / Y".into(),
                created: 20,
            }],
            1,
        )
        .expect("import");
        let dir = tempfile::tempdir().expect("dir");
        for format in [BookmarkFormat::Html, BookmarkFormat::Json] {
            let path = dir.path().join(format!("b.{}", format.extension()));
            assert_eq!(export_bookmarks(&a, &path, format).expect("export"), 2);
            let b = Store::in_memory().expect("store");
            let data = crate::read_file(&path, &Limits::default()).expect("read");
            let counts = merge_bookmarks(&b, &data.bookmarks, 99, 1, &mut |_| {}).expect("merge");
            assert_eq!((counts.added, counts.existing), (2, 0));
            let again = merge_bookmarks(&b, &data.bookmarks, 99, 5000, &mut |_| {}).expect("merge");
            assert_eq!((again.added, again.existing), (0, 2));
            let got = b.export_bookmarks().expect("export");
            assert_eq!(
                got.iter().find(|x| x.url == "https://two.example/").map(|x| x.folder_path.as_str()),
                Some("X / Y")
            );
            assert_eq!(got.iter().find(|x| x.url == "https://one.example/").map(|x| x.created), Some(10));
        }
        assert!(!dir.path().join("b.html.part").exists());
    }

    /// The JSON export carries the reading list and an import brings it back (the HTML one
    /// has no place for it).
    #[test]
    fn reading_list_round_trips_through_the_json_file() {
        let a = Store::in_memory().expect("store");
        a.add_reading_item("https://read.example/later", "Later", None, 30).expect("add");
        let dir = tempfile::tempdir().expect("dir");
        for format in [BookmarkFormat::Html, BookmarkFormat::Json] {
            let path = dir.path().join(format!("r.{}", format.extension()));
            export_bookmarks(&a, &path, format).expect("export");
            let data = crate::read_file(&path, &Limits::default()).expect("read");
            let b = Store::in_memory().expect("store");
            let counts = b.import_reading_list(&data.reading_list, 99).expect("import");
            let want = usize::from(format == BookmarkFormat::Json);
            assert_eq!(counts.added, want, "{format:?}");
            assert_eq!(b.export_reading_list().expect("list").len(), want);
        }
    }

    fn history_store() -> Store {
        let s = Store::in_memory().expect("store");
        s.merge_history(&[
            NewHistory {
                url: "https://a.example/?x=1,2".into(),
                title: "A, \"the\" first\nline".into(),
                visit_count: 3,
                last_visit: 1_700_000_000,
            },
            NewHistory {
                url: "https://b.example/".into(),
                title: "Bé 日本".into(),
                visit_count: 1,
                last_visit: 1_600_000_000,
            },
        ])
        .expect("merge");
        s
    }

    #[test]
    fn history_round_trips_through_json_and_csv() {
        let dir = tempfile::tempdir().expect("dir");
        for format in [HistoryFormat::Json, HistoryFormat::Csv] {
            let src = history_store();
            let path = dir.path().join(format!("h.{}", format.extension()));
            assert_eq!(export_history(&src, &path, format, usize::MAX, &mut |_| {}).expect("export"), 2);
            if format == HistoryFormat::Csv {
                let text = std::fs::read_to_string(&path).expect("read");
                assert!(text.starts_with("url,title,visit_count,last_visit\n"));
                assert!(text.contains("2023-11-14T22:13:20Z"));
            }
            let dst = Store::in_memory().expect("store");
            let mut last = 0;
            let report = import_history_file(&dst, &path, usize::MAX, 1, &mut |n| last = n).expect("import");
            assert_eq!((report.added, report.existing), (2, 0));
            assert_eq!(last, 2);
            let mut rows = Vec::new();
            dst.for_each_history(10, |e| {
                rows.push(e);
                true
            })
            .expect("rows");
            assert_eq!(rows[0].title, "A, \"the\" first\nline");
            assert_eq!((rows[0].visit_count, rows[0].last_visit), (3, 1_700_000_000));
            assert_eq!(rows[1].title, "Bé 日本");
            // Importing again changes nothing.
            let again = import_history_file(&dst, &path, usize::MAX, 5000, &mut |_| {}).expect("import");
            assert_eq!((again.added, again.existing), (0, 2));
        }
    }

    #[test]
    fn history_import_tolerates_foreign_files_and_respects_the_cap() {
        let dir = tempfile::tempdir().expect("dir");
        let json = dir.path().join("list.json");
        std::fs::write(&json, "\u{feff}[{\"url\":\"https://x.example/\",\"title\":\"X\",\"last_visit\":\"2024-01-02 03:04:05+01:00\"},{\"nourl\":1},{\"url\":\"https://y.example/\",\"last_visit\":1700000000000}]").expect("write");
        let store = Store::in_memory().expect("store");
        let r = import_history_file(&store, &json, usize::MAX, 10, &mut |_| {}).expect("import");
        assert_eq!((r.added, r.skipped), (2, 1));
        let csv = dir.path().join("h.csv");
        std::fs::write(&csv, "Title,URL,Visits,Date\r\nT,https://z.example/,4,2024-01-02T03:04:05Z\r\n")
            .expect("write");
        let r = import_history_file(&store, &csv, usize::MAX, 10, &mut |_| {}).expect("import");
        assert_eq!(r.added, 1);
        let capped = Store::in_memory().expect("store");
        let r = import_history_file(&capped, &json, 1, 10, &mut |_| {}).expect("import");
        assert_eq!(r.added, 1);
        std::fs::write(&csv, "a,b\n1,2\n").expect("write");
        assert!(import_history_file(&capped, &csv, 10, 10, &mut |_| {}).is_err());
        std::fs::write(&json, "{\"history\": [{\"url\": ").expect("write");
        assert!(import_history_file(&capped, &json, 10, 10, &mut |_| {}).is_err());
    }

    #[test]
    fn a_big_history_streams_in_batches() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("big.csv");
        let mut text = String::from("url,title,visit_count,last_visit\n");
        for i in 0..30_000 {
            let _ = writeln!(text, "https://h{i}.example/,\"T {i}\",{},2024-01-01T00:00:00Z", i % 7 + 1);
        }
        std::fs::write(&path, text).expect("write");
        let store = Store::in_memory().expect("store");
        let mut reports = 0;
        let r = import_history_file(&store, &path, usize::MAX, 5000, &mut |_| reports += 1).expect("import");
        assert_eq!(r.added, 30_000);
        assert_eq!(reports, 6);
    }
}
