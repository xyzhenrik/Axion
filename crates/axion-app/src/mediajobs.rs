//! The Playlist's downloads: each one is a call of `axion_mediadl::download` on a thread of its
//! own. The browser starts jobs, polls their events once per frame and turns them into the
//! item's state, the Downloads list entry and the status lines.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use axion_mediadl::{Failure, Output, Progress, Request};

/// The first id of the Downloads list entries made for jobs (the engine counts up from 1).
pub const FIRST_ID: u32 = 0x8000_0000;

/// A job's news.
pub enum Event {
    Progress { item: i64, entry: u32, progress: Progress },
    Finished { item: i64, entry: u32, result: Box<Result<Output, Failure>> },
}

struct Running {
    cancel: Arc<AtomicBool>,
    /// The Downloads list entry's id.
    entry: u32,
}

pub struct MediaJobs {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    running: HashMap<i64, Running>,
    next: u32,
}

impl Default for MediaJobs {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, running: HashMap::new(), next: FIRST_ID }
    }
}

impl MediaJobs {
    /// Starts the download of `item`; returns its Downloads list entry id.
    pub fn start(&mut self, item: i64, request: Request) -> u32 {
        self.start_task(item, move |cancel, report| axion_mediadl::download(&request, cancel, report))
    }

    /// An id for a Downloads list entry that no thread of ours owns (a recording).
    pub fn reserve_entry(&mut self) -> u32 {
        let entry = self.next;
        self.next += 1;
        entry
    }

    /// Runs `work` on a thread as the download of `item` (the download itself, or joining a
    /// recording); returns its Downloads list entry id.
    pub fn start_task<F>(&mut self, item: i64, work: F) -> u32
    where
        F: FnOnce(&Arc<AtomicBool>, &(dyn Fn(Progress) + Sync)) -> Result<Output, Failure> + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let entry = self.reserve_entry();
        self.running.insert(item, Running { cancel: Arc::clone(&cancel), entry });
        let tx = self.tx.clone();
        let started = Instant::now();
        let last_sent = AtomicU64::new(0);
        let last_phase = AtomicU8::new(u8::MAX);
        let spawned = std::thread::Builder::new().name("media-download".into()).spawn(move || {
            let report = |progress: Progress| {
                // Phase changes always go through; the rest at most every 150 ms.
                let phase = progress.phase as u8;
                let now = started.elapsed().as_millis() as u64;
                let changed = last_phase.swap(phase, Ordering::Relaxed) != phase;
                if !changed && now < last_sent.load(Ordering::Relaxed) + 150 {
                    return;
                }
                last_sent.store(now, Ordering::Relaxed);
                let _ = tx.send(Event::Progress { item, entry, progress });
            };
            let result = work(&cancel, &report);
            let _ = tx.send(Event::Finished { item, entry, result: Box::new(result) });
        });
        if let Err(e) = spawned {
            tracing::error!("starting a download thread failed: {e}");
            let failure = Failure::Disk(e.to_string());
            let _ = self.tx.send(Event::Finished { item, entry, result: Box::new(Err(failure)) });
        }
        entry
    }

    /// Stops the download of `item` (its Finished event says `Cancelled`).
    pub fn cancel(&self, item: i64) {
        if let Some(job) = self.running.get(&item) {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// The item whose job has this Downloads list entry.
    pub fn item_of_entry(&self, entry: u32) -> Option<i64> {
        self.running.iter().find(|(_, j)| j.entry == entry).map(|(i, _)| *i)
    }

    pub fn is_running(&self, item: i64) -> bool {
        self.running.contains_key(&item)
    }

    /// Everything that happened since the last call.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            if let Event::Finished { item, entry, .. } = &event
                && self.running.get(item).is_some_and(|j| j.entry == *entry)
            {
                self.running.remove(item);
            }
            out.push(event);
        }
        out
    }
}

/// A page's `MediaSource` stream being recorded while it plays (see `axion_media::Command::record`):
/// one file per `SourceBuffer`, appended to as the page's buffers arrive.
pub struct Recording {
    pub view: axion_engine::ViewId,
    /// Where the buffer files are (removed when the recording is joined).
    pub dir: std::path::PathBuf,
    pub entry: u32,
    buffers: Vec<RecBuffer>,
    /// `(frame, buffer)` of the page's `SourceBuffer` to its file.
    index: HashMap<(String, u32), usize>,
    pub bytes: u64,
    pub last_report: Instant,
}

struct RecBuffer {
    file: std::fs::File,
    path: std::path::PathBuf,
    mime: String,
}

impl Recording {
    pub fn new(view: axion_engine::ViewId, dir: std::path::PathBuf, entry: u32) -> Self {
        Self {
            view,
            dir,
            entry,
            buffers: Vec::new(),
            index: HashMap::new(),
            bytes: 0,
            last_report: Instant::now(),
        }
    }

    /// Appends a buffer the page gave its `SourceBuffer`.
    pub fn write(&mut self, chunk: &axion_media::RecordChunk) -> std::io::Result<()> {
        use std::io::Write;
        let key = (chunk.frame.clone(), chunk.buffer);
        let at = match self.index.get(&key) {
            Some(&at) => at,
            None => {
                std::fs::create_dir_all(&self.dir)?;
                let path = self.dir.join(format!("buffer{}.rec", self.buffers.len()));
                let file = std::fs::File::create(&path)?;
                self.buffers.push(RecBuffer { file, path, mime: chunk.mime.clone() });
                self.index.insert(key, self.buffers.len() - 1);
                self.buffers.len() - 1
            }
        };
        self.buffers[at].file.write_all(&chunk.data)?;
        self.bytes += chunk.data.len() as u64;
        Ok(())
    }

    /// The recorded buffers, flushed and closed.
    pub fn into_tracks(self) -> (Vec<axion_mediadl::RecordedTrack>, std::path::PathBuf) {
        use std::io::Write;
        let tracks = self
            .buffers
            .into_iter()
            .map(|mut b| {
                let _ = b.file.flush();
                axion_mediadl::RecordedTrack { path: b.path, mime: b.mime }
            })
            .collect();
        (tracks, self.dir)
    }
}
