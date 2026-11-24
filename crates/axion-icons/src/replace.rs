//! The old (Lucide era) icon names, kept as associated constants so existing call sites compile
//! unchanged (`Icon::Back` is `Icon::CaretLeft`), plus the table of every old name.

use crate::Icon;

macro_rules! legacy {
    ($($(#[$doc:meta])* $old:ident => $new:ident,)*) => {
        #[allow(non_upper_case_globals)]
        impl Icon {
            $($(#[$doc])* pub const $old: Icon = Icon::$new;)*
        }

        /// Every old icon name that is not itself a Phosphor name, with its replacement.
        pub const LEGACY: &[(&str, Icon)] = &[$((stringify!($old), Icon::$old),)*];
    };
}

legacy! {
    Back => CaretLeft,
    Forward => CaretRight,
    Sidebar => SidebarSimple,
    Shield => ShieldCheck,
    Reload => ArrowClockwise,
    Stop => X,
    Close => X,
    Extensions => PuzzlePiece,
    Overview => SquaresFour,
    TabGroup => StackSimple,
    NewTabGroup => FolderSimplePlus,
    Bookmark => BookmarkSimple,
    History => ClockCounterClockwise,
    Media => MusicNotes,
    Search => MagnifyingGlass,
    Share => Export,
    Fullscreen => ArrowsOutSimple,
    ExitFullscreen => ArrowsInSimple,
    Volume => SpeakerHigh,
    Muted => SpeakerX,
    Settings => SlidersHorizontal,
    More => DotsThree,
    Lock => LockSimple,
    LockOpen => LockSimpleOpen,
    ChevronDown => CaretDown,
    ChevronUp => CaretUp,
    ChevronRight => CaretRight,
    ChevronUpDown => CaretUpDown,
    Menu => List,
    ZoomIn => MagnifyingGlassPlus,
    ZoomOut => MagnifyingGlassMinus,
    Book => BookOpen,
    Glasses => Eyeglasses,
    Captions => ClosedCaptioning,
    /// Ten seconds back in the player. Phosphor has no numbered arrows and
    /// `arrow-counter-clockwise` would clash with reload and history, so the transport glyph.
    SkipBack => Rewind,
    /// Ten seconds forward in the player (see `SkipBack`).
    SkipForward => FastForward,
    Download => DownloadSimple,
    Folder => FolderSimple,
    Card => CreditCard,
    EyeOff => EyeSlash,
    Home => House,
    Pencil => PencilSimple,
    Pin => PushPin,
    /// Connection bypassed: Phosphor has no globe with a lock, the simple globe stands in.
    GlobeLock => GlobeSimple,
    Person => User,
    PersonAdd => UserPlus,
    PlaylistAdd => ListPlus,
    TextSize => TextAa,
    Sort => ArrowsDownUp,
    Previous => SkipBack,
    Next => SkipForward,
    Screen => Monitor,
    Location => MapPin,
    LoaderCircle => CircleNotch,
    Network => ShareNetwork,
    WifiOff => WifiSlash,
    Route => Path,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Lucide name the old set had maps to a generated icon, and the table lists all
    /// 88 of them (names Phosphor shares are the same variant).
    #[test]
    fn every_old_name_has_a_replacement() {
        const SAME_NAME: [&str; 27] = [
            "Plus",
            "Gear",
            "Pause",
            "Play",
            "Check",
            "File",
            "Key",
            "Copy",
            "Eye",
            "Trash",
            "Minus",
            "Globe",
            "Moon",
            "Shuffle",
            "Repeat",
            "Code",
            "Camera",
            "Bell",
            "Clipboard",
            "Info",
            "Hand",
            "Gauge",
            "Note",
            "Playlist",
            "Translate",
            "Microphone",
            "Warning",
        ];
        let named = |n: &str| Icon::ALL.iter().any(|i| format!("{i:?}") == n);
        assert!(SAME_NAME.iter().all(|n| named(n)));
        for (old, new) in LEGACY {
            assert!(Icon::ALL.contains(new), "{old} -> {new:?} is not generated");
        }
        // 56 renamed + 26 same-name + PictureInPicture + the four window glyphs = 89 old names.
        assert_eq!(LEGACY.len() + SAME_NAME.len() + 1 + 4, 89);
    }
}
