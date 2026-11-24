//! The tab media popover: the speaker in the address field opens a slider for the tab's volume
//! and a row for every function the page's own player offers (quality, captions, audio, speed;
//! see `crate::volume_popover`). It is what makes those reachable where Axion's own player
//! does not take over (trusted sites such as YouTube keep their player, also in fullscreen):
//! the speaker shows on any tab whose player offers one of them, and the `media_menu` key opens
//! the same popover as a glass overlay while the address bar is hidden. The slider sets the
//! volume of every media element of the page through the media bridge; the speaker inside
//! mutes the tab; the rows send the same bridge commands the fullscreen player's menus do.

use super::*;
use crate::player::{MenuKind, current_label, menu_rows, offered_menus};
use crate::volume_popover::{Action as VolumeAction, Entry as VolumeEntry, State as VolumeState};
use axion_compositor::Rect as Frame;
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

    /// What a popover shows for the active tab: the volume of the page's main player (the
    /// page's own report), whether the tab is muted, the functions the player offers and, with a
    /// list open, its rows.
    fn tab_media_state(&self, menu: Option<MenuKind>) -> Option<VolumeState> {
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
        let rows = match (menu, player) {
            (Some(kind), Some(p)) if offered(p).contains(&kind) => menu_rows(kind, p, &self.config),
            _ => Vec::new(),
        };
        Some(VolumeState { volume, muted: tab.muted, entries, rows })
    }

    /// The speaker in the address field was clicked.
    pub(super) fn audio_button_clicked(&mut self) {
        if !self.config.media.tab_volume_slider && !self.tab_media_offers() {
            self.mute_active_tab();
            return;
        }
        if self.volume_popover.is_open() {
            self.volume_popover.close(&mut self.ui, &self.config);
            return;
        }
        let Some(state) = self.tab_media_state(None) else { return };
        self.close_other_popovers();
        let anchor = self.chrome.audio_button_frame(&self.ui);
        let anchor = if anchor.size.x > 0.0 { anchor } else { self.chrome.address_frame(&self.ui) };
        let width = self.logical_size().x;
        self.volume_popover.open(&mut self.ui, &self.config, anchor, width, &state);
    }

    fn close_other_popovers(&mut self) {
        self.shields_popover.close(&mut self.ui, &self.config);
        self.network_popover.close(&mut self.ui, &self.config);
        self.circuit_popover.close(&mut self.ui, &self.config);
        self.reading.close_popovers(&mut self.ui, &self.config);
    }

    /// The `media_menu` key: the media popover. From the speaker while the address bar shows;
    /// otherwise (a page in fullscreen) as a glass overlay at the top of the window.
    pub(super) fn open_media_menu(&mut self) {
        self.open_media_menu_in(false);
    }

    /// [`Self::open_media_menu`]; `overlay` forces the glass overlay (a capture aid).
    pub(super) fn open_media_menu_in(&mut self, overlay: bool) {
        if !self.config.media.tab_media_menu || self.tabs.active().is_none() {
            return;
        }
        let speaker = self.chrome.audio_button_frame(&self.ui);
        if !overlay && !self.chrome.is_fullscreen() && speaker.size.x > 0.0 {
            self.audio_button_clicked();
            return;
        }
        if self.media_menu.is_open() {
            self.media_menu.close(&mut self.ui, &self.config);
            return;
        }
        let Some(state) = self.tab_media_state(None) else { return };
        self.close_other_popovers();
        let width = self.logical_size().x;
        let at = self.config.media.menu_overlay_top;
        let anchor = Frame::new(width / 2.0 - 24.0, at, 48.0, 8.0);
        self.media_menu.open(&mut self.ui, &self.config, anchor, width, &state);
    }

    pub(super) fn close_media_popovers(&mut self) {
        self.volume_popover.close(&mut self.ui, &self.config);
        self.media_menu.close(&mut self.ui, &self.config);
    }

    /// Mutes or unmutes the active tab (the speaker without the slider).
    fn mute_active_tab(&mut self) {
        if let Some(tab) = self.tabs.active() {
            let (view, muted) = (tab.view, !tab.muted);
            self.set_tab_muted(view, muted);
        }
    }

    /// The slider moved: the active tab's volume. Taking it up from 0 also unmutes the tab.
    pub(super) fn set_tab_volume(&mut self, value: f32) {
        let value = value.clamp(0.0, 1.0);
        self.volume_popover.touched(&mut self.ui, value);
        self.media_menu.touched(&mut self.ui, value);
        let Some(tab) = self.tabs.active() else { return };
        let (view, muted) = (tab.view, tab.muted);
        if muted && value > 0.0 {
            self.set_tab_muted(view, false);
        }
        self.media_command(view, &axion_media::Command::page_volume(f64::from(value)));
    }

    /// A click in the toolbar's popover, or (`overlay`) in the one over the page.
    pub(super) fn volume_popover_action(&mut self, action: VolumeAction, overlay: bool) {
        let popover = if overlay { &mut self.media_menu } else { &mut self.volume_popover };
        match action {
            VolumeAction::Mute => self.mute_active_tab(),
            VolumeAction::Open(kind) => popover.set_menu(Some(kind)),
            VolumeAction::Back => popover.set_menu(None),
            VolumeAction::Choose(n) => {
                let chosen = popover.choice(n).map(|row| row.action);
                popover.set_menu(None);
                let target = self.tabs.active().and_then(|t| {
                    let player = t.media.as_ref()?.primary()?;
                    Some((t.view, player.id.clone()))
                });
                if let (Some(action), Some((view, id))) = (chosen, target) {
                    self.media_command(view, &axion_media::Command::new(&id, action));
                }
            }
        }
        self.refresh_volume_popover();
    }

    /// Keeps the open popovers in step with the page (its volume, the tab's mute, what the player
    /// offers). A list whose function the player no longer offers gives way to the first page.
    pub(super) fn refresh_volume_popover(&mut self) {
        for overlay in [false, true] {
            let open = if overlay { self.media_menu.is_open() } else { self.volume_popover.is_open() };
            if !open {
                continue;
            }
            let menu = if overlay { self.media_menu.menu() } else { self.volume_popover.menu() };
            let mut state = self.tab_media_state(menu);
            if menu.is_some() && state.as_ref().is_some_and(|s| s.rows.is_empty()) {
                let popover = if overlay { &mut self.media_menu } else { &mut self.volume_popover };
                popover.set_menu(None);
                state = self.tab_media_state(None);
            }
            let popover = if overlay { &mut self.media_menu } else { &mut self.volume_popover };
            match state {
                Some(state) => popover.show(&mut self.ui, &state),
                None => popover.close(&mut self.ui, &self.config),
            }
        }
    }
}
