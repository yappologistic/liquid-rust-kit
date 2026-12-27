//! Sliders and steppers.

use std::cell::{Cell, RefCell};
use std::ops::RangeInclusive;
use std::rc::{Rc, Weak};

use accesskit::{Action, Orientation, Role};

use crate::widgets::button::paint_quiet;
use crate::widgets::toggle::{INSET, Knob, Slide, also, dim, is_drag, label_style};
use crate::words::tr;
use crate::{
    AccessCx, Animated, Binding, BuildCx, Constraints, Corners, Cx, El, Emphasis, Env, Event, EventCx, Icon, Key,
    KeyEvent, LayoutCx, Locale, NamedKey, OnChange, PaintCx, Point, PointerButton, PointerEvent, Rect, Scene, Size,
    Spring, TextOptions, TextStyle, View, Widget, action, icons, pt, rect, size,
};

/// Numbers that sliders and steppers can edit: all of Rust's integers and floats.
pub trait NumericValue: Copy + PartialEq + 'static {
    /// The step of a control that is not given one. Zero moves freely.
    const STEP: f64;
    /// The number as an `f64`.
    fn to_f64(self) -> f64;
    /// Rounds and limits `v` to what the type can hold.
    fn from_f64(v: f64) -> Self;
}
macro_rules! numeric {
    ($step:literal: $($t:ty)+) => {
        $(impl NumericValue for $t {
            const STEP: f64 = $step;
            fn to_f64(self) -> f64 {
                self as f64
            }
            fn from_f64(v: f64) -> Self {
                (if Self::STEP > 0.0 { v.round() } else { v }) as $t
            }
        })+
    };
}
numeric!(0.0: f32 f64);
numeric!(1.0: i8 i16 i32 i64 isize u8 u16 u32 u64 usize);

/// The values a control can take. Always a valid range, whatever it was made from.
#[derive(Clone, Copy)]
pub(crate) struct Scale {
    lo: f64,
    hi: f64,
    step: f64,
    /// Rounds to what the app's number type can hold.
    fit: fn(f64) -> f64,
}
impl Scale {
    pub fn new(a: f64, b: f64, step: f64) -> Self {
        // The distance has to be finite too.
        let (lo, hi) = if (b - a).is_finite() { (a.min(b), a.max(b)) } else { (0.0, 1.0) };
        Scale { lo, hi, step: if step.is_finite() { step.abs() } else { 0.0 }, fit: |v| v }
    }
    fn of<T: NumericValue>(range: &RangeInclusive<T>, step: Option<T>) -> Self {
        let step = step.map_or(T::STEP, T::to_f64);
        Scale { fit: |v| T::from_f64(v).to_f64(), ..Self::new(range.start().to_f64(), range.end().to_f64(), step) }
    }
    pub fn clamp(&self, v: f64) -> f64 {
        if v.is_nan() { self.lo } else { v.clamp(self.lo, self.hi) }
    }
    /// The nearest value the user can choose.
    pub fn snap(&self, v: f64) -> f64 {
        let v = self.clamp(v);
        if self.step == 0.0 || v == self.hi {
            return (self.fit)(v);
        }
        let n = ((v - self.lo) / self.step).round();
        // Dividing by ten is exact where multiplying by a tenth is not.
        let per_unit = (1.0 / self.step).round();
        let exact = per_unit > 0.0 && (per_unit * self.step - 1.0).abs() < 1.0e-6;
        let d = if exact { n / per_unit } else { n * self.step };
        (self.fit)(self.clamp(self.lo + d))
    }
    fn fraction(&self, v: f64) -> f32 {
        let span = self.hi - self.lo;
        if span > 0.0 { ((self.clamp(v) - self.lo) / span) as f32 } else { 0.0 }
    }
    fn at(&self, fraction: f32) -> f64 {
        self.lo + (self.hi - self.lo) * fraction as f64
    }
    /// The effect of an arrow key and of a page key.
    fn steps(&self) -> (f64, f64) {
        let span = self.hi - self.lo;
        if self.step > 0.0 { (self.step, self.step.max(span / 10.0)) } else { (span / 20.0, span / 5.0) }
    }
    /// The value after pressing `k`, or `None` if the key means nothing to a slider.
    pub fn key(&self, k: &KeyEvent, v: f64) -> Option<f64> {
        if k.mods.ctrl || k.mods.alt || k.mods.meta {
            return None;
        }
        let (small, large) = self.steps();
        let v = self.clamp(v);
        let Key::Named(key) = &k.key else { return None };
        Some(self.snap(match key {
            NamedKey::ArrowRight | NamedKey::ArrowUp => v + small,
            NamedKey::ArrowLeft | NamedKey::ArrowDown => v - small,
            NamedKey::PageUp => v + large,
            NamedKey::PageDown => v - large,
            NamedKey::Home => self.lo,
            NamedKey::End => self.hi,
            _ => return None,
        }))
    }
    /// The value a screen reader asks for.
    pub fn access_event(&self, e: &Event, v: f64) -> Option<f64> {
        let (small, _) = self.steps();
        let v = self.clamp(v);
        match e {
            Event::Increment => Some(self.snap(v + small)),
            Event::Decrement => Some(self.snap(v - small)),
            Event::SetValue(s) => Locale::shared().parse_number(s).map(|v| self.snap(v)),
            _ => None,
        }
    }
    pub fn describe(&self, n: &mut accesskit::Node, v: f64, text: String, editable: bool) {
        n.set_value(text);
        n.set_numeric_value(v);
        n.set_min_numeric_value(self.lo);
        n.set_max_numeric_value(self.hi);
        n.set_numeric_value_step(self.steps().0);
        if editable {
            for a in [Action::Increment, Action::Decrement, Action::SetValue] {
                n.add_action(a);
            }
        } else {
            n.set_read_only();
        }
    }
    /// The number with as many decimals as the control can change.
    fn text(&self, v: f64) -> String {
        let finest = if self.step > 0.0 { self.step } else { (self.hi - self.lo) / 100.0 };
        let digits = (0..6).find(|d| {
            let x = finest * 10f64.powi(*d);
            x >= 0.999 && (self.step == 0.0 || (x - x.round()).abs() < 1.0e-6)
        });
        Locale::shared().write(&format!("{v:.*}", digits.unwrap_or(6) as usize), false)
    }
}

/// Turns a value into what screen readers say and steppers show.
type Format = Rc<dyn Fn(f64) -> String>;

// ---- slider ------------------------------------------------------------------

/// How a slider looks, apart from its value.
#[derive(Default)]
struct Look {
    vertical: bool,
    ticks: usize,
    icons: Option<(Icon, Icon)>,
}

/// Chooses a value from a range. Create one with [`slider`].
#[must_use]
pub struct Slider<S: 'static, T> {
    range: RangeInclusive<T>,
    value: Binding<S, T>,
    step: Option<T>,
    commit: Option<OnChange<S, T>>,
    format: Option<Format>,
    label: String,
    look: Look,
}

/// A slider that takes all the width it is offered.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { volume: f32, quality: u8 }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # show(
/// slider(0.0..=1.0, bind!(app.volume)).label("Volume").icons(icons::VOLUME, icons::VOLUME_2)
/// # ); show(
/// slider(0..=100, bind!(app.quality)).step(10).ticks(11).format(|v| format!("{v} percent"))
/// # );
/// # }
/// ```
pub fn slider<S: 'static, T: NumericValue>(range: RangeInclusive<T>, value: impl Into<Binding<S, T>>) -> Slider<S, T> {
    Slider {
        range,
        value: value.into(),
        step: None,
        commit: None,
        format: None,
        label: String::new(),
        look: Look::default(),
    }
}

/// Chooses a part of a range. Create one with [`range_slider`].
#[must_use]
pub struct RangeSlider<S: 'static, T> {
    range: RangeInclusive<T>,
    value: Binding<S, (T, T)>,
    step: Option<T>,
    commit: Option<OnChange<S, (T, T)>>,
    format: Option<Format>,
    label: String,
    look: Look,
}

/// A slider with two thumbs, for the lower and the upper end of a range.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { price: (u32, u32) }
/// # fn view(app: &App) -> impl View<App> {
/// range_slider(0..=500, bind!(app.price)).step(10).label("Price")
/// # }
/// ```
pub fn range_slider<S: 'static, T: NumericValue>(
    range: RangeInclusive<T>,
    value: impl Into<Binding<S, (T, T)>>,
) -> RangeSlider<S, T> {
    RangeSlider {
        range,
        value: value.into(),
        step: None,
        commit: None,
        format: None,
        label: String::new(),
        look: Look::default(),
    }
}

macro_rules! slider_options {
    ($name:ident, $value:ty) => {
        impl<S: 'static, T: NumericValue> $name<S, T> {
            /// Called for every change, also while dragging.
            pub fn on_change(mut self, f: impl Fn(&mut S, $value, &mut Cx) + 'static) -> Self {
                also(&mut self.value, f);
                self
            }
            /// Called when the user has made up their mind: the thumb was released, or a
            /// key pressed. The place for work that is too slow to do while dragging.
            pub fn on_commit(mut self, f: impl Fn(&mut S, $value, &mut Cx) + 'static) -> Self {
                self.commit = Some(Rc::new(f));
                self
            }
            /// Only allows multiples of `s` from the start of the range, and its end.
            /// Whole numbers have a step of one by default.
            pub fn step(mut self, s: T) -> Self {
                self.step = Some(s);
                self
            }
            /// Draws `count` evenly spaced marks, including one at each end.
            pub fn ticks(mut self, count: usize) -> Self {
                self.look.ticks = count;
                self
            }
            /// Icons at the start and end of the track.
            pub fn icons(mut self, min: Icon, max: Icon) -> Self {
                self.look.icons = Some((min, max));
                self
            }
            /// Stands upright, with the smallest value at the bottom.
            pub fn vertical(mut self) -> Self {
                self.look.vertical = true;
                self
            }
            /// What the value is, for screen readers.
            pub fn label(mut self, l: impl Into<String>) -> Self {
                self.label = l.into();
                self
            }
            /// How screen readers say the value, for example with a unit.
            pub fn format(mut self, f: impl Fn(T) -> String + 'static) -> Self {
                self.format = Some(Rc::new(move |v| f(T::from_f64(v))));
                self
            }
        }
    };
}
slider_options!(Slider, T);
slider_options!(RangeSlider, (T, T));

impl<S: 'static, T: NumericValue> View<S> for Slider<S, T> {
    fn el(self) -> El<S> {
        let erase =
            |f: OnChange<S, T>| -> OnChange<S, [f64; 2]> { Rc::new(move |s, v, cx| f(s, T::from_f64(v[0]), cx)) };
        let v = self.value.value.to_f64();
        El::new(Track {
            model: Rc::new(Model {
                scale: Scale::of(&self.range, self.step),
                values: Cell::new([v, v]),
                labels: vec![self.label],
                set: self.value.set.map(erase),
                commit: self.commit.map(erase),
                format: self.format,
                vertical: self.look.vertical,
                rings: Cell::default(),
            }),
            look: self.look,
        })
    }
}
impl<S: 'static, T: NumericValue> View<S> for RangeSlider<S, T> {
    fn el(self) -> El<S> {
        let erase = |f: OnChange<S, (T, T)>| -> OnChange<S, [f64; 2]> {
            Rc::new(move |s, v, cx| f(s, (T::from_f64(v[0]), T::from_f64(v[1])), cx))
        };
        let scale = Scale::of(&self.range, self.step);
        let (a, b) = self.value.value;
        let (a, b) = (scale.clamp(a.to_f64()), scale.clamp(b.to_f64()));
        let name = |end: &str| if self.label.is_empty() { end.to_owned() } else { format!("{}, {end}", self.label) };
        El::new(Track {
            model: Rc::new(Model {
                scale,
                values: Cell::new([a.min(b), a.max(b)]),
                labels: vec![name(&tr("minimum")), name(&tr("maximum"))],
                set: self.value.set.map(erase),
                commit: self.commit.map(erase),
                format: self.format,
                vertical: self.look.vertical,
                rings: Cell::default(),
            }),
            look: self.look,
        })
    }
}

/// What a slider and its thumbs share.
struct Model<S: 'static> {
    scale: Scale,
    /// A single slider only uses the first value. Kept up to date between an event and
    /// the rebuild that follows, in case another event comes first.
    values: Cell<[f64; 2]>,
    /// One for each thumb.
    labels: Vec<String>,
    set: Option<OnChange<S, [f64; 2]>>,
    commit: Option<OnChange<S, [f64; 2]>>,
    format: Option<Format>,
    vertical: bool,
    /// Where the thumbs are on screen, for their focus rings.
    rings: Cell<[Rect; 2]>,
}
impl<S: 'static> Model<S> {
    fn put(&self, cx: &mut EventCx<S>, i: usize, v: f64) {
        let old = self.values.get();
        let mut new = old;
        new[i] = self.scale.snap(v);
        if self.labels.len() == 2 {
            // Thumbs stop at each other.
            new[i] = if i == 0 { new[0].min(old[1]) } else { new[1].max(old[0]) };
        }
        if new != old
            && let Some(set) = &self.set
        {
            self.values.set(new);
            cx.change(set, new);
        }
    }
    fn commit(&self, cx: &mut EventCx<S>) {
        if let Some(f) = &self.commit {
            cx.change(f, self.values.get());
        }
    }
    fn fraction(&self, i: usize) -> f32 {
        self.scale.fraction(self.values.get()[i])
    }
}

/// Where the parts of a slider are. `m` stands for a distance from its lower end.
struct Rail {
    area: Rect,
    vertical: bool,
    /// Length and thickness of the resting thumb.
    thumb: Size,
}
impl Rail {
    fn new(b: Rect, env: &Env, look: &Look) -> Self {
        let h = env.size.height();
        let icon = if look.icons.is_some() { env.size.icon_size() + ICON_GAP } else { 0.0 };
        let area = if look.vertical { b.expand_xy(0.0, -icon) } else { b.expand_xy(-icon, 0.0) };
        let short = (h * 0.56).round();
        let room = if look.vertical { area.h } else { area.w }.max(0.0);
        Rail { area, vertical: look.vertical, thumb: size((short * 1.6).round().min(room), short) }
    }
    fn len(&self) -> f32 {
        if self.vertical { self.area.h } else { self.area.w }.max(0.0)
    }
    /// How far the middle of a thumb can travel.
    fn path(&self) -> f32 {
        (self.len() - self.thumb.w).max(0.0)
    }
    fn m_of(&self, fraction: f32) -> f32 {
        self.thumb.w / 2.0 + self.path() * fraction
    }
    fn fraction_of(&self, m: f32) -> f32 {
        let path = self.path();
        if path > 0.0 { ((m - self.thumb.w / 2.0) / path).clamp(0.0, 1.0) } else { 0.0 }
    }
    fn m_at(&self, p: Point) -> f32 {
        if self.vertical { self.area.bottom() - p.y } else { p.x - self.area.x }
    }
    fn point(&self, m: f32) -> Point {
        let c = self.area.center();
        if self.vertical { pt(c.x, self.area.bottom() - m) } else { pt(self.area.x + m, c.y) }
    }
    fn span(&self, from: f32, to: f32, thickness: f32) -> Rect {
        let half = pt(thickness / 2.0, thickness / 2.0);
        let r = Rect::from_points(self.point(from), self.point(to));
        if self.vertical { rect(r.x - half.x, r.y, thickness, r.h) } else { rect(r.x, r.y - half.y, r.w, thickness) }
    }
}
const ICON_GAP: f32 = 10.0;

struct Track<S: 'static> {
    model: Rc<Model<S>>,
    look: Look,
}
#[derive(Default)]
struct TrackState {
    slides: [Slide; 2],
    grab: Option<Grab>,
    /// The thumb that was used last lies on top.
    front: usize,
}
struct Grab {
    thumb: usize,
    start: Point,
    /// Distance of the pointer from the middle of the thumb, if it was hit.
    offset: Option<f32>,
    /// Touches wait until it is clear that they do not want to scroll.
    waiting: bool,
    /// Both thumbs are at the same place, so the direction decides which one moves.
    tied: bool,
}

impl<S: 'static> Track<S> {
    fn count(&self) -> usize {
        self.model.labels.len()
    }
    fn follow(&self, cx: &mut EventCx<S>, g: &Grab, rail: &Rail, p: Point) {
        let m = rail.m_at(p) - g.offset.unwrap_or(0.0);
        self.model.put(cx, g.thumb, self.model.scale.at(rail.fraction_of(m)));
    }
    fn grab(&self, rail: &Rail, p: &PointerEvent) -> Grab {
        let m = rail.m_at(p.pos);
        let at = |i| rail.m_of(self.model.fraction(i));
        let tied = self.count() == 2 && (at(0) - at(1)).abs() < 0.5;
        let thumb = if self.count() == 1 {
            0
        } else if tied {
            (m > at(0)) as usize
        } else {
            ((m - at(1)).abs() < (m - at(0)).abs()) as usize
        };
        let d = m - at(thumb);
        let slack = if p.touch { 10.0 } else { 2.0 };
        let offset = (d.abs() <= rail.thumb.w / 2.0 + slack).then_some(d);
        Grab { thumb, start: p.pos, offset, waiting: p.touch, tied: tied && offset.is_some() }
    }
}

impl<S: 'static> Widget<S> for Track<S> {
    type State = TrackState;

    fn build(&mut self, _: &mut TrackState, cx: &mut BuildCx<S>) {
        let me = cx.id();
        for i in 0..self.count() {
            cx.children.push(El::new(Thumb { index: i, model: self.model.clone() }).key((me, i)));
        }
    }

    fn layout(&mut self, _: &mut TrackState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let h = cx.env().size.height();
        let s = c.biggest_or(size(DEFAULT_LENGTH, DEFAULT_LENGTH));
        let s = c.clamp(if self.look.vertical { size(h, s.h) } else { size(s.w, h) });
        if self.count() == 1 {
            cx.layout_child(0, Constraints::tight(s));
            cx.place_child(0, Point::ZERO);
        } else {
            let rail = Rail::new(Rect::from_origin_size(Point::ZERO, s), cx.env(), &self.look);
            let t = if self.look.vertical { size(rail.thumb.h, rail.thumb.w) } else { rail.thumb };
            for i in 0..self.count() {
                let r = Rect::from_center_size(rail.point(rail.m_of(self.model.fraction(i))), t);
                cx.layout_child(i, Constraints::tight(t));
                cx.place_child(i, r.origin());
            }
        }
        s
    }

    fn paint(&mut self, st: &mut TrackState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (b, k) = (cx.bounds(), &env.theme.colors);
        let rail = Rail::new(b, &env, &self.look);
        let (n, thick) = (self.count(), (rail.thumb.h * 0.34).round());
        let t = if rail.vertical { size(rail.thumb.h, rail.thumb.w) } else { rail.thumb };

        let held = st.grab.as_ref().filter(|g| !g.waiting || g.offset.is_some()).map(|g| g.thumb);
        let mut at = [0.0; 2];
        let mut knobs: [Option<Knob>; 2] = [None, None];
        for i in 0..n {
            let spring = if held == Some(i) { Spring::INTERACTIVE } else { Spring::SMOOTH };
            let slide = &mut st.slides[i];
            let (pos, lift) = slide.animate(cx, self.model.fraction(i), held == Some(i), spring);
            at[i] = rail.m_of(pos);
            let grow = size(rail.thumb.h * 0.62, rail.thumb.h * 0.56);
            knobs[i] = Some(Knob {
                rect: Rect::from_center_size(rail.point(at[i]), t),
                color: crate::Color::WHITE,
                lift,
                grow: if rail.vertical { size(grow.h, grow.w) } else { grow },
                speed: slide.speed(rail.path()),
                vertical: rail.vertical,
                bend: 0.5,
                magnify: 1.0,
            });
        }
        let (from, to) = if n == 2 { (at[0].min(at[1]), at[0].max(at[1])) } else { (0.0, at[0]) };

        cx.scene.push_opacity(dim(&env));
        self.paint_ends(cx, b, &env);
        let draw = |scene: &mut Scene, thick: f32| {
            scene.fill(rail.span(0.0, rail.len(), thick), Corners::CAPSULE, k.fill);
            if env.theme.increase_contrast {
                scene.stroke(rail.span(0.0, rail.len(), thick), Corners::CAPSULE, 1.0, k.secondary_label);
            }
            scene.fill(rail.span(from, to, thick), Corners::CAPSULE, env.tint_bar());
        };
        if self.look.ticks > 1 && rail.path() / (self.look.ticks - 1) as f32 >= 4.0 {
            let side = (rail.thumb.h / 2.0 + (env.size.height() - rail.thumb.h) / 4.0).round();
            let side = if rail.vertical { pt(side, 0.0) } else { pt(0.0, side) };
            for i in 0..self.look.ticks {
                let c = rail.point(rail.m_of(i as f32 / (self.look.ticks - 1) as f32)) + side;
                cx.scene.fill(
                    Rect::from_center_size(c, Size::square(2.5)),
                    Corners::CAPSULE,
                    Emphasis::Tertiary.color(&env),
                );
            }
        }
        let lens = held.or(Some(st.front)).and_then(|i| knobs[i].as_ref()).filter(|k| k.lift > 0.01);
        match lens {
            None => draw(cx.scene, thick),
            Some(knob) => {
                // The glass magnifies the track, so its part of it is drawn thicker.
                let r = knob.shape();
                let (before, after) = if rail.vertical {
                    (rect(b.x, r.bottom(), b.w, b.bottom() - r.bottom()), rect(b.x, b.y, b.w, r.y - b.y))
                } else {
                    (rect(b.x, b.y, r.x - b.x, b.h), rect(r.right(), b.y, b.right() - r.right(), b.h))
                };
                let parts = [(before, 0.0, 1.0), (after, 0.0, 1.0), (r, r.w.min(r.h) / 2.0, 1.0 + knob.lift * 0.45)];
                for (area, radius, zoom) in parts.into_iter().filter(|p| !p.0.is_empty()) {
                    cx.scene.push_clip(area, radius);
                    draw(cx.scene, thick * zoom);
                    cx.scene.pop_clip();
                }
            }
        }
        cx.scene.pop_opacity();
        for i in [1 - st.front, st.front] {
            if let Some(knob) = &knobs[i] {
                knob.paint(cx);
            }
        }
        self.model.rings.set(knobs.map(|k| k.map_or(Rect::ZERO, |k| k.shape())));
        cx.paint_children();
    }

    fn event(&mut self, st: &mut TrackState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() || self.model.set.is_none() {
            st.grab = None;
            return;
        }
        let rail = Rail::new(cx.bounds(), cx.env(), &self.look);
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                let g = self.grab(&rail, p);
                cx.capture_pointer();
                cx.stop();
                cx.request_layout();
                let key = (cx.id(), g.thumb);
                cx.cx().focus(key);
                if !g.waiting && g.offset.is_none() {
                    self.follow(cx, &g, &rail, p.pos);
                }
                st.front = g.thumb;
                st.grab = Some(g);
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                let Some(g) = &mut st.grab else { return };
                let d = p.pos - g.start;
                let (along, across) = if rail.vertical { (-d.y, d.x) } else { (d.x, d.y) };
                if g.waiting && is_drag(p, along, across) {
                    g.waiting = false;
                    cx.lock_pointer();
                }
                if g.tied && along != 0.0 {
                    g.thumb = (along > 0.0) as usize;
                    g.tied = false;
                    st.front = g.thumb;
                    let key = (cx.id(), g.thumb);
                    cx.cx().focus(key);
                    cx.request_layout();
                }
                if !g.waiting {
                    self.follow(cx, g, &rail, p.pos);
                }
                cx.request_frame();
            }
            Event::PointerUp(p) => {
                if let Some(g) = st.grab.take() {
                    if g.waiting && g.offset.is_none() {
                        self.follow(cx, &g, &rail, p.pos);
                    }
                    self.model.commit(cx);
                }
                cx.request_frame();
            }
            Event::PointerCancel => {
                if st.grab.take().is_some_and(|g| !g.waiting) {
                    self.model.commit(cx);
                }
                cx.request_frame();
            }
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}
const DEFAULT_LENGTH: f32 = 180.0;

impl<S: 'static> Track<S> {
    fn paint_ends(&self, cx: &mut PaintCx<S>, b: Rect, env: &Env) {
        let Some((min, max)) = self.look.icons else { return };
        let (s, c) = (env.size.icon_size(), b.center());
        let color = env.label().fade(0.66);
        let boxes = if self.look.vertical {
            [rect(c.x - s / 2.0, b.bottom() - s, s, s), rect(c.x - s / 2.0, b.y, s, s)]
        } else {
            [rect(b.x, c.y - s / 2.0, s, s), rect(b.right() - s, c.y - s / 2.0, s, s)]
        };
        for (icon, r) in [min, max].into_iter().zip(boxes) {
            cx.scene.icon(icon, r, 2.0, color);
        }
    }
}

/// A thumb as the keyboard and screen readers see it. The track draws it.
struct Thumb<S: 'static> {
    index: usize,
    model: Rc<Model<S>>,
}
impl<S: 'static> Widget<S> for Thumb<S> {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = self.model.rings.get()[self.index];
        cx.focus_ring(r, r.w.min(r.h) / 2.0);
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() || self.model.set.is_none() {
            return;
        }
        let (m, v) = (&self.model, self.model.values.get()[self.index]);
        let new = match e {
            Event::KeyDown(k) => m.scale.key(k, v),
            _ => m.scale.access_event(e, v),
        };
        if let Some(new) = new {
            cx.stop();
            m.put(cx, self.index, new);
            m.commit(cx);
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let m = &self.model;
        let v = m.scale.clamp(m.values.get()[self.index]);
        let text = m.format.as_ref().map_or_else(|| m.scale.text(v), |f| f(v));
        let mut n = cx.node(Role::Slider, m.labels[self.index].clone());
        n.set_orientation(if m.vertical { Orientation::Vertical } else { Orientation::Horizontal });
        m.scale.describe(&mut n, v, text, m.set.is_some());
        Some(n)
    }
    fn focusable(&self) -> bool {
        self.model.set.is_some()
    }
}

// ---- stepper -----------------------------------------------------------------

/// Changes a number in small steps. Create one with [`stepper`].
#[must_use]
pub struct Stepper<S: 'static, T> {
    range: RangeInclusive<T>,
    value: Binding<S, T>,
    step: Option<T>,
    format: Option<Format>,
    label: String,
    show_value: bool,
}

/// A minus and a plus button. They repeat, ever faster, while held.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { guests: u32 }
/// # fn view(app: &App) -> impl View<App> {
/// row((text(format!("{} guests", app.guests)), spacer(), stepper(1..=12, bind!(app.guests)).label("Guests")))
/// # }
/// ```
pub fn stepper<S: 'static, T: NumericValue>(
    range: RangeInclusive<T>,
    value: impl Into<Binding<S, T>>,
) -> Stepper<S, T> {
    Stepper { range, value: value.into(), step: None, format: None, label: String::new(), show_value: false }
}
impl<S: 'static, T: NumericValue> Stepper<S, T> {
    /// Runs after every step, also while a button is held.
    pub fn on_change(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// How much one press changes. One by default for whole numbers, otherwise a
    /// twentieth of the range.
    pub fn step(mut self, s: T) -> Self {
        self.step = Some(s);
        self
    }
    /// What the value is, for screen readers.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// How the value is written and said, for example with a unit.
    pub fn format(mut self, f: impl Fn(T) -> String + 'static) -> Self {
        self.format = Some(Rc::new(move |v| f(T::from_f64(v))));
        self
    }
    /// Shows the value between the buttons.
    pub fn show_value(mut self) -> Self {
        self.show_value = true;
        self
    }
}
impl<S: 'static, T: NumericValue> View<S> for Stepper<S, T> {
    fn el(self) -> El<S> {
        El::new(Steps {
            scale: Scale::of(&self.range, self.step),
            value: self.value.value.to_f64(),
            set: self.value.set.map(|f| -> OnChange<S, f64> { Rc::new(move |s, v, cx| f(s, T::from_f64(v), cx)) }),
            format: self.format,
            label: self.label,
            show_value: self.show_value,
        })
    }
}

struct Steps<S: 'static> {
    scale: Scale,
    value: f64,
    set: Option<OnChange<S, f64>>,
    format: Option<Format>,
    label: String,
    show_value: bool,
}
struct StepsState<S: 'static> {
    repeat: Rc<Repeat<S>>,
    /// Index of the pressed button.
    pressed: Option<usize>,
    press: [Animated<f32>; 2],
}
impl<S: 'static> Default for StepsState<S> {
    fn default() -> Self {
        let repeat =
            Repeat { now: RefCell::new(None), run: Cell::new(0), stepped: Cell::new(false), paused: Cell::new(false) };
        StepsState { repeat: Rc::new(repeat), pressed: None, press: Default::default() }
    }
}

/// The current value and how to change it.
type Current<S> = (Scale, f64, OnChange<S, f64>);

/// Steps on a timer while a button is held. Timers outlive the widget value they were
/// started from, so this part of the state is shared with them.
struct Repeat<S: 'static> {
    /// Refreshed by every build.
    now: RefCell<Option<Current<S>>>,
    /// Counts presses and releases. A timer from another run is out of date.
    run: Cell<u32>,
    stepped: Cell<bool>,
    paused: Cell<bool>,
}
impl<S: 'static> Repeat<S> {
    /// Returns whether there was still room to step.
    fn step(&self, dir: f64, s: &mut S, cx: &mut Cx) -> bool {
        self.stepped.set(true);
        let change = self.now.borrow_mut().as_mut().and_then(|(scale, value, set)| {
            let v = scale.snap(scale.clamp(*value) + dir * scale.steps().0);
            (v != *value).then(|| {
                *value = v;
                (set.clone(), v)
            })
        });
        // The callback runs without the borrow, since it could cause another build.
        change.map(|(set, v)| set(s, v, cx)).is_some()
    }
    fn stop(&self) {
        self.run.set(self.run.get().wrapping_add(1));
    }
    fn after(me: Weak<Self>, run: u32, dir: f64, delay: f64, cx: &mut Cx) {
        cx.after(delay, move |s: &mut S, cx| {
            let Some(r) = me.upgrade().filter(|r| r.run.get() == run) else { return };
            if r.paused.get() || r.step(dir, s, cx) {
                Self::after(me, run, dir, if delay > 0.3 { 0.12 } else { (delay * 0.94).max(0.035) }, cx);
            }
        });
    }
}

impl<S: 'static> Steps<S> {
    fn font(env: &Env) -> TextStyle {
        label_style(env).weight(550.0).tabular()
    }
    fn text(&self, v: f64) -> String {
        self.format.as_ref().map_or_else(|| self.scale.text(v), |f| f(v))
    }
    fn button_w(env: &Env) -> f32 {
        (env.size.height() * 1.2).round()
    }
    fn buttons(b: Rect, env: &Env) -> [Rect; 2] {
        let w = Self::button_w(env).min(b.w / 2.0);
        [rect(b.x, b.y, w, b.h), rect(b.right() - w, b.y, w, b.h)]
    }
    fn can_step(&self, i: usize) -> bool {
        let v = self.scale.clamp(self.value);
        self.set.is_some() && if i == 0 { v > self.scale.lo } else { v < self.scale.hi }
    }
    fn put(&mut self, cx: &mut EventCx<S>, v: f64) {
        if v != self.value
            && let Some(set) = &self.set
        {
            cx.change(set, v);
            self.value = v;
        }
    }
}
impl<S: 'static> Widget<S> for Steps<S> {
    type State = StepsState<S>;

    fn build(&mut self, st: &mut StepsState<S>, cx: &mut BuildCx<S>) {
        let set = self.set.clone().filter(|_| !cx.is_disabled());
        if set.is_none() {
            st.repeat.stop();
        }
        *st.repeat.now.borrow_mut() = set.map(|set| (self.scale, self.value, set));
    }

    fn layout(&mut self, _: &mut StepsState<S>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let mut w = Self::button_w(cx.env()) * 2.0;
        let h = cx.env().size.height();
        if self.show_value {
            // As wide as the widest value, so that the buttons do not move.
            let font = Self::font(cx.env());
            let mut widest = 0f32;
            for v in [self.scale.lo, self.scale.hi, self.scale.clamp(self.value)] {
                let l = cx.text(&self.text(v), &font, TextOptions::default());
                widest = widest.max(l.size().w.ceil());
                cx.set_baseline(Some((h - l.size().h) / 2.0 + l.baseline()));
            }
            w += widest + 4.0;
        }
        c.clamp(size(w, h))
    }

    fn paint(&mut self, st: &mut StepsState<S>, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (r, k) = (cx.bounds(), &env.theme.colors);
        let is = env.size.icon_size();
        cx.scene.push_opacity(dim(&env));
        paint_quiet(cx, r, r.h / 2.0, 0.0, 0.0);
        let buttons = Self::buttons(r, &env);
        for (i, icon) in [icons::MINUS, icons::PLUS].into_iter().enumerate() {
            let down = st.pressed == Some(i) && self.can_step(i);
            let spring = if down { Spring::QUICK } else { Spring::SMOOTH };
            let press = cx.animate(&mut st.press[i], down as u8 as f32, spring);
            let b = buttons[i];
            cx.scene.fill(b.expand(-INSET), Corners::CAPSULE, k.fill.fade(press));
            let color = env.label().fade(if self.can_step(i) { 1.0 } else { 0.3 });
            cx.scene.icon(icon, Rect::from_center_size(b.center(), Size::square(is)), 2.2, color);
        }
        if self.show_value {
            let room = (buttons[1].x - buttons[0].right()).max(0.0);
            let text = self.text(self.scale.clamp(self.value));
            let l = cx.text(&text, &Self::font(&env), TextOptions::single_line(room));
            let c = r.center();
            cx.scene.text(&l, pt(c.x - l.size().w / 2.0, c.y - l.size().h / 2.0), env.label());
        } else {
            cx.scene.fill(Rect::from_center_size(r.center(), size(1.0, r.h * 0.46)), 0.0, k.separator);
        }
        cx.scene.pop_opacity();
        cx.focus_ring(r, r.h / 2.0);
    }

    fn event(&mut self, st: &mut StepsState<S>, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            st.pressed = None;
            return;
        }
        let buttons = Self::buttons(cx.bounds(), cx.env());
        let dir = |i: usize| if i == 0 { -1.0 } else { 1.0 };
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.stop();
                let hit = buttons.iter().position(|b| b.contains(p.pos));
                if let Some(i) = hit.filter(|i| self.can_step(*i)) {
                    cx.capture_pointer();
                    cx.focus();
                    st.pressed = Some(i);
                    st.repeat.stop();
                    st.repeat.stepped.set(false);
                    st.repeat.paused.set(false);
                    let me = Rc::downgrade(&st.repeat);
                    Repeat::after(me, st.repeat.run.get(), dir(i), 0.4, &mut cx.cx());
                }
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                if let Some(i) = st.pressed {
                    st.repeat.paused.set(!buttons[i].expand(8.0).contains(p.pos));
                }
            }
            Event::PointerUp(_) => {
                st.repeat.stop();
                if let Some(i) = st.pressed.take()
                    && !st.repeat.stepped.get()
                    && !st.repeat.paused.get()
                {
                    let r = st.repeat.clone();
                    cx.emit(&action(move |s, cx| _ = r.step(dir(i), s, cx)));
                }
                cx.request_frame();
            }
            Event::PointerCancel => {
                st.repeat.stop();
                st.pressed = None;
                cx.request_frame();
            }
            Event::KeyDown(k) => {
                if let Some(v) = self.scale.key(k, self.value) {
                    cx.stop();
                    self.put(cx, v);
                }
            }
            _ => {
                if let Some(v) = self.scale.access_event(e, self.value) {
                    self.put(cx, v);
                }
            }
        }
    }

    fn access(&self, _: &StepsState<S>, cx: &AccessCx) -> Option<accesskit::Node> {
        let v = self.scale.clamp(self.value);
        let mut n = cx.node(Role::SpinButton, self.label.clone());
        self.scale.describe(&mut n, v, self.text(v), self.set.is_some());
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.set.is_some()
    }
}
