//! Values on a turning drum, and ready-made drums for times and durations.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use super::badge::also;
use super::scroll::{rubber, unrubber};
use crate::fold::fold;
use crate::words::tr;
use crate::{
    AccessCx, Animated, Binding, BuildCx, Color, Constraints, Corners, Cx, DateLocale, El, Event, EventCx, Glass,
    KeyEvent, LayoutCx, Locale, NamedKey, PaintCx, PointerButton, Rect, Size, Spring, TextOptions, TextStyle, Time,
    View, WheelEvent, WheelPhase, Widget, pt, rect, size,
};

/// How much larger the row under the lens is.
const MAGNIFY: f32 = 1.12;
/// How quickly a flung drum slows down, per second.
const FRICTION: f32 = 3.4;

/// Picks one of several options by turning a drum. Create one with [`wheel_picker`].
#[must_use]
pub struct WheelPicker<S: 'static> {
    count: usize,
    text: Rc<dyn Fn(usize) -> String>,
    selected: Binding<S, usize>,
    label: String,
    unit: Option<String>,
    looping: bool,
    rows: usize,
}

/// A drum with the options one below the other. The value is the index of the option
/// in the middle. Drag, scroll, use the arrow keys or type the beginning of an option.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { size: usize }
/// # fn view(app: &App) -> impl View<App> {
/// wheel_picker(["Small", "Medium", "Large"], bind!(app.size)).label("Size")
/// # }
/// ```
pub fn wheel_picker<S: 'static, T: Into<String>>(
    options: impl IntoIterator<Item = T>,
    selected: impl Into<Binding<S, usize>>,
) -> WheelPicker<S> {
    let options: Vec<String> = options.into_iter().map(Into::into).collect();
    wheel_picker_with(options.len(), move |i| options.get(i).cloned().unwrap_or_default(), selected)
}
/// Like [`wheel_picker`], for long lists: `text` is only called for rows that show.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { number: usize }
/// # fn view(app: &App) -> impl View<App> {
/// wheel_picker_with(10_000, |i| format!("No. {i}"), bind!(app.number)).label("Number")
/// # }
/// ```
pub fn wheel_picker_with<S: 'static>(
    count: usize,
    text: impl Fn(usize) -> String + 'static,
    selected: impl Into<Binding<S, usize>>,
) -> WheelPicker<S> {
    WheelPicker {
        count,
        text: Rc::new(text),
        selected: selected.into(),
        label: String::new(),
        unit: None,
        looping: false,
        rows: 5,
    }
}
impl<S: 'static> WheelPicker<S> {
    /// Runs when the user picks another option.
    pub fn on_change(mut self, f: impl Fn(&mut S, usize, &mut Cx) + 'static) -> Self {
        also(&mut self.selected, f);
        self
    }
    /// What screen readers call the picker.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// A word that stays next to the selected value, such as `"min"`.
    pub fn unit(mut self, u: impl Into<String>) -> Self {
        self.unit = Some(u.into());
        self
    }
    /// Starts over after the last option, for values such as minutes.
    pub fn looping(mut self) -> Self {
        self.looping = true;
        self
    }
    /// How many rows the height is made for, up to 15. The default is 5.
    pub fn rows(mut self, n: usize) -> Self {
        self.rows = n.clamp(1, 15);
        self
    }
}
impl<S: 'static> View<S> for WheelPicker<S> {
    fn el(self) -> El<S> {
        let rows = self.rows;
        wheel_group([self]).rows(rows).el()
    }
}

/// Several drums that share one lens. Create one with [`wheel_group`].
#[must_use]
pub struct WheelGroup<S: 'static> {
    wheels: Vec<WheelPicker<S>>,
    rows: usize,
    /// So many of the first drums are the digits of a clock, which always run left to right.
    clock: usize,
}
/// Puts drums next to each other under one lens, for values made of several parts.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { count: usize, unit: usize }
/// # fn view(app: &App) -> impl View<App> {
/// wheel_group([
///     wheel_picker((0..=20).map(|n| n.to_string()), bind!(app.count)),
///     wheel_picker(["days", "weeks"], bind!(app.unit)),
/// ])
/// # }
/// ```
pub fn wheel_group<S: 'static>(wheels: impl IntoIterator<Item = WheelPicker<S>>) -> WheelGroup<S> {
    WheelGroup { wheels: wheels.into_iter().collect(), rows: 5, clock: 0 }
}
impl<S: 'static> WheelGroup<S> {
    /// How many rows the height is made for, up to 15. The default is 5.
    pub fn rows(mut self, n: usize) -> Self {
        self.rows = n.clamp(1, 15);
        self
    }
}
impl<S: 'static> View<S> for WheelGroup<S> {
    fn el(self) -> El<S> {
        let in_lens = Rc::new(Cell::new(false));
        let single = self.wheels.len() == 1;
        let wheels = self.wheels.into_iter().map(|w| El::new(Wheel { w, in_lens: in_lens.clone(), single })).collect();
        El::with_children(Drums { rows: self.rows, clock: self.clock, in_lens }, wheels)
    }
}

/// The frame around the drums: shares out the width and draws the lens.
struct Drums {
    rows: usize,
    clock: usize,
    /// Tells the drums which half of their drawing is due.
    in_lens: Rc<Cell<bool>>,
}
fn lens(r: Rect, row: f32) -> Rect {
    Rect::from_center_size(r.center(), size(r.w, (row + 2.0).min(r.h)))
}
impl<S: 'static> Widget<S> for Drums {
    type State = ();

    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let n = cx.child_count();
        let h = c.clamp(size(0.0, self.rows as f32 * cx.env().size.height())).h;
        let own = |cx: &mut LayoutCx<S>, i| cx.layout_child(i, Constraints::new(size(0.0, h), size(f32::INFINITY, h)));
        let natural: Vec<f32> = (0..n).map(|i| own(cx, i).w).collect();
        let sum: f32 = natural.iter().sum();
        let w = c.clamp(size(sum, h)).w;
        let mut x = 0.0;
        let clock = if cx.env().direction.is_rtl() { self.clock } else { 0 };
        for i in (0..clock).rev().chain(clock..n) {
            let nw = &natural[i];
            // Extra space is shared evenly, missing space in proportion.
            let cw = if w >= sum { nw + (w - sum) / n as f32 } else { nw * w / sum };
            cx.layout_child(i, Constraints::tight(size(cw, h)));
            cx.place_child(i, pt(x, 0.0));
            x += cw;
        }
        size(w, h)
    }

    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = lens(cx.bounds(), env.size.height());
        self.in_lens.set(false);
        cx.paint_children();
        let radius = Corners::CAPSULE;
        if env.on_glass {
            cx.scene.fill(r, radius, env.theme.colors.tertiary_fill);
        } else {
            let mut g = env.theme.glass;
            (g.shadow_blur, g.shadow_y, g.blur) = (8.0, 2.0, 2.0);
            cx.scene.glass(Glass::new(r, radius, g));
        }
        self.in_lens.set(true);
        cx.paint_children();
    }
}

#[derive(Default)]
enum Motion {
    #[default]
    Rest,
    Drag {
        y: f32,
        /// How far the pointer went, to tell a tap from a drag.
        travel: f32,
        /// The drum was turning when it was grabbed, so a tap only stops it.
        caught: bool,
    },
    /// Following a trackpad, which may not say when the gesture ends.
    Free,
    /// Slowing down so as to stop exactly at a row.
    Coast {
        to: f32,
        rate: f32,
    },
    Glide(Animated<f32>),
}

/// How many rows a drum can be turned beyond its ends.
const BEYOND: f32 = 2.0;

/// Positions count rows; a looping drum may be any number of turns away from the
/// first row.
#[derive(Default)]
struct WheelState {
    pos: f32,
    motion: Motion,
    velocity: f32,
    last: f64,
    /// The option the drum is heading for. `None` before the first layout.
    target: Option<usize>,
    typed: String,
    typed_at: f64,
    /// Width of the options, and of the unit including the space before it.
    columns: (f32, f32),
}

struct Wheel<S: 'static> {
    w: WheelPicker<S>,
    in_lens: Rc<Cell<bool>>,
    single: bool,
}

impl<S: 'static> Wheel<S> {
    fn font(&self, env: &crate::Env) -> TextStyle {
        env.theme.typography.body.clone().size(env.size.font_size() * 1.2).weight(450.0).tabular()
    }
    fn max(&self) -> f32 {
        self.w.count.saturating_sub(1) as f32
    }
    /// The option at a row, if there is one.
    fn index(&self, row: f32) -> Option<usize> {
        let n = self.w.count as i64;
        let i = row.round() as i64;
        if n == 0 {
            None
        } else if self.w.looping {
            Some(i.rem_euclid(n) as usize)
        } else {
            (0..n).contains(&i).then_some(i as usize)
        }
    }
    fn nearest(&self, row: f32) -> f32 {
        if self.w.looping { row.round() } else { row.round().clamp(0.0, self.max()) }
    }
    /// The row of an option that takes the shortest way.
    fn row_of(&self, i: usize, from: f32) -> f32 {
        let i = i as f32;
        if !self.w.looping || self.w.count == 0 {
            return i.min(self.max());
        }
        let n = self.w.count as f32;
        i + ((from - i) / n).round() * n
    }
    /// Reports the option at `row` if it is a new one.
    fn commit(&mut self, st: &mut WheelState, cx: &mut EventCx<S>, row: f32) {
        let Some(i) = self.index(self.nearest(row)) else { return };
        st.target = Some(i);
        if i != self.w.selected.value
            && let Some(set) = &self.w.selected.set
        {
            self.w.selected.value = i;
            cx.change(set, i);
        }
    }
    fn glide(&self, st: &mut WheelState, row: f32) {
        let mut a = match std::mem::take(&mut st.motion) {
            Motion::Glide(a) => a,
            _ => {
                let mut a = Animated::new(st.pos);
                a.set_velocity(st.velocity);
                a
            }
        };
        a.set_target(self.nearest(row));
        st.motion = Motion::Glide(a);
        st.velocity = 0.0;
    }
    fn go(&mut self, st: &mut WheelState, cx: &mut EventCx<S>, row: f32) {
        self.commit(st, cx, row);
        self.glide(st, row);
        cx.request_frame();
    }
    fn heading(&self, st: &WheelState) -> f32 {
        match &st.motion {
            Motion::Glide(a) => a.target().unwrap_or(st.pos),
            Motion::Coast { to, .. } => *to,
            _ => st.pos.round(),
        }
    }
    /// Lets go of the drum at its current speed.
    fn release(&mut self, st: &mut WheelState, cx: &mut EventCx<S>) {
        if cx.now() - st.last > 0.08 {
            st.velocity = 0.0;
        }
        let to = self.nearest(st.pos + st.velocity / FRICTION);
        let way = to - st.pos;
        let rate = st.velocity / way;
        self.commit(st, cx, to);
        if way.abs() > 1.0 && (FRICTION * 0.5..FRICTION * 2.5).contains(&rate) {
            st.motion = Motion::Coast { to, rate };
        } else {
            self.glide(st, to);
        }
        st.last = cx.now();
        cx.request_frame();
    }
    /// Turns by hand, with resistance beyond the ends.
    fn turn(&mut self, st: &mut WheelState, cx: &mut EventCx<S>, rows: f32) {
        let mut to = st.pos + rows;
        if !self.w.looping {
            let end = |p: f32| p.clamp(0.0, self.max());
            let free = end(st.pos) + unrubber(st.pos - end(st.pos), BEYOND) + rows;
            to = end(free) + rubber(free - end(free), BEYOND);
        }
        let dt = (cx.now() - st.last).clamp(0.002, 0.1) as f32;
        st.velocity += ((to - st.pos) / dt - st.velocity) * (1.0 - (-dt / 0.03).exp());
        st.last = cx.now();
        st.pos = to;
        self.commit(st, cx, st.pos);
        cx.request_frame();
    }
    /// Returns whether the drum could turn that way.
    fn wheel(&mut self, st: &mut WheelState, cx: &mut EventCx<S>, e: &WheelEvent) -> bool {
        let rows = -e.delta.y / cx.env().size.height();
        if !e.precise {
            let at = self.heading(st);
            let to = self.nearest(at + rows.signum() * rows.abs().round().max(1.0));
            if rows == 0.0 || to == at {
                return false;
            }
            self.go(st, cx, to);
            return true;
        }
        match e.phase {
            WheelPhase::Began => {
                (st.motion, st.velocity, st.last) = (Motion::Free, 0.0, cx.now());
            }
            WheelPhase::Moved => {
                st.motion = Motion::Free;
                self.turn(st, cx, rows);
            }
            // macOS goes on with momentum of its own.
            WheelPhase::Ended if cfg!(target_os = "macos") => {}
            WheelPhase::Ended => self.release(st, cx),
        }
        true
    }
    fn key(&mut self, st: &mut WheelState, cx: &mut EventCx<S>, k: &KeyEvent) {
        if k.mods.command() || k.mods.alt || k.mods.ctrl {
            return;
        }
        let at = self.heading(st);
        let page = self.w.rows.saturating_sub(1).max(1) as f32;
        let to = match &k.key {
            crate::Key::Named(NamedKey::ArrowUp) => at - 1.0,
            crate::Key::Named(NamedKey::ArrowDown) => at + 1.0,
            crate::Key::Named(NamedKey::PageUp) => at - page,
            crate::Key::Named(NamedKey::PageDown) => at + page,
            crate::Key::Named(NamedKey::Home) => self.row_of(0, at),
            crate::Key::Named(NamedKey::End) => self.row_of(self.w.count.saturating_sub(1), at),
            crate::Key::Named(NamedKey::Space) if !st.typed.is_empty() => {
                st.typed.push(' ');
                return cx.stop();
            }
            crate::Key::Character(c) => {
                if cx.now() - st.typed_at > 1.0 {
                    st.typed.clear();
                }
                st.typed_at = cx.now();
                st.typed.push_str(&fold(c));
                match self.search(&st.typed).or_else(|| {
                    st.typed = fold(c);
                    self.search(&st.typed)
                }) {
                    Some(i) => self.row_of(i, at),
                    None => return,
                }
            }
            _ => return,
        };
        cx.stop();
        self.go(st, cx, to);
    }
    /// The first option that begins with `t`. Padding does not matter: `5` finds `05`.
    fn search(&self, t: &str) -> Option<usize> {
        let options = || (0..self.w.count).map(|i| (i, fold((self.w.text)(i).trim())));
        let t = t.trim();
        let number = t.parse::<u64>().ok();
        options()
            .find(|(_, o)| o == t || (number.is_some() && o.parse() == Ok(number.unwrap_or(0))))
            .or_else(|| options().find(|(_, o)| o.starts_with(t)))
            .map(|(i, _)| i)
            .filter(|_| !t.is_empty())
    }
    /// Radius of the drum and height of a row on its surface.
    fn drum(&self, r: Rect, env: &crate::Env) -> (f32, f32) {
        (r.h / 2.0 * 1.03, env.size.height())
    }

    fn advance(&self, st: &mut WheelState, cx: &mut PaintCx<S>) {
        let Some(value) = self.index(self.nearest(self.w.selected.value as f32)) else { return };
        let held = matches!(st.motion, Motion::Drag { .. } | Motion::Free);
        match st.target {
            None => (st.pos, st.target) = (value as f32, Some(value)),
            // The app has the last word, also when it refuses what the user picked.
            Some(t) if t != value && !held => {
                st.target = Some(value);
                self.glide(st, self.row_of(value, st.pos));
            }
            _ => {}
        }
        let now = cx.now();
        match &mut st.motion {
            Motion::Rest | Motion::Drag { .. } => {}
            Motion::Free => {
                if now - st.last > 0.1 {
                    st.velocity = 0.0;
                    self.glide(st, st.pos);
                    cx.request_frame();
                } else {
                    cx.wake_after(0.11);
                }
            }
            Motion::Coast { to, rate } => {
                let (to, rate, before) = (*to, *rate, *to - st.pos);
                let dt = (now - st.last).clamp(0.0, 0.064) as f32;
                // A spring takes over for the last half row, at the moment it begins.
                let until = ((before.abs() / 0.5).ln() / rate).max(0.0);
                let left = before * (-rate * dt.min(until)).exp();
                (st.pos, st.velocity) = (to - left, rate * left);
                if dt >= until || cx.theme().reduce_motion {
                    self.glide(st, to);
                    if let Motion::Glide(a) = &mut st.motion {
                        a.begin_at(now - (dt - until).max(0.0) as f64);
                        st.pos = cx.animate(a, to, Spring::SMOOTH);
                    }
                }
                st.last = now;
                cx.request_frame();
            }
            Motion::Glide(a) => {
                let to = a.target().unwrap_or(st.pos);
                st.pos = cx.animate(a, to, Spring::SMOOTH);
                if a.is_settled() {
                    // Turning on and on must not wear out the precision.
                    st.pos = if self.w.looping { to.rem_euclid(self.w.count as f32) } else { to };
                    st.motion = Motion::Rest;
                }
            }
        }
    }

    fn paint_rows(&self, st: &WheelState, cx: &mut PaintCx<S>, zone: Rect, zoom: f32, color: Color) {
        let r = cx.bounds();
        let (radius, row_h) = self.drum(r, cx.env());
        let font = self.font(cx.env());
        let (text_w, unit_w) = self.columns(st, r);
        let left = r.center().x - (text_w + unit_w) / 2.0;
        // Rows a quarter turn away are seen edge on.
        let reach = (radius * std::f32::consts::FRAC_PI_2 / row_h).floor();
        cx.scene.push_clip(zone, 0.0);
        let first = (st.pos - reach).ceil();
        // Counted, because adding one to a very large number does not change it.
        for row in (0..=1000).map(|i| first + i as f32).take_while(|row| *row <= st.pos + reach) {
            let angle = (row - st.pos) * row_h / radius;
            let (sin, cos) = angle.sin_cos();
            let at = pt(left + text_w / 2.0, r.center().y + radius * sin * zoom);
            if let Some(i) = self.index(row)
                && (at.y - zone.center().y).abs() < (zone.h + row_h) / 2.0
            {
                let l = cx.text(&(self.w.text)(i), &font, TextOptions::single_line(text_w));
                let s = l.size();
                let x = if self.w.unit.is_some() { left + text_w - s.w } else { at.x - s.w / 2.0 };
                let k = (0.5 + 0.5 * cos) * zoom;
                // Rows are gone before the edge of the drum would cut through them.
                let room = (r.h / 2.0 - (at.y - r.center().y).abs()) / (s.h * k * 0.5).max(0.01);
                let light = if zoom > 1.0 { 1.0 } else { cos.powf(1.3) * (room * 2.0 - 1.0).clamp(0.0, 1.0) };
                cx.scene.push_transform(k, at, pt(0.0, 0.0));
                cx.scene.text(&l, pt(x, at.y - s.h / 2.0), color.fade(light));
                cx.scene.pop_transform();
            }
        }
        cx.scene.pop_clip();
    }
    /// The columns as far as they fit. Without a unit the text may use everything.
    fn columns(&self, st: &WheelState, r: Rect) -> (f32, f32) {
        let (text, unit) = st.columns;
        let room = (r.w - unit - 8.0).max(0.0);
        (if self.w.unit.is_some() { text.min(room) } else { room }, unit)
    }
}
fn unit_font(f: &TextStyle) -> TextStyle {
    f.clone().size(f.size * 0.84).weight(500.0)
}

impl<S: 'static> Widget<S> for Wheel<S> {
    type State = WheelState;

    fn build(&mut self, st: &mut WheelState, cx: &mut BuildCx<S>) {
        if cx.is_disabled() && matches!(st.motion, Motion::Drag { .. }) {
            // Nothing tells a disabled drum when the pointer goes up.
            st.velocity = 0.0;
            self.glide(st, self.nearest(st.pos));
        }
    }
    fn layout(&mut self, st: &mut WheelState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        // The group asks for the natural width first and then hands out the final one.
        if c.min == c.max {
            return c.max;
        }
        let env = cx.env().clone();
        let font = self.font(&env);
        let mut width = |t: &str, f: &TextStyle| cx.text(t, f, TextOptions::default()).size().w;
        // A sample is enough for very long lists, so that they open quickly.
        let n = self.w.count;
        let sample = (0..n).step_by((n / 60).max(1)).chain(n.checked_sub(1));
        let text = sample.map(|i| width(&(self.w.text)(i), &font)).fold(0.0, f32::max) * MAGNIFY;
        let unit = self.w.unit.as_ref().map_or(0.0, |u| width(u, &unit_font(&font)) + 7.0);
        st.columns = (text.ceil(), unit);
        let pad = env.size.padding() * if self.single { 1.6 } else { 0.8 };
        c.clamp(size((text + unit + pad * 2.0).ceil(), c.max.h))
    }

    fn paint(&mut self, st: &mut WheelState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let lens = lens(r, env.size.height());
        let dim = if env.disabled { 0.42 } else { 1.0 };
        let label = env.label().fade(dim);
        if !self.in_lens.get() {
            self.advance(st, cx);
            // The glass bends the light of the rows that touch its rim.
            let top = rect(r.x, r.y, r.w, lens.y - r.y + 1.0);
            let bottom = rect(r.x, lens.bottom() - 1.0, r.w, r.bottom() - lens.bottom() + 1.0);
            for zone in [top, bottom].iter().filter(|z| !z.is_empty()) {
                self.paint_rows(st, cx, *zone, 1.0, label.fade(0.62));
            }
            return;
        }
        let label = if env.on_glass { label } else { env.label_on(env.theme.colors.raised).fade(dim) };
        self.paint_rows(st, cx, lens, MAGNIFY, label);
        if let Some(u) = &self.w.unit {
            let font = self.font(&env);
            let (text_w, unit_w) = self.columns(st, r);
            let l = cx.text(u, &unit_font(&font), TextOptions::default());
            let x = r.center().x + (text_w - unit_w) / 2.0 + 7.0;
            cx.scene.text(&l, pt(x, r.center().y - l.size().h / 2.0 + 0.5), label.fade(0.62));
        }
        let ring = if self.single { lens } else { lens.expand_xy(-5.0, -5.0) };
        cx.focus_ring(ring, ring.h / 2.0);
    }

    fn event(&mut self, st: &mut WheelState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() || self.w.count == 0 {
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                let caught = matches!(st.motion, Motion::Coast { .. });
                st.motion = Motion::Drag { y: p.pos.y, travel: 0.0, caught };
                (st.velocity, st.last) = (0.0, cx.now());
                cx.focus();
                cx.lock_pointer();
                cx.stop();
                cx.request_frame();
            }
            Event::PointerMove(p) => {
                let row_h = cx.env().size.height();
                if let Motion::Drag { y, travel, .. } = &mut st.motion {
                    let dy = p.pos.y - *y;
                    *y = p.pos.y;
                    *travel += dy.abs();
                    // A hand that trembles while clicking does not turn the drum.
                    if *travel > 3.0 && dy != 0.0 {
                        self.turn(st, cx, -dy / row_h);
                    }
                }
            }
            Event::PointerUp(p) => {
                let Motion::Drag { travel, caught, .. } = st.motion else { return };
                if travel <= 3.0 && !caught {
                    let (radius, row_h) = self.drum(cx.bounds(), cx.env());
                    let y = (p.pos.y - cx.bounds().center().y) / radius;
                    let rows = (y.clamp(-1.0, 1.0).asin() * radius / row_h).round();
                    st.motion = Motion::Rest;
                    if self.index(st.pos.round() + rows).is_some() {
                        let to = st.pos.round() + rows;
                        return self.go(st, cx, to);
                    }
                }
                self.release(st, cx);
            }
            Event::PointerCancel => {
                st.velocity = 0.0;
                self.release(st, cx);
            }
            Event::Wheel(w) => {
                if self.wheel(st, cx, w) {
                    cx.stop();
                }
            }
            Event::KeyDown(k) => self.key(st, cx, k),
            // Upwards is where larger numbers are not, but "more" is what was asked for.
            Event::Increment => self.go(st, cx, self.heading(st) + 1.0),
            Event::Decrement => self.go(st, cx, self.heading(st) - 1.0),
            Event::SetValue(v) => {
                if let Some(i) = self.search(&fold(v)) {
                    self.go(st, cx, self.row_of(i, st.pos));
                }
            }
            _ => {}
        }
    }

    fn access(&self, _: &WheelState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::SpinButton, self.w.label.clone());
        if let Some(i) = self.index(self.nearest(self.w.selected.value as f32)) {
            let text = (self.w.text)(i);
            n.set_value(match &self.w.unit {
                Some(u) => format!("{text} {u}"),
                None => text,
            });
        }
        for a in [accesskit::Action::Increment, accesskit::Action::Decrement, accesskit::Action::SetValue] {
            n.add_action(a);
        }
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// Picks a time of day with drums. Create one with [`time_wheel`].
#[must_use]
pub struct TimeWheel<S: 'static> {
    value: Binding<S, Time>,
    locale: Rc<DateLocale>,
    hour12: Option<bool>,
    step: u8,
    seconds: bool,
}
/// Drums for hours and minutes, for picking a time without typing.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { alarm: Time }
/// # fn view(app: &App) -> impl View<App> {
/// time_wheel(bind!(app.alarm)).minute_step(5)
/// # }
/// ```
pub fn time_wheel<S: 'static>(value: impl Into<Binding<S, Time>>) -> TimeWheel<S> {
    TimeWheel { value: value.into(), locale: DateLocale::shared(), hour12: None, step: 1, seconds: false }
}
impl<S: 'static> TimeWheel<S> {
    /// Runs when the user picks a time.
    pub fn on_change(mut self, f: impl Fn(&mut S, Time, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// Names and the default for the twelve-hour clock.
    pub fn locale(mut self, l: impl Into<Rc<DateLocale>>) -> Self {
        self.locale = l.into();
        self
    }
    /// Overrides whether the clock has twelve hours.
    pub fn hour12(mut self, on: bool) -> Self {
        self.hour12 = Some(on);
        self
    }
    /// Offers only every `n`th minute.
    pub fn minute_step(mut self, n: u8) -> Self {
        self.step = n.clamp(1, 30);
        self
    }
    /// Adds a wheel for seconds.
    pub fn seconds(mut self) -> Self {
        self.seconds = true;
        self
    }
}
/// Connects one drum to a part of a value. Drums share the value, so that turning two
/// of them before the next rebuild does not lose the first change.
fn part<S: 'static, T: Copy + 'static>(
    whole: &Rc<Cell<T>>,
    set: &Option<crate::OnChange<S, T>>,
    index: usize,
    change: impl Fn(T, usize) -> T + 'static,
) -> Binding<S, usize> {
    let whole = whole.clone();
    let Some(set) = set.clone() else { return index.into() };
    Binding::new(index, move |s, i, cx| {
        whole.set(change(whole.get(), i));
        set(s, whole.get(), cx);
    })
}
impl<S: 'static> View<S> for TimeWheel<S> {
    fn el(self) -> El<S> {
        let TimeWheel { value: Binding { value: t, set }, locale, hour12, step, seconds } = self;
        let twelve = hour12.unwrap_or(locale.hour12);
        let whole = Rc::new(Cell::new(t));
        let make = |h: u8, m: u8, s: u8| Time::hm(h, m).add_seconds(s.min(59) as i64);
        let hours = if twelve { 12 } else { 24 };
        let l = locale.clone();
        let two = move |i: usize| l.digits(format!("{i:02}"));
        let l = locale.clone();
        let hour_text =
            move |i: usize| l.digits(if twelve { ((i + 11) % 12 + 1).to_string() } else { format!("{i:02}") });
        let hour = part(&whole, &set, t.hour() as usize % hours, move |t, i| {
            let half = if twelve && t.is_pm() { 12 } else { 0 };
            make(i as u8 + half, t.minute(), t.second())
        });
        let mut wheels = vec![wheel_picker_with(hours, hour_text, hour).label(&locale.hour).looping()];
        // Rounded down, so that opening the picker never moves the time forward.
        let minute =
            part(&whole, &set, (t.minute() / step) as usize, move |t, i| make(t.hour(), i as u8 * step, t.second()));
        let minutes = 60usize.div_ceil(step as usize);
        wheels.push(
            wheel_picker_with(
                minutes,
                {
                    let two = two.clone();
                    move |i| two(i * step as usize)
                },
                minute,
            )
            .label(&locale.minute)
            .looping(),
        );
        if seconds {
            let second = part(&whole, &set, t.second() as usize, move |t, i| make(t.hour(), t.minute(), i as u8));
            wheels.push(wheel_picker_with(60, two, second).label(&locale.second).looping());
        }
        let clock = wheels.len();
        if twelve {
            let half = part(&whole, &set, t.is_pm() as usize, move |t, i| {
                make(t.hour() % 12 + 12 * i as u8, t.minute(), t.second())
            });
            let half = wheel_picker([&locale.am, &locale.pm], half).label(&locale.period);
            // In East Asia it comes first.
            wheels.insert(if locale.twelve_hours.starts_with('a') { 0 } else { clock }, half);
        }
        WheelGroup { clock, ..wheel_group(wheels) }.el()
    }
}

/// Picks a length of time with drums. Create one with [`duration_wheel`].
#[must_use]
pub struct DurationWheel<S: 'static> {
    value: Binding<S, Duration>,
    max_hours: usize,
    step: u8,
    seconds: bool,
    units: [String; 3],
}
/// Drums for hours and minutes that pick a length of time instead of a time of day.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { timer: std::time::Duration }
/// # fn view(app: &App) -> impl View<App> {
/// duration_wheel(bind!(app.timer)).max_hours(5).minute_step(5)
/// # }
/// ```
pub fn duration_wheel<S: 'static>(value: impl Into<Binding<S, Duration>>) -> DurationWheel<S> {
    DurationWheel { value: value.into(), max_hours: 23, step: 1, seconds: false, units: ["h", "min", "s"].map(tr) }
}
impl<S: 'static> DurationWheel<S> {
    /// Runs when the user picks a duration.
    pub fn on_change(mut self, f: impl Fn(&mut S, Duration, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// The longest time in hours, up to 9999. The default is 23.
    pub fn max_hours(mut self, n: usize) -> Self {
        self.max_hours = n.min(9999);
        self
    }
    /// Offers only every `n`th minute.
    pub fn minute_step(mut self, n: u8) -> Self {
        self.step = n.clamp(1, 30);
        self
    }
    /// Adds a wheel for seconds.
    pub fn seconds(mut self) -> Self {
        self.seconds = true;
        self
    }
    /// Replaces the words next to hours, minutes and seconds.
    pub fn units(mut self, u: [&str; 3]) -> Self {
        self.units = u.map(String::from);
        self
    }
}
impl<S: 'static> View<S> for DurationWheel<S> {
    fn el(self) -> El<S> {
        let DurationWheel { value: Binding { value, set }, max_hours, step, seconds, units: [h, m, s] } = self;
        // More than the wheels can show, such as `Duration::MAX`, counts as the most that they can.
        let value = value.min(Duration::from_secs(max_hours as u64 * 3600 + 3599));
        let whole = Rc::new(Cell::new(value));
        let split = |d: Duration| (d.as_secs() / 3600, d.as_secs() / 60 % 60, d.as_secs() % 60);
        let make = |h: u64, m: u64, s: u64| Duration::from_secs(h * 3600 + m * 60 + s);
        let (hv, mv, sv) = split(value);
        // Screen readers would spell the short forms.
        let name = |unit: &str, i: usize| {
            if unit == tr(["h", "min", "s"][i]) { tr(["Hours", "Minutes", "Seconds"][i]) } else { unit.to_owned() }
        };
        let step = step as u64;
        let hours = part(&whole, &set, hv as usize, move |d, i| {
            let (_, m, s) = split(d);
            make(i as u64, m, s)
        });
        let minutes = part(&whole, &set, (mv / step) as usize, move |d, i| {
            let (h, _, s) = split(d);
            make(h, i as u64 * step, s)
        });
        let number = |i: usize| Locale::shared().plain(i);
        let mut wheels = vec![
            wheel_picker_with(max_hours + 1, number, hours).label(name(&h, 0)).unit(h),
            wheel_picker_with(60u64.div_ceil(step) as usize, move |i| number(i * step as usize), minutes)
                .label(name(&m, 1))
                .unit(m)
                .looping(),
        ];
        if seconds {
            let secs = part(&whole, &set, sv as usize, move |d, i| {
                let (h, m, _) = split(d);
                make(h, m, i as u64)
            });
            wheels.push(wheel_picker_with(60, number, secs).label(name(&s, 2)).unit(s).looping());
        }
        wheel_group(wheels).el()
    }
}
