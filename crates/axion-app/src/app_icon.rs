//! The Axion app icon: a light and a dark tile (`assets/icons/axion.png`, `axion-dark.png`; regenerate
//! with `tools/make-icons.sh`). The light tile is the installed icon (hicolor set, `.desktop`); the
//! window and the in-app pictures (About, welcome tour) follow Axion's own appearance, see
//! `appearance.app_icon`.
//!
//! The window icon is set through winit (X11 `_NET_WM_ICON`, Windows, macOS), so it can change at
//! runtime. On Wayland the compositor takes the icon from `axion.desktop` via the app id and
//! winit has no per-window icon: it stays the installed (light) tile there. See `docs/app-icon.md`.

use axion_config::AppIconStyle;
use winit::window::{Icon, Window, WindowAttributes};

/// 256 px light tile (the default app icon).
static LIGHT_PNG: &[u8] = include_bytes!("../../../assets/icons/hicolor/256x256/apps/axion.png");
/// 256 px dark tile.
static DARK_PNG: &[u8] = include_bytes!("../../../assets/icons/axion-dark-256.png");

/// Which tile is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Light,
    Dark,
}

impl Variant {
    /// The tile for the setting and the effective appearance of the chrome (`dark`).
    pub fn pick(style: AppIconStyle, dark: bool) -> Self {
        match style {
            AppIconStyle::Light => Self::Light,
            AppIconStyle::Dark => Self::Dark,
            AppIconStyle::Auto if dark => Self::Dark,
            AppIconStyle::Auto => Self::Light,
        }
    }

    /// The tile before the appearance is known (window creation): `auto` starts with the light
    /// (installed) one and is corrected as soon as the theme is resolved.
    pub fn startup(style: AppIconStyle) -> Self {
        Self::pick(style, false)
    }

    fn png(self) -> &'static [u8] {
        match self {
            Self::Light => LIGHT_PNG,
            Self::Dark => DARK_PNG,
        }
    }
}

/// The window icon, or `None` if the embedded PNG cannot be decoded.
pub fn window_icon(variant: Variant) -> Option<Icon> {
    let img = image(variant)?;
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).inspect_err(|e| tracing::warn!("app icon: {e}")).ok()
}

/// `attributes` with the app icon: the window icon everywhere, and on Windows also the large
/// (taskbar, Alt+Tab) icon: winit's window icon only sets the small one there.
pub fn with_icon(attributes: WindowAttributes, variant: Variant) -> WindowAttributes {
    let attributes = attributes.with_window_icon(window_icon(variant));
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attributes.with_taskbar_icon(window_icon(variant))
    };
    attributes
}

/// Changes the icon of a shown window (see [`with_icon`]).
pub fn set_icon(window: &Window, variant: Variant) {
    window.set_window_icon(window_icon(variant));
    #[cfg(windows)]
    {
        use winit::platform::windows::WindowExtWindows;
        window.set_taskbar_icon(window_icon(variant));
    }
}

/// The same artwork as pixels (the first-run introduction and the About page show it).
pub fn image(variant: Variant) -> Option<image::RgbaImage> {
    image::load_from_memory_with_format(variant.png(), image::ImageFormat::Png)
        .inspect_err(|e| tracing::warn!("app icon: {e}"))
        .ok()
        .map(|img| img.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_embedded_icons_decode() {
        for v in [Variant::Light, Variant::Dark] {
            assert!(window_icon(v).is_some(), "{v:?}");
            assert_eq!(image(v).expect("decodes").dimensions(), (256, 256), "{v:?}");
        }
    }

    #[test]
    fn the_variant_follows_the_setting_and_the_theme() {
        assert_eq!(Variant::pick(AppIconStyle::Auto, false), Variant::Light);
        assert_eq!(Variant::pick(AppIconStyle::Auto, true), Variant::Dark);
        for dark in [false, true] {
            assert_eq!(Variant::pick(AppIconStyle::Light, dark), Variant::Light);
            assert_eq!(Variant::pick(AppIconStyle::Dark, dark), Variant::Dark);
        }
        assert_eq!(Variant::startup(AppIconStyle::Auto), Variant::Light);
        assert_eq!(Variant::startup(AppIconStyle::Dark), Variant::Dark);
    }

    /// Both tiles are rounded squares with a clear margin: transparent corners, opaque tile
    /// centre. The default is the light one.
    #[test]
    fn tiles_have_clear_corners_and_the_right_ground() {
        let light = image(Variant::Light).expect("light");
        let dark = image(Variant::Dark).expect("dark");
        for img in [&light, &dark] {
            let (w, h) = img.dimensions();
            assert_eq!(img.get_pixel(0, 0)[3], 0);
            assert_eq!(img.get_pixel(w - 1, h - 1)[3], 0);
            // Just inside the tile's left edge, clear of the glyph.
            assert!(img.get_pixel(w / 16 + 6, h / 2)[3] > 250);
        }
        let ground = |img: &image::RgbaImage| img.get_pixel(img.width() / 16 + 6, img.height() / 2)[0];
        assert!(ground(&light) > 200, "light tile is light");
        assert!(ground(&dark) < 80, "dark tile is dark");
        if let Some(path) = std::env::var_os("AXION_ICON_DUMP") {
            dark.save(path).expect("dump");
        }
    }
}
