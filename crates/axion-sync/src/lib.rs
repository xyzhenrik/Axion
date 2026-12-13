//! Optional, encrypted sync of bookmarks, history, settings and site settings through a folder
//! the user picks (a Syncthing or Nextcloud folder, a USB stick): no server, no account.
//!
//! Each device writes one file into the folder (`axion-sync-<device id>.axsync`) holding
//! everything it knows, encrypted with XChaCha20-Poly1305 under a key derived from the sync
//! passphrase with Argon2id, and merges the files of the other devices. The merge is per
//! record: last writer wins by a hybrid logical clock, deletions are tombstones, and the merge
//! is commutative, associative and idempotent, so devices converge whatever order they meet in.
//! The format is documented in `docs/sync-format.md`.
//!
//! - [`format`]: the file (header, encryption, integrity);
//! - [`record`]: records, clock and merge;
//! - [`replica`]: this device's state, local diffing, what to apply;
//! - [`folder`]: atomic writes, listing, size caps;
//! - [`sync`]: one round against the folder;
//! - [`local`]: which data is synced and how it is read from and written to the store and
//!   the configuration (never passwords, cookies or sessions).

pub mod folder;
pub mod format;
pub mod local;
pub mod record;
pub mod replica;
pub mod sync;

pub use folder::FolderError;
pub use format::{FormatError, Kdf, KeyCache, Passphrase};
pub use local::{Applied, Kinds};
pub use replica::{Change, Replica, Scope};
pub use sync::{Options, Outcome, Problem, Seen, SyncError, sync};

/// Wall clock in unix milliseconds.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_config::Config;
    use axion_store::{NewHistory, Store};

    const SECRET: &str = "SENTINEL-secret-do-not-sync";

    /// A whole device: a store, a configuration and a replica.
    struct Device {
        store: Store,
        config: Config,
        replica: Replica,
        cache: KeyCache,
        seen: Seen,
    }

    impl Device {
        fn new() -> Self {
            Device {
                store: Store::in_memory().expect("store"),
                config: Config::default(),
                replica: Replica::new(),
                cache: KeyCache::default(),
                seen: Seen::new(),
            }
        }

        fn sync(
            &mut self,
            dir: &std::path::Path,
            pass: &str,
            now_ms: u64,
            kinds: Kinds,
        ) -> Result<Outcome, SyncError> {
            let (mut local, complete) = local::store_view(&self.store, kinds, 1000).expect("view");
            if kinds.settings {
                local.extend(local::settings_view(&self.config));
            }
            let scope = kinds.scope(complete);
            let pass = Passphrase::new(pass);
            let options = Options {
                dir,
                passphrase: &pass,
                kdf: Kdf::TEST,
                max_file_bytes: 1 << 24,
                tombstone_ms: 1 << 40,
                now_ms,
                min_write_gap_ms: 0,
                force: false,
                caps: &[],
            };
            let out =
                sync::sync(&mut self.replica, &mut self.cache, &mut self.seen, &local, &scope, &options)?;
            local::apply_to_store(&self.store, &out.changes, 1).expect("apply");
            let applied = local::apply_settings(&mut self.config, &out.changes);
            self.replica.forget(&applied.rejected);
            Ok(out)
        }
    }

    fn all() -> Kinds {
        Kinds { bookmarks: true, history: true, settings: true, passwords: false }
    }

    #[test]
    fn two_devices_with_real_stores_converge_and_leak_nothing() {
        let dir = tempfile::tempdir().expect("dir");
        let (mut a, mut b) = (Device::new(), Device::new());
        a.store.add_bookmark("https://rust-lang.org/", "Rust", 1).expect("add");
        a.store
            .merge_history(&[NewHistory {
                url: "https://h.example/".into(),
                title: "H".into(),
                visit_count: 3,
                last_visit: 100,
            }])
            .expect("history");
        a.config.general.homepage = "https://start.example/".into();
        a.config.translation.endpoint_api_key = SECRET.into();
        a.config.sync.folder = SECRET.into();
        a.store.set_meta("vault_hint", Some(SECRET)).expect("meta");
        b.store.add_bookmark("https://b.example/", "B", 2).expect("add");

        for (who, now) in [(0, 1000), (1, 2000), (0, 3000), (1, 4000)] {
            let device = if who == 0 { &mut a } else { &mut b };
            device.sync(dir.path(), "pass", now, all()).expect("sync");
        }
        assert_eq!(a.store.export_bookmarks().expect("a").len(), 2);
        assert_eq!(b.store.export_bookmarks().expect("b").len(), 2);
        assert_eq!(b.config.general.homepage, "https://start.example/");
        let mut seen = 0;
        b.store
            .for_each_history(10, |_| {
                seen += 1;
                true
            })
            .expect("history");
        assert_eq!(seen, 1);

        // A deletion travels, and so does a settings reset.
        let id = a.store.bookmark_for("https://b.example/").expect("find").expect("id");
        a.store.remove_bookmark(id).expect("remove");
        a.config.general.homepage = Config::default().general.homepage;
        for (who, now) in [(0, 5000), (1, 6000)] {
            let device = if who == 0 { &mut a } else { &mut b };
            device.sync(dir.path(), "pass", now, all()).expect("sync");
        }
        assert_eq!(b.store.export_bookmarks().expect("b").len(), 1);
        assert_eq!(b.config.general.homepage, Config::default().general.homepage);

        // Nothing secret, no passwords and no cookies are in the files, in clear or not
        // readable in them (the files are encrypted; the plaintext is checked through the
        // same payload a file would carry).
        let scope = all().scope(true);
        let payload = serde_json::to_string(&a.replica.payload(&scope, 0)).expect("json");
        for needle in [SECRET, "cookie", "password"] {
            assert!(!payload.to_lowercase().contains(&needle.to_lowercase()), "{needle} leaked");
        }
        for entry in std::fs::read_dir(dir.path()).expect("list").flatten() {
            let bytes = std::fs::read(entry.path()).expect("read");
            assert!(
                !String::from_utf8_lossy(&bytes).contains("rust-lang"),
                "plaintext in {:?}",
                entry.path()
            );
        }
    }

    #[test]
    fn switches_decide_what_travels() {
        let dir = tempfile::tempdir().expect("dir");
        let (mut a, mut b) = (Device::new(), Device::new());
        a.store.add_bookmark("https://rust-lang.org/", "Rust", 1).expect("add");
        a.store
            .merge_history(&[NewHistory {
                url: "https://h.example/".into(),
                title: "H".into(),
                visit_count: 3,
                last_visit: 100,
            }])
            .expect("history");
        a.config.general.homepage = "https://start.example/".into();
        let only_bookmarks = Kinds { bookmarks: true, history: false, settings: false, passwords: false };
        a.sync(dir.path(), "pass", 1000, only_bookmarks).expect("a");
        b.sync(dir.path(), "pass", 2000, all()).expect("b");
        assert_eq!(b.store.export_bookmarks().expect("b").len(), 1);
        let mut seen = 0;
        b.store
            .for_each_history(10, |_| {
                seen += 1;
                true
            })
            .expect("history");
        assert_eq!(seen, 0);
        assert_ne!(b.config.general.homepage, "https://start.example/");
    }

    #[test]
    fn disabling_a_kind_does_not_delete_what_was_synced() {
        let dir = tempfile::tempdir().expect("dir");
        let mut a = Device::new();
        a.store.add_bookmark("https://rust-lang.org/", "Rust", 1).expect("add");
        a.sync(dir.path(), "pass", 1000, all()).expect("a");
        let id = a.store.bookmark_for("https://rust-lang.org/").expect("find").expect("id");
        a.store.remove_bookmark(id).expect("remove");
        // Bookmarks are switched off: the deletion is not recorded.
        let off = Kinds { bookmarks: false, ..all() };
        a.sync(dir.path(), "pass", 2000, off).expect("a");
        assert!(!a.replica.records()["bm:https://rust-lang.org/"].is_tombstone());
    }
}
