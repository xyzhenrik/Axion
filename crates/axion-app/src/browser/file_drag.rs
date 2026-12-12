//! Dragging a finished download out of the window: its row in the downloads popover or sheet
//! (`browser/screens/downloads.rs`) is a kit drag source; once the press moved past the drag
//! threshold the system drag of the file starts (`crate::platform::dragout`, copy only).

use super::*;
use crate::dragimage::{FileSpec, render_file};

impl Browser {
    /// Starts the system drag of `path` while the button is still held. Returns whether the
    /// system took it.
    pub(super) fn drag_download_out(&mut self, path: PathBuf) -> bool {
        if !self.config.downloads.drag_out || self.is_locked() {
            return false;
        }
        // Gone since the list was read: nothing to drag.
        if !path.is_file() || self.drag_out.is_none() {
            return false;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let icon = crate::file_icons::FileIcon::of(&name, "").rgba();
        let image = render_file(
            &FileSpec {
                name: &name,
                icon: icon.as_ref(),
                scale: self.scale().ceil() as u32,
                opacity: self.config.tabs.drag_out_image_opacity,
                dark: self.dark,
                font_family: self.ui.theme().font_family(),
            },
            &mut self.ui.fonts(),
        );
        let Some(drag_out) = &mut self.drag_out else { return false };
        if !drag_out.start(Payload::Files(vec![path.clone()]), Some(image)) {
            tracing::debug!("file drag out: the system refused the drag");
            return false;
        }
        tracing::info!(path = %path.display(), "file drag out started");
        // The outcome is of no interest: the file stays where it is either way.
        self.dragged_out = None;
        // The system has the pointer now: the button-up never reaches the window, so the kit
        // lets go of the press here (no click comes of it).
        let p = self.pointer.unwrap_or_default();
        self.kit.button(axion_kit::PointerButton::Primary, false, p, false);
        self.pointer_captured_by_ui = false;
        self.leave_page();
        true
    }
}
