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
    /// Over the memory budget, a tab is only discarded once it has been hidden this long: the
    /// tab the user just left (and will likely come back to) is never unloaded seconds after.
    pub min_hidden_before_discard: Duration,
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

/// Why a tab was planned to freeze or discard, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Hidden for `hidden`, at least the policy's `after`.
    Idle { hidden: Duration, after: Duration },
    /// The browser used `used` bytes, more than `budget`; this tab was hidden longest
    /// (`hidden`) of those that may be discarded.
    OverBudget { used: u64, budget: u64, hidden: Duration },
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const MIB: u64 = 1024 * 1024;
        match *self {
            Self::Idle { hidden, after } => {
                write!(f, "hidden for {} s (the rule: {} s)", hidden.as_secs(), after.as_secs())
            }
            Self::OverBudget { used, budget, hidden } => write!(
                f,
                "memory {} MB over the budget of {} MB, hidden longest ({} s)",
                used / MIB,
                budget / MIB,
                hidden.as_secs()
            ),
        }
    }
}

/// What to do with the tabs now. Call every few seconds; over budget, it discards one tab per
/// call (the one hidden longest) so the next memory reading can show the effect.
pub fn plan<K: Copy + PartialEq>(
    policy: &Policy,
    tabs: &[TabInfo<K>],
    now: Instant,
    memory_used: Option<u64>,
) -> Vec<Transition<K>> {
    plan_explained(policy, tabs, now, memory_used).into_iter().map(|(t, _)| t).collect()
}

/// [`plan`], each transition with why it was planned.
///
/// A tab's time in the background counts from when it was last hidden (`hidden_since`), never
/// from when it was opened or last shown: a tab looked at for an hour is not idle the moment
/// it is left. Over the memory budget only tabs hidden at least
/// [`Policy::min_hidden_before_discard`] are discarded, the least recently hidden first.
pub fn plan_explained<K: Copy + PartialEq>(
    policy: &Policy,
    tabs: &[TabInfo<K>],
    now: Instant,
    memory_used: Option<u64>,
) -> Vec<(Transition<K>, Reason)> {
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
        let hidden = idle(tab);
        if let Some(after) = policy.discard_after.filter(|d| hidden >= *d) {
            out.push((Transition::Discard(tab.key), Reason::Idle { hidden, after }));
        } else if tab.lifecycle == Lifecycle::Background
            && let Some(after) = policy.freeze_after.filter(|d| hidden >= *d)
        {
            out.push((Transition::Freeze(tab.key), Reason::Idle { hidden, after }));
        }
    }
    if let (Some(used), Some(budget)) = (memory_used, policy.memory_budget)
        && used > budget
        && !out.iter().any(|(t, _)| matches!(t, Transition::Discard(_)))
        && let Some(tab) =
            sleepable.iter().filter(|t| idle(t) >= policy.min_hidden_before_discard).max_by_key(|t| idle(t))
    {
        out.retain(|(t, _)| *t != Transition::Freeze(tab.key));
        out.push((Transition::Discard(tab.key), Reason::OverBudget { used, budget, hidden: idle(tab) }));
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
        self.plan_explained(policy, now, memory_used).into_iter().map(|p| (p.window, p.transition)).collect()
    }

    /// [`Board::plan`], each transition with why, and the `hidden_since` it was planned with
    /// (a window's published tabs can be a check old: the window carries a transition out only
    /// while its tab is still hidden since then).
    pub fn plan_explained(
        &mut self,
        policy: &Policy,
        now: Instant,
        memory_used: Option<u64>,
    ) -> Vec<Planned<W, K>> {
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
        let hidden_since = |key: (W, K)| all.iter().find(|t| t.key == key).and_then(|t| t.hidden_since);
        let planned: Vec<Planned<W, K>> = plan_explained(policy, &all, now, memory_used)
            .into_iter()
            .map(|(t, reason)| {
                let ((window, key), transition) = match t {
                    Transition::Freeze(k) => (k, Transition::Freeze(k.1)),
                    Transition::Discard(k) => (k, Transition::Discard(k.1)),
                };
                Planned { window, transition, reason, hidden_since: hidden_since((window, key)) }
            })
            .collect();
        for p in &planned {
            let (key, state) = match p.transition {
                Transition::Freeze(k) => (k, Lifecycle::Frozen),
                Transition::Discard(k) => (k, Lifecycle::Discarded),
            };
            if let Some((_, tabs)) = self.windows.iter_mut().find(|(window, _)| *window == p.window)
                && let Some(tab) = tabs.iter_mut().find(|t| t.key == key)
            {
                tab.lifecycle = state;
            }
        }
        planned
    }
}

/// One transition [`Board::plan_explained`] planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planned<W, K> {
    pub window: W,
    pub transition: Transition<K>,
    pub reason: Reason,
    /// The tab's `hidden_since` as the window last published it.
    pub hidden_since: Option<Instant>,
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
        Policy {
            freeze_after: None,
            discard_after: None,
            memory_budget: Some(1000),
            min_hidden_before_discard: Duration::ZERO,
            keep_media_awake: true,
        }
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
            min_hidden_before_discard: Duration::ZERO,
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
            min_hidden_before_discard: Duration::ZERO,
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
        let off = Policy {
            freeze_after: None,
            discard_after: None,
            memory_budget: None,
            min_hidden_before_discard: Duration::ZERO,
            keep_media_awake: true,
        };
        assert!(
            plan(&off, &[tab(1, Lifecycle::Background, Some(100 * MIN), now)], now, Some(u64::MAX))
                .is_empty()
        );
    }

    /// The defaults (pause after 10 min, unload after 20 min, budget on) with a one minute floor.
    fn defaults(budget: Option<u64>) -> Policy {
        Policy {
            freeze_after: Some(10 * MIN),
            discard_after: Some(20 * MIN),
            memory_budget: budget,
            min_hidden_before_discard: MIN,
            keep_media_awake: true,
        }
    }

    /// A tab on a fake clock: shown, then hidden, as the browser's `wake`/`mark_hidden` do.
    fn hidden_at(key: u32, lifecycle: Lifecycle, since: Instant) -> TabInfo<u32> {
        TabInfo {
            key,
            lifecycle,
            hidden_since: Some(since),
            playing_media: false,
            loading: false,
            devtools_open: false,
            capturing: false,
        }
    }

    #[test]
    fn a_tab_looked_at_for_long_is_not_idle_when_left() {
        let start = Instant::now();
        // Tab 1 shown for 25 minutes (longer than the unload time), then the user switches to
        // tab 2: tab 1's background time starts now.
        let left = start + 25 * MIN;
        let shown = TabInfo {
            lifecycle: Lifecycle::Active,
            hidden_since: None,
            ..hidden_at(2, Lifecycle::Active, left)
        };
        let policy = defaults(None);
        let tabs = [hidden_at(1, Lifecycle::Background, left), shown];
        assert!(plan(&policy, &tabs, left + Duration::from_secs(2), Some(1)).is_empty());
        assert!(plan(&policy, &tabs, left + 9 * MIN, Some(1)).is_empty());
        assert_eq!(
            plan_explained(&policy, &tabs, left + 10 * MIN, None),
            [(Transition::Freeze(1), Reason::Idle { hidden: 10 * MIN, after: 10 * MIN })]
        );
        let frozen = [hidden_at(1, Lifecycle::Frozen, left), shown];
        assert!(plan(&policy, &frozen, left + 19 * MIN, None).is_empty());
        assert_eq!(plan(&policy, &frozen, left + 20 * MIN, None), [Transition::Discard(1)]);
    }

    #[test]
    fn over_budget_never_unloads_a_tab_just_left() {
        let start = Instant::now();
        let left = start + 25 * MIN;
        let shown = TabInfo {
            lifecycle: Lifecycle::Active,
            hidden_since: None,
            ..hidden_at(9, Lifecycle::Active, left)
        };
        // Every other tab is unloaded already; memory stays over the budget (the browser
        // itself is bigger than it).
        let tabs =
            [hidden_at(1, Lifecycle::Background, left), hidden_at(2, Lifecycle::Discarded, start), shown];
        let policy = defaults(Some(1000));
        for s in [2, 5, 30, 59] {
            assert!(plan(&policy, &tabs, left + Duration::from_secs(s), Some(5000)).is_empty(), "{s} s");
        }
        assert_eq!(
            plan_explained(&policy, &tabs, left + MIN, Some(5000)),
            [(Transition::Discard(1), Reason::OverBudget { used: 5000, budget: 1000, hidden: MIN })]
        );
    }

    #[test]
    fn over_budget_unloads_the_least_recently_hidden() {
        let now = Instant::now() + 120 * MIN;
        let tabs = [
            hidden_at(1, Lifecycle::Background, now - 2 * MIN),
            hidden_at(2, Lifecycle::Frozen, now - 15 * MIN),
            hidden_at(3, Lifecycle::Background, now - 5 * MIN),
            hidden_at(4, Lifecycle::Background, now - Duration::from_secs(3)),
        ];
        assert_eq!(plan(&defaults(Some(1000)), &tabs, now, Some(5000)), [Transition::Discard(2)]);
        let rest = [tabs[0], tabs[3]];
        assert_eq!(plan(&defaults(Some(1000)), &rest, now, Some(5000)), [Transition::Discard(1)]);
        assert!(plan(&defaults(Some(1000)), &rest[1..], now, Some(5000)).is_empty());
    }

    #[test]
    fn board_reports_why_and_the_hidden_time_it_planned_with() {
        let left = Instant::now() + 25 * MIN;
        let mut board = Board::default();
        board.publish("w", vec![hidden_at(1, Lifecycle::Background, left)]);
        let policy = defaults(Some(1000));
        assert!(board.plan_explained(&policy, left + Duration::from_secs(2), Some(5000)).is_empty());
        let planned = board.plan_explained(&policy, left + 2 * MIN, Some(5000));
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].transition, Transition::Discard(1));
        assert_eq!(planned[0].hidden_since, Some(left));
        assert!(matches!(planned[0].reason, Reason::OverBudget { .. }));
        assert!(planned[0].reason.to_string().contains("over the budget"), "{}", planned[0].reason);
    }
}
