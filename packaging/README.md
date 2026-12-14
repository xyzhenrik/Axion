# Packaging (roadmap WP6)

Every package is made from what `tools/package.sh` builds (the AppDir, the release tarball and
`SHA256SUMS`); none of them compiles Axion or CEF itself.

| Package | Files | Made with | Status |
|---|---|---|---|
| AppImage | `tools/package-appimage.sh` | appimagetool, or mksquashfs + an AppImage runtime | AppDir assembly and lint tested; squashfs path tested with a stand-in runtime |
| AUR (`axion-browser-bin`) | `aur/PKGBUILD`, `aur/update.sh`, `aur/.SRCINFO` | makepkg | built and inspected locally from the 0.4.1 tarball |
| Flatpak | `flatpak/io.github.xyzhenrik.Axion.yml` | flatpak-builder | **untested** (see below) |
| Desktop entry | `../assets/axion.desktop` | - | `desktop-file-validate` clean |
| AppStream | `linux/io.github.xyzhenrik.Axion.metainfo.xml` | - | `appstreamcli validate --no-net` clean (one pedantic note: the id has capitals, as Flathub ids often do) |

## Package-managed installs

AUR and Flatpak write `axion-install.json` with `"kind": "package"` (a Flatpak is also known by
`FLATPAK_ID`). Axion then neither updates itself (the package manager does) nor writes a desktop
entry and icons into `~/.local/share` (the package installs them system-wide).

## Releasing

1. `tools/package.sh` (tarball, AppImage, `SHA256SUMS`; the AppDir now carries the metainfo).
2. `tools/package-appimage.sh` for an AppImage with AppStream data and update information.
3. `packaging/aur/update.sh X.Y.Z dist/SHA256SUMS`, then push `PKGBUILD` and `.SRCINFO` to the AUR.
4. Flatpak: set the tarball's `url`/`sha256` and the marker's version in the manifest.

## What is not verified

- **Flatpak**: flatpak-builder was not run and no runtime was downloaded. Open questions:
  zypak with CEF (the BaseApp's way to run Chromium's sandbox inside Flatpak) is untested; the
  `org.chromium.Chromium.BaseApp` 24.08 branch must exist on the build machine; the window's
  Wayland app id stays `axion` while the desktop file becomes `io.github.xyzhenrik.Axion.desktop`
  (`StartupWMClass=axion` covers X11 and GNOME; KDE on Wayland may show a generic icon until
  the app id follows the Flatpak id); the TPM is not reachable without `--device=all`.
- **AppImage with appimagetool**: not installed here; the `--updateinformation` path is unrun.
- **AUR**: `namcap` is not installed here; the dependency list comes from `ldd` of 0.4.1 on
  CachyOS.
- **Screenshots** in the metainfo are placeholders: the images under `docs/screenshots/` do not
  exist yet.
