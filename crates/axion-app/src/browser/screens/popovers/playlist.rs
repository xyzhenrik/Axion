//! Add to Playlist, from the Playlist button in the address field: the videos of the page
//! (usually one) with "Add" and, when the video is a plain file, "Add and Download". For a video
//! already saved it offers "Open Playlist" and "Remove".

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Icon, TextRole, Ui};

use super::{Msg, ScreenMsg, content, header, note, separator};

const WIDTH: f32 = 300.0;
/// Videos offered at most.
pub(crate) const MAX_VIDEOS: usize = 4;

/// One video of the page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VideoInfo {
    pub title: String,
    /// "Example.com · 12:05".
    pub subtitle: String,
    /// It is a plain file that can be saved for offline use.
    pub can_download: bool,
    /// Why it can't be (shown instead of the download button).
    pub note: Option<String>,
    /// It is in the Playlist already.
    pub added: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Add { video: usize, download: bool },
    Remove(usize),
    OpenPlaylist,
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, videos: &[VideoInfo]) {
    let any_added = videos.iter().any(|v| v.added);
    content(ui, WIDTH, |ui| {
        let icon = if any_added { Icon::Playlist } else { Icon::PlaylistAdd };
        let title =
            if any_added && videos.len() == 1 { tr("In your Playlist") } else { tr("Add to Playlist") };
        header(ui, icon, ColorRole::Accent.into(), title, None);
        for (i, v) in videos.iter().take(MAX_VIDEOS).enumerate() {
            let i32 = i as u32;
            separator(ui, ("line", i32));
            ui.column(("video", i32), |ui| {
                ui.label(&v.title).emphasized().shrink(1.0);
                ui.label(&v.subtitle).text_role(TextRole::Subheadline).secondary().shrink(1.0);
                if let (Some(text), false) = (&v.note, v.added) {
                    note(ui, text);
                }
                ui.row("buttons", |ui| {
                    ui.spacer();
                    let click = |a: Action| ScreenMsg::Popover(Msg::Playlist(a));
                    if v.added {
                        ui.button("remove").label(tr("Remove")).on_click(click(Action::Remove(i)));
                        ui.button("open").label(tr("Open Playlist")).on_click(click(Action::OpenPlaylist));
                    } else {
                        let add = ui.button("add").label(tr("Add"));
                        let add = if v.can_download { add } else { add.default_button() };
                        add.on_click(click(Action::Add { video: i, download: false }));
                        if v.can_download {
                            ui.button("download")
                                .label(tr("Add and Download"))
                                .default_button()
                                .on_click(click(Action::Add { video: i, download: true }));
                        }
                    }
                })
                .gap(8.0)
                .align(Align::Center);
            })
            .gap(4.0);
        }
    });
}
