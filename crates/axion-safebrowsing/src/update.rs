//! Downloading the lists: in the background, one after the other, each compiled to its cache
//! file as soon as it is in. A list that cannot be fetched keeps its cached copy.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::cache::ListData;
use crate::parse::parse_list;
use crate::{ListSpec, SafeBrowsing, lock};

/// Lists bigger than this are refused (the biggest default list is ~11 MB).
const MAX_LIST_BYTES: u64 = 64 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(90);

/// Where the update is, for the settings row that starts it (the same shape as the filter
/// lists' status).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Nothing running, nothing to report.
    #[default]
    Idle,
    Running,
    /// Finished at this time (unix seconds); `failed` are the lists that could not be
    /// downloaded (their cached copy stays in use).
    Done {
        at: u64,
        failed: Vec<String>,
    },
    /// Not a single list could be downloaded.
    Failed {
        failed: Vec<String>,
    },
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("download failed: {0}")]
    Http(#[from] ureq::Error),
    #[error("reading the list failed: {0}")]
    Read(std::io::Error),
    #[error("the answer is not a list (no entries)")]
    Empty,
}

/// Downloads and parses one list. A text without a single usable entry (an error page, a
/// login wall) is an error, so it never replaces a good cached list.
pub fn fetch(agent: &ureq::Agent, spec: &ListSpec, now: u64) -> Result<ListData, DownloadError> {
    let mut response = agent.get(&spec.url).call()?;
    let bytes =
        response.body_mut().with_config().limit(MAX_LIST_BYTES).read_to_vec().map_err(|e| match e {
            ureq::Error::Io(e) => DownloadError::Read(e),
            other => DownloadError::Http(other),
        })?;
    let entries = parse_list(&String::from_utf8_lossy(&bytes));
    if entries.is_empty() {
        return Err(DownloadError::Empty);
    }
    Ok(ListData { kind: spec.kind, fetched: now, entries })
}

impl SafeBrowsing {
    /// Whether an enabled list is missing from the cache or older than the update interval.
    pub fn is_stale(&self) -> bool {
        let s = self.settings();
        let now = unix_now();
        s.enabled
            && s.lists.iter().filter(|l| l.enabled).any(|l| match self.cache.read(&l.url) {
                Some(data) => now.saturating_sub(data.fetched) > s.update_interval.as_secs(),
                None => true,
            })
    }

    /// Starts a background download when lists are missing or stale.
    pub fn update_if_stale(self: &Arc<Self>) {
        if self.is_stale() {
            self.update_now();
        }
    }

    /// Downloads the enabled lists again in the background, unless an update is running.
    pub fn update_now(self: &Arc<Self>) {
        if self.updating.swap(true, Ordering::AcqRel) {
            return;
        }
        *lock(&self.status) = UpdateStatus::Running;
        let this = Arc::clone(self);
        let spawned =
            std::thread::Builder::new().name("safebrowsing-update".into()).spawn(move || this.run_update());
        if let Err(e) = spawned {
            tracing::warn!("could not start the Safe Browsing update: {e}");
            *lock(&self.status) = UpdateStatus::Failed { failed: Vec::new() };
            self.updating.store(false, Ordering::Release);
        }
    }

    /// The update itself (on its thread).
    fn run_update(&self) {
        let specs: Vec<ListSpec> = self.settings().lists.into_iter().filter(|l| l.enabled).collect();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(DOWNLOAD_TIMEOUT))
            .user_agent(concat!("Axion/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        let mut failed = Vec::new();
        let mut downloaded = 0;
        for spec in &specs {
            let now = unix_now();
            match fetch(&agent, spec, now) {
                Ok(data) => match self.cache.write(&spec.url, &data) {
                    Ok(()) => {
                        downloaded += 1;
                        tracing::info!(list = %spec.name, entries = data.entries.len(), "Safe Browsing list updated");
                    }
                    Err(e) => {
                        tracing::warn!(list = %spec.name, "saving a Safe Browsing list failed: {e}");
                        failed.push(spec.url.clone());
                    }
                },
                Err(e) => {
                    // The URL's host is all the log needs: lists are public.
                    tracing::warn!(list = %spec.name, "Safe Browsing list download failed: {e}");
                    failed.push(spec.url.clone());
                }
            }
        }
        let at = unix_now();
        if downloaded > 0 {
            if let Err(e) = self.cache.stamp_downloaded(at) {
                tracing::warn!("saving the Safe Browsing stamp failed: {e}");
            }
            self.reload();
        }
        *lock(&self.status) = if downloaded == 0 && !specs.is_empty() {
            UpdateStatus::Failed { failed }
        } else {
            UpdateStatus::Done { at, failed }
        };
        self.updating.store(false, Ordering::Release);
    }

    /// Where the update is (see [`UpdateStatus`]).
    pub fn update_status(&self) -> UpdateStatus {
        lock(&self.status).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, Settings};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Serves `body` (status 200) to `n` requests on a local port; returns the list's URL.
    fn serve(body: &'static str, n: usize, status: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for _ in 0..n {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}/list.txt")
    }

    fn settings(lists: Vec<(&str, String)>) -> Settings {
        Settings {
            lists: lists
                .into_iter()
                .map(|(name, url)| ListSpec {
                    name: name.into(),
                    url,
                    kind: Kind::Phishing,
                    enabled: true,
                    report_url: String::new(),
                })
                .collect(),
            ..Settings::default()
        }
    }

    fn wait_for_idle(sb: &SafeBrowsing) {
        for _ in 0..200 {
            if !matches!(sb.update_status(), UpdateStatus::Running) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("the update did not finish");
    }

    #[test]
    fn an_update_downloads_compiles_and_loads_the_lists() {
        let dir = std::env::temp_dir().join(format!("axion-sb-update-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let good = serve("# list\nbad.example\n0.0.0.0 worse.example\n", 1, "200 OK");
        let down = serve("gone", 1, "503 Service Unavailable");
        let junk = serve("<html>login</html>\n", 1, "200 OK");
        let sb = SafeBrowsing::new_offline(
            dir.clone(),
            settings(vec![("good", good.clone()), ("down", down.clone()), ("junk", junk.clone())]),
        );
        assert!(sb.is_stale());
        sb.update_now();
        wait_for_idle(&sb);
        let UpdateStatus::Done { failed, at } = sb.update_status() else {
            panic!("{:?}", sb.update_status())
        };
        assert_eq!(failed, vec![down, junk]);
        assert!(at > 0 && sb.updated_at().is_some());
        let infos = sb.list_infos();
        assert_eq!(infos[0].entries, Some(2));
        assert_eq!((infos[1].entries, infos[2].entries), (None, None));
        let t = crate::host::target("https://sub.bad.example/").unwrap();
        assert_eq!(sb.matcher().lookup(&t).map(|h| h.list), Some("good".into()));
        // The list is fresh now (the other two never arrived: still stale).
        assert!(sb.is_stale());
        // A second instance on the same directory loads it without any network.
        let again = SafeBrowsing::new_offline(dir.clone(), settings(vec![("good", good)]));
        assert!(!again.is_stale());
        assert_eq!(again.list_infos()[0].entries, Some(2));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_failed_download_keeps_the_cached_list() {
        let dir = std::env::temp_dir().join(format!("axion-sb-keep-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let url = serve("bad.example\n", 1, "200 OK");
        let sb = SafeBrowsing::new_offline(dir.clone(), settings(vec![("l", url.clone())]));
        sb.update_now();
        wait_for_idle(&sb);
        assert_eq!(sb.list_infos()[0].entries, Some(1));
        // The server is gone now (its one request is spent): the update fails, the list stays.
        sb.update_now();
        wait_for_idle(&sb);
        assert!(matches!(sb.update_status(), UpdateStatus::Failed { .. }));
        assert_eq!(sb.list_infos()[0].entries, Some(1));
        std::fs::remove_dir_all(dir).ok();
    }
}
