//! Content settings (what a site may do) and browser preferences, as the browser hands them to
//! the engine. Permissions that ask the user (microphone, location...) are in `permission`.

/// What a site's content setting decides. Each maps to one Chromium content setting type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentKind {
    Javascript,
    Images,
    Popups,
    Autoplay,
    /// Insecure (http) scripts and frames in a secure page.
    InsecureContent,
    Cookies,
}

impl ContentKind {
    pub const ALL: [ContentKind; 6] = [
        ContentKind::Javascript,
        ContentKind::Images,
        ContentKind::Popups,
        ContentKind::Autoplay,
        ContentKind::InsecureContent,
        ContentKind::Cookies,
    ];
}

/// A content setting's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentValue {
    Allow,
    Block,
    /// Chromium's own default again (the site's own choice is removed).
    Default,
}

impl ContentValue {
    /// `Some(true)` allows, `Some(false)` blocks, `None` is the default.
    pub fn from_choice(choice: Option<bool>) -> Self {
        match choice {
            Some(true) => ContentValue::Allow,
            Some(false) => ContentValue::Block,
            None => ContentValue::Default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_map_to_values() {
        assert_eq!(ContentValue::from_choice(Some(true)), ContentValue::Allow);
        assert_eq!(ContentValue::from_choice(Some(false)), ContentValue::Block);
        assert_eq!(ContentValue::from_choice(None), ContentValue::Default);
        assert_eq!(ContentKind::ALL.len(), 6);
    }
}
