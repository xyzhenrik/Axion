//! `cargo run -p axion-ffi --bin uniffi-bindgen -- generate ...`: the UniFFI binding generator,
//! built against the same UniFFI version as the library.

fn main() {
    uniffi::uniffi_bindgen_main();
}
