//! The checked-in `src/generated.rs` must be what the generator writes from the vendored SVGs.

use axion_icons::{Icon, Shape, Weight};

#[test]
fn generated_file_is_up_to_date() {
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_gen-icons"))
        .arg("--check")
        .status()
        .expect("runs the generator");
    assert!(status.success(), "src/generated.rs is stale: run `cargo run -p axion-icons --bin gen-icons`");
}

#[test]
fn every_icon_has_a_drawing_in_every_weight() {
    for &icon in Icon::ALL {
        for weight in Weight::ALL {
            match icon.shape(weight) {
                Shape::Fill(p) => assert!(p.d.starts_with('M'), "{icon:?} {weight:?}"),
                Shape::Stroke { d, .. } | Shape::Solid { d, .. } => {
                    assert!(!icon.is_phosphor() && d.starts_with('M'), "{icon:?}");
                }
            }
        }
        assert_eq!(Icon::from_slug(icon.slug()), Some(icon));
    }
}

#[test]
fn bold_and_fill_differ_from_regular() {
    // The window-button glyphs have one look whatever the weight.
    for &icon in Icon::ALL.iter().filter(|i| matches!(i.shape(Weight::Regular), Shape::Fill(_))) {
        let d = |w| match icon.shape(w) {
            Shape::Fill(p) => p.d,
            _ => unreachable!(),
        };
        assert_ne!(d(Weight::Regular), d(Weight::Bold), "{icon:?} bold is regular");
    }
}
