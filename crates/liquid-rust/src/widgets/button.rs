//! Buttons.

use std::rc::Rc;

use crate::{
    AccessCx, Action, Animated, Color, Constraints, Corners, Cursor, Cx, Event, EventCx, Glass, GlassStyle, Icon,
    LayoutCx, PaintCx, Point, PointerButton, Size, Spring, TextOptions, TextStyle, Widget, impl_view, pt, rect, size,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Clear glass with a label. Falls back to a plain fill when already on glass.
    #[default]
    Glass,
    /// Tinted glass, for the main action.
    Prominent,
    /// A quiet fill, for use on solid surfaces.
    Bordered,
    /// Only the label, in the tint colour.
    Plain,
}

/// Press feedback shared by everything that behaves like a button.
#[derive(Default)]
pub struct PressState {
    pub pressed: bool,
    /// Where the pointer is while pressed, for the light inside the glass.
    pub at: Point,
    pub press: Animated<f32>,
    pub hover: Animated<f32>,
}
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
                self.at = p.pos;
                cx.capture_pointer();
                cx.stop();
                cx.request_frame();
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                // Leaving the control releases it; coming back presses it again.
                self.pressed = cx.bounds().expand(6.0).contains(p.pos);
                self.at = p.pos;
                cx.request_frame();
            }
            Event::PointerUp(_) if std::mem::take(&mut self.pressed) => {
                cx.request_frame();
                return true;
            }
            Event::PointerCancel => {
                self.pressed = false;
                cx.request_frame();
            }
            Event::KeyDown(k) if k.is_activation() => {
                cx.stop();
                return !k.repeat;
            }
            Event::Activate => return true,
            _ => {}
        }
        false
    }
    /// Advances the feedback animations: `(press, hover)`, each from 0 to 1.
    pub fn animate<S: 'static>(&mut self, cx: &mut PaintCx<S>) -> (f32, f32) {
        let hovered = cx.is_hovered();
        let spring = if self.pressed { Spring::QUICK } else { Spring::BOUNCY };
        let p = cx.animate(&mut self.press, self.pressed as u8 as f32, spring);
        let h = cx.animate(&mut self.hover, hovered as u8 as f32, Spring::QUICK);
        (p, h)
    }
}

/// Performs an action. Create one with [`button`] or [`icon_button`].
pub struct Button<S: 'static> {
    label: String,
    icon: Option<Icon>,
    trailing: Option<Icon>,
    style: ButtonStyle,
    destructive: bool,
    radius: Option<f32>,
    action: Option<Action<S>>,
    icon_only: bool,
    text_style: Option<TextStyle>,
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
        radius: None,
        action: None,
        icon_only: false,
        text_style: None,
    }
}
/// A round button with only an icon. `label` is what screen readers say.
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
    pub fn on_press(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some(Rc::new(f));
        self
    }
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// An icon after the label, such as a chevron.
    pub fn trailing_icon(mut self, i: Icon) -> Self {
        self.trailing = Some(i);
        self
    }
    pub fn style(mut self, s: ButtonStyle) -> Self {
        self.style = s;
        self
    }
    pub fn prominent(self) -> Self {
        self.style(ButtonStyle::Prominent)
    }
    pub fn bordered(self) -> Self {
        self.style(ButtonStyle::Bordered)
    }
    pub fn plain(self) -> Self {
        self.style(ButtonStyle::Plain)
    }
    /// Marks an action that deletes something.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// Corner radius. Buttons are capsules by default.
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = Some(r);
        self
    }

    fn font(&self, env: &crate::Env) -> TextStyle {
        let mut s = env.theme.type_.body.clone().size(env.size.font_size()).weight(550.0);
        if self.style == ButtonStyle::Plain {
            s.weight = 500.0;
        }
        self.text_style.clone().unwrap_or(s)
    }
}
impl_view!(Button<S>);

impl<S: 'static> Widget<S> for Button<S> {
    type State = PressState;

    fn menu_item(&self) -> Option<crate::MenuItem<S>> {
        let mut item = crate::menu_item(self.label.clone());
        if let Some(i) = self.icon {
            item = item.icon(i);
        }
        if self.destructive {
            item = item.destructive();
        }
        Some(match self.action.clone() {
            Some(a) => item.on_select(move |s: &mut S, cx: &mut Cx| a(s, cx)),
            None => item.disabled(true),
        })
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
        let accent = if self.destructive { env.theme.colors.red } else { env.tint };
        let dim = if env.disabled { 0.42 } else { 1.0 };

        // Glass swells under the finger and lights up from within.
        let grow = 1.0 + press * (3.0 / r.w.max(r.h)).min(0.05);
        cx.scene.push_transform(grow, r.center(), Point::ZERO);
        cx.scene.push_opacity(dim);
        let glass = |s: GlassStyle| {
            Glass::new(r, Corners::all(radius), s).glow(st.at, r.w.max(r.h) * 0.7, press * 0.28 + hover * 0.03)
        };
        // White on a pale accent would be next to invisible.
        let on_accent = if env.disabled { env.label() } else { accent.on_color() };
        let label = match self.style {
            ButtonStyle::Glass if !env.on_glass => {
                cx.scene.glass(glass(env.theme.glass));
                if self.destructive { accent } else { env.label() }
            }
            ButtonStyle::Prominent if !env.on_glass => {
                cx.scene.glass(glass(env.theme.glass.tinted(accent, 0.86)));
                on_accent
            }
            ButtonStyle::Prominent => {
                let c = accent.lighten(hover * 0.07 + press * 0.12);
                cx.scene.fill(r, radius, c);
                on_accent
            }
            ButtonStyle::Glass | ButtonStyle::Bordered => {
                let k = &env.theme.colors;
                cx.scene.fill(r, radius, k.tertiary_fill.mix(k.fill, hover * 0.4 + press * 0.6));
                if env.theme.increase_contrast {
                    cx.scene.stroke(r, radius, 1.0, k.separator);
                }
                if self.destructive { accent } else { env.label() }
            }
            ButtonStyle::Plain => {
                let c = if env.foreground.is_some() && !self.destructive { env.label() } else { accent };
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
        Some(n)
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
        let room = (r.w - extra - 8.0).max(0.0);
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
