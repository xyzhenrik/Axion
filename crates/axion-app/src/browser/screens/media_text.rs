//! Media titles in lists and players: the cleaned title (`axion_media::release`) cut with an
//! ellipsis to one or two lines of the room it has, so a long file name never runs over its
//! neighbours. The full text goes into the tooltip of the row or card that shows it.

use axion_kit::{TextRole, Ui};

/// A title split for display: the cleaned name and its second line ("Season 1, Episode 11";
/// empty when the name gave nothing more).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MediaTitle {
    pub title: String,
    pub secondary: String,
    /// The text as it came (the tooltip).
    pub full: String,
}

impl MediaTitle {
    pub(crate) fn new(raw: &str) -> Self {
        let (title, secondary) = axion_media::release::display(raw);
        Self { title, secondary, full: raw.trim().to_owned() }
    }

    /// "Season 1, Episode 11 - Site", or whichever of the two there is.
    pub(crate) fn secondary_with(&self, site: &str) -> String {
        match (self.secondary.is_empty(), site.is_empty()) {
            (true, _) => site.to_owned(),
            (false, true) => self.secondary.clone(),
            (false, false) => format!("{} - {site}", self.secondary),
        }
    }
}

/// `text` as it fits `lines` lines `room` pt wide: whole, or cut at a character with "…" after
/// it. One line never wraps; more lines wrap at words.
pub(crate) fn clamped<M>(
    ui: &mut Ui<M>,
    text: &str,
    role: TextRole,
    emphasized: bool,
    room: f32,
    lines: usize,
) -> String {
    if lines <= 1 || room <= 0.0 {
        return super::tab_bar::ellipsized(ui, text, role, emphasized, room.max(0.0));
    }
    let line = ui.measure_text("Ag", role, emphasized, None)[1].max(1.0);
    let limit = line * lines as f32 + 0.5;
    let fits = |ui: &mut Ui<M>, s: &str| ui.measure_text(s, role, emphasized, Some(room))[1] <= limit;
    if fits(ui, text) {
        return text.to_owned();
    }
    const ELLIPSIS: char = '…';
    let cuts: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    let cut_at = |n: usize| format!("{}{ELLIPSIS}", text[..cuts[n]].trim_end());
    let (mut lo, mut hi) = (0usize, cuts.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(ui, &cut_at(mid - 1)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 { ELLIPSIS.to_string() } else { cut_at(lo - 1) }
}

/// The width (pt) the node being built in had last frame: the room of a label added now. `None`
/// on the first frame (a frame is asked for, the label clips meanwhile).
pub(crate) fn room<M>(ui: &mut Ui<M>) -> Option<f32> {
    let key = ui.parent_key();
    let room = ui.rect_of(key).map(|r| r.w).filter(|w| *w > 1.0);
    if room.is_none() {
        ui.invalidate();
    }
    room
}

/// How much narrower (pt) than its room a fitted text is cut (layout rounding).
const FIT_SLACK: f32 = 2.0;

/// `text` fitted to the room of the node being built: `lines` lines, an ellipsis at the end.
pub(crate) fn fit<M>(ui: &mut Ui<M>, text: &str, role: TextRole, emphasized: bool, lines: usize) -> String {
    match room(ui) {
        // A little short of the room: a text measured to fit exactly may still wrap in layout.
        Some(w) => clamped(ui, text, role, emphasized, w - FIT_SLACK, lines),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};
    use axion_kit::{FrameInfo, KitTheme};

    use super::*;

    #[test]
    fn titles_split_and_keep_the_full_text() {
        let t = MediaTitle::new("Magic.Repo.Man.S01E11.German.Subbed.1080p.AAC.WebRip.x264-GSD.mp4");
        assert_eq!(t.title, "Magic Repo Man");
        assert_eq!(t.secondary, "Season 1, Episode 11");
        assert_eq!(t.secondary_with("aniworld.to"), "Season 1, Episode 11 - aniworld.to");
        assert!(t.full.ends_with(".mp4"));
        let plain = MediaTitle::new("Never Gonna Give You Up");
        assert_eq!(plain.secondary_with("YouTube"), "YouTube");
    }

    #[test]
    fn long_titles_are_cut_to_their_lines() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        ui.frame(FrameInfo { viewport: [400.0, 200.0], scale: 1.0, time: 0.0 }, |_| {});
        let long = "Magic.Repo.Man.S01E11.German.Subbed.1080p.AAC.WebRip.x264-GSD.mp4 and some more words";
        let role = TextRole::Body;
        let line = ui.measure_text("Ag", role, false, None)[1];
        for lines in [1, 2] {
            let cut = clamped(&mut ui, long, role, false, 120.0, lines);
            assert!(cut.ends_with('…'), "{cut}");
            let size = ui.measure_text(&cut, role, false, if lines == 1 { None } else { Some(120.0) });
            assert!(size[1] <= line * lines as f32 + 0.5, "{lines}: {cut} {size:?}");
            if lines == 1 {
                assert!(size[0] <= 120.5, "{cut} {size:?}");
            }
        }
        assert_eq!(clamped(&mut ui, "Short", role, false, 120.0, 2), "Short");
    }
}
