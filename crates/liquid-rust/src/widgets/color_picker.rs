//! Choosing colours.

use std::rc::Rc;

use super::badge::also;
use super::button::paint_quiet;
use super::menu::on_new_surface;
use super::modifiers::EnvMod;
use crate::words::tr;
use crate::{
    AccessCx, Align, Animated, Binding, BuildCx, Color, Constraints, Corners, Cx, Decor, El, Env, Event, EventCx,
    GlassKind, Gradient, GradientKind, Key, KeyEvent, LayoutCx, Local, Locale, NamedKey, OnChange, Overlay, PaintCx,
    Point, PointerButton, PressState, Rect, Scene, Size, Spring, TextOptions, TextStyle, View, Widget, column, pt,
    rect, row, size, view::wrap, with_state,
};

/// Names of the parts of a colour picker for screen readers.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorNames {
    /// The area for saturation and brightness.
    pub shades: String,
    /// The hue slider.
    pub hue: String,
    /// The opacity slider.
    pub opacity: String,
    /// The field with the hex code.
    pub code: String,
    /// The ready-made colours.
    pub swatches: String,
}
impl Default for ColorNames {
    fn default() -> Self {
        ColorNames {
            shades: tr("Saturation and brightness"),
            hue: tr("Hue"),
            opacity: tr("Opacity"),
            code: tr("Hex code"),
            swatches: tr("Swatches"),
        }
    }
}

/// Edits a colour in place. Create one with [`color_panel`].
#[must_use]
pub struct ColorPanel<S: 'static> {
    value: Binding<S, Color>,
    opacity: bool,
    swatches: Option<Vec<Color>>,
    names: Rc<ColorNames>,
}
/// An area for saturation and brightness, a slider for hue, a field for hex codes and a
/// set of swatches. [`with_opacity`](ColorPanel::with_opacity) adds a slider for opacity.
/// [`color_well`] shows the same in a popover.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { ink: Color }
/// # fn view(app: &App) -> impl View<App> {
/// color_panel(bind!(app.ink)).with_opacity().swatches([Color::BLACK, Color::hex(0xFF2D55)])
/// # }
/// ```
pub fn color_panel<S: 'static>(value: impl Into<Binding<S, Color>>) -> ColorPanel<S> {
    ColorPanel { value: value.into(), opacity: false, swatches: None, names: Rc::default() }
}

/// Shows a colour and opens a panel to change it. Create one with [`color_well`].
#[must_use]
pub struct ColorWell<S: 'static> {
    panel: ColorPanel<S>,
    label: String,
}
/// A small field in the chosen colour. Pressing it opens a [`color_panel`].
///
/// ```
/// # use liquid_rust::*;
/// # struct App { theme_color: Color }
/// # fn view(app: &App) -> impl View<App> {
/// color_well(bind!(app.theme_color)).label("Theme colour")
/// # }
/// ```
pub fn color_well<S: 'static>(value: impl Into<Binding<S, Color>>) -> ColorWell<S> {
    ColorWell { panel: color_panel(value), label: String::new() }
}

impl<S: 'static> ColorPanel<S> {
    /// Runs when the user changes the colour.
    pub fn on_change(mut self, f: impl Fn(&mut S, Color, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// Lets the user make the colour translucent.
    pub fn with_opacity(mut self) -> Self {
        self.opacity = true;
        self
    }
    /// Replaces the ready-made colours. An empty list removes them.
    pub fn swatches(mut self, c: impl Into<Vec<Color>>) -> Self {
        self.swatches = Some(c.into());
        self
    }
    /// Replaces the names screen readers use.
    pub fn names(mut self, n: impl Into<Rc<ColorNames>>) -> Self {
        self.names = n.into();
        self
    }
}
impl<S: 'static> ColorWell<S> {
    /// Runs when the user changes the colour.
    pub fn on_change(mut self, f: impl Fn(&mut S, Color, &mut Cx) + 'static) -> Self {
        self.panel = self.panel.on_change(f);
        self
    }
    /// What screen readers call the well.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// Lets the user make the colour translucent.
    pub fn with_opacity(mut self) -> Self {
        self.panel.opacity = true;
        self
    }
    /// Replaces the ready-made colours. An empty list removes them.
    pub fn swatches(mut self, c: impl Into<Vec<Color>>) -> Self {
        self.panel = self.panel.swatches(c);
        self
    }
    /// Replaces the names screen readers use.
    pub fn names(mut self, n: impl Into<Rc<ColorNames>>) -> Self {
        self.panel = self.panel.names(n);
        self
    }
}

/// `#RRGGBB`, with two more digits if the colour is translucent.
fn hex(c: Color) -> String {
    let a = (c.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 255 { c.to_hex() } else { format!("{}{a:02X}", c.to_hex()) }
}
/// What people call the colour, or one that looks much like it, such as "Dark green". For
/// labels, so that screen readers do not have to spell out a code. The names are among the
/// [words](crate::BUILT_IN_WORDS) that can be translated.
///
/// ```
/// use liquid_rust::{Color, color_name};
///
/// assert_eq!(color_name(Color::hex(0xFF3B30)), "Red");
/// ```
pub fn color_name(c: Color) -> String {
    const NAMES: [(&str, u32); 39] = [
        ("Black", 0x000000),
        ("Dark grey", 0x595959),
        ("Grey", 0x8E8E93),
        ("Light grey", 0xCACACE),
        ("White", 0xFFFFFF),
        ("Dark red", 0x8B0000),
        ("Red", 0xFF3B30),
        ("Orange", 0xFF9500),
        ("Dark brown", 0x5C4033),
        ("Brown", 0xA2845E),
        ("Beige", 0xF0E4C8),
        ("Yellow", 0xFFCC00),
        ("Light yellow", 0xFFF59D),
        ("Olive", 0x808000),
        ("Dark green", 0x145A32),
        ("Green", 0x34C759),
        ("Light green", 0xA5E8A0),
        ("Mint", 0x3FD4CC),
        ("Teal", 0x30B0C7),
        ("Cyan", 0x32ADE6),
        ("Light blue", 0xADD8F5),
        ("Blue", 0x007AFF),
        ("Dark blue", 0x0B2A6B),
        ("Indigo", 0x5856D6),
        ("Purple", 0xAF52DE),
        ("Lavender", 0xCDB8F2),
        ("Pink", 0xFF2D6A),
        ("Light pink", 0xFFB6C8),
        // Others that people call the same.
        ("Teal", 0x40C8E0),
        ("Cyan", 0x64D2FF),
        ("Red", 0xD00000),
        ("Red", 0xFF0000),
        ("Yellow", 0xFFFF00),
        ("Green", 0x008A00),
        ("Green", 0x00FF00),
        ("Blue", 0x0000FF),
        ("Purple", 0x800080),
        ("Pink", 0xFF69B4),
        ("Brown", 0x8B4513),
    ];
    let lab = oklab(c);
    let away = |hex: u32| -> f32 { oklab(Color::hex(hex)).iter().zip(lab).map(|(a, b)| (a - b).powi(2)).sum() };
    let near = NAMES.iter().min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
    tr(near.map_or("", |n| n.0))
}
/// Lightness and two axes of colour, in which equal distances look about equal.
fn oklab(c: Color) -> [f32; 3] {
    let [r, g, b] = [c.r, c.g, c.b].map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
    let l = (0.41222 * r + 0.53633 * g + 0.05145 * b).cbrt();
    let m = (0.2119 * r + 0.6807 * g + 0.1074 * b).cbrt();
    let s = (0.0883 * r + 0.28172 * g + 0.62998 * b).cbrt();
    [
        0.21045 * l + 0.79362 * m - 0.00407 * s,
        1.978 * l - 2.42859 * m + 0.45059 * s,
        0.0259 * l + 0.78277 * m - 0.80868 * s,
    ]
}
fn close(a: Color, b: Color) -> bool {
    // Apps may store colours with eight bits.
    a.to_array().iter().zip(b.to_array()).all(|(a, b)| (a - b).abs() < 0.0045)
}
/// Turns NaN and values out of range into something that can be drawn.
fn clean(c: Color) -> Color {
    let f = |v: f32| v.clamp(0.0, 1.0).max(0.0);
    Color::rgba(f(c.r), f(c.g), f(c.b), f(c.a))
}

/// Shows through translucent colours.
fn checkerboard(scene: &mut Scene, r: Rect, radius: f32, side: f32) {
    scene.fill(r, radius, Color::WHITE);
    scene.push_clip(r, radius);
    let (cols, rows) = ((r.w / side).ceil() as i32, (r.h / side).ceil() as i32);
    for row in 0..rows {
        for col in (row % 2..cols).step_by(2) {
            let at = pt(r.x + col as f32 * side, r.y + row as f32 * side);
            scene.fill(Rect::from_origin_size(at, Size::square(side)), 0.0, Color::gray(0.80));
        }
    }
    scene.pop_clip();
}
/// A colour with a checkerboard behind it if needed and a fine line around it.
fn sample(scene: &mut Scene, r: Rect, radius: f32, c: Color, line: Color) {
    let radius = radius.min(r.h / 2.0);
    if c.a < 0.999 {
        checkerboard(scene, r, radius, 5.0);
    }
    scene.fill(r, radius, c);
    scene.stroke(r, radius, 1.0, line);
}

// ---- well --------------------------------------------------------------------

#[derive(Default)]
struct WellState {
    open: bool,
    press: PressState,
}
impl<S: 'static> View<S> for ColorWell<S> {
    fn el(self) -> El<S> {
        let value = clean(self.panel.value.value);
        El::new(Well { value, panel: Some(self.panel), label: self.label })
    }
}
struct Well<S: 'static> {
    value: Color,
    panel: Option<ColorPanel<S>>,
    label: String,
}
impl<S: 'static> Widget<S> for Well<S> {
    type State = WellState;
    fn build(&mut self, st: &mut WellState, cx: &mut BuildCx<S>) {
        st.open &= !cx.is_disabled();
        if let Some(p) = self.panel.take().filter(|_| st.open) {
            let panel = p.padding(14.0).decor(Decor::new(24.0).glass(GlassKind::Panel));
            cx.overlay(Overlay::new(wrap(panel, EnvMod(Rc::new(on_new_surface)))));
        }
    }
    fn layout(&mut self, _: &mut WellState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let h = cx.env().size.height();
        c.clamp(size((h * 1.5).round(), h))
    }
    fn paint(&mut self, st: &mut WellState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.press.animate(cx);
        let env = cx.env().clone();
        let (r, k) = (cx.bounds(), &env.theme.colors);
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        cx.scene.push_transform(1.0 - 0.04 * press, r.center(), Point::ZERO);
        paint_quiet(cx, r, r.h / 2.0, press, hover);
        let inner = r.expand(-(r.h * 0.12).round());
        sample(cx.scene, inner, inner.h / 2.0, self.value, k.separator);
        cx.scene.pop_transform();
        cx.scene.pop_opacity();
        cx.focus_ring(r, r.h / 2.0);
    }
    fn event(&mut self, st: &mut WellState, cx: &mut EventCx<S>, e: &Event) {
        if let Event::OverlayDismissed(_) = e {
            st.open = false;
            cx.request_rebuild();
        } else if st.press.event(cx, e) {
            st.open = true;
            cx.focus();
            cx.request_rebuild();
        }
    }
    fn access(&self, st: &WellState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::ColorWell, self.label.clone());
        n.set_value(hex(self.value));
        n.set_description(color_name(self.value));
        n.set_expanded(st.open);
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

// ---- panel -------------------------------------------------------------------

/// The colour as the sliders see it. Kept apart from the app's value, because black
/// has no hue and grey no saturation, but the sliders must not jump because of that.
#[derive(Clone, Copy)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
    a: f32,
    /// What the app was told last.
    sent: Color,
}
impl Hsv {
    fn new(c: Color) -> Self {
        let (h, s, v) = c.to_hsv();
        Hsv { h, s, v, a: c.a, sent: c }
    }
    fn set(&mut self, c: Color) {
        let old = *self;
        *self = Hsv::new(c);
        if self.v <= 0.0 {
            self.s = old.s;
        }
        if self.s <= 0.0 || self.v <= 0.0 {
            self.h = old.h;
        }
    }
    fn color(&self) -> Color {
        Color::from_hsv(self.h, self.s, self.v).alpha(self.a)
    }
}

/// What all parts of a panel share.
struct Shared<S: 'static> {
    hsv: Local<Hsv>,
    set: Option<OnChange<S, Color>>,
    names: Rc<ColorNames>,
    opacity: bool,
}
type Handle<S> = Rc<Shared<S>>;
impl<S: 'static> Shared<S> {
    fn get(&self) -> Hsv {
        self.hsv.get()
    }
    fn send(&self, cx: &mut EventCx<S>, change: impl FnOnce(&mut Hsv)) {
        let c = {
            let mut p = self.hsv.borrow_mut();
            change(&mut p);
            p.sent = p.color();
            p.sent
        };
        if let Some(set) = &self.set {
            cx.change(set, c);
        }
        cx.request_rebuild();
    }
    /// Takes over a complete colour, from a swatch or a code.
    fn choose(&self, cx: &mut EventCx<S>, c: Color) {
        let keep = self.opacity;
        self.send(cx, |p| p.set(if keep { c } else { c.alpha(p.a) }));
    }
}

const WIDTH: f32 = 232.0;

impl<S: 'static> View<S> for ColorPanel<S> {
    fn el(self) -> El<S> {
        let ColorPanel { value: Binding { value, set }, opacity, swatches, names } = self;
        let value = clean(value);
        with_state(
            move || Hsv::new(value),
            move |hsv| {
                if !close(hsv.borrow().sent, value) {
                    hsv.borrow_mut().set(value);
                }
                let h: Handle<S> = Rc::new(Shared { hsv: hsv.clone(), set, names, opacity });
                let code = row((El::new(Preview(value)), El::new(Code(h.clone())).flex(1.0))).gap(10.0);
                let parts = column((
                    El::new(Shades(h.clone())),
                    El::new(Track { h: h.clone(), alpha: false }),
                    opacity.then(|| El::new(Track { h: h.clone(), alpha: true })),
                    code,
                    El::new(Swatches { h, colors: swatches }),
                ))
                .gap(12.0)
                .items(Align::Stretch);
                El::with_children(Natural, vec![parts.el()])
            },
        )
    }
}
/// As wide as a panel usually is, or as it is told to be.
struct Natural;
impl<S: 'static> Widget<S> for Natural {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let w = c.clamp(size(WIDTH, 0.0)).w;
        cx.layout_child(0, Constraints::new(size(w, c.min.h), size(w, c.max.h)))
    }
}

/// The round handle on an area or slider, filled with the colour beneath it.
fn knob<S: 'static>(cx: &mut PaintCx<S>, at: Point, d: f32, press: f32, c: Color) {
    let r = Rect::from_center_size(at, Size::square(d * (1.0 + 0.18 * press)));
    cx.scene.shadow(r, Corners::CAPSULE, 3.0, pt(0.0, 1.0), Color::black(0.35), false);
    cx.scene.fill(r, Corners::CAPSULE, Color::WHITE);
    cx.scene.fill(r.expand(-d * 0.14), Corners::CAPSULE, c.alpha(1.0));
}
/// Arrow keys as a direction, larger with Shift.
fn arrows(k: &KeyEvent) -> Option<Point> {
    if k.mods.ctrl || k.mods.alt || k.mods.meta {
        return None;
    }
    let d = if k.mods.shift { 0.1 } else { 0.01 };
    match k.key {
        Key::Named(NamedKey::ArrowLeft) => Some(pt(-d, 0.0)),
        Key::Named(NamedKey::ArrowRight) => Some(pt(d, 0.0)),
        Key::Named(NamedKey::ArrowUp) => Some(pt(0.0, d)),
        Key::Named(NamedKey::ArrowDown) => Some(pt(0.0, -d)),
        _ => None,
    }
}
/// The position in `r` in unit coordinates.
fn within(r: Rect, p: Point) -> Point {
    pt(((p.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0), ((p.y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0))
}

/// Saturation from left to right, brightness from bottom to top.
struct Shades<S: 'static>(Handle<S>);
impl<S: 'static> Shades<S> {
    fn pick(&self, cx: &mut EventCx<S>, p: Point) {
        let u = within(cx.bounds(), p);
        self.0.send(cx, |c| (c.s, c.v) = (u.x, 1.0 - u.y));
    }
    fn step(&self, cx: &mut EventCx<S>, d: Point) {
        self.0.send(cx, |c| (c.s, c.v) = ((c.s + d.x).clamp(0.0, 1.0), (c.v + d.y).clamp(0.0, 1.0)));
    }
}
impl<S: 'static> Widget<S> for Shades<S> {
    type State = Animated<f32>;
    fn layout(&mut self, _: &mut Animated<f32>, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(size(WIDTH, 148.0))
    }
    fn paint(&mut self, st: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        let held = cx.has_pointer();
        let press = cx.animate(st, held as u8 as f32, Spring::SNAPPY);
        let (r, p) = (cx.bounds(), self.0.get());
        let radius = 13.0;
        // White to the hue, then darkened: exactly what the formula for HSV says.
        cx.scene.fill(r, radius, Gradient::horizontal(&[Color::WHITE, Color::from_hsv(p.h, 1.0, 1.0)]));
        cx.scene.fill(r, radius, Gradient::vertical(&[Color::black(0.0), Color::BLACK]));
        let line = cx.theme().colors.separator;
        cx.scene.stroke(r, radius, 1.0, line);
        let d = 20.0;
        // The handle stays inside, so the last few pixels all mean "the end".
        let at = pt(r.x + p.s * r.w, r.y + (1.0 - p.v) * r.h);
        let i = r.expand(-d * 0.35);
        let at = pt(at.x.clamp(i.x, i.right().max(i.x)), at.y.clamp(i.y, i.bottom().max(i.y)));
        knob(cx, at, d, press, p.color());
        cx.focus_ring(r, radius);
    }
    fn event(&mut self, _: &mut Animated<f32>, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.focus();
                cx.lock_pointer();
                cx.stop();
                self.pick(cx, p.pos);
            }
            Event::PointerMove(p) if cx.has_pointer() => self.pick(cx, p.pos),
            Event::KeyDown(k) => {
                if let Some(d) = arrows(k) {
                    cx.stop();
                    self.step(cx, d);
                }
            }
            Event::Increment => self.step(cx, pt(0.0, 0.05)),
            Event::Decrement => self.step(cx, pt(0.0, -0.05)),
            _ => {}
        }
    }
    fn access(&self, _: &Animated<f32>, cx: &AccessCx) -> Option<accesskit::Node> {
        let p = self.0.get();
        let mut n = cx.node(accesskit::Role::Slider, self.0.names.shades.clone());
        let l = Locale::shared();
        n.set_value(format!("{}, {}", l.percent(p.s as f64), l.percent(p.v as f64)));
        n.add_action(accesskit::Action::Increment);
        n.add_action(accesskit::Action::Decrement);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// The slider for hue or opacity.
struct Track<S: 'static> {
    h: Handle<S>,
    alpha: bool,
}
impl<S: 'static> Track<S> {
    /// Between 0 and 1.
    fn value(&self) -> f32 {
        let p = self.h.get();
        if self.alpha { p.a } else { p.h / 360.0 }
    }
    fn set(&self, cx: &mut EventCx<S>, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.h.send(cx, |p| {
            if self.alpha {
                p.a = v;
            } else {
                // Not quite a full turn, which would be the same as none.
                p.h = v * 359.99;
            }
        });
    }
    /// Where the middle of the handle can be.
    fn way(r: Rect) -> Rect {
        rect(r.x + r.h / 2.0, r.y, (r.w - r.h).max(1.0), r.h)
    }
}
impl<S: 'static> Widget<S> for Track<S> {
    type State = Animated<f32>;
    fn layout(&mut self, _: &mut Animated<f32>, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(size(WIDTH, 18.0))
    }
    fn paint(&mut self, st: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        let held = cx.has_pointer();
        let press = cx.animate(st, held as u8 as f32, Spring::SNAPPY);
        let (r, p) = (cx.bounds(), self.h.get());
        let bar = r.expand_xy(0.0, -2.0);
        // Colours line up with the middle of the handle at both ends.
        let inset = r.h / 2.0 / r.w.max(1.0);
        let kind = GradientKind::Linear { start: pt(inset, 0.0), end: pt(1.0 - inset, 0.0) };
        let solid = p.color().alpha(1.0);
        let (colors, here) = if self.alpha {
            checkerboard(cx.scene, bar, bar.h / 2.0, bar.h / 2.0);
            let paper = Color::gray(0.9);
            (vec![solid.alpha(0.0), solid], paper.mix(solid, p.a))
        } else {
            let hues = (0..=6).map(|i| Color::from_hsv(i as f32 * 60.0, 1.0, 1.0)).collect();
            (hues, Color::from_hsv(p.h, 1.0, 1.0))
        };
        cx.scene.fill(bar, Corners::CAPSULE, Gradient { kind, ..Gradient::horizontal(&colors) });
        let line = cx.theme().colors.separator;
        cx.scene.stroke(bar, Corners::CAPSULE, 1.0, line);
        let way = Track::<S>::way(r);
        knob(cx, pt(way.x + way.w * self.value(), r.center().y), r.h + 2.0, press, here);
        cx.focus_ring(bar, bar.h / 2.0);
    }
    fn event(&mut self, _: &mut Animated<f32>, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            return;
        }
        let at = |cx: &EventCx<S>, p| within(Track::<S>::way(cx.bounds()), p).x;
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.focus();
                cx.lock_pointer();
                cx.stop();
                self.set(cx, at(cx, p.pos));
            }
            Event::PointerMove(p) if cx.has_pointer() => self.set(cx, at(cx, p.pos)),
            Event::KeyDown(k) => {
                let to = match (&k.key, arrows(k)) {
                    (_, Some(d)) => self.value() + d.x + d.y,
                    (Key::Named(NamedKey::Home), _) => 0.0,
                    (Key::Named(NamedKey::End), _) => 1.0,
                    _ => return,
                };
                cx.stop();
                self.set(cx, to);
            }
            Event::Increment => self.set(cx, self.value() + 0.05),
            Event::Decrement => self.set(cx, self.value() - 0.05),
            Event::SetValue(v) => {
                let most = if self.alpha { 100.0 } else { 360.0 };
                if let Some(v) = Locale::shared().parse_number(v.trim_matches(|c| "%٪° ".contains(c))) {
                    self.set(cx, v as f32 / most);
                }
            }
            _ => {}
        }
    }
    fn access(&self, _: &Animated<f32>, cx: &AccessCx) -> Option<accesskit::Node> {
        let (label, most) = if self.alpha { (&self.h.names.opacity, 100.0) } else { (&self.h.names.hue, 360.0) };
        let v = (self.value() * most).round();
        let mut n = cx.node(accesskit::Role::Slider, label.clone());
        let l = Locale::shared();
        n.set_value(if self.alpha { l.percent(self.value() as f64) } else { l.plain(v) + "°" });
        n.set_numeric_value(v as f64);
        n.set_min_numeric_value(0.0);
        n.set_max_numeric_value(most as f64);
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

struct Preview(Color);
impl<S: 'static> Widget<S> for Preview {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(Size::square(32.0))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let (r, line) = (cx.bounds(), cx.theme().colors.separator);
        sample(cx.scene, r, r.h / 2.0, self.0, line);
    }
}

/// Shows the hex code. Typing replaces it as soon as enough digits are there.
struct Code<S: 'static>(Handle<S>);
#[derive(Default)]
struct CodeState {
    /// What has been typed, without `#`. `None` while showing the colour.
    typed: Option<String>,
}
impl<S: 'static> Code<S> {
    fn font(env: &Env) -> TextStyle {
        env.theme.typography.body.clone().size(env.size.font_size()).mono()
    }
    fn digits(&self) -> usize {
        if self.0.opacity { 8 } else { 6 }
    }
    fn current(&self) -> String {
        hex(self.0.get().color())
    }
    fn shown(&self, st: &CodeState) -> String {
        st.typed.as_ref().map_or_else(|| self.current(), |t| format!("#{t}"))
    }
    fn finish(&self, st: &mut CodeState, cx: &mut EventCx<S>) {
        if let Some(c) = st.typed.take().and_then(|t| Color::parse_hex(&t)) {
            self.0.choose(cx, c);
        }
        cx.request_frame();
    }
    fn key(&self, st: &mut CodeState, cx: &mut EventCx<S>, k: &KeyEvent) -> bool {
        if k.mods.command() {
            match &k.key {
                Key::Character(c) if c.eq_ignore_ascii_case("c") => {
                    let t = self.current();
                    cx.cx().set_clipboard(t);
                }
                Key::Character(c) if c.eq_ignore_ascii_case("v") => {
                    if let Some(c) = cx.cx().clipboard().and_then(|t| Color::parse_hex(&t)) {
                        st.typed = None;
                        self.0.choose(cx, c);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if k.mods.ctrl || k.mods.alt || k.mods.meta {
            return false;
        }
        match &k.key {
            Key::Named(NamedKey::Enter) => self.finish(st, cx),
            Key::Named(NamedKey::Escape) if st.typed.is_some() => st.typed = None,
            Key::Named(NamedKey::Backspace) => {
                let mut t = st.typed.take().unwrap_or_else(|| self.current()[1..].to_owned());
                t.pop();
                st.typed = Some(t);
            }
            Key::Character(c) => {
                let mut t = st.typed.take().unwrap_or_default();
                if t.len() >= self.digits() {
                    t.clear();
                }
                t.extend(c.chars().filter(char::is_ascii_hexdigit).map(|c| c.to_ascii_uppercase()));
                t.truncate(self.digits());
                if t.len() >= 6
                    && let Some(c) = Color::parse_hex(&t)
                {
                    self.0.choose(cx, c);
                }
                st.typed = Some(t);
            }
            _ => return false,
        }
        cx.request_frame();
        true
    }
}
impl<S: 'static> Widget<S> for Code<S> {
    type State = CodeState;
    fn build(&mut self, st: &mut CodeState, cx: &mut BuildCx<S>) {
        if cx.is_disabled() {
            // What was only half typed cannot be finished.
            st.typed = None;
        }
    }
    fn layout(&mut self, _: &mut CodeState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(size(c.biggest_or(size(120.0, 0.0)).w, cx.env().size.height()))
    }
    fn paint(&mut self, st: &mut CodeState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        if env.disabled {
            // Nobody is going to finish it.
            st.typed = None;
        }
        let (r, k) = (cx.bounds(), &env.theme.colors);
        cx.scene.fill(r, Corners::CAPSULE, k.tertiary_fill);
        if env.theme.increase_contrast {
            cx.scene.stroke(r, Corners::CAPSULE, 1.0, k.tertiary_label);
        }
        let text = self.shown(st);
        let pad = env.size.padding();
        let l = cx.text(&text, &Code::<S>::font(&env), TextOptions::single_line((r.w - pad * 2.0).max(0.0)));
        let at = pt(r.x + pad, r.center().y - l.size().h / 2.0);
        let selected = cx.is_focused() && st.typed.is_none();
        if selected {
            // Typing replaces everything, so show it as selected.
            let mark = rect(at.x - 2.0, r.center().y - l.size().h / 2.0, l.size().w + 4.0, l.size().h);
            cx.scene.fill(mark, 4.0, env.tint.alpha(0.28));
        } else if cx.is_focused() {
            let x = at.x + l.size().w + 1.0;
            cx.scene.fill(rect(x, r.center().y - 8.0, 2.0, 16.0), 1.0, env.tint);
        }
        cx.scene.text(&l, at, env.label());
        cx.focus_ring(r, r.h / 2.0);
    }
    fn event(&mut self, st: &mut CodeState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.focus();
                cx.stop();
            }
            Event::KeyDown(k) => {
                if self.key(st, cx, k) {
                    cx.stop();
                }
            }
            Event::FocusOut => self.finish(st, cx),
            Event::SetValue(v) => {
                if let Some(c) = Color::parse_hex(v) {
                    self.0.choose(cx, c);
                }
            }
            _ => {}
        }
    }
    fn access(&self, st: &CodeState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::TextInput, self.0.names.code.clone());
        n.set_value(self.shown(st));
        n.add_action(accesskit::Action::SetValue);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, _: &CodeState) -> Option<crate::Cursor> {
        Some(crate::Cursor::Text)
    }
}

/// Ready-made colours. One Tab stop; the arrow keys go from colour to colour.
struct Swatches<S: 'static> {
    h: Handle<S>,
    colors: Option<Vec<Color>>,
}
const COLUMNS: usize = 8;
impl<S: 'static> Widget<S> for Swatches<S> {
    type State = usize;
    fn build(&mut self, _: &mut usize, cx: &mut BuildCx<S>) {
        let k = &cx.theme().colors;
        let (dark, light) = (Color::gray(0.35), Color::gray(0.68));
        let colors = self.colors.get_or_insert_with(|| {
            let bright = [k.red, k.orange, k.yellow, k.green, k.mint, k.teal, k.cyan, k.blue];
            bright
                .into_iter()
                .chain([k.indigo, k.purple, k.pink, k.brown, Color::BLACK, dark, light, Color::WHITE])
                .collect()
        });
        let now = self.h.get().color();
        cx.children.extend(colors.iter().map(|c| {
            let color = clean(*c);
            El::new(Swatch { h: self.h.clone(), color, selected: close(color.alpha(now.a), now) })
        }));
    }
    fn layout(&mut self, st: &mut usize, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let n = cx.child_count();
        *st = (*st).min(n.saturating_sub(1));
        let w = c.clamp(size(WIDTH, 0.0)).w;
        let d = ((w + 8.0) / COLUMNS as f32 - 8.0).clamp(0.0, 26.0);
        // Spread out from edge to edge.
        let step = pt((w - d) / (COLUMNS - 1) as f32, d + 8.0);
        for i in 0..n {
            cx.layout_child(i, Constraints::tight(Size::square(d)));
            cx.place_child(i, pt((i % COLUMNS) as f32 * step.x, (i / COLUMNS) as f32 * step.y));
        }
        c.clamp(size(w, (n.div_ceil(COLUMNS) as f32 * step.y - 8.0).max(0.0)))
    }
    fn paint(&mut self, st: &mut usize, cx: &mut PaintCx<S>) {
        cx.paint_children();
        if *st < cx.child_count() {
            let r = cx.child_bounds(*st);
            cx.focus_ring(r, r.h / 2.0);
        }
    }
    fn event(&mut self, st: &mut usize, cx: &mut EventCx<S>, e: &Event) {
        let Event::KeyDown(k) = e else { return };
        let colors = self.colors.as_deref().unwrap_or_default();
        let Some(last) = colors.len().checked_sub(1).filter(|_| !cx.is_disabled()) else { return };
        match k.key {
            Key::Named(NamedKey::ArrowLeft) => *st = st.saturating_sub(1),
            Key::Named(NamedKey::ArrowRight) => *st = (*st + 1).min(last),
            Key::Named(NamedKey::ArrowUp) if *st >= COLUMNS => *st -= COLUMNS,
            Key::Named(NamedKey::ArrowDown) if *st + COLUMNS <= last => *st += COLUMNS,
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) => {}
            Key::Named(NamedKey::Home) => *st = 0,
            Key::Named(NamedKey::End) => *st = last,
            _ if k.is_activation() => self.h.choose(cx, clean(colors[(*st).min(last)])),
            _ => return,
        }
        cx.stop();
        cx.request_frame();
    }
    fn access(&self, st: &usize, cx: &AccessCx) -> Option<accesskit::Node> {
        cx.set_active_child(*st);
        let any = self.colors.as_ref().is_some_and(|c| !c.is_empty());
        any.then(|| cx.node(accesskit::Role::ListBox, self.h.names.swatches.clone()))
    }
    fn focusable(&self) -> bool {
        self.colors.as_ref().is_some_and(|c| !c.is_empty())
    }
}
struct Swatch<S: 'static> {
    h: Handle<S>,
    color: Color,
    selected: bool,
}
impl<S: 'static> Widget<S> for Swatch<S> {
    type State = PressState;
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let k = cx.theme().colors.clone();
        let r = cx.bounds();
        cx.scene.push_transform(1.0 + 0.1 * hover - 0.12 * press, r.center(), Point::ZERO);
        if self.selected {
            cx.scene.stroke(r.expand(1.0), Corners::CAPSULE, 2.0, k.label.fade(0.75));
            sample(cx.scene, r.expand(-3.0), r.h, self.color, k.separator);
        } else {
            sample(cx.scene, r, r.h, self.color, k.separator);
        }
        cx.scene.pop_transform();
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if st.event(cx, e) {
            self.h.choose(cx, self.color);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::ListBoxOption, color_name(self.color));
        n.set_value(hex(self.color));
        n.set_selected(self.selected);
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
}
