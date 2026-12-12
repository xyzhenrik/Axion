//! Click probe (a test aid): clicks into the page at given times, as a mouse would, so a
//! capture run can press a page's buttons (they need a real user gesture).
//!
//! `AXION_CLICK_PROBE=START_S:X,Y;START_S:X,Y;...` clicks the page at X,Y (logical pixels in the
//! page) START_S seconds after start, once per entry. `START_S:hover:X,Y` only moves the pointer there. `START_S:ctrl+LETTER` presses that key
//! chord on the page instead (Ctrl+C after a click that selected text).
//! `START_S:move:X,Y` moves the pointer to X,Y in the window (hovers the chrome there).
//! `START_S:drag:X0,Y0>X1,Y1@SECS` drags in the window's chrome (logical pixels in the window):
//! presses at X0,Y0, moves to X1,Y1 in SECS (60 steps a second), lets go there, and keeps
//! nudging the pointer for a second so frames keep coming for a capture (`AXION_CAPTURE_FRAMES`).

use std::time::Duration;

/// One click.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub after: Duration,
    pub x: f32,
    pub y: f32,
    /// A Ctrl+letter chord instead of a click.
    pub ctrl: Option<char>,
    /// Only moves the pointer there (a tooltip needs it to rest).
    pub hover: bool,
    /// A step of a drag in the window's chrome (x, y in the window) instead of a page click.
    pub chrome: Option<Chrome>,
}

/// A step of a drag in the window's chrome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chrome {
    Press,
    Move,
    Release,
}

/// Steps a second of a chrome drag.
const DRAG_STEPS_PER_SECOND: f32 = 60.0;

/// `X0,Y0>X1,Y1@SECS` after `after`: the drag's steps.
fn drag(after: Duration, spec: &str) -> Option<Vec<Click>> {
    let (path, secs) = spec.split_once('@')?;
    let (from, to) = path.split_once('>')?;
    let point = |p: &str| -> Option<(f32, f32)> {
        let (x, y) = p.split_once(',')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    };
    let ((x0, y0), (x1, y1)) = (point(from)?, point(to)?);
    let secs: f32 = secs.trim().parse().ok().filter(|s: &f32| s.is_finite() && *s > 0.0)?;
    let step = |t: f32, x: f32, y: f32, chrome| Click {
        after: after + Duration::from_secs_f32(t),
        x,
        y,
        ctrl: None,
        hover: false,
        chrome: Some(chrome),
    };
    let n = (secs * DRAG_STEPS_PER_SECOND).ceil() as usize;
    let mut out = vec![step(0.0, x0, y0, Chrome::Press)];
    for i in 1..=n {
        let k = i as f32 / n as f32;
        out.push(step(secs * k, x0 + (x1 - x0) * k, y0 + (y1 - y0) * k, Chrome::Move));
    }
    out.push(step(secs + 0.5 / DRAG_STEPS_PER_SECOND, x1, y1, Chrome::Release));
    for i in 1..=DRAG_STEPS_PER_SECOND as usize {
        let nudge = if i % 2 == 0 { 0.0 } else { 0.5 };
        out.push(step(secs + i as f32 / DRAG_STEPS_PER_SECOND, x1, y1 + nudge, Chrome::Move));
    }
    Some(out)
}

/// Parses the value of `AXION_CLICK_PROBE`; entries that don't parse are skipped.
pub fn parse(value: &str) -> Vec<Click> {
    let mut clicks: Vec<Click> = value
        .split(';')
        .filter_map(|entry| {
            let (after, pos) = entry.trim().split_once(':')?;
            let after = Duration::from_secs_f32(after.trim().parse().ok()?);
            if let Some(spec) = pos.trim().strip_prefix("drag:") {
                return drag(after, spec);
            }
            if let Some(at) = pos.trim().strip_prefix("move:") {
                // The pointer moves to X,Y in the window (hovers the chrome there).
                let (x, y) = at.split_once(',')?;
                let (x, y) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
                let chrome = Some(Chrome::Move);
                return Some(vec![Click { after, x, y, ctrl: None, hover: false, chrome }]);
            }
            let (pos, hover) = match pos.trim().strip_prefix("hover:") {
                Some(rest) => (rest, true),
                None => (pos, false),
            };
            if let Some(letter) = pos.trim().strip_prefix("ctrl+") {
                let mut chars = letter.chars();
                let letter = chars.next().filter(|c| c.is_ascii_alphabetic() && chars.next().is_none())?;
                return Some(vec![Click {
                    after,
                    x: 0.0,
                    y: 0.0,
                    ctrl: Some(letter),
                    hover: false,
                    chrome: None,
                }]);
            }
            let (x, y) = pos.split_once(',')?;
            let (x, y) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
            Some(vec![Click { after, x, y, ctrl: None, hover, chrome: None }])
        })
        .flatten()
        .collect();
    clicks.sort_by_key(|c| c.after);
    clicks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_parsed_in_time_order() {
        let clicks = parse("9:10,20; 4.5:100,200;nonsense;3:x,1");
        assert_eq!(clicks.len(), 2);
        assert_eq!(
            clicks[0],
            Click {
                after: Duration::from_secs_f32(4.5),
                x: 100.0,
                y: 200.0,
                ctrl: None,
                hover: false,
                chrome: None
            }
        );
        assert_eq!(clicks[1].after, Duration::from_secs(9));
    }

    #[test]
    fn a_hover_only_moves_the_pointer() {
        let clicks = parse("2:hover:10,20;3:30,40");
        assert!(clicks[0].hover && (clicks[0].x, clicks[0].y) == (10.0, 20.0));
        assert!(!clicks[1].hover);
    }

    #[test]
    fn a_key_chord_is_an_entry_too() {
        let clicks = parse("2:10,20;3:ctrl+c;4:ctrl+copy;5:ctrl+1");
        assert_eq!(clicks.len(), 2);
        assert_eq!(
            clicks[1],
            Click {
                after: Duration::from_secs(3),
                x: 0.0,
                y: 0.0,
                ctrl: Some('c'),
                hover: false,
                chrome: None
            }
        );
    }

    #[test]
    fn a_chrome_drag_presses_moves_and_lets_go() {
        let steps = parse("2:drag:10,20>70,20@0.5");
        assert_eq!(steps[0].chrome, Some(Chrome::Press));
        assert_eq!((steps[0].x, steps[0].y, steps[0].after), (10.0, 20.0, Duration::from_secs(2)));
        let release = steps.iter().position(|s| s.chrome == Some(Chrome::Release)).expect("release");
        assert_eq!(release, 31, "30 moves first");
        assert_eq!(steps[release - 1].x, 70.0);
        assert!(steps[release + 1..].iter().all(|s| s.chrome == Some(Chrome::Move) && s.x == 70.0));
        assert!(steps.windows(2).all(|w| w[0].after <= w[1].after), "in order");
    }
}
