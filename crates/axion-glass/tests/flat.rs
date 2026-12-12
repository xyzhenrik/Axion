//! Flat mode (performance mode) never instantiates the glass pipeline. Its own test binary, so no
//! other test builds a renderer in this process.

mod lab;

use axion_glass::{Glass, Style, renderers_built};

#[test]
fn flat_mode_never_builds_the_pipeline() {
    let Some(gpu) = lab::Gpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let mut glass = Glass::new();
    for case in lab::cases() {
        let pic = lab::render(&gpu, &mut glass, &case, Style::Flat).expect("render");
        // The frame is the backdrop plus the lab's ink: no glass was drawn.
        assert_eq!((pic.width, pic.height), lab::frame_size_at(case.scale));
    }
    assert!(!glass.is_built());
    assert_eq!(renderers_built(), 0, "Flat mode built a glass renderer");
}
