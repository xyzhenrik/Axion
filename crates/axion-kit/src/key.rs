//! Widget keys: a string per widget, unique among its siblings, hashed into a [`KeyId`] that
//! also covers the parent path (`toolbar/nav/back`).
//!
//! Hashing never allocates, so a rebuild with the same keys costs no heap memory. The readable
//! path is only put together on request ([`crate::Ui::key_path`]).

use std::fmt::Write;
use std::hash::{BuildHasherDefault, Hasher};

/// A widget's full key path, hashed. Stable across rebuilds as long as the path is the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId(pub u64);

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

impl KeyId {
    /// The window root.
    pub const ROOT: KeyId = KeyId(FNV_OFFSET);
    /// No key (an owner slot that is empty).
    pub const NONE: KeyId = KeyId(0);

    /// The key of the child `part` under `self`.
    pub fn child(self, part: &impl IntoKey) -> KeyId {
        let mut h = KeyHasher(self.0 ^ FNV_PRIME.rotate_left(17));
        h.bytes(b"/");
        part.hash_key(&mut h);
        KeyId(h.finish_mixed())
    }
}

/// FNV-1a over the key bytes (keys are short; a better mix runs at the end).
pub struct KeyHasher(u64);

impl KeyHasher {
    /// A hasher for content (text) that should change a hash when it changes.
    pub fn default_hasher() -> Self {
        Self(FNV_OFFSET)
    }

    pub fn value(&self) -> u64 {
        self.finish_mixed()
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(FNV_PRIME);
        }
    }

    fn finish_mixed(&self) -> u64 {
        // splitmix64 finaliser: spreads FNV's weak high bits.
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let z = z ^ (z >> 31);
        // 0 is `KeyId::NONE`.
        z.max(1)
    }
}

/// Anything that names a widget among its siblings: `"back"`, `String`, or `("tab", id)` for keys
/// made of a name and a number without formatting a string.
pub trait IntoKey {
    fn hash_key(&self, h: &mut KeyHasher);
    /// Writes the readable form (for debug ids and test output).
    fn write_key(&self, out: &mut String);
}

impl IntoKey for str {
    fn hash_key(&self, h: &mut KeyHasher) {
        h.bytes(self.as_bytes());
    }
    fn write_key(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl IntoKey for &str {
    fn hash_key(&self, h: &mut KeyHasher) {
        h.bytes(self.as_bytes());
    }
    fn write_key(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl IntoKey for String {
    fn hash_key(&self, h: &mut KeyHasher) {
        h.bytes(self.as_bytes());
    }
    fn write_key(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl IntoKey for &String {
    fn hash_key(&self, h: &mut KeyHasher) {
        h.bytes(self.as_bytes());
    }
    fn write_key(&self, out: &mut String) {
        out.push_str(self);
    }
}

/// Hashes the decimal digits of `n` (no allocation), so `("tab", 7)` hashes like `"tab-7"`.
fn hash_decimal(h: &mut KeyHasher, n: i128) {
    let mut buf = [0u8; 40];
    let mut i = buf.len();
    let mut m = n.unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (m % 10) as u8;
        m /= 10;
        if m == 0 {
            break;
        }
    }
    if n < 0 {
        i -= 1;
        buf[i] = b'-';
    }
    h.bytes(&buf[i..]);
}

macro_rules! numbered {
    ($($t:ty),*) => {$(
        impl IntoKey for (&str, $t) {
            fn hash_key(&self, h: &mut KeyHasher) {
                h.bytes(self.0.as_bytes());
                h.bytes(b"-");
                hash_decimal(h, self.1 as i128);
            }
            fn write_key(&self, out: &mut String) {
                // Writing into a String cannot fail.
                let _ = write!(out, "{}-{}", self.0, self.1);
            }
        }
    )*};
}

numbered!(u64, u32, usize, i64, i32);

/// A key the kit makes up for decoration (spacers, labels without a key): the kind plus the
/// running number among its siblings.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AutoKey {
    pub kind: &'static str,
    pub n: u32,
}

impl IntoKey for AutoKey {
    fn hash_key(&self, h: &mut KeyHasher) {
        h.bytes(self.kind.as_bytes());
        h.bytes(b"#");
        hash_decimal(h, i128::from(self.n));
    }
    fn write_key(&self, out: &mut String) {
        let _ = write!(out, "{}#{}", self.kind, self.n);
    }
}

/// Keys are already hashes: the map hasher passes them through.
#[derive(Default)]
pub struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8) | u64::from(b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

/// A map keyed by [`KeyId`].
pub type KeyMap<V> = std::collections::HashMap<KeyId, V, BuildHasherDefault<IdHasher>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_differ_by_parent_and_name() {
        let a = KeyId::ROOT.child(&"toolbar").child(&"back");
        let b = KeyId::ROOT.child(&"sidebar").child(&"back");
        let c = KeyId::ROOT.child(&"toolbar").child(&"back");
        assert_ne!(a, b);
        assert_eq!(a, c);
        assert_ne!(KeyId::ROOT.child(&("tab", 1u64)), KeyId::ROOT.child(&("tab", 2u64)));
        assert_eq!(KeyId::ROOT.child(&"x".to_owned()), KeyId::ROOT.child(&"x"));
        assert_ne!(KeyId::ROOT.child(&"ab").child(&"c"), KeyId::ROOT.child(&"a").child(&"bc"));
        // Made-up and numbered keys hash like their readable form.
        assert_eq!(KeyId::ROOT.child(&("tab", 70u32)), KeyId::ROOT.child(&"tab-70"));
        assert_eq!(KeyId::ROOT.child(&("x", -3i32)), KeyId::ROOT.child(&"x--3"));
        assert_eq!(KeyId::ROOT.child(&AutoKey { kind: "label", n: 12 }), KeyId::ROOT.child(&"label#12"));
    }

    #[test]
    fn readable_forms() {
        let mut s = String::new();
        ("tab", 7u32).write_key(&mut s);
        s.push('/');
        AutoKey { kind: "label", n: 2 }.write_key(&mut s);
        assert_eq!(s, "tab-7/label#2");
    }
}
