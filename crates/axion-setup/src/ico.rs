//! A Windows icon file (`.ico`) made of PNG images, which Windows Vista and later read: the
//! Start-menu shortcut, the uninstall entry and the handlers show Axion's icon from it
//! (`axion.exe` carries no icon resource).

/// The icon images the setup carries (the hicolor set the Linux build installs).
pub const SIZES: [(u32, &[u8]); 6] = [
    (16, include_bytes!("../../../assets/icons/hicolor/16x16/apps/axion.png")),
    (24, include_bytes!("../../../assets/icons/hicolor/24x24/apps/axion.png")),
    (32, include_bytes!("../../../assets/icons/hicolor/32x32/apps/axion.png")),
    (48, include_bytes!("../../../assets/icons/hicolor/48x48/apps/axion.png")),
    (64, include_bytes!("../../../assets/icons/hicolor/64x64/apps/axion.png")),
    (256, include_bytes!("../../../assets/icons/hicolor/256x256/apps/axion.png")),
];

/// The `.ico` bytes for PNG `images` (`(size in px, png)`, at most 256 px).
pub fn from_pngs(images: &[(u32, &[u8])]) -> Vec<u8> {
    let count = images.len() as u16;
    let mut out = Vec::new();
    // ICONDIR: reserved, type 1 (icon), count.
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * u32::from(count);
    for (size, png) in images {
        // ICONDIRENTRY: width and height (0 = 256), colours, reserved, planes, bit count,
        // bytes, offset.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        out.extend_from_slice(png);
    }
    out
}

/// Axion's icon file.
pub fn axion() -> Vec<u8> {
    from_pngs(&SIZES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_directory_points_at_each_png() {
        let ico = from_pngs(&[(16, b"\x89PNGsmall"), (256, b"\x89PNGlarge!")]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        // First entry: 16 x 16, 9 bytes at 6 + 2 * 16.
        assert_eq!(&ico[6..8], &[16, 16]);
        assert_eq!(u32::from_le_bytes(ico[14..18].try_into().expect("len")), 9);
        assert_eq!(u32::from_le_bytes(ico[18..22].try_into().expect("off")), 38);
        // Second entry: 256 is written as 0.
        assert_eq!(&ico[22..24], &[0, 0]);
        assert_eq!(u32::from_le_bytes(ico[34..38].try_into().expect("off")), 47);
        assert_eq!(&ico[38..47], b"\x89PNGsmall");
        assert_eq!(&ico[47..], b"\x89PNGlarge!");
    }

    #[test]
    fn the_carried_images_are_pngs() {
        for (size, png) in SIZES {
            assert!(png.starts_with(b"\x89PNG"), "{size}");
        }
        assert!(axion().len() > 6 + 16 * SIZES.len());
    }
}
