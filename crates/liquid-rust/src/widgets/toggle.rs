//! Switches, checkboxes and radio buttons.

use std::rc::Rc;

use accesskit::{Role, Toggled};

use crate::widgets::segmented::Choices;
use crate::{
    AccessCx, Animated, Binding, BuildCx, Choice, Color, Constraints, Corners, Cx, El, Emphasis, Env, Event, EventCx,
    Glass, GlassStyle, LayoutCx, PaintCx, Point, PointerButton, PointerEvent, PressState, Rect, Size, Spring,
    TextOptions, TextStyle, View, Widget, column, icons, impl_view, pt, rect, row, size,
};

// ---- shared by the controls with a sliding knob ------------------------------

/// Adds a callback that runs after whatever the binding already does.
pub(crate) fn also<S: 'static, T: Clone + 'static>(b: &mut Binding<S, T>, f: impl Fn(&mut S, T, &mut Cx) + 'static) {
    b.set = Some(match b.set.take() {
        None => Rc::new(f),
        Some(set) => Rc::new(move |s, v, cx| {
            set(s, v.clone(), cx);
            f(s, v, cx);
        }),
    });
}

/// The movement of a knob. Positions are percentages of its path, because springs
/// come to rest at a thousandth of a unit and that would show on a long path of 0 to 1.
#[derive(Default)]
pub(crate) struct Slide {
    pub pos: Animated<f32>,
    pub lift: Animated<f32>,
    /// Speed, smoothed, so that a knob takes a moment to stretch.
    speed: Animated<f32>,
}
/// How quickly glass takes on the shape that its speed gives it.
pub(crate) const INERTIA: Spring = Spring::new(0.16, 1.0);
impl Slide {
    /// Moves towards `target` and returns the position, both from 0 to 1, and how far the
    /// knob has turned into glass.
    pub fn animate<S: 'static>(
        &mut self,
        cx: &mut PaintCx<S>,
        target: f32,
        lifted: bool,
        spring: Spring,
    ) -> (f32, f32) {
        let pos = cx.animate(&mut self.pos, target * 100.0, spring) / 100.0;
        // Hundredths of the path are far finer than it can show.
        cx.animate(&mut self.speed, self.pos.velocity() / 100.0, INERTIA);
        let spring = if lifted { Spring::SNAPPY } else { Spring::SMOOTH };
        let lift = cx.animate(&mut self.lift, lifted as u8 as f32, spring);
        (pos, lift.max(0.0))
    }
    /// Whether the knob still has a visible part of its way ahead.
    pub fn is_away(&self, target: f32) -> bool {
        self.pos.target().is_some() && (self.pos.value() / 100.0 - target).abs() > 0.03
    }
    /// Smoothed speed in pixels per second on a path of `path` pixels.
    pub fn speed(&self, path: f32) -> f32 {
        self.speed.value() * path
    }
}

/// A knob being pressed or dragged. Positions go from 0 to 1.
pub(crate) struct Drag {
    start: Point,
    from: f32,
    pub at: f32,
    /// Whether the knob follows the pointer. Until then the press is a click.
    pub dragging: bool,
    /// Whether the pointer left, which cancels a click.
    pub outside: bool,
}
impl Drag {
    pub fn new(start: Point, from: f32) -> Self {
        Drag { start, from, at: from, dragging: false, outside: false }
    }
    pub fn move_to<S: 'static>(&mut self, cx: &mut EventCx<S>, p: &PointerEvent, path: f32) {
        let d = p.pos - self.start;
        if !self.dragging && is_drag(p, d.x, d.y) {
            self.dragging = true;
            cx.lock_pointer();
        }
        self.at = (self.from + if path > 0.0 { d.x / path } else { 0.0 }).clamp(0.0, 1.0);
        self.outside = !self.dragging && !cx.bounds().expand(6.0).contains(p.pos);
    }
}
/// Whether a press that moved by `along` and `across` the path means to drag. Fingers
/// tremble more than a mouse, and may want to scroll instead.
pub(crate) fn is_drag(p: &PointerEvent, along: f32, across: f32) -> bool {
    along.abs() > if p.touch { 4.0 } else { 2.0 } && along.abs() >= across.abs()
}

/// The part of a control that slides. It rests as a solid capsule and turns into a
/// larger drop of clear glass while it is held or on its way.
pub(crate) struct Knob {
    /// Where it is at rest size.
    pub rect: Rect,
    pub color: Color,
    /// From 0, resting, to 1, glass.
    pub lift: f32,
    /// How much larger it is when lifted.
    pub grow: Size,
    /// Pixels per second along its path, which stretches it.
    pub speed: f32,
    pub vertical: bool,
    /// How strongly the glass bends what is beneath, relative to its height. Text needs
    /// less than a plain track, or pieces of it would show up at the rim.
    pub bend: f32,
    /// How large what is beneath looks through the glass.
    pub magnify: f32,
}
/// How much larger labels look through a selection that is held or on its way.
pub(crate) const LENS: f32 = 1.14;
/// How wide the curved rim of a knob is, relative to its height.
const KNOB_RIM: f32 = 0.40;
/// Blur and offset of the shadow below a knob at rest.
const KNOB_SHADOW: (f32, f32) = (3.0, 1.4);
impl Knob {
    /// The rectangle it covers right now.
    pub fn shape(&self) -> Rect {
        let stretch = (self.speed.abs() / 2600.0).min(0.24) * self.lift.min(1.0);
        let (along, across) = (1.0 + stretch, 1.0 - stretch * 0.55);
        let (w, h) = (self.rect.w + self.grow.w * self.lift, self.rect.h + self.grow.h * self.lift);
        let s = if self.vertical { size(w * across, h * along) } else { size(w * along, h * across) };
        Rect::from_center_size(self.rect.center(), s)
    }
    /// Draws `content` as it looks through the knob, where that is flat. On glass it is there
    /// already, but sharper and brighter this way.
    pub fn show_through<S: 'static>(&self, cx: &mut PaintCx<S>, content: impl FnOnce(&mut PaintCx<S>)) {
        let (r, lift) = (self.shape(), self.lift.min(1.0));
        let clear = !cx.theme().reduce_transparency;
        let (rim, scale) = if clear { (KNOB_RIM * 0.4, self.magnified()) } else { (0.0, 1.0) };
        let flat = r.expand(-r.w.min(r.h) * rim * lift);
        cx.scene.push_clip(flat, flat.w.min(flat.h) / 2.0);
        cx.scene.push_transform(scale, r.center(), Point::ZERO);
        content(cx);
        cx.scene.pop_transform();
        cx.scene.pop_clip();
    }
    fn magnified(&self) -> f32 {
        1.0 + (self.magnify - 1.0) * self.lift.min(1.0)
    }
    pub fn paint<S: 'static>(&self, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (r, radius, t) = (self.shape(), Corners::CAPSULE, &env.theme);
        let (dark, solid) = (t.is_dark(), t.reduce_transparency);
        let lift = self.lift.min(1.0);
        let dull = if env.disabled { 0.4 } else { 1.0 };
        // A small shadow close by draws the edge of a white knob on a white card, and a wide
        // one below lifts it. Glass has an edge of its own.
        let close = Color::black(if dark { 0.30 } else { 0.20 } * dull * (1.0 - lift));
        cx.scene.shadow(r, radius, 0.8, pt(0.0, 0.5), close, true);
        let drop = Color::black(if dark { 0.38 } else { 0.20 } * dull);
        let (blur, down) = (KNOB_SHADOW.0 + lift * 4.0, KNOB_SHADOW.1 + lift * 2.0);
        if lift < 0.004 || solid {
            // A see-through knob would show the track, so disabled ones are only duller.
            let color = if env.disabled { self.color.mix(t.colors.background, 0.5) } else { self.color };
            cx.scene.shadow(r, radius, blur, pt(0.0, down), drop, color.a < 1.0);
            cx.scene.fill(r, radius, color);
            if t.increase_contrast {
                cx.scene.stroke(r, radius, 1.0, t.colors.secondary_label);
            } else {
                cx.scene.stroke(r.expand(0.5), radius, 0.5, Color::black(if dark { 0.25 } else { 0.10 }));
            }
            return;
        }
        let short = r.w.min(r.h);
        let clear = t.glass_clear;
        let style = GlassStyle {
            blur: 0.35 * lift,
            bezel: short * KNOB_RIM,
            thickness: short * self.bend,
            dispersion: 0.3,
            tint: self.color.alpha(self.color.a + (clear.tint.a.max(0.24) - self.color.a) * lift),
            adapt: 0.0,
            rim: 0.95 * lift,
            edge: clear.edge.max(0.12),
            shadow: drop,
            shadow_blur: blur,
            shadow_y: down,
            ..clear
        };
        cx.scene.glass(Glass::new(r, radius, style).magnify(self.magnified()));
    }
}

/// Text next to a control, in proportion to its size.
pub(crate) fn label_style(env: &Env) -> TextStyle {
    env.font.clone().unwrap_or_else(|| env.theme.typography.body.clone().size(env.size.font_size()))
}
/// Opacity of a whole control.
pub(crate) fn dim(env: &Env) -> f32 {
    if env.disabled { 0.42 } else { 1.0 }
}

// ---- switch ------------------------------------------------------------------

/// Turns something on or off, right away. Create one with [`toggle`].
#[must_use]
pub struct Toggle<S: 'static> {
    label: String,
    on: Binding<S, bool>,
    show_label: bool,
}

/// A switch with its label in front.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { wifi: bool }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # show(
/// toggle("Wi-Fi", bind!(app.wifi))
/// # ); show(
/// // In a row that already has a label, keep it only for screen readers:
/// row(("Wi-Fi", spacer(), toggle("Wi-Fi", bind!(app.wifi)).hide_label()))
/// # );
/// # }
/// ```
pub fn toggle<S: 'static>(label: impl Into<String>, on: impl Into<Binding<S, bool>>) -> Toggle<S> {
    Toggle { label: label.into(), on: on.into(), show_label: true }
}
impl_view!(Toggle<S>);

impl<S: 'static> Toggle<S> {
    /// Runs after the user turned it on or off.
    pub fn on_change(mut self, f: impl Fn(&mut S, bool, &mut Cx) + 'static) -> Self {
        also(&mut self.on, f);
        self
    }
    /// Shows only the switch. Screen readers still say the label.
    pub fn hide_label(mut self) -> Self {
        self.show_label = false;
        self
    }

    fn label(&self) -> &str {
        if self.show_label { &self.label } else { "" }
    }
    fn track_size(env: &Env) -> Size {
        let h = (env.size.height() * 0.75).round();
        size((h * 2.2).round(), h)
    }
    /// The size of the knob and the length of its path.
    fn knob(track: Size) -> (Size, f32) {
        let h = track.h - INSET * 2.0;
        let w = (h * 1.6).round();
        (size(w, h), track.w - INSET * 2.0 - w)
    }
    fn set(&mut self, cx: &mut EventCx<S>, on: bool) {
        if on != self.on.value
            && let Some(set) = &self.on.set
        {
            cx.change(set, on);
            self.on.value = on;
        }
    }
}

/// Space between a knob and the edge of its track.
pub(crate) const INSET: f32 = 2.0;
const LABEL_GAP: f32 = 10.0;

#[doc(hidden)]
#[derive(Default)]
pub struct ToggleState {
    slide: Slide,
    tint: Animated<f32>,
    held: Option<Drag>,
}
impl<S: 'static> Widget<S> for Toggle<S> {
    type State = ToggleState;

    fn layout(&mut self, _: &mut ToggleState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let t = Self::track_size(cx.env());
        // A little air makes the switch easier to hit and gives the knob room to grow.
        let h = t.h + 4.0;
        if self.label().is_empty() {
            return c.clamp(size(t.w, h));
        }
        let l = cx.text(self.label(), &label_style(cx.env()), label_options(c.max.w - t.w - LABEL_GAP));
        let h = h.max(l.size().h.ceil());
        cx.set_baseline(Some((h - l.size().h) / 2.0 + l.baseline()));
        c.clamp(size(l.size().w.ceil() + LABEL_GAP + t.w, h))
    }

    fn paint(&mut self, st: &mut ToggleState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (b, t) = (cx.bounds(), Self::track_size(&env));
        let track = rect(b.right() - t.w, b.center().y - t.h / 2.0, t.w, t.h);
        let (knob, path) = Self::knob(t);

        let drag = st.held.as_ref().filter(|h| h.dragging).map(|h| h.at);
        let target = drag.unwrap_or(self.on.value as u8 as f32);
        let lifted = st.held.as_ref().is_some_and(|h| !h.outside) || st.slide.is_away(target);
        let spring = if drag.is_some() { Spring::INTERACTIVE } else { Spring::SNAPPY };
        let (pos, lift) = st.slide.animate(cx, target, lifted, spring);
        let on = drag.map_or(self.on.value, |at| at > 0.5) as u8 as f32;
        let on = cx.animate(&mut st.tint, on, Spring::FADE);

        cx.scene.push_opacity(dim(&env));
        if !self.label().is_empty() {
            let l = cx.text(self.label(), &label_style(cx.env()), label_options(b.w - t.w - LABEL_GAP));
            cx.scene.text(&l, pt(b.x, b.center().y - l.size().h / 2.0), env.label());
        }
        let k = &env.theme.colors;
        cx.scene.fill(track, Corners::CAPSULE, k.fill);
        cx.scene.fill(track, Corners::CAPSULE, env.tint.fade(on));
        if let Some(c) = env.on_own_tint() {
            cx.scene.stroke(track, Corners::CAPSULE, 1.0, c.fade(0.85));
        }
        if env.theme.increase_contrast {
            cx.scene.stroke(track, Corners::CAPSULE, 1.0, k.secondary_label);
        }
        cx.scene.pop_opacity();
        // A white knob would vanish on a white track, which a black accent has in dark mode.
        let pale = env.tint.contrast(Color::WHITE) < 1.3;
        Knob {
            rect: rect(track.x + INSET + path * pos, track.y + INSET, knob.w, knob.h),
            color: if pale { Color::WHITE.mix(k.surface, on) } else { Color::WHITE },
            lift,
            grow: size(knob.h * 0.62, knob.h * 0.58),
            speed: st.slide.speed(path),
            vertical: false,
            bend: 0.5,
            // All of the track fits into the glass, with some of what is around it.
            magnify: 0.8,
        }
        .paint(cx);
        cx.focus_ring(track, track.h / 2.0);
    }

    fn event(&mut self, st: &mut ToggleState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            st.held = None;
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                st.held = Some(Drag::new(p.pos, self.on.value as u8 as f32));
                cx.capture_pointer();
                cx.stop();
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                let (_, path) = Self::knob(Self::track_size(cx.env()));
                if let Some(h) = &mut st.held {
                    h.move_to(cx, p, path);
                }
                cx.request_frame();
            }
            Event::PointerUp(_) => {
                if let Some(h) = st.held.take().filter(|h| !h.outside) {
                    self.set(cx, if h.dragging { h.at > 0.5 } else { !self.on.value });
                }
                cx.request_frame();
            }
            Event::PointerCancel => {
                st.held = None;
                cx.request_frame();
            }
            Event::KeyDown(k) if k.is_activation() => {
                cx.stop();
                if !k.repeat {
                    self.set(cx, !self.on.value);
                }
            }
            Event::Activate => self.set(cx, !self.on.value),
            _ => {}
        }
    }

    fn access(&self, _: &ToggleState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::Switch, self.label.clone());
        n.set_toggled(self.on.value.into());
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// Wraps a label at `room`.
fn label_options(room: f32) -> TextOptions {
    TextOptions { max_width: room.is_finite().then_some(room.max(0.0)), ..Default::default() }
}

// ---- checkbox ----------------------------------------------------------------

/// Side length of checkboxes and radio buttons.
fn mark_size(env: &Env) -> f32 {
    env.size.icon_size() + 1.0
}
/// The size of a checkbox or radio button with its label.
fn layout_marked<S: 'static>(cx: &mut LayoutCx<S>, label: &str, c: Constraints) -> Size {
    let m = mark_size(cx.env());
    let min = m + 6.0;
    if label.is_empty() {
        return c.clamp(size(m, min));
    }
    let l = cx.text(label, &label_style(cx.env()), label_options(c.max.w - m - MARK_GAP));
    let h = min.max(l.size().h.ceil());
    cx.set_baseline(Some((h - l.size().h) / 2.0 + l.baseline()));
    c.clamp(size(m + MARK_GAP + l.size().w.ceil(), h))
}
/// Draws the label and returns where the mark goes: next to the first line.
fn paint_marked<S: 'static>(cx: &mut PaintCx<S>, label: &str) -> Rect {
    let (b, m) = (cx.bounds(), mark_size(cx.env()));
    let mut y = b.center().y;
    if !label.is_empty() {
        let l = cx.text(label, &label_style(cx.env()), label_options(b.w - m - MARK_GAP));
        let top = b.center().y - l.size().h / 2.0;
        y = top + l.size().h / l.line_count().max(1) as f32 / 2.0;
        let c = cx.env().label();
        cx.scene.text(&l, pt(b.x + m + MARK_GAP, top), c);
    }
    let snap = cx.scale_factor();
    rect(b.x, ((y - m / 2.0) * snap).round() / snap, m, m)
}
const MARK_GAP: f32 = 7.0;

/// The box or circle behind a mark. `on` is how much of it is filled.
fn paint_well<S: 'static>(cx: &mut PaintCx<S>, r: Rect, radius: f32, on: f32, press: f32, hover: f32) {
    let env = cx.env().clone();
    let k = &env.theme.colors;
    cx.scene.fill(r, radius, k.tertiary_fill.mix(k.fill, press.max(hover * 0.5)));
    let edge = if env.theme.increase_contrast { env.label() } else { Emphasis::Tertiary.color(&env) };
    cx.scene.stroke(r, radius, 1.0, edge.fade(1.0 - on.min(1.0)));
    let tint = env.tint.lighten(press * 0.14);
    if on > 0.0 {
        // Grows from the middle, already covering half when it appears.
        let k = 0.5 + 0.5 * on;
        cx.scene.fill(r.scale_centered(k, k), radius * k, tint);
    }
    if let Some(c) = env.on_own_tint() {
        cx.scene.stroke(r, radius, 1.0, c.fade(0.85));
    }
}
/// Selects something that takes effect later, or one of several independent options.
/// Create one with [`checkbox`].
#[must_use]
pub struct Checkbox<S: 'static> {
    label: String,
    on: Binding<S, bool>,
    mixed: bool,
    show_label: bool,
}

/// A checkbox followed by its label.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { remember: bool }
/// # impl App { fn select_all(&mut self, _: bool) {} }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # let (some, all) = (true, false);
/// # show(
/// checkbox("Remember me", bind!(app.remember))
/// # ); show(
/// // A parent of several others:
/// checkbox("Select all", all).mixed(some && !all).on_change(|app: &mut App, on, _| app.select_all(on))
/// # );
/// # }
/// ```
pub fn checkbox<S: 'static>(label: impl Into<String>, on: impl Into<Binding<S, bool>>) -> Checkbox<S> {
    Checkbox { label: label.into(), on: on.into(), mixed: false, show_label: true }
}
impl_view!(Checkbox<S>);

impl<S: 'static> Checkbox<S> {
    /// Runs after the user checked or cleared it.
    pub fn on_change(mut self, f: impl Fn(&mut S, bool, &mut Cx) + 'static) -> Self {
        also(&mut self.on, f);
        self
    }
    /// Shows a dash, for when only some of what the box stands for is on. Clicking a
    /// mixed box turns it on.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }
    /// Shows only the box. Screen readers still say the label.
    pub fn hide_label(mut self) -> Self {
        self.show_label = false;
        self
    }
    fn label(&self) -> &str {
        if self.show_label { &self.label } else { "" }
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct CheckState {
    press: PressState,
    fill: Animated<f32>,
    check: Animated<f32>,
    dash: Animated<f32>,
}

impl<S: 'static> Widget<S> for Checkbox<S> {
    type State = CheckState;

    fn layout(&mut self, _: &mut CheckState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        layout_marked(cx, self.label(), c)
    }

    fn paint(&mut self, st: &mut CheckState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.press.animate(cx);
        let (check, dash) = (self.on.value && !self.mixed, self.mixed);
        let fill = cx.animate(&mut st.fill, (check || dash) as u8 as f32, Spring::SNAPPY);
        let check = cx.animate(&mut st.check, check as u8 as f32, Spring::SMOOTH);
        let dash = cx.animate(&mut st.dash, dash as u8 as f32, Spring::SMOOTH);

        cx.scene.push_opacity(dim(cx.env()));
        let r = paint_marked(cx, self.label());
        cx.scene.push_transform(1.0 - cx.swell(press) * 0.08, r.center(), Point::ZERO);
        let radius = r.w * 0.31;
        paint_well(cx, r, radius, fill.max(0.0), press, hover);
        let ink = cx.env().on_tint();
        for (icon, shown) in [(icons::CHECK, check), (icons::MINUS, dash)] {
            // The stroke is revealed from left to right, as if it were drawn.
            let mark = r.scale_centered(0.74, 0.74);
            cx.scene.push_clip(rect(r.x, r.y, r.w * shown, r.h), 0.0);
            if shown > 0.01 {
                cx.scene.icon(icon, mark, 3.6, ink);
            }
            cx.scene.pop_clip();
        }
        cx.scene.pop_transform();
        cx.scene.pop_opacity();
        cx.focus_ring(r, radius);
    }

    fn event(&mut self, st: &mut CheckState, cx: &mut EventCx<S>, e: &Event) {
        if st.press.event(cx, e)
            && let Some(set) = &self.on.set
        {
            let on = self.mixed || !self.on.value;
            cx.change(set, on);
            (self.on.value, self.mixed) = (on, false);
        }
    }

    fn access(&self, _: &CheckState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::CheckBox, self.label.clone());
        n.set_toggled(if self.mixed { Toggled::Mixed } else { self.on.value.into() });
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

// ---- radio buttons -----------------------------------------------------------

/// Selects one of a few options that are all visible. Create one with [`radio_group`].
#[must_use]
pub struct RadioGroup<S: 'static, T> {
    options: Vec<Choice<T>>,
    selected: Binding<S, T>,
    label: String,
    horizontal: bool,
}

/// Radio buttons, one for each option. The arrow keys move the selection.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { plan: Plan }
/// # #[derive(Clone, PartialEq)]
/// # enum Plan { Free, Team }
/// # fn view(app: &App) -> impl View<App> {
/// radio_group([(Plan::Free, "Free"), (Plan::Team, "Team")], bind!(app.plan)).label("Plan")
/// # }
/// ```
pub fn radio_group<S: 'static, T: Clone + PartialEq + 'static>(
    options: impl IntoIterator<Item = impl Into<Choice<T>>>,
    selected: impl Into<Binding<S, T>>,
) -> RadioGroup<S, T> {
    RadioGroup {
        options: options.into_iter().map(Into::into).collect(),
        selected: selected.into(),
        label: String::new(),
        horizontal: false,
    }
}

impl<S: 'static, T: Clone + PartialEq + 'static> RadioGroup<S, T> {
    /// Runs after the user chose another option.
    pub fn on_change(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        also(&mut self.selected, f);
        self
    }
    /// Names the group for screen readers.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// Puts the options next to each other.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
}
impl<S: 'static, T: Clone + PartialEq + 'static> View<S> for RadioGroup<S, T> {
    fn el(self) -> El<S> {
        let choices = Choices::new(self.options, self.selected);
        El::new(Radios { choices, label: self.label, horizontal: self.horizontal })
    }
}

struct Radios<S: 'static> {
    choices: Choices<S>,
    label: String,
    horizontal: bool,
}
impl<S: 'static> Widget<S> for Radios<S> {
    type State = ();

    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        let group = cx.id();
        let radios: Vec<_> = (0..self.choices.len())
            .map(|i| El::new(Radio { index: i, choices: self.choices.clone() }).key((group, i)))
            .collect();
        cx.children.push(if self.horizontal { row(radios).gap(18.0).el() } else { column(radios).gap(5.0).el() });
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        self.choices.key_event(cx, e, true);
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(Role::RadioGroup, self.label.clone()))
    }
}

struct Radio<S: 'static> {
    index: usize,
    choices: Choices<S>,
}
impl<S: 'static> Widget<S> for Radio<S> {
    type State = CheckState;

    fn layout(&mut self, _: &mut CheckState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        layout_marked(cx, &self.choices.items[self.index].0, c)
    }
    fn paint(&mut self, st: &mut CheckState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.press.animate(cx);
        let on = self.choices.selected == Some(self.index);
        let fill = cx.animate(&mut st.fill, on as u8 as f32, Spring::SNAPPY);
        let dot = cx.animate(&mut st.check, on as u8 as f32, Spring::BOUNCY);

        cx.scene.push_opacity(dim(cx.env()));
        let r = paint_marked(cx, &self.choices.items[self.index].0);
        cx.scene.push_transform(1.0 - cx.swell(press) * 0.08, r.center(), Point::ZERO);
        paint_well(cx, r, r.w / 2.0, fill.max(0.0), press, hover);
        if dot > 0.0 {
            let ink = cx.env().on_tint();
            cx.scene.fill(r.scale_centered(0.38 * dot, 0.38 * dot), Corners::CAPSULE, ink);
        }
        cx.scene.pop_transform();
        cx.scene.pop_opacity();
        cx.focus_ring(r, r.w / 2.0);
    }
    fn event(&mut self, st: &mut CheckState, cx: &mut EventCx<S>, e: &Event) {
        if st.press.event(cx, e) {
            self.choices.pick(cx, self.index);
            cx.focus();
        }
    }
    fn access(&self, _: &CheckState, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(self.choices.access(cx, self.index))
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.choices.is_tab_stop(self.index)
    }
}
