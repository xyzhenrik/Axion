//! The downloads list and the Playlist of a [`Profile`], for the Quick Access panels of the
//! Apple apps. The same tables the desktop browser's sheets read (`axion-store`); the schema is
//! not changed here.
//!
//! The reading list has no storage in the core yet (the desktop's panel is empty too), so there
//! is nothing to expose for it.

use axion_store::{NewPlaylistItem, StoredDownload, dl};

use crate::{FfiError, Profile, lock, now};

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
    /// `complete`, `cancelled` or `failed`.
    pub state: String,
    /// Unix seconds.
    pub finished: i64,
    /// Why it failed, or a remark on the result; empty for none.
    pub note: String,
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

#[uniffi::export]
impl Profile {
    /// The download list, newest first, at most `limit` entries.
    pub fn downloads(&self, limit: u32) -> Result<Vec<DownloadRecord>, FfiError> {
        let store = lock(&self.store);
        let mut notes = store.download_notes()?;
        Ok(store
            .downloads(limit as usize)?
            .into_iter()
            .map(|d| DownloadRecord {
                note: notes.remove(&d.id).unwrap_or_default(),
                id: d.id,
                url: d.url,
                path: d.path,
                file_name: d.file_name,
                mime_type: d.mime_type,
                size: d.size,
                state: d.state,
                finished: d.finished,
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

    /// Removes a download from the list (not its file; an unknown id is not an error).
    pub fn remove_download(&self, id: i64) -> Result<(), FfiError> {
        Ok(lock(&self.store).remove_download(id)?)
    }

    /// Empties the download list (the files stay).
    pub fn clear_downloads(&self) -> Result<(), FfiError> {
        Ok(lock(&self.store).clear_downloads_before(i64::MAX)?)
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

    /// Removes a video from the Playlist (an unknown id is not an error).
    pub fn remove_playlist_item(&self, id: i64) -> Result<(), FfiError> {
        Ok(lock(&self.store).remove_playlist_item(id)?)
    }

    /// Records where playback of a video stopped and whether it was watched to the end.
    pub fn set_playlist_progress(&self, id: i64, position: f64, watched: bool) -> Result<(), FfiError> {
        Ok(lock(&self.store).set_playlist_progress(id, position.max(0.0), watched)?)
    }
}
