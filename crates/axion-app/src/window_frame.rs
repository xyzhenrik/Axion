//! Client-side window decorations (`window.decorations = "custom"`): the window has no title
//! bar from the desktop, so Axion draws the window buttons itself (macOS-style "traffic
//! lights" in the toolbar), moves the window by dragging empty toolbar space and resizes it
//! from a strip along its edges.
//!
//! This module holds the logic that needs no window: where a press on the edge resizes
//! ([`resize_hit`]), which cursor goes with it and whether the window buttons show at all
//! ([`lights_wanted`]). The kit draws the buttons (`axion_kit::controls::window_buttons`, placed
//! by `browser::screens`), `browser.rs` routes the pointer to the winit calls.

use axion_compositor::Rect;
use axion_config::{Config, ControlsSide, WindowBehavior, WindowDecorations};
use glam::Vec2;
use winit::event::MouseButton;
use winit::window::{CursorIcon, ResizeDirection};

/// One of the window buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Light {
    Close,
    Minimize,
    Zoom,
}

impl Light {
    /// The button's key under the window buttons' group (`axion_kit`'s `window_buttons`).
    pub fn key(self) -> &'static str {
        match self {
            Light::Close => "close",
            Light::Minimize => "minimize",
            Light::Zoom => "zoom",
        }
    }
}

/// The smallest inner size (logical px) a window gets: `window.min_width` x `window.min_height`,
/// never below what the toolbar and the panels need to lay out at all (`HARD_MIN`).
pub fn min_inner_size(window: &WindowBehavior) -> (f64, f64) {
    (f64::from(window.min_width.max(HARD_MIN.0)), f64::from(window.min_height.max(HARD_MIN.1)))
}

/// A floor under the configured minimum, so a typo cannot make the window unusable.
const HARD_MIN: (f32, f32) = (320.0, 240.0);

/// How far the window buttons reach in from the window's right edge (logical px), or 0 when
/// they are not at the right (or not drawn): the room a full-window screen keeps free at its
/// top right so its own controls stay clear of them.
pub fn right_lights_room(config: &Config, fullscreen: bool) -> f32 {
    if !lights_wanted(config, fullscreen) || config.window.controls_side != ControlsSide::Right {
        return 0.0;
    }
    let l = &config.layout;
    let first_left = (l.traffic_light_center_x - l.traffic_light_size / 2.0).max(0.0);
    first_left + 3.0 * l.traffic_light_size + 2.0 * l.traffic_light_gap + l.traffic_light_margin
}

/// Whether the lights are drawn at all: only with custom decorations, and never in fullscreen.
pub fn lights_wanted(config: &Config, fullscreen: bool) -> bool {
    config.window.decorations == WindowDecorations::Custom && !fullscreen
}

/// Where a press at `p` in a window of `size` (logical px) starts a resize: the strip along
/// the edges is `border` wide; the corners reach `2 * border` along each edge. `None` in the
/// middle, outside the window, or when resizing is off (`enabled` is false while maximized or
/// fullscreen, and with the system's own frame).
pub fn resize_hit(p: Vec2, size: Vec2, border: f32, enabled: bool) -> Option<ResizeDirection> {
    if !enabled || border <= 0.0 || p.x < 0.0 || p.y < 0.0 || p.x >= size.x || p.y >= size.y {
        return None;
    }
    let corner = 2.0 * border;
    let left = p.x < border;
    let right = p.x >= size.x - border;
    let top = p.y < border;
    let bottom = p.y >= size.y - border;
    let near_left = p.x < corner;
    let near_right = p.x >= size.x - corner;
    let near_top = p.y < corner;
    let near_bottom = p.y >= size.y - corner;
    Some(match () {
        _ if (top && near_left) || (left && near_top) => ResizeDirection::NorthWest,
        _ if (top && near_right) || (right && near_top) => ResizeDirection::NorthEast,
        _ if (bottom && near_left) || (left && near_bottom) => ResizeDirection::SouthWest,
        _ if (bottom && near_right) || (right && near_bottom) => ResizeDirection::SouthEast,
        _ if top => ResizeDirection::North,
        _ if bottom => ResizeDirection::South,
        _ if left => ResizeDirection::West,
        _ if right => ResizeDirection::East,
        _ => return None,
    })
}

/// The pointer shape over a resize edge.
pub fn resize_cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::NResize,
        ResizeDirection::South => CursorIcon::SResize,
        ResizeDirection::East => CursorIcon::EResize,
        ResizeDirection::West => CursorIcon::WResize,
        ResizeDirection::NorthEast => CursorIcon::NeResize,
        ResizeDirection::NorthWest => CursorIcon::NwResize,
        ResizeDirection::SouthEast => CursorIcon::SeResize,
        ResizeDirection::SouthWest => CursorIcon::SwResize,
    }
}

/// Whether the edges resize the window: custom frame, and the window is a free-floating one.
pub fn resize_enabled(config: &Config, maximized: bool, fullscreen: bool) -> bool {
    config.window.decorations == WindowDecorations::Custom && !maximized && !fullscreen
}

/// Where a screen lets the window be moved: its bars, less the controls on them (logical px).
/// A screen built on the component kit reports both after layout.
#[derive(Debug, Default)]
pub struct DragRegions {
    bars: Vec<Rect>,
    controls: Vec<Rect>,
}

#[cfg_attr(not(test), expect(dead_code, reason = "filled once the toolbar is built on the kit"))]
impl DragRegions {
    pub fn clear(&mut self) {
        self.bars.clear();
        self.controls.clear();
    }

    /// Free space of this area moves the window.
    pub fn add_bar(&mut self, area: Rect) {
        self.bars.push(area);
    }

    /// A button, field or tab: a press there is its own.
    pub fn add_control(&mut self, area: Rect) {
        self.controls.push(area);
    }
}

impl DragRegions {
    pub fn contains(&self, p: Vec2) -> bool {
        self.bars.iter().any(|r| r.contains(p)) && !self.controls.iter().any(|r| r.contains(p))
    }
}

/// What a press on a drag region does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramePress {
    Move,
    ToggleMaximize,
    /// The desktop's window menu.
    Menu,
}

/// `clicks` counts presses in quick succession: every second one maximizes or restores.
pub fn frame_press(button: MouseButton, clicks: u32) -> Option<FramePress> {
    match button {
        MouseButton::Left if clicks >= 2 && clicks.is_multiple_of(2) => Some(FramePress::ToggleMaximize),
        MouseButton::Left => Some(FramePress::Move),
        MouseButton::Right => Some(FramePress::Menu),
        _ => None,
    }
}

/// The corner radius (logical px) the window is cut to: none while maximized or fullscreen,
/// with the system frame, or where the surface cannot show transparency.
pub fn window_corner_radius(config: &Config, maximized: bool, fullscreen: bool, transparent: bool) -> f32 {
    if config.window.decorations == WindowDecorations::Custom && !maximized && !fullscreen && transparent {
        config.layout.window_corner_radius.max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = Vec2::new(1000.0, 700.0);
    const BORDER: f32 = 6.0;

    fn hit(x: f32, y: f32) -> Option<ResizeDirection> {
        resize_hit(Vec2::new(x, y), SIZE, BORDER, true)
    }

    #[test]
    fn every_edge_and_corner_resizes_in_its_direction() {
        assert_eq!(hit(500.0, 2.0), Some(ResizeDirection::North));
        assert_eq!(hit(500.0, 697.0), Some(ResizeDirection::South));
        assert_eq!(hit(2.0, 350.0), Some(ResizeDirection::West));
        assert_eq!(hit(997.0, 350.0), Some(ResizeDirection::East));
        assert_eq!(hit(2.0, 2.0), Some(ResizeDirection::NorthWest));
        assert_eq!(hit(997.0, 2.0), Some(ResizeDirection::NorthEast));
        assert_eq!(hit(2.0, 697.0), Some(ResizeDirection::SouthWest));
        assert_eq!(hit(997.0, 697.0), Some(ResizeDirection::SouthEast));
    }

    #[test]
    fn corners_reach_twice_the_border_along_the_edges() {
        // On the top edge, 11 px from the left: still the corner; 13 px: the edge.
        assert_eq!(hit(11.0, 2.0), Some(ResizeDirection::NorthWest));
        assert_eq!(hit(13.0, 2.0), Some(ResizeDirection::North));
        // The same down the left edge.
        assert_eq!(hit(2.0, 11.0), Some(ResizeDirection::NorthWest));
        assert_eq!(hit(2.0, 13.0), Some(ResizeDirection::West));
        assert_eq!(hit(997.0, 690.0), Some(ResizeDirection::SouthEast));
        assert_eq!(hit(988.0, 697.0), Some(ResizeDirection::SouthEast));
        assert_eq!(hit(986.0, 697.0), Some(ResizeDirection::South));
        assert_eq!(hit(988.0, 690.0), None, "the corner is the strips' L, not a square");
    }

    #[test]
    fn the_inside_and_the_outside_do_not_resize() {
        assert_eq!(hit(500.0, 350.0), None);
        assert_eq!(hit(BORDER, 350.0), None);
        assert_eq!(hit(500.0, BORDER), None);
        assert_eq!(hit(-1.0, 10.0), None);
        assert_eq!(hit(1000.0, 10.0), None);
        assert_eq!(hit(10.0, 700.0), None);
    }

    #[test]
    fn nothing_resizes_when_it_is_off() {
        assert_eq!(resize_hit(Vec2::new(2.0, 2.0), SIZE, BORDER, false), None);
        assert_eq!(resize_hit(Vec2::new(2.0, 2.0), SIZE, 0.0, true), None);
        let mut config = Config::default();
        assert!(resize_enabled(&config, false, false));
        assert!(!resize_enabled(&config, true, false), "maximized");
        assert!(!resize_enabled(&config, false, true), "fullscreen");
        config.window.decorations = WindowDecorations::System;
        assert!(!resize_enabled(&config, false, false), "the desktop's frame resizes");
    }

    #[test]
    fn a_drag_region_is_a_bar_without_its_controls() {
        let mut regions = DragRegions::default();
        assert!(!regions.contains(Vec2::new(5.0, 5.0)));
        regions.add_bar(Rect::new(0.0, 0.0, 800.0, 52.0));
        regions.add_control(Rect::new(100.0, 8.0, 36.0, 36.0));
        assert!(regions.contains(Vec2::new(60.0, 20.0)));
        assert!(!regions.contains(Vec2::new(110.0, 20.0)), "on a button");
        assert!(!regions.contains(Vec2::new(60.0, 80.0)), "below the bar");
        regions.clear();
        assert!(!regions.contains(Vec2::new(60.0, 20.0)));
    }

    #[test]
    fn a_double_click_maximizes_and_a_right_click_opens_the_menu() {
        assert_eq!(frame_press(MouseButton::Left, 1), Some(FramePress::Move));
        assert_eq!(frame_press(MouseButton::Left, 2), Some(FramePress::ToggleMaximize));
        assert_eq!(frame_press(MouseButton::Left, 3), Some(FramePress::Move));
        assert_eq!(frame_press(MouseButton::Right, 1), Some(FramePress::Menu));
        assert_eq!(frame_press(MouseButton::Middle, 1), None);
    }

    #[test]
    fn every_direction_has_its_own_cursor() {
        let all = [
            ResizeDirection::North,
            ResizeDirection::South,
            ResizeDirection::East,
            ResizeDirection::West,
            ResizeDirection::NorthEast,
            ResizeDirection::NorthWest,
            ResizeDirection::SouthEast,
            ResizeDirection::SouthWest,
        ];
        let cursors: Vec<CursorIcon> = all.iter().map(|&d| resize_cursor(d)).collect();
        for (i, a) in cursors.iter().enumerate() {
            assert!(!cursors[i + 1..].contains(a), "{a:?} is shared");
        }
        assert_eq!(resize_cursor(ResizeDirection::NorthWest), CursorIcon::NwResize);
        assert_eq!(resize_cursor(ResizeDirection::East), CursorIcon::EResize);
    }

    #[test]
    fn the_lights_are_red_yellow_green_left_to_right() {
        let lights = [Light::Close, Light::Minimize, Light::Zoom];
        assert_eq!(lights.map(Light::key), ["close", "minimize", "zoom"]);
    }

    #[test]
    fn lights_show_only_with_custom_decorations_and_never_in_fullscreen() {
        let mut config = Config::default();
        assert!(lights_wanted(&config, false));
        assert!(!lights_wanted(&config, true));
        config.window.decorations = WindowDecorations::System;
        assert!(!lights_wanted(&config, false));
    }

    #[test]
    fn the_smallest_window_follows_the_settings_but_never_goes_below_the_floor() {
        let mut config = Config::default();
        assert_eq!(min_inner_size(&config.window), (640.0, 480.0));
        config.window.min_width = 800.0;
        assert_eq!(min_inner_size(&config.window).0, 800.0);
        config.window.min_width = 10.0;
        config.window.min_height = 0.0;
        assert_eq!(min_inner_size(&config.window), (f64::from(HARD_MIN.0), f64::from(HARD_MIN.1)));
    }

    #[test]
    fn screens_keep_room_at_the_right_only_for_buttons_on_the_right() {
        let mut config = Config::default();
        assert_eq!(right_lights_room(&config, false), 0.0, "buttons at the left");
        config.window.controls_side = ControlsSide::Right;
        let room = right_lights_room(&config, false);
        let l = &config.layout;
        assert!(room > 3.0 * l.traffic_light_size + 2.0 * l.traffic_light_gap, "all three buttons");
        assert_eq!(right_lights_room(&config, true), 0.0, "no buttons in fullscreen");
        config.window.decorations = WindowDecorations::System;
        assert_eq!(right_lights_room(&config, false), 0.0, "the desktop's frame has its own");
    }

    #[test]
    fn the_corners_are_square_unless_a_free_custom_window_can_be_transparent() {
        let mut config = Config::default();
        assert_eq!(window_corner_radius(&config, false, false, true), config.layout.window_corner_radius);
        assert_eq!(window_corner_radius(&config, true, false, true), 0.0, "maximized");
        assert_eq!(window_corner_radius(&config, false, true, true), 0.0, "fullscreen");
        assert_eq!(window_corner_radius(&config, false, false, false), 0.0, "opaque surface");
        config.window.decorations = WindowDecorations::System;
        assert_eq!(window_corner_radius(&config, false, false, true), 0.0, "the desktop's frame");
    }
}
