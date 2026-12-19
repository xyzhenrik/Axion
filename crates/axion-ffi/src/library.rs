//! The downloads list, the Playlist and the Reading List of a [`Profile`], for the Quick Access
//! panels of the Apple apps. The same tables the desktop browser's sheets and panels read
//! (`axion-store`); the schema is not changed here.

use axion_store::{DownloadProgress, NewPlaylistItem, ReadingFilter, StoredDownload, dl};

use crate::{FfiError, Profile, lock, now};

/// The `meta` key of the "Recent Searches" list (one search per line, newest first).
const RECENT_SEARCHES_KEY: &str = "recent_searches";

/// `list` with `query` put first: trimmed, one line, a repeat (any case) moved up, at most `cap`
/// entries. An empty query or a `cap` of 0 changes nothing but the cap.
fn push_recent(list: &[String], query: &str, cap: usize) -> Vec<String> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: Vec<String> = Vec::new();
    if !query.is_empty() {
        out.push(query.clone());
    }
    out.extend(list.iter().filter(|e| !e.eq_ignore_ascii_case(&query) && *e != &query).cloned());
    out.truncate(cap);
    out
}

fn parse_recent(raw: Option<String>) -> Vec<String> {
    raw.unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// A finished (or ended) download of the downloads list.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DownloadRecord {
    pub id: i64,
    pub url: String,
    /// Where the file was saved.
    pub path: String,
    pub file_name: String,
    pub mime_type: String,
    /// Bytes.
    pub size: i64,
    /// `complete`, `cancelled`, `failed`, or while it is not over `running` or `paused`.
    pub state: String,
    /// Unix seconds (while it is not over: when it started).
    pub finished: i64,
    /// Why it failed, or a remark on the result; empty for none.
    pub note: String,
    /// Bytes received so far (0 for entries that never had progress).
    pub received: i64,
    /// Unix seconds when it started (0: unknown).
    pub started: i64,
    /// The file with the resume data of a paused download (empty: none).
    pub resume_path: String,
}

/// A video saved in the Playlist.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlaylistRecord {
    pub id: i64,
    /// The list it belongs to (the Playlist page's title).
    pub list: String,
    pub title: String,
    /// The page the video was on.
    pub page_url: String,
    /// A plain file's address when the page showed one.
    pub media_url: Option<String>,
    /// Path of the thumbnail file, empty for none.
    pub thumbnail: String,
    /// Seconds, 0 while unknown.
    pub duration: f64,
    /// Unix seconds.
    pub added_at: i64,
    /// Where playback stopped (seconds).
    pub position: f64,
    pub watched: bool,
    /// `none`, `queued`, `downloading`, `merging`, `recording`, `done`, `failed` or `streaming`.
    pub download_state: String,
    pub download_path: String,
    pub download_size: i64,
    /// Why a download failed or is not possible, for people.
    pub download_note: String,
    /// Unix seconds when playback last started, 0 if never.
    pub played_at: i64,
}

/// A page saved to the Reading List.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReadingListRecord {
    pub id: i64,
    /// The saved (normalised) address.
    pub url: String,
    /// Empty when the page was saved without one (the address's host stands in).
    pub title: String,
    /// Unix seconds.
    pub added_at: i64,
    pub read: bool,
    /// Unix seconds when it was read, `None` while unread.
    pub read_at: Option<i64>,
    /// A line of the article, when one was saved.
    pub preview: Option<String>,
}

#[uniffi::export]
impl Profile {
    /// The download list, newest first, at most `limit` entries: the ended downloads and the
    /// ones that are running or paused.
    pub fn downloads(&self, limit: u32) -> Result<Vec<DownloadRecord>, FfiError> {
        let store = lock(&self.store);
        let mut notes = store.download_notes()?;
        let mut progress = store.download_progress()?;
        Ok(store
            .all_downloads(limit as usize)?
            .into_iter()
            .map(|d| {
                let p = progress.remove(&d.id).unwrap_or_default();
                DownloadRecord {
                    note: notes.remove(&d.id).unwrap_or_default(),
                    id: d.id,
                    url: d.url,
                    path: d.path,
                    file_name: d.file_name,
                    mime_type: d.mime_type,
                    size: d.size,
                    state: d.state,
                    finished: d.finished,
                    received: p.received,
                    started: p.started,
                    resume_path: p.resume_path,
                }
            })
            .collect())
    }

    /// Adds an ended download to the list (finished now) and returns its id. `state` is
    /// `complete`, `cancelled` or `failed`.
    pub fn add_download(
        &self,
        url: String,
        path: String,
        file_name: String,
        mime_type: String,
        size: i64,
        state: String,
    ) -> Result<i64, FfiError> {
        if url.trim().is_empty() {
            return Err(FfiError::InvalidInput { message: "the address is empty".into() });
        }
        if !matches!(state.as_str(), "complete" | "cancelled" | "failed") {
            return Err(FfiError::InvalidInput { message: format!("unknown download state: {state}") });
        }
        let entry = StoredDownload {
            id: 0,
            url: url.trim().to_owned(),
            path,
            file_name,
            mime_type,
            size: size.max(0),
            state,
            finished: now(),
        };
        Ok(lock(&self.store).add_download(&entry)?)
    }

    /// Lists a download that has started (state `running`) and returns its id. `size` is the
    /// expected size in bytes (0: unknown).
    pub fn begin_download(
        &self,
        url: String,
        path: String,
        file_name: String,
        mime_type: String,
        size: i64,
    ) -> Result<i64, FfiError> {
        if url.trim().is_empty() {
            return Err(FfiError::InvalidInput { message: "the address is empty".into() });
        }
        let entry = StoredDownload {
            id: 0,
            url: url.trim().to_owned(),
            path,
            file_name,
            mime_type,
            size: size.max(0),
            state: "running".into(),
            finished: 0,
        };
        Ok(lock(&self.store).begin_download(&entry, now())?)
    }

    /// Changes a listed download: where it is saved, its size, its state (`running`, `paused`,
    /// `complete`, `cancelled` or `failed`), the bytes received, the file with the resume data
    /// of a paused one and the note. Ending it (any state but `running` and `paused`) stamps
    /// the finish time. An unknown id is not an error.
    #[allow(clippy::too_many_arguments)]
    pub fn update_download(
        &self,
        id: i64,
        path: String,
        file_name: String,
        mime_type: String,
        size: i64,
        received: i64,
        state: String,
        resume_path: String,
        note: String,
    ) -> Result<(), FfiError> {
        if !matches!(state.as_str(), "running" | "paused" | "complete" | "cancelled" | "failed") {
            return Err(FfiError::InvalidInput { message: format!("unknown download state: {state}") });
        }
        let entry = StoredDownload {
            id,
            url: String::new(),
            path,
            file_name,
            mime_type,
            size: size.max(0),
            state,
            finished: 0,
        };
        let progress = DownloadProgress { received: received.max(0), started: 0, resume_path };
        Ok(lock(&self.store).update_download(id, &entry, &progress, &note, now())?)
    }

    /// Removes a download from the list (not its file; an unknown id is not an error).
    pub fn remove_download(&self, id: i64) -> Result<(), FfiError> {
        Ok(lock(&self.store).remove_download(id)?)
    }

    /// Empties the download list of its ended entries (the files stay; running and paused
    /// downloads stay listed).
    pub fn clear_downloads(&self) -> Result<(), FfiError> {
        Ok(lock(&self.store).clear_ended_downloads()?)
    }

    /// Removes the ended download list entries finished at or after `since` (unix seconds; 0
    /// removes all ended ones; the files stay, running and paused downloads stay listed).
    pub fn clear_downloads_since(&self, since: i64) -> Result<(), FfiError> {
        let store = lock(&self.store);
        if since <= 0 { Ok(store.clear_ended_downloads()?) } else { Ok(store.clear_downloads_since(since)?) }
    }

    /// The Playlist: the videos of every list, each list in its order (newest first by
    /// default), at most `limit` in all.
    pub fn playlist_items(&self, limit: u32) -> Result<Vec<PlaylistRecord>, FfiError> {
        let store = lock(&self.store);
        let mut all = Vec::new();
        for list in store.playlist_lists()? {
            for item in store.playlist_items(&list)? {
                if all.len() >= limit as usize {
                    return Ok(all);
                }
                all.push(PlaylistRecord {
                    id: item.id,
                    list: item.list,
                    title: item.title,
                    page_url: item.page_url,
                    media_url: item.media_url,
                    thumbnail: item.thumbnail,
                    duration: item.duration,
                    added_at: item.added_at,
                    position: item.position,
                    watched: item.watched,
                    download_state: item.dl_state,
                    download_path: item.dl_path,
                    download_size: item.dl_size,
                    download_note: item.dl_note,
                    played_at: item.played_at,
                });
            }
        }
        Ok(all)
    }

    /// Saves a video in the Playlist (the list `playlist.list_name` of the settings) and
    /// returns its id; a video that is in the list already keeps its entry.
    pub fn add_playlist_item(
        &self,
        title: String,
        page_url: String,
        media_url: Option<String>,
        duration: f64,
    ) -> Result<i64, FfiError> {
        let page_url = page_url.trim();
        if page_url.is_empty() {
            return Err(FfiError::InvalidInput { message: "the address is empty".into() });
        }
        let list = lock(&self.config).playlist.list_name.clone();
        let new = NewPlaylistItem {
            list,
            title: title.trim().to_owned(),
            page_url: page_url.to_owned(),
            media_url: media_url.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty()),
            duration: duration.max(0.0),
            dl_state: dl::NONE.into(),
            ..NewPlaylistItem::default()
        };
        Ok(lock(&self.store).add_playlist_item(&new, now())?.0)
    }

    /// Keeps `image` (an encoded picture: PNG, JPEG, WebP, GIF, BMP or ICO) as the thumbnail of
    /// a Playlist item, exactly as the desktop does: scaled down so its long side is at most
    /// `playlist.thumbnail_max_px`, saved as `<profile>/playlist/thumbs/<id>.png`, its path set on
    /// the item. An unknown id or a picture that cannot be decoded is an error and changes
    /// nothing.
    pub fn set_playlist_thumbnail(&self, id: i64, image: Vec<u8>) -> Result<(), FfiError> {
        if lock(&self.store).playlist_item(id)?.is_none() {
            return Err(FfiError::InvalidInput { message: format!("no Playlist item {id}") });
        }
        let picture = image::load_from_memory(&image)
            .map_err(|e| FfiError::InvalidInput { message: format!("not a usable picture: {e}") })?
            .to_rgba8();
        let max = lock(&self.config).playlist.thumbnail_max_px;
        let longest = picture.width().max(picture.height());
        let picture = if max > 0 && longest > max {
            let k = max as f32 / longest as f32;
            image::imageops::resize(
                &picture,
                ((picture.width() as f32 * k).round() as u32).max(1),
                ((picture.height() as f32 * k).round() as u32).max(1),
                image::imageops::FilterType::Triangle,
            )
        } else {
            picture
        };
        let dir = self.profile_dir.join("playlist").join("thumbs");
        std::fs::create_dir_all(&dir)
            .map_err(|e| FfiError::InvalidInput { message: format!("the thumbnail folder: {e}") })?;
        let path = dir.join(format!("{id}.png"));
        picture
            .save(&path)
            .map_err(|e| FfiError::InvalidInput { message: format!("saving the thumbnail: {e}") })?;
        Ok(lock(&self.store).set_playlist_thumbnail(id, &path.to_string_lossy())?)
    }

    /// Removes a video from the Playlist (an unknown id is not an error). Its downloaded file goes
    /// too when `playlist.delete_files_on_remove` says so (never a file the user had before).
    pub fn remove_playlist_item(&self, id: i64) -> Result<(), FfiError> {
        let delete_file = lock(&self.config).playlist.delete_files_on_remove;
        let store = lock(&self.store);
        if delete_file && let Some(item) = store.playlist_item(id)? {
            let own = item.media_url.as_deref().is_some_and(|u| u.starts_with("file://"));
            if !own && !item.dl_path.is_empty() {
                let _ = std::fs::remove_file(&item.dl_path);
            }
        }
        Ok(store.remove_playlist_item(id)?)
    }

    /// The Reading List, newest first, at most `limit` pages (only the unread with
    /// `unread_only`).
    pub fn reading_list(&self, limit: u32, unread_only: bool) -> Result<Vec<ReadingListRecord>, FfiError> {
        let filter = if unread_only { ReadingFilter::Unread } else { ReadingFilter::All };
        Ok(lock(&self.store)
            .reading_list(filter, "", limit as usize)?
            .into_iter()
            .map(|i| ReadingListRecord {
                read: i.is_read(),
                id: i.id,
                url: i.url,
                title: i.title,
                added_at: i.added_at,
                read_at: i.read_at,
                preview: i.preview,
            })
            .collect())
    }

    /// Saves a page to the Reading List and returns its id. A page that is on it already
    /// (same normalised address) keeps its entry, which comes to the top as unread. Only web
    /// pages (http, https) can be saved.
    pub fn add_reading_list_item(&self, url: String, title: String) -> Result<i64, FfiError> {
        let url = url.trim();
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) {
            return Err(FfiError::InvalidInput { message: format!("not a web page: {url}") });
        }
        match lock(&self.store).add_reading_item(url, &title, None, now())? {
            Some((id, _)) => Ok(id),
            None => Err(FfiError::InvalidInput { message: format!("not a web page: {url}") }),
        }
    }

    /// Marks a page read or unread again (an unknown id is not an error).
    pub fn mark_reading_read(&self, id: i64, read: bool) -> Result<(), FfiError> {
        lock(&self.store).set_reading_read(id, read, now())?;
        Ok(())
    }

    /// Removes a page from the Reading List (an unknown id is not an error).
    pub fn remove_reading_list_item(&self, id: i64) -> Result<(), FfiError> {
        lock(&self.store).remove_reading_item(id)?;
        Ok(())
    }

    /// Removes every page that was read; returns how many.
    pub fn clear_read_reading_list(&self) -> Result<u32, FfiError> {
        let n = lock(&self.store).clear_read_reading_items()?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// Records where playback of a video stopped and whether it was watched to the end.
    pub fn set_playlist_progress(&self, id: i64, position: f64, watched: bool) -> Result<(), FfiError> {
        Ok(lock(&self.store).set_playlist_progress(id, position.max(0.0), watched)?)
    }

    /// Records that playback of a video started now: it is the one to continue watching.
    pub fn mark_playlist_played(&self, id: i64) -> Result<(), FfiError> {
        Ok(lock(&self.store).mark_playlist_played(id, now())?)
    }

    /// Makes `ids` the order of the Playlist's videos (the first gets the lowest place).
    pub fn set_playlist_order(&self, ids: Vec<i64>) -> Result<(), FfiError> {
        Ok(lock(&self.store).set_playlist_order(&ids)?)
    }

    /// The remembered searches ("Recent Searches"), newest first, at most `limit`. Empty while
    /// `address.recent_searches` is off.
    pub fn recent_searches(&self, limit: u32) -> Result<Vec<String>, FfiError> {
        if !lock(&self.config).address.recent_searches {
            return Ok(Vec::new());
        }
        let mut list = parse_recent(lock(&self.store).meta(RECENT_SEARCHES_KEY)?);
        list.truncate(limit as usize);
        Ok(list)
    }

    /// Remembers a search (moved to the top when it is there already; the oldest go once
    /// `address.recent_searches_max` is exceeded). Does nothing while `address.recent_searches`
    /// is off.
    pub fn add_recent_search(&self, query: String) -> Result<(), FfiError> {
        let (on, cap) = {
            let config = lock(&self.config);
            (config.address.recent_searches, config.address.recent_searches_max as usize)
        };
        if !on {
            return Ok(());
        }
        let store = lock(&self.store);
        let list = push_recent(&parse_recent(store.meta(RECENT_SEARCHES_KEY)?), &query, cap);
        store.set_meta(RECENT_SEARCHES_KEY, Some(&list.join("\n")))?;
        Ok(())
    }

    /// Forgets one remembered search (an unknown one is not an error).
    pub fn remove_recent_search(&self, query: String) -> Result<(), FfiError> {
        let store = lock(&self.store);
        let query = query.trim();
        let list: Vec<String> =
            parse_recent(store.meta(RECENT_SEARCHES_KEY)?).into_iter().filter(|e| e != query).collect();
        store.set_meta(RECENT_SEARCHES_KEY, Some(&list.join("\n")))?;
        Ok(())
    }

    /// Forgets every remembered search ("Clear All").
    pub fn clear_recent_searches(&self) -> Result<(), FfiError> {
        Ok(lock(&self.store).set_meta(RECENT_SEARCHES_KEY, None)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{profile, temp};

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn recent_list_puts_a_repeat_first_and_caps() {
        let list = v(&["b", "a"]);
        assert_eq!(push_recent(&list, "  A  ", 5), v(&["A", "b"]));
        assert_eq!(push_recent(&list, "c d", 2), v(&["c d", "b"]));
        assert_eq!(push_recent(&list, "   ", 5), list);
    }

    #[test]
    fn recent_searches_roundtrip() {
        let dir = temp();
        let p = profile(&dir);
        p.add_recent_search("rust".into()).unwrap();
        p.add_recent_search("swift".into()).unwrap();
        p.add_recent_search("Rust".into()).unwrap();
        assert_eq!(p.recent_searches(10).unwrap(), v(&["Rust", "swift"]));
        assert_eq!(p.recent_searches(1).unwrap(), v(&["Rust"]));
        p.remove_recent_search("swift".into()).unwrap();
        assert_eq!(p.recent_searches(10).unwrap(), v(&["Rust"]));
        p.clear_recent_searches().unwrap();
        assert!(p.recent_searches(10).unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }
}
