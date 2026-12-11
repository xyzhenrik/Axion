//! Other names for some icons, kept as associated constants so call sites can use the name that
//! reads best where they are (`Icon::Back` is `Icon::ChevronLeft`), plus the table of them.

use crate::Icon;

macro_rules! aliases {
    ($($(#[$doc:meta])* $alias:ident => $icon:ident,)*) => {
        #[allow(non_upper_case_globals)]
        impl Icon {
            $($(#[$doc])* pub const $alias: Icon = Icon::$icon;)*
        }

        /// Every alias with the icon it names.
        pub const ALIASES: &[(&str, Icon)] = &[$((stringify!($alias), Icon::$alias),)*];
    };
}

aliases! {
    Back => ChevronLeft,
    Forward => ChevronRight,
    CaretLeft => ChevronLeft,
    CaretRight => ChevronRight,
    CaretDown => ChevronDown,
    CaretUp => ChevronUp,
    CaretUpDown => ChevronUpDown,
    Stop => TabClose,
    Close => TabClose,
    Overview => TabOverview,
    Download => DownloadCircle,
    ArrowClockwise => Reload,
    MagnifyingGlass => Search,
    DotsThree => More,
    Menu => List,
    House => Home,
    User => Person,
    PushPin => Pin,
    EyeSlash => EyeOff,
    BookOpen => Book,
    BookmarkSimple => Bookmark,
    PuzzlePiece => Extensions,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_name_other_icons() {
        for (alias, icon) in ALIASES {
            assert!(Icon::ALL.contains(icon), "{alias} -> {icon:?} is not generated");
            assert!(Icon::ALL.iter().all(|i| format!("{i:?}") != *alias), "{alias} is also an icon");
        }
    }
}
