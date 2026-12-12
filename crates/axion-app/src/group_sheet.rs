//! The sheet that names a tab group and picks its colour and icon (a new group, Rename Group or
//! Change Icon): its state. The kit draws it (`browser/screens/group.rs`).

use crate::tabs::{GroupColor, GroupIcon};

/// A click in the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupSheetAction {
    Save,
    Cancel,
    Color(GroupColor),
    Icon(GroupIcon),
}

/// What the sheet is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupSheetPurpose {
    /// A new group, with the tab (by view) in it, or empty (it comes up with a fresh tab).
    New(Option<axion_engine::ViewId>),
    /// Renames (and recolours) this group.
    Edit(u32),
}

pub struct GroupSheet {
    purpose: Option<GroupSheetPurpose>,
    /// What the name field holds (the kit edits it).
    name: String,
    color: GroupColor,
    icon: GroupIcon,
    /// Opened by Change Icon (its title says so).
    for_icon: bool,
}

impl Default for GroupSheet {
    fn default() -> Self {
        Self {
            purpose: None,
            name: String::new(),
            color: GroupColor::Blue,
            icon: GroupIcon::DEFAULT,
            for_icon: false,
        }
    }
}

impl GroupSheet {
    pub fn is_open(&self) -> bool {
        self.purpose.is_some()
    }

    pub fn purpose(&self) -> Option<GroupSheetPurpose> {
        self.purpose
    }

    /// Opens for `purpose` with `name`, `color` and `icon`; `for_icon`: from Change Icon.
    pub fn open(
        &mut self,
        purpose: GroupSheetPurpose,
        name: &str,
        color: GroupColor,
        icon: GroupIcon,
        for_icon: bool,
    ) {
        self.purpose = Some(purpose);
        name.clone_into(&mut self.name);
        self.color = color;
        self.icon = icon;
        self.for_icon = for_icon;
    }

    pub fn icon(&self) -> GroupIcon {
        self.icon
    }

    pub fn set_icon(&mut self, icon: GroupIcon) {
        self.icon = icon;
    }

    /// Opened by Change Icon.
    pub fn for_icon(&self) -> bool {
        self.for_icon
    }

    pub fn close(&mut self) {
        self.purpose = None;
    }

    pub fn color(&self) -> GroupColor {
        self.color
    }

    pub fn set_color(&mut self, color: GroupColor) {
        self.color = color;
    }

    /// The name typed, trimmed (may be empty: the group is then shown as untitled).
    pub fn name(&self) -> String {
        self.name.trim().to_owned()
    }

    /// The name field's text as it is (for the kit).
    pub fn raw_name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, text: &str) {
        if text != self.name {
            text.clone_into(&mut self.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_trimmed_and_closing_forgets_the_purpose() {
        let mut sheet = GroupSheet::default();
        sheet.open(GroupSheetPurpose::Edit(3), "Work", GroupColor::Blue, GroupIcon::DEFAULT, false);
        sheet.set_name("  Travel ");
        sheet.set_color(GroupColor::ALL[2]);
        sheet.set_icon(GroupIcon::ALL[8]);
        assert_eq!(sheet.name(), "Travel");
        assert_eq!(sheet.color(), GroupColor::ALL[2]);
        assert_eq!(sheet.icon(), GroupIcon::ALL[8]);
        sheet.close();
        assert!(!sheet.is_open() && sheet.purpose().is_none());
    }
}
