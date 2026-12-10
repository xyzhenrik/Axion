//! The old (Lucide era) icon names, kept as associated constants so existing call sites compile
//! unchanged (`Icon::Back` is `Icon::ChevronLeft`), plus the table of every old name. Old names
//! that are now the name of one of our own glyphs (`Sidebar`, `Reload`, ...) need no entry.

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
    Back => ChevronLeft,
    Forward => ChevronRight,
    Stop => TabClose,
    Close => TabClose,
    Extensions => PuzzlePiece,
    Overview => TabOverview,
    TabGroup => StackSimple,
    NewTabGroup => FolderSimplePlus,
    Bookmark => BookmarkSimple,
    History => ClockCounterClockwise,
    Media => MusicNotes,
    Fullscreen => ArrowsOutSimple,
    ExitFullscreen => ArrowsInSimple,
    Volume => SpeakerHigh,
    Muted => SpeakerX,
    Settings => SlidersHorizontal,
    More => DotsThree,
    Lock => LockSimple,
    LockOpen => LockSimpleOpen,
    ChevronUp => CaretUp,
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
    Download => DownloadCircle,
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

    /// Every Lucide name the old set had is still an `Icon`: either a table entry or a variant
    /// of the same name.
    #[test]
    fn every_old_name_has_a_replacement() {
        const SAME_NAME: [&str; 35] = [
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
            "PictureInPicture",
            "Sidebar",
            "Shield",
            "Reload",
            "Search",
            "Share",
            "ChevronDown",
            "ChevronRight",
        ];
        let named = |n: &str| Icon::ALL.iter().any(|i| format!("{i:?}") == n);
        assert!(SAME_NAME.iter().all(|n| named(n)), "a name is gone");
        for (old, new) in LEGACY {
            assert!(Icon::ALL.contains(new), "{old} -> {new:?} is not generated");
        }
        // The renamed and same-name ones plus the four old window glyphs are the 89 old names.
        assert_eq!(LEGACY.len() + SAME_NAME.len() + 4, 89);
    }
}
