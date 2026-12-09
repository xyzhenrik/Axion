//! Golden images of the glass lab's reference scenes (`tests/golden/NAME.png`).
//!
//! A scene passes while it stays within a small tolerance of its golden (see `lab::MAX_MEAN`,
//! `lab::MAX_OFF`: adapters round differently along steep edges). A deliberate look change
//! regenerates them:
//!
//! ```text
//! AXION_GOLDEN_UPDATE=1 cargo test -p axion-liquid --test golden -- --test-threads 1
//! ```
//!
//! A failing scene writes what it drew next to the target directory (`target/glass-lab/actual/`) so the
//! two can be compared. The test skips on a machine without a GPU adapter. Run it with
//! `--test-threads 1`: every scene creates its own device.

mod lab;

use std::path::PathBuf;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn actual_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/glass-lab/actual")
}

#[test]
fn reference_scenes_match_their_goldens() {
    let Some(gpu) = lab::Gpu::new() else { return };
    let update = std::env::var_os("AXION_GOLDEN_UPDATE").is_some();
    let mut failures = Vec::new();
    for case in lab::cases() {
        let Some(picture) = lab::render(&gpu, &case) else { continue };
        let path = golden_dir().join(format!("{}.png", case.name));
        if update {
            picture.save(&path);
            continue;
        }
        let Some(golden) = lab::Picture::load(&path) else {
            failures.push(format!("{}: no golden (run with AXION_GOLDEN_UPDATE=1)", case.name));
            continue;
        };
        if (golden.width, golden.height) != (picture.width, picture.height) {
            failures.push(format!("{}: golden is {}x{}", case.name, golden.width, golden.height));
            continue;
        }
        let d = lab::distance(&picture, &golden);
        if d.mean > lab::MAX_MEAN || d.off > lab::MAX_OFF {
            picture.save(&actual_dir().join(format!("{}.png", case.name)));
            failures.push(format!(
                "{}: mean {:.3} (max {}), {:.3}% of pixels off by more than {}",
                case.name,
                d.mean,
                lab::MAX_MEAN,
                d.off * 100.0,
                lab::PIXEL_TOLERANCE
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} scene(s) changed on {}:\n{}",
        failures.len(),
        gpu.name(),
        failures.join("\n")
    );
}

#[test]
fn scene_names_are_unique() {
    let mut names: Vec<_> = lab::cases().into_iter().map(|c| c.name).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all);
}

#[test]
fn distance_of_a_picture_to_itself_is_zero() {
    let a = lab::Picture { width: 2, height: 1, rgba: vec![1, 2, 3, 255, 9, 9, 9, 255] };
    let d = lab::distance(&a, &a);
    assert_eq!((d.max, d.off), (0, 0.0));
    assert_eq!(d.mean, 0.0);
}
