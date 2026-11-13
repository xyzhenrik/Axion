//! The tab volume popover: the speaker in the address field of a tab that plays sound opens a
//! slider for that tab's volume (see `crate::volume_popover`). The slider sets the volume of
//! every media element of the page through the media bridge; the speaker inside mutes the tab.

use super::*;
use crate::volume_popover::{Action as VolumeAction, State as VolumeState};

impl Browser {
    /// What the popover shows for the active tab: the volume of the page's main player (the
    /// page's own report), and whether the tab is muted.
    fn tab_volume_state(&self) -> Option<VolumeState> {
        let tab = self.tabs.active()?;
        let volume = tab.media.as_ref().and_then(|m| m.primary()).map_or(1.0, |p| p.volume as f32);
        Some(VolumeState { volume, muted: tab.muted })
    }

    /// The speaker in the address field was clicked.
    pub(super) fn audio_button_clicked(&mut self) {
        if !self.config.media.tab_volume_slider {
            self.mute_active_tab();
            return;
        }
        if self.volume_popover.is_open() {
            self.volume_popover.close(&mut self.ui, &self.config);
            return;
        }
        let Some(state) = self.tab_volume_state() else { return };
        self.shields_popover.close(&mut self.ui, &self.config);
        self.network_popover.close(&mut self.ui, &self.config);
        self.circuit_popover.close(&mut self.ui, &self.config);
        self.reading.close_popovers(&mut self.ui, &self.config);
        let anchor = self.chrome.audio_button_frame(&self.ui);
        let anchor = if anchor.size.x > 0.0 { anchor } else { self.chrome.address_frame(&self.ui) };
        let width = self.logical_size().x;
        self.volume_popover.open(&mut self.ui, &self.config, anchor, width, state);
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
        let Some(tab) = self.tabs.active() else { return };
        let (view, muted) = (tab.view, tab.muted);
        if muted && value > 0.0 {
            self.set_tab_muted(view, false);
        }
        self.media_command(view, &axion_media::Command::page_volume(f64::from(value)));
    }

    pub(super) fn volume_popover_action(&mut self, action: VolumeAction) {
        match action {
            VolumeAction::Mute => self.mute_active_tab(),
        }
        self.refresh_volume_popover();
    }

    /// Keeps the open popover in step with the page (its volume, the tab's mute), and closes it
    /// when the tab falls silent and is not muted (the speaker is gone then).
    pub(super) fn refresh_volume_popover(&mut self) {
        if !self.volume_popover.is_open() {
            return;
        }
        let Some(state) = self.tab_volume_state() else {
            self.volume_popover.close(&mut self.ui, &self.config);
            return;
        };
        self.volume_popover.show(&mut self.ui, state);
    }
}
