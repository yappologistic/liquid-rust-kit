//! A ring that shows the parts of a whole.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;
use std::sync::Arc;

use super::chart::{Legend, Motion, axis_font, part, series_color};
use super::dim;
use crate::words::tr;
use crate::{
    AccessCx, Animated, Color, Constraints, Event, EventCx, Gradient, GradientKind, LayoutCx, NamedKey, PaintCx, Point,
    Rect, Size, Spring, TextLayout, TextOptions, Widget, impl_view, pt, rect, size,
};

/// Parts of a whole. Create one with [`donut_chart`].
#[must_use]
pub struct DonutChart {
    names: Vec<String>,
    values: Vec<f32>,
    colors: Vec<Color>,
    label: String,
    format: Option<Rc<dyn Fn(f32) -> String>>,
    legend: Legend,
    /// Names with their values, for a legend next to the ring.
    rows: Vec<(Arc<TextLayout>, Arc<TextLayout>)>,
}
/// Shows how a whole is divided. The sum is in the middle, and the value of a part when it
/// is pointed at or chosen with the arrow keys. Best for up to six parts; negative values
/// count as zero.
///
/// The names are next to the ring if there is room, and otherwise below it.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// donut_chart([("Photos", 48.0), ("Music", 9.0), ("Apps", 21.0)]).label("Storage").format(|v| format!("{v} GB"))
/// # }
/// ```
pub fn donut_chart<T: Into<String>>(parts: impl IntoIterator<Item = (T, f32)>) -> DonutChart {
    let amount = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let (names, values) = parts.into_iter().map(|(n, v)| (n.into(), amount(v))).unzip();
    let (legend, rows) = (Legend::default(), Vec::new());
    DonutChart { names, values, colors: Vec::new(), label: String::new(), format: None, legend, rows }
}
impl DonutChart {
    /// What screen readers call the chart.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// A colour for each part. The default is the same as for [`Chart::colors`](crate::Chart::colors).
    pub fn colors(mut self, c: impl Into<Vec<Color>>) -> Self {
        self.colors = c.into();
        self
    }
    /// How values are written, for units and decimals.
    pub fn format(mut self, f: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Some(Rc::new(f));
        self
    }
    fn number(&self, v: f32) -> String {
        super::chart::number(self.format.as_ref(), v, 1.0)
    }
    fn total(&self) -> f32 {
        self.values.iter().sum()
    }
    /// Start and size of each part, as shares of the ring.
    fn parts(&self) -> Vec<(f32, f32)> {
        let total = self.values.iter().map(|v| *v as f64).sum::<f64>().max(f64::MIN_POSITIVE);
        let mut at = 0.0;
        let part = |v: &f32| {
            let share = *v as f64 / total;
            at += share;
            ((at - share) as f32, share as f32)
        };
        self.values.iter().map(part).collect()
    }
    fn part_at(&self, st: &DonutState, p: Point) -> Option<usize> {
        let d = p - st.ring.center();
        let (out, width) = (st.ring.w / 2.0, line_width(st.ring.w));
        if d.length() <= out + 4.0 && d.length() >= out - width - 6.0 {
            let turn = (d.y.atan2(d.x) + FRAC_PI_2).rem_euclid(TAU) / TAU;
            return st.motion.shown.iter().position(|(from, share)| turn >= *from && turn < from + share);
        }
        let i = ((p.y - st.list.y) / LINE).floor();
        (st.list.contains(p) && i >= 0.0 && (i as usize) < self.names.len()).then_some(i as usize)
    }
}
impl_view!(DonutChart);

/// Height of a line in the legend next to the ring.
const LINE: f32 = 24.0;
fn line_width(diameter: f32) -> f32 {
    (diameter * 0.14).min(26.0)
}

#[doc(hidden)]
#[derive(Default)]
pub struct DonutState {
    active: Option<usize>,
    by_key: bool,
    /// The part shown last, which stays in the middle while it fades.
    last: usize,
    shown: Animated<f32>,
    motion: Motion<(f32, f32)>,
    /// Relative to the widget.
    ring: Rect,
    list: Rect,
}

/// A part of a ring with straight ends and soft edges.
fn paint_part<S: 'static>(cx: &mut PaintCx<S>, ring: Rect, from: f32, share: f32, color: Color, gap: f32) {
    let width = line_width(ring.w);
    let radius = (ring.w - width) / 2.0;
    if share <= 0.0 || radius <= 0.0 {
        return;
    }
    if share >= 0.9999 {
        return cx.scene.arc(ring.center(), radius, width, 0.0, TAU, color);
    }
    // The whole ring is drawn with a gradient that is clear outside of the part, because
    // the ends of arcs are round, which would make small parts look larger.
    let soft = 0.5 / cx.scale_factor() / (radius * TAU);
    let half = (share / 2.0 - gap / 2.0 / (radius * TAU)).max(share * 0.25);
    let (a, b) = (0.5 - half, 0.5 + half);
    let clear = color.alpha(0.0);
    let stops =
        [(0.0, clear), (a - soft, clear), (a + soft, color), (b - soft, color), (b + soft, clear), (1.0, clear)];
    let start = (from + share / 2.0) * TAU - FRAC_PI_2 - PI;
    let kind = GradientKind::Conic { center: pt(0.5, 0.5), start };
    let stops = stops.map(|(at, c): (f32, Color)| (at.clamp(0.0, 1.0), c)).to_vec();
    cx.scene.arc(ring.center(), radius, width, 0.0, TAU, Gradient { kind, stops });
}

impl<S: 'static> Widget<S> for DonutChart {
    type State = DonutState;
    fn layout(&mut self, st: &mut DonutState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        const SIDE: f32 = 160.0;
        const LIST: f32 = 120.0;
        let n = self.names.len();
        let w = c.clamp(size(c.biggest_or(size(320.0, 0.0)).w, 0.0)).w;
        let h = c.clamp(size(w, SIDE)).h;
        let d = h.min(w);
        st.active = st.active.filter(|i| *i < n);
        self.rows.clear();
        self.legend = Legend::default();
        if n > 0 && w >= d + 24.0 + LIST && LINE * n as f32 <= h.max(SIDE) {
            let font = axis_font(cx.env()).size(cx.env().size.font_size() * 0.92);
            // The ring and its legend stay together in wide places.
            let list = (w - d - 24.0).min(220.0);
            let x = ((w - d - 24.0 - list) / 2.0).round();
            for (n, v) in self.names.iter().zip(&self.values) {
                let value =
                    cx.text(&self.number(*v), &font.clone().weight(550.0), TextOptions::single_line(list * 0.6));
                let room = (list - value.size().w - 14.0 - 12.0).max(1.0);
                self.rows.push((cx.text(n, &font, TextOptions::single_line(room)), value));
            }
            st.ring = rect(x, (h - d) / 2.0, d, d);
            let rows = LINE * n as f32;
            st.list = rect(x + d + 24.0, ((h - rows) / 2.0).round(), list, rows);
            return c.clamp(size(w, h));
        }
        self.legend = Legend::new(cx, &self.names, w, true).fit(c.max.h * 0.5);
        let below = if self.legend.height > 0.0 { self.legend.height + 14.0 } else { 0.0 };
        let s = c.clamp(size(w, SIDE + below));
        let d = (s.h - below).min(s.w).max(0.0);
        st.ring = rect(((s.w - d) / 2.0).round(), 0.0, d, d);
        st.list = Rect::ZERO;
        s
    }
    fn paint(&mut self, st: &mut DonutState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (own, k) = (cx.bounds(), &env.theme.colors);
        let ring = st.ring.translate(own.origin());
        cx.scene.push_opacity(dim(&env));
        let to = self.parts();
        let end = |_: &[(f32, f32)], k: usize| (to[k].0, 0.0);
        let mix = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        st.motion.follow(cx, (&self.values, 1, false), &to, end, mix);

        let here = if st.by_key { cx.is_focused() } else { cx.is_hovered() };
        let active = st.active.filter(|_| here);
        st.last = active.unwrap_or(st.last).min(self.names.len().saturating_sub(1));
        let shown = cx.animate(&mut st.shown, active.is_some() as u8 as f32, Spring::QUICK).clamp(0.0, 1.0);
        let color = |i: usize| {
            let others = if i == st.last { 1.0 } else { 1.0 - 0.55 * shown };
            series_color(&self.colors, &env, i).fade(others)
        };
        if self.total() <= 0.0 {
            let width = line_width(ring.w);
            cx.scene.arc(ring.center(), (ring.w - width) / 2.0, width, 0.0, TAU, k.secondary_fill);
        }
        for (i, (from, share)) in st.motion.shown.iter().enumerate() {
            paint_part(cx, ring, *from, *share, color(i), 2.0);
        }

        // The sum gives way to the part that is looked at.
        let room = (ring.w - 2.0 * line_width(ring.w)) * 0.86;
        let bold = env.theme.typography.body.clone().size((ring.w * 0.135).min(28.0)).weight(650.0).tabular();
        let small = axis_font(&env).size((ring.w * 0.075).clamp(9.0, 12.5));
        let whole = (self.number(self.total()), tr("Total"));
        let of = |i: usize| (self.number(self.values[i]), self.names[i].clone());
        let texts = [(1.0 - shown, Some(whole)), (shown, (shown > 0.0 && !self.names.is_empty()).then(|| of(st.last)))];
        for (opacity, texts) in texts {
            let Some((value, name)) = texts.filter(|_| opacity > 0.0 && ring.w >= 72.0) else { continue };
            let value = cx.text(&value, &bold, TextOptions::single_line(room));
            let name = cx.text(&name, &small, TextOptions::single_line(room));
            let (a, b) = (value.size(), name.size());
            let top = ring.center() - pt(0.0, (a.h + b.h) / 2.0);
            cx.scene.push_opacity(opacity);
            cx.scene.text(&value, top - pt(a.w / 2.0, 0.0), k.label);
            cx.scene.text(&name, top + pt(-b.w / 2.0, a.h), k.secondary_label);
            cx.scene.pop_opacity();
        }

        let list = st.list.translate(own.origin());
        for (i, (name, value)) in self.rows.iter().enumerate() {
            let y = list.y + (i as f32 + 0.5) * LINE;
            cx.scene.fill(rect(list.x, y - 4.0, 8.0, 8.0), 2.5, color(i));
            let ink = if active == Some(i) { k.label } else { k.secondary_label };
            cx.scene.text(name, pt(list.x + 14.0, y - name.size().h / 2.0), ink);
            cx.scene.text(value, pt(list.right() - value.size().w, y - value.size().h / 2.0), k.label);
        }
        self.legend.paint(cx, pt(own.x, own.bottom() - self.legend.height), 2.5, color);
        cx.scene.pop_opacity();
        cx.focus_ring(own.expand(4.0), 12.0);
    }
    fn event(&mut self, st: &mut DonutState, cx: &mut EventCx<S>, e: &Event) {
        let Some(last) = self.names.len().checked_sub(1) else { return };
        let to = match e {
            Event::PointerMove(p) | Event::PointerDown(p) => {
                let at = self.part_at(st, p.pos - cx.bounds().origin());
                if st.active != at || st.by_key {
                    (st.active, st.by_key) = (at, false);
                    cx.request_frame();
                }
                return;
            }
            Event::KeyDown(k) if k.is(NamedKey::Escape) && st.by_key && st.active.is_some() => None,
            Event::KeyDown(k) if k.is(NamedKey::Home) => Some(0),
            Event::KeyDown(k) if k.is(NamedKey::End) => Some(last),
            Event::KeyDown(k) if k.is(NamedKey::ArrowRight) || k.is(NamedKey::ArrowDown) => next(st.active, last),
            Event::KeyDown(k) if k.is(NamedKey::ArrowLeft) || k.is(NamedKey::ArrowUp) => before(st.active, last),
            Event::Increment => next(st.active, last),
            Event::Decrement => before(st.active, last),
            _ => return,
        };
        (st.active, st.by_key) = (to, to.is_some());
        cx.request_frame();
        cx.stop();
    }
    fn access(&self, st: &DonutState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::GraphicsObject, self.label.clone());
        let parts = self.parts();
        let say = |i: usize| format!("{}, {}", self.number(self.values[i]), super::percent(parts[i].1));
        let all = |i: usize| format!("{} {}", self.names[i], say(i));
        n.set_value(match st.active.filter(|i| st.by_key && *i < self.names.len()) {
            Some(i) => all(i),
            None => (0..self.names.len()).map(all).collect::<Vec<_>>().join("; "),
        });
        let k = cx.scale_factor();
        for (i, name) in self.names.iter().enumerate() {
            let (own, y) = (cx.bounds().origin(), st.list.y + i as f32 * LINE);
            let r = if self.rows.is_empty() {
                // The middle of the part.
                let width = line_width(st.ring.w);
                let (sin, cos) = ((parts[i].0 + parts[i].1 / 2.0) * TAU).sin_cos();
                let middle = st.ring.center() + pt(sin, -cos) * ((st.ring.w - width) / 2.0);
                Rect::from_center_size(middle, Size::square(width))
            } else {
                rect(st.list.x, y, st.list.w, LINE)
            };
            part(cx, i, r.translate(own), k, name, say(i));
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
fn next(at: Option<usize>, last: usize) -> Option<usize> {
    Some(at.map_or(0, |i| (i + 1).min(last)))
}
fn before(at: Option<usize>, last: usize) -> Option<usize> {
    Some(at.map_or(last, |i| i.saturating_sub(1)))
}
