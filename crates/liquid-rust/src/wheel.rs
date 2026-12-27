//! Wheels and trackpads, which every system reports in another way, told alike.
//!
//! Interfaces want to know when fingers begin to scroll and when they leave, for things such as
//! swiping a row. macOS and Wayland say so. X11 only tells when they leave, and only with some
//! drivers. Windows does not tell at all, and goes on scrolling by itself afterwards.

// Every system needs another part of this.
#![cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]

use crate::core::Input;
use crate::event::WheelPhase;
use crate::ui::is_aimed;
use crate::{Point, pt};

/// How far one notch of a wheel scrolls, in logical pixels.
pub(crate) const NOTCH: f32 = 60.0;

/// How a trackpad reports the end of a gesture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum End {
    /// With [`Strokes::end`]. It may still get lost, for example when the pointer leaves the
    /// window.
    Told,
    /// Not at all.
    Silent,
    /// Not at all, and what comes in the end was added by the system.
    Coasting,
}
impl End {
    /// Seconds without news after which the fingers must have left.
    fn patience(self) -> f64 {
        match self {
            End::Told => 3.0,
            End::Silent => 0.2,
            End::Coasting => 0.12,
        }
    }
}

/// Puts the movements of a trackpad together into gestures.
#[derive(Default)]
pub(crate) struct Strokes(Option<Stroke>);
struct Stroke {
    last: f64,
    end: End,
    /// How far it went while that was too little to know the direction.
    unaimed: Option<Point>,
}

impl Strokes {
    /// Fingers moved by `delta`. Returns what that means for the interface.
    pub fn moved(&mut self, delta: Point, end: End, now: f64) -> Vec<Input> {
        let mut out = Vec::new();
        let s = self.0.get_or_insert_with(|| {
            out.push(told(Point::ZERO, WheelPhase::Began));
            Stroke { last: now, end, unaimed: (end == End::Coasting).then_some(Point::ZERO) }
        });
        (s.last, s.end) = (now, end);
        let Some(way) = &mut s.unaimed else {
            out.push(told(delta, WheelPhase::Moved));
            return out;
        };
        *way += delta;
        if is_aimed(*way) {
            out.push(told(*way, WheelPhase::Moved));
            // Nobody knows where the fingers leave and the system goes on. Up and down, all of
            // it counts as the latter: a flick to the top of a list must not pull at it as if
            // to refresh it. Sideways, fingers have to be able to hold something.
            if way.y.abs() >= way.x.abs() {
                out.push(told(Point::ZERO, WheelPhase::Ended));
            }
            s.unaimed = None;
        }
        out
    }
    /// The fingers have left, or their gesture cannot go on.
    pub fn end(&mut self) -> Option<Input> {
        self.0.take().map(|_| told(Point::ZERO, WheelPhase::Ended))
    }
    /// When the gesture ends if nothing more comes.
    pub fn ends_at(&self) -> Option<f64> {
        self.0.as_ref().map(|s| s.last + s.end.patience())
    }
}
fn told(delta: Point, phase: WheelPhase) -> Input {
    Input::Wheel { delta, precise: true, phase }
}

/// A wheel moved by some notches, or a part of one.
pub(crate) fn turned(x: f32, y: f32) -> Input {
    Input::Wheel { delta: pt(x, y) * NOTCH, precise: false, phase: WheelPhase::Moved }
}

/// How much that many notches enlarge while Control is held, or fingers that pretend to be
/// this. One is 15 percent.
pub(crate) fn zoom(notches: f32) -> f32 {
    (notches * 0.14).exp_m1()
}

/// Drivers without scroll axes, such as those of remote desktops, press and release a button for
/// each notch on X11, and `winit` counts both.
#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Default)]
pub(crate) struct Buttons {
    pressed: Option<(f64, f32, f32)>,
}
#[cfg(not(any(windows, target_os = "macos")))]
impl Buttons {
    /// Whether this is a press.
    pub fn counts(&mut self, x: f32, y: f32, now: f64) -> bool {
        // A release can get lost when another window comes in between.
        let released = self.pressed.take().is_some_and(|(at, px, py)| (px, py) == (x, y) && now - at < 0.5);
        if !released {
            self.pressed = Some((now, x, y));
        }
        !released
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WheelPhase::*;

    fn told(all: Vec<Input>) -> Vec<(WheelPhase, f32, f32)> {
        let one = |i| match i {
            Input::Wheel { delta, precise: true, phase } => (phase, delta.x, delta.y),
            i => panic!("{i:?}"),
        };
        all.into_iter().map(one).collect()
    }

    #[test]
    fn a_trackpad_that_only_moves_makes_gestures() {
        let mut s = Strokes::default();
        assert_eq!(told(s.moved(pt(0.0, -3.0), End::Told, 1.0)), [(Began, 0.0, 0.0), (Moved, 0.0, -3.0)]);
        assert_eq!(told(s.moved(pt(0.0, -4.0), End::Told, 1.5)), [(Moved, 0.0, -4.0)]);
        assert_eq!(s.ends_at(), Some(4.5));
        assert_eq!(told(s.end().into_iter().collect()), [(Ended, 0.0, 0.0)]);
        assert_eq!((s.ends_at(), s.end().is_none()), (None, true));
        s.moved(pt(0.0, -3.0), End::Silent, 5.0);
        assert_eq!(s.ends_at(), Some(5.2));
    }

    #[test]
    fn where_the_system_goes_on_by_itself_only_a_swipe_holds_something() {
        let mut s = Strokes::default();
        let mut slowly = |x, y, n: i32| {
            let all: Vec<_> = (0..n).flat_map(|_| s.moved(pt(x, y), End::Coasting, 1.0)).collect();
            s.end();
            told(all)
        };
        assert_eq!(slowly(0.0, 1.0, 3), [(Began, 0.0, 0.0), (Moved, 0.0, 2.0), (Ended, 0.0, 0.0), (Moved, 0.0, 1.0)]);
        assert_eq!(slowly(-1.0, 0.0, 3), [(Began, 0.0, 0.0), (Moved, -2.0, 0.0), (Moved, -1.0, 0.0)]);
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn wheels_that_are_buttons_count_once() {
        let mut b = Buttons::default();
        let mut counts = |y, now| b.counts(0.0, y, now);
        assert_eq!(
            [counts(1.0, 0.0), counts(1.0, 0.1), counts(1.0, 0.11), counts(1.0, 0.2)],
            [true, false, true, false]
        );
        assert!(counts(-1.0, 0.3) && counts(1.0, 0.4), "a release was lost");
        assert!(counts(1.0, 5.0), "and again");
    }
}
