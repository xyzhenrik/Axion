//! The data model: a [`Record`] per key with a hybrid logical clock stamp, and the merge of
//! two record sets (last writer wins per record, deletions are tombstones).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A hybrid logical clock stamp: wall clock milliseconds, a counter for events within one
/// millisecond (or after the clock went backwards), and the writing device. Stamps are
/// totally ordered (in this field order), so two devices never tie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Hlc {
    pub ms: u64,
    pub counter: u32,
    /// The first 8 bytes of the device id.
    pub node: u64,
}

impl Hlc {
    /// The stamp for a local event at wall time `now_ms`, after `last` (this device's latest
    /// stamp, or any stamp seen: observing a remote one keeps the clock ahead of it).
    pub fn tick(last: Hlc, now_ms: u64, node: u64) -> Hlc {
        if now_ms > last.ms {
            Hlc { ms: now_ms, counter: 0, node }
        } else {
            Hlc { ms: last.ms, counter: last.counter.saturating_add(1), node }
        }
    }
}

/// One synced thing. `value: None` is a tombstone (the thing was deleted).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(rename = "h")]
    pub hlc: Hlc,
    #[serde(rename = "v")]
    pub value: Option<Value>,
}

impl Record {
    pub fn is_tombstone(&self) -> bool {
        self.value.is_none()
    }
}

/// Keys are `namespace:rest` (`bm:https://example.org/`).
pub fn namespace(key: &str) -> &str {
    key.split_once(':').map_or(key, |(ns, _)| ns)
}

/// The deterministic winner of two records of one key: the later stamp; for identical stamps
/// (the same event seen twice, or a corrupt file) the greater serialized value, so the result
/// never depends on the order of the arguments.
pub fn winner<'a>(a: &'a Record, b: &'a Record) -> &'a Record {
    match a.hlc.cmp(&b.hlc) {
        std::cmp::Ordering::Greater => a,
        std::cmp::Ordering::Less => b,
        std::cmp::Ordering::Equal => {
            let (x, y) = (
                serde_json::to_string(&a.value).unwrap_or_default(),
                serde_json::to_string(&b.value).unwrap_or_default(),
            );
            if x >= y { a } else { b }
        }
    }
}

/// Merges `incoming` into `into` record by record. The operation is commutative, associative
/// and idempotent, so devices converge whatever order they exchange files in.
pub fn merge_into(into: &mut BTreeMap<String, Record>, incoming: &BTreeMap<String, Record>) -> usize {
    let mut changed = 0;
    for (key, theirs) in incoming {
        match into.get(key) {
            Some(mine) if std::ptr::eq(winner(mine, theirs), mine) => {}
            _ => {
                into.insert(key.clone(), theirs.clone());
                changed += 1;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(ms: u64, node: u64, v: Option<Value>) -> Record {
        Record { hlc: Hlc { ms, counter: 0, node }, value: v }
    }

    #[test]
    fn the_clock_never_goes_back() {
        let a = Hlc::tick(Hlc::default(), 100, 1);
        let b = Hlc::tick(a, 100, 1);
        let c = Hlc::tick(b, 50, 1);
        assert!(a < b && b < c);
        assert_eq!((c.ms, c.counter), (100, 2));
        assert!(Hlc::tick(c, 200, 1) > c);
        // After seeing a remote stamp ahead of the wall clock, local stamps are later still.
        let remote = Hlc { ms: 10_000, counter: 5, node: 9 };
        assert!(Hlc::tick(remote, 100, 1) > remote);
    }

    #[test]
    fn later_wins_and_ties_are_deterministic() {
        let old = rec(1, 1, Some(json!("old")));
        let new = rec(2, 2, Some(json!("new")));
        assert_eq!(winner(&old, &new), &new);
        assert_eq!(winner(&new, &old), &new);
        let x = rec(5, 1, Some(json!("x")));
        let y = rec(5, 1, Some(json!("y")));
        assert_eq!(winner(&x, &y), winner(&y, &x));
        let gone = rec(3, 1, None);
        // The later stamp wins, a deletion included.
        assert!(winner(&new, &gone).is_tombstone());
        assert!(winner(&gone, &new).is_tombstone());
    }

    #[test]
    fn a_newer_tombstone_deletes_and_a_newer_edit_resurrects() {
        let mut a = BTreeMap::from([("k".to_owned(), rec(1, 1, Some(json!(1))))]);
        let gone = BTreeMap::from([("k".to_owned(), rec(2, 2, None))]);
        assert_eq!(merge_into(&mut a, &gone), 1);
        assert!(a["k"].is_tombstone());
        let back = BTreeMap::from([("k".to_owned(), rec(3, 1, Some(json!(2))))]);
        merge_into(&mut a, &back);
        assert_eq!(a["k"].value, Some(json!(2)));
        // An old edit does not undo a deletion.
        let mut b = BTreeMap::from([("k".to_owned(), rec(5, 2, None))]);
        assert_eq!(merge_into(&mut b, &back), 0);
        assert!(b["k"].is_tombstone());
    }

    #[test]
    fn namespaces() {
        assert_eq!(namespace("bm:https://a.example/x:y"), "bm");
        assert_eq!(namespace("plain"), "plain");
    }
}
