//! Buttons.

use std::rc::Rc;

use super::dialog::Tooltip;
use super::scroll::rubber;
use crate::view::wrap;
use crate::{
    AccessCx, Action, Animated, BuildCx, Color, Constraints, Corners, Cursor, Cx, El, Event, EventCx, Glass,
    GlassStyle, Icon, Key, LayoutCx, Modifiers, NamedKey, PaintCx, Point, PointerButton, Rect, Shortcut, Size, Spring,
    TextOptions, TextStyle, Widget, pt, rect, size,
};

/// How much a button stands out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Clear glass with a label. Falls back to a plain fill when already on glass.
    #[default]
    Glass,
    /// Tinted glass, for the main action. In a sheet, the Enter key presses it, too, unless what
    /// has the focus uses that itself.
    Prominent,
    /// A quiet fill, for use on solid surfaces.
    Bordered,
    /// Only the label, in the tint colour.
    Plain,
}

/// Press feedback shared by everything that behaves like a button.
#[derive(Default)]
pub struct PressState {
    /// Whether the pointer or a key holds it down.
    pub pressed: bool,
    /// Where the pointer is while pressed, for the light inside the glass.
    pub at: Point,
    /// Follows `pressed`, from 0 to 1.
    pub press: Animated<f32>,
    /// Follows the pointer being over it, from 0 to 1.
    pub hover: Animated<f32>,
    /// Shows the press for a moment longer, because it was too short to be seen or came
    /// from the keyboard.
    flash: bool,
    /// Where the press began, and how far it has pulled the control along.
    from: Point,
    pull: Animated<Point>,
}
/// The part of the press feedback that has to be seen before it may go back.
const SEEN: f32 = 0.6;
impl PressState {
    /// Tracks a press. Returns `true` when the control was activated.
    pub fn event<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event) -> bool {
        if cx.is_disabled() {
            self.pressed = false;
            return false;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                self.pressed = true;
                (self.at, self.from) = (p.pos, p.pos);
                cx.capture_pointer();
                cx.core.soft_press = true;
                cx.stop();
                cx.request_frame();
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                // Leaving the control releases it; coming back presses it again.
                // Fingers are less exact, and cover what they press.
                let slack = if p.touch { 24.0 } else { 6.0 };
                self.pressed = cx.bounds().expand(slack).contains(p.pos);
                self.at = p.pos;
                cx.request_frame();
            }
            Event::PointerUp(_) if std::mem::take(&mut self.pressed) => {
                self.flash = self.press.value() < SEEN && !cx.theme().reduce_motion;
                cx.request_frame();
                return true;
            }
            Event::PointerCancel => {
                self.pressed = false;
                cx.request_frame();
            }
            Event::KeyDown(k) if k.is_activation() => {
                cx.stop();
                self.flash(cx, !k.repeat);
                return !k.repeat;
            }
            Event::Activate => {
                self.flash(cx, true);
                return true;
            }
            _ => {}
        }
        false
    }
    /// Lights up the control as if it had been pressed, in the middle.
    fn flash<S: 'static>(&mut self, cx: &mut EventCx<S>, on: bool) {
        if on && !cx.theme().reduce_motion {
            (self.flash, self.at) = (true, cx.bounds().center());
            cx.request_frame();
        }
    }
    /// Looks pressed from now on, but no longer follows the pointer.
    pub(crate) fn stay_pressed(&mut self) {
        (self.pressed, self.from) = (true, self.at);
    }
    /// How far the control follows a pointer that is dragged while it is pressed, in pixels.
    pub(crate) fn pull<S: 'static>(&mut self, cx: &mut PaintCx<S>) -> Point {
        let d = self.at - self.from;
        let far = d.length();
        if self.pressed && far > 0.0 {
            cx.animate(&mut self.pull, d * (rubber(far * 0.4, 5.0) / far), Spring::INTERACTIVE)
        } else {
            cx.animate(&mut self.pull, Point::ZERO, Spring::BOUNCY)
        }
    }
    /// Advances the feedback animations: `(press, hover)`, each from 0 to 1.
    pub fn animate<S: 'static>(&mut self, cx: &mut PaintCx<S>) -> (f32, f32) {
        let hovered = cx.is_hovered();
        let down = self.pressed || self.flash;
        let spring = if down { Spring::QUICK } else { Spring::BOUNCY };
        let p = cx.animate(&mut self.press, down as u8 as f32, spring);
        if self.flash && p >= SEEN {
            self.flash = false;
            cx.request_frame();
        }
        let h = cx.animate(&mut self.hover, hovered as u8 as f32, Spring::QUICK);
        (p, h)
    }
    /// Glass swells under the finger, and stretches like a drop when it is pulled. Returns the
    /// shape it has now, to be drawn with a transform that the caller takes back.
    pub(crate) fn push_drop<S: 'static>(&mut self, cx: &mut PaintCx<S>, r: Rect, press: f32) -> Rect {
        let pull = self.pull(cx);
        let grow = 1.0 + cx.swell(press) * (3.0 / r.w.max(r.h)).min(0.05);
        cx.scene.push_transform(grow, r.center(), pull * 0.4);
        let long = pull * 0.6;
        rect(r.x + long.x.min(0.0), r.y + long.y.min(0.0), r.w + long.x.abs(), r.h + long.y.abs())
            .expand_xy(-0.2 * long.y.abs(), -0.2 * long.x.abs())
    }
}

/// The quiet fill behind controls that can be pressed, such as bordered buttons and pickers.
pub(crate) fn paint_quiet<S: 'static>(cx: &mut PaintCx<S>, r: Rect, radius: f32, press: f32, hover: f32) {
    let t = cx.env().theme.clone();
    let k = &t.colors;
    cx.scene.fill(r, radius, k.tertiary_fill.mix(k.fill, hover * 0.4 + press * 0.6));
    if t.increase_contrast {
        cx.scene.stroke(r, radius, 1.0, k.tertiary_label);
    }
}

/// Performs an action. Create one with [`button`] or [`icon_button`].
#[must_use]
pub struct Button<S: 'static> {
    label: String,
    icon: Option<Icon>,
    trailing: Option<Icon>,
    style: ButtonStyle,
    destructive: bool,
    disabled: bool,
    radius: Option<f32>,
    action: Option<Action<S>>,
    icon_only: bool,
    text_style: Option<TextStyle>,
    hotkey: Option<Shortcut>,
}

/// A button on glass. [`prominent`](Button::prominent), [`bordered`](Button::bordered) and
/// [`plain`](Button::plain) change how much it stands out.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # impl App { fn save(&mut self) {} }
/// # fn view(app: &App) -> impl View<App> {
/// button("Save").icon(icons::CHECK).prominent().on_press(|app: &mut App, _| app.save())
/// # }
/// ```
pub fn button<S: 'static>(label: impl Into<String>) -> Button<S> {
    Button {
        label: label.into(),
        icon: None,
        trailing: None,
        style: ButtonStyle::Glass,
        destructive: false,
        disabled: false,
        radius: None,
        action: None,
        icon_only: false,
        text_style: None,
        hotkey: None,
    }
}
/// A round button with only an icon. `label` is what screen readers say, and what appears
/// when the pointer rests on it.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { count: u32 }
/// # fn view(app: &App) -> impl View<App> {
/// icon_button(icons::PLUS, "Add").on_press(|app: &mut App, _| app.count += 1)
/// # }
/// ```
pub fn icon_button<S: 'static>(icon: Icon, label: impl Into<String>) -> Button<S> {
    Button { icon: Some(icon), icon_only: true, ..button(label) }
}

impl<S: 'static> Button<S> {
    /// Runs `f` when the button is clicked, tapped or pressed with Space or Enter.
    pub fn on_press(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some(Rc::new(f));
        self
    }
    pub(crate) fn name(&self) -> &str {
        &self.label
    }
    /// An icon before the label.
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// An icon after the label, such as a chevron.
    pub fn trailing_icon(mut self, i: Icon) -> Self {
        self.trailing = Some(i);
        self
    }
    /// How much the button stands out.
    pub fn style(mut self, s: ButtonStyle) -> Self {
        self.style = s;
        self
    }
    /// Tinted glass, for the main action. Have one of these at a time.
    pub fn prominent(self) -> Self {
        self.style(ButtonStyle::Prominent)
    }
    /// A quiet fill, for use on solid surfaces.
    pub fn bordered(self) -> Self {
        self.style(ButtonStyle::Bordered)
    }
    /// Only the label, in the tint colour.
    pub fn plain(self) -> Self {
        self.style(ButtonStyle::Plain)
    }
    /// Marks an action that deletes something.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// Like [`View::disabled`](crate::View::disabled), but it is still a `Button` after that,
    /// and can go into an array with others.
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// Presses the button from anywhere in the window. The keys show up when the pointer rests
    /// on it, and next to its name when a toolbar puts it into a menu.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App;
    /// # impl App { fn reply(&mut self) {} }
    /// # fn view(app: &App) -> impl View<App> {
    /// toolbar_button(icons::REPLY, "Reply").hotkey("cmd+r").on_press(|app: &mut App, _| app.reply())
    /// # }
    /// ```
    ///
    /// # Panics
    ///
    /// If the shortcut cannot be parsed. See [`Shortcut::parse`].
    pub fn hotkey(mut self, s: &str) -> Self {
        self.hotkey = Some(Shortcut::parse(s).unwrap_or_else(|| panic!("invalid shortcut {s:?}")));
        self
    }
    /// Corner radius. Buttons are capsules by default.
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = Some(r);
        self
    }

    fn font(&self, env: &crate::Env) -> TextStyle {
        let mut s = env.theme.typography.body.clone().size(env.size.font_size()).weight(550.0);
        if self.style == ButtonStyle::Plain {
            s.weight = 500.0;
        }
        self.text_style.clone().unwrap_or(s)
    }
}
impl<S: 'static> crate::View<S> for Button<S> {
    fn el(self) -> El<S> {
        let words = if self.icon_only { self.label.clone() } else { String::new() };
        let keys = self.hotkey.clone();
        let button = El::new(self);
        // Who sees only an icon wonders what it does.
        if words.is_empty() && keys.is_none() { button } else { wrap(button, Tooltip::fallback(words, keys)) }
    }
}

impl<S: 'static> Widget<S> for Button<S> {
    type State = PressState;

    fn env(&self, env: &mut crate::Env) {
        env.disabled |= self.disabled;
    }
    fn menu_item(&self) -> Option<crate::MenuItem<S>> {
        let mut item = crate::menu_item(self.label.clone());
        if let Some(i) = self.icon {
            item = item.icon(i);
        }
        if self.destructive {
            item = item.destructive();
        }
        item.shortcut = self.hotkey.clone();
        Some(match self.action.clone() {
            Some(a) => item.on_select(move |s: &mut S, cx: &mut Cx| a(s, cx)),
            None => item.disabled(true),
        })
    }

    fn build(&mut self, _: &mut PressState, cx: &mut BuildCx<S>) {
        let Some(a) = &self.action else { return };
        if let Some(k) = &self.hotkey {
            cx.shortcut(k.clone(), a.clone());
        }
        if cx.env().sheet && self.style == ButtonStyle::Prominent && !self.destructive {
            let enter = Shortcut { key: Key::Named(NamedKey::Enter), mods: Modifiers::NONE };
            cx.shortcut(enter, a.clone());
        }
    }
    fn layout(&mut self, _: &mut PressState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let cs = cx.env().size;
        let h = cs.height();
        if self.icon_only {
            return c.clamp(Size::square(h));
        }
        let font = self.font(cx.env());
        let label = cx.text(&self.label, &font, TextOptions::default());
        let icons = self.icon.iter().chain(&self.trailing).count() as f32;
        let pad = if self.style == ButtonStyle::Plain { 6.0 } else { cs.padding() };
        let w = label.size().w.ceil() + icons * (cs.icon_size() + 6.0) + pad * 2.0;
        cx.set_baseline(Some(((h - label.size().h) / 2.0).round() + label.baseline()));
        c.clamp(size(w, h))
    }

    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let env = cx.env().clone();
        let r = cx.bounds();
        let radius = self.radius.unwrap_or(r.h / 2.0);
        let (t, k) = (&env.theme, &env.theme.colors);
        let accent = if self.destructive { k.red } else { env.tint };
        let dim = if env.disabled { 0.42 } else { 1.0 };

        let shape = st.push_drop(cx, r, press);
        cx.scene.push_opacity(dim);
        let glass = |s: GlassStyle, light: f32| {
            Glass::new(shape, Corners::all(radius), s).glow(st.at, r.w.max(r.h) * 0.7, light)
        };
        let (fill, on_fill) = t.fill_color(accent);
        // White on a pale accent would be next to invisible.
        let on_fill = if env.disabled { env.label() } else { on_fill };
        let ink = |cx: &PaintCx<S>| if self.destructive { cx.ink(accent, r) } else { env.label() };
        let label = match self.style {
            ButtonStyle::Glass if !env.on_glass => {
                cx.scene.glass(glass(t.glass, press * 0.28 + hover * if t.is_dark() { 0.03 } else { 0.08 }));
                if self.destructive { cx.ink_over(accent, r) } else { env.label_on(k.raised) }
            }
            ButtonStyle::Prominent if !env.on_glass => {
                // Glass brightens its colour, and too much light would swallow a white label.
                cx.scene.glass(glass(t.glass.tinted(fill.darken(0.04), 0.98), press * 0.12 + hover * 0.03));
                on_fill
            }
            ButtonStyle::Prominent => {
                cx.scene.fill(r, radius, fill.lighten(hover * 0.07 + press * 0.12));
                on_fill
            }
            ButtonStyle::Glass | ButtonStyle::Bordered => {
                paint_quiet(cx, r, radius, press, hover);
                ink(cx)
            }
            ButtonStyle::Plain => {
                let c = if env.foreground.is_some() && !self.destructive { env.label() } else { cx.ink(accent, r) };
                cx.scene.fill(r, radius, c.alpha(hover * 0.09 + press * 0.1));
                c
            }
        };
        self.paint_label(cx, label);
        cx.scene.pop_opacity();
        cx.focus_ring(r, radius);
        cx.scene.pop_transform();
    }

    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if st.event(cx, e)
            && let Some(a) = &self.action
        {
            cx.emit(a);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Button, self.label.clone());
        n.add_action(accesskit::Action::Click);
        if let Some(k) = &self.hotkey {
            n.set_keyboard_shortcut(k.label());
        }
        Some(n)
    }
    fn adapts(&self) -> bool {
        self.style == ButtonStyle::Glass
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, _: &PressState) -> Option<Cursor> {
        Some(Cursor::Default)
    }
}

impl<S: 'static> Button<S> {
    fn paint_label(&self, cx: &mut PaintCx<S>, color: Color) {
        let r = cx.bounds();
        let cs = cx.env().size;
        let is = cs.icon_size();
        let icon_box = |x: f32| rect(x, r.center().y - is / 2.0, is, is);
        if self.icon_only {
            if let Some(i) = self.icon {
                cx.scene.icon(i, icon_box(r.center().x - is / 2.0), 2.1, color);
            }
            return;
        }
        let font = self.font(cx.env());
        let extra = self.icon.iter().chain(&self.trailing).count() as f32 * (is + 6.0);
        // A label that is cut off keeps clear of the round ends.
        let ends = if self.style == ButtonStyle::Plain { 8.0 } else { 20.0 };
        let room = (r.w - extra - ends).max(0.0);
        let label = cx.text(&self.label, &font, TextOptions::single_line(room));
        let mut x = r.center().x - (label.size().w + extra) / 2.0;
        if let Some(i) = self.icon {
            cx.scene.icon(i, icon_box(x), 2.1, color);
            x += is + 6.0;
        }
        let y = r.center().y - label.size().h / 2.0;
        cx.scene.text(&label, pt(x, y), color);
        if let Some(i) = self.trailing {
            cx.scene.icon(i, icon_box(x + label.size().w + 6.0), 2.1, color);
        }
    }
}
