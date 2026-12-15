# axion-ffi

UniFFI bindings of Axion's UI-free core, for the native SwiftUI apps (macOS, iOS, iPadOS).
Proc-macro style: the Rust types carry `#[uniffi::...]` attributes, there is no UDL file.
The crate builds as `lib`, `cdylib` and `staticlib`.

## What is exported

| Swift | Rust |
|---|---|
| `Profile.open(profileDir:configDir:)` | opens `axion.sqlite` in the profile and reads `config.toml` |
| `profile.bookmarks()`, `addBookmark`, `removeBookmark` | bookmarks |
| `profile.recordVisit`, `recentHistory`, `searchHistory` | history |
| `profile.readingList(limit:unreadOnly:)`, `addReadingListItem(url:title:)`, `markReadingRead(id:read:)`, `removeReadingListItem(id:)`, `clearReadReadingList()` | the Reading List (`ReadingListRecord`: id, address, title, added, read, read time, preview), the desktop's `reading_list` table; pages are kept once by normalised address, newest first |
| `profile.searchEverything(query:)` | ranked hits over bookmarks and history (same index as the desktop panel; limits from `search_everything.*`) |
| `profile.reloadConfig()` | reads `config.toml` again (after `Settings` saved) |
| `profile.loadSession()`, `saveSession(windows:)` | the saved session (`SessionWindowRecord`: tabs with address, title, pin, group, selection and back/forward entries; groups; fold) in the desktop's tables (first window in `session_tabs`/`session_groups`, the others in `session_windows`); private tabs are never written; the desktop's write guard: nothing is written before `loadSession` read the session, a failed read pauses saving, blocked or failed writes go to `session-recovery-*.json` |
| `profile.restoresSessionAtLaunch()`, `restoresWindows()` | the desktop's startup plan (`tabs.restore_session` unless startup pages are set) and `window.restore_windows` |
| `Settings.open(configDir:)` | an account's `config.toml` (missing: defaults); fails with `FfiError.UnknownSettings(keys:)` on keys Axion does not know |
| `settings.get(key:)`, `values()`, `isDefault(key:)` | current values (`SettingValue`: `bool`, `int`, `float`, `text`, `json`) |
| `settings.set(key:value:)`, `reset(key:)` | change in memory, validated like a loaded file (type, enum names, ranges of the type) |
| `settings.save()` | atomic write, the changed keys merged onto what the file holds now (`axion_config::merge_edits`, as the desktop's windows do); only non-default values are written |
| `settings.reload()`, `hasChanges()`, `loadIssues()` | read again keeping unsaved changes; removed / ignored keys of the last load |
| `settings.shortcuts()`, `defaultShortcuts()` | the keymap in Mac form (`ShortcutRecord`: action id, English name and group, chord and default chord with Command/Option/Control/Shift and `⇧⌘T` symbols) |
| `configSchemaJson()` | every settings key as JSON: `key`, `section`, `kind`, `default`, `label`, `labeled`, `category`, `group`, `choices`, `range`, `desktop_only` |
| `configCategoriesJson()` | the Settings panes `[{id, title}]` in sidebar order |
| `tr(language:key:)`, `languages()` | interface translations (`key` is the English text; labels, groups, pane titles and shortcut names are catalog keys) |
| `PasswordVault.open(profileDir:secret:lockAfterSeconds:)` | the profile's `vault.sqlite` (created on first use), unlocked with a 32-byte secret the app keeps in the Keychain (`axion-vault` format 3, see its crate docs); `inMemory(secret:lockAfterSeconds:)` for tests and the CI demo vault |
| `vault.entries()`, `search(query:)` | the logins (`PasswordEntryRecord`: id, site, host, username, created, updated), never passwords; search covers site and user name only |
| `vault.reveal(id:)` | one login's `PasswordSecretRecord` (password, notes; its `Debug` hides them), on demand |
| `vault.add(input:)`, `update(id:input:)`, `delete(id:)` | `PasswordInput` (site, username, password, notes; `Debug` hides the secrets) |
| `vault.importExport(bytes:password:)`, `importCsv(text:)` | a desktop Axion export (with its account password), another browser's CSV; duplicates skipped |
| `vault.lock()`, `unlock(secret:)`, `isUnlocked()`, `lockIfIdle()`, `setLockAfterSeconds(secondsValue:)` | lock wipes key, items and index key; every call locks first when `passwords.lock_after_minutes` passed without use |
| `passwordsVaultExists(profileDir:)`, `deletePasswordsVault(profileDir:)`, `generatePassword(length:symbols:)` | first use vs. a vault whose secret is lost; deleting it (the app asks); the desktop's generator |
| `FfiError` | `.Store`, `.Config`, `.InvalidInput`, `.UnknownSettings(keys:)` |
| `PasswordsError` | `.Locked`, `.WrongSecret`, `.NeedsPassword` (a desktop vault), `.WrongExportPassword`, `.NotAnExport`, `.NoSuchEntry`, `.InvalidInput`, `.Storage`; no secret in any message |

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
