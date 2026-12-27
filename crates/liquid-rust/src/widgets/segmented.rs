//! Segmented controls and star ratings.

use std::rc::Rc;

use accesskit::{Action, Role};

use crate::view::wrap;
use crate::widgets::dialog::Tooltip;
use crate::widgets::slider::Scale;
use crate::widgets::toggle::{Drag, INSET, Knob, LENS, Slide, also, dim, is_drag, label_style};
use crate::words::tr;
use crate::{
    AccessCx, Animated, Binding, BuildCx, Color, Constraints, Corners, Cx, El, Emphasis, Event, EventCx, Icon,
    KeyEvent, LayoutCx, Locale, Modifiers, NamedKey, OnChange, PaintCx, Point, PointerButton, Rect, Size, Spring,
    TextOptions, TextStyle, View, Widget, icons, impl_view, pt, rect, size,
};

/// An option of a [`segmented`] control, a [`picker`](crate::picker) or a
/// [`radio_group`](crate::radio_group).
///
/// Usually written as a tuple: `(value, "Label")` or `(value, icons::MAP, "Label")`.
pub struct Choice<T> {
    /// What the binding receives when the option is chosen.
    pub value: T,
    /// What the option is called.
    pub label: String,
    /// Not shown by radio groups.
    pub icon: Option<Icon>,
}
impl<T, L: Into<String>> From<(T, L)> for Choice<T> {
    fn from((value, label): (T, L)) -> Self {
        Choice { value, label: label.into(), icon: None }
    }
}
impl<T, L: Into<String>> From<(T, Icon, L)> for Choice<T> {
    fn from((value, icon, label): (T, Icon, L)) -> Self {
        Choice { value, label: label.into(), icon: Some(icon) }
    }
}

/// Options and selection without the type of the value, shared by a group and its items.
pub(crate) struct Choices<S: 'static> {
    pub items: Rc<[(String, Option<Icon>)]>,
    pub selected: Option<usize>,
    set: Option<OnChange<S, usize>>,
}
impl<S: 'static> Clone for Choices<S> {
    fn clone(&self) -> Self {
        Choices { items: self.items.clone(), selected: self.selected, set: self.set.clone() }
    }
}
impl<S: 'static> Choices<S> {
    pub fn new<T: Clone + PartialEq + 'static>(options: Vec<Choice<T>>, b: Binding<S, T>) -> Self {
        let selected = options.iter().position(|o| o.value == b.value);
        let (values, items): (Vec<T>, Vec<_>) = options.into_iter().map(|o| (o.value, (o.label, o.icon))).unzip();
        let set = b.set.map(|set| -> OnChange<S, usize> { Rc::new(move |s, i, cx| set(s, values[i].clone(), cx)) });
        Choices { items: items.into(), selected, set }
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn pick(&mut self, cx: &mut EventCx<S>, i: usize) {
        if i < self.len()
            && self.selected != Some(i)
            && let Some(set) = &self.set
        {
            cx.change(set, i);
            self.selected = Some(i);
        }
    }
    /// Tab stops once per group: at the selected item, or the first if there is none.
    pub fn is_tab_stop(&self, i: usize) -> bool {
        self.selected.unwrap_or(0) == i
    }
    /// Lets arrow keys move the selection and, with it, the focus. Items must have the
    /// key `(group id, index)`.
    pub fn key_event(&mut self, cx: &mut EventCx<S>, e: &Event, wrap: bool) {
        if let Event::KeyDown(k) = e
            && !cx.is_disabled()
            && let Some(i) = step_choice(k, self.selected, self.len(), wrap)
        {
            cx.stop();
            focus_item(cx, i);
            self.pick(cx, i);
        }
    }
    pub fn access(&self, cx: &AccessCx, i: usize) -> accesskit::Node {
        let mut n = cx.node(Role::RadioButton, self.items[i].0.clone());
        n.set_toggled((self.selected == Some(i)).into());
        n.set_position_in_set(i);
        n.set_size_of_set(self.len());
        n.add_action(Action::Click);
        n
    }
}
/// Goes before the change, so that the app can send the focus elsewhere.
fn focus_item<S: 'static>(cx: &mut EventCx<S>, i: usize) {
    let key = (cx.id(), i);
    cx.cx().focus(key);
    cx.request_layout();
}
/// Where a key moves the selection in a group of `n`, or `None` if it does not.
fn step_choice(k: &KeyEvent, at: Option<usize>, n: usize, wrap: bool) -> Option<usize> {
    let m = k.mods;
    if n == 0 || m.ctrl || m.alt || m.meta {
        return None;
    }
    let last = n - 1;
    match k.key.as_ref() {
        crate::Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => Some(match at {
            Some(i) if i < last => i + 1,
            Some(_) if !wrap => last,
            _ => 0,
        }),
        crate::Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => Some(match at {
            Some(i) if i > 0 => i - 1,
            Some(_) if !wrap => 0,
            _ => last,
        }),
        crate::Key::Named(NamedKey::Home) => Some(0),
        crate::Key::Named(NamedKey::End) => Some(last),
        _ => None,
    }
}

// ---- segmented control -------------------------------------------------------

/// Switches between a few views or options. Create one with [`segmented`].
#[must_use]
pub struct Segmented<S: 'static, T> {
    options: Vec<Choice<T>>,
    selected: Binding<S, T>,
    label: String,
    icons_only: bool,
}

/// Options side by side, with a glass selection that slides between them and can be
/// dragged. All segments are equally wide; add `.fill_width()` to use all the space.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { period: Period, look: Look }
/// # #[derive(Clone, PartialEq)]
/// # enum Period { Day, Week }
/// # #[derive(Clone, PartialEq)]
/// # enum Look { List, Grid }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # show(
/// segmented([(Period::Day, "Day"), (Period::Week, "Week")], bind!(app.period)).label("Period")
/// # ); show(
/// segmented([(Look::List, icons::LIST, "List"), (Look::Grid, icons::GRID_2X2, "Grid")], bind!(app.look)).icons_only()
/// # );
/// # }
/// ```
pub fn segmented<S: 'static, T: Clone + PartialEq + 'static>(
    options: impl IntoIterator<Item = impl Into<Choice<T>>>,
    selected: impl Into<Binding<S, T>>,
) -> Segmented<S, T> {
    Segmented {
        options: options.into_iter().map(Into::into).collect(),
        selected: selected.into(),
        label: String::new(),
        icons_only: false,
    }
}

impl<S: 'static, T: Clone + PartialEq + 'static> Segmented<S, T> {
    /// Runs after the user chose another option.
    pub fn on_change(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        also(&mut self.selected, f);
        self
    }
    /// Names the control for screen readers.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// Shows the text of options that have an icon only when the pointer rests on them.
    pub fn icons_only(mut self) -> Self {
        self.icons_only = true;
        self
    }
}
impl<S: 'static, T: Clone + PartialEq + 'static> View<S> for Segmented<S, T> {
    fn el(self) -> El<S> {
        let choices = Choices::new(self.options, self.selected);
        El::new(Segments { choices, label: self.label, icons_only: self.icons_only })
    }
}

struct Segments<S: 'static> {
    choices: Choices<S>,
    label: String,
    icons_only: bool,
}
#[derive(Default)]
struct SegmentsState {
    slide: Slide,
    shown: Animated<f32>,
    hover: Option<usize>,
    held: Option<Drag>,
}
const ICON_GAP: f32 = 6.0;

impl<S: 'static> Segments<S> {
    fn font(&self, env: &crate::Env) -> TextStyle {
        label_style(env).weight(550.0)
    }
    /// The visible parts of a segment.
    fn content(&self, i: usize) -> (&str, Option<Icon>) {
        let (label, icon) = &self.choices.items[i];
        if self.icons_only && icon.is_some() { ("", *icon) } else { (label, *icon) }
    }
    fn index_at(&self, r: Rect, p: Point) -> Option<usize> {
        let n = self.choices.len();
        (n > 0 && r.w > 0.0).then(|| (((p.x - r.x) / r.w * n as f32).max(0.0) as usize).min(n - 1))
    }
    /// Position of segment `i` on the path of the selection.
    fn fraction(&self, i: usize) -> f32 {
        i as f32 / self.choices.len().saturating_sub(1).max(1) as f32
    }

    fn paint_segment(&self, cx: &mut PaintCx<S>, i: usize, cell: Rect, color: Color) {
        if color.a < 0.004 {
            return;
        }
        let (label, icon) = self.content(i);
        let (font, is) = (self.font(cx.env()), cx.env().size.icon_size());
        let beside = if icon.is_some() && !label.is_empty() { is + ICON_GAP } else { 0.0 };
        let l = cx.text(label, &font, TextOptions::single_line((cell.w - beside - INSET * 7.0).max(0.0)));
        let text_w = if label.is_empty() { 0.0 } else { l.size().w };
        let w = if beside > 0.0 { beside + text_w } else { text_w.max(if icon.is_some() { is } else { 0.0 }) };
        let c = cell.center();
        let x = c.x - w / 2.0;
        if let Some(icon) = icon {
            cx.scene.icon(icon, rect(x, c.y - is / 2.0, is, is), 2.1, color);
        }
        if !label.is_empty() {
            cx.scene.text(&l, pt(x + beside, c.y - l.size().h / 2.0), color);
        }
    }
}

impl<S: 'static> Widget<S> for Segments<S> {
    type State = SegmentsState;

    fn build(&mut self, _: &mut SegmentsState, cx: &mut BuildCx<S>) {
        let group = cx.id();
        for i in 0..self.choices.len() {
            let segment = El::new(Segment { index: i, choices: self.choices.clone() }).key((group, i));
            let words = if self.content(i).0.is_empty() { self.choices.items[i].0.clone() } else { String::new() };
            cx.children.push(wrap(segment, Tooltip::fallback(words, None)));
        }
    }

    fn layout(&mut self, _: &mut SegmentsState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let n = self.choices.len();
        let (font, cs) = (self.font(cx.env()), cx.env().size);
        let mut widest = cs.height();
        for i in 0..n {
            let (label, icon) = self.content(i);
            let l = cx.text(label, &font, TextOptions::default());
            let text_w = if label.is_empty() { 0.0 } else { l.size().w };
            let icon_w = if icon.is_some() { cs.icon_size() } else { 0.0 };
            let gap = if text_w > 0.0 && icon_w > 0.0 { ICON_GAP } else { 0.0 };
            widest = widest.max(text_w + icon_w + gap + cs.padding() * 2.0);
            if i == 0 && text_w > 0.0 {
                cx.set_baseline(Some((cs.height() - l.size().h) / 2.0 + l.baseline()));
            }
        }
        let s = c.clamp(size(widest.ceil() * n as f32, cs.height()));
        let cell = s.w / n.max(1) as f32;
        for i in 0..n {
            cx.layout_child(i, Constraints::tight(size(cell, s.h)));
            cx.place_child(i, pt(cell * i as f32, 0.0));
        }
        s
    }

    fn paint(&mut self, st: &mut SegmentsState, cx: &mut PaintCx<S>) {
        let n = self.choices.len();
        if n == 0 {
            return;
        }
        let env = cx.env().clone();
        let (r, k, dark) = (cx.bounds(), &env.theme.colors, env.theme.is_dark());
        let cell = r.w / n as f32;
        let path = cell * (n - 1) as f32;

        let held = st.held.as_ref().filter(|h| !h.outside);
        let selected = held.map(|h| h.at).or(self.choices.selected.map(|i| self.fraction(i)));
        let hidden = st.shown.target().is_some() && st.shown.value() < 0.01;
        if let Some(t) = selected.filter(|_| hidden) {
            // Appears in place instead of arriving from an older selection.
            st.slide.pos.snap(t * 100.0);
        }
        let target = selected.unwrap_or(st.slide.pos.value() / 100.0);
        let dragging = held.is_some_and(|h| h.dragging);
        let lifted = held.is_some() || (selected.is_some() && st.slide.is_away(target));
        let spring = if dragging { Spring::INTERACTIVE } else { Spring::SMOOTH };
        let (pos, lift) = st.slide.animate(cx, target, lifted, spring);
        let shown = cx.animate(&mut st.shown, selected.is_some() as u8 as f32, Spring::QUICK);

        cx.scene.push_opacity(dim(&env));
        cx.scene.fill(r, Corners::CAPSULE, k.secondary_fill);
        if env.theme.increase_contrast {
            cx.scene.stroke(r, Corners::CAPSULE, 1.0, k.secondary_label);
        }
        let cell_rect = |i: usize| rect(r.x + cell * i as f32, r.y, cell, r.h);
        if let Some(i) = st.hover.filter(|i| cx.is_hovered() && st.held.is_none() && self.choices.selected != Some(*i))
        {
            cx.scene.fill(cell_rect(i).expand(-INSET), Corners::CAPSULE, k.tertiary_fill);
        }
        // The labels lie beneath the selection, where its glass bends and enlarges them, and
        // once more on it, where they are sharp.
        let near = |i: usize| (1.0 - (pos * (n - 1) as f32 - i as f32).abs()).clamp(0.0, 1.0) * shown;
        // On dark glass the selection lets the colours behind through, as the glass does.
        let see_through = dark && env.on_glass && !env.theme.reduce_transparency;
        let quiet = if env.theme.increase_contrast { 0.9 } else { 0.72 };
        for i in 0..n {
            let twice = if see_through { near(i) * (1.0 - lift.min(1.0).powi(4)) } else { 0.0 };
            self.paint_segment(cx, i, cell_rect(i), env.label().fade(quiet * (1.0 - twice)));
        }
        cx.scene.pop_opacity();
        if shown > 0.01 {
            let ground = cx.scene.brightness(r, k.background);
            let rest = rect(r.x + path * pos, r.y, cell, r.h).expand(-INSET);
            let color = match dark {
                // The brighter it is already, the less it adds, or white would be lost on it.
                true if see_through => Color::white(((0.43 - ground) / (1.0 - ground)).clamp(0.08, 0.24)),
                true => Color::hex(0x5E5E64),
                false => Color::WHITE,
            };
            let ink = if see_through { env.foreground.unwrap_or(Color::WHITE) } else { env.label_on(color) };
            let knob = Knob {
                rect: rest,
                color,
                lift,
                grow: size(r.h * 0.34, r.h * 0.34),
                speed: st.slide.speed(path),
                vertical: false,
                bend: 0.26,
                magnify: LENS,
            };
            cx.scene.push_opacity(shown);
            knob.paint(cx);
            cx.scene.push_opacity(dim(&env));
            knob.show_through(cx, |cx| {
                for i in (0..n).filter(|i| near(*i) > 0.0) {
                    self.paint_segment(cx, i, cell_rect(i), ink);
                }
            });
            cx.scene.pop_opacity();
            cx.scene.pop_opacity();
        }
        cx.paint_children();
    }

    fn event(&mut self, st: &mut SegmentsState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            st.held = None;
            return;
        }
        let r = cx.bounds();
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                // The selection jumps under the pointer and can be dragged on from there.
                if let Some(i) = self.index_at(r, p.pos) {
                    st.held = Some(Drag::new(p.pos, self.fraction(i)));
                    cx.capture_pointer();
                    cx.stop();
                    cx.request_frame();
                }
            }
            Event::PointerMove(p) => {
                if let Some(h) = st.held.as_mut().filter(|_| cx.has_pointer()) {
                    let n = self.choices.len() as f32;
                    h.move_to(cx, p, r.w / n * (n - 1.0));
                    cx.request_frame();
                }
                let over = self.index_at(r, p.pos);
                if st.hover != over {
                    st.hover = over;
                    cx.request_frame();
                }
            }
            Event::PointerUp(_) => {
                if let Some(h) = st.held.take().filter(|h| !h.outside) {
                    let i = (h.at * self.choices.len().saturating_sub(1) as f32).round() as usize;
                    focus_item(cx, i);
                    self.choices.pick(cx, i);
                }
                cx.request_frame();
            }
            Event::PointerCancel => {
                st.held = None;
                cx.request_frame();
            }
            // After a click nobody sees that the focus is here: the key is meant for what the
            // click has brought up.
            Event::KeyDown(k) if k.is(NamedKey::ArrowDown) && k.mods == Modifiers::NONE && !cx.core.focus_visible => {
                cx.core.leaves_search = true;
            }
            _ => self.choices.key_event(cx, e, false),
        }
    }

    fn access(&self, _: &SegmentsState, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(Role::RadioGroup, self.label.clone()))
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// One option as the keyboard and screen readers see it. The control draws it.
struct Segment<S: 'static> {
    index: usize,
    choices: Choices<S>,
}
impl<S: 'static> Widget<S> for Segment<S> {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds().expand(-INSET);
        cx.focus_ring(r, r.h / 2.0);
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        let activate = match e {
            Event::Activate => true,
            Event::KeyDown(k) => k.is_activation(),
            _ => false,
        };
        if activate && !cx.is_disabled() {
            cx.stop();
            self.choices.pick(cx, self.index);
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(self.choices.access(cx, self.index))
    }
    fn focusable(&self) -> bool {
        self.choices.is_tab_stop(self.index)
    }
}

// ---- rating ------------------------------------------------------------------

/// A score shown as stars. Create one with [`rating`].
#[must_use]
pub struct Rating<S: 'static> {
    value: Binding<S, f32>,
    stars: usize,
    half: bool,
    label: String,
    color: Option<Color>,
}

/// Five stars to click or drag across. Clicking the current score again clears it.
/// Given a plain number, it only displays it and may show any fraction of a star.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { stars: f32 }
/// # fn view(app: &App) -> impl View<App> {
/// rating(bind!(app.stars)).half_steps().label("Your rating")
/// # }
/// ```
pub fn rating<S: 'static>(value: impl Into<Binding<S, f32>>) -> Rating<S> {
    Rating { value: value.into(), stars: 5, half: false, label: tr("Rating"), color: None }
}
impl_view!(Rating<S>);

impl<S: 'static> Rating<S> {
    /// Runs after the user gave another score.
    pub fn on_change(mut self, f: impl Fn(&mut S, f32, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// How many stars there are. The default is 5.
    pub fn stars(mut self, n: usize) -> Self {
        self.stars = n.min(100);
        self
    }
    /// Lets the user give half a star.
    pub fn half_steps(mut self) -> Self {
        self.half = true;
        self
    }
    /// What screen readers call it. "Rating" by default.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// Colour of the stars. The default is orange, or yellow in the dark.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }

    fn scale(&self) -> Scale {
        Scale::new(0.0, self.stars as f64, if self.half { 0.5 } else { 1.0 })
    }
    fn is_editable(&self) -> bool {
        self.value.set.is_some()
    }
    fn set(&mut self, cx: &mut EventCx<S>, v: f64) {
        let v = self.scale().snap(v) as f32;
        if v != self.value.value
            && let Some(set) = &self.value.set
        {
            cx.change(set, v);
            self.value.value = v;
        }
    }
    /// The score for a pointer at `x` pixels from the first star.
    fn score_at(&self, x: f32, pitch: f32) -> f64 {
        let k = if self.half { 2.0 } else { 1.0 };
        ((x / pitch * k).ceil() / k) as f64
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct RatingState {
    fill: Animated<f32>,
    swell: Animated<f32>,
    held: Option<Stroke>,
}
/// A press that may move across several stars.
struct Stroke {
    start: Point,
    /// Whether it began on the current score and did not leave it.
    clears: bool,
    dragging: bool,
}

/// Between two stars. The first and the last one stand at the very edge.
const STAR_GAP: f32 = 4.0;
/// The size of a star, and how far it is from one to the next.
fn star_size(env: &crate::Env) -> (f32, f32) {
    let s = (env.size.icon_size() * 1.25).round();
    (s, s + STAR_GAP)
}

impl<S: 'static> Widget<S> for Rating<S> {
    type State = RatingState;

    fn layout(&mut self, _: &mut RatingState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let (_, pitch) = star_size(cx.env());
        c.clamp(size((pitch * self.stars as f32 - STAR_GAP).max(0.0), pitch + 4.0))
    }

    fn paint(&mut self, st: &mut RatingState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (r, k) = (cx.bounds(), &env.theme.colors);
        let (star, pitch) = star_size(&env);
        let value = self.scale().clamp(self.value.value as f64) as f32;
        let fill = cx.animate(&mut st.fill, value, Spring::SNAPPY);
        let swell = cx.animate(&mut st.swell, st.held.is_some() as u8 as f32, Spring::BOUNCY);
        // Faded stars would show the overlap of their fill and outline, so mix instead.
        let color = self.color.unwrap_or(if env.theme.is_dark() { k.yellow } else { k.orange });
        let dull = |c: Color| if env.disabled { c.mix(k.background, 0.55) } else { c };
        // The outline tells how many there are where the fill is bright.
        let (color, outline) = (dull(color), dull(env.theme.mark_color(color)));
        let empty = if env.disabled { k.quaternary_label } else { Emphasis::Tertiary.color(&env) };
        let last = (value.ceil() as usize).saturating_sub(1);
        for i in 0..self.stars {
            let c = pt(r.x + pitch * i as f32 + star / 2.0, r.center().y);
            let grow = if i == last { 1.0 + swell * 0.16 } else { 1.0 };
            let cell = Rect::from_center_size(c, Size::square(star * grow));
            let part = (fill - i as f32).clamp(0.0, 1.0);
            if part < 1.0 {
                cx.scene.icon(icons::STAR, cell, 1.7, empty);
            }
            if part > 0.0 {
                cx.scene.push_clip(rect(cell.x, cell.y, cell.w * part, cell.h), 0.0);
                cx.scene.icon_filled(icons::STAR, cell, 1.7, color);
                cx.scene.icon(icons::STAR, cell, 1.7, outline);
                cx.scene.pop_clip();
            }
        }
        cx.focus_ring(r.expand_xy(3.0, 0.0), r.h / 2.0);
    }

    fn event(&mut self, st: &mut RatingState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() || !self.is_editable() {
            st.held = None;
            return;
        }
        let (scale, value) = (self.scale(), self.value.value as f64);
        let (_, pitch) = star_size(cx.env());
        let score = |s: &Self, p: Point, r: Rect| scale.snap(s.score_at(p.x - r.x + STAR_GAP / 2.0, pitch));
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                let v = score(self, p.pos, cx.bounds());
                st.held = Some(Stroke { start: p.pos, clears: v == value, dragging: false });
                cx.capture_pointer();
                cx.stop();
                cx.focus();
                if !p.touch {
                    self.set(cx, v);
                }
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                let Some(h) = &mut st.held else { return };
                let d = p.pos - h.start;
                if !h.dragging && is_drag(p, d.x, d.y) {
                    h.dragging = true;
                    cx.lock_pointer();
                }
                if h.dragging {
                    let v = score(self, p.pos, cx.bounds());
                    h.clears &= v == value;
                    self.set(cx, v);
                }
            }
            Event::PointerUp(p) => {
                if let Some(h) = st.held.take() {
                    let v = if h.clears { 0.0 } else { score(self, p.pos, cx.bounds()) };
                    self.set(cx, v);
                }
                cx.request_frame();
            }
            Event::PointerCancel => {
                st.held = None;
                cx.request_frame();
            }
            Event::KeyDown(k) => {
                if let Some(v) = scale.key(k, value) {
                    cx.stop();
                    self.set(cx, v);
                }
            }
            _ => {
                if let Some(v) = scale.access_event(e, value) {
                    self.set(cx, v);
                }
            }
        }
    }

    fn access(&self, _: &RatingState, cx: &AccessCx) -> Option<accesskit::Node> {
        let scale = self.scale();
        let v = scale.clamp(self.value.value as f64);
        let mut n = cx.node(Role::Slider, self.label.clone());
        let l = Locale::shared();
        let score = l.plain((v * 10.0).round() / 10.0);
        let text = tr("{score} of {most} stars").replace("{score}", &score).replace("{most}", &l.plain(self.stars));
        scale.describe(&mut n, v, text, self.is_editable());
        Some(n)
    }
    fn hit_test(&self) -> bool {
        self.is_editable()
    }
    fn focusable(&self) -> bool {
        self.is_editable()
    }
}
