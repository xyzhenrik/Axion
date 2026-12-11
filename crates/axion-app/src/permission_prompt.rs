//! The permission prompt under the address field ("discord.com wants to: use your
//! microphone"), its screen picker, and the popover of the address field's recording indicator
//! (what the tab records, with Stop buttons), as data: what is shown and what was picked. The
//! kit draws them (`browser/screens/permission.rs`); the model behind them is
//! `crate::permissions`.

use axion_compositor::Icon;
use axion_config::Color;
use axion_engine::{PermissionId, PermissionKind, ViewId};

use crate::home::Image;
use crate::permissions::{Capture, Request};

/// Most source cards the picker lists.
pub const MAX_SOURCES: usize = 64;

/// The indicator colours: microphone orange, camera green, screen red (as the desktop's own
/// recording indicators).
pub const MICROPHONE_COLOR: Color = Color::rgb(0xFF9500);
pub const CAMERA_COLOR: Color = Color::rgb(0x30B650);
pub const SCREEN_COLOR: Color = Color::rgb(0xFF3B30);

/// The icon of a kind.
pub fn kind_icon(kind: PermissionKind) -> Icon {
    match kind {
        PermissionKind::Microphone => Icon::Microphone,
        PermissionKind::Camera => Icon::Camera,
        PermissionKind::ScreenShare | PermissionKind::ScreenAudio => Icon::Screen,
        PermissionKind::Notifications => Icon::Bell,
        PermissionKind::Geolocation => Icon::Location,
        PermissionKind::Clipboard => Icon::Clipboard,
        PermissionKind::AutomaticDownloads => Icon::Download,
        PermissionKind::LocalNetwork => Icon::Globe,
        PermissionKind::LocalFonts => Icon::Note,
        PermissionKind::Midi => Icon::Media,
        _ => Icon::Lock,
    }
}

/// The most telling thing the tab records: what the indicator shows (screen, camera, microphone).
pub fn capture_icon(capture: Capture) -> Option<(Icon, Color)> {
    if capture.screen {
        Some((Icon::Screen, SCREEN_COLOR))
    } else if capture.camera {
        Some((Icon::Camera, CAMERA_COLOR))
    } else if capture.microphone {
        Some((Icon::Microphone, MICROPHONE_COLOR))
    } else {
        None
    }
}

/// One screen or window offered in the picker.
#[derive(Clone)]
pub struct PickerSource {
    pub name: String,
    pub screen: bool,
    pub image: Option<Image>,
}

/// What the screen picker (a permission prompt that lists sources) shows.
#[derive(Clone)]
pub struct PickerData {
    pub sources: Vec<PickerSource>,
    /// The page also asked for the computer's sound.
    pub audio_asked: bool,
    /// Thumbnail size (logical px).
    pub thumbnail: (f32, f32),
}

/// The picker's choices while it is shown.
pub struct Picker {
    pub data: PickerData,
    pub selected: usize,
    pub audio: bool,
}

/// The prompt: the request shown (the oldest of the shown tab), and the picker's state.
#[derive(Default)]
pub struct PermissionPrompt {
    request: Option<Request>,
    /// The desktop asks which screen to share next (else the whole screen is shared).
    desktop_picker: bool,
    picker: Option<Picker>,
}

impl PermissionPrompt {
    /// The request shown.
    pub fn shown(&self) -> Option<(ViewId, PermissionId)> {
        self.request.as_ref().map(|r| (r.view, r.id))
    }

    pub fn is_open(&self) -> bool {
        self.request.is_some()
    }

    pub fn request(&self) -> Option<&Request> {
        self.request.as_ref()
    }

    pub fn desktop_picker(&self) -> bool {
        self.desktop_picker
    }

    pub fn picker(&self) -> Option<&Picker> {
        self.picker.as_ref()
    }

    /// Shows `request` (its picker's choices start fresh only when it is another one).
    pub fn show(&mut self, request: &Request, desktop_picker: bool, sources: Option<PickerData>) {
        if self.shown().is_some_and(|s| s == (request.view, request.id)) {
            return;
        }
        self.picker = sources.map(|data| Picker { data, selected: 0, audio: true });
        self.request = Some(request.clone());
        self.desktop_picker = desktop_picker;
    }

    /// Closes it (answered, or its tab is no longer shown).
    pub fn hide(&mut self) {
        self.request = None;
        self.picker = None;
    }

    /// The picker's card `i` was clicked.
    pub fn select_source(&mut self, i: usize) {
        if let Some(p) = &mut self.picker
            && i < p.data.sources.len()
        {
            p.selected = i;
        }
    }

    /// The picker's sound row was clicked.
    pub fn toggle_audio(&mut self) {
        if let Some(p) = &mut self.picker {
            p.audio = !p.audio;
        }
    }

    /// The picked source (index) and whether the sound is shared too; `None` unless this is
    /// the screen picker with something to pick.
    pub fn picked(&self) -> Option<(usize, bool)> {
        let p = self.picker.as_ref()?;
        (!p.data.sources.is_empty()).then_some((p.selected, p.audio && p.data.audio_asked))
    }
}

/// What a click in the capture popover asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureAction {
    Stop(PermissionKind),
    StopAll,
}

/// The kinds the capture popover lists, in its order.
pub const CAPTURE_KINDS: [PermissionKind; 3] =
    [PermissionKind::Microphone, PermissionKind::Camera, PermissionKind::ScreenShare];

/// The popover of the address field's recording indicator: the tab it is about while open.
#[derive(Default)]
pub struct CapturePopover {
    view: Option<ViewId>,
}

impl CapturePopover {
    pub fn is_open(&self) -> bool {
        self.view.is_some()
    }

    /// The tab it is about while open.
    pub fn view(&self) -> Option<ViewId> {
        self.view
    }

    /// Opens for `view` (closes when it records nothing).
    pub fn open(&mut self, view: ViewId, capture: Capture) {
        self.view = capture.any().then_some(view);
    }

    pub fn close(&mut self) {
        self.view = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_indicator_shows_the_most_telling_capture() {
        let all = Capture { microphone: true, camera: true, screen: true };
        assert_eq!(capture_icon(all), Some((Icon::Screen, SCREEN_COLOR)));
        let call = Capture { microphone: true, camera: true, screen: false };
        assert_eq!(capture_icon(call), Some((Icon::Camera, CAMERA_COLOR)));
        let voice = Capture { microphone: true, ..Capture::default() };
        assert_eq!(capture_icon(voice), Some((Icon::Microphone, MICROPHONE_COLOR)));
        assert_eq!(capture_icon(Capture::default()), None);
    }
}
