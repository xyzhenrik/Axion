//! Touchpad pinch and swipe gestures from the Wayland `zwp_pointer_gestures_v1` protocol.
//!
//! winit 0.30 reports pinches only on macOS and iOS and knows nothing of multi-finger swipes,
//! so on Wayland this joins winit's connection (`from_foreign_display`, as the drag-out does)
//! with an event queue of its own, binds the gesture manager and a second `wl_pointer` of the
//! seat, and asks for its pinch and swipe objects. The compositor sends them to every pointer
//! of the client that has the focus. winit's loop reads the socket for both queues; the browser
//! takes what arrived with [`Gestures::poll`] from its event loop.
//!
//! What a compositor sends is its own choice: GNOME and KDE keep three- and four-finger
//! swipes for the desktop by default, and many send pinches to the application only. X11 has
//! no such protocol, so there this connects to nothing: [`Gestures::connect`] returns `None`.
//!
//! Nothing here could be tried with fingers on a touchpad: the capture runs use X11 windows and
//! the code follows the protocol text. The browser's reaction to the events is tested by
//! feeding the same events through `--open=pinch:...` and `--open=swipe:...`.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::NonNull;

use glam::Vec2;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_pinch_v1::{
    self, ZwpPointerGesturePinchV1,
};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_swipe_v1::{
    self, ZwpPointerGestureSwipeV1,
};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use winit::window::Window;

/// A gesture event, in logical pixels of the window's surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    PinchBegin {
        fingers: u32,
    },
    /// `scale`: the fingers' distance relative to the start (1: unchanged), `delta`: how the
    /// centre moved since the last event.
    PinchUpdate {
        delta: Vec2,
        scale: f64,
        rotation: f64,
    },
    PinchEnd {
        cancelled: bool,
    },
    SwipeBegin {
        fingers: u32,
    },
    /// How the fingers' centre moved since the last event.
    SwipeUpdate {
        delta: Vec2,
    },
    SwipeEnd {
        cancelled: bool,
    },
}

#[derive(Default)]
struct State {
    seat_pointer: Option<WlPointer>,
    /// The window's surface: gestures over other surfaces of the app (PiP) are not ours.
    surface: Option<ObjectId>,
    /// The running gesture began over our surface.
    ours: bool,
    events: VecDeque<Event>,
}

pub struct Gestures {
    queue: EventQueue<State>,
    state: State,
    qh: QueueHandle<State>,
    manager: ZwpPointerGesturesV1,
    pinch: Option<ZwpPointerGesturePinchV1>,
    swipe: Option<ZwpPointerGestureSwipeV1>,
}

impl Gestures {
    /// Joins the window's Wayland connection; `None` on X11 or when the compositor has no
    /// pointer-gestures protocol (the reason is logged at debug level).
    pub fn connect(window: &Window) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
            tracing::debug!("touchpad gestures: not a Wayland window");
            return None;
        };
        let RawWindowHandle::Wayland(handle) = window.window_handle().ok()?.as_raw() else { return None };
        Self::connect_to(display.display, handle.surface)
    }

    fn connect_to(display: NonNull<c_void>, surface: NonNull<c_void>) -> Option<Self> {
        // SAFETY: `display` is the `wl_display` of the window's connection (its raw display
        // handle). winit keeps it open as long as the window exists and this value is owned by
        // the browser that owns the window.
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<State>(&conn)
            .inspect_err(|e| tracing::debug!("touchpad gestures: no Wayland registry: {e}"))
            .ok()?;
        let qh = queue.handle();
        let manager: ZwpPointerGesturesV1 = globals
            .bind(&qh, 1..=1, ())
            .inspect_err(|e| {
                tracing::debug!("touchpad gestures: the compositor has no pointer gestures: {e}")
            })
            .ok()?;
        // The seat reports its capabilities, which makes it hand out the pointer.
        let _seat: WlSeat = globals
            .bind(&qh, 1..=5, ())
            .inspect_err(|e| tracing::debug!("touchpad gestures: no wl_seat: {e}"))
            .ok()?;
        // SAFETY: `surface` is the window's `wl_surface` (raw window handle), alive as long as
        // the window; `from_ptr` checks the object's interface.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.as_ptr().cast()) }.ok()?;
        let mut state = State { surface: Some(id), ..State::default() };
        queue
            .roundtrip(&mut state)
            .inspect_err(|e| tracing::debug!("touchpad gestures: the seat roundtrip failed: {e}"))
            .ok()?;
        let mut this = Self { queue, state, qh, manager, pinch: None, swipe: None };
        this.attach();
        tracing::info!(
            has_pointer = this.state.seat_pointer.is_some(),
            "touchpad gestures: listening to the compositor's pinch and swipe events"
        );
        Some(this)
    }

    /// Asks for the pinch and swipe objects of the pointer once there is one.
    fn attach(&mut self) {
        let Some(pointer) = &self.state.seat_pointer else { return };
        if self.pinch.is_none() {
            self.pinch = Some(self.manager.get_pinch_gesture(pointer, &self.qh, ()));
        }
        if self.swipe.is_none() {
            self.swipe = Some(self.manager.get_swipe_gesture(pointer, &self.qh, ()));
        }
    }

    /// The events that arrived since the last call. Cheap: it reads what winit's socket reads
    /// queued for this connection and does no I/O of its own.
    pub fn poll(&mut self) -> Vec<Event> {
        if let Err(e) = self.queue.dispatch_pending(&mut self.state) {
            tracing::warn!("touchpad gesture events failed: {e}");
        }
        if self.pinch.is_none() && self.state.seat_pointer.is_some() {
            // The pointer came after the start (a mouse plugged in later).
            self.attach();
        }
        self.state.events.drain(..).collect()
    }
}

/// Wayland's fixed-point numbers are already `f64` in wayland-client.
fn vec(dx: f64, dy: f64) -> Vec2 {
    Vec2::new(dx as f32, dy as f32)
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event {
            if caps.contains(Capability::Pointer) {
                if state.seat_pointer.is_none() {
                    state.seat_pointer = Some(seat.get_pointer(qh, ()));
                }
            } else if let Some(pointer) = state.seat_pointer.take()
                && pointer.version() >= 3
            {
                pointer.release();
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlPointer,
        _: <WlPointer as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpPointerGesturesV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpPointerGesturesV1,
        _: <ZwpPointerGesturesV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpPointerGesturePinchV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGesturePinchV1,
        event: zwp_pointer_gesture_pinch_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_pointer_gesture_pinch_v1::Event as E;
        match event {
            E::Begin { surface, fingers, .. } => {
                state.ours = state.surface.as_ref().is_some_and(|ours| *ours == surface.id());
                if state.ours {
                    state.events.push_back(Event::PinchBegin { fingers });
                }
            }
            E::Update { dx, dy, scale, rotation, .. } if state.ours => {
                state.events.push_back(Event::PinchUpdate { delta: vec(dx, dy), scale, rotation });
            }
            E::End { cancelled, .. } if state.ours => {
                state.ours = false;
                state.events.push_back(Event::PinchEnd { cancelled: cancelled != 0 });
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpPointerGestureSwipeV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGestureSwipeV1,
        event: zwp_pointer_gesture_swipe_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_pointer_gesture_swipe_v1::Event as E;
        match event {
            E::Begin { surface, fingers, .. } => {
                state.ours = state.surface.as_ref().is_some_and(|ours| *ours == surface.id());
                if state.ours {
                    state.events.push_back(Event::SwipeBegin { fingers });
                }
            }
            E::Update { dx, dy, .. } if state.ours => {
                state.events.push_back(Event::SwipeUpdate { delta: vec(dx, dy) });
            }
            E::End { cancelled, .. } if state.ours => {
                state.ours = false;
                state.events.push_back(Event::SwipeEnd { cancelled: cancelled != 0 });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_point_deltas_become_vectors() {
        assert_eq!(vec(1.5, -2.0), Vec2::new(1.5, -2.0));
    }
}
