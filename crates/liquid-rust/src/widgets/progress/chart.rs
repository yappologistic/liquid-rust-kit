//! Charts for dashboards and summaries.

use std::rc::Rc;
use std::sync::Arc;

use super::{dim, unit};
use crate::words::tr;
use crate::{
    AccessCx, Animated, Color, Constraints, Corners, Env, Event, EventCx, Gradient, LayoutCx, NamedKey, PaintCx, Point,
    Rect, Size, Spring, TextLayout, TextOptions, TextStyle, Widget, impl_view, pt, rect, size,
};

/// The smallest and largest finite value, and zero if asked for.
fn extent(values: impl Iterator<Item = f32>, zero: bool) -> (f32, f32) {
    let start = if zero { (0.0, 0.0) } else { (f32::INFINITY, f32::NEG_INFINITY) };
    let (lo, hi) = values.filter(|v| v.is_finite()).fold(start, |(lo, hi), v| (lo.min(v), hi.max(v)));
    if lo > hi { (0.0, 0.0) } else { (lo, hi) }
}
/// Draws a line through points from left to right. NaN leaves a gap.
fn polyline<S: 'static>(cx: &mut PaintCx<S>, points: &[Point], width: f32, c: Color) {
    let (Some(first), Some(end)) = (points.first(), points.last()) else { return };
    // More points than pixels cannot be seen. Keeping the extremes of every group
    // preserves the outline.
    let group = (points.len() as f32 / (end.x - first.x).max(1.0)).ceil().max(1.0) as usize;
    let mut last = None;
    for part in points.chunks(group) {
        let (lo, hi) = extent(part.iter().map(|p| p.y), false);
        let ends = if group == 1 { [part[0].y, part[0].y] } else { [lo, hi] };
        for y in &ends[..group.min(2)] {
            let p = y.is_finite().then(|| pt(part[0].x, *y));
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
        let at = |(i, v): (usize, &f32)| {
            // A flat line belongs in the middle.
            let t = if hi > lo { (v - lo) / (hi - lo) } else { v * 0.0 + 0.5 };
            pt(r.x + i as f32 / last.max(1) as f32 * r.w, r.bottom() - t * r.h)
        };
        let points: Vec<_> = self.values.iter().enumerate().map(at).collect();
        cx.scene.push_opacity(dim(&env));
        polyline(cx, &points, 2.0, env.tint);
        if let Some(p) = points.last().filter(|p| p.y.is_finite()) {
            let dot = Rect::from_center_size(*p, Size::square(6.0));
            cx.scene.fill(dot, Corners::CAPSULE, env.tint);
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        (!self.label.is_empty()).then(|| cx.node(accesskit::Role::Image, self.label.clone()))
    }
}

/// What a [`bar_chart`] or [`line_chart`] shows at one place along its axis: a number, or
/// one for each series as an array or a `Vec`. NaN stands for a missing value.
pub trait ChartValues {
    #[doc(hidden)]
    fn add_to(self, values: &mut Vec<f32>);
}
impl ChartValues for f32 {
    fn add_to(self, values: &mut Vec<f32>) {
        values.push(self);
    }
}
impl<const N: usize> ChartValues for [f32; N] {
    fn add_to(self, values: &mut Vec<f32>) {
        values.extend(self);
    }
}
impl ChartValues for Vec<f32> {
    fn add_to(self, values: &mut Vec<f32>) {
        values.extend(self);
    }
}

type Format = Rc<dyn Fn(f32) -> String>;

/// Values with names along an axis. Create one with [`bar_chart`] or [`line_chart`].
pub struct Chart {
    names: Vec<String>,
    /// All series of the first name, then of the next one.
    values: Vec<f32>,
    /// Number of series, at least 1.
    width: usize,
    series: Vec<String>,
    colors: Vec<Color>,
    line: bool,
    stacked: bool,
    area: bool,
    label: String,
    format: Option<Format>,
    axis: Axis,
    legend: Legend,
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
///
/// With several numbers for each name, there are as many bars next to each other, or on
/// top of each other if they are [`stacked`](Chart::stacked):
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// bar_chart([("Mon", [3.0, 1.0]), ("Tue", [5.0, 2.0])]).series(["Done", "Added"]).label("Tasks")
/// # }
/// ```
pub fn bar_chart<T: Into<String>, V: ChartValues>(points: impl IntoIterator<Item = (T, V)>) -> Chart {
    let (mut names, mut values, mut ends) = (Vec::new(), Vec::new(), vec![0]);
    for (name, v) in points {
        names.push(name.into());
        v.add_to(&mut values);
        ends.push(values.len());
    }
    let width = ends.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(1).max(1);
    if values.len() != names.len() * width {
        // Rows of different lengths.
        let row = |w: &[usize]| values[w[0]..w[1]].iter().copied().chain(std::iter::repeat(f32::NAN)).take(width);
        values = ends.windows(2).flat_map(row).collect();
    }
    Chart {
        names,
        values,
        width,
        series: Vec::new(),
        colors: Vec::new(),
        line: false,
        stacked: false,
        area: false,
        label: String::new(),
        format: None,
        axis: Axis::default(),
        legend: Legend::default(),
    }
}
/// Shows how values change, usually over time. NaN leaves a gap.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// line_chart([("Jan", 2.5), ("Feb", 4.0), ("Mar", 9.5)]).label("Temperature").format(|v| format!("{v} °C"))
/// # }
/// ```
///
/// Several numbers for each name make as many lines, as in a [`bar_chart`]. The axis starts
/// at zero, unless that would press lines without an [`area`](Chart::area) flat.
pub fn line_chart<T: Into<String>, V: ChartValues>(points: impl IntoIterator<Item = (T, V)>) -> Chart {
    Chart { line: true, ..bar_chart(points) }
}
impl Chart {
    /// What screen readers call the chart.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// Names the series, in the order of the numbers. With two or more, a legend below the
    /// chart shows them.
    pub fn series<T: Into<String>>(mut self, names: impl IntoIterator<Item = T>) -> Self {
        self.series = names.into_iter().map(Into::into).collect();
        self
    }
    /// A colour for each series. The default is the tint, and then up to five others that
    /// can be told apart, also by people who are colour-blind.
    pub fn colors(mut self, c: impl Into<Vec<Color>>) -> Self {
        self.colors = c.into();
        self
    }
    /// Puts the series on top of each other, which shows their sum as well. Negative values
    /// go below the axis. The space between stacked lines is filled.
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }
    /// Fills the space between lines and zero. Bars stay as they are.
    pub fn area(mut self) -> Self {
        self.area = true;
        self
    }
    /// How values are written, for units and decimals.
    pub fn format(mut self, f: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Some(Rc::new(f));
        self
    }
    fn number(&self, v: f32) -> String {
        number(self.format.as_ref(), v, self.axis.step)
    }
    fn row(&self, i: usize) -> &[f32] {
        &self.values[i * self.width..(i + 1) * self.width]
    }
    /// Where the marks of a row begin and end, as values.
    fn spans(&self, i: usize) -> impl Iterator<Item = (f64, f64)> {
        let (mut up, mut down) = (0.0, 0.0);
        self.row(i).iter().map(move |v| {
            let v = if v.is_finite() { *v as f64 } else { f64::NAN };
            if !self.stacked {
                return (0.0, v);
            }
            // Something missing takes no space, but what is above it has to go on.
            let sum = if v < 0.0 { &mut down } else { &mut up };
            let from = *sum;
            if v.is_finite() {
                *sum += v;
            }
            (from, from + v)
        })
    }
    fn filled(&self) -> bool {
        self.line && (self.area || self.stacked)
    }
    /// The axis for a plot of this height.
    fn scale(&self, height: f32) -> Axis {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (_, v) in (0..self.names.len()).flat_map(|i| self.spans(i)).filter(|s| s.1.is_finite()) {
            (lo, hi) = (lo.min(v), hi.max(v));
        }
        // Bars and areas are read by their size, so they need the zero. Lines are read by
        // their shape.
        let flat = self.line && !self.filled() && hi - lo > hi.abs().max(lo.abs()) * 1e-4;
        if !(flat && (lo > hi * 0.5 && lo > 0.0 || hi < lo * 0.5 && hi < 0.0)) {
            (lo, hi) = (lo.min(0.0), hi.max(0.0));
        }
        let range = if hi > lo { hi - lo } else { 1.0 };
        let mut rough = range / (height / 38.0).floor().clamp(1.0, 6.0) as f64;
        loop {
            let ten = 10f64.powf(rough.log10().floor());
            let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|k| k * ten).find(|s| *s >= rough * 0.999);
            let step = step.unwrap_or(range);
            let (from, to) = ((lo / step).floor(), (hi / step).ceil().max((lo / step).floor() + 1.0));
            let ticks: Vec<_> = (0..=(to - from) as usize).map(|i| (from + i as f64) * step).collect();
            let labels: Vec<_> = ticks.iter().map(|t| number(self.format.as_ref(), *t as f32, step as f32)).collect();
            // A format without decimals would show the same number twice.
            if ticks.len() > 2 && labels.windows(2).any(|w| w[0] == w[1]) {
                rough = step * 1.01;
                continue;
            }
            return Axis { lo: from * step, hi: to * step, step: step as f32, ticks, labels };
        }
    }
    fn say(&self, i: usize) -> String {
        let one = |(s, v): (usize, &f32)| match self.series.get(s) {
            Some(name) if self.width > 1 => format!("{name} {}", self.number(*v)),
            _ => self.number(*v),
        };
        self.row(i).iter().enumerate().map(one).collect::<Vec<_>>().join(", ")
    }
}
impl_view!(Chart);

/// Writes a value the way the app wants, or with as many decimals as the axis calls for.
pub(super) fn number(format: Option<&Format>, v: f32, step: f32) -> String {
    match format {
        _ if !v.is_finite() => "–".into(),
        Some(f) => f(v),
        None => {
            let decimals = (1.0 - step.log10().floor()).clamp(0.0, 12.0) as usize;
            let t = format!("{v:.decimals$}");
            let t = if decimals > 0 { t.trim_end_matches('0').trim_end_matches('.') } else { &t };
            if t == "-0" { "0".into() } else { t.into() }
        }
    }
}

/// The colours of series, starting with the tint. Neighbours differ enough for people who
/// are colour-blind, and what is close to the tint is left out.
pub(super) fn series_color(chosen: &[Color], env: &Env, i: usize) -> Color {
    if !chosen.is_empty() {
        return chosen[i % chosen.len()];
    }
    let k = &env.theme.colors;
    let (hue, vivid, _) = env.tint.to_hsv();
    let differs = |c: &Color| {
        let d = (c.to_hsv().0 - hue).abs();
        vivid < 0.3 || d.min(360.0 - d) > 18.0
    };
    let others = [k.blue, k.orange, k.purple, k.green, k.teal, k.pink];
    let all: Vec<_> = std::iter::once(env.tint).chain(others.into_iter().filter(differs)).take(6).collect();
    env.theme.mark_color(all[i % all.len()])
}

/// Ends of the value axis, and what is written along it.
#[derive(Default)]
struct Axis {
    lo: f64,
    hi: f64,
    step: f32,
    ticks: Vec<f64>,
    labels: Vec<String>,
}
impl Axis {
    /// How far below the top of a plot of height `h` a value is: `(offset, factor)`.
    fn map(&self, h: f32) -> (f64, f64) {
        let k = h as f64 / (self.hi - self.lo).max(f64::MIN_POSITIVE);
        (self.hi * k, -k)
    }
}

/// Names with a spot of colour, in as many lines as they need.
#[derive(Default)]
pub(super) struct Legend {
    /// With the position of the spot, from the top left of the legend.
    items: Vec<(Arc<TextLayout>, Point)>,
    pub height: f32,
}
impl Legend {
    const SPOT: f32 = 8.0;
    pub fn new<S: 'static>(cx: &mut LayoutCx<S>, names: &[String], width: f32, centered: bool) -> Self {
        let font = axis_font(cx.env()).size(cx.env().size.font_size() * 0.85);
        let (mut items, mut lines, mut x) = (Vec::new(), vec![0], 0.0);
        let mut ends = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let room = (width - Self::SPOT - 5.0).max(1.0);
            let l = cx.text(n, &font, TextOptions::single_line(room));
            let w = Self::SPOT + 5.0 + l.size().w.ceil();
            if x > 0.0 && x + w > width {
                lines.push(i);
                ends.push(x - 14.0);
                x = 0.0;
            }
            let line = (l.size().h + 4.0).ceil();
            items.push((l, pt(x, (lines.len() - 1) as f32 * line)));
            x += w + 14.0;
        }
        ends.push(x - 14.0);
        lines.push(items.len());
        if centered {
            for (line, end) in lines.windows(2).zip(ends) {
                items[line[0]..line[1]].iter_mut().for_each(|i| i.1.x += ((width - end) / 2.0).max(0.0));
            }
        }
        let height = items.last().map_or(0.0, |(l, p)| p.y + l.size().h.ceil());
        Legend { items, height }
    }
    /// Leaves out the last lines if there is no room for them.
    pub fn fit(mut self, height: f32) -> Self {
        let bottom = |(l, p): &(Arc<TextLayout>, Point)| p.y + l.size().h.ceil();
        self.items.retain(|i| bottom(i) <= height);
        self.height = self.items.last().map_or(0.0, bottom);
        self
    }
    pub fn paint<S: 'static>(&self, cx: &mut PaintCx<S>, at: Point, radius: f32, color: impl Fn(usize) -> Color) {
        let ink = cx.theme().colors.secondary_label;
        for (i, (l, p)) in self.items.iter().enumerate() {
            let p = at + *p;
            let spot = rect(p.x, p.y + (l.size().h - Self::SPOT) / 2.0, Self::SPOT, Self::SPOT);
            cx.scene.fill(spot, radius, color(i));
            cx.scene.text(l, pt(p.x + Self::SPOT + 5.0, p.y), ink);
        }
    }
}

/// Moves what is drawn for some values to where it belongs after they have changed.
pub(super) struct Motion<T> {
    /// The values last seen, how many of them belong together, and whether as a stack.
    values: Vec<f32>,
    width: usize,
    stacked: bool,
    from: Vec<T>,
    pub shown: Vec<T>,
    progress: Animated<f32>,
}
impl<T> Default for Motion<T> {
    fn default() -> Self {
        let (from, shown) = (Vec::new(), Vec::new());
        Motion { values: Vec::new(), width: 0, stacked: false, from, shown, progress: Animated::default() }
    }
}
impl<T: Copy> Motion<T> {
    /// Advances `shown` towards `to`. Returns how far it is, from 0 to 1, and whether the
    /// values have just changed. What is new starts from what `first` returns.
    pub fn follow<S: 'static>(
        &mut self,
        cx: &mut PaintCx<S>,
        (values, width, stacked): (&[f32], usize, bool),
        to: &[T],
        first: impl Fn(&[T], usize) -> T,
        mix: impl Fn(T, T, f32) -> T,
    ) -> (f32, bool) {
        let same = self.values.len() == values.len()
            && (self.width, self.stacked) == (width, stacked)
            && self.values.iter().zip(values).all(|(a, b)| a.to_bits() == b.to_bits());
        let changed = !same && self.width > 0;
        if changed {
            let (rows, old) = (self.shown.len() / self.width, self.width);
            let start = |k: usize| {
                let (i, s) = (k / width, k % width);
                if i < rows && s < old { self.shown[i * old + s] } else { first(&self.shown, k) }
            };
            self.from = (0..to.len()).map(start).collect();
            self.progress.snap(0.0);
        }
        if !same {
            (self.values, self.width, self.stacked) = (values.to_vec(), width, stacked);
        }
        let t = cx.animate(&mut self.progress, 1.0, Spring::SMOOTH);
        self.shown.clear();
        if t < 1.0 && self.from.len() == to.len() {
            self.shown.extend(self.from.iter().zip(to).map(|(a, b)| mix(*a, *b, t)));
        } else {
            self.shown.extend(to);
        }
        (t, changed)
    }
}

/// A bar or a point of a line, relative to the plot.
#[derive(Clone, Copy)]
struct Mark {
    x: f32,
    w: f32,
    /// Where it begins and where its value is.
    base: f32,
    y: f32,
}

#[doc(hidden)]
#[derive(Default)]
pub struct ChartState {
    /// The point whose value is shown.
    active: Option<usize>,
    /// Chosen with the keyboard, so it stays when the pointer is elsewhere.
    by_key: bool,
    /// Where a finger went down, which may still scroll.
    touched: Option<Point>,
    shown: Animated<f32>,
    /// The part of the widget in which values are drawn, relative to it.
    plot: Rect,
    motion: Motion<Mark>,
    /// How values were drawn before a change, and how they are now. See [`Axis::map`].
    from: (f64, f64),
    map: (f64, f64),
}
pub(super) fn axis_font(env: &Env) -> TextStyle {
    env.theme.type_.caption.clone().size(env.size.font_size() * 0.8).weight(450.0).tabular()
}
impl Chart {
    fn slot(&self, plot: Rect) -> f32 {
        plot.w / self.names.len().max(1) as f32
    }
    fn x(&self, plot: Rect, i: usize) -> f32 {
        plot.x + (i as f32 + 0.5) * self.slot(plot)
    }
    /// Width of one bar, and the space between those that belong together.
    fn bar(&self, plot: Rect) -> (f32, f32) {
        let slot = self.slot(plot);
        let n = if self.stacked { 1 } else { self.width } as f32;
        if n == 1.0 {
            return ((slot - 2.0).min((slot * 0.62).min(26.0)).max(0.5), 0.0);
        }
        let all = (slot * 0.76).min(n * 24.0);
        let gap = if all / n >= 6.0 { 2.0 } else { 0.0 };
        (((all - gap * (n - 1.0)) / n).max(0.5), gap)
    }
    /// Half the width of what is drawn for one name.
    fn reach(&self, plot: Rect) -> f32 {
        let (w, gap) = self.bar(plot);
        let n = if self.stacked || self.line { 1 } else { self.width } as f32;
        if self.line { 4.0 } else { (n * w + (n - 1.0) * gap) / 2.0 }
    }
    fn marks(&self, plot: Rect, (offset, factor): (f64, f64)) -> Vec<Mark> {
        let y = |v: f64| (offset + factor * v) as f32;
        let area = rect(0.0, 0.0, plot.w, plot.h);
        let (w, gap) = self.bar(area);
        let side = if self.line || self.stacked { 0.0 } else { w + gap };
        let first = -side * (self.width - 1) as f32 / 2.0;
        let row = |i: usize| {
            let x = self.x(area, i);
            let marks = self.spans(i).enumerate();
            marks.map(move |(s, (a, b))| Mark { x: x + first + side * s as f32, w, base: y(a), y: y(b) })
        };
        (0..self.names.len()).flat_map(row).collect()
    }
    fn select<S: 'static>(&self, st: &mut ChartState, cx: &mut EventCx<S>, to: impl Fn(Option<usize>, usize) -> usize) {
        let Some(last) = self.names.len().checked_sub(1) else { return };
        (st.active, st.by_key) = (Some(to(st.active, last).min(last)), true);
        cx.request_frame();
    }

    fn paint_bars<S: 'static>(&self, cx: &mut PaintCx<S>, marks: &[Mark], o: Point, active: Option<usize>, shown: f32) {
        let env = cx.env().clone();
        let colors: Vec<_> = (0..self.width).map(|s| series_color(&self.colors, &env, s)).collect();
        for (i, row) in marks.chunks(self.width).enumerate() {
            let others = if active.is_some_and(|h| h != i) { 1.0 - 0.55 * shown } else { 1.0 };
            for (s, m) in row.iter().enumerate().filter(|(_, m)| m.y.is_finite()) {
                let up = m.y <= m.base;
                // Only the end of a stack is round, and a gap keeps its parts apart.
                let (mut far, mut end) = (m.y, true);
                if self.stacked && row[s + 1..].iter().any(|n| n.y.is_finite() && (n.y < n.base) == up && n.y != n.base)
                {
                    let h = (m.y - m.base).abs();
                    let gap = 1.5f32.min(h * 0.4);
                    (far, end) = (if up { m.y + gap } else { m.y - gap }, false);
                }
                // The same gap between what goes up and what goes down.
                let mut near = m.base;
                if self.stacked && !up && row.iter().any(|n| n.y < n.base) && row[..s].iter().all(|n| n.y <= n.base) {
                    near += 1.5f32.min((far - near).abs() * 0.4);
                }
                let r = rect(o.x + m.x - m.w / 2.0, o.y + far.min(near), m.w, (far - near).abs());
                let round = if end { 4f32.min(m.w / 2.0).min(r.h) } else { 0.0 };
                let radii = if up { Corners::top(round) } else { Corners::bottom(round) };
                cx.scene.fill(r, radii, colors[s].fade(others));
            }
        }
    }
    fn paint_lines<S: 'static>(&self, cx: &mut PaintCx<S>, marks: &[Mark], o: Point) {
        let env = cx.env().clone();
        if self.filled() {
            // Several that overlap have to stay clear, so they also fade towards their base.
            let (wash, foot) = if self.stacked { (0.32, 1.0) } else { (0.26 / (self.width as f32).sqrt(), 0.1) };
            for s in 0..self.width {
                let color = series_color(&self.colors, &env, s);
                paint_area(cx, marks, (s, self.width), o, (color.fade(wash), foot));
            }
        }
        for s in 0..self.width {
            let color = series_color(&self.colors, &env, s);
            let points: Vec<_> = marks.iter().skip(s).step_by(self.width).map(|m| o + pt(m.x, m.y)).collect();
            polyline(cx, &points, 2.0, color);
            // One value on its own is not a line.
            let mut seen = points.iter().filter(|p| p.y.is_finite());
            if let (Some(p), None) = (seen.next(), seen.next()) {
                cx.scene.fill(Rect::from_center_size(*p, Size::square(8.0)), Corners::CAPSULE, color);
            }
        }
    }

    fn paint_readout<S: 'static>(&self, cx: &mut PaintCx<S>, env: &Env, plot: Rect, i: usize, top: f32) {
        const PAD: f32 = 10.0;
        let k = &env.theme.colors;
        let bold = env.theme.type_.body.clone().size(env.size.font_size()).weight(620.0).tabular();
        let small = axis_font(env);
        let name = cx.text(&self.names[i], &small, TextOptions::single_line(160.0));
        let row = self.row(i);
        let mut lines = Vec::new();
        if self.width == 1 {
            lines.push((None, None, cx.text(&self.number(row[0]), &bold, TextOptions::default())));
        } else {
            let plain = small.clone().size(env.size.font_size() * 0.9);
            let strong = plain.clone().weight(620.0);
            for (s, v) in row.iter().enumerate() {
                let label = self.series.get(s).map(|n| cx.text(n, &plain, TextOptions::single_line(160.0)));
                let value = cx.text(&self.number(*v), &strong, TextOptions::default());
                lines.push((Some(series_color(&self.colors, env, s)), label, value));
            }
            if self.stacked {
                let sum = row.iter().filter(|v| v.is_finite()).sum();
                let label = cx.text(&tr("Total"), &plain, TextOptions::default());
                lines.push((None, Some(label), cx.text(&self.number(sum), &strong, TextOptions::default())));
            }
        }
        let table = self.width > 1;
        let spot = if table { 14.0 } else { 0.0 };
        let wide = |l: &Option<Arc<TextLayout>>| l.as_ref().map_or(0.0, |l| l.size().w.ceil() + 16.0);
        let labels = lines.iter().map(|l| wide(&l.1)).fold(0.0, f32::max);
        let values = lines.iter().map(|l| l.2.size().w.ceil()).fold(0.0, f32::max);
        let line = lines.first().map_or(0.0, |l| l.2.size().h) + if table { 3.0 } else { 0.0 };
        let w = (spot + labels + values).max(name.size().w.ceil()) + 2.0 * PAD;
        let s = size(w, name.size().h + line * lines.len() as f32 + if table { 13.0 } else { 10.0 });
        let own = cx.bounds();
        // Above the point, or next to it if that does not fit. Never outside the chart.
        let (at, y) = (self.x(plot, i), top - s.h - 8.0);
        let x = if y >= own.y {
            at - s.w / 2.0
        } else {
            let away = self.reach(plot) + 6.0;
            if at + away + s.w <= own.right() { at + away } else { at - away - s.w }
        };
        let r = rect(x.min(own.right() - s.w).max(own.x).round(), y.max(own.y).round(), s.w, s.h);
        cx.scene.shadow(r, 9.0, 8.0, pt(0.0, 3.0), Color::black(0.16), false);
        cx.scene.fill(r, 9.0, k.raised);
        cx.scene.stroke(r, 9.0, 1.0 / cx.scale_factor(), k.separator);
        if !table {
            let (value, y) = (&lines[0].2, r.y + 4.5);
            cx.scene.text(value, pt(r.center().x - value.size().w / 2.0, y), k.label);
            cx.scene.text(&name, pt(r.center().x - name.size().w / 2.0, y + line), k.secondary_label);
            return;
        }
        cx.scene.text(&name, pt(r.x + PAD, r.y + 5.0), k.secondary_label);
        let mut y = r.y + 7.0 + name.size().h;
        for (color, label, value) in lines {
            if let Some(c) = color {
                let spot = rect(r.x + PAD, y + (value.size().h - Legend::SPOT) / 2.0, Legend::SPOT, Legend::SPOT);
                cx.scene.fill(spot, self.spot(), c);
            }
            if let Some(l) = label {
                cx.scene.text(&l, pt(r.x + PAD + spot, y), k.secondary_label);
            }
            cx.scene.text(&value, pt(r.right() - PAD - value.size().w, y), k.label);
            y += line;
        }
    }
    /// Corner radius of the spots of colour next to names.
    fn spot(&self) -> f32 {
        if self.line { 4.0 } else { 2.5 }
    }
}
/// Fills between a line and its base, column by column, each a few device pixels wide so
/// that they neither overlap nor leave a seam. The colour is full where the line is
/// farthest from its base, and has the share `foot` left at the base.
fn paint_area<S: 'static>(
    cx: &mut PaintCx<S>,
    marks: &[Mark],
    (s, width): (usize, usize),
    o: Point,
    (color, foot): (Color, f32),
) {
    let points: Vec<_> = marks.iter().skip(s).step_by(width).collect();
    let far = points.iter().map(|m| (m.y - m.base).abs()).filter(|h| h.is_finite()).fold(1.0, f32::max);
    let k = cx.scale_factor();
    let step = k.ceil() / k;
    let Some(end) = points.last().map(|m| o.x + m.x) else { return };
    let mut next = 1;
    let mut x = ((o.x + points[0].x) * k).round() / k;
    while x < end {
        let w = step.min(((end - x) * k).round() / k);
        let at = x + w / 2.0 - o.x;
        while next < points.len() - 1 && points[next].x < at {
            next += 1;
        }
        let Some(b) = points.get(next).filter(|_| w > 0.0) else { return };
        let a = points[next - 1];
        let t = unit((at - a.x) / (b.x - a.x).max(1e-6));
        let (y, base) = (a.y + (b.y - a.y) * t, a.base + (b.base - a.base) * t);
        if y.is_finite() && base.is_finite() {
            let r = rect(x, o.y + y.min(base), w, (y - base).abs());
            if foot < 1.0 {
                let (line, foot) = (color.fade(foot + (1.0 - foot) * r.h / far), color.fade(foot));
                cx.scene.fill(r, 0.0, Gradient::vertical(&if y < base { [line, foot] } else { [foot, line] }));
            } else {
                cx.scene.fill(r, 0.0, color);
            }
        }
        x += step;
    }
}
impl<S: 'static> Widget<S> for Chart {
    type State = ChartState;
    fn layout(&mut self, st: &mut ChartState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let w = c.clamp(size(c.biggest_or(size(260.0, 0.0)).w, 0.0)).w;
        if self.width > 1 {
            self.series.truncate(self.width);
            self.legend = Legend::new(cx, &self.series, w, false).fit(c.max.h * 0.5);
        }
        let legend = if self.legend.height > 0.0 { self.legend.height + 10.0 } else { 0.0 };
        let s = c.clamp(size(w, 160.0 + legend));
        let font = axis_font(cx.env());
        let line = cx.text("0", &font, TextOptions::default()).size().h.ceil();
        let top = line / 2.0;
        let h = (s.h - top - line - 6.0 - legend).max(0.0);
        self.axis = self.scale(h);
        let mut side = 0f32;
        for l in &self.axis.labels {
            side = side.max(cx.text(l, &font, TextOptions::default()).size().w.ceil() + 8.0);
        }
        st.plot = rect(0.0, top, (s.w - side).max(0.0), h);
        st.active = st.active.filter(|i| *i < self.names.len());
        s
    }
    fn paint(&mut self, st: &mut ChartState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (own, k) = (cx.bounds(), &env.theme.colors);
        let plot = st.plot.translate(own.origin());
        let font = axis_font(&env);
        cx.scene.push_opacity(dim(&env));

        let map = self.axis.map(plot.h);
        let marks = self.marks(plot, map);
        let line = self.line;
        let first = |old: &[Mark], k: usize| match old.len().checked_sub(self.width) {
            // A line goes on from where it ended, and a bar grows.
            Some(end) if line && k >= old.len() => old[end + k % self.width],
            _ if line => marks[k],
            _ => Mark { y: marks[k].base, ..marks[k] },
        };
        let mix = |a: Mark, b: Mark, t: f32| {
            let m = |a: f32, b: f32| if a.is_finite() { a + (b - a) * t } else { b };
            // What was missing before is there at once in a line, while a bar grows.
            let y = if a.y.is_finite() || line { a.y } else { b.base };
            Mark { x: m(a.x, b.x), w: m(a.w, b.w), base: m(a.base, b.base), y: m(y, b.y) }
        };
        let (t, changed) = st.motion.follow(cx, (&self.values, self.width, self.stacked), &marks, first, mix);
        if changed {
            st.from = st.map;
        }
        let part = |a: f64, b: f64| if t < 1.0 { a + (b - a) * t as f64 } else { b };
        st.map = (part(st.from.0, map.0), part(st.from.1, map.1));

        let px = 1.0 / cx.scale_factor();
        for (v, label) in self.axis.ticks.iter().zip(&self.axis.labels) {
            let y = (st.map.0 + st.map.1 * v) as f32;
            // On its way in from outside.
            if !(-1.0..=plot.h + 1.0).contains(&y) {
                continue;
            }
            let at = ((plot.y + y) / px).round() * px;
            let strong = v.abs() < self.axis.step as f64 * 0.01;
            cx.scene.fill(rect(plot.x, at, plot.w, px), 0.0, k.separator.fade(if strong { 2.0 } else { 1.0 }));
            let l = cx.text(label, &font, TextOptions::default());
            cx.scene.text(&l, pt(own.right() - l.size().w, at - l.size().h / 2.0), k.secondary_label);
        }

        let here = st.by_key && cx.is_focused() || !st.by_key && cx.is_hovered() || st.touched.is_some();
        let hovered = st.active.filter(|i| here && *i < self.names.len());
        let shown = cx.animate(&mut st.shown, hovered.is_some() as u8 as f32, Spring::QUICK);
        let marks = &st.motion.shown;
        let row = hovered.map_or(&[][..], |i| &marks[i * self.width..(i + 1) * self.width]);
        let mut top = row.iter().filter(|m| m.y.is_finite()).map(|m| plot.y + m.y.min(m.base)).fold(f32::MAX, f32::min);
        if line {
            self.paint_lines(cx, marks, plot.origin());
            if let Some(i) = hovered {
                let x = self.x(plot, i);
                cx.scene.fill(rect(x - px / 2.0, plot.y, px, plot.h), 0.0, k.tertiary_label.fade(shown));
                let points = row.iter().enumerate().filter(|(_, m)| m.y.is_finite());
                top = points.clone().map(|(_, m)| plot.y + m.y - 4.0).fold(f32::MAX, f32::min);
                for (s, m) in points {
                    let dot = Rect::from_center_size(plot.origin() + pt(m.x, m.y), Size::square(9.0));
                    cx.scene.fill(dot.expand(2.0), Corners::CAPSULE, k.surface.fade(shown));
                    cx.scene.fill(dot, Corners::CAPSULE, series_color(&self.colors, &env, s).fade(shown));
                }
            }
        } else {
            self.paint_bars(cx, marks, plot.origin(), hovered, shown);
        }

        // Leave out names that would run into each other.
        let slot = self.slot(plot);
        let some = self.names.iter().take(32).chain(self.names.iter().rev().take(32));
        let widest = some.map(|n| n.chars().count()).max().unwrap_or(0) as f32;
        let every = unit_steps((widest * font.size * 0.58 + 8.0) / slot.max(0.01));
        for (i, n) in self.names.iter().enumerate().step_by(every) {
            let room = slot * every as f32 - 2.0;
            let l = cx.text(n, &font, TextOptions::single_line(room.max(1.0)));
            let x = (self.x(plot, i) - l.size().w / 2.0).max(own.x);
            cx.scene.text(&l, pt(x, plot.bottom() + 5.0), if hovered == Some(i) { k.label } else { k.secondary_label });
        }
        if self.legend.height > 0.0 {
            let at = pt(own.x, own.bottom() - self.legend.height);
            self.legend.paint(cx, at, self.spot(), |s| series_color(&self.colors, &env, s));
        }
        if let Some(i) = hovered {
            cx.scene.push_opacity(unit(shown));
            self.paint_readout(cx, &env, plot, i, top.min(plot.bottom()));
            cx.scene.pop_opacity();
        }
        cx.scene.pop_opacity();
        cx.focus_ring(own.expand(2.0), 10.0);
    }
    fn event(&mut self, st: &mut ChartState, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerMove(p) | Event::PointerDown(p) => {
                if matches!(e, Event::PointerDown(_)) {
                    st.touched = p.touch.then_some(p.pos);
                    if p.touch {
                        cx.capture_pointer();
                    }
                }
                // A finger that goes sideways reads the values, and otherwise scrolls.
                if let Some(d) = st.touched.map(|from| p.pos - from)
                    && d.x.abs() > 6.0
                    && d.x.abs() > d.y.abs()
                {
                    cx.lock_pointer();
                }
                let plot = st.plot.translate(cx.bounds().origin());
                let i = ((p.pos.x - plot.x) / self.slot(plot).max(0.01)).floor().max(0.0) as usize;
                let last = self.names.len().saturating_sub(1);
                let i = if st.touched.is_some() { i.min(last) } else { i };
                let at = (i < self.names.len()).then_some(i);
                if st.active != at || st.by_key {
                    (st.active, st.by_key) = (at, false);
                    cx.request_frame();
                }
            }
            Event::PointerUp(_) | Event::PointerCancel => {
                if st.touched.take().is_some() {
                    st.active = None;
                    cx.request_frame();
                }
            }
            Event::KeyDown(k) => {
                let page = (self.names.len() / 10).max(1);
                match k.key {
                    crate::Key::Named(NamedKey::ArrowLeft) => self.select(st, cx, back(1)),
                    crate::Key::Named(NamedKey::ArrowRight) => self.select(st, cx, on(1)),
                    crate::Key::Named(NamedKey::PageUp) => self.select(st, cx, back(page)),
                    crate::Key::Named(NamedKey::PageDown) => self.select(st, cx, on(page)),
                    crate::Key::Named(NamedKey::Home) => self.select(st, cx, |_, _| 0),
                    crate::Key::Named(NamedKey::End) => self.select(st, cx, |_, last| last),
                    crate::Key::Named(NamedKey::Escape) if st.by_key && st.active.is_some() => {
                        (st.active, st.by_key) = (None, false);
                        cx.request_frame();
                    }
                    _ => return,
                }
                cx.stop();
            }
            Event::Increment => self.select(st, cx, on(1)),
            Event::Decrement => self.select(st, cx, back(1)),
            _ => {}
        }
    }
    fn access(&self, st: &ChartState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::GraphicsObject, self.label.clone());
        let count = self.names.len();
        let sep = if self.width > 1 { ": " } else { " " };
        let say = |i: usize| format!("{}{sep}{}", self.names[i], self.say(i));
        n.set_value(match st.active.filter(|i| st.by_key && *i < count) {
            Some(i) => say(i),
            // Long series are explored part by part or with the arrow keys instead.
            None => (0..count.min(31)).map(say).collect::<Vec<_>>().join(if self.width > 1 { "; " } else { ", " }),
        });
        let (plot, k) = (st.plot.translate(cx.bounds().origin()), cx.scale_factor());
        let slot = self.slot(plot);
        for i in 0..if count <= MAX_PARTS { count } else { 0 } {
            let r = rect(plot.x + i as f32 * slot, plot.y, slot, plot.h);
            part(cx, i, r, k, &self.names[i], self.say(i));
        }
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
/// Charts with more points are read with the arrow keys only.
const MAX_PARTS: usize = 1000;
/// Describes one bar, point or segment.
pub(super) fn part(cx: &AccessCx, key: usize, r: Rect, k: f32, name: &str, value: String) {
    let mut n = cx.node(accesskit::Role::GraphicsSymbol, name);
    n.set_value(value);
    let [x0, y0, x1, y1] = [r.x, r.y, r.right(), r.bottom()].map(|v| (v * k) as f64);
    n.set_bounds(accesskit::Rect { x0, y0, x1, y1 });
    cx.child(key, n);
}
fn on(by: usize) -> impl Fn(Option<usize>, usize) -> usize {
    move |at, _| at.map_or(0, |i| i.saturating_add(by))
}
fn back(by: usize) -> impl Fn(Option<usize>, usize) -> usize {
    move |at, last| at.map_or(last, |i| i.saturating_sub(by))
}
/// Rounds up to a whole number of at least 1.
fn unit_steps(v: f32) -> usize {
    if v.is_finite() { v.ceil().max(1.0) as usize } else { 1 }
}
