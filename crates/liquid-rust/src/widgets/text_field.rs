//! Single-line text input.

use std::cell::Cell;
use std::rc::Rc;

use accesskit::{Action as Act, HasPopup, Invalid, Role};

pub use super::editing::TextFieldStyle;
use super::editing::{EditState, Editable, control_height, editable_builders, paint_surface};
use super::suggestions::{self, Choose, Suggesting, Suggestions};
use crate::words::tr;
use crate::{
    AccessCx, Animated, Binding, BuildCx, Constraints, Corners, Cursor, Cx, El, Emphasis, Env, Event, EventCx, Icon,
    Id, Insets, Key, LayoutCx, Modifiers, NamedKey, PaintCx, PressState, Rect, Shortcut, Size, Spring, TextAlign,
    TextStyle, View, WheelEvent, WheelPhase, Widget, icons, pt, rect, size, text,
};

/// Edits one line of text. Create one with [`text_field`], [`secure_field`] or
/// [`search_field`].
#[must_use]
pub struct TextField<S: 'static> {
    ed: Editable<S>,
    leading: Option<Icon>,
    trailing: Option<Icon>,
    clearable: bool,
    search: bool,
    radius: Option<f32>,
    error: Option<String>,
    suggestions: Option<Suggestions>,
    drives: Option<Rc<dyn Fn() -> Option<Id>>>,
}

/// Edits one line of text.
///
/// The app's value is what counts: if [`on_change`](TextField::on_change) stores
/// something else than was typed, the field shows that.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { name: String }
/// # impl App { fn save(&mut self) {} }
/// # fn view(app: &App) -> impl View<App> {
/// text_field(bind!(app.name)).placeholder("Name").on_submit(|app, _| app.save())
/// # }
/// ```
pub fn text_field<S: 'static>(value: impl Into<Binding<S, String>>) -> TextField<S> {
    TextField {
        ed: Editable::new(value.into(), false),
        leading: None,
        trailing: None,
        clearable: false,
        search: false,
        radius: None,
        error: None,
        suggestions: None,
        drives: None,
    }
}

/// Edits a password. It is drawn as bullets, with a button to reveal it, and cannot be
/// copied or read by assistive technology.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { password: String }
/// # fn view(app: &App) -> impl View<App> {
/// secure_field(bind!(app.password)).placeholder("Password")
/// # }
/// ```
pub fn secure_field<S: 'static>(value: impl Into<Binding<S, String>>) -> TextField<S> {
    let mut f = text_field(value);
    f.ed.secure = true;
    f
}

/// A capsule for search terms. Escape and a button clear it, Ctrl+F (⌘F on a Mac) goes there
/// from anywhere in the window, unless the app uses that for something else, and the Down key
/// goes on to the list after it, as does Escape when there is nothing to clear.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { query: String }
/// # fn view(app: &App) -> impl View<App> {
/// search_field(bind!(app.query)).placeholder("Search notes")
/// # }
/// ```
pub fn search_field<S: 'static>(value: impl Into<Binding<S, String>>) -> TextField<S> {
    let f = text_field(value).icon(icons::SEARCH).clear_button().placeholder(tr("Search"));
    TextField { search: true, ..f }
}

impl<S: 'static> TextField<S> {
    editable_builders!();

    /// Runs when Enter is pressed.
    pub fn on_submit(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.ed.on_submit = Some(Rc::new(f));
        self
    }
    /// An icon before the text.
    pub fn icon(mut self, i: Icon) -> Self {
        self.leading = Some(i);
        self
    }
    /// An icon after the text.
    pub fn trailing_icon(mut self, i: Icon) -> Self {
        self.trailing = Some(i);
        self
    }
    /// Shows a button that clears the text while there is any.
    pub fn clear_button(mut self) -> Self {
        self.clearable = true;
        self
    }
    /// Marks the text as invalid and says why below the field.
    pub fn error(mut self, message: Option<&str>) -> Self {
        self.error = message.map(str::to_owned);
        self
    }
    /// Offers `options` below the field, of which those that contain what was typed are
    /// shown. The user can choose one with the arrow keys and Enter, or type something else.
    /// The arrow at the end of the field and the Down key show all of them.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { city: String }
    /// # fn view(app: &App) -> impl View<App> {
    /// text_field(bind!(app.city)).placeholder("City").suggestions(["Kyoto", "Oslo", "Osaka"])
    /// # }
    /// ```
    pub fn suggestions<T: Into<String>>(mut self, options: impl IntoIterator<Item = T>) -> Self {
        let options = options.into_iter().map(Into::into).collect();
        self.suggestions = Some(Suggestions { options, filter: true });
        self
    }
    /// Like [`suggestions`](TextField::suggestions), but shows all of `options` in the order
    /// given, for apps that pick them by themselves, such as from the answer of a server.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { query: String, answers: Vec<String> }
    /// # impl App { fn ask_server(&mut self, _: &mut Cx) {} }
    /// # fn view(app: &App) -> impl View<App> {
    /// search_field(bind!(app.query).and_then(|app, cx| app.ask_server(cx))).suggestions_as_given(&app.answers)
    /// # }
    /// ```
    pub fn suggestions_as_given<T: Into<String>>(self, options: impl IntoIterator<Item = T>) -> Self {
        let mut f = self.suggestions(options);
        f.suggestions.as_mut().unwrap().filter = false;
        f
    }
    /// Says which row of a list the keyboard is on that something around the field shows.
    pub(super) fn drives(mut self, row: Rc<dyn Fn() -> Option<Id>>) -> Self {
        self.drives = Some(row);
        self
    }
}
impl<S: 'static> View<S> for TextField<S> {
    fn el(self) -> El<S> {
        let message = self.error.clone().map(|text| Message { text, plain: self.ed.surface == TextFieldStyle::Plain });
        let mut children = vec![El::new(Field(self))];
        children.extend(message.map(El::new));
        El::with_children(WithMessage, children)
    }
}

/// Makes room for an error message below the field.
struct WithMessage;
#[derive(Default)]
struct MessageRoom {
    /// A share, because containers may try several widths in which the height differs.
    share: Animated<f32>,
    height: f32,
}
impl<S: 'static> Widget<S> for WithMessage {
    type State = MessageRoom;
    fn layout(&mut self, st: &mut MessageRoom, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let some = cx.child_count() > 1;
        if some {
            st.height = cx.layout_child(1, Constraints::up_to(size(c.max.w, f32::INFINITY))).h;
        }
        let room = cx.animate(&mut st.share, some as u8 as f32, Spring::SMOOTH).max(0.0) * st.height;
        let s = cx.layout_child(0, c.shrink(0.0, room));
        cx.place_child(0, pt(0.0, 0.0));
        if some {
            // Slides out from behind the field.
            cx.place_child(1, pt(0.0, s.h - st.height + room));
        }
        let b = cx.child_baseline(0);
        cx.set_baseline(b);
        c.clamp(size(s.w, s.h + room))
    }
    fn paint(&mut self, st: &mut MessageRoom, cx: &mut PaintCx<S>) {
        if cx.child_count() > 1 {
            cx.scene.push_opacity((st.share.value() * 1.5 - 0.5).clamp(0.0, 1.0));
            cx.paint_child(1);
            cx.scene.pop_opacity();
        }
        cx.paint_child(0);
    }
}
struct Message {
    text: String,
    plain: bool,
}
impl<S: 'static> Widget<S> for Message {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        let red = cx.env().ink(cx.theme().colors.red);
        // Starts where the text in the field does.
        let x = if self.plain { 0.0 } else { cx.env().size.padding() * 0.72 };
        let t = text(self.text.clone()).footnote().color(red);
        cx.children.push(t.padding(Insets::new(5.0, x, 0.0, x)));
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Label, "");
        n.set_value(self.text.clone());
        // It appears while the focus is in the field, and has to be heard then.
        n.set_live(accesskit::Live::Polite);
        cx.as_one();
        Some(n)
    }
}

#[derive(Default)]
struct FieldState {
    edit: EditState,
    focus: Animated<f32>,
    hover: Animated<f32>,
    error: Animated<f32>,
    /// The secret is shown in clear.
    revealed: Rc<Cell<bool>>,
    /// The clear button was pressed, so the next change comes from the user.
    cleared: Rc<Cell<bool>>,
    suggesting: Rc<Suggesting>,
}

impl<S: 'static> TextField<S> {
    fn capsule(&self) -> bool {
        self.search || self.ed.surface == TextFieldStyle::Glass
    }
    /// Space before the text and before the first button.
    fn edge(&self, env: &Env) -> f32 {
        match self.ed.surface {
            TextFieldStyle::Plain => 0.0,
            _ if self.capsule() => env.size.padding() * 0.86,
            _ => env.size.padding() * 0.72,
        }
    }
    /// Where the text goes, relative to the field.
    fn text_area(&self, env: &Env, s: Size, line: f32, buttons: f32) -> Rect {
        let (pad, icon) = (self.edge(env), env.size.icon_size());
        let left = pad + self.leading.map_or(0.0, |_| icon + icon * 0.45);
        let right = if buttons > 0.0 { buttons } else { pad } + self.trailing.map_or(0.0, |_| icon * 1.45);
        rect(left, (s.h - line) / 2.0, (s.w - left - right).max(0.0), line)
    }
}

/// The widget behind [`TextField`]. Separate, so that its state stays private.
struct Field<S: 'static>(TextField<S>);
impl<S: 'static> Field<S> {
    /// Puts a suggestion into the field, as something the user has done.
    fn choose(&self, st: &FieldState) -> Choose<S> {
        let (set, cleared) = (self.0.ed.set.clone(), st.cleared.clone());
        Rc::new(move |cx, text| {
            if let Some(set) = &set {
                cleared.set(true);
                cx.change(set, text);
            }
        })
    }
    /// Lets the suggestions see an event first. Returns whether that was all there is to it.
    fn suggest(&self, st: &mut FieldState, cx: &mut EventCx<S>, e: &Event) -> bool {
        if *e == Event::FocusOut {
            st.suggesting.close(cx);
        }
        if self.0.suggestions.is_none() || !self.0.ed.is_editable() || cx.is_disabled() {
            return false;
        }
        let used = match e {
            // While text is being composed, the keys belong to the input method.
            Event::KeyDown(k) if st.edit.doc_mut().preedit().is_none() => st.suggesting.key(cx, k, &self.choose(st)),
            Event::OverlayDismissed(suggestions::OVERLAY) => {
                st.suggesting.close(cx);
                true
            }
            _ => false,
        };
        if used {
            cx.stop();
        }
        used
    }
}
impl<S: 'static> Widget<S> for Field<S> {
    type State = FieldState;

    fn build(&mut self, st: &mut FieldState, cx: &mut BuildCx<S>) {
        st.edit.sync(&self.0.ed.value, st.cleared.take(), cx.now());
        st.edit.adopt(&self.0.ed);
        st.edit.show_overlays(cx, &self.0.ed);
        let owner = cx.id();
        if self.0.search {
            let find = Shortcut { key: Key::Character("f".into()), mods: Modifiers::COMMAND };
            cx.shortcut(find, Rc::new(move |_, cx| cx.core.set_focus(Some(owner), true)));
        }
        if !self.0.ed.is_editable() || cx.is_disabled() {
            st.suggesting.end();
        } else if let Some(s) = &self.0.suggestions {
            let label = if self.0.ed.label.is_empty() { &self.0.ed.placeholder } else { &self.0.ed.label };
            st.suggesting.show(cx, s, st.edit.text(), label, self.choose(st));
            if !self.0.search {
                let state = st.suggesting.clone();
                let press = Rc::new(move |cx: &mut EventCx<S>| state.toggle(cx));
                let (icon, visible) = (Some(icons::CHEVRON_DOWN), !s.options.is_empty());
                cx.children.push(El::new(FieldButton { owner, icon, label: "Suggestions", visible, press }));
            }
        }
        if self.0.clearable {
            let (set, cleared) = (self.0.ed.set.clone(), st.cleared.clone());
            let press = move |cx: &mut EventCx<S>| {
                if let Some(set) = &set {
                    cleared.set(true);
                    cx.change(set, String::new());
                }
            };
            let visible = self.0.ed.is_editable() && !st.edit.text().is_empty();
            cx.children.push(FieldButton::clear(owner, visible, Rc::new(press)));
        }
        if self.0.ed.secure {
            let shown = st.revealed.get();
            let (icon, label) = if shown { (icons::EYE_OFF, "Hide") } else { (icons::EYE, "Show") };
            let revealed = st.revealed.clone();
            let press = move |cx: &mut EventCx<S>| {
                revealed.set(!revealed.get());
                cx.request_rebuild();
            };
            let b = FieldButton { owner, icon: Some(icon), label, visible: true, press: Rc::new(press) };
            cx.children.push(El::new(b));
        }
    }

    fn layout(&mut self, st: &mut FieldState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let style = self.0.ed.font(&env, cx.scale_factor());
        let masked = self.0.ed.secure && !st.revealed.get();
        let line = {
            let sys = cx.text_system();
            let sys = &mut *sys.borrow_mut();
            st.edit.one_line(style, masked);
            st.edit.doc_mut().layout(sys, 0)
        };
        let h = if self.0.ed.surface == TextFieldStyle::Plain {
            line.size().h
        } else {
            control_height(&env, line.size().h)
        };
        let own = c.clamp(size(if c.max.w.is_finite() { c.max.w } else { 220.0 }, h));
        let mut x = own.w;
        let bh = own.h.min(env.size.height());
        for i in (0..cx.child_count()).rev() {
            let s = cx.layout_child(i, Constraints::up_to(size(f32::INFINITY, bh)));
            x -= s.w;
            cx.place_child(i, pt(x, ((own.h - s.h) / 2.0).round()));
        }
        cx.set_baseline(Some(((own.h - line.size().h) / 2.0).round() + line.baseline()));
        own
    }

    fn paint(&mut self, st: &mut FieldState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let hovered = cx.is_hovered() && self.0.ed.is_editable();
        let focus = cx.animate(&mut st.focus, cx.is_focused() as u8 as f32, Spring::FADE);
        let hover = cx.animate(&mut st.hover, hovered as u8 as f32, Spring::QUICK);
        let error = cx.animate(&mut st.error, self.0.error.is_some() as u8 as f32, Spring::QUICK);
        let radius = self.0.radius.unwrap_or(if self.0.capsule() { r.h / 2.0 } else { (r.h * 0.31).min(14.0) });

        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        paint_surface(cx, self.0.ed.surface, r, radius, (focus, hover, error));
        let buttons = (0..cx.child_count()).map(|i| cx.child_bounds(i).w).sum();
        let line = st.edit.doc_mut().height();
        let area = self.0.text_area(&env, r.size(), line, buttons).translate(r.origin());
        let icon = env.size.icon_size();
        let quiet = env.foreground.map_or(env.theme.colors.secondary_label, |c| c.fade(0.68));
        let at = |x: f32| rect(x, (r.center().y - icon / 2.0).round(), icon, icon);
        if let Some(i) = self.0.leading {
            cx.scene.icon(i, at(r.x + self.0.edge(&env)), 2.0, quiet);
        }
        if let Some(i) = self.0.trailing {
            cx.scene.icon(i, at(area.right() + icon * 0.45), 2.0, quiet);
        }
        st.edit.paint(cx, &self.0.ed, area, Insets::ZERO);
        cx.paint_children();
        cx.scene.pop_opacity();
    }

    fn event(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, e: &Event) {
        if self.suggest(st, cx, e) {
            return;
        }
        if let Event::KeyDown(k) = e
            && self.0.search
            && k.is(NamedKey::Escape)
            && self.0.ed.is_editable()
            && !st.edit.text().is_empty()
            && !cx.is_disabled()
        {
            cx.stop();
            return st.edit.clear(cx, &self.0.ed);
        }
        if let Event::Wheel(w) = e {
            // Only sideways, so that a page can be scrolled with the pointer over a field.
            let begins = w.phase == WheelPhase::Began && w.delta == Default::default();
            let sideways = (w.delta.x.abs() > w.delta.y.abs() || begins) && cx.is_focused();
            let real = if cx.env().direction.is_rtl() { w.delta.mirrored(0.0) } else { w.delta };
            // The end of a gesture has no direction.
            let ends = w.phase == WheelPhase::Ended && st.edit.scroll.is_held();
            if (sideways || ends) && st.edit.scroll.wheel(&WheelEvent { delta: real, ..*w }, true, false, cx.now()) {
                cx.stop();
                cx.request_frame();
            }
        }
        let typed = self.0.suggestions.is_some() && matches!(e, Event::KeyDown(_) | Event::Ime(_));
        let before = typed.then(|| st.edit.text().to_owned());
        st.edit.event(cx, e, &self.0.ed);
        if let Event::KeyDown(k) = e {
            cx.core.leaves_search =
                self.0.search && k.mods == Modifiers::NONE && (k.is(NamedKey::ArrowDown) || k.is(NamedKey::Escape));
        }
        if before.is_some_and(|b| b != st.edit.text()) {
            st.suggesting.typed(cx, st.edit.text());
        }
    }

    fn access(&self, st: &FieldState, cx: &AccessCx) -> Option<accesskit::Node> {
        let role = match () {
            _ if self.0.ed.secure => Role::PasswordInput,
            _ if self.0.suggestions.is_some() || self.0.drives.is_some() => Role::EditableComboBox,
            _ if self.0.search => Role::SearchInput,
            _ => Role::TextInput,
        };
        let label = if self.0.ed.label.is_empty() { &self.0.ed.placeholder } else { &self.0.ed.label };
        let mut n = cx.node(role, label.clone());
        st.edit.access(cx, &self.0.ed, &mut n);
        self.0.ed.describe(&mut n);
        if self.0.suggestions.is_some() {
            n.set_has_popup(HasPopup::Listbox);
            n.set_expanded(st.suggesting.is_open());
            if let Some(row) = st.suggesting.active_row() {
                n.set_active_descendant(accesskit::NodeId(row.0 as _));
            }
        }
        if let Some(row) = &self.0.drives {
            n.set_has_popup(HasPopup::Listbox);
            n.set_expanded(true);
            if let Some(row) = row() {
                n.set_active_descendant(accesskit::NodeId(row.0 as _));
            }
        }
        if let Some(e) = &self.0.error {
            n.set_invalid(Invalid::True);
            n.set_description(e.clone());
        }
        Some(n)
    }
    fn adapts(&self) -> bool {
        self.0.ed.surface == TextFieldStyle::Glass
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, st: &FieldState) -> Option<Cursor> {
        st.edit.cursor()
    }
}

pub(super) type Press<S> = Rc<dyn Fn(&mut EventCx<S>)>;

/// A small button inside a field. It leaves keyboard focus with the text.
pub(super) struct FieldButton<S: 'static> {
    owner: Id,
    /// `None` is the clear button, which has a drawing of its own.
    icon: Option<Icon>,
    label: &'static str,
    visible: bool,
    press: Press<S>,
}
impl<S: 'static> FieldButton<S> {
    /// A button that empties the field `owner`, for as long as there is something in it.
    pub fn clear(owner: Id, visible: bool, press: Press<S>) -> El<S> {
        El::new(FieldButton { owner, icon: None, label: "Clear", visible, press })
    }
}
#[derive(Default)]
pub(super) struct FieldButtonState {
    press: PressState,
    shown: Animated<f32>,
}
impl<S: 'static> Widget<S> for FieldButton<S> {
    type State = FieldButtonState;
    fn layout(&mut self, _: &mut FieldButtonState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(size(cx.env().size.icon_size() + 16.0, cx.env().size.height()))
    }
    fn paint(&mut self, st: &mut FieldButtonState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.press.animate(cx);
        let shown = cx.animate(&mut st.shown, self.visible as u8 as f32, Spring::QUICK);
        if shown <= 0.01 {
            return;
        }
        let env = cx.env().clone();
        let at = cx.bounds().center();
        let k = &env.theme.colors;
        cx.scene.push_opacity(shown.min(1.0));
        cx.scene.push_transform(0.7 + 0.3 * shown - 0.08 * press, at, pt(0.0, 0.0));
        let s = env.size.icon_size();
        let c = Emphasis::Tertiary.color(&env).mix(Emphasis::Secondary.color(&env), hover * 0.6 + press * 0.4);
        match self.icon {
            Some(i) => cx.scene.icon(
                i,
                Rect::from_center_size(at, Size::square(s)),
                2.0,
                Emphasis::Secondary.color(&env).mix(env.label(), hover * 0.6),
            ),
            None => {
                cx.scene.fill(Rect::from_center_size(at, Size::square(s * 0.94)), Corners::CAPSULE, c);
                let x = if env.theme.is_dark() { k.background } else { k.surface };
                cx.scene.icon(icons::X, Rect::from_center_size(at, Size::square(s * 0.68)), 3.2, x);
            }
        }
        cx.scene.pop_transform();
        cx.scene.pop_opacity();
    }
    fn event(&mut self, st: &mut FieldButtonState, cx: &mut EventCx<S>, e: &Event) {
        if st.press.event(cx, e) {
            (self.press)(cx);
            cx.core.set_focus(Some(self.owner), false);
        }
    }
    fn access(&self, _: &FieldButtonState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = self.visible.then(|| cx.node(Role::Button, tr(self.label)))?;
        n.add_action(Act::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        self.visible
    }
    fn cursor(&self, _: &FieldButtonState) -> Option<Cursor> {
        Some(Cursor::Default)
    }
}
