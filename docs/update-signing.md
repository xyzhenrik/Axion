# Update signing runbook

Axion refuses to install an update unless the checksum file it compares the download with
carries a valid ed25519 signature, and unless a SHA-256 for the download is published at all.
Both are settings (`[updates]`), on by default.

| Key | Default | Meaning |
|---|---|---|
| `updates.require_signature` | `true` | `SHA256SUMS` needs `SHA256SUMS.sig` (a manifest needs `<manifest url>.sig`), checked against the key pinned in the binary |
| `updates.require_checksum` | `true` | the release must publish a SHA-256 for the file Axion downloads |
| `updates.require_https` | `true` | checksum, signature and download addresses must be https (loopback excepted) |

For development, mirrors that sign nothing or test servers, set `require_signature = false`
(and, if the mirror publishes no checksums either, `require_checksum = false`) in the
account's `config.toml`. Also in Settings › About. Never ship that as a default.

## What is signed

The bytes of `SHA256SUMS` exactly as uploaded. The signature is one line of 128 hex
characters in `SHA256SUMS.sig`, uploaded next to it. The AppImage and the tarball are covered
through the hashes in `SHA256SUMS`. A JSON manifest source signs the manifest text the same way
(`latest.json.sig` next to `latest.json`); its inline `sha256` values are only trusted then.

## One-time setup (maintainer)

The release key was generated on 2026-12-15; its public half is pinned in
`crates/axion-update/src/signature.rs` (`PINNED_PUBLIC_KEYS`), its private half is
`~/.config/axion-release.key` on the maintainer's machine (back it up; never commit it). To generate a new one
(for example when rotating):

1. Generate a private key outside the repository (32 random bytes as hex):
   `head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > ~/.config/axion-release.key; chmod 600 ~/.config/axion-release.key`
2. Print its public key: `cargo run -q -p axion-update --bin axion-sign -- public --key ~/.config/axion-release.key`
3. Put that hex string into `PINNED_PUBLIC_KEYS`, replacing the placeholder. Back the private
   key up somewhere safe: losing it means shipping a new key in a release that is installed by
   hand.
4. Release builds: `AXION_SIGNING_KEY=~/.config/axion-release.key tools/package.sh`. It writes
   `dist/SHA256SUMS.sig`; upload it with the other files.
5. Check a release: `axion-sign verify --public <hex> dist/SHA256SUMS` (uses `SHA256SUMS.sig`).

## Rotating the key

`PINNED_PUBLIC_KEYS` takes several keys; a signature by any of them is accepted. Ship a release
that lists old and new key (signed with the old one), sign the following releases with the
new one, then drop the old key.

## Going back

`axion --update-rollback`, or Settings › About › Restore Previous Version, swaps the previous
version back in: the `.old` AppImage or the `.old-<version>` tarball folder that the last
update kept. The version it replaces becomes the new backup, so doing it twice goes forward
again.
