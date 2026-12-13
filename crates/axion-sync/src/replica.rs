//! This device's replica: the merged record set, the clock, and what changed since the last
//! sync. The app hands it the current local data (a map from key to value); it works out which
//! records are new, edited or deleted locally (and stamps them), merges what other devices
//! wrote, and says what must be applied locally.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::format::{DEVICE_LEN, Payload, SALT_LEN, random};
use crate::record::{Hlc, Record, merge_into, namespace};

/// Which namespaces take part, and whether the local view of each is complete (a key missing
/// from a complete view was deleted; from an incomplete one, say a history cut to the most
/// recent entries, it only fell out of the view).
#[derive(Clone, Debug, Default)]
pub struct Scope {
    namespaces: BTreeMap<String, bool>,
}

impl Scope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, namespace: &str, complete: bool) -> Self {
        self.namespaces.insert(namespace.to_owned(), complete);
        self
    }

    pub fn contains(&self, key: &str) -> bool {
        self.namespaces.contains_key(namespace(key))
    }

    fn complete(&self, key: &str) -> bool {
        self.namespaces.get(namespace(key)).copied().unwrap_or(false)
    }

    pub fn is_empty(&self) -> bool {
        self.namespaces.is_empty()
    }
}

/// What to do to the local data after a sync.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Upsert { key: String, value: Value },
    Delete { key: String },
}

impl Change {
    pub fn key(&self) -> &str {
        match self {
            Change::Upsert { key, .. } | Change::Delete { key } => key,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("reading or writing the sync state: {0}")]
    Io(#[from] std::io::Error),
    #[error("the sync state is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replica {
    #[serde(with = "hex_array")]
    device: [u8; DEVICE_LEN],
    #[serde(with = "hex_array")]
    salt: [u8; SALT_LEN],
    clock: Hlc,
    records: BTreeMap<String, Record>,
    /// Records changed since this device's file was last written.
    dirty: bool,
    /// Unix milliseconds of the last write of this device's file; 0: never.
    last_write_ms: u64,
}

mod hex_array {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer, const N: usize>(bytes: &[u8; N], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::folder::hex(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(d: D) -> Result<[u8; N], D::Error> {
        let text = String::deserialize(d)?;
        if text.len() != N * 2 {
            return Err(serde::de::Error::custom("wrong length"));
        }
        let mut out = [0u8; N];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).map_err(serde::de::Error::custom)?;
        }
        Ok(out)
    }
}

impl Replica {
    /// A new device with a random id and salt.
    pub fn new() -> Self {
        Replica {
            device: random(),
            salt: random(),
            clock: Hlc::default(),
            records: BTreeMap::new(),
            dirty: true,
            last_write_ms: 0,
        }
    }

    /// Loads the state file, or makes a new replica when there is none (or it is damaged: the
    /// device then looks like a new one to the others, which is harmless).
    pub fn load_or_new(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                // Kept aside: the first round writes a new state over this file.
                let bad = path.with_extension("json.bad");
                tracing::warn!(
                    "the sync state {} is damaged ({e}); starting over, keeping it as {}",
                    path.display(),
                    bad.display()
                );
                let _ = std::fs::rename(path, &bad);
                Self::new()
            }),
            Err(_) => Self::new(),
        }
    }

    /// Writes the state atomically.
    pub fn save(&self, path: &Path) -> Result<(), StateError> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn device(&self) -> [u8; DEVICE_LEN] {
        self.device
    }

    pub fn salt(&self) -> [u8; SALT_LEN] {
        self.salt
    }

    fn node(&self) -> u64 {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&self.device[..8]);
        u64::from_le_bytes(bytes)
    }

    fn stamp(&mut self, now_ms: u64) -> Hlc {
        let hlc = Hlc::tick(self.clock, now_ms, self.node());
        self.clock = hlc;
        hlc
    }

    pub fn records(&self) -> &BTreeMap<String, Record> {
        &self.records
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn last_write_ms(&self) -> u64 {
        self.last_write_ms
    }

    /// Stamps what changed locally since the last sync: values that are new or different
    /// (also those that were deleted and are back), and, for complete namespaces, keys that
    /// are gone. Returns how many records changed.
    pub fn local_changes(&mut self, local: &BTreeMap<String, Value>, scope: &Scope, now_ms: u64) -> usize {
        let mut changed = 0;
        for (key, value) in local {
            if !scope.contains(key) {
                continue;
            }
            let same = self.records.get(key).is_some_and(|r| r.value.as_ref() == Some(value));
            if !same {
                let hlc = self.stamp(now_ms);
                self.records.insert(key.clone(), Record { hlc, value: Some(value.clone()) });
                changed += 1;
            }
        }
        let gone: Vec<String> = self
            .records
            .iter()
            .filter(|(k, r)| r.value.is_some() && scope.complete(k) && !local.contains_key(*k))
            .map(|(k, _)| k.clone())
            .collect();
        for key in gone {
            let hlc = self.stamp(now_ms);
            self.records.insert(key, Record { hlc, value: None });
            changed += 1;
        }
        self.dirty |= changed > 0;
        changed
    }

    /// Merges the records another device (or an earlier file of this one) wrote; those outside
    /// `scope` are ignored. Returns how many records changed here.
    pub fn merge_remote(&mut self, remote: &BTreeMap<String, Record>, scope: &Scope) -> usize {
        let wanted: BTreeMap<String, Record> =
            remote.iter().filter(|(k, _)| scope.contains(k)).map(|(k, r)| (k.clone(), r.clone())).collect();
        if let Some(latest) = wanted.values().map(|r| r.hlc).max() {
            // Local stamps from now on come after everything seen.
            self.clock = self.clock.max(Hlc { node: self.node(), ..latest });
        }
        let changed = merge_into(&mut self.records, &wanted);
        self.dirty |= changed > 0;
        changed
    }

    /// What differs between the merged records and `local`: values to set and keys to delete.
    pub fn pending(&self, local: &BTreeMap<String, Value>, scope: &Scope) -> Vec<Change> {
        let mut out = Vec::new();
        for (key, record) in &self.records {
            if !scope.contains(key) {
                continue;
            }
            match (&record.value, local.get(key)) {
                (Some(v), Some(have)) if v == have => {}
                (Some(v), _) => out.push(Change::Upsert { key: key.clone(), value: v.clone() }),
                (None, Some(_)) => out.push(Change::Delete { key: key.clone() }),
                (None, None) => {}
            }
        }
        out
    }

    /// Forgets tombstones older than `ttl_ms` and, per namespace in `caps`, the oldest live
    /// records beyond the cap (by their `l` field, the last use).
    pub fn collect_garbage(&mut self, now_ms: u64, ttl_ms: u64, caps: &[(&str, usize)]) {
        self.records.retain(|_, r| r.value.is_some() || r.hlc.ms.saturating_add(ttl_ms) >= now_ms);
        for (ns, cap) in caps {
            let mut live: Vec<(i64, String)> = self
                .records
                .iter()
                .filter(|(k, r)| namespace(k) == *ns && r.value.is_some())
                .map(|(k, r)| {
                    (
                        r.value.as_ref().and_then(|v| v.get("l")).and_then(Value::as_i64).unwrap_or(0),
                        k.clone(),
                    )
                })
                .collect();
            if live.len() > *cap {
                live.sort();
                for (_, key) in live.iter().take(live.len() - cap) {
                    self.records.remove(key);
                }
            }
        }
    }

    /// The payload of this device's file: every record in `scope`.
    pub fn payload(&self, scope: &Scope, now_ms: u64) -> Payload {
        Payload {
            v: 1,
            written_ms: now_ms,
            records: self
                .records
                .iter()
                .filter(|(k, _)| scope.contains(k))
                .map(|(k, r)| (k.clone(), r.clone()))
                .collect(),
        }
    }

    /// Drops records this device refused to apply, so that their absence is not taken for a
    /// deletion made here. Other devices' copies are unaffected.
    pub fn forget(&mut self, keys: &[String]) {
        for key in keys {
            self.records.remove(key);
        }
    }

    pub fn wrote(&mut self, now_ms: u64) {
        self.dirty = false;
        self.last_write_ms = now_ms;
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }
}

impl Default for Replica {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope() -> Scope {
        Scope::new().with("bm", true).with("hi", false)
    }

    fn view(items: &[(&str, i64)]) -> BTreeMap<String, Value> {
        items.iter().map(|(k, v)| ((*k).to_owned(), json!({"t": v, "l": v}))).collect()
    }

    #[test]
    fn local_edits_become_records_and_deletions_tombstones() {
        let mut r = Replica::new();
        assert_eq!(r.local_changes(&view(&[("bm:a", 1), ("bm:b", 1)]), &scope(), 1000), 2);
        assert_eq!(r.local_changes(&view(&[("bm:a", 1), ("bm:b", 1)]), &scope(), 2000), 0);
        assert_eq!(r.local_changes(&view(&[("bm:a", 2)]), &scope(), 3000), 2);
        assert_eq!(r.records()["bm:a"].value, Some(json!({"t": 2, "l": 2})));
        assert!(r.records()["bm:b"].is_tombstone());
        // Out of scope keys are ignored.
        let mut with_other = view(&[("bm:a", 2)]);
        with_other.extend(view(&[("zz:q", 1)]));
        assert_eq!(r.local_changes(&with_other, &scope(), 4000), 0);
    }

    #[test]
    fn an_incomplete_view_does_not_delete() {
        let mut r = Replica::new();
        r.local_changes(&view(&[("hi:a", 1), ("hi:b", 2)]), &scope(), 1000);
        r.local_changes(&view(&[("hi:b", 2)]), &scope(), 2000);
        assert!(!r.records()["hi:a"].is_tombstone());
    }

    #[test]
    fn pending_lists_what_the_local_side_lacks() {
        let mut a = Replica::new();
        a.local_changes(&view(&[("bm:x", 1), ("bm:y", 1)]), &scope(), 1000);
        a.local_changes(&view(&[("bm:x", 1)]), &scope(), 2000);
        let mut b = Replica::new();
        let local = view(&[("bm:y", 1), ("bm:z", 1)]);
        b.local_changes(&local, &scope(), 500);
        b.merge_remote(a.records(), &scope());
        let pending = b.pending(&local, &scope());
        // x arrives, y was deleted by a later tombstone; z is b's own.
        assert!(pending.contains(&Change::Upsert { key: "bm:x".into(), value: json!({"t": 1, "l": 1}) }));
        assert!(pending.contains(&Change::Delete { key: "bm:y".into() }));
        assert_eq!(pending.len(), 2);
    }

    #[test]
    fn the_clock_stays_ahead_of_what_was_seen() {
        let mut far = Replica::new();
        far.local_changes(&view(&[("bm:a", 1)]), &scope(), 1_000_000);
        let mut near = Replica::new();
        near.merge_remote(far.records(), &scope());
        // near's wall clock is far behind, yet its edit must win over what it saw.
        near.local_changes(&view(&[("bm:a", 2)]), &scope(), 10);
        far.merge_remote(near.records(), &scope());
        assert_eq!(far.records()["bm:a"].value, Some(json!({"t": 2, "l": 2})));
    }

    #[test]
    fn garbage_drops_old_tombstones_and_caps() {
        let mut r = Replica::new();
        r.local_changes(&view(&[("bm:a", 1), ("hi:1", 1), ("hi:2", 2), ("hi:3", 3)]), &scope(), 1000);
        r.local_changes(&view(&[("hi:1", 1), ("hi:2", 2), ("hi:3", 3)]), &scope(), 2000);
        r.collect_garbage(2500, 1000, &[("hi", 2)]);
        assert!(r.records().contains_key("bm:a"), "a young tombstone stays");
        assert!(!r.records().contains_key("hi:1"), "the oldest history entry goes");
        r.collect_garbage(9000, 1000, &[]);
        assert!(!r.records().contains_key("bm:a"), "an old tombstone goes");
    }

    #[test]
    fn state_survives_a_restart() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("sync-state.json");
        let mut r = Replica::new();
        r.local_changes(&view(&[("bm:a", 1)]), &scope(), 1000);
        r.save(&path).expect("save");
        let back = Replica::load_or_new(&path);
        assert_eq!(
            (back.device(), back.salt(), back.records().clone()),
            (r.device(), r.salt(), r.records().clone())
        );
        std::fs::write(&path, b"{ not json").expect("write");
        assert!(Replica::load_or_new(&path).records().is_empty());
    }

    /// A small deterministic random generator (xorshift) for the convergence tests.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn records_of(rng: &mut Rng, node: u64) -> BTreeMap<String, Record> {
        let mut out = BTreeMap::new();
        for _ in 0..rng.below(8) {
            let key = format!("bm:{}", rng.below(5));
            let value = (rng.below(3) > 0).then(|| json!(rng.below(4)));
            let hlc = Hlc { ms: rng.below(6) as u64, counter: rng.below(2) as u32, node };
            out.insert(key, Record { hlc, value });
        }
        out
    }

    fn merged(a: &BTreeMap<String, Record>, b: &BTreeMap<String, Record>) -> BTreeMap<String, Record> {
        let mut out = a.clone();
        merge_into(&mut out, b);
        out
    }

    #[test]
    fn merge_is_commutative_associative_and_idempotent() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..2000 {
            // Distinct nodes, but the same node may also appear twice with equal stamps and
            // different values (a corrupt file): the merge must still not depend on order.
            let middle = rng.below(3) as u64;
            let (a, b, c) = (records_of(&mut rng, 1), records_of(&mut rng, middle), records_of(&mut rng, 2));
            assert_eq!(merged(&a, &b), merged(&b, &a));
            assert_eq!(merged(&merged(&a, &b), &c), merged(&a, &merged(&b, &c)));
            assert_eq!(merged(&a, &a), a);
        }
    }

    #[test]
    fn devices_converge_whatever_order_they_exchange_in() {
        let scope = scope();
        for seed in 1..200u64 {
            let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
            let mut devices: Vec<(Replica, BTreeMap<String, Value>)> =
                (0..3).map(|_| (Replica::new(), BTreeMap::new())).collect();
            let mut clock = 1000u64;
            for _ in 0..40 {
                clock += rng.below(3) as u64 * 10;
                let who = rng.below(3);
                match rng.below(3) {
                    // A local edit: set or delete a bookmark, then diff.
                    0 | 1 => {
                        let key = format!("bm:{}", rng.below(6));
                        let (replica, local) = &mut devices[who];
                        if rng.below(3) == 0 {
                            local.remove(&key);
                        } else {
                            local.insert(key, json!(rng.below(5)));
                        }
                        replica.local_changes(local, &scope, clock);
                    }
                    // A sync with another device: it reads the other's file and applies.
                    _ => {
                        let other = (who + 1 + rng.below(2)) % 3;
                        let theirs = devices[other].0.records().clone();
                        let (replica, local) = &mut devices[who];
                        replica.merge_remote(&theirs, &scope);
                        apply_to(local, &replica.pending(local, &scope));
                        replica.local_changes(local, &scope, clock);
                    }
                }
            }
            // Everyone reads everyone, twice (so what was learned second hand arrives).
            for _ in 0..2 {
                for who in 0..3 {
                    for other in 0..3 {
                        let theirs = devices[other].0.records().clone();
                        let (replica, local) = &mut devices[who];
                        replica.merge_remote(&theirs, &scope);
                        apply_to(local, &replica.pending(local, &scope));
                        replica.local_changes(local, &scope, clock + 1);
                    }
                }
            }
            assert_eq!(devices[0].1, devices[1].1, "seed {seed}");
            assert_eq!(devices[1].1, devices[2].1, "seed {seed}");
            assert_eq!(devices[0].0.records(), devices[1].0.records(), "seed {seed}");
            assert_eq!(devices[1].0.records(), devices[2].0.records(), "seed {seed}");
        }
    }

    fn apply_to(local: &mut BTreeMap<String, Value>, changes: &[Change]) {
        for change in changes {
            match change {
                Change::Upsert { key, value } => {
                    local.insert(key.clone(), value.clone());
                }
                Change::Delete { key } => {
                    local.remove(key);
                }
            }
        }
    }
}
