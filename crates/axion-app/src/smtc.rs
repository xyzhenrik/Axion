//! Windows' System Media Transport Controls (SMTC): the media flyout next to the volume
//! overlay, the lock screen and the keyboard's media keys. The Windows counterpart of MPRIS
//! (`crate::mpris`), with the same interface: the browser publishes a [`Track`] and polls
//! [`MprisCommand`]s, so `media.desktop_integration` and `media.desktop_controls_follow_focus`
//! work unchanged.
//!
//! The controls belong to the process's first window (`ISystemMediaTransportControlsInterop::
//! GetForWindow`); Windows shows one entry per app either way. Their events arrive on a
//! thread-pool thread: they go into a channel, and a posted `WM_NULL` wakes the event loop
//! so a media key acts at once even while nothing else happens.

use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    PlaybackRateChangeRequestedEventArgs, SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_NULL};
use windows::core::{HSTRING, Ref};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::mpris::{MprisCommand, Track};

/// How far the media keys' fast-forward and rewind jump (seconds).
const SKIP_SECONDS: f64 = 10.0;
/// TimeSpan ticks (100 ns) per second.
const TICKS: f64 = 10_000_000.0;
/// The timeline is sent again when the position moved more than this from what Windows was
/// told last (it doesn't need every update; the flyout shows whole seconds).
const TIMELINE_STEP: f64 = 1.0;

pub struct Mpris {
    controls: SystemMediaTransportControls,
    commands: Receiver<MprisCommand>,
    last: Option<Track>,
    /// The position last sent to Windows.
    timeline_at: Option<f64>,
}

fn span(seconds: f64) -> TimeSpan {
    TimeSpan { Duration: (seconds.max(0.0) * TICKS) as i64 }
}

/// Wakes the window's event loop (from a thread-pool thread).
fn wake(hwnd: isize) {
    // SAFETY: posting a message only reads the handle; a window that is gone makes it fail,
    // which is fine (nothing to wake then).
    let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_NULL, WPARAM(0), LPARAM(0)) };
}

impl Mpris {
    /// The controls of `window`; `None` where Windows has none for it.
    pub fn start(window: &Window) -> Option<Self> {
        Self::create(window)
            .inspect_err(|e| tracing::warn!("media keys and desktop media controls unavailable: {e}"))
            .ok()
    }

    fn create(window: &Window) -> windows::core::Result<Self> {
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => return Err(windows::core::Error::empty()),
        };
        let interop =
            windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: `hwnd` is this process's live top-level window (winit keeps it while
        // `window` is borrowed, and it is the process's first window, which lives as long as
        // the controls are used).
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(hwnd as *mut _)) }?;
        let (tx, rx) = channel::<MprisCommand>();
        let send = move |tx: &Sender<MprisCommand>, command| {
            let _ = tx.send(command);
            wake(hwnd);
        };
        let buttons = tx.clone();
        controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(
            move |_, args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                let Some(args) = args.as_ref() else { return Ok(()) };
                let command = match args.Button()? {
                    SystemMediaTransportControlsButton::Play => MprisCommand::Play,
                    SystemMediaTransportControlsButton::Pause => MprisCommand::Pause,
                    SystemMediaTransportControlsButton::Stop => MprisCommand::Stop,
                    SystemMediaTransportControlsButton::Next => MprisCommand::Next,
                    SystemMediaTransportControlsButton::Previous => MprisCommand::Previous,
                    SystemMediaTransportControlsButton::FastForward => MprisCommand::Seek(SKIP_SECONDS),
                    SystemMediaTransportControlsButton::Rewind => MprisCommand::Seek(-SKIP_SECONDS),
                    _ => return Ok(()),
                };
                send(&buttons, command);
                Ok(())
            },
        ))?;
        let positions = tx.clone();
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            PlaybackPositionChangeRequestedEventArgs,
        >::new(
            move |_, args: Ref<PlaybackPositionChangeRequestedEventArgs>| {
                if let Some(args) = args.as_ref() {
                    let at = args.RequestedPlaybackPosition()?.Duration as f64 / TICKS;
                    send(&positions, MprisCommand::SetPosition(at));
                }
                Ok(())
            },
        ))?;
        controls.PlaybackRateChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            PlaybackRateChangeRequestedEventArgs,
        >::new(
            move |_, args: Ref<PlaybackRateChangeRequestedEventArgs>| {
                if let Some(args) = args.as_ref() {
                    let rate = args.RequestedPlaybackRate()?;
                    if rate > 0.0 {
                        send(&tx, MprisCommand::Rate(rate));
                    }
                }
                Ok(())
            },
        ))?;
        controls.SetIsEnabled(false)?;
        Ok(Self { controls, commands: rx, last: None, timeline_at: None })
    }

    /// Commands received since the last call.
    pub fn commands(&self) -> Vec<MprisCommand> {
        self.commands.try_iter().collect()
    }

    /// Publishes what plays now (`None`: nothing).
    pub fn update(&mut self, track: Option<Track>) {
        if track == self.last {
            return;
        }
        let previous = std::mem::replace(&mut self.last, track.clone());
        if let Err(e) = self.apply(previous.as_ref(), track.as_ref()) {
            tracing::debug!("media controls update failed: {e}");
        }
    }

    fn apply(&mut self, previous: Option<&Track>, track: Option<&Track>) -> windows::core::Result<()> {
        let c = &self.controls;
        let Some(t) = track else {
            self.timeline_at = None;
            c.DisplayUpdater()?.ClearAll()?;
            c.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            return c.SetIsEnabled(false);
        };
        if previous.is_none() {
            c.SetIsEnabled(true)?;
            c.SetIsPlayEnabled(true)?;
            c.SetIsPauseEnabled(true)?;
            c.SetIsStopEnabled(true)?;
            c.SetIsFastForwardEnabled(true)?;
            c.SetIsRewindEnabled(true)?;
        }
        if previous.is_none_or(|p| (p.can_next, p.can_previous) != (t.can_next, t.can_previous)) {
            c.SetIsNextEnabled(t.can_next)?;
            // Previous restarts the track where the page has no previous one (as with MPRIS).
            c.SetIsPreviousEnabled(true)?;
        }
        if previous.is_none_or(|p| p.playing != t.playing) {
            c.SetPlaybackStatus(if t.playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            })?;
        }
        if previous.is_none_or(|p| p.rate != t.rate) && t.rate > 0.0 {
            c.SetPlaybackRate(t.rate)?;
        }
        let meta = |t: &Track| (t.title.clone(), t.artist.clone(), t.album.clone(), t.art_url.clone());
        if previous.map(meta) != Some(meta(t)) {
            let display = c.DisplayUpdater()?;
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&HSTRING::from(t.title.as_str()))?;
            music.SetArtist(&HSTRING::from(t.artist.as_str()))?;
            music.SetAlbumTitle(&HSTRING::from(t.album.as_str()))?;
            // Windows fetches web artwork itself; data: and blob: URLs are not supported there.
            let art = (t.art_url.starts_with("https://") || t.art_url.starts_with("http://"))
                .then(|| Uri::CreateUri(&HSTRING::from(t.art_url.as_str())))
                .transpose()?
                .map(|uri| RandomAccessStreamReference::CreateFromUri(&uri))
                .transpose()?;
            display.SetThumbnail(art.as_ref())?;
            display.Update()?;
        }
        let length_changed = previous.is_none_or(|p| p.length != t.length);
        let moved = self.timeline_at.is_none_or(|at| (t.position - at).abs() >= TIMELINE_STEP);
        if length_changed || moved {
            let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
            let end = t.length.max(0.0);
            timeline.SetStartTime(span(0.0))?;
            timeline.SetEndTime(span(end))?;
            timeline.SetMinSeekTime(span(0.0))?;
            timeline.SetMaxSeekTime(span(end))?;
            timeline.SetPosition(span(t.position.min(end.max(t.position))))?;
            c.UpdateTimelineProperties(&timeline)?;
            self.timeline_at = Some(t.position);
        }
        Ok(())
    }
}

impl Drop for Mpris {
    fn drop(&mut self) {
        let _ = self.controls.SetIsEnabled(false);
    }
}
