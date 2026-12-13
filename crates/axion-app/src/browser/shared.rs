//! Handles to the process state that the windows of one account process share (step 2 of
//! "one process per account", docs/macos/multi-window-plan.md).
//!
//! Everything here lives on the main thread (`Rc`, not `Arc`): the process and its windows run
//! in one winit event loop. State that Chromium's IO thread reads (the request policy, Shields'
//! engine, Safe Browsing) stays behind its own `Arc`s inside the services.
//!
//! - [`Handle`]: a service whose methods take `&self` (or immutable data): `Deref`s to it, so
//!   `self.store.as_ref()` and the like read as before.
//! - [`Shared`]: a service that needs `&mut self`: `borrow()`/`borrow_mut()` for one statement
//!   (or one short block). Borrows are kept short; a conflicting borrow panics in every build,
//!   and debug builds name where the outstanding borrow was taken.
//! - [`WindowId`] and [`ViewOwners`]: which window owns which engine view.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::rc::Rc;

use axion_engine::{EngineEvent, ViewId};

/// A shared handle to process state that is only read (or has interior mutability).
pub(crate) struct Handle<T>(Rc<T>);

impl<T> Handle<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Rc::new(value))
    }
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T> Deref for Handle<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

struct SharedCell<T> {
    value: RefCell<T>,
    /// What the handle is (for the double-borrow message).
    name: &'static str,
    /// Where the outstanding mutable borrow was taken (debug builds).
    held_at: Cell<Option<&'static Location<'static>>>,
}

/// A shared handle to mutable process state: each window holds a clone, the process the
/// original. Borrow for one statement: a borrow held across a call into other window or
/// process code can meet another borrow of the same state and panic.
pub(crate) struct Shared<T>(Rc<SharedCell<T>>);

impl<T> Shared<T> {
    pub(crate) fn new(name: &'static str, value: T) -> Self {
        Self(Rc::new(SharedCell { value: RefCell::new(value), name, held_at: Cell::new(None) }))
    }

    #[track_caller]
    pub(crate) fn borrow(&self) -> Ref<'_, T> {
        match self.0.value.try_borrow() {
            Ok(value) => value,
            Err(_) => self.conflict(),
        }
    }

    #[track_caller]
    pub(crate) fn borrow_mut(&self) -> SharedMut<'_, T> {
        match self.0.value.try_borrow_mut() {
            Ok(value) => {
                if cfg!(debug_assertions) {
                    self.0.held_at.set(Some(Location::caller()));
                }
                SharedMut { value, held_at: &self.0.held_at }
            }
            Err(_) => self.conflict(),
        }
    }

    /// Whether nothing borrows the state now (for debug assertions at the points where no
    /// borrow may be outstanding, such as the start of a window's frame).
    pub(crate) fn is_free(&self) -> bool {
        self.0.value.try_borrow_mut().is_ok()
    }

    #[track_caller]
    fn conflict(&self) -> ! {
        let here = Location::caller();
        match self.0.held_at.get() {
            Some(at) => panic!("{} borrowed at {here} while borrowed mutably at {at}", self.0.name),
            None => panic!("{} borrowed at {here} while borrowed elsewhere", self.0.name),
        }
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

/// A mutable borrow of [`Shared`] state; forgets where it was taken when it ends.
pub(crate) struct SharedMut<'a, T> {
    value: RefMut<'a, T>,
    held_at: &'a Cell<Option<&'static Location<'static>>>,
}

impl<T> Drop for SharedMut<'_, T> {
    fn drop(&mut self) {
        self.held_at.set(None);
    }
}

impl<T> Deref for SharedMut<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for SharedMut<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

/// The account's database (`Browser::store`): opened by the process start, or once later by
/// the session read when the start could not open it (`set`). `None` while it is not open
/// (browsing still works). Every `Store` method takes `&self`.
#[derive(Clone)]
pub(crate) struct StoreHandle(Rc<std::cell::OnceCell<axion_store::Store>>);

impl StoreHandle {
    pub(crate) fn new(store: Option<axion_store::Store>) -> Self {
        let cell = std::cell::OnceCell::new();
        if let Some(store) = store {
            let _ = cell.set(store);
        }
        Self(Rc::new(cell))
    }

    pub(crate) fn as_ref(&self) -> Option<&axion_store::Store> {
        self.0.get()
    }

    pub(crate) fn is_none(&self) -> bool {
        self.0.get().is_none()
    }

    pub(crate) fn is_some(&self) -> bool {
        self.0.get().is_some()
    }

    /// The database opened after the start (kept only while none is open).
    pub(crate) fn set(&self, store: axion_store::Store) {
        let _ = self.0.set(store);
    }
}

/// One window of the process (its number in the order the windows were opened).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct WindowId(pub(crate) u32);

/// Which window owns each engine view, and the engine's events on their way to the windows.
///
/// Views are created through a window's [`WindowEngine`](super::window_engine::WindowEngine),
/// which registers them here (a page's popup belongs to its opener's window). The engine is
/// drained once per loop iteration, by the driver window (the first to pump in an iteration,
/// see `process_work.rs`): [`ViewOwners::route`] puts each event in the queue of the window that
/// owns its view; events without a view (downloads, the profile's cookies, site data) and
/// events of views no window owns (DevTools, views already closed) go to the driver. Every
/// window then takes its own queue ([`ViewOwners::take_events`]). With one window every event
/// is that window's, in the engine's order, as before.
#[derive(Default)]
pub(crate) struct ViewOwners {
    owners: RefCell<HashMap<ViewId, WindowId>>,
    next_window: Cell<u32>,
    /// The window that runs the process's work and drains the engine.
    driver: Cell<Option<WindowId>>,
    /// The window the user used last (focused): it polls the process's services whose answers
    /// belong to what the user does (Settings' import, sync, updates ...), see
    /// `Browser::polls_services`.
    front: Cell<Option<WindowId>>,
    /// Events routed to a window and not taken yet.
    queues: RefCell<HashMap<WindowId, Vec<EngineEvent>>>,
    /// Every window's tabs as it last published them (Search Everything and the address
    /// field's "Open Tabs" list the tabs of all windows).
    tabs: RefCell<BTreeMap<u32, Vec<ListedTab>>>,
    /// Other launches' requests the driver handed to a window (the one used last).
    launches: RefCell<HashMap<WindowId, Vec<crate::instance::Request>>>,
    /// Activation tokens one window got for another (a new window takes the focus with it).
    activations: RefCell<HashMap<WindowId, String>>,
    /// The places of the open windows (each writes its own `window.toml`, see
    /// `WindowState::path_of_slot`): the first window has 0, a new one the lowest free.
    slots: RefCell<std::collections::BTreeSet<u32>>,
}

/// A tab as the other windows' searches list it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ListedTab {
    pub view: ViewId,
    pub title: String,
    pub url: String,
    pub private: bool,
}

impl ViewOwners {
    /// A new window's id.
    pub(crate) fn new_window(&self) -> WindowId {
        let id = self.next_window.get();
        self.next_window.set(id + 1);
        WindowId(id)
    }

    pub(crate) fn insert(&self, view: ViewId, window: WindowId) {
        self.owners.borrow_mut().insert(view, window);
    }

    pub(crate) fn remove(&self, view: ViewId) {
        self.owners.borrow_mut().remove(&view);
    }

    pub(crate) fn owner(&self, view: ViewId) -> Option<WindowId> {
        self.owners.borrow().get(&view).copied()
    }

    /// The views a window owns (in no particular order).
    pub(crate) fn views_of(&self, window: WindowId) -> Vec<ViewId> {
        self.owners.borrow().iter().filter(|(_, w)| **w == window).map(|(v, _)| *v).collect()
    }

    /// Hands every view of `from` to `to` (a window that closes into another).
    #[allow(dead_code)] // kept for a window that closes into another (step 6)
    pub(crate) fn move_all(&self, from: WindowId, to: WindowId) {
        for owner in self.owners.borrow_mut().values_mut() {
            if *owner == from {
                *owner = to;
            }
        }
    }

    pub(crate) fn driver(&self) -> Option<WindowId> {
        self.driver.get()
    }

    pub(crate) fn set_driver(&self, window: Option<WindowId>) {
        self.driver.set(window);
    }

    pub(crate) fn set_front(&self, window: WindowId) {
        self.front.set(Some(window));
    }

    /// The window that polls the process's services: the front one, else the driver.
    pub(crate) fn services_window(&self) -> Option<WindowId> {
        self.front.get().or(self.driver.get())
    }

    /// Sorts the engine's events into the windows' queues (see the type's docs). A page's
    /// popup is registered for its opener's window first; a closed view leaves the table with
    /// its `Closed` event (which still goes to the window that had it).
    pub(crate) fn route(&self, events: Vec<EngineEvent>, fallback: WindowId) {
        let driver = self.driver.get().unwrap_or(fallback);
        let mut queues = self.queues.borrow_mut();
        for event in events {
            if let EngineEvent::PopupOpened { view, opener, .. } = &event {
                let owner = self.owner(*opener).unwrap_or(driver);
                self.insert(*view, owner);
            }
            let window = event.view().and_then(|v| self.owner(v)).unwrap_or(driver);
            if let EngineEvent::Closed { view } = &event {
                self.remove(*view);
            }
            queues.entry(window).or_default().push(event);
        }
    }

    /// The events routed to `window` since it last took them, oldest first.
    pub(crate) fn take_events(&self, window: WindowId) -> Vec<EngineEvent> {
        self.queues.borrow_mut().remove(&window).unwrap_or_default()
    }

    /// The lowest free window place, now taken.
    pub(crate) fn take_slot(&self) -> u32 {
        let mut slots = self.slots.borrow_mut();
        let free = (0..).find(|n| !slots.contains(n)).unwrap_or(0);
        slots.insert(free);
        free
    }

    /// A window closed: its place is free again.
    pub(crate) fn free_slot(&self, slot: u32) {
        self.slots.borrow_mut().remove(&slot);
    }

    /// Hands another launch's request to `window` (it opens or raises there).
    pub(crate) fn forward_launch(&self, window: WindowId, request: crate::instance::Request) {
        self.launches.borrow_mut().entry(window).or_default().push(request);
    }

    /// The launches handed to `window` since it last looked.
    pub(crate) fn take_launches(&self, window: WindowId) -> Vec<crate::instance::Request> {
        self.launches.borrow_mut().remove(&window).unwrap_or_default()
    }

    pub(crate) fn give_activation(&self, window: WindowId, token: String) {
        self.activations.borrow_mut().insert(window, token);
    }

    pub(crate) fn take_activation(&self, window: WindowId) -> Option<String> {
        self.activations.borrow_mut().remove(&window)
    }

    /// `window`'s tabs now (replacing what it published before).
    pub(crate) fn publish_tabs(&self, window: WindowId, tabs: Vec<ListedTab>) {
        self.tabs.borrow_mut().insert(window.0, tabs);
    }

    /// The tabs of every window but `window`, by window, in the order the windows opened.
    pub(crate) fn tabs_of_others(&self, window: WindowId) -> Vec<(WindowId, ListedTab)> {
        self.tabs
            .borrow()
            .iter()
            .filter(|(w, _)| **w != window.0)
            .flat_map(|(w, tabs)| tabs.iter().map(|t| (WindowId(*w), t.clone())))
            .collect()
    }

    /// A window closed: its views, tabs and waiting events are forgotten (its views were
    /// closed; their `Closed` events go to the driver).
    pub(crate) fn forget_window(&self, window: WindowId) {
        self.owners.borrow_mut().retain(|_, w| *w != window);
        self.queues.borrow_mut().remove(&window);
        self.tabs.borrow_mut().remove(&window.0);
        self.activations.borrow_mut().remove(&window);
        // Launches it had not opened yet go to the driver.
        let orphans = self.launches.borrow_mut().remove(&window);
        if let (Some(orphans), Some(driver)) = (orphans, self.driver.get().filter(|d| *d != window)) {
            self.launches.borrow_mut().entry(driver).or_default().extend(orphans);
        }
        if self.front.get() == Some(window) {
            self.front.set(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_derefs_and_shares() {
        let a = Handle::new(Some(5));
        let b = a.clone();
        assert_eq!(a.as_ref(), Some(&5));
        assert!(std::ptr::eq(&*a, &*b));
    }

    #[test]
    fn shared_borrows_are_short_and_shared() {
        let a = Shared::new("counter", 1);
        let b = a.clone();
        *a.borrow_mut() += 1;
        assert_eq!(*b.borrow(), 2);
        assert!(a.is_free());
        let held = b.borrow_mut();
        assert!(!a.is_free());
        drop(held);
        assert!(a.is_free());
    }

    #[test]
    #[should_panic(expected = "counter borrowed at")]
    fn a_conflicting_borrow_names_the_handle() {
        let a = Shared::new("counter", 1);
        let _held = a.borrow_mut();
        let _again = a.borrow();
    }

    #[test]
    fn view_owners_follow_the_windows() {
        let owners = ViewOwners::default();
        let first = owners.new_window();
        let second = owners.new_window();
        assert_ne!(first, second);
        owners.insert(ViewId(1), first);
        owners.insert(ViewId(2), first);
        owners.insert(ViewId(3), second);
        assert_eq!(owners.owner(ViewId(1)), Some(first));
        let mut views = owners.views_of(first);
        views.sort_by_key(|v| v.0);
        assert_eq!(views, vec![ViewId(1), ViewId(2)]);
        owners.move_all(first, second);
        assert_eq!(owners.owner(ViewId(2)), Some(second));
        owners.remove(ViewId(2));
        assert_eq!(owners.owner(ViewId(2)), None);
    }

    fn title(view: u32) -> EngineEvent {
        EngineEvent::TitleChanged { view: ViewId(view), title: format!("t{view}") }
    }

    #[test]
    fn events_go_to_the_window_of_their_view() {
        let owners = ViewOwners::default();
        let a = owners.new_window();
        let b = owners.new_window();
        owners.set_driver(Some(a));
        owners.insert(ViewId(1), a);
        owners.insert(ViewId(2), b);
        owners.route(
            vec![
                title(1),
                title(2),
                EngineEvent::SiteData(Vec::new()),
                title(9), // no owner (DevTools): the driver
                title(2),
            ],
            a,
        );
        assert_eq!(owners.take_events(b), vec![title(2), title(2)]);
        let to_a = owners.take_events(a);
        assert_eq!(to_a.len(), 3);
        assert_eq!(to_a[0], title(1));
        assert_eq!(to_a[1], EngineEvent::SiteData(Vec::new()));
        assert_eq!(to_a[2], title(9));
        assert!(owners.take_events(a).is_empty(), "taken once");
        assert!(owners.take_events(b).is_empty());
    }

    #[test]
    fn a_popup_follows_its_opener_and_a_closed_view_leaves_with_its_last_event() {
        let owners = ViewOwners::default();
        let a = owners.new_window();
        let b = owners.new_window();
        owners.set_driver(Some(a));
        owners.insert(ViewId(5), b);
        let popup = EngineEvent::PopupOpened {
            view: ViewId(6),
            opener: ViewId(5),
            url: "https://example.org/".into(),
            document_pip: None,
        };
        owners.route(vec![popup.clone(), title(6)], a);
        assert_eq!(owners.owner(ViewId(6)), Some(b));
        assert_eq!(owners.take_events(b), vec![popup, title(6)]);
        owners.route(vec![EngineEvent::Closed { view: ViewId(6) }, title(6)], a);
        assert_eq!(owners.owner(ViewId(6)), None);
        assert_eq!(owners.take_events(b), vec![EngineEvent::Closed { view: ViewId(6) }]);
        assert_eq!(owners.take_events(a), vec![title(6)], "a late event of a closed view: the driver");
    }

    #[test]
    fn windows_take_the_lowest_free_place() {
        let owners = ViewOwners::default();
        assert_eq!(owners.take_slot(), 0);
        assert_eq!(owners.take_slot(), 1);
        assert_eq!(owners.take_slot(), 2);
        owners.free_slot(1);
        assert_eq!(owners.take_slot(), 1, "a closed window's place is reused");
        assert_eq!(owners.take_slot(), 3);
    }

    #[test]
    fn every_window_sees_the_others_tabs() {
        let owners = ViewOwners::default();
        let a = owners.new_window();
        let b = owners.new_window();
        let tab = |v: u32| ListedTab {
            view: ViewId(v),
            title: format!("t{v}"),
            url: format!("https://{v}.example/"),
            private: false,
        };
        owners.publish_tabs(a, vec![tab(1), tab(2)]);
        owners.publish_tabs(b, vec![tab(3)]);
        let seen_by_a: Vec<u32> = owners.tabs_of_others(a).iter().map(|(_, t)| t.view.0).collect();
        assert_eq!(seen_by_a, vec![3]);
        let seen_by_b = owners.tabs_of_others(b);
        assert_eq!(seen_by_b.len(), 2);
        assert!(seen_by_b.iter().all(|(w, _)| *w == a));
        // A newer list replaces the old one; a closed window's tabs go.
        owners.publish_tabs(a, vec![tab(2)]);
        assert_eq!(owners.tabs_of_others(b).len(), 1);
        owners.forget_window(a);
        assert!(owners.tabs_of_others(b).is_empty());
    }

    #[test]
    fn a_closed_window_leaves_the_table() {
        let owners = ViewOwners::default();
        let a = owners.new_window();
        let b = owners.new_window();
        owners.set_driver(Some(a));
        owners.insert(ViewId(1), b);
        owners.route(vec![title(1)], a);
        owners.forget_window(b);
        assert_eq!(owners.owner(ViewId(1)), None);
        assert!(owners.take_events(b).is_empty());
        owners.route(vec![title(1)], a);
        assert_eq!(owners.take_events(a), vec![title(1)]);
    }
}
