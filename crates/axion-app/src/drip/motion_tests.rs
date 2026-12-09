//! Measured motion of the drip (see docs/physics.md).

use super::*;

/// Measured motion of one drip run: when it is at rest, and the most it ever passes its target.
#[derive(Debug, Default)]
struct Run {
    peak_px: f32,
    settle_s: f32,
    done_s: f32,
}

const DT: f32 = 1.0 / 240.0;

fn run_open(drip: &mut Drip, config: &Config, anchor: Frame, start: Frame, target: Frame) -> Run {
    drip.open_from(config, anchor, start, target);
    let from = edges_of(drip.frame());
    let to = edges_of(target);
    let mut run = Run::default();
    let mut t = 0.0;
    for _ in 0..(3.0 / DT) as usize {
        let phase = drip.step(DT);
        t += DT;
        let now = edges_of(drip.frame());
        for i in 0..4 {
            let dir = (to[i] - from[i]).signum();
            let travel = (to[i] - from[i]).abs().max(1.0);
            run.peak_px = run.peak_px.max((now[i] - to[i]) * dir);
            if (now[i] - to[i]).abs() > 0.01 * travel {
                run.settle_s = t;
            }
        }
        if phase == Phase::Open {
            run.done_s = t;
            break;
        }
    }
    run
}

fn run_close(drip: &mut Drip, config: &Config) -> Run {
    drip.close(config);
    let mut run = Run::default();
    let mut t = 0.0;
    for _ in 0..(3.0 / DT) as usize {
        let phase = drip.step(DT);
        t += DT;
        if phase == Phase::Closed {
            run.done_s = t;
            break;
        }
    }
    run
}

/// (name, anchor, start, target)
fn scenarios() -> Vec<(&'static str, Frame, Frame, Frame)> {
    let sliver = |a: Frame| Frame::new(a.origin.x, a.center().y, a.size.x, 0.0);
    let a1 = Frame::new(560.0, 14.0, 300.0, 36.0); // the address field (Settings origin)
    let t1 = Frame::new(220.0, 80.0, 760.0, 560.0);
    let a2 = Frame::new(1180.0, 14.0, 34.0, 34.0); // a toolbar button
    let t2 = Frame::new(900.0, 58.0, 320.0, 260.0);
    let a3 = Frame::new(500.0, 300.0, 4.0, 4.0); // a context menu from the pointer
    let t3 = Frame::new(500.0, 300.0, 220.0, 300.0);
    vec![
        ("sheet (Settings/History)", a1, sliver(a1), t1),
        ("popover (Shields)", a2, a2, t2),
        ("context menu", a3, a3, t3),
    ]
}

#[test]
fn every_surface_lands_without_overshoot_inside_the_kits_time() {
    let config = Config::default();
    for (name, anchor, start, target) in scenarios() {
        let mut drip = Drip::new();
        let open = run_open(&mut drip, &config, anchor, start, target);
        // The kit's EMERGE: settled (within 1 %) by about 0.45 s, never past the target.
        assert!(open.peak_px <= 1e-3, "{name}: passes its target by {}px", open.peak_px);
        assert!(open.settle_s <= 0.45, "{name}: settles in {}s", open.settle_s);
        let close = run_close(&mut drip, &config);
        assert!(close.done_s > 0.0 && close.done_s <= 0.4, "{name}: closes in {}s", close.done_s);
        assert!(close.done_s < open.done_s, "{name}: closing is not quicker");
    }
}

#[test]
fn a_closing_surface_never_passes_the_origin_even_with_momentum() {
    let config = Config::default();
    let anchor = Frame::new(1180.0, 14.0, 34.0, 34.0);
    let target = Frame::new(900.0, 58.0, 320.0, 260.0);
    let mut drip = Drip::new();
    drip.open(&config, anchor, target);
    // Closed while still opening, with every edge in motion.
    for _ in 0..24 {
        drip.step(DT);
    }
    // Which side of the anchor's edge each edge starts on.
    let a = edges_of(anchor);
    let side: Vec<f32> = edges_of(drip.frame()).iter().zip(a).map(|(e, a)| (e - a).signum()).collect();
    drip.close(&config);
    for _ in 0..(1.0 / DT) as usize {
        if drip.step(DT) == Phase::Closed {
            break;
        }
        // Every edge moves towards the anchor's and never crosses it.
        let f = edges_of(drip.frame());
        for i in 0..4 {
            assert!((f[i] - a[i]) * side[i] >= -2.0, "edge {i} crossed the anchor: {} vs {}", f[i], a[i]);
        }
    }
    assert_eq!(drip.phase(), Phase::Closed);
}

#[test]
fn reduce_motion_fades_in_place_without_travel_or_overshoot() {
    let mut config = Config::default();
    config.glass.reduce_motion = true;
    let anchor = Frame::new(1180.0, 14.0, 34.0, 34.0);
    let target = Frame::new(900.0, 58.0, 320.0, 260.0);
    let mut drip = Drip::new();
    drip.open(&config, anchor, target);
    assert!(drip.fades());
    let lo = config.motion.fade_scale_from;
    let mut last = 0.0;
    for _ in 0..(1.0 / DT) as usize {
        drip.step(DT);
        let f = drip.frame();
        // Scale between the start of the fade and full size, never above it; no travel.
        let k = f.size.x / target.size.x;
        assert!(k >= lo - 1e-3 && k <= 1.0 + 1e-3, "scale {k}");
        assert!((f.center() - target.center()).length() < 0.5);
        assert!(drip.fade() >= last - 1e-5 && drip.fade() <= 1.0);
        last = drip.fade();
    }
    assert_eq!(drip.phase(), Phase::Open);
    assert!(drip.fade() > 0.99);
}
