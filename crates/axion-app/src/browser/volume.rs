//! The tab media popover: the speaker in the address field opens a slider for the tab's volume
//! and a row for every function the page's own player offers (quality, captions, audio, speed;
//! see `screens::popovers::volume`). It is what makes those reachable where Axion's own player
//! does not take over (trusted sites such as YouTube keep their player, also in fullscreen):
//! the speaker shows on any tab whose player offers one of them, and the `media_menu` key opens
//! the same popover as a overlay while the address bar is hidden. The slider sets the
//! volume of every media element of the page through the media bridge; the speaker inside
//! mutes the tab; the rows send the same bridge commands the fullscreen player's menus do.

use super::*;
use crate::player::{MenuKind, current_label, menu_rows, offered_menus};
use super::screens::popovers::{Kind as PopoverKind, VolumeEntry, VolumeState};
use axion_media::PageMedia;

/// Whether the page's main player offers anything to choose (see [`offered_menus`]), with
/// `media.tab_media_menu` on.
pub(super) fn page_offers(enabled: bool, media: Option<&PageMedia>) -> bool {
    enabled && media.and_then(PageMedia::primary).is_some_and(|p| !offered_menus(p).is_empty())
}

impl Browser {
    /// The active tab's player offers something to choose: the speaker shows although the tab is
    /// silent.
    pub(super) fn tab_media_offers(&self) -> bool {
        page_offers(self.config.media.tab_media_menu, self.tabs.active().and_then(|t| t.media.as_ref()))
    }

    /// What the media popover shows for the active tab: the volume of the page's main player
    /// (the page's own report), whether the tab is muted, the functions the player offers and,
    /// with a list open (`menu`), its rows. A list whose function the player no longer offers
    /// gives way to the first page.
    pub(in crate::browser) fn tab_media_state(&self, menu: Option<MenuKind>) -> Option<VolumeState> {
        let tab = self.tabs.active()?;
        let player = tab.media.as_ref().and_then(|m| m.primary());
        let volume = player.map_or(1.0, |p| p.volume as f32);
        let offered = |p: &axion_media::Player| {
            if self.config.media.tab_media_menu { offered_menus(p) } else { Vec::new() }
        };
        let entries = player
            .map(|p| {
                offered(p)
                    .into_iter()
                    .map(|kind| VolumeEntry { kind, value: current_label(kind, p, &self.config) })
                    .collect()
            })
            .unwrap_or_default();
        let list = match (menu, player) {
            (Some(kind), Some(p)) if offered(p).contains(&kind) => {
                Some((kind, menu_rows(kind, p, &self.config))).filter(|(_, rows)| !rows.is_empty())
            }
            _ => None,
        };
        Some(VolumeState { volume, muted: tab.muted, entries, list })
    }

    /// The speaker in the address field was clicked.
    pub(super) fn audio_button_clicked(&mut self) {
        if !self.config.media.tab_volume_slider && !self.tab_media_offers() {
            self.mute_active_tab();
            return;
        }
        if self.volume_popover_open() {
            self.close_media_popovers();
            return;
        }
        if self.tabs.active().is_some() {
            self.open_popover(PopoverKind::Volume);
        }
    }

    /// The `media_menu` key: the media popover. From the speaker while the address bar shows;
    /// otherwise (a page in fullscreen) hanging from the top of the window.
    pub(super) fn open_media_menu(&mut self) {
        self.open_media_menu_in(false);
    }

    /// [`Self::open_media_menu`]; `overlay` forces the overlay (a capture aid).
    pub(super) fn open_media_menu_in(&mut self, overlay: bool) {
        if !self.config.media.tab_media_menu || self.tabs.active().is_none() {
            return;
        }
        let speaker = self.toolbar_frame("audio");
        if !overlay && !self.chrome.is_fullscreen() && speaker.size.x > 0.0 {
            self.audio_button_clicked();
            return;
        }
        if self.popover_open(PopoverKind::MediaOverlay) {
            self.close_popovers();
            return;
        }
        self.open_popover(PopoverKind::MediaOverlay);
    }

    pub(super) fn close_media_popovers(&mut self) {
        self.close_popover(PopoverKind::Volume);
        self.close_popover(PopoverKind::MediaOverlay);
    }

    /// Mutes or unmutes the active tab (the speaker without the slider).
    pub(in crate::browser) fn mute_active_tab(&mut self) {
        if let Some(tab) = self.tabs.active() {
            let (view, muted) = (tab.view, !tab.muted);
            self.set_tab_muted(view, muted);
        }
    }

    /// The slider moved: the active tab's volume. Taking it up from 0 also unmutes the tab.
    pub(in crate::browser) fn set_tab_volume(&mut self, value: f32) {
        let value = value.clamp(0.0, 1.0);
        self.popovers.volume_set = Some((value, Instant::now()));
        let Some(tab) = self.tabs.active() else { return };
        let (view, muted) = (tab.view, tab.muted);
        if muted && value > 0.0 {
            self.set_tab_muted(view, false);
        }
        self.media_command(view, &axion_media::Command::page_volume(f64::from(value)));
    }
}
