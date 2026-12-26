//! Small building blocks for showing content: badges, chips, avatars, cards, images,
//! placeholders and key caps.

use std::rc::Rc;
use std::sync::Arc;

use super::button::paint_quiet;
use super::progress::phase;
use crate::words::tr;
use crate::{
    AccessCx, Action, Align, Animated, Binding, Color, Constraints, ContentMode, Corners, Cx, El, Emphasis, Env, Event,
    EventCx, Gradient, GradientKind, Icon, Image, Insets, LayoutCx, LayoutDirection, Locale, NamedKey, PaintCx, Point,
    PointerButton, PressState, Rect, Shortcut, Size, Spring, TextAlign, TextLayout, TextOptions, TextRole, TextStyle,
    View, Widget, column, icon, icons, impl_view, pt, rect, row, size, text,
};

/// Adds a callback to a binding, after the one it may already have.
pub(super) fn also<S: 'static, T: Clone + 'static>(b: &mut Binding<S, T>, f: impl Fn(&mut S, T, &mut Cx) + 'static) {
    b.set = Some(match b.set.take() {
        None => Rc::new(f),
        Some(first) => Rc::new(move |s, v: T, cx| {
            first(s, v.clone(), cx);
            f(s, v, cx);
        }),
    });
}

// ---- badge -------------------------------------------------------------------

/// What a [`badge`] shows. Made from numbers and strings.
#[derive(Clone, Debug, PartialEq)]
pub enum BadgeContent {
    /// Hidden if zero, so that there is no need for a condition.
    Count(u64),
    /// A short text.
    Text(String),
    /// Nothing, only a dot.
    Dot,
}
macro_rules! counts {
    ($($t:ty),+) => { $(
        impl From<$t> for BadgeContent {
            fn from(n: $t) -> Self {
                BadgeContent::Count(u64::try_from(n).unwrap_or(0))
            }
        }
    )+ };
}
counts!(i32, u32, u64, usize);
impl<T: Into<BadgeContent>> From<Option<T>> for BadgeContent {
    /// `None` is hidden.
    fn from(b: Option<T>) -> Self {
        b.map_or(BadgeContent::Count(0), Into::into)
    }
}
impl BadgeContent {
    /// The text for a small badge. Empty for a dot, and `None` if there is nothing to show.
    pub(super) fn short(self) -> Option<String> {
        match self {
            BadgeContent::Count(0) => None,
            BadgeContent::Count(n) if n > 999 => Some(Locale::shared().plain(999) + "+"),
            BadgeContent::Count(n) => Some(Locale::shared().plain(n)),
            BadgeContent::Text(t) => Some(t),
            BadgeContent::Dot => Some(String::new()),
        }
    }
}
impl From<&str> for BadgeContent {
    fn from(t: &str) -> Self {
        BadgeContent::Text(t.into())
    }
}
impl From<String> for BadgeContent {
    fn from(t: String) -> Self {
        BadgeContent::Text(t)
    }
}

/// A small marker with a number or a word. Create one with [`badge`].
#[must_use]
pub struct Badge {
    content: BadgeContent,
    color: Option<Color>,
    subtle: bool,
    max: u64,
    label: Option<String>,
}
/// Draws attention to something, or names a status.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { unread: u32 }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App, cx: &ViewCx) {
/// # show(
/// badge(app.unread) // hidden when there are none
/// # ); show(
/// badge("Paid").color(cx.theme.colors.green).subtle()
/// # ); show(
/// badge(3).over(icon_button(icons::BELL, "Alerts")) // at the corner of a button
/// # );
/// # }
/// ```
pub fn badge(content: impl Into<BadgeContent>) -> Badge {
    Badge { content: content.into(), color: None, subtle: false, max: 99, label: None }
}
/// A badge without content, for "there is something new".
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// badge_dot().label("New messages").over(icon_button(icons::MAIL, "Mail"))
/// # }
/// ```
pub fn badge_dot() -> Badge {
    badge(BadgeContent::Dot)
}
impl Badge {
    /// The default is red.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// Coloured text on a pale background, for a status among other text.
    pub fn subtle(mut self) -> Self {
        self.subtle = true;
        self
    }
    /// Counts above this are shown as `99+`. The default is 99.
    pub fn max(mut self, n: u64) -> Self {
        self.max = n;
        self
    }
    /// What screen readers say instead of the content, such as `"3 unread messages"`.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// Places the badge at the top right corner of a view.
    pub fn over<S: 'static>(self, v: impl View<S>) -> El<S> {
        El::with_children(BadgeOver, vec![v.el(), self.el()])
    }

    fn text(&self) -> Option<String> {
        match &self.content {
            BadgeContent::Count(0) => None,
            BadgeContent::Count(n) if *n > self.max => Some(Locale::shared().number(self.max as f64, 0) + "+"),
            BadgeContent::Count(n) => Some(Locale::shared().number(*n as f64, 0)),
            BadgeContent::Text(t) => Some(t.clone()),
            BadgeContent::Dot => Some(String::new()),
        }
    }
}
impl_view!(Badge);

#[doc(hidden)]
#[derive(Default)]
pub struct BadgeState {
    shown: Option<String>,
    pop: Animated<f32>,
}
fn badge_font(env: &Env) -> TextStyle {
    env.theme.typography.caption.clone().size(env.size.font_size() * 0.83).weight(650.0).tracking(0.0).tabular()
}
impl<S: 'static> Widget<S> for Badge {
    type State = BadgeState;
    fn layout(&mut self, _: &mut BadgeState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let Some(t) = self.text() else { return c.clamp(Size::ZERO) };
        if self.content == BadgeContent::Dot {
            return c.clamp(Size::square((env.size.height() * 0.3).round()));
        }
        let h = (env.size.height() * 0.57).round();
        let l = cx.text(&t, &badge_font(&env), TextOptions::default());
        cx.set_baseline(Some((h - l.size().h) / 2.0 + l.baseline()));
        c.clamp(size((l.size().w + h * 0.68).ceil().max(h), h))
    }
    fn paint(&mut self, st: &mut BadgeState, cx: &mut PaintCx<S>) {
        let t = self.text();
        if st.shown.is_some() && st.shown != t {
            st.pop.set_target(1.0);
            st.pop.set_velocity(7.0);
        }
        st.shown = t.clone();
        let Some(t) = t else { return };
        let env = cx.env().clone();
        let k = &env.theme.colors;
        let pop = cx.animate(&mut st.pop, 1.0, Spring::BOUNCY);
        let r = cx.bounds();
        let color = self.color.unwrap_or(k.red);
        let (fill, ink) = if self.subtle {
            let (dark, k) = (env.theme.is_dark(), &env.theme.colors);
            let fill = color.alpha(if dark { 0.24 } else { 0.16 });
            // Bright colours such as yellow need help to stay readable as text.
            let behind = fill.over(if dark { k.raised } else { k.background });
            (fill, color.legible_on(behind, env.theme.text_contrast()))
        } else {
            env.theme.fill_color(color)
        };
        cx.scene.push_transform(pop, r.center(), Point::ZERO);
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        cx.scene.fill(r, Corners::CAPSULE, fill);
        if !t.is_empty() {
            let l = cx.text(&t, &badge_font(&env), TextOptions::single_line(r.w - 4.0));
            center_text(cx, &l, r, ink);
        }
        cx.scene.pop_opacity();
        cx.scene.pop_transform();
    }
    fn access(&self, _: &BadgeState, cx: &AccessCx) -> Option<accesskit::Node> {
        let spoken = self.label.clone().or_else(|| self.text()).filter(|t| !t.is_empty())?;
        let mut n = cx.node(accesskit::Role::Label, "");
        n.set_value(spoken);
        Some(n)
    }
}
fn center_text<S: 'static>(cx: &mut PaintCx<S>, l: &Arc<TextLayout>, r: Rect, c: Color) {
    let s = l.size();
    cx.scene.text(l, pt(r.center().x - s.w / 2.0, r.center().y - s.h / 2.0), c);
}

struct BadgeOver;
impl<S: 'static> Widget<S> for BadgeOver {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let s = cx.layout_child(0, c);
        let b = cx.layout_child(1, Constraints::UNBOUNDED);
        // Long badges grow to the right, away from the content.
        cx.place_child(1, pt((s.w - b.h * 0.72).round(), (-b.h * 0.28).round()));
        let line = cx.child_baseline(0);
        cx.set_baseline(line);
        s
    }
}

// ---- chip --------------------------------------------------------------------

/// A compact tag, filter or choice. Create one with [`chip`].
#[must_use]
pub struct Chip<S: 'static> {
    label: String,
    icon: Option<Icon>,
    selected: Option<Binding<S, bool>>,
    action: Option<Action<S>>,
    remove: Option<(String, Action<S>)>,
}
/// Shows a word in a capsule. It can be pressed, selected or removed, depending on
/// which of the methods are used.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { vegetarian: bool, tags: Vec<String> }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # let i = 0;
/// # show(
/// chip("Vegetarian").icon(icons::LEAF).selected(bind!(app.vegetarian))
/// # ); show(
/// chip(&app.tags[i]).on_remove("Remove tag", move |app: &mut App, _| { app.tags.remove(i); })
/// # );
/// # }
/// ```
pub fn chip<S: 'static>(label: impl Into<String>) -> Chip<S> {
    Chip { label: label.into(), icon: None, selected: None, action: None, remove: None }
}
impl<S: 'static> Chip<S> {
    /// Shows an icon in front of the label.
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// Makes the chip a switch.
    pub fn selected(mut self, b: impl Into<Binding<S, bool>>) -> Self {
        self.selected = Some(b.into());
        self
    }
    /// Runs when the user selects or deselects the chip.
    pub fn on_change(mut self, f: impl Fn(&mut S, bool, &mut Cx) + 'static) -> Self {
        also(self.selected.get_or_insert_with(|| false.into()), f);
        self
    }
    /// Runs when the chip is pressed.
    pub fn on_press(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some(Rc::new(f));
        self
    }
    /// Adds a small button that removes the chip, as does the Backspace key. `label`
    /// is what screen readers call it.
    pub fn on_remove(mut self, label: impl Into<String>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.remove = Some((label.into(), Rc::new(f)));
        self
    }
    fn is_on(&self) -> bool {
        self.selected.as_ref().is_some_and(|b| b.value)
    }
    fn is_active(&self) -> bool {
        self.selected.is_some() || self.action.is_some()
    }
}
impl<S: 'static> View<S> for Chip<S> {
    fn el(self) -> El<S> {
        let on = self.is_on();
        let remove = self.remove.clone().map(|(label, action)| El::new(ChipRemove { label, action, on }));
        El::with_children(self, remove.into_iter().collect())
    }
}
#[doc(hidden)]
#[derive(Default)]
pub struct ChipState {
    press: PressState,
    on: Animated<f32>,
}
fn chip_height(env: &Env) -> f32 {
    (env.size.height() * 0.88).round()
}
fn chip_font(env: &Env) -> TextStyle {
    env.theme.typography.body.clone().size(env.size.font_size() * 0.95).weight(520.0)
}
impl<S: 'static> Widget<S> for Chip<S> {
    type State = ChipState;
    fn layout(&mut self, _: &mut ChipState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let h = chip_height(&env);
        let l = cx.text(&self.label, &chip_font(&env), TextOptions::default());
        let icon = if self.icon.is_some() { env.size.icon_size() * 0.9 + 5.0 } else { 0.0 };
        let end = if self.remove.is_some() { h * 0.8 } else { h * 0.42 };
        let s = c.clamp(size((h * 0.42 + icon + l.size().w + end).ceil(), h));
        if self.remove.is_some() {
            cx.layout_child(0, Constraints::tight(size(h * 0.86, s.h)));
            cx.place_child(0, pt(s.w - h * 0.86, 0.0));
        }
        cx.set_baseline(Some((s.h - l.size().h) / 2.0 + l.baseline()));
        s
    }
    fn paint(&mut self, st: &mut ChipState, cx: &mut PaintCx<S>) {
        let (press, hover) = if self.is_active() { st.press.animate(cx) } else { (0.0, 0.0) };
        let on = cx.animate(&mut st.on, self.is_on() as u8 as f32, Spring::QUICK);
        let env = cx.env().clone();
        let r = cx.bounds();
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        cx.scene.push_transform(1.0 - cx.swell(press) * 0.04, r.center(), Point::ZERO);
        // Fading each fill keeps the way between them clean.
        cx.scene.push_opacity(1.0 - on);
        paint_quiet(cx, r, r.h / 2.0, press, hover);
        cx.scene.pop_opacity();
        let (fill, ink) = env.tint_fill();
        cx.scene.fill(r, Corners::CAPSULE, fill.lighten(hover * 0.07 + press * 0.1).fade(on));
        // White on a pale colour would be next to invisible.
        let faint = env.disabled && env.on_own_tint().is_none();
        let ink = if faint { env.label() } else { env.label().mix(ink, on) };
        let mut x = r.x + r.h * 0.42;
        if let Some(i) = self.icon {
            let s = env.size.icon_size() * 0.9;
            cx.scene.icon(i, rect(x - 1.0, r.center().y - s / 2.0, s, s), 2.2, ink);
            x += s + 5.0;
        }
        let end = r.right() - if self.remove.is_some() { r.h * 0.74 } else { r.h * 0.3 };
        let l = cx.text(&self.label, &chip_font(&env), TextOptions::single_line((end - x).max(0.0)));
        cx.scene.text(&l, pt(x, r.center().y - l.size().h / 2.0), ink);
        cx.paint_children();
        cx.scene.pop_transform();
        cx.scene.pop_opacity();
        cx.focus_ring(r, r.h / 2.0);
    }
    fn event(&mut self, st: &mut ChipState, cx: &mut EventCx<S>, e: &Event) {
        if let Event::KeyDown(k) = e
            && (k.is(NamedKey::Backspace) || k.is(NamedKey::Delete))
            && let Some((_, f)) = &self.remove
            && !cx.is_disabled()
        {
            cx.stop();
            cx.emit(f);
        } else if self.is_active() && st.press.event(cx, e) {
            if let Some(Binding { value, set: Some(set) }) = &self.selected {
                cx.change(set, !value);
            }
            if let Some(a) = &self.action {
                cx.emit(a);
            }
        }
    }
    fn access(&self, _: &ChipState, cx: &AccessCx) -> Option<accesskit::Node> {
        let role = if self.is_active() { accesskit::Role::Button } else { accesskit::Role::Group };
        let mut n = cx.node(role, self.label.clone());
        if self.is_active() {
            n.add_action(accesskit::Action::Click);
        }
        if self.selected.is_some() {
            n.set_toggled(self.is_on().into());
        }
        if let Some((label, _)) = &self.remove {
            n.set_description(label.clone());
            n.set_keyboard_shortcut("Backspace");
        }
        Some(n)
    }
    fn hit_test(&self) -> bool {
        self.is_active()
    }
    fn focusable(&self) -> bool {
        self.is_active() || self.remove.is_some()
    }
}
/// The cross in a chip. It is not a Tab stop of its own; the chip handles the keys.
struct ChipRemove<S: 'static> {
    label: String,
    action: Action<S>,
    on: bool,
}
impl<S: 'static> Widget<S> for ChipRemove<S> {
    type State = PressState;
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let env = cx.env().clone();
        let r = cx.bounds();
        let ink = if self.on { env.on_tint() } else { env.label() };
        let c = Rect::from_center_size(r.center(), Size::square(r.h * 0.62));
        cx.scene.fill(c, Corners::CAPSULE, ink.alpha(0.1 * hover + 0.1 * press));
        let i = Rect::from_center_size(r.center(), Size::square(r.h * 0.43));
        cx.scene.icon(icons::X, i, 2.8, ink.fade(0.55 + 0.35 * hover));
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if !matches!(e, Event::KeyDown(_)) && st.event(cx, e) {
            cx.emit(&self.action);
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
}

// ---- avatar ------------------------------------------------------------------

/// A round picture of a person, or their initials. Create one with [`avatar`].
#[derive(Clone)]
#[must_use]
pub struct Avatar {
    name: String,
    image: Option<Image>,
    size: f32,
    color: Option<Color>,
    status: Option<Color>,
    ring: Option<Color>,
    /// The next one in a stack lies over the end of this one.
    covered: bool,
}
/// Shows the initials of a name on a colour that is always the same for that name.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App, cx: &ViewCx) -> impl View<App> {
/// avatar("Ada Lovelace").size(48.0).status(cx.theme.colors.green)
/// # }
/// ```
pub fn avatar(name: impl Into<String>) -> Avatar {
    Avatar { name: name.into(), image: None, size: 36.0, color: None, status: None, ring: None, covered: false }
}
impl Avatar {
    /// Shows a picture instead. `None` keeps the initials, for people without one.
    pub fn image(mut self, i: impl Into<Option<Image>>) -> Self {
        self.image = i.into();
        self
    }
    /// Diameter. The default is 36.
    pub fn size(mut self, d: f32) -> Self {
        self.size = d.max(0.0);
        self
    }
    /// Overrides the colour chosen for the name.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// Shows a dot at the lower right, for example green for "online".
    pub fn status(mut self, c: Color) -> Self {
        self.status = Some(c);
        self
    }
    /// A line around the picture, to separate it from what is behind.
    pub fn ring(mut self, c: Color) -> Self {
        self.ring = Some(c);
        self
    }
}
/// The first letters of the first and last word.
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric()));
    let first = words.next();
    first.into_iter().chain(words.next_back()).flat_map(char::to_uppercase).collect()
}
fn name_color(name: &str, env: &Env) -> Color {
    // FNV-1a, because the standard hasher may change between versions.
    let hash = name.trim().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let k = &env.theme.colors;
    let colors = [k.red, k.orange, k.green, k.teal, k.blue, k.indigo, k.purple, k.pink, k.brown, k.gray];
    colors[(hash >> 8) as usize % colors.len()]
}
impl_view!(Avatar);
impl<S: 'static> Widget<S> for Avatar {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        let s = c.clamp(Size::square(self.size));
        c.clamp(Size::square(s.w.min(s.h)))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let b = cx.bounds();
        let d = b.w.min(b.h);
        let r = Rect::from_center_size(b.center(), Size::square(d));
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        if let Some(c) = self.ring {
            cx.scene.fill(r.expand((d * 0.06).max(1.5)), Corners::CAPSULE, c);
        }
        if let Some(i) = &self.image {
            cx.scene.image(i, r, Corners::CAPSULE, ContentMode::Fill);
        } else {
            // White initials on a colour of their own, whichever that is.
            let c = self.color.unwrap_or_else(|| name_color(&self.name, &env)).legible_on(Color::WHITE, 4.5);
            cx.scene.fill(r, Corners::CAPSULE, Gradient::vertical(&[c.lighten(0.14), c.darken(0.06)]));
            let t = initials(&self.name);
            if t.is_empty() {
                let i = Rect::from_center_size(r.center(), Size::square(d * 0.55));
                cx.scene.icon(icons::USER, i, 2.0, Color::WHITE);
            } else {
                // In a stack the letters keep to the part that stays visible.
                let (scale, shift) = if self.covered { (0.9, d * -0.08) } else { (1.0, 0.0) };
                let font = TextStyle::new(d * scale * if t.chars().count() > 1 { 0.39 } else { 0.46 }, 600.0);
                let l = cx.text(&t, &font, TextOptions::default());
                center_text(cx, &l, r.translate(pt(shift, 0.0)), Color::WHITE);
            }
        }
        cx.scene.stroke(r, Corners::CAPSULE, 1.0 / cx.scale_factor(), env.theme.colors.separator);
        if let Some(c) = self.status {
            let s = (d * 0.28).max(7.0);
            // The centre lies on the circle, down to the right.
            let at = r.center() + pt(1.0, 1.0) * (d / 2.0 * std::f32::consts::FRAC_1_SQRT_2);
            let dot = Rect::from_center_size(at, Size::square(s));
            cx.scene.fill(dot.expand(s * 0.18), Corners::CAPSULE, self.ring.unwrap_or(env.theme.colors.surface));
            cx.scene.fill(dot, Corners::CAPSULE, c);
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        (!self.name.is_empty()).then(|| cx.node(accesskit::Role::Image, self.name.clone()))
    }
}

/// People next to each other, partly covered to save space. Create one with
/// [`avatar_stack`].
#[must_use]
pub struct AvatarStack {
    avatars: Vec<Avatar>,
    max: usize,
    size: f32,
    ring: Option<Color>,
}
/// Overlapping avatars, with a number for those that do not fit.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { members: Vec<String> }
/// # fn view(app: &App) -> impl View<App> {
/// avatar_stack(app.members.iter().map(avatar)).max(3)
/// # }
/// ```
pub fn avatar_stack(avatars: impl IntoIterator<Item = Avatar>) -> AvatarStack {
    AvatarStack { avatars: avatars.into_iter().collect(), max: 4, size: 32.0, ring: None }
}
impl AvatarStack {
    /// How many avatars to show at most. The default is 4.
    pub fn max(mut self, n: usize) -> Self {
        self.max = n;
        self
    }
    /// Diameter. The default is 32.
    pub fn size(mut self, d: f32) -> Self {
        self.size = d.max(0.0);
        self
    }
    /// The colour of the line between avatars, which should be that of the background.
    /// The default is the theme's `surface`.
    pub fn ring(mut self, c: Color) -> Self {
        self.ring = Some(c);
        self
    }
}
impl<S: 'static> View<S> for AvatarStack {
    fn el(self) -> El<S> {
        let AvatarStack { mut avatars, max, size, ring } = self;
        let hidden = avatars.len().saturating_sub(max);
        avatars.truncate(max);
        let names = avatars.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        let label = if hidden > 0 { format!("{names}, +{}", Locale::shared().plain(hidden)) } else { names };
        El::new(StackOfAvatars { avatars, hidden, size, ring, label })
    }
}
struct StackOfAvatars {
    avatars: Vec<Avatar>,
    hidden: usize,
    size: f32,
    ring: Option<Color>,
    label: String,
}
impl<S: 'static> Widget<S> for StackOfAvatars {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut crate::BuildCx<S>) {
        let ring = self.ring.unwrap_or(cx.theme().colors.surface);
        let more = (self.hidden > 0).then(|| MoreAvatars { count: self.hidden, size: self.size, ring }.el());
        let last = self.avatars.len() - usize::from(self.hidden == 0 && !self.avatars.is_empty());
        let people = self.avatars.drain(..).enumerate().map(|(i, a)| {
            let a = Avatar { covered: i < last, ..a.size(self.size).ring(ring) };
            a.el()
        });
        cx.children.extend(people.chain(more));
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let n = cx.child_count();
        if n == 0 {
            return c.clamp(Size::ZERO);
        }
        // Moves closer together if there is not enough room.
        let step = ((c.max.w - self.size) / (n - 1).max(1) as f32).clamp(0.0, self.size * 0.84);
        for i in 0..n {
            cx.layout_child(i, Constraints::tight(Size::square(self.size)));
            cx.place_child(i, pt(i as f32 * step, 0.0));
        }
        c.clamp(size(step * (n - 1) as f32 + self.size, self.size))
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::Group, self.label.clone()))
    }
    fn inert(&self) -> bool {
        true
    }
}
struct MoreAvatars {
    count: usize,
    size: f32,
    ring: Color,
}
impl_view!(MoreAvatars);
impl<S: 'static> Widget<S> for MoreAvatars {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let k = cx.theme().colors.clone();
        let r = cx.bounds();
        cx.scene.fill(r.expand((r.w * 0.06).max(1.5)), Corners::CAPSULE, self.ring);
        cx.scene.fill(r, Corners::CAPSULE, k.fill);
        let l = cx.text(
            &format!("+{}", Locale::shared().plain(self.count)),
            &TextStyle::new(self.size * 0.36, 600.0),
            TextOptions::default(),
        );
        center_text(cx, &l, r, k.secondary_label);
    }
}

// ---- card --------------------------------------------------------------------

/// Groups content on a solid surface. Create one with [`card`].
#[must_use]
pub struct Card<S: 'static> {
    content: El<S>,
    padding: Insets,
    radius: f32,
    color: Option<Color>,
    label: String,
    action: Option<Action<S>>,
}
/// A surface for related content. With [`on_press`](Card::on_press) it lifts towards
/// the pointer and acts as a button.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { album: Option<u32> }
/// # fn view(app: &App) -> impl View<App> {
/// card(column((text("Kyoto").headline(), text("12 photos").secondary())))
///     .label("Kyoto")
///     .on_press(|app: &mut App, _| app.album = Some(3))
/// # }
/// ```
pub fn card<S: 'static>(content: impl View<S>) -> Card<S> {
    let padding = Insets::all(16.0);
    Card { content: content.el(), padding, radius: 18.0, color: None, label: String::new(), action: None }
}
impl<S: 'static> Card<S> {
    /// Space between the edge and the content. The default is 16.
    pub fn padding(mut self, i: impl Into<Insets>) -> Self {
        self.padding = super::stack::insets(i);
        self
    }
    /// Corner radius of the card.
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    /// Overrides the surface colour.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// Makes the whole card a button.
    pub fn on_press(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some(Rc::new(f));
        self
    }
    /// What screen readers call a card that can be pressed.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
}
impl<S: 'static> View<S> for Card<S> {
    fn el(self) -> El<S> {
        let Card { content, padding, radius, color, label, action } = self;
        let (flex, align, key) = (content.flex, content.align, content.key);
        let e = El::with_children(CardBox { radius, color, label, action }, vec![content.padding(padding)]);
        El { flex, align, key, shape: Some(radius.into()), ..e }
    }
}
struct CardBox<S: 'static> {
    radius: f32,
    color: Option<Color>,
    label: String,
    action: Option<Action<S>>,
}
impl<S: 'static> Widget<S> for CardBox<S> {
    type State = PressState;
    fn env(&self, env: &mut Env) {
        if !env.on_glass && env.foreground.is_some() {
            env.foreground = Some(env.label_on(self.color.unwrap_or(env.theme.colors.surface)));
        }
    }
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = if self.action.is_some() { st.animate(cx) } else { (0.0, 0.0) };
        let env = cx.env().clone();
        let (r, dark) = (cx.bounds(), env.theme.is_dark());
        let lift = (hover - press).max(0.0);
        cx.scene.push_transform(1.0 - cx.swell(press) * 0.012, r.center(), pt(0.0, -2.0 * lift));
        if env.on_glass {
            cx.scene.fill(r, self.radius, self.color.unwrap_or(env.theme.colors.tertiary_fill));
        } else {
            let a = if dark { 0.30 } else { 0.07 };
            cx.scene.shadow(
                r,
                self.radius,
                7.0 + 9.0 * lift,
                pt(0.0, 2.0 + 6.0 * lift),
                Color::black(a + 0.05 * lift),
                true,
            );
            let base = self.color.unwrap_or(env.theme.colors.surface);
            cx.scene.fill(r, self.radius, base.lighten(if dark { 0.04 * hover } else { 0.0 }));
            // A hairline keeps the shape visible where shadows are not.
            let line = 1.0 / cx.scale_factor();
            cx.scene.stroke(r, self.radius, line, env.theme.colors.separator.fade(if dark { 0.9 } else { 0.6 }));
        }
        cx.paint_children();
        cx.focus_ring(r, self.radius);
        cx.scene.pop_transform();
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if let Some(a) = &self.action
            && st.event(cx, e)
        {
            cx.emit(a);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        self.action.as_ref()?;
        let mut n = cx.node(accesskit::Role::Button, self.label.clone());
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.action.is_some()
    }
}

// ---- image -------------------------------------------------------------------

/// Displays a picture. Create one with [`image`].
#[must_use]
pub struct ImageView {
    image: Image,
    mode: ContentMode,
    radius: Corners,
    aspect: Option<f32>,
    label: String,
}
/// A picture at its own size, or smaller if there is less room. Give it a size with
/// [`size`](View::size), or a shape with [`aspect_ratio`](ImageView::aspect_ratio).
///
/// ```
/// # use liquid_rust::*;
/// # struct App { photo: Image }
/// # fn view(app: &App) -> impl View<App> {
/// # let photo = app.photo.clone();
/// image(photo).aspect_ratio(16.0 / 9.0).radius(12.0).label("A temple in Kyoto")
/// # }
/// ```
pub fn image(i: Image) -> ImageView {
    ImageView { image: i, mode: ContentMode::Fill, radius: Corners::ZERO, aspect: None, label: String::new() }
}
impl ImageView {
    /// How the picture fills the space if the proportions differ.
    pub fn content_mode(mut self, m: ContentMode) -> Self {
        self.mode = m;
        self
    }
    /// Shows the whole picture instead of cropping it.
    pub fn fit(self) -> Self {
        self.content_mode(ContentMode::Fit)
    }
    /// Rounds the corners.
    pub fn radius(mut self, r: impl Into<Corners>) -> Self {
        self.radius = r.into();
        self
    }
    /// Takes all the width there is, and the height that goes with it. `ratio` is
    /// width divided by height, such as `16.0 / 9.0`.
    pub fn aspect_ratio(mut self, ratio: f32) -> Self {
        self.aspect = Some(ratio).filter(|r| r.is_finite() && *r > 0.0);
        self
    }
    /// Describes the picture to screen readers. Leave it out for decoration.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
}
impl_view!(ImageView);
impl<S: 'static> Widget<S> for ImageView {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = self.image.size();
        let ratio = self.aspect.unwrap_or(own.w / own.h);
        let mut w = if self.aspect.is_some() && c.max.w.is_finite() { c.max.w } else { own.w.min(c.max.w) };
        w = w.min(c.max.h * ratio);
        c.clamp(size(w, w / ratio))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        cx.scene.push_opacity(if cx.is_disabled() { 0.42 } else { 1.0 });
        cx.scene.image(&self.image, r, self.radius, self.mode);
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        (!self.label.is_empty()).then(|| cx.node(accesskit::Role::Image, self.label.clone()))
    }
}

// ---- page dots ---------------------------------------------------------------

/// Shows which of several pages is open. Create one with [`page_dots`].
#[must_use]
pub struct PageDots<S: 'static> {
    count: usize,
    page: Binding<S, usize>,
    label: String,
}
/// A dot for every page; a click or the arrow keys go to another one. With many pages
/// only the dots around the current one are visible.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { photos: Vec<Image>, current: usize }
/// # fn view(app: &App) -> impl View<App> {
/// page_dots(app.photos.len(), bind!(app.current)).label("Photo")
/// # }
/// ```
pub fn page_dots<S: 'static>(count: usize, page: impl Into<Binding<S, usize>>) -> PageDots<S> {
    PageDots { count, page: page.into(), label: tr("Page") }
}
const DOT: f32 = 7.0;
const DOT_STEP: f32 = 15.0;
const MAX_DOTS: usize = 9;
impl<S: 'static> PageDots<S> {
    /// Runs when the user goes to another page.
    pub fn on_change(mut self, f: impl Fn(&mut S, usize, &mut Cx) + 'static) -> Self {
        also(&mut self.page, f);
        self
    }
    /// What screen readers call the control. The default is `"Page"`.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    fn current(&self) -> usize {
        self.page.value.min(self.count.saturating_sub(1))
    }
    fn go(&mut self, cx: &mut EventCx<S>, to: usize) {
        let to = to.min(self.count.saturating_sub(1));
        if to != self.page.value
            && let Some(set) = &self.page.set
        {
            self.page.value = to;
            cx.change(set, to);
        }
    }
    /// The first dot that shows, in dots.
    fn first(&self, at: f32) -> f32 {
        let hidden = self.count.saturating_sub(MAX_DOTS) as f32;
        (at - (MAX_DOTS / 2) as f32).clamp(0.0, hidden)
    }
    fn extent(&self) -> f32 {
        (self.count.min(MAX_DOTS) as f32 + 1.0) * DOT_STEP
    }
}
impl_view!(PageDots<S>);
impl<S: 'static> Widget<S> for PageDots<S> {
    /// The current page and the first dot that shows.
    type State = (Animated<f32>, Animated<f32>);
    fn layout(&mut self, _: &mut (Animated<f32>, Animated<f32>), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(if self.count == 0 { Size::ZERO } else { size(self.extent(), 22.0) })
    }
    fn paint(&mut self, st: &mut (Animated<f32>, Animated<f32>), cx: &mut PaintCx<S>) {
        if self.count == 0 {
            return;
        }
        let page = self.current() as f32;
        let at = cx.animate(&mut st.0, page, Spring::SNAPPY);
        let first = cx.animate(&mut st.1, self.first(page), Spring::SNAPPY).max(0.0);
        let env = cx.env().clone();
        let r = cx.bounds();
        let left = r.center().x - self.extent() / 2.0;
        let k = if env.disabled { 0.42 } else { 1.0 };
        let ease = |t: f32| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        for i in (first.floor() as usize)..((first + MAX_DOTS as f32).ceil() as usize).min(self.count) {
            // The current page is a longer dot, so it does not rely on colour alone.
            let away = i as f32 - at;
            let near = ease(1.0 - away.abs());
            let slot = i as f32 - first;
            let x = left + (slot + 1.0 + ease(away.abs()).copysign(away) * 0.22) * DOT_STEP;
            // Dots shrink towards an end behind which there are more, bit by bit as those
            // begin to move out of view.
            let edge = |more: f32, d: f32| 1.0 - more.clamp(0.0, 1.0) * (1.0 - ((d + 1.0) / 2.0).clamp(0.0, 1.0));
            let after = self.count as f32 - first - MAX_DOTS as f32;
            let s = edge(first, slot).min(edge(after, MAX_DOTS as f32 - 1.0 - slot));
            let dot = Rect::from_center_size(pt(x, r.center().y), size((DOT + near * 10.0) * s, DOT * s));
            let color = Emphasis::Tertiary.color(&env).mix(env.label(), near);
            cx.scene.fill(dot, Corners::CAPSULE, color.fade(k));
        }
        cx.focus_ring(r, r.h / 2.0);
    }
    fn event(&mut self, st: &mut (Animated<f32>, Animated<f32>), cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() || self.count == 0 {
            return;
        }
        let at = self.current();
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                let x = p.pos.x - cx.bounds().center().x + self.extent() / 2.0;
                let i = (x / DOT_STEP - 1.0 + st.1.value()).round().max(0.0);
                cx.stop();
                self.go(cx, i as usize);
            }
            Event::KeyDown(k) => {
                let to = match &k.key {
                    crate::Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => at.saturating_sub(1),
                    crate::Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => at + 1,
                    crate::Key::Named(NamedKey::Home) => 0,
                    crate::Key::Named(NamedKey::End) => self.count - 1,
                    _ => return,
                };
                cx.stop();
                self.go(cx, to);
            }
            Event::Increment => self.go(cx, at + 1),
            Event::Decrement => self.go(cx, at.saturating_sub(1)),
            _ => {}
        }
    }
    fn access(&self, _: &(Animated<f32>, Animated<f32>), cx: &AccessCx) -> Option<accesskit::Node> {
        if self.count == 0 {
            return None;
        }
        let mut n = cx.node(accesskit::Role::Slider, self.label.clone());
        let l = Locale::shared();
        n.set_value(format!("{} / {}", l.plain(self.current() + 1), l.plain(self.count)));
        n.add_action(accesskit::Action::Increment);
        n.add_action(accesskit::Action::Decrement);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.count > 1
    }
}

// ---- label and empty state ---------------------------------------------------

/// An icon with text. Create one with [`label`].
#[must_use]
pub struct Label {
    icon: Icon,
    text: String,
    role: TextRole,
    emphasis: Emphasis,
    color: Option<Color>,
}
/// Places an icon before a text. The icon takes the same width whatever its shape, so
/// labels below each other line up.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// label(icons::MAP_PIN, "Kyoto").secondary()
/// # }
/// ```
pub fn label(icon: Icon, text: impl Into<String>) -> Label {
    Label { icon, text: text.into(), role: TextRole::Body, emphasis: Emphasis::Primary, color: None }
}
impl Label {
    /// The step in the type scale, for the icon as well.
    pub fn role(mut self, r: TextRole) -> Self {
        self.role = r;
        self
    }
    /// How strongly the text stands out.
    pub fn emphasis(mut self, e: Emphasis) -> Self {
        self.emphasis = e;
        self
    }
    /// Makes the text less prominent.
    pub fn secondary(self) -> Self {
        self.emphasis(Emphasis::Secondary)
    }
    /// Colours only the icon.
    pub fn icon_color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
}
impl<S: 'static> View<S> for Label {
    fn el(self) -> El<S> {
        El::new(self)
    }
}
impl<S: 'static> Widget<S> for Label {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut crate::BuildCx<S>) {
        let s = (self.role.style(cx.theme()).size * 1.2).round();
        let mut i = icon(self.icon).size(s).emphasis(self.emphasis);
        if let Some(c) = self.color {
            i = i.color(c);
        }
        let t = text(std::mem::take(&mut self.text)).role(self.role).emphasis(self.emphasis);
        cx.children.push(row((i, t)).items(Align::Baseline).gap((s * 0.45).round()).el());
    }
}

/// Stands in for content that does not exist yet. Create one with [`empty_state`].
#[must_use]
pub struct EmptyState<S: 'static> {
    icon: Icon,
    title: String,
    message: Option<String>,
    action: Option<El<S>>,
}
/// Explains why there is nothing to see, and what to do about it. It takes all the
/// space it is offered.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # impl App { fn compose(&mut self) {} }
/// # fn view(app: &App) -> impl View<App> {
/// empty_state(icons::INBOX, "No messages")
///     .message("Messages you receive will appear here.")
///     .action(button("Write one").on_press(|app: &mut App, _| app.compose()))
/// # }
/// ```
pub fn empty_state<S: 'static>(icon: Icon, title: impl Into<String>) -> EmptyState<S> {
    EmptyState { icon, title: title.into(), message: None, action: None }
}
impl<S: 'static> EmptyState<S> {
    /// A sentence below the title.
    pub fn message(mut self, m: impl Into<String>) -> Self {
        self.message = Some(m.into());
        self
    }
    /// Something to press, below the message.
    pub fn action(mut self, v: impl View<S>) -> Self {
        self.action = Some(v.el());
        self
    }
}
impl<S: 'static> View<S> for EmptyState<S> {
    fn el(self) -> El<S> {
        let mut c = column((
            icon(self.icon).size(44.0).weight(1.5).emphasis(Emphasis::Tertiary).padding((0.0, 0.0, 8.0, 0.0)),
            text(self.title).title3().balanced().text_align(TextAlign::Center),
        ))
        .gap(6.0)
        .items(Align::Center);
        if let Some(m) = self.message {
            c = c.child(text(m).callout().secondary().balanced().text_align(TextAlign::Center));
        }
        if let Some(a) = self.action {
            c = c.child(a.padding((10.0, 0.0, 0.0, 0.0)));
        }
        c.max_width(300.0).padding(20.0).center()
    }
}

// ---- skeleton ----------------------------------------------------------------

/// The outline of content that is still loading. Create one with [`skeleton`].
#[must_use]
pub struct Skeleton {
    lines: usize,
    circle: Option<f32>,
    radius: f32,
}
/// A shimmering bar that takes the available width. Use [`size`](View::size) for other
/// shapes.
///
/// Like all indicators without an end, it asks for frames as long as it is visible, so
/// [`Harness::settle`](crate::Harness::settle) panics while one is on screen. Turn on
/// [`Settings::reduce_motion`](crate::Settings) in such tests, which makes it stand
/// still.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// skeleton().size(120.0, 16.0)
/// # }
/// ```
pub fn skeleton() -> Skeleton {
    Skeleton { lines: 1, circle: None, radius: 6.0 }
}
/// Several bars that look like a paragraph.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// skeleton_text(3)
/// # }
/// ```
pub fn skeleton_text(lines: usize) -> Skeleton {
    Skeleton { lines: lines.clamp(1, 1000), ..skeleton() }
}
/// A disc, in place of an avatar.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// row((skeleton_circle(36.0), skeleton_text(2).flex(1.0)))
/// # }
/// ```
pub fn skeleton_circle(diameter: f32) -> Skeleton {
    Skeleton { circle: Some(diameter), ..skeleton() }
}
const LINE: f32 = 12.0;
const LINE_STEP: f32 = 21.0;
impl Skeleton {
    /// Corner radius of the bars.
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
}
impl_view!(Skeleton);
impl<S: 'static> Widget<S> for Skeleton {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        if let Some(d) = self.circle {
            return c.clamp(Size::square(d));
        }
        let w = if c.max.w.is_finite() { c.max.w } else { 160.0 };
        c.clamp(size(w, self.lines.saturating_sub(1) as f32 * LINE_STEP + LINE))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let k = cx.theme().colors.clone();
        let base = k.tertiary_fill;
        // One band of light passes over the whole window, so that all placeholders
        // shimmer together.
        let band = phase(cx, r, 1.7).map(|t| {
            let w = cx.window_size().w.clamp(400.0, 1200.0);
            (t * (w + 480.0) - 240.0, 170.0)
        });
        let mut bar = |r: Rect, radius: Corners| {
            let Some((x, half)) = band else { return cx.scene.fill(r, radius, base) };
            let at = |x: f32| (x - r.x) / r.w.max(1.0);
            let stops = vec![(at(x - half), base), (at(x), k.fill), (at(x + half), base)];
            let kind = GradientKind::Linear { start: pt(0.0, 0.0), end: pt(1.0, 0.0) };
            cx.scene.fill(r, radius, Gradient { kind, stops });
        };
        if self.circle.is_some() {
            bar(r, Corners::CAPSULE);
        } else if self.lines <= 1 {
            bar(r, Corners::all(self.radius));
        } else {
            for i in 0..self.lines {
                let w = if i + 1 == self.lines { 0.62 } else { 1.0 - (i % 3) as f32 * 0.04 };
                bar(rect(r.x, r.y + i as f32 * LINE_STEP, r.w * w, LINE), Corners::all(self.radius));
            }
        }
    }
}

// ---- key caps ----------------------------------------------------------------

/// A keyboard shortcut as key caps. Create one with [`kbd`].
#[must_use]
pub struct Kbd {
    keys: Vec<String>,
}
/// Shows a shortcut in the way of the platform: `kbd("cmd+shift+s")` has the symbols of
/// macOS there, and reads Ctrl, Shift, S elsewhere. Text that is not a shortcut is
/// shown as it is.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// row((text("Search"), spacer(), kbd("cmd+k")))
/// # }
/// ```
pub fn kbd(shortcut: &str) -> Kbd {
    let Some(s) = Shortcut::parse(shortcut) else { return Kbd { keys: vec![shortcut.to_owned()] } };
    let all = s.label();
    let key = Shortcut { key: s.key, mods: crate::Modifiers::NONE }.label();
    let mods = all.strip_suffix(&key).unwrap_or_default();
    let mut keys: Vec<String> = if cfg!(target_os = "macos") {
        mods.chars().map(String::from).collect()
    } else {
        mods.split('+').filter(|m| !m.is_empty()).map(String::from).collect()
    };
    keys.push(key);
    Kbd { keys }
}
impl_view!(Kbd);
fn cap_font(env: &Env) -> TextStyle {
    env.theme.typography.caption.clone().size(env.size.font_size() * 0.87).weight(550.0)
}
impl Kbd {
    /// Width of a cap for a text of this width.
    fn cap(text: f32, h: f32) -> f32 {
        (text + h * 0.56).ceil().max(h)
    }
}
impl<S: 'static> Widget<S> for Kbd {
    type State = ();
    fn env(&self, env: &mut Env) {
        // Shortcuts are read from left to right everywhere.
        env.direction = LayoutDirection::LeftToRight;
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let h = (env.size.height() * 0.66).round();
        let mut w = -3.0;
        for k in &self.keys {
            let l = cx.text(k, &cap_font(&env), TextOptions::default());
            w += Kbd::cap(l.size().w, h) + 3.0;
            cx.set_baseline(Some((h - l.size().h) / 2.0 + l.baseline()));
        }
        c.clamp(size(w, h))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (r, k) = (cx.bounds(), &env.theme.colors);
        let h = (env.size.height() * 0.66).round().min(r.h);
        let radius = h * 0.28;
        let mut x = r.x;
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        for key in &self.keys {
            let l = cx.text(key, &cap_font(&env), TextOptions::default());
            let cap = rect(x, r.center().y - h / 2.0, Kbd::cap(l.size().w, h), h);
            if env.on_glass {
                cx.scene.fill(cap, radius, k.tertiary_fill);
            } else {
                // The darker edge below makes it look like a key.
                cx.scene.fill(
                    cap,
                    radius,
                    k.separator.over(k.surface).darken(if env.theme.is_dark() { 0.3 } else { 0.1 }),
                );
                cx.scene.fill(rect(cap.x, cap.y, cap.w, cap.h - 1.5), radius, k.raised);
                cx.scene.stroke(cap, radius, 1.0 / cx.scale_factor(), k.separator);
            }
            center_text(cx, &l, cap.translate(pt(0.0, -0.5)), k.secondary_label);
            x += cap.w + 3.0;
        }
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &(), _: &AccessCx) -> Option<accesskit::Node> {
        let mut n = accesskit::Node::new(accesskit::Role::Label);
        n.set_value(self.keys.join("+"));
        Some(n)
    }
}
