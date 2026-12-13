//! Axion's built-in landscape wallpapers (`assets/wallpapers/`, made by
//! `tools/make-wallpapers.py`). They are compiled in, so there is nothing to download, and they
//! cost no memory while no start page shows one: the bytes are only copied to a cache file
//! (`<profile>/home/landscapes/`) when a picture is first needed, and decoded on the wallpaper
//! worker like any added background.

use std::path::{Path, PathBuf};

use axion_i18n::tr_mark;

/// The value of `home.background` that means "a random built-in landscape".
pub const RANDOM: &str = "landscapes";
/// The built-in pictures' directory inside `<profile>/home` (thumbnails in `.thumbs`).
pub const DIR: &str = "landscapes";

/// One landscape: its file name (never collides with an added background's `bg-…` name), its
/// title (marked for translation, translated where shown) and its picture.
pub struct Landscape {
    pub name: &'static str,
    pub title: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! landscape {
    ($file:literal, $title:expr) => {
        Landscape {
            name: concat!("axion-", $file, ".webp"),
            title: $title,
            bytes: include_bytes!(concat!("../../../../assets/wallpapers/", $file, ".webp")),
        }
    };
}

/// All landscapes, in the order Settings lists them.
pub static ALL: &[Landscape] = &[
    landscape!("dawn-peaks", tr_mark("Dawn Peaks")),
    landscape!("golden-dunes", tr_mark("Golden Dunes")),
    landscape!("alpine-lake", tr_mark("Alpine Lake")),
    landscape!("forest-mist", tr_mark("Forest Mist")),
    landscape!("aurora-night", tr_mark("Aurora Night")),
    landscape!("dusk-ridges", tr_mark("Dusk Ridges")),
    landscape!("snow-peaks", tr_mark("Snow Peaks")),
    landscape!("desert-dusk", tr_mark("Desert Dusk")),
    landscape!("lake-sunrise", tr_mark("Lake Sunrise")),
    landscape!("pine-golden", tr_mark("Golden Pines")),
    landscape!("misty-valley", tr_mark("Misty Valley")),
    landscape!("starry-lake", tr_mark("Starry Lake")),
];

pub fn get(name: &str) -> Option<&'static Landscape> {
    ALL.iter().find(|l| l.name == name)
}

pub fn contains(name: &str) -> bool {
    get(name).is_some()
}

/// The file of landscape `name` in `dir`, written from the compiled-in bytes when it is not
/// there (or differs, after an update).
pub fn ensure(dir: &Path, name: &str) -> Option<PathBuf> {
    let landscape = get(name)?;
    let path = dir.join(landscape.name);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == landscape.bytes.len() as u64) {
        return Some(path);
    }
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, landscape.bytes)?;
        std::fs::rename(&tmp, &path)
    };
    match write() {
        Ok(()) => Some(path),
        Err(e) => {
            tracing::warn!(name, "writing a built-in landscape failed: {e}");
            None
        }
    }
}

/// A small xorshift step (the picks need no strong randomness, only variety between runs).
fn next(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// The shuffled order `0..count` for round `round` of `seed`.
fn order(seed: u64, round: u64, count: usize) -> Vec<usize> {
    let mut state = (seed ^ round.wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1;
    for _ in 0..4 {
        next(&mut state);
    }
    let mut order: Vec<usize> = (0..count).collect();
    for i in (1..count).rev() {
        let j = (next(&mut state) % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    order
}

/// The landscape for the start page number `slot` out of `count`: every one shows once before
/// any repeats, and never the same one twice in a row (also across rounds). A pure function of
/// `seed` (random per run, fixed in tests), so every redraw agrees.
pub fn pick(seed: u64, slot: u64, count: usize) -> usize {
    if count < 2 {
        return 0;
    }
    let (round, at) = (slot / count as u64, (slot % count as u64) as usize);
    let mut previous_last = None;
    let mut current = Vec::new();
    for r in 0..=round {
        current = order(seed, r, count);
        if previous_last == Some(current[0]) {
            current.swap(0, 1);
        }
        previous_last = current.last().copied();
    }
    current[at]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_valid_and_distinct() {
        for l in ALL {
            assert!(super::super::backgrounds::valid_name(l.name), "{}", l.name);
            assert!(!l.bytes.is_empty());
            assert_eq!(ALL.iter().filter(|o| o.name == l.name).count(), 1);
        }
        assert!(ALL.len() >= 12);
    }

    #[test]
    fn a_pick_is_in_range_and_never_repeats_in_a_row() {
        for count in [2usize, 3, 5, 12] {
            for seed in [1u64, 7, 0xDEAD_BEEF, u64::MAX] {
                let picks: Vec<usize> = (0..200).map(|slot| pick(seed, slot, count)).collect();
                assert!(picks.iter().all(|&p| p < count));
                assert!(picks.windows(2).all(|w| w[0] != w[1]), "count {count} seed {seed}");
            }
        }
        assert_eq!(pick(5, 3, 1), 0);
        assert_eq!(pick(5, 3, 0), 0);
    }

    #[test]
    fn every_landscape_shows_once_per_round() {
        let mut round: Vec<usize> = (0..12).map(|slot| pick(42, slot, 12)).collect();
        round.sort_unstable();
        assert_eq!(round, (0..12).collect::<Vec<_>>());
    }

    #[test]
    fn the_seed_changes_the_order_and_is_deterministic() {
        let a: Vec<usize> = (0..12).map(|s| pick(1, s, 12)).collect();
        let b: Vec<usize> = (0..12).map(|s| pick(1, s, 12)).collect();
        let c: Vec<usize> = (0..12).map(|s| pick(2, s, 12)).collect();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn landscapes_are_written_once() {
        let dir = std::env::temp_dir().join(format!("axion-landscapes-{}", std::process::id()));
        let name = ALL[0].name;
        let path = ensure(&dir, name).expect("written");
        assert_eq!(std::fs::read(&path).unwrap(), ALL[0].bytes);
        assert_eq!(ensure(&dir, name), Some(path));
        assert_eq!(ensure(&dir, "nope.webp"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
