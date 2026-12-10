//! The WGSL sources parse and validate (no GPU needed).

use axion_glass::sources;
use wgpu::naga;

#[test]
fn shaders_validate() {
    for (name, source) in [
        ("blur", sources::BLUR),
        ("glass", sources::GLASS),
        ("shadow", sources::SHADOW),
        ("luma", sources::LUMA),
    ] {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
}
