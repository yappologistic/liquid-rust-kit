//! Spring animation. Springs are integrated exactly, so motion does not depend on
//! the frame rate and can be retargeted at any time without a jump in velocity.

use crate::{Color, Point, Rect, Size};

/// A damped spring described the way designers do: how long it takes to respond and
/// how much it bounces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Approximate duration in seconds.
    pub response: f32,
    /// `1.0` settles without overshoot, lower values bounce.
    pub damping: f32,
}

impl Spring {
    /// A spring from its duration in seconds and its damping. See the fields.
    pub const fn new(response: f32, damping: f32) -> Self {
        Spring { response, damping }
    }
    /// Content and selections that move or change their size. No overshoot, so they can be read.
    pub const SMOOTH: Spring = Spring::new(0.38, 1.0);
    /// Pages, sheets, sidebars and toolbars, which travel far. No overshoot either.
    pub const PAGE: Spring = Spring::new(0.42, 1.0);
    /// Parts of controls, and menus. A slight overshoot, as if they had weight.
    pub const SNAPPY: Spring = Spring::new(0.34, 0.82);
    /// Glass that has been let go. A visible overshoot, for small things without much to read.
    pub const BOUNCY: Spring = Spring::new(0.45, 0.62);
    /// Hover and press feedback.
    pub const QUICK: Spring = Spring::new(0.18, 1.0);
    /// Whatever comes, goes or changes its colour in place, also instead of motion.
    pub const FADE: Spring = Spring::new(0.22, 1.0);
    /// Tracks a moving finger or pointer.
    pub const INTERACTIVE: Spring = Spring::new(0.14, 0.86);

    /// Advances displacement from the target `x` and velocity `v` by `dt` seconds.
    pub fn step(&self, x: f32, v: f32, dt: f32) -> (f32, f32) {
        let w = std::f32::consts::TAU / self.response.max(1.0e-3);
        let z = self.damping.max(0.05);
        if (z - 1.0).abs() < 1.0e-3 {
            let e = (-w * dt).exp();
            let b = v + w * x;
            ((x + b * dt) * e, (v - w * b * dt) * e)
        } else if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * dt).exp();
            let (s, c) = (wd * dt).sin_cos();
            let b = (v + z * w * x) / wd;
            let nx = e * (x * c + b * s);
            (nx, e * ((b * wd - z * w * x) * c - (x * wd + z * w * b) * s))
        } else {
            let q = w * (z * z - 1.0).sqrt();
            let (r1, r2) = (-z * w + q, -z * w - q);
            let c2 = (v - r1 * x) / (r2 - r1);
            let c1 = x - c2;
            let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        }
    }
}
impl Default for Spring {
    fn default() -> Self {
        Spring::SMOOTH
    }
}

/// A value that can be animated component by component.
pub trait Animatable: Copy + PartialEq {
    /// The parts of the value. Unused ones are 0.
    fn to_components(self) -> [f32; 4];
    /// The value with these parts.
    fn from_components(c: [f32; 4]) -> Self;
    /// Differences below this are treated as settled.
    const EPSILON: f32;
}
impl Animatable for f32 {
    fn to_components(self) -> [f32; 4] {
        [self, 0.0, 0.0, 0.0]
    }
    fn from_components(c: [f32; 4]) -> Self {
        c[0]
    }
    // Many values go from 0 to 1 and stand for a distance of hundreds of pixels.
    const EPSILON: f32 = 0.0002;
}
impl Animatable for Point {
    fn to_components(self) -> [f32; 4] {
        [self.x, self.y, 0.0, 0.0]
    }
    fn from_components(c: [f32; 4]) -> Self {
        Point::new(c[0], c[1])
    }
    const EPSILON: f32 = 0.02;
}
impl Animatable for Size {
    fn to_components(self) -> [f32; 4] {
        [self.w, self.h, 0.0, 0.0]
    }
    fn from_components(c: [f32; 4]) -> Self {
        Size::new(c[0], c[1])
    }
    const EPSILON: f32 = 0.02;
}
impl Animatable for Rect {
    fn to_components(self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }
    fn from_components(c: [f32; 4]) -> Self {
        Rect::new(c[0], c[1], c[2], c[3])
    }
    const EPSILON: f32 = 0.02;
}
impl Animatable for Color {
    fn to_components(self) -> [f32; 4] {
        self.to_array()
    }
    fn from_components(c: [f32; 4]) -> Self {
        Color::rgba(c[0], c[1], c[2], c[3])
    }
    const EPSILON: f32 = 0.002;
}

/// A value that chases its target on a spring.
///
/// A default-constructed value has no position yet and jumps to the first target it
/// is given, so widgets do not animate in from zero when they first appear.
#[derive(Clone, Debug)]
pub struct Animated<T> {
    target: Option<T>,
    pos: [f32; 4],
    vel: [f32; 4],
    last: Option<f64>,
}
impl<T> Default for Animated<T> {
    fn default() -> Self {
        Animated { target: None, pos: [0.0; 4], vel: [0.0; 4], last: None }
    }
}

impl<T: Animatable> Animated<T> {
    /// A value at rest.
    pub fn new(v: T) -> Self {
        Animated { target: Some(v), pos: v.to_components(), vel: [0.0; 4], last: None }
    }
    /// Jumps to `v` and stops.
    pub fn snap(&mut self, v: T) {
        *self = Animated::new(v);
    }
    /// Sets the target without advancing time.
    pub fn set_target(&mut self, v: T) {
        if self.target.is_none() || self.pos.iter().any(|p| !p.is_finite()) {
            self.snap(v);
        }
        self.target = Some(v);
    }
    /// Moves both the value and its target by `d`, which leaves the motion as it is.
    pub fn shift(&mut self, d: T) {
        let d = d.to_components();
        let to = self.target.map(|t| t.to_components());
        self.target = to.map(|t| T::from_components(std::array::from_fn(|i| t[i] + d[i])));
        self.pos = std::array::from_fn(|i| self.pos[i] + d[i]);
    }
    /// Where it is going, or `None` before the first target.
    pub fn target(&self) -> Option<T> {
        self.target
    }
    /// Where it is now.
    pub fn value(&self) -> T {
        T::from_components(self.pos)
    }
    /// How fast it moves, in units per second.
    pub fn velocity(&self) -> T {
        T::from_components(self.vel)
    }
    /// Gives the value a push, for example a fling velocity in units per second.
    pub fn set_velocity(&mut self, v: T) {
        self.vel = v.to_components();
    }
    /// Lets motion that begins with the next [`tick`](Animated::tick) count from `time`,
    /// when its cause happened. A value that already moves keeps its own time.
    pub fn begin_at(&mut self, time: f64) {
        self.last = self.last.or(Some(time));
    }
    /// Advances to the absolute time `now` in seconds. Returns `true` while moving.
    pub fn tick(&mut self, now: f64, spring: Spring) -> bool {
        let Some(target) = self.target else { return false };
        let t = target.to_components();
        if self.is_settled() {
            self.pos = t;
            self.vel = [0.0; 4];
            self.last = None;
            return false;
        }
        // The first tick after resting only records the time, so an animation that
        // starts after an idle period does not skip ahead.
        let dt = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.064)) as f32;
        self.last = Some(now);
        for i in 0..4 {
            let (x, v) = spring.step(self.pos[i] - t[i], self.vel[i], dt);
            self.pos[i] = t[i] + x;
            self.vel[i] = v;
        }
        if self.is_settled() {
            self.pos = t;
            self.vel = [0.0; 4];
            self.last = None;
            return false;
        }
        true
    }
    /// Whether it has arrived and stopped.
    pub fn is_settled(&self) -> bool {
        let Some(target) = self.target else { return true };
        let t = target.to_components();
        (0..4).all(|i| {
            // Large values cannot come closer than their precision allows.
            let e = T::EPSILON.max(t[i].abs() * 2.0 * f32::EPSILON);
            let d = self.pos[i] - t[i];
            // There is no way to move towards infinity or NaN.
            !d.is_finite() || d.abs() < e && self.vel[i].abs() < e * 20.0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_can_begin_before_the_frame_that_shows_it() {
        let run = |from: Option<f64>| {
            let mut a = Animated::new(0.0f32);
            a.set_target(1.0);
            if let Some(t) = from {
                a.begin_at(t);
            }
            a.tick(1.0, Spring::QUICK);
            a.value()
        };
        assert_eq!(run(None), 0.0);
        assert!(run(Some(1.0 - 1.0 / 60.0)) > 0.02);
        // What already moves keeps its own time.
        let mut a = Animated::new(0.0f32);
        a.set_target(1.0);
        a.tick(1.0, Spring::QUICK);
        a.tick(1.1, Spring::QUICK);
        let before = a.value();
        a.begin_at(1.0);
        a.tick(1.1, Spring::QUICK);
        assert_eq!(a.value(), before);
    }

    #[test]
    fn springs_settle_and_do_not_depend_on_frame_rate() {
        for z in [0.5, 1.0, 1.6] {
            let s = Spring::new(0.4, z);
            let run = |hz: usize| {
                let (mut x, mut v) = (100.0, 0.0);
                for _ in 0..hz / 5 {
                    (x, v) = s.step(x, v, 1.0 / hz as f32);
                }
                x
            };
            assert!((run(30) - run(240)).abs() < 0.05, "damping {z}");
            let (x, _) = s.step(100.0, 0.0, 5.0);
            assert!(x.abs() < 0.01);
        }
    }

    #[test]
    fn values_that_are_not_numbers_do_not_animate_forever() {
        // Such as a progress of 0 / 0.
        for bad in [f32::NAN, f32::INFINITY] {
            let mut a = Animated::new(1.0);
            a.set_target(bad);
            assert!(!a.tick(0.0, Spring::SMOOTH));
            a.set_target(3.0);
            assert!(!a.tick(1.0, Spring::SMOOTH));
            assert_eq!(a.value(), 3.0, "and recover");
        }
    }

    #[test]
    fn large_values_settle_too() {
        let mut a = Animated::new(Point::new(0.0, 1.0e6));
        a.set_target(Point::new(0.0, 1.0e6 + 700.0));
        let mut t = 0.0;
        while a.tick(t, Spring::SMOOTH) {
            t += 0.016;
            assert!(t < 5.0);
        }
        assert_eq!(a.value().y, 1.0e6 + 700.0);
    }

    #[test]
    fn first_target_snaps_then_later_targets_animate() {
        let mut a = Animated::<f32>::default();
        a.set_target(10.0);
        assert_eq!(a.value(), 10.0);
        assert!(!a.tick(0.0, Spring::SMOOTH));
        a.set_target(20.0);
        assert!(a.tick(5.0, Spring::SMOOTH));
        assert_eq!(a.value(), 10.0);
        a.tick(5.05, Spring::SMOOTH);
        assert!(a.value() > 10.0 && a.value() < 20.0);
        let mut t = 5.05;
        while a.tick(t, Spring::SMOOTH) {
            t += 0.016;
            assert!(t < 8.0);
        }
        assert_eq!(a.value(), 20.0);
    }
}
