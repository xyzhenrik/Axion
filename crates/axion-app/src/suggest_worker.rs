//! The lookups behind the address field's suggestions and the Search Everything panel, on a
//! thread of their own: the search index (`axion_store::search`: history, bookmarks, downloads,
//! playlist from the database; open tabs, Settings rows and commands from the app) and the
//! address field's inline completion. With tens of thousands of history entries a lookup in
//! the database took ~20 ms per key on the UI thread; the index answers in a few milliseconds
//! and never blocks the UI.
//!
//! The worker owns a second, read-only use of the profile's database (SQLite in WAL mode reads
//! beside the main connection). The index is built from it at startup, on this thread, and
//! kept up to date by following the file (`Syncer`, checked when idle and before each query)
//! and by the [`Update`]s the app sends for what is not in the database. Of several queries
//! waiting at once for the same [`Channel`] only the newest runs: typing fast never builds a
//! queue, and an answer to older text carries an older generation (the app drops it). Answers
//! come back through [`SuggestWorker::poll`]; the event loop is woken when one is ready.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use axion_engine::cef::Waker;
use axion_store::Store;
use axion_store::search::{Entry, Params, SearchIndex, Source, Sources, Syncer};

use crate::suggestions::{Layout, Suggestion, assemble, own_row};

/// While idle the worker looks at the database this often.
const IDLE_SYNC: Duration = Duration::from_secs(2);

/// Who asks (each has its own newest request).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// The address field.
    Address,
    /// The Search Everything panel.
    Panel,
}

/// A lookup for what is typed.
pub struct Request {
    pub channel: Channel,
    /// Tells answers apart; only the newest request's answer is used.
    pub generation: u64,
    pub text: String,
    pub search_url: String,
    pub now: i64,
    /// Also find the inline completion (the user typed at the end of the address field).
    pub complete: bool,
    /// What may be suggested.
    pub sources: Sources,
    pub layout: Layout,
    pub half_life_days: f32,
    /// Add what the input itself means (a search or an address) as a row.
    pub with_own: bool,
}

pub struct Answer {
    pub channel: Channel,
    pub generation: u64,
    pub text: String,
    pub items: Vec<Suggestion>,
    pub completion: Option<String>,
}

/// A change of what the index holds that the database does not tell.
pub enum Update {
    /// Everything of one source (the open tabs, the Settings rows, the commands).
    Replace(Source, Vec<Entry>),
    Remove(Source, String),
}

enum Message {
    Query(Request),
    Update(Update),
}

/// The thread's handle. Dropping it ends the thread.
pub struct SuggestWorker {
    requests: Sender<Message>,
    answers: Receiver<Answer>,
}

/// Runs `request` against `index`.
pub fn run_query(index: &SearchIndex, request: &Request) -> Vec<Suggestion> {
    let params = Params {
        now: request.now,
        half_life_days: request.half_life_days,
        // Some slack for pages that are left out as duplicates.
        per_source: request.layout.per_section * 2 + 2,
        sources: request.sources,
    };
    let hits = index.search(&request.text, &params);
    let own = request.with_own.then(|| own_row(&request.text, &request.search_url)).flatten();
    assemble(own, &hits, &request.layout)
}

/// Applies the updates in order and returns the newest query of each channel (of each window,
/// see `crate::worker_port`).
fn coalesce(messages: impl Iterator<Item = Message>, index: &mut SearchIndex) -> Vec<Option<Request>> {
    let mut newest: Vec<Option<Request>> = Vec::new();
    let key = |r: &Request| (r.channel, crate::worker_port::window_of(r.generation));
    for message in messages {
        match message {
            Message::Update(update) => apply(index, update),
            Message::Query(request) => match newest.iter_mut().flatten().find(|r| key(r) == key(&request)) {
                Some(slot) => *slot = request,
                None => newest.push(Some(request)),
            },
        }
    }
    newest
}

fn apply(index: &mut SearchIndex, update: Update) {
    match update {
        Update::Replace(source, entries) => index.replace(source, entries),
        Update::Remove(source, key) => {
            index.remove(source, &key);
        }
    }
}

impl SuggestWorker {
    /// Starts the worker on the database at `path`; `busy_timeout` is how long it waits for a
    /// lock of the main connection.
    pub fn spawn(path: PathBuf, busy_timeout: Duration, waker: Option<Waker>) -> Self {
        let (requests, queue) = channel::<Message>();
        let (report, answers) = channel::<Answer>();
        let spawned = std::thread::Builder::new().name("suggest-worker".into()).spawn(move || {
            let store = match Store::open(&path) {
                Ok(store) => store,
                Err(e) => {
                    tracing::error!("the address suggestions cannot open the database: {e}");
                    return;
                }
            };
            if let Err(e) = store.set_busy_timeout(busy_timeout) {
                tracing::warn!("setting the suggestion worker's database timeout failed: {e}");
            }
            let mut index = SearchIndex::new();
            let mut syncer = Syncer::new();
            let sync = |index: &mut SearchIndex, syncer: &mut Syncer| {
                let started = std::time::Instant::now();
                match syncer.sync(&store, index) {
                    Ok(true) => tracing::debug!(ms = started.elapsed().as_millis(), "search index synced"),
                    Ok(false) => {}
                    Err(e) => tracing::warn!("updating the search index failed: {e}"),
                }
            };
            sync(&mut index, &mut syncer);
            loop {
                let first = match queue.recv_timeout(IDLE_SYNC) {
                    Ok(first) => first,
                    Err(RecvTimeoutError::Timeout) => {
                        sync(&mut index, &mut syncer);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let newest = coalesce(std::iter::once(first).chain(queue.try_iter()), &mut index);
                if newest.iter().any(Option::is_some) {
                    sync(&mut index, &mut syncer);
                }
                for request in newest.into_iter().flatten() {
                    let items = run_query(&index, &request);
                    let completion = if request.complete {
                        store
                            .autocomplete(&request.text)
                            .inspect_err(|e| tracing::warn!("address completion failed: {e}"))
                            .ok()
                            .flatten()
                    } else {
                        None
                    };
                    let answer = Answer {
                        channel: request.channel,
                        generation: request.generation,
                        text: request.text,
                        items,
                        completion,
                    };
                    if report.send(answer).is_err() {
                        return;
                    }
                    if let Some(waker) = &waker {
                        waker.wake();
                    }
                }
            }
        });
        if let Err(e) = spawned {
            tracing::error!("starting the suggestion worker failed: {e}");
        }
        Self { requests, answers }
    }

    /// Asks for a lookup. Returns `false` when the worker is gone (it could not start or open
    /// the database).
    pub fn send(&self, request: Request) -> bool {
        self.requests.send(Message::Query(request)).is_ok()
    }

    /// Changes what the index holds (applied before the next lookup).
    pub fn update(&self, update: Update) -> bool {
        self.requests.send(Message::Update(update)).is_ok()
    }

    /// The answers that arrived since the last call.
    pub fn poll(&self) -> Vec<Answer> {
        self.answers.try_iter().collect()
    }
}

/// A window's way to the process's suggestion worker (`Browser::suggest_worker`): its queries
/// carry the window in their generation and the answers come back to it alone (see
/// `crate::worker_port`). With one window (window 0) the generations are the window's own.
#[derive(Clone)]
pub struct SuggestPort {
    worker: std::rc::Rc<SuggestWorker>,
    window: u32,
    waiting: crate::worker_port::Waiting<Answer>,
}

impl SuggestPort {
    pub fn new(worker: SuggestWorker) -> Self {
        Self { worker: std::rc::Rc::new(worker), window: 0, waiting: Default::default() }
    }

    /// The port of window `window` (a number of `ViewOwners::new_window`).
    pub fn for_window(&self, window: u32) -> Self {
        Self { window, ..self.clone() }
    }

    /// The window closed: what came for it goes.
    pub fn close(&self) {
        self.waiting.forget(self.window);
    }

    pub fn send(&self, mut request: Request) -> bool {
        request.generation = crate::worker_port::tag(self.window, request.generation);
        self.worker.send(request)
    }

    pub fn update(&self, update: Update) -> bool {
        self.worker.update(update)
    }

    /// This window's answers that arrived since the last call (others' wait for them).
    pub fn poll(&self) -> Vec<Answer> {
        let window_of = |a: &Answer| crate::worker_port::window_of(a.generation);
        let mut mine = self.waiting.sort(self.window, self.worker.poll(), window_of);
        for answer in &mut mine {
            answer.generation = crate::worker_port::untag(answer.generation);
        }
        mine
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(worker: &SuggestWorker, generation: u64) -> Answer {
        for _ in 0..500 {
            if let Some(answer) = worker.poll().into_iter().find(|a| a.generation == generation) {
                return answer;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no answer from the suggestion worker");
    }

    fn request(channel: Channel, generation: u64, text: &str) -> Request {
        Request {
            channel,
            generation,
            text: text.into(),
            search_url: "https://search.example/?q={}".into(),
            now: 2_000,
            complete: true,
            sources: Sources::ALL,
            layout: Layout { per_section: 3, max: 10 },
            half_life_days: 14.0,
            with_own: true,
        }
    }

    #[test]
    fn suggestions_and_completion_come_from_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("axion.sqlite");
        let store = Store::open(&path).unwrap();
        store.record_visit("https://music.example.org/top", "Music", 1_000).unwrap();
        store.add_bookmark("https://mail.example/", "Mail", 1_000).unwrap();
        let worker = SuggestWorker::spawn(path, Duration::from_millis(500), None);
        assert!(worker.send(request(Channel::Address, 3, "musi")));
        let answer = wait_for(&worker, 3);
        assert_eq!(answer.text, "musi");
        assert!(answer.items.iter().any(|s| s.url == "https://music.example.org/top"));
        assert_eq!(answer.items.last().map(|s| s.kind), Some(crate::suggestions::Kind::Search));
        assert_eq!(answer.completion.as_deref(), Some("music.example.org"));
    }

    #[test]
    fn updates_apply_before_the_next_query_and_new_visits_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("axion.sqlite");
        let store = Store::open(&path).unwrap();
        let worker = SuggestWorker::spawn(path, Duration::from_millis(500), None);
        let tab = crate::suggestions::entry(Source::Tab, "1", "Zebra tab", "https://zebra.example/", "", 7);
        assert!(worker.update(Update::Replace(Source::Tab, vec![tab])));
        assert!(worker.send(request(Channel::Address, 1, "zebra")));
        let answer = wait_for(&worker, 1);
        let tab = answer.items.iter().find(|s| s.kind == crate::suggestions::Kind::Tab).expect("tab row");
        assert_eq!(tab.tag, 7);
        // A visit recorded by the main connection after the worker started.
        store.record_visit("https://okapi.example/", "Okapi", 1_500).unwrap();
        assert!(worker.send(request(Channel::Address, 2, "okapi")));
        assert!(wait_for(&worker, 2).items.iter().any(|s| s.url == "https://okapi.example/"));
        // Gone tabs leave.
        assert!(worker.update(Update::Replace(Source::Tab, Vec::new())));
        assert!(worker.send(request(Channel::Address, 3, "zebra")));
        assert!(wait_for(&worker, 3).items.iter().all(|s| s.kind != crate::suggestions::Kind::Tab));
    }

    #[test]
    fn only_the_newest_query_of_a_channel_runs() {
        let mut index = SearchIndex::new();
        let mut messages: Vec<Message> =
            (1..=50).map(|g| Message::Query(request(Channel::Address, g, "abc"))).collect();
        messages.push(Message::Update(Update::Replace(
            Source::Tab,
            vec![Entry::new(Source::Tab, "k", "T", "https://t.example/")],
        )));
        messages.push(Message::Query(request(Channel::Panel, 7, "abc")));
        let newest = coalesce(messages.into_iter(), &mut index);
        assert_eq!(newest[0].as_ref().map(|r| r.generation), Some(50));
        assert_eq!(newest[1].as_ref().map(|r| r.generation), Some(7));
        assert_eq!(index.len(Source::Tab), 1, "updates apply in order");
    }
}
