# axion-ffi

UniFFI bindings of Axion's UI-free core, for the native SwiftUI apps (macOS, iOS, iPadOS).
Proc-macro style: the Rust types carry `#[uniffi::...]` attributes, there is no UDL file.
The crate builds as `lib`, `cdylib` and `staticlib`.

## What is exported (first slice)

| Swift | Rust |
|---|---|
| `Profile.open(profileDir:configDir:)` | opens `axion.sqlite` in the profile and reads `config.toml` |
| `profile.bookmarks()`, `addBookmark`, `removeBookmark` | bookmarks |
| `profile.recordVisit`, `recentHistory`, `searchHistory` | history |
| `profile.searchEverything(query:)` | ranked hits over bookmarks and history (same index as the desktop panel; limits from `search_everything.*`) |
| `configSchemaJson()` | every settings key as JSON: `key`, `section`, `kind`, `default`, `label` |
| `tr(language:key:)`, `languages()` | interface translations (`key` is the English text) |
| `FfiError` | `store`, `config`, `invalidInput` |

## Generate the Swift bindings (works on Linux)

```bash
cargo build -p axion-ffi
cargo run -p axion-ffi --bin uniffi-bindgen -- generate \
  --library target/debug/libaxion_ffi.so --language swift --out-dir target/swift
# -> target/swift/axion_ffi.swift, axion_ffiFFI.h, axion_ffiFFI.modulemap
```

The generated Swift (about 1500 lines) is not committed; regenerate it at build time.

## What a SwiftUI app does with it (macOS only, needs Xcode)

1. Install the targets: `rustup target add aarch64-apple-darwin x86_64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim`.
2. Build the static library per target: `cargo build -p axion-ffi --release --target <triple>`.
3. Generate the Swift once from any built library (step above, with `libaxion_ffi.dylib`).
4. Rename `axion_ffiFFI.modulemap` to `module.modulemap`, put it with `axion_ffiFFI.h` in a `Headers/` folder.
5. `lipo` the macOS slices into one archive, then
   `xcodebuild -create-xcframework -library libaxion_ffi.a -headers Headers -output AxionCore.xcframework`
   (one `-library` per platform: macOS universal, iOS device, iOS simulator).
6. Add `AxionCore.xcframework` and `axion_ffi.swift` to a Swift package or the Xcode target, then:

```swift
let profile = try Profile.open(profileDir: dir, configDir: configDir)
_ = try profile.addBookmark(url: "https://example.org/", title: "Example")
let hits = try profile.searchEverything(query: "exam")
let schema = configSchemaJson()   // decode with JSONDecoder, render the Settings panes from it
let label = tr(language: "de", key: "Bookmarks")
```

## Apple cross-compilation status

`cargo check --target aarch64-apple-darwin -p axion-ffi` needs an Apple C toolchain (clang with
the macOS SDK): `axion-config` pulls in `axion-net` (WireGuard, Tor, rustls: `ring`), and the
store bundles SQLite (`libsqlite3-sys`). Both compile C code. Pure Rust core crates
(`axion-i18n`, ...) check fine without it. Run the Apple builds on a Mac or in a macOS CI job.
`axion-net` in the dependency tree of `axion-config` is heavy for iOS; splitting the network
settings out of `axion-config` is a follow-up.

## Adding to the API

Wrap, do not expose: a thin type per core feature, plain `uniffi::Record`s, errors through
`FfiError`, no UI, windowing or rendering types in any signature. `tools/check-core-deps.sh`
keeps the dependency list honest.
