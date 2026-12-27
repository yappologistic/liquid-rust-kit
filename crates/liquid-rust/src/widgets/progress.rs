//! Progress, activity and measurements.
//!
//! Indicators without an end ([`spinner`], [`indeterminate_bar`] and
//! [`skeleton`](crate::skeleton())) draw a new frame all the time while they are visible,
//! and only then. With [`Settings::reduce_motion`](crate::Settings) they change slowly on a
//! timer instead.

mod chart;
mod donut;

pub use chart::{Chart, ChartState, ChartValues, Sparkline, bar_chart, line_chart, sparkline};
pub use donut::{DonutChart, DonutState, donut_chart};

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::ops::RangeInclusive;
use std::rc::Rc;

use crate::words::tr;
use crate::{
    AccessCx, Animated, Color, Constraints, Corners, Emphasis, Env, Gradient, GradientKind, LayoutCx, LayoutDirection,
    Locale, Paint, PaintCx, Point, Rect, Size, Spring, TextOptions, TextStyle, Widget, impl_view, pt, rect, size,
};

/// Where a repeating animation is, `0..1`, while asking for the next frame if `r` can be
/// seen. `None` if motion should be reduced.
pub(super) fn phase<S: 'static>(cx: &mut PaintCx<S>, r: Rect, period: f64) -> Option<f32> {
    if cx.theme().reduce_motion {
        return None;
    }
    if is_visible(cx, r) {
        cx.request_endless_frame();
    }
    Some((cx.now() / period).fract() as f32)
}
fn is_visible<S: 'static>(cx: &PaintCx<S>, r: Rect) -> bool {
    let window = Rect::from_origin_size(Point::ZERO, cx.window_size());
    window.intersects(&r) && cx.scene.clip_bounds().is_none_or(|c| c.intersects(&r)) && cx.scene.opacity() > 0.0
}
/// A slow change of opacity instead of motion, at a few frames per second.
fn breath<S: 'static>(cx: &mut PaintCx<S>, r: Rect) -> f32 {
    if is_visible(cx, r) {
        cx.wake_after(0.1);
    }
    0.65 + 0.35 * ((cx.now() / 2.4).fract() as f32 * TAU).cos()
}

/// Limits to `0..=1` and turns NaN into 0.
fn unit(f: f32) -> f32 {
    f.clamp(0.0, 1.0).max(0.0)
}
fn percent(f: f32) -> String {
    Locale::shared().percent(f as f64)
}
/// Colours along an arc, spread over `sweep`. The gradient begins `pad` before the arc
/// does, so that the round cap at its start gets the first colour and not the last.
fn along_arc(colors: &[Color], start: f32, sweep: f32, pad: f32) -> Paint {
    if let [c] = colors {
        return (*c).into();
    }
    let n = colors.len().saturating_sub(1).max(1) as f32;
    let stops = colors.iter().take(Gradient::MAX_STOPS).enumerate();
    let stops = stops.map(|(i, c)| (((pad + i as f32 / n * sweep) / TAU).min(1.0), *c)).collect();
    Gradient { kind: GradientKind::Conic { center: pt(0.5, 0.5), start: start - pad }, stops }.into()
}
fn dim(env: &Env) -> f32 {
    if env.disabled { 0.42 } else { 1.0 }
}
fn access_progress(cx: &AccessCx, label: &str, fraction: Option<f32>, value: Option<String>) -> accesskit::Node {
    let mut n = cx.node(accesskit::Role::ProgressIndicator, label);
    if let Some(f) = fraction {
        n.set_numeric_value((f * 100.0) as f64);
        n.set_min_numeric_value(0.0);
        n.set_max_numeric_value(100.0);
        n.set_value(value.unwrap_or_else(|| percent(f)));
    } else {
        n.set_busy();
    }
    n
}

// ---- bar ---------------------------------------------------------------------

/// A bar that fills up. Create one with [`progress_bar`].
#[must_use]
pub struct ProgressBar {
    fraction: Option<f32>,
    label: String,
    value: Option<String>,
    colors: Vec<Color>,
}
/// Shows how much of a task is done, from 0 to 1. Takes the available width.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// # let (done, total) = (3, 8);
/// progress_bar(done as f32 / total as f32).label("Uploading").value(format!("{done} of {total}"))
/// # }
/// ```
pub fn progress_bar(fraction: f32) -> ProgressBar {
    ProgressBar { fraction: Some(unit(fraction)), label: String::new(), value: None, colors: Vec::new() }
}
/// A bar for tasks of unknown length. It moves only while it is visible.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// indeterminate_bar().label("Connecting")
/// # }
/// ```
pub fn indeterminate_bar() -> ProgressBar {
    ProgressBar { fraction: None, ..progress_bar(0.0) }
}
impl ProgressBar {
    /// A title above the bar, which screen readers use as well.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// A text at the end of the title line, such as `"3 of 8"`.
    pub fn value(mut self, v: impl Into<String>) -> Self {
        self.value = Some(v.into());
        self
    }
    /// Shows the percentage at the end of the title line.
    pub fn show_percent(self) -> Self {
        let p = percent(self.fraction.unwrap_or(0.0));
        self.value(p)
    }
    /// A gradient along the whole bar instead of the tint. Up to eight colours.
    pub fn colors(mut self, c: impl Into<Vec<Color>>) -> Self {
        self.colors = c.into();
        self
    }
}
impl_view!(ProgressBar);

fn title_styles(env: &Env) -> (TextStyle, TextStyle) {
    let s = env.theme.typography.callout.clone().size(env.size.font_size() * 0.95);
    (s.clone().weight(500.0), s.tabular())
}
/// Height of the line with a title and a value above a bar.
fn title_height<S: 'static>(cx: &mut LayoutCx<S>, shown: bool) -> f32 {
    if !shown {
        return 0.0;
    }
    let font = title_styles(cx.env()).0;
    cx.text("0", &font, TextOptions::default()).size().h.ceil() + 6.0
}
fn paint_title<S: 'static>(cx: &mut PaintCx<S>, r: Rect, label: &str, value: Option<&str>) {
    let env = cx.env().clone();
    let (bold, plain) = title_styles(&env);
    let mut room = r.w;
    if let Some(v) = value {
        let l = cx.text(v, &plain, TextOptions::single_line(r.w));
        cx.scene.text(&l, pt(r.right() - l.size().w, r.y), Emphasis::Secondary.color(&env));
        room -= l.size().w + 10.0;
    }
    let l = cx.text(label, &bold, TextOptions::single_line(room.max(0.0)));
    cx.scene.text(&l, r.origin(), env.label());
}
fn bar_height(env: &Env) -> f32 {
    (env.size.height() * 0.19).round()
}
/// The whole length of a bar, outlined when more contrast is wanted, like a slider's.
fn paint_track<S: 'static>(cx: &mut PaintCx<S>, track: Rect) {
    let (more, k) = (cx.theme().increase_contrast, cx.theme().colors.clone());
    cx.scene.fill(track, Corners::CAPSULE, k.secondary_fill);
    if more {
        cx.scene.stroke(track, Corners::CAPSULE, 1.0, k.secondary_label);
    }
}
/// The same along an arc.
fn paint_arc_track<S: 'static>(cx: &mut PaintCx<S>, c: Point, radius: f32, w: f32, start: f32, sweep: f32) {
    let (more, k) = (cx.theme().increase_contrast, cx.theme().colors.clone());
    cx.scene.arc(c, radius, w, start, sweep, k.secondary_fill);
    if !more {
        return;
    }
    let half = (w - 1.0) / 2.0;
    for side in [-half, half] {
        cx.scene.arc(c, radius + side, 1.0, start, sweep, k.secondary_label);
    }
    if sweep < TAU {
        for (end, turn) in [(start, PI), (start + sweep, 0.0)] {
            let (sin, cos) = end.sin_cos();
            cx.scene.arc(c + pt(cos, sin) * radius, half, 1.0, end + turn, PI, k.secondary_label);
        }
    }
}
/// Fills the first part of a track with a slice of colours that span all of it.
fn paint_fill<S: 'static>(cx: &mut PaintCx<S>, track: Rect, f: f32, colors: &[Color]) {
    if f <= 0.0 {
        return;
    }
    // Never shorter than round, and then faint, so that it grows out of nothing.
    let w = (track.w * f).max(track.h.min(track.w));
    let fade = (track.w * f / (track.h * 0.5)).min(1.0);
    let paint = match colors {
        [] => cx.env().tint_bar().into(),
        [c] => (*c).into(),
        _ => {
            let kind = GradientKind::Linear { start: pt(0.0, 0.0), end: pt(track.w / w, 0.0) };
            Paint::from(Gradient { kind, ..Gradient::horizontal(&colors[..colors.len().min(Gradient::MAX_STOPS)]) })
        }
    };
    cx.scene.push_opacity(fade);
    cx.scene.fill(rect(track.x, track.y, w, track.h), Corners::CAPSULE, paint);
    cx.scene.pop_opacity();
}

impl<S: 'static> Widget<S> for ProgressBar {
    type State = Animated<f32>;
    fn layout(&mut self, _: &mut Animated<f32>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let top = title_height(cx, !self.label.is_empty() || self.value.is_some());
        c.clamp(size(c.biggest_or(size(200.0, 0.0)).w, top + bar_height(cx.env())))
    }
    fn paint(&mut self, st: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let h = bar_height(&env).min(r.h);
        cx.scene.push_opacity(dim(&env));
        if !self.label.is_empty() || self.value.is_some() {
            paint_title(cx, r, &self.label, self.value.as_deref());
        }
        let track = rect(r.x, r.bottom() - h, r.w, h);
        paint_track(cx, track);
        if let Some(f) = self.fraction {
            let f = cx.animate(st, f, Spring::SMOOTH);
            paint_fill(cx, track, f, &self.colors);
        } else if let Some(t) = phase(cx, track, 1.5) {
            // Both ends ease in and out, one after the other, so the piece stretches.
            let ease = |t: f32| (0.5 - 0.5 * (unit(t) * PI).cos()).powf(1.1);
            let (a, b) = (ease(t * 1.35 - 0.35), ease(t * 1.35));
            let x = |t: f32| track.x - h + t * (track.w + h);
            cx.scene.push_clip(track, h / 2.0);
            cx.scene.fill(rect(x(a), track.y, x(b) - x(a), h), Corners::CAPSULE, env.tint_bar());
            cx.scene.pop_clip();
        } else {
            let a = breath(cx, track);
            cx.scene.fill(track, Corners::CAPSULE, env.tint_bar().fade(a * 0.8));
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &Animated<f32>, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(access_progress(cx, &self.label, self.fraction, self.value.clone()))
    }
}

// ---- spinner -----------------------------------------------------------------

/// Turns while something is going on. Create one with [`spinner`].
#[must_use]
pub struct Spinner {
    diameter: Option<f32>,
    label: String,
}
/// Shows that the app is busy. It takes the foreground colour of its surroundings and
/// moves only while it is visible, and only every now and then if the user wants less motion.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// row((spinner().label("Loading photos"), text("Loading…").secondary()))
/// # }
/// ```
pub fn spinner() -> Spinner {
    Spinner { diameter: None, label: tr("Loading") }
}
impl Spinner {
    /// Diameter. The default follows the control size.
    pub fn size(mut self, d: f32) -> Self {
        self.diameter = Some(d.max(0.0));
        self
    }
    /// What screen readers say. The default is `"Loading"`.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
}
impl_view!(Spinner);
impl<S: 'static> Widget<S> for Spinner {
    type State = ();
    fn env(&self, env: &mut Env) {
        // Clockwise everywhere, like a clock.
        env.direction = LayoutDirection::LeftToRight;
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let d = self.diameter.unwrap_or(cx.env().size.icon_size() * 1.15);
        cx.set_baseline(Some(d * 0.82));
        c.clamp(Size::square(d))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let color = env.foreground.unwrap_or(env.theme.colors.secondary_label);
        cx.scene.push_opacity(dim(&env));
        paint_turning(cx, r, color);
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(access_progress(cx, &self.label, None, None))
    }
}

/// Eight spokes that stay in place while the light goes round. Without motion they slowly
/// breathe instead.
fn paint_turning<S: 'static>(cx: &mut PaintCx<S>, r: Rect, color: Color) {
    let (turn, strength) = match phase(cx, r, 1.0) {
        Some(t) => (t, 1.0),
        None => (0.0, breath(cx, r)),
    };
    paint_spokes(cx, r, color, |at| {
        let age = (turn - at).rem_euclid(1.0);
        // Bright as the light arrives, then fading. The quick rise avoids a hard switch.
        let light = if age > 0.94 { (age - 0.94) / 0.06 } else { 1.0 - age / 0.94 };
        (0.2 + 0.8 * light * light) * strength
    });
}
/// `light` returns the opacity of the spoke at a part of the way round.
fn paint_spokes<S: 'static>(cx: &mut PaintCx<S>, r: Rect, color: Color, light: impl Fn(f32) -> f32) {
    let d = r.w.min(r.h);
    let w = d * 0.115;
    for i in 0..8 {
        let at = i as f32 / 8.0;
        let (sin, cos) = (at * TAU - FRAC_PI_2).sin_cos();
        let (near, far) = (d * 0.25, (d - w) / 2.0);
        let from = r.center() + pt(cos * near, sin * near);
        let to = r.center() + pt(cos * far, sin * far);
        cx.scene.line(from, to, w, color.fade(light(at)));
    }
}
/// A spinner that appears spoke by spoke while the user pulls content down, and turns once
/// there is something to wait for, when `pulled` is `None`.
pub(super) fn paint_pulled<S: 'static>(cx: &mut PaintCx<S>, r: Rect, pulled: Option<f32>) {
    let color = cx.theme().colors.secondary_label;
    match pulled {
        None => paint_turning(cx, r, color),
        Some(k) => paint_spokes(cx, r, color, |at| (k * 8.0 - at * 8.0).clamp(0.0, 1.0)),
    }
}

// ---- ring --------------------------------------------------------------------

/// A circle that fills up. Create one with [`progress_ring`].
#[must_use]
pub struct ProgressRing {
    fraction: f32,
    diameter: Option<f32>,
    width: Option<f32>,
    colors: Vec<Color>,
    percent: bool,
    label: String,
}
/// Shows how much of a task is done, from 0 to 1, in little space.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// progress_ring(0.4).size(64.0).show_percent().label("Download")
/// # }
/// ```
pub fn progress_ring(fraction: f32) -> ProgressRing {
    ProgressRing {
        fraction: unit(fraction),
        diameter: None,
        width: None,
        colors: Vec::new(),
        percent: false,
        label: String::new(),
    }
}
impl ProgressRing {
    /// Diameter. The default follows the control size.
    pub fn size(mut self, d: f32) -> Self {
        self.diameter = Some(d.max(0.0));
        self
    }
    /// Thickness of the line. The default is an eighth of the diameter.
    pub fn line_width(mut self, w: f32) -> Self {
        self.width = Some(w.max(0.0));
        self
    }
    /// A gradient around the circle instead of the tint. Up to eight colours.
    pub fn colors(mut self, c: impl Into<Vec<Color>>) -> Self {
        self.colors = c.into();
        self
    }
    /// Shows the percentage in the middle. Needs a diameter of 40 or more to be
    /// readable.
    pub fn show_percent(mut self) -> Self {
        self.percent = true;
        self
    }
    /// What screen readers call it.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
}
impl_view!(ProgressRing);
impl<S: 'static> Widget<S> for ProgressRing {
    type State = Animated<f32>;
    fn env(&self, env: &mut Env) {
        // Clockwise everywhere, like a clock.
        env.direction = LayoutDirection::LeftToRight;
    }
    fn layout(&mut self, _: &mut Animated<f32>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let d = self.diameter.unwrap_or(cx.env().size.height() * 0.8);
        c.clamp(Size::square(d))
    }
    fn paint(&mut self, st: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let d = r.w.min(r.h);
        let w = self.width.unwrap_or(d / 8.0).min(d / 2.0);
        let radius = (d - w) / 2.0;
        let f = cx.animate(st, self.fraction, Spring::SMOOTH).clamp(0.0, 1.0);
        cx.scene.push_opacity(dim(&env));
        paint_arc_track(cx, r.center(), radius, w, 0.0, TAU);
        if f > 0.001 {
            let tint = [env.tint_bar()];
            let colors = if self.colors.is_empty() { &tint[..] } else { &self.colors };
            let paint = along_arc(colors, -FRAC_PI_2, TAU, w / radius.max(0.1) * 0.6);
            cx.scene.arc(r.center(), radius, w, -FRAC_PI_2, TAU * f, paint);
            if let Some(last) = colors.last().filter(|_| f > 0.9 && colors.len() > 1) {
                // Once the circle closes, its end must lie on top of its beginning.
                let cap = w / radius.max(0.1) * 0.6;
                cx.scene.arc(r.center(), radius, w, TAU * f - FRAC_PI_2 - cap, cap, *last);
            }
        }
        if self.percent {
            let inner = d - w * 2.0;
            let mut font = TextStyle::new(inner * 0.32, 620.0).tabular();
            // As large as the longest one allows, so that the size stays the same all the way.
            let widest = cx.text(&percent(1.0), &font, TextOptions::default()).size().w;
            font.size *= (inner * 0.76 / widest.max(1.0)).min(1.0);
            let l = cx.text(&percent(self.fraction), &font, TextOptions::default());
            let s = l.size();
            cx.scene.text(&l, r.center() - pt(s.w / 2.0, s.h / 2.0), env.label());
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &Animated<f32>, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(access_progress(cx, &self.label, Some(self.fraction), None))
    }
}

// ---- goal rings --------------------------------------------------------------

/// One ring of [`goal_rings`].
#[derive(Clone, Debug)]
pub struct Goal {
    label: String,
    fraction: f32,
    color: Color,
}
/// A ring for [`goal_rings`]. `fraction` may go beyond 1, which shows as a second lap.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App, cx: &ViewCx) -> Goal {
/// # let steps = 7_214;
/// goal("Steps", steps as f32 / 10_000.0, cx.theme.colors.green)
/// # }
/// ```
pub fn goal(label: impl Into<String>, fraction: f32, color: Color) -> Goal {
    // Many laps look like two.
    let f = if fraction.is_nan() { 0.0 } else { fraction.clamp(0.0, 1.0e4) };
    Goal { label: label.into(), fraction: f, color }
}
/// Several goals as rings inside each other. Create one with [`goal_rings`].
#[must_use]
pub struct GoalRings {
    goals: Vec<Goal>,
    diameter: f32,
}
/// Shows how close several goals are, the first one on the outside.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App, cx: &ViewCx) -> impl View<App> {
/// # let colors = &cx.theme.colors;
/// goal_rings([goal("Tasks", 0.7, colors.pink), goal("Guests", 1.2, colors.green)]).size(120.0)
/// # }
/// ```
pub fn goal_rings(goals: impl IntoIterator<Item = Goal>) -> GoalRings {
    GoalRings { goals: goals.into_iter().collect(), diameter: 110.0 }
}
impl GoalRings {
    /// Diameter of the outermost ring. The default is 110.
    pub fn size(mut self, d: f32) -> Self {
        self.diameter = d.max(0.0);
        self
    }
}
impl_view!(GoalRings);
impl<S: 'static> Widget<S> for GoalRings {
    type State = Vec<Animated<f32>>;
    fn env(&self, env: &mut Env) {
        // Clockwise everywhere, like a clock.
        env.direction = LayoutDirection::LeftToRight;
    }
    fn layout(&mut self, st: &mut Vec<Animated<f32>>, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        st.resize_with(self.goals.len(), Animated::default);
        c.clamp(Size::square(self.diameter))
    }
    fn paint(&mut self, st: &mut Vec<Animated<f32>>, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let (c, d) = (r.center(), r.w.min(r.h));
        // Thinner with many rings, so that a hole remains in the middle.
        let step = (d * 0.13).min(d * 0.42 / self.goals.len().max(1) as f32);
        let w = step * 0.88;
        cx.scene.push_opacity(dim(&env));
        for (i, (g, a)) in self.goals.iter().zip(st).enumerate() {
            let radius = d / 2.0 - w / 2.0 - step * i as f32;
            let f = cx.animate(a, g.fraction, Spring::new(0.6, 0.95)).max(0.0);
            let (dark, light) = (g.color.darken(0.08), g.color.lighten(0.22));
            cx.scene.arc(c, radius, w, 0.0, TAU, g.color.alpha(if env.theme.is_dark() { 0.22 } else { 0.18 }));
            let cap = w / radius.max(0.1) * 0.6;
            if f <= 0.001 {
                continue;
            }
            if f <= 1.0 {
                let paint = along_arc(&[dark, light], -FRAC_PI_2, TAU * f, cap);
                cx.scene.arc(c, radius, w, -FRAC_PI_2, TAU * f, paint);
            }
            if f > 0.93 {
                // The head casts a shadow on the lap below it.
                let head = -FRAC_PI_2 + TAU * f.fract() + if f <= 1.0 && f.fract() == 0.0 { TAU } else { 0.0 };
                if f > 1.0 {
                    let around = GradientKind::Conic { center: pt(0.5, 0.5), start: head };
                    let stops = vec![(0.0, dark.mix(light, 0.3)), (1.0, light)];
                    cx.scene.arc(c, radius, w, 0.0, TAU, Gradient { kind: around, stops });
                }
                let k = ((f - 0.93) / 0.07).min(1.0);
                let shade = [Color::black(0.2 * k), Color::black(0.0)];
                cx.scene.arc(c, radius, w, head, cap * 1.6, along_arc(&shade, head, cap * 2.4, cap));
                cx.scene.arc(c, radius, w, head - cap * 1.2, cap * 1.2, light);
            }
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &Vec<Animated<f32>>, cx: &AccessCx) -> Option<accesskit::Node> {
        let all: Vec<_> = self.goals.iter().map(|g| format!("{} {}", g.label, percent(g.fraction))).collect();
        let mut n = cx.node(accesskit::Role::Meter, "");
        n.set_value(all.join(", "));
        Some(n)
    }
}

// ---- gauge -------------------------------------------------------------------

/// Shows a value on a scale. Create one with [`gauge`].
#[must_use]
pub struct Gauge {
    value: f32,
    lo: f32,
    hi: f32,
    linear: bool,
    limits: bool,
    colors: Vec<Color>,
    label: String,
    format: Option<Rc<dyn Fn(f32) -> String>>,
    diameter: f32,
}
/// A value within a range, such as a temperature or a budget. Drawn as an arc unless
/// [`linear`](Gauge::linear).
///
/// ```
/// # use liquid_rust::*;
/// # struct App { spent: f32 }
/// # fn view(app: &App) -> impl View<App> {
/// gauge(0.0..=500.0, app.spent).label("Budget").format(|v| format!("${v:.0}"))
/// # }
/// ```
pub fn gauge(range: RangeInclusive<f32>, value: f32) -> Gauge {
    let ok = |v: f32| if v.is_finite() { v } else { 0.0 };
    let (a, b) = (ok(*range.start()), ok(*range.end()));
    let (lo, hi) = (a.min(b), a.max(b));
    let value = if value.is_nan() { lo } else { value };
    Gauge {
        value,
        lo,
        hi,
        linear: false,
        limits: false,
        colors: Vec::new(),
        label: String::new(),
        format: None,
        diameter: 116.0,
    }
}
impl Gauge {
    /// Draws a bar that takes the available width.
    pub fn linear(mut self) -> Self {
        self.linear = true;
        self
    }
    /// A gradient along the whole scale instead of the tint, for example from green to
    /// red. Up to eight colours.
    pub fn colors(mut self, c: impl Into<Vec<Color>>) -> Self {
        self.colors = c.into();
        self
    }
    /// What is measured. Shown and read out.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// How numbers are written, for units and decimals.
    pub fn format(mut self, f: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Some(Rc::new(f));
        self
    }
    /// Writes the ends of the range next to the scale.
    pub fn show_limits(mut self) -> Self {
        self.limits = true;
        self
    }
    /// Diameter of the arc. The default is 116.
    pub fn size(mut self, d: f32) -> Self {
        self.diameter = d.max(0.0);
        self
    }
    fn fraction(&self) -> f32 {
        if self.hi > self.lo { unit((self.value - self.lo) / (self.hi - self.lo)) } else { 0.0 }
    }
    fn number(&self, v: f32) -> String {
        match &self.format {
            Some(f) => f(v),
            None => Locale::shared().number(v as f64, (self.hi - self.lo < 10.0) as usize),
        }
    }
    /// Height of the arc in diameters. The gap at the bottom needs no space of its own.
    fn arc_height(&self) -> f32 {
        if self.limits { 1.0 } else { 0.88 }
    }
    fn small(env: &Env) -> TextStyle {
        env.theme.typography.caption.clone().size(env.size.font_size() * 0.82).tabular()
    }
}
impl_view!(Gauge);
const ARC_START: f32 = 0.75 * PI;
const ARC_SWEEP: f32 = 1.5 * PI;
impl<S: 'static> Widget<S> for Gauge {
    type State = Animated<f32>;
    fn layout(&mut self, _: &mut Animated<f32>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        if !self.linear {
            return c.clamp(size(self.diameter, (self.diameter * self.arc_height()).round()));
        }
        let top = title_height(cx, true);
        let small = Gauge::small(cx.env());
        let bottom = if self.limits { cx.text("0", &small, TextOptions::default()).size().h.ceil() + 4.0 } else { 0.0 };
        c.clamp(size(c.biggest_or(size(200.0, 0.0)).w, top + bar_height(cx.env()) + 2.0 + bottom))
    }
    fn paint(&mut self, st: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let f = cx.animate(st, self.fraction(), Spring::SMOOTH).clamp(0.0, 1.0);
        cx.scene.push_opacity(dim(&env));
        if self.linear {
            self.paint_linear(cx, &env, f)
        } else {
            self.paint_arc(cx, &env, f)
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &Animated<f32>, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Meter, self.label.clone());
        n.set_value(self.number(self.value));
        n.set_numeric_value(self.value as f64);
        n.set_min_numeric_value(self.lo as f64);
        n.set_max_numeric_value(self.hi as f64);
        Some(n)
    }
}
impl Gauge {
    fn paint_linear<S: 'static>(&self, cx: &mut PaintCx<S>, env: &Env, f: f32) {
        let r = cx.bounds();
        paint_title(cx, r, &self.label, Some(&self.number(self.value)));
        let (bold, _) = title_styles(env);
        let y = r.y + cx.text("0", &bold, TextOptions::default()).size().h.ceil() + 6.0;
        let track = rect(r.x, y, r.w, bar_height(env) + 2.0);
        paint_track(cx, track);
        paint_fill(cx, track, f, &self.colors);
        if self.limits {
            let small = Gauge::small(env);
            let lo = cx.text(&self.number(self.lo), &small, TextOptions::default());
            let hi = cx.text(&self.number(self.hi), &small, TextOptions::default());
            let (y, c) = (track.bottom() + 4.0, Emphasis::Secondary.color(env));
            cx.scene.text(&lo, pt(r.x, y), c);
            cx.scene.text(&hi, pt(r.right() - hi.size().w, y), c);
        }
    }
    fn paint_arc<S: 'static>(&self, cx: &mut PaintCx<S>, env: &Env, f: f32) {
        let b = cx.bounds();
        let d = b.w.min(b.h / self.arc_height());
        let w = d * 0.085;
        let c = pt(b.center().x, b.y + d / 2.0);
        let radius = (d - w) / 2.0;
        paint_arc_track(cx, c, radius, w, ARC_START, ARC_SWEEP);
        let tint = [env.tint_bar()];
        let colors = if self.colors.is_empty() { &tint[..] } else { &self.colors };
        cx.scene.arc(c, radius, w, ARC_START, ARC_SWEEP * f, along_arc(colors, ARC_START, ARC_SWEEP, 0.3));
        // A marker, because the end of a gradient is hard to see.
        let (sin, cos) = (ARC_START + ARC_SWEEP * f).sin_cos();
        let knob = Rect::from_center_size(c + pt(cos, sin) * radius, Size::square(w * 0.62));
        cx.scene.fill(knob, Corners::CAPSULE, Color::WHITE);

        let inner = d - w * 2.0 - 8.0;
        let labelled = !self.label.is_empty();
        let mut font = TextStyle::new(d * 0.21, 640.0).tracking(-0.3).tabular();
        let value = self.number(self.value);
        let wide = cx.text(&value, &font, TextOptions::default()).size().w;
        // Long numbers get smaller instead of touching the arc.
        font.size *= (inner * 0.8 / wide.max(1.0)).min(1.0);
        let v = cx.text(&value, &font, TextOptions::default());
        let y = c.y - v.size().h / 2.0 - if labelled { d * 0.035 } else { 0.0 };
        cx.scene.text(&v, pt(c.x - v.size().w / 2.0, y), env.label());
        let small = TextStyle::new((d * 0.095).clamp(9.0, 15.0), 500.0).tabular();
        if labelled {
            let l = cx.text(&self.label, &small, TextOptions::single_line(inner * 0.76));
            cx.scene.text(&l, pt(c.x - l.size().w / 2.0, y + v.size().h - d * 0.01), Emphasis::Secondary.color(env));
        }
        if self.limits {
            let small = small.size((d * 0.08).clamp(8.0, 13.0));
            for (v, side) in [(self.lo, -1.0), (self.hi, 1.0)] {
                let l = cx.text(&self.number(v), &small, TextOptions::default());
                // Centred below the round ends of the arc.
                let end = c + pt(side, 1.0) * (radius * std::f32::consts::FRAC_1_SQRT_2);
                let (x, y) = (end.x - l.size().w / 2.0, end.y + w * 0.75);
                cx.scene.text(&l, pt(x, y), Emphasis::Secondary.color(env));
            }
        }
    }
}
