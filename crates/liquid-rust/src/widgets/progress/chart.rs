//! Small charts of one series, for dashboards and summaries.

use std::rc::Rc;

use super::{dim, unit};
use crate::{
    AccessCx, Animated, Color, Constraints, Corners, Env, Event, EventCx, LayoutCx, NamedKey, PaintCx, Point, Rect,
    Size, Spring, TextOptions, TextStyle, Widget, impl_view, pt, rect, size,
};

/// The smallest and largest finite value, and zero if asked for.
fn extent(values: impl Iterator<Item = f32>, zero: bool) -> (f32, f32) {
    let start = if zero { (0.0, 0.0) } else { (f32::INFINITY, f32::NEG_INFINITY) };
    let (lo, hi) = values.filter(|v| v.is_finite()).fold(start, |(lo, hi), v| (lo.min(v), hi.max(v)));
    if lo > hi { (0.0, 0.0) } else { (lo, hi) }
}
/// Draws a line through values from left to right. NaN leaves a gap.
fn polyline<S: 'static>(cx: &mut PaintCx<S>, values: &[f32], width: f32, c: Color, at: impl Fn(usize, f32) -> Point) {
    // More points than pixels cannot be seen. Keeping the extremes of every group
    // preserves the outline.
    let area = (at(values.len().saturating_sub(1), 0.0).x - at(0, 0.0).x).max(1.0);
    let group = (values.len() as f32 / area).ceil().max(1.0) as usize;
    let mut last = None;
    for (g, part) in values.chunks(group).enumerate() {
        let (lo, hi) = extent(part.iter().copied(), false);
        let ends = if group == 1 { [part[0], part[0]] } else { [lo, hi] };
        for v in &ends[..if group == 1 { 1 } else { 2 }] {
            let p = v.is_finite().then(|| at(g * group, *v));
            if let (Some(a), Some(b)) = (last, p) {
                cx.scene.line(a, b, width, c);
            }
            last = p;
        }
    }
}

/// A line without axes. Create one with [`sparkline`].
pub struct Sparkline {
    values: Vec<f32>,
    label: String,
}
/// Shows a trend in the space of a word, for use next to text. The last value has a dot.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// row((text("Visitors"), spacer(), sparkline([3.0, 5.0, 4.0, 8.0])))
/// # }
/// ```
pub fn sparkline(values: impl Into<Vec<f32>>) -> Sparkline {
    Sparkline { values: values.into(), label: String::new() }
}
impl Sparkline {
    /// Describes the trend to screen readers. Leave it out if text next to it does.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
}
impl_view!(Sparkline);
impl<S: 'static> Widget<S> for Sparkline {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(size(84.0, cx.env().size.height() * 0.8))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds().expand(-3.5);
        let (lo, hi) = extent(self.values.iter().copied(), false);
        let last = self.values.len().saturating_sub(1);
        let at = |i: usize, v: f32| {
            // A flat line belongs in the middle.
            let t = if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
            pt(r.x + i as f32 / last.max(1) as f32 * r.w, r.bottom() - t * r.h)
        };
        cx.scene.push_opacity(dim(&env));
        polyline(cx, &self.values, 2.0, env.tint, at);
        if let Some(v) = self.values.last().filter(|v| v.is_finite()) {
            let dot = Rect::from_center_size(at(last, *v), Size::square(6.0));
            cx.scene.fill(dot, Corners::CAPSULE, env.tint);
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        (!self.label.is_empty()).then(|| cx.node(accesskit::Role::Image, self.label.clone()))
    }
}

/// Values with names along an axis. Create one with [`bar_chart`] or [`line_chart`].
pub struct Chart {
    names: Vec<String>,
    values: Vec<f32>,
    line: bool,
    label: String,
    format: Option<Rc<dyn Fn(f32) -> String>>,
}
/// Compares amounts. Takes the available width and is 160 high unless told otherwise.
/// Pointing at a bar, or the arrow keys, show its value.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// bar_chart([("Mon", 3.0), ("Tue", 5.0), ("Wed", 2.0)]).label("Tasks done")
/// # }
/// ```
pub fn bar_chart<T: Into<String>>(points: impl IntoIterator<Item = (T, f32)>) -> Chart {
    let (names, values) = points.into_iter().map(|(n, v)| (n.into(), v)).unzip();
    Chart { names, values, line: false, label: String::new(), format: None }
}
/// Shows how one value changes, usually over time. NaN leaves a gap.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// line_chart([("Jan", 2.5), ("Feb", 4.0), ("Mar", 9.5)]).label("Temperature").format(|v| format!("{v} °C"))
/// # }
/// ```
pub fn line_chart<T: Into<String>>(points: impl IntoIterator<Item = (T, f32)>) -> Chart {
    Chart { line: true, ..bar_chart(points) }
}
impl Chart {
    /// What screen readers call the chart.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// How values are written, for units and decimals.
    pub fn format(mut self, f: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Some(Rc::new(f));
        self
    }
    fn number(&self, v: f32) -> String {
        match &self.format {
            Some(f) => f(v),
            None if v.fract().abs() < 0.005 => format!("{v:.0}"),
            None => format!("{v:.1}"),
        }
    }
    /// Ends of the value axis and the distance between grid lines.
    fn scale(&self) -> (f32, f32, f32) {
        let (lo, hi) = extent(self.values.iter().copied(), true);
        let range = if hi > lo { hi - lo } else { 1.0 };
        let rough = range / 3.0;
        let ten = 10f32.powf(rough.log10().floor());
        let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|k| k * ten).find(|s| *s >= rough).unwrap_or(range);
        ((lo / step).floor() * step, ((hi / step).ceil() * step).max(step), step)
    }
}
impl_view!(Chart);

#[doc(hidden)]
#[derive(Default)]
pub struct ChartState {
    /// The point whose value is shown.
    active: Option<usize>,
    /// Chosen with the keyboard, so it stays when the pointer is elsewhere.
    by_key: bool,
    shown: Animated<f32>,
    /// The part of the widget in which values are drawn, relative to it.
    plot: Rect,
}
fn axis_font(env: &Env) -> TextStyle {
    env.theme.type_.caption.clone().size(env.size.font_size() * 0.8).weight(450.0).tabular()
}
impl Chart {
    fn slot(&self, plot: Rect) -> f32 {
        plot.w / self.values.len().max(1) as f32
    }
    fn x(&self, plot: Rect, i: usize) -> f32 {
        plot.x + (i as f32 + 0.5) * self.slot(plot)
    }
    fn bar_width(&self, plot: Rect) -> f32 {
        let slot = self.slot(plot);
        (slot - 2.0).min((slot * 0.62).min(26.0)).max(0.5)
    }
    fn select<S: 'static>(&self, st: &mut ChartState, cx: &mut EventCx<S>, by: i32) {
        let Some(last) = self.values.len().checked_sub(1) else { return };
        let next = match st.active {
            Some(i) => i.saturating_add_signed(by as isize).min(last),
            None if by < 0 => last,
            None => 0,
        };
        (st.active, st.by_key) = (Some(next), true);
        cx.request_frame();
    }

    fn paint_readout<S: 'static>(&self, cx: &mut PaintCx<S>, env: &Env, plot: Rect, i: usize, top: f32) {
        let k = &env.theme.colors;
        let v = self.values[i];
        let bold = env.theme.type_.body.clone().size(env.size.font_size()).weight(620.0).tabular();
        let value = if v.is_finite() { self.number(v) } else { "–".into() };
        let value = cx.text(&value, &bold, TextOptions::default());
        let name = cx.text(&self.names[i], &axis_font(env), TextOptions::single_line(140.0));
        let (a, b) = (value.size(), name.size());
        let s = size(a.w.max(b.w).ceil() + 20.0, a.h + b.h + 10.0);
        let own = cx.bounds();
        // Above the point, or next to it if that does not fit. Never outside the chart.
        let (at, y) = (self.x(plot, i), top - s.h - 8.0);
        let x = if y >= own.y {
            at - s.w / 2.0
        } else {
            let away = if self.line { 10.0 } else { self.bar_width(plot) / 2.0 + 6.0 };
            if at + away + s.w <= plot.right() { at + away } else { at - away - s.w }
        };
        let r = rect(x.min(own.right() - s.w).max(own.x), y.max(own.y), s.w, s.h);
        cx.scene.shadow(r, 9.0, 8.0, pt(0.0, 3.0), Color::black(0.16), false);
        cx.scene.fill(r, 9.0, k.raised);
        cx.scene.stroke(r, 9.0, 1.0 / cx.scale_factor(), k.separator);
        cx.scene.text(&value, pt(r.center().x - a.w / 2.0, r.y + 4.5), k.label);
        cx.scene.text(&name, pt(r.center().x - b.w / 2.0, r.y + 4.5 + a.h), k.secondary_label);
    }
}
impl<S: 'static> Widget<S> for Chart {
    type State = ChartState;
    fn layout(&mut self, st: &mut ChartState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let s = c.clamp(size(c.biggest_or(size(260.0, 0.0)).w, 160.0));
        let font = axis_font(cx.env());
        let (lo, hi, _) = self.scale();
        let mut axis = 0f32;
        for v in [lo, hi] {
            axis = axis.max(cx.text(&self.number(v), &font, TextOptions::default()).size().w.ceil() + 8.0);
        }
        let line = cx.text("0", &font, TextOptions::default()).size().h.ceil();
        let top = line / 2.0;
        st.plot = rect(0.0, top, (s.w - axis).max(0.0), (s.h - top - line - 6.0).max(0.0));
        st.active = st.active.filter(|i| *i < self.values.len());
        s
    }
    fn paint(&mut self, st: &mut ChartState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (own, k) = (cx.bounds(), &env.theme.colors);
        let plot = st.plot.translate(own.origin());
        let font = axis_font(&env);
        let (lo, hi, step) = self.scale();
        let y = |v: f32| plot.bottom() - (v - lo) / (hi - lo) * plot.h;
        cx.scene.push_opacity(dim(&env));

        let px = 1.0 / cx.scale_factor();
        for i in 0..=((hi - lo) / step).round().min(8.0) as usize {
            let v = lo + step * i as f32;
            let at = (y(v) / px).round() * px;
            let strong = v.abs() < step * 0.01;
            cx.scene.fill(rect(plot.x, at, plot.w, px), 0.0, k.separator.fade(if strong { 2.0 } else { 1.0 }));
            let l = cx.text(&self.number(v), &font, TextOptions::default());
            cx.scene.text(&l, pt(own.right() - l.size().w, at - l.size().h / 2.0), k.tertiary_label);
        }

        let hovered = st.active.filter(|_| st.by_key && cx.is_focused() || cx.is_hovered());
        let shown = cx.animate(&mut st.shown, hovered.is_some() as u8 as f32, Spring::QUICK);
        let slot = self.slot(plot);
        let mut top = plot.y;
        if self.line {
            polyline(cx, &self.values, 2.0, env.tint, |i, v| pt(self.x(plot, i), y(v)));
            // One value on its own is not a line.
            let single = self.values.iter().filter(|v| v.is_finite()).count() == 1;
            for (i, v) in self.values.iter().enumerate().filter(|(_, v)| single && v.is_finite()) {
                let dot = Rect::from_center_size(pt(self.x(plot, i), y(*v)), Size::square(8.0));
                cx.scene.fill(dot, Corners::CAPSULE, env.tint);
            }
            if let Some(i) = hovered {
                let x = self.x(plot, i);
                cx.scene.fill(rect(x - px / 2.0, plot.y, px, plot.h), 0.0, k.tertiary_label.fade(shown));
                if self.values[i].is_finite() {
                    top = y(self.values[i]) - 4.0;
                    let dot = Rect::from_center_size(pt(x, y(self.values[i])), Size::square(9.0));
                    cx.scene.fill(dot.expand(2.0), Corners::CAPSULE, k.surface);
                    cx.scene.fill(dot, Corners::CAPSULE, env.tint);
                }
            }
        } else {
            let w = self.bar_width(plot);
            for (i, v) in self.values.iter().enumerate().filter(|(_, v)| v.is_finite()) {
                let (a, b) = (y(*v).min(y(0.0)), y(*v).max(y(0.0)));
                let r = rect(self.x(plot, i) - w / 2.0, a, w, b - a);
                // Round only where the value ends.
                let round = 4f32.min(w / 2.0).min(r.h);
                let radii = if *v >= 0.0 { Corners::top(round) } else { Corners::bottom(round) };
                let others = if hovered.is_some_and(|h| h != i) { 1.0 - 0.55 * shown } else { 1.0 };
                cx.scene.fill(r, radii, env.tint.fade(others));
                if hovered == Some(i) {
                    top = a;
                }
            }
        }

        // Leave out names that would run into each other.
        let some = self.names.iter().take(32).chain(self.names.iter().rev().take(32));
        let widest = some.map(|n| n.chars().count()).max().unwrap_or(0) as f32;
        let every = unit_steps((widest * font.size * 0.58 + 8.0) / slot.max(0.01));
        for (i, n) in self.names.iter().enumerate().step_by(every) {
            let room = slot * every as f32 - 2.0;
            let l = cx.text(n, &font, TextOptions::single_line(room.max(1.0)));
            let x = (self.x(plot, i) - l.size().w / 2.0).max(own.x);
            cx.scene.text(&l, pt(x, plot.bottom() + 5.0), if hovered == Some(i) { k.label } else { k.secondary_label });
        }
        if let Some(i) = hovered {
            cx.scene.push_opacity(unit(shown));
            self.paint_readout(cx, &env, plot, i, top);
            cx.scene.pop_opacity();
        }
        cx.scene.pop_opacity();
        cx.focus_ring(own.expand(2.0), 10.0);
    }
    fn event(&mut self, st: &mut ChartState, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerMove(p) | Event::PointerDown(p) => {
                let plot = st.plot.translate(cx.bounds().origin());
                let i = ((p.pos.x - plot.x) / self.slot(plot).max(0.01)).floor().max(0.0) as usize;
                let at = (i < self.values.len()).then_some(i);
                if st.active != at || st.by_key {
                    (st.active, st.by_key) = (at, false);
                    cx.request_frame();
                }
            }
            Event::KeyDown(k) => {
                match k.key {
                    crate::Key::Named(NamedKey::ArrowLeft) => self.select(st, cx, -1),
                    crate::Key::Named(NamedKey::ArrowRight) => self.select(st, cx, 1),
                    _ => return,
                }
                cx.stop();
            }
            Event::Increment => self.select(st, cx, 1),
            Event::Decrement => self.select(st, cx, -1),
            _ => {}
        }
    }
    fn access(&self, st: &ChartState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::GraphicsObject, self.label.clone());
        let say = |i: usize| format!("{} {}", self.names[i], self.number(self.values[i]));
        n.set_value(match st.active.filter(|i| st.by_key && *i < self.values.len()) {
            Some(i) => say(i),
            // Long series are explored with the arrow keys instead.
            None => (0..self.values.len().min(31)).map(say).collect::<Vec<_>>().join(", "),
        });
        n.add_action(accesskit::Action::Increment);
        n.add_action(accesskit::Action::Decrement);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        !self.values.is_empty()
    }
}
/// Rounds up to a whole number of at least 1.
fn unit_steps(v: f32) -> usize {
    if v.is_finite() { v.ceil().max(1.0) as usize } else { 1 }
}
