//! Tab lifecycle: which background tabs to freeze or discard, by how long they have been in
//! the background and by the browser's memory use against the user's budget.
//!
//! The planner is pure - the browser describes its tabs, gets [`Transition`]s back and carries
//! them out through the engine. [`MemoryMonitor`] measures what Chromium uses.

mod memory;
mod processes;
#[cfg(windows)]
pub mod win;

use std::time::{Duration, Instant};

pub use memory::{MemoryMonitor, system_memory};
pub use processes::{GpuWatch, ProcessInfo, ProcessKind, ProcessMonitor, ProcessSampler};

/// Where a tab is in its life.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lifecycle {
    /// Shown in the window.
    Active,
    /// Hidden but running (throttled by Chromium).
    #[default]
    Background,
    /// Hidden and paused: no JavaScript, timers or network until it is shown again.
    Frozen,
    /// The page is closed to free its memory; the URL and a snapshot are kept and it reloads
    /// when shown again.
    Discarded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Policy {
    /// Freeze tabs that have been in the background this long (`None`: never).
    pub freeze_after: Option<Duration>,
    /// Discard tabs that have been in the background this long (`None`: never).
    pub discard_after: Option<Duration>,
    /// Discard background tabs while the browser uses more than this (bytes).
    pub memory_budget: Option<u64>,
    /// Tabs playing audio or video are never frozen or discarded.
    pub keep_media_awake: bool,
}

/// What the planner needs to know about a tab. `K` identifies it for the caller.
#[derive(Clone, Copy, Debug)]
pub struct TabInfo<K> {
    pub key: K,
    pub lifecycle: Lifecycle,
    /// When it was last hidden (`None` while active).
    pub hidden_since: Option<Instant>,
    pub playing_media: bool,
    /// Still loading: freezing now would leave it half-loaded.
    pub loading: bool,
    /// Its developer tools are open (or it is the tools): like media tabs it is never frozen
    /// or discarded, whatever the policy says.
    pub devtools_open: bool,
    /// It records the microphone, camera or screen (a call): never frozen or discarded,
    /// whatever the policy says (that would cut the call).
    pub capturing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition<K> {
    Freeze(K),
    Discard(K),
}

/// What to do with the tabs now. Call every few seconds; over budget, it discards one tab per
/// call (the one hidden longest) so the next memory reading can show the effect.
pub fn plan<K: Copy + PartialEq>(
    policy: &Policy,
    tabs: &[TabInfo<K>],
    now: Instant,
    memory_used: Option<u64>,
) -> Vec<Transition<K>> {
    let idle =
        |t: &TabInfo<K>| t.hidden_since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
    let sleepable: Vec<&TabInfo<K>> = tabs
        .iter()
        .filter(|t| {
            t.lifecycle != Lifecycle::Active
                && t.lifecycle != Lifecycle::Discarded
                && t.hidden_since.is_some()
                && !t.loading
                && !(policy.keep_media_awake && t.playing_media)
                && !t.devtools_open
                && !t.capturing
        })
        .collect();
    let mut out = Vec::new();
    for tab in &sleepable {
        if policy.discard_after.is_some_and(|d| idle(tab) >= d) {
            out.push(Transition::Discard(tab.key));
        } else if tab.lifecycle == Lifecycle::Background
            && policy.freeze_after.is_some_and(|d| idle(tab) >= d)
        {
            out.push(Transition::Freeze(tab.key));
        }
    }
    let over_budget =
        matches!((memory_used, policy.memory_budget), (Some(used), Some(budget)) if used > budget);
    if over_budget
        && !out.iter().any(|t| matches!(t, Transition::Discard(_)))
        && let Some(tab) = sleepable.iter().max_by_key(|t| idle(t))
    {
        out.retain(|t| *t != Transition::Freeze(tab.key));
        out.push(Transition::Discard(tab.key));
    }
    out
}

/// One planner over the tabs of several windows of one process (they share its memory, so
/// the budget is theirs together): each window publishes its tabs, [`Board::plan`] plans over
/// all of them at once and says which window each transition is for. Over budget it still
/// discards one tab per call over ALL windows (the one hidden longest), never one per window.
#[derive(Clone, Debug)]
pub struct Board<W, K> {
    windows: Vec<(W, Vec<TabInfo<K>>)>,
}

impl<W, K> Default for Board<W, K> {
    fn default() -> Self {
        Self { windows: Vec::new() }
    }
}

impl<W: Copy + PartialEq, K: Copy + PartialEq> Board<W, K> {
    /// `window`'s tabs now (replacing what it published before).
    pub fn publish(&mut self, window: W, tabs: Vec<TabInfo<K>>) {
        match self.windows.iter_mut().find(|(w, _)| *w == window) {
            Some((_, old)) => *old = tabs,
            None => self.windows.push((window, tabs)),
        }
    }

    /// A window closed: its tabs are no longer planned.
    pub fn forget(&mut self, window: W) {
        self.windows.retain(|(w, _)| *w != window);
    }

    /// How many tabs the board knows of, over all windows.
    pub fn len(&self) -> usize {
        self.windows.iter().map(|(_, t)| t.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// [`plan`] over every window's tabs, each transition with its window. A planned tab's
    /// published state is updated (frozen, discarded), so a second call before the window
    /// publishes again does not plan it twice.
    pub fn plan(
        &mut self,
        policy: &Policy,
        now: Instant,
        memory_used: Option<u64>,
    ) -> Vec<(W, Transition<K>)> {
        let all: Vec<TabInfo<(W, K)>> = self
            .windows
            .iter()
            .flat_map(|(w, tabs)| {
                tabs.iter().map(move |t| TabInfo {
                    key: (*w, t.key),
                    lifecycle: t.lifecycle,
                    hidden_since: t.hidden_since,
                    playing_media: t.playing_media,
                    loading: t.loading,
                    devtools_open: t.devtools_open,
                    capturing: t.capturing,
                })
            })
            .collect();
        let planned: Vec<(W, Transition<K>)> = plan(policy, &all, now, memory_used)
            .into_iter()
            .map(|t| match t {
                Transition::Freeze((w, k)) => (w, Transition::Freeze(k)),
                Transition::Discard((w, k)) => (w, Transition::Discard(k)),
            })
            .collect();
        for (w, transition) in &planned {
            let (key, state) = match *transition {
                Transition::Freeze(k) => (k, Lifecycle::Frozen),
                Transition::Discard(k) => (k, Lifecycle::Discarded),
            };
            if let Some((_, tabs)) = self.windows.iter_mut().find(|(window, _)| window == w)
                && let Some(tab) = tabs.iter_mut().find(|t| t.key == key)
            {
                tab.lifecycle = state;
            }
        }
        planned
    }
}

#[cfg(test)]
mod board_tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn tab(key: u32, hidden_for: Option<Duration>, now: Instant) -> TabInfo<u32> {
        TabInfo {
            key,
            lifecycle: if hidden_for.is_some() { Lifecycle::Background } else { Lifecycle::Active },
            hidden_since: hidden_for.map(|d| now - d),
            playing_media: false,
            loading: false,
            devtools_open: false,
            capturing: false,
        }
    }

    fn budget_only() -> Policy {
        Policy { freeze_after: None, discard_after: None, memory_budget: Some(1000), keep_media_awake: true }
    }

    #[test]
    fn two_windows_over_budget_unload_one_tab_not_one_each() {
        let now = Instant::now() + 120 * MIN;
        let mut board = Board::default();
        board.publish(0u8, vec![tab(1, None, now), tab(2, Some(3 * MIN), now)]);
        board.publish(1u8, vec![tab(10, None, now), tab(11, Some(9 * MIN), now), tab(12, Some(MIN), now)]);
        assert_eq!(board.len(), 5);
        // The tab hidden longest of all windows goes, in the window that has it.
        assert_eq!(board.plan(&budget_only(), now, Some(5000)), [(1, Transition::Discard(11))]);
        // Next check, still over budget: the next one (its own published state is discarded now).
        assert_eq!(board.plan(&budget_only(), now, Some(5000)), [(0, Transition::Discard(2))]);
        assert_eq!(board.plan(&budget_only(), now, Some(5000)), [(1, Transition::Discard(12))]);
        assert!(board.plan(&budget_only(), now, Some(5000)).is_empty(), "only shown tabs are left");
        // Under budget nothing happens.
        board.publish(0, vec![tab(2, Some(3 * MIN), now)]);
        assert!(board.plan(&budget_only(), now, Some(10)).is_empty());
    }

    #[test]
    fn a_closed_window_is_not_planned_and_idle_rules_apply_per_tab() {
        let now = Instant::now() + 120 * MIN;
        let policy = Policy {
            freeze_after: Some(5 * MIN),
            discard_after: Some(60 * MIN),
            memory_budget: None,
            keep_media_awake: true,
        };
        let mut board = Board::default();
        board.publish("a", vec![tab(1, Some(6 * MIN), now)]);
        board.publish("b", vec![tab(1, Some(61 * MIN), now)]);
        let mut planned = board.plan(&policy, now, None);
        planned.sort_by_key(|(w, _)| *w);
        assert_eq!(planned, [("a", Transition::Freeze(1)), ("b", Transition::Discard(1))]);
        board.forget("b");
        board.publish("a", vec![tab(1, Some(6 * MIN), now)]);
        assert_eq!(board.plan(&policy, now, None), [("a", Transition::Freeze(1))]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn policy() -> Policy {
        Policy {
            freeze_after: Some(5 * MIN),
            discard_after: Some(60 * MIN),
            memory_budget: Some(1000),
            keep_media_awake: true,
        }
    }

    fn tab(key: u32, lifecycle: Lifecycle, hidden_for: Option<Duration>, now: Instant) -> TabInfo<u32> {
        TabInfo {
            key,
            lifecycle,
            hidden_since: hidden_for.map(|d| now - d),
            playing_media: false,
            loading: false,
            devtools_open: false,
            capturing: false,
        }
    }

    #[test]
    fn freezes_then_discards_by_idle_time() {
        let now = Instant::now() + 120 * MIN;
        let tabs = [
            tab(0, Lifecycle::Active, None, now),
            tab(1, Lifecycle::Background, Some(MIN), now),
            tab(2, Lifecycle::Background, Some(6 * MIN), now),
            tab(3, Lifecycle::Frozen, Some(61 * MIN), now),
            tab(4, Lifecycle::Frozen, Some(10 * MIN), now),
        ];
        assert_eq!(plan(&policy(), &tabs, now, Some(10)), [Transition::Freeze(2), Transition::Discard(3)]);
    }

    #[test]
    fn tabs_with_devtools_stay_awake_even_over_budget() {
        let now = Instant::now() + 120 * MIN;
        let mut inspected = tab(1, Lifecycle::Background, Some(90 * MIN), now);
        inspected.devtools_open = true;
        let mut tools = tab(2, Lifecycle::Frozen, Some(90 * MIN), now);
        tools.devtools_open = true;
        let idle = tab(3, Lifecycle::Background, Some(7 * MIN), now);
        assert!(plan(&policy(), &[inspected, tools], now, Some(5000)).is_empty());
        // Over budget the idle tab goes, never the one with tools open.
        let planned = plan(&policy(), &[inspected, tools, idle], now, Some(5000));
        assert_eq!(planned, [Transition::Discard(3)]);
        // Not even with "keep media awake" off.
        let mut lax = policy();
        lax.keep_media_awake = false;
        assert!(plan(&lax, &[inspected], now, None).is_empty());
    }

    #[test]
    fn capturing_tabs_are_never_frozen_or_discarded() {
        let now = Instant::now() + 120 * MIN;
        let mut call = tab(1, Lifecycle::Background, Some(90 * MIN), now);
        call.capturing = true;
        let idle = tab(2, Lifecycle::Background, Some(7 * MIN), now);
        let mut lax = policy();
        lax.keep_media_awake = false;
        assert!(plan(&lax, &[call], now, Some(5000)).is_empty());
        assert_eq!(plan(&lax, &[call, idle], now, Some(5000)), [Transition::Discard(2)]);
    }

    #[test]
    fn media_and_loading_tabs_stay_awake() {
        let now = Instant::now() + 120 * MIN;
        let mut playing = tab(1, Lifecycle::Background, Some(90 * MIN), now);
        playing.playing_media = true;
        let mut loading = tab(2, Lifecycle::Background, Some(90 * MIN), now);
        loading.loading = true;
        assert!(plan(&policy(), &[playing, loading], now, Some(5000)).is_empty());
        let mut lax = policy();
        lax.keep_media_awake = false;
        assert_eq!(plan(&lax, &[playing], now, None), [Transition::Discard(1)]);
    }

    #[test]
    fn over_budget_discards_the_longest_hidden() {
        let now = Instant::now() + 120 * MIN;
        let tabs = [
            tab(0, Lifecycle::Active, None, now),
            tab(1, Lifecycle::Background, Some(MIN), now),
            tab(2, Lifecycle::Background, Some(6 * MIN), now),
            tab(3, Lifecycle::Discarded, Some(100 * MIN), now),
        ];
        assert_eq!(plan(&policy(), &tabs, now, Some(2000)), [Transition::Discard(2)]);
        // Never the active tab, even if nothing else is left.
        assert!(plan(&policy(), &tabs[..1], now, Some(2000)).is_empty());
    }

    #[test]
    fn disabled_policy_does_nothing() {
        let now = Instant::now() + 120 * MIN;
        let off =
            Policy { freeze_after: None, discard_after: None, memory_budget: None, keep_media_awake: true };
        assert!(
            plan(&off, &[tab(1, Lifecycle::Background, Some(100 * MIN), now)], now, Some(u64::MAX))
                .is_empty()
        );
    }
}
