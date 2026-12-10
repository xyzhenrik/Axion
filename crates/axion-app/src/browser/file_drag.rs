//! Dragging a finished download out of the window: a press on its row (in the toolbar's
//! popover, the Downloads sheet or the sidebar) that moves further than `tabs.drag_threshold`
//! becomes a system drag of the file (`crate::platform::dragout`).

use super::*;
use crate::downloads_popover::DownloadsAction;
use crate::dragimage::{FileSpec, render_file};
use crate::list_sheet::Click;
use axion_ui::taffy::prelude::NodeId;

impl Browser {
    /// The left button went down: remember the file if it hit a download's row (not one of the
    /// row's own buttons).
    pub(super) fn press_download_row(&mut self, p: Vec2) {
        self.file_press = None;
        if !self.config.downloads.drag_out || self.is_locked() {
            return;
        }
        let Some(node) = self.ui.pressed_action() else { return };
        self.file_press = self.download_row_file(node).map(|path| (path, p));
    }

    fn download_row_file(&self, node: NodeId) -> Option<PathBuf> {
        let action = self.ui.widget(node)?.action?;
        if let Some(DownloadsAction::Open(i)) = self.downloads_popover.action(action) {
            return self.downloads.row_file(List::Popover, i);
        }
        // While selecting, a press picks rows.
        if self.downloads_sheet.is_open()
            && !self.downloads_sheet.is_selecting()
            && let Some(Click::Open(i)) = self.downloads_sheet.click(&self.ui, action, self.pointer)
        {
            return self.downloads.row_file(List::Panel, i);
        }
        if self.panel.is_some_and(|(panel, _)| panel == Panel::Downloads)
            && let Some(ChromeAction::OpenPanelItem(i)) = ChromeAction::from_id(action)
        {
            return self.downloads.row_file(List::Panel, i);
        }
        None
    }

    /// The pointer moved to `p` with a download's row held: past the threshold the system takes
    /// over. Returns whether it did.
    pub(super) fn drag_file_out(&mut self, p: Vec2) -> bool {
        let threshold = self.config.tabs.drag_threshold.max(0.0);
        if self.file_press.as_ref().is_none_or(|(_, from)| from.distance(p) < threshold) {
            return false;
        }
        let Some((path, _)) = self.file_press.take() else { return false };
        // Gone since the press: nothing to drag.
        if !path.exists() || self.drag_out.is_none() {
            return false;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let image = render_file(
            &FileSpec {
                name: &name,
                scale: self.scale().ceil() as u32,
                opacity: self.config.tabs.drag_out_image_opacity,
                dark: self.dark,
                font_family: self.ui.theme().font_family(),
            },
            &mut self.ui.fonts(),
        );
        let Some(drag_out) = &mut self.drag_out else { return false };
        if !drag_out.start(Payload::Files(vec![path]), Some(image)) {
            tracing::debug!("file drag out: the system refused the drag");
            return false;
        }
        // The outcome is of no interest: the file stays where it is either way.
        self.dragged_out = None;
        // The press became a drag: no click comes of it, and the button-up never arrives.
        self.ui.cancel_press();
        self.pointer_captured_by_ui = false;
        let _ = self.ui.handle(UiInput::PointerUp);
        self.leave_page();
        true
    }
}
