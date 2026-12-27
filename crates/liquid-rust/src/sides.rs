//! Small glass that turns light or dark with what is beneath it.
//!
//! Glass takes on the brightness of what it floats over. Making it dense enough to be read
//! over the opposite of its colour would leave nothing but paint. So bars, buttons and fields
//! change sides instead, with everything on them. Large glass, such as sheets, menus and
//! sidebars, stays what it is and hides more.

use std::rc::Rc;

use crate::core::Core;
use crate::el::Id;
use crate::{Animated, Appearance, Env, Rect, Scene, Spring, Theme, rect};

/// How bright it has to be beneath dark glass until that turns light, and how dark until it
/// turns back.
const OF_DARK: (f32, f32) = (0.74, 0.58);
/// The same for light glass that turns dark, the other way round.
const OF_LIGHT: (f32, f32) = (0.2, 0.36);

/// For how long the mean remembers, in seconds. Glass takes no notice of what rushes by, and so
/// does not flicker.
const MEMORY: f64 = 0.25;

/// A little of what is around the glass counts as well, but not the glass next to it.
const AROUND: f32 = 4.0;

/// Which side the glass of an element is on.
#[derive(Default)]
pub(crate) struct Side {
    /// What was beneath in the last frame, and when that was.
    seen: Option<(f32, f64)>,
    /// The mean of the last moments.
    mean: f32,
    turned: bool,
    /// Whether the theme is a dark one.
    dark: bool,
    /// From the side of the theme, 0, to the other one, 1.
    turn: Animated<f32>,
    /// The theme and its other side.
    themes: Option<(Rc<Theme>, Rc<Theme>)>,
    /// What the element inherits, and what it got instead.
    env: Option<(Rc<Env>, Rc<Env>)>,
    /// Whether it was drawn in this frame.
    used: bool,
}

impl Side {
    /// Moves on to the present, with something of the brightness `l` beneath. Returns whether
    /// it is still on its way.
    fn see(&mut self, l: f32, now: f64, dark: bool) -> bool {
        match self.seen.replace((l, now)) {
            // What was there in the last frame has been there until now.
            Some((before, at)) => {
                self.mean += (before - self.mean) * (1.0 - (-(now - at).max(0.0) / MEMORY).exp()) as f32;
                // It would take for ever to get there.
                if (self.mean - l).abs() < 0.004 {
                    self.mean = l;
                }
            }
            None => self.mean = l,
        }
        let (far, back) = if dark { OF_DARK } else { OF_LIGHT };
        let limit = if self.turned { back } else { far };
        let beyond = |l: f32| if dark { l > limit } else { l < limit };
        self.turned = beyond(self.mean);
        beyond(l) != self.turned
    }
    /// The other side of `theme`.
    fn other(&mut self, theme: &Rc<Theme>) -> Rc<Theme> {
        if let Some((_, other)) = self.themes.as_ref().filter(|t| Rc::ptr_eq(&t.0, theme)) {
            return other.clone();
        }
        let other = if theme.is_dark() { Appearance::Light } else { Appearance::Dark };
        let other = Rc::new(theme.with_appearance(other));
        self.themes = Some((theme.clone(), other.clone()));
        other
    }
}

/// All elements that have such glass.
#[derive(Default)]
pub(crate) struct Sides {
    all: Vec<(Id, Side)>,
    /// Where the next one is, if they are drawn in the same order as before.
    next: usize,
}
impl Sides {
    pub fn begin_frame(&mut self) {
        self.all.iter_mut().for_each(|s| s.1.used = false);
        self.next = 0;
    }
    /// Forgets what can no longer be seen.
    pub fn end_frame(&mut self) {
        self.all.retain(|s| s.1.used);
    }
    fn index(&mut self, id: Id) -> usize {
        let i = match self.all.get(self.next) {
            Some(s) if s.0 == id => self.next,
            _ => self.all.iter().position(|s| s.0 == id).unwrap_or(self.all.len()),
        };
        if i == self.all.len() {
            self.all.push((id, Side::default()));
        }
        self.next = i + 1;
        i
    }
}

impl Core {
    /// What glass at `r` and everything on it is drawn with, if that is not `env`, which it has
    /// at the moment.
    pub fn choose_side(&mut self, id: Id, env: &Rc<Env>, r: Rect, scene: &Scene) -> Option<Rc<Env>> {
        let i = self.sides.index(id);
        let side = &mut self.sides.all[i].1;
        side.used = true;
        // A rebuild gives it back what it inherits.
        let own = match &side.env {
            Some((own, lent)) if Rc::ptr_eq(lent, env) => own.clone(),
            _ => env.clone(),
        };
        let theme = &own.theme;
        if side.dark != theme.is_dark() {
            (side.seen, side.turned, side.dark) = (None, false, theme.is_dark());
        }
        let first = side.seen.is_none();
        // Solid surfaces can be read over anything.
        if theme.reduce_transparency || theme.increase_contrast {
            (side.seen, side.turned) = (None, false);
        } else {
            let around = r.expand(AROUND).intersect(&rect(0.0, 0.0, self.window.w, self.window.h));
            let l = scene.ground(around, theme.colors.background);
            self.frame |= side.see(l, self.now, side.dark);
        }
        let to = side.turned as u8 as f32;
        if first {
            side.turn.snap(to);
        } else if side.turn.value() != to || side.turn.target() != Some(to) {
            // It moves nothing, so it is just as soft with reduced motion.
            let mut turn = std::mem::take(&mut side.turn);
            self.frame |= self.animate(&mut turn, to, Spring::SMOOTH, false);
            self.sides.all[i].1.turn = turn;
        }
        let side = &mut self.sides.all[i].1;
        let t = side.turn.value().clamp(0.0, 1.0);
        if t == 0.0 {
            side.env = None;
            return (!Rc::ptr_eq(&own, env)).then_some(own);
        }
        let other = side.other(theme);
        let theme = if t == 1.0 { other } else { Rc::new(theme.between(&other, t)) };
        let same = |e: &(Rc<Env>, Rc<Env>)| Rc::ptr_eq(&e.0, &own) && Rc::ptr_eq(&e.1.theme, &theme);
        let lent = match side.env.take().filter(same) {
            Some((_, lent)) => lent,
            None => Rc::new(own.turned_to(theme)),
        };
        side.env = Some((own, lent.clone()));
        (!Rc::ptr_eq(&lent, env)).then_some(lent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How often it changes sides while `beneath` goes by for some seconds.
    fn turns(rate: f64, dark: bool, beneath: impl Fn(f64) -> f32) -> Vec<f64> {
        let (mut side, mut turns) = (Side::default(), Vec::new());
        for i in 0..(rate * 6.0) as usize {
            let now = i as f64 / rate;
            let before = side.turned;
            side.see(beneath(now), now, dark);
            // At first there is nothing to turn from.
            if side.turned != before && i > 0 {
                turns.push(now);
            }
        }
        turns
    }

    #[test]
    fn glass_changes_sides_once_and_at_the_same_time_at_every_frame_rate() {
        // From black to white within two seconds.
        let rise = |t: f64| (t / 2.0).min(1.0) as f32;
        for (dark, way) in [(true, 1.0), (false, -1.0)] {
            let beneath = |t: f64| if way > 0.0 { rise(t) } else { 1.0 - rise(t) };
            let (slow, fast) = (turns(30.0, dark, beneath), turns(120.0, dark, beneath));
            assert_eq!((slow.len(), fast.len()), (1, 1), "dark: {dark}");
            assert!((slow[0] - fast[0]).abs() < 0.05, "{slow:?} and {fast:?}");
        }
    }

    #[test]
    fn it_does_not_flicker_at_the_threshold_nor_over_what_rushes_by() {
        for dark in [false, true] {
            for limit in [OF_DARK.0, OF_DARK.1, OF_LIGHT.0, OF_LIGHT.1] {
                let near = |t: f64| limit + (t * 9.0).sin() as f32 * 0.06;
                assert!(turns(60.0, dark, near).len() <= 1, "around {limit}, dark: {dark}");
            }
            let stripes = |t: f64| if (t * 4.0).fract() < 0.5 { 1.0 } else { 0.0 };
            assert!(turns(60.0, dark, stripes).len() <= 1, "dark: {dark}");
        }
    }

    #[test]
    fn it_comes_to_rest() {
        let mut side = Side::default();
        side.see(0.0, 0.0, true);
        side.see(OF_DARK.0 + 0.0001, 1.0, true);
        assert!((0..400).any(|i| !side.see(OF_DARK.0 + 0.0001, 1.0 + i as f64 / 100.0, true)));
    }
}
