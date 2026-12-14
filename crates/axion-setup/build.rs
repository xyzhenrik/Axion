fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // Application manifest: asInvoker (no elevation prompt), DPI awareness.
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
        let manifest = std::path::Path::new(&dir).join("windows").join("axion-setup.exe.manifest");
        println!("cargo::rerun-if-changed={}", manifest.display());
        println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
        embed_icon_and_version("axion-setup.exe", "Axion Setup");
    }
    println!("cargo::rerun-if-changed=build.rs");
}

// The icon and version resource (Windows MSVC targets only; see the shared file).
include!("../../packaging/windows/embed_rc.rs");
