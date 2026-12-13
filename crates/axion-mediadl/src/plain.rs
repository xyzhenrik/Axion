//! Plain media files (mp4, webm, mp3, ogg, m4a …): one request, written to a `.part` file that
//! a later attempt continues with a range request (a connection that breaks off, a stopped
//! and restarted download). A host that ignores ranges is started over.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use crate::error::Failure;
use crate::http::Http;

/// What a finished fetch knows.
#[derive(Debug, PartialEq, Eq)]
pub struct Fetched {
    pub size: u64,
    pub content_type: String,
}

/// Fetches `url` into `part`, continuing what is there. `progress(received, total)` runs as
/// bytes arrive.
pub fn fetch(
    http: &Http,
    url: &str,
    part: &Path,
    retries: u32,
    progress: &(dyn Fn(u64, Option<u64>) + Sync),
) -> Result<Fetched, Failure> {
    let mut failures = 0;
    let mut content_type = String::new();
    loop {
        http.check()?;
        let have = std::fs::metadata(part).map_or(0, |m| m.len());
        // Always ranged, as a browser's media request is (`bytes=0-` first): a host that
        // only serves ranges answers, one that ignores them sends the whole file.
        let range = Some((have, None));
        let mut reply = http.open(url, range)?;
        if reply.content_type.contains("html") && have == 0 {
            return Err(Failure::Invalid("the address is a web page".into()));
        }
        if !reply.content_type.is_empty() {
            content_type.clone_from(&reply.content_type);
        }
        // The range starts at (or past) the end: complete when the sizes agree, else restart.
        if reply.status == 416 {
            if have == 0 {
                return Err(Failure::Invalid("the host answers an empty range".into()));
            }
            if reply.total == Some(have) {
                return Ok(Fetched { size: have, content_type });
            }
            std::fs::remove_file(part).map_err(Failure::from)?;
            continue;
        }
        // The host answered the whole file (no range support), or the range does not continue
        // where the file ends: start over.
        let append = reply.status == 206 && reply.start == have && have > 0;
        let mut file = if append { OpenOptions::new().append(true).open(part) } else { File::create(part) }
            .map_err(Failure::from)?;
        let mut received = if append { have } else { 0 };
        let total = reply.total.map(|t| if append || reply.status == 206 { t } else { t.max(received) });
        let mut buffer = vec![0u8; 64 * 1024];
        let result = loop {
            if http.cancelled() {
                return Err(Failure::Cancelled);
            }
            match reply.body.read(&mut buffer) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    file.write_all(&buffer[..n]).map_err(Failure::from)?;
                    received += n as u64;
                    progress(received, total);
                }
                Err(e) => break Err(Failure::Network(e.to_string())),
            }
        };
        file.flush().map_err(Failure::from)?;
        // A body that ended short of what the host promised broke off.
        let complete = result.is_ok() && total.is_none_or(|t| received >= t);
        if complete {
            return Ok(Fetched { size: received, content_type });
        }
        failures += 1;
        if failures > retries {
            return Err(result
                .err()
                .unwrap_or_else(|| Failure::Network("the connection ended early".into())));
        }
        tracing::debug!(%url, received, "a download broke off, continuing");
    }
}
