//! Answers of the process's worker threads on their way to the window that asked.
//!
//! The list and suggestion workers (`list_worker`, `suggest_worker`) belong to the account's
//! process; each window holds a port to them (`ListPort`, `SuggestPort`). A request carries its
//! window in the top bits of its generation ([`tag`]), the worker keeps only the newest
//! request per window (and channel), and the port that polls sorts the answers: its own come
//! back (untagged), the others wait in the shared [`Waiting`] for their window's next poll. With
//! one window (number 0) a tagged generation is the generation itself.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The bits of a generation that count; the window's number sits above them.
const WINDOW_SHIFT: u32 = 48;
const GENERATION_MASK: u64 = (1 << WINDOW_SHIFT) - 1;

/// `generation` of window `window` (the window's number goes into the top bits).
pub fn tag(window: u32, generation: u64) -> u64 {
    (u64::from(window) << WINDOW_SHIFT) | (generation & GENERATION_MASK)
}

/// The window a tagged generation belongs to.
pub fn window_of(tagged: u64) -> u32 {
    u32::try_from(tagged >> WINDOW_SHIFT).unwrap_or(u32::MAX)
}

/// The window's own generation of a tagged one.
pub fn untag(tagged: u64) -> u64 {
    tagged & GENERATION_MASK
}

/// Answers that arrived for other windows than the one that polled.
pub struct Waiting<T>(Rc<RefCell<HashMap<u32, Vec<T>>>>);

impl<T> Clone for Waiting<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T> Default for Waiting<T> {
    fn default() -> Self {
        Self(Rc::default())
    }
}

impl<T> Waiting<T> {
    /// Sorts what a worker answered by window (`window_of`) and returns `window`'s answers:
    /// those that waited for it first, then the new ones, in the order they came.
    pub fn sort(&self, window: u32, arrived: Vec<T>, window_of: impl Fn(&T) -> u32) -> Vec<T> {
        let mut waiting = self.0.borrow_mut();
        let mut mine = waiting.remove(&window).unwrap_or_default();
        for answer in arrived {
            let owner = window_of(&answer);
            if owner == window {
                mine.push(answer);
            } else {
                waiting.entry(owner).or_default().push(answer);
            }
        }
        mine
    }

    /// A window closed: what waited for it goes.
    pub fn forget(&self, window: u32) {
        self.0.borrow_mut().remove(&window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_zero_keeps_its_generations() {
        assert_eq!(tag(0, 41), 41);
        assert_eq!(untag(tag(3, 41)), 41);
        assert_eq!(window_of(tag(3, 41)), 3);
        assert_ne!(tag(1, 41), tag(2, 41));
    }

    #[test]
    fn each_window_gets_its_own_answers() {
        let waiting = Waiting::<u64>::default();
        let arrived = vec![tag(0, 1), tag(1, 1), tag(0, 2), tag(1, 2)];
        assert_eq!(waiting.sort(0, arrived, |a| window_of(*a)), vec![tag(0, 1), tag(0, 2)]);
        // Window 1 polls later: what came for it waited, then what is new.
        assert_eq!(
            waiting.sort(1, vec![tag(1, 3)], |a| window_of(*a)),
            vec![tag(1, 1), tag(1, 2), tag(1, 3)]
        );
        assert!(waiting.sort(1, Vec::new(), |a| window_of(*a)).is_empty());
        waiting.sort(0, vec![tag(2, 9)], |a| window_of(*a));
        waiting.forget(2);
        assert!(waiting.sort(2, Vec::new(), |a| window_of(*a)).is_empty());
    }
}
