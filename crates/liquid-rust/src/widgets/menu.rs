//! Menus: menu buttons, context menus, the menu bar and the picker.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use accesskit::{HasPopup, Role};

use super::button::paint_quiet;
use super::editing::{EditCommand, Edits};
use super::list::TypeAhead;
use crate::words::tr;
use crate::{
    AccessCx, Action, AnchorAlign, Binding, BuildCx, Button, Choice, Color, Constraints, ControlSize, Cx, Edge, El,
    Emphasis, Env, Event, EventCx, Glass, Icon, Id, Insets, Key, KeyEvent, LayoutCx, Modifiers, NamedKey, OnChange,
    Overlay, PaintCx, Placement, Point, PointerButton, PressState, Rect, ScrollState, Shortcut, Size, TextOptions,
    TextStyle, Transition, View, Widget, button, icons, impl_view, key_of, pt, rect, size,
};

// ---- data model ----------------------------------------------------------------

/// The contents of a menu. Create one with [`menu`]. Cloning is cheap.
#[must_use]
pub struct Menu<S: 'static> {
    pub(crate) items: Rc<[MenuItem<S>]>,
}
impl<S: 'static> Clone for Menu<S> {
    fn clone(&self) -> Self {
        Menu { items: self.items.clone() }
    }
}

/// Collects menu items.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # impl App { fn duplicate(&mut self) {} fn delete(&mut self) {} }
/// # fn view(app: &App) -> Menu<App> {
/// menu([
///     menu_item("Duplicate").icon(icons::COPY).shortcut("cmd+d").on_select(|app: &mut App, _| app.duplicate()),
///     menu_item("Share").submenu(menu([menu_item("Copy link"), menu_item("Email")])),
///     menu_separator(),
///     menu_item("Delete").destructive().on_select(|app: &mut App, _| app.delete()),
/// ])
/// # }
/// ```
pub fn menu<S: 'static>(items: impl IntoIterator<Item = MenuItem<S>>) -> Menu<S> {
    Menu { items: items.into_iter().collect() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Item,
    Separator,
    Header,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Check(bool),
    Radio(bool),
}

/// One line of a [`Menu`]. Create one with [`menu_item`], [`menu_header`] or
/// [`menu_separator`].
#[must_use]
pub struct MenuItem<S: 'static> {
    pub(crate) kind: Kind,
    pub(crate) label: String,
    pub(crate) icon: Option<Icon>,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) mark: Option<Mark>,
    pub(super) destructive: bool,
    pub(crate) disabled: bool,
    pub(super) keep_open: bool,
    pub(crate) about: bool,
    /// What it does to the text that has the focus, in place of `action`.
    pub(crate) edit: Option<EditCommand>,
    pub(crate) action: Option<Action<S>>,
    pub(crate) submenu: Option<Menu<S>>,
}

/// Something that can be chosen from a menu.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { hidden: bool }
/// # fn view(app: &App) -> MenuItem<App> {
/// menu_item("Show hidden files").checked(app.hidden).on_select(|app: &mut App, _| app.hidden ^= true)
/// # }
/// ```
pub fn menu_item<S: 'static>(label: impl Into<String>) -> MenuItem<S> {
    MenuItem {
        kind: Kind::Item,
        label: label.into(),
        icon: None,
        shortcut: None,
        mark: None,
        destructive: false,
        disabled: false,
        keep_open: false,
        about: false,
        edit: None,
        action: None,
        submenu: None,
    }
}
/// Undo, Redo, Cut, Copy, Paste and Select all, for the text that has the keyboard focus. They
/// are pale while there is nothing for them to do.
///
/// Undo and Redo also run an app's own shortcuts for `cmd+z` and `cmd+shift+z` while no text
/// wants them. See [`History`](crate::History).
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn find(app: &mut App, cx: &mut Cx) {}
/// # fn view(app: &App) -> MenuBar<App> {
/// menu_bar([
///     ("File", menu([menu_item("New").shortcut("cmd+n")])),
///     ("Edit", edit_menu().and([menu_separator(), menu_item("Find…").shortcut("cmd+f").on_select(find)])),
/// ])
/// # }
/// ```
pub fn edit_menu<S: 'static>() -> Menu<S> {
    let item = |c: EditCommand| MenuItem {
        icon: Some(c.icon()),
        shortcut: Some(c.shortcut()),
        edit: Some(c),
        ..menu_item(tr(c.name()))
    };
    use EditCommand::*;
    let undo = [item(Undo), item(Redo), menu_separator()];
    menu(undo.into_iter().chain([item(Cut), item(Copy), item(Paste), item(SelectAll)]))
}

/// A small title above a group of items.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> Menu<App> {
/// menu([menu_header("Sort by"), menu_item("Name").selected(true), menu_item("Date").selected(false)])
/// # }
/// ```
pub fn menu_header<S: 'static>(label: impl Into<String>) -> MenuItem<S> {
    MenuItem { kind: Kind::Header, ..menu_item(label) }
}
/// A line between groups of items.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> Menu<App> {
/// menu([menu_item("Rename"), menu_separator(), menu_item("Delete").destructive()])
/// # }
/// ```
pub fn menu_separator<S: 'static>() -> MenuItem<S> {
    MenuItem { kind: Kind::Separator, ..menu_item("") }
}

impl<S: 'static> MenuItem<S> {
    /// Runs `f` when the item is chosen, by pointer, keyboard or shortcut.
    pub fn on_select(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some(Rc::new(f));
        self
    }
    /// An icon before the label.
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// Shows a key combination such as `"cmd+shift+s"` and makes it work: anywhere in
    /// the window for menu buttons and menu bars, and while keyboard focus is inside
    /// the view for context menus.
    ///
    /// # Panics
    ///
    /// If the shortcut cannot be parsed. See [`Shortcut::parse`].
    pub fn shortcut(mut self, s: &str) -> Self {
        self.shortcut = Some(Shortcut::parse(s).unwrap_or_else(|| panic!("invalid shortcut {s:?}")));
        self
    }
    /// Shows a checkmark for a setting that is on.
    pub fn checked(mut self, on: bool) -> Self {
        self.mark = Some(Mark::Check(on));
        self
    }
    /// Shows a checkmark for the current one of several choices.
    pub fn selected(mut self, on: bool) -> Self {
        self.mark = Some(Mark::Radio(on));
        self
    }
    /// Marks an action that deletes something.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// Pales the item and keeps it from being chosen, also with its shortcut.
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// Marks the item that tells about the app. On macOS it moves from the [`menu_bar`] into the
    /// menu of the app, in place of the one that shows what the system knows.
    pub fn about(mut self) -> Self {
        self.about = true;
        self
    }
    /// Leaves the menu open after the item was chosen, to change several settings.
    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }
    /// Opens another menu next to this item.
    pub fn submenu(mut self, m: Menu<S>) -> Self {
        self.submenu = Some(m);
        self
    }

    pub(crate) fn enabled(&self) -> bool {
        self.kind == Kind::Item && !self.disabled && self.submenu.as_ref().is_none_or(|m| !m.items.is_empty())
    }
    fn height(&self, m: &Metrics) -> f32 {
        match self.kind {
            Kind::Item => m.row,
            Kind::Header => m.row - 2.0,
            Kind::Separator => 11.0,
        }
    }
}

impl<S: 'static> Clone for MenuItem<S> {
    fn clone(&self) -> Self {
        let MenuItem { kind, icon, mark, destructive, disabled, keep_open, about, edit, .. } = *self;
        let (label, shortcut) = (self.label.clone(), self.shortcut.clone());
        let (action, submenu) = (self.action.clone(), self.submenu.clone());
        MenuItem { kind, label, icon, shortcut, mark, destructive, disabled, keep_open, about, edit, action, submenu }
    }
}

impl<S: 'static> Menu<S> {
    /// The same menu with more items at its end.
    pub fn and(self, items: impl IntoIterator<Item = MenuItem<S>>) -> Self {
        menu(self.items.iter().cloned().chain(items))
    }
    /// Pales what cannot be done to the text that has the focus.
    fn resolved(&self, can: &Edits) -> Self {
        if self.items.iter().all(|i| i.edit.is_none()) {
            return self.clone();
        }
        menu(self.items.iter().cloned().map(|mut i| {
            i.disabled |= i.edit.is_some_and(|c| !can.has(c));
            i
        }))
    }
    /// Visits every enabled item with a shortcut, including those in submenus. Those of
    /// [`edit_menu`] only tell what the text does by itself.
    fn shortcuts(&self, f: &mut dyn FnMut(&Shortcut, &Action<S>)) {
        for i in self.items.iter().filter(|i| i.enabled()) {
            if let (Some(s), Some(a)) = (&i.shortcut, &i.action) {
                f(s, a);
            }
            if let Some(m) = &i.submenu {
                m.shortcuts(f);
            }
        }
    }
    pub(super) fn register(&self, cx: &mut BuildCx<S>) {
        self.shortcuts(&mut |s, a| cx.shortcut(s.clone(), a.clone()));
    }
}

// ---- geometry ------------------------------------------------------------------

/// Space between the edge of a menu and its rows.
pub(super) const INSET: f32 = 6.0;
pub(super) const RADIUS: f32 = 14.0;
/// Space inside a row, before and after its contents.
pub(super) const PAD: f32 = 9.0;

pub(super) struct Metrics {
    pub row: f32,
    icon: f32,
    /// Width of the checkmark column.
    check: f32,
    /// Width of the icon column.
    icon_column: f32,
}
impl Metrics {
    pub fn new(cs: ControlSize) -> Self {
        let row = match cs {
            ControlSize::Small => 24.0,
            ControlSize::Regular => 28.0,
            ControlSize::Large => 38.0,
            ControlSize::ExtraLarge => 46.0,
        };
        let icon = cs.icon_size() - 0.5;
        Metrics { row, icon, check: icon + 3.0, icon_column: icon + 8.0 }
    }
}
pub(super) fn item_font(env: &Env) -> TextStyle {
    env.theme.typography.body.clone().size(env.size.font_size()).weight(450.0)
}

/// Whether the pointer, going from `a` to `p`, is on its way to `target` next to it.
fn heads_for(a: Point, p: Point, target: Rect) -> bool {
    if target.is_empty() || a == p {
        return false;
    }
    let x = if target.center().x >= a.x { target.x } else { target.right() };
    let (b, c) = (pt(x, target.y - 4.0), pt(x, target.bottom() + 4.0));
    let side = |u: Point, v: Point| (v.x - u.x) * (p.y - u.y) - (v.y - u.y) * (p.x - u.x);
    let (d, e, f) = (side(a, b), side(b, c), side(c, a));
    (d >= 0.0 && e >= 0.0 && f >= 0.0) || (d <= 0.0 && e <= 0.0 && f <= 0.0)
}

// ---- the open menu -------------------------------------------------------------

/// How a menu was opened, which decides the size of its rows and whether one is
/// highlighted right away.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Mouse,
    Touch,
    Keys,
}

/// Remembers under which conditions a menu was opened.
#[derive(Clone, Copy)]
struct Opened {
    how: How,
    window: Size,
    active: bool,
    /// The element or point the menu belongs to.
    at: Rect,
}
impl Opened {
    fn new<S: 'static>(cx: &EventCx<S>, how: How, at: Rect) -> Self {
        Opened { how, window: cx.window_size(), active: cx.is_window_active(), at }
    }
    /// Menus close when the window is resized or loses focus, as native ones do.
    fn holds<S: 'static>(&self, cx: &BuildCx<S>) -> bool {
        self.window == cx.window_size() && (!self.active || cx.is_window_active()) && !cx.is_disabled()
    }
}

/// The row that is highlighted when a menu receives keyboard focus.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    Nowhere,
    First,
    Row(usize),
}

/// What a menu shares with its rows and its submenu.
#[derive(Default)]
struct Link {
    active: Cell<Option<usize>>,
    /// The row whose submenu is open, and where it was at that time.
    open: Cell<Option<usize>>,
    row: Cell<Rect>,
    /// Where the open submenu is.
    sub: Cell<Rect>,
}

/// The floating part of a menu.
struct Panel<S: 'static> {
    menu: Menu<S>,
    /// What screen readers call it: the button or the title it belongs to.
    name: String,
    start: Start,
    /// Replaces the inherited control size.
    size: Option<ControlSize>,
    parent: Option<Rc<Link>>,
    bar: Option<Rc<BarLink>>,
}
impl_view!(Panel<S>);

#[derive(Default)]
struct PanelState {
    link: Rc<Link>,
    scroll: ScrollState,
    /// When the menu appeared.
    since: Option<f64>,
    /// The row under the pointer.
    over: Option<usize>,
    /// A recent pointer position, to tell where the pointer is heading.
    from: Point,
    travel: f32,
    /// When the row under the pointer opens its submenu or closes another one.
    timer: Option<f64>,
    pressed: bool,
    typed: TypeAhead,
    /// Where a mouse was seen last, unless the keyboard has been used since.
    mouse: Option<Point>,
    /// The scroll offset and time of the last frame.
    drawn: (f32, f64),
}

/// Declares the overlay of a menu that was opened by a control.
fn show<S: 'static>(cx: &mut BuildCx<S>, menu: &Menu<S>, name: &str, o: &Opened, start: Start, placement: Placement) {
    let size = (o.how == How::Touch).then(|| cx.env().size.max(ControlSize::Large));
    let start = if start == Start::Nowhere && o.how == How::Keys { Start::First } else { start };
    let panel = Panel { menu: menu.clone(), name: name.to_owned(), start, size, parent: None, bar: None };
    let mut overlay = Overlay::new(panel.el()).placement(placement).menu();
    if let Start::Row(_) = start {
        overlay = overlay.grow_from(o.at.center()).match_width(true);
    }
    cx.overlay(overlay);
}

impl<S: 'static> Panel<S> {
    fn row_at(&self, cx: &EventCx<S>, p: Point) -> Option<usize> {
        if !cx.bounds().contains(p) {
            return None;
        }
        (0..self.menu.items.len()).find(|i| {
            let r = cx.child_bounds(*i);
            p.y >= r.y && p.y < r.bottom() && self.menu.items[*i].enabled()
        })
    }
    /// The next row that can be chosen, going around at the end.
    fn step(&self, from: Option<usize>, back: bool) -> Option<usize> {
        let n = self.menu.items.len();
        let from = from.unwrap_or(if back { 0 } else { n.saturating_sub(1) });
        (1..=n).map(|d| if back { from + n - d } else { from + d } % n).find(|i| self.menu.items[*i].enabled())
    }
    fn highlight(&self, st: &mut PanelState, cx: &mut EventCx<S>, i: Option<usize>) {
        st.link.active.set(i);
        if let Some(i) = i {
            cx.focus_child(i);
        }
        cx.request_frame();
    }
    /// Highlights by keyboard, which also scrolls and closes a submenu.
    fn go(&self, st: &mut PanelState, cx: &mut EventCx<S>, i: Option<usize>) {
        let Some(i) = i else { return };
        st.mouse = None;
        self.highlight(st, cx, Some(i));
        let origin = cx.bounds().origin() - st.scroll.offset;
        st.scroll.reveal(cx.child_bounds(i).translate(-origin), INSET);
        st.timer = None;
        if st.link.open.get().is_some_and(|o| o != i) {
            st.link.open.set(None);
            cx.request_rebuild();
        }
    }
    fn open_submenu(&self, st: &mut PanelState, cx: &mut EventCx<S>, i: usize, focus: bool) {
        st.timer = None;
        st.link.row.set(cx.child_bounds(i));
        st.link.open.set(Some(i));
        if focus {
            cx.cx().focus(submenu_key(&st.link));
        }
        cx.request_rebuild();
    }
    fn select(&self, st: &mut PanelState, cx: &mut EventCx<S>, i: usize, keys: bool) {
        let Some(item) = self.menu.items.get(i).filter(|i| i.enabled()) else { return };
        if item.submenu.is_some() {
            self.open_submenu(st, cx, i, keys);
            return;
        }
        if let Some(a) = &item.action {
            cx.emit(a);
        }
        if let Some(c) = item.edit {
            cx.core.edit = Some(c);
        }
        if !item.keep_open {
            cx.dismiss_overlay_chain();
        }
    }
    /// Scrolls a menu that is too long while the pointer is at its edge, which also works
    /// with the button held, and highlights the row that comes under the pointer.
    fn scroll_at_edge(&self, st: &mut PanelState, cx: &mut PaintCx<S>, m: &Metrics) {
        let (last, then) = std::mem::replace(&mut st.drawn, (st.scroll.offset.y, cx.now()));
        let Some(p) = st.mouse.filter(|_| st.scroll.max_offset().y > 0.0) else { return };
        let r = cx.bounds();
        let zone = m.row * 0.8;
        let deep = |d: f32| (1.0 - d / zone).clamp(0.0, 1.0);
        let pull = deep(r.bottom() - p.y) - deep(p.y - r.y);
        // A menu that has just opened under the pointer stays where it is.
        if pull != 0.0 && st.travel > 6.0 && !st.scroll.is_moving() {
            let dt = Some(cx.now() - then).filter(|t| *t < 0.1).unwrap_or(0.0) as f32;
            let to = st.scroll.offset.y + (pull.signum() * 120.0 + pull * 480.0) * dt;
            let to = st.scroll.clamp(pt(0.0, to));
            if to != st.scroll.offset || dt == 0.0 {
                st.scroll.offset = to;
                cx.request_frame();
            }
        }
        if st.scroll.offset.y != last && st.link.open.get().is_none() {
            let y = p.y - r.y + st.scroll.offset.y;
            let mut end = INSET;
            let row = self.menu.items.iter().position(|i| {
                end += i.height(m);
                y < end
            });
            st.over = row.filter(|i| self.menu.items[*i].enabled());
            st.link.active.set(st.over);
        }
        st.drawn.0 = st.scroll.offset.y;
    }
    fn hover(&self, st: &mut PanelState, cx: &mut EventCx<S>, p: Point) {
        let open = st.link.open.get();
        // Gaps between rows count as the row that is open.
        let over = self.row_at(cx, p).or(open);
        let heading = open.is_some() && over != open && heads_for(st.from, p, st.link.sub.get());
        let d = st.from.distance(p);
        if d > 3.0 {
            // The first position is not a movement.
            st.travel += if st.from == Point::ZERO { 0.0 } else { d };
            st.from = p;
        }
        let same = over == st.over && over == st.link.active.get();
        st.over = over;
        if heading {
            st.timer = Some(cx.now() + 0.3);
        } else if !same {
            self.highlight(st, cx, over);
            let wants = over.is_some_and(|i| self.menu.items[i].submenu.is_some());
            st.timer = ((wants || open.is_some()) && over != open).then(|| cx.now() + 0.12);
        }
        if st.timer.is_some() {
            cx.request_frame();
        }
    }
    /// Finds the row that starts with what was typed.
    fn type_ahead(&self, st: &mut PanelState, cx: &mut EventCx<S>, t: &str) {
        let text = |i: usize| {
            let item = &self.menu.items[i];
            item.enabled().then(|| item.label.clone())
        };
        let hit = st.typed.find(t, cx.now(), st.link.active.get(), self.menu.items.len(), text);
        self.go(st, cx, hit);
    }
    /// Returns whether the key was used.
    fn on_key(&self, st: &mut PanelState, cx: &mut EventCx<S>, k: &KeyEvent) -> bool {
        let real = cx.real_key(k);
        let shortcut = |i: &MenuItem<S>| i.enabled() && i.shortcut.as_ref().is_some_and(|s| s.matches(&real));
        if let Some(i) = self.menu.items.iter().position(shortcut) {
            self.select(st, cx, i, true);
            return true;
        }
        let active = st.link.active.get();
        let submenu = active.filter(|i| self.menu.items[*i].submenu.is_some());
        match &k.key {
            Key::Named(NamedKey::ArrowDown) => self.go(st, cx, self.step(active, false)),
            Key::Named(NamedKey::ArrowUp) => self.go(st, cx, self.step(active, true)),
            Key::Named(NamedKey::Home | NamedKey::PageUp) => self.go(st, cx, self.step(None, false)),
            Key::Named(NamedKey::End | NamedKey::PageDown) => self.go(st, cx, self.step(None, true)),
            Key::Named(NamedKey::ArrowRight) => match (submenu, &self.bar) {
                (Some(i), _) => self.open_submenu(st, cx, i, true),
                (None, Some(b)) => b.step(cx, 1),
                _ => {}
            },
            Key::Named(NamedKey::ArrowLeft) => match (&self.parent, &self.bar) {
                (Some(_), _) => cx.dismiss_overlay(),
                (None, Some(b)) => b.step(cx, -1),
                _ => {}
            },
            Key::Named(NamedKey::Enter | NamedKey::Space) => {
                if let Some(i) = active.filter(|_| !k.repeat) {
                    self.select(st, cx, i, true);
                }
            }
            // Focus must not leave an open menu.
            Key::Named(NamedKey::Tab) => {}
            Key::Character(t) if !(k.mods.ctrl || k.mods.alt || k.mods.meta) => self.type_ahead(st, cx, t),
            _ => return false,
        }
        true
    }
}

fn submenu_key(l: &Rc<Link>) -> u64 {
    key_of(("submenu", Rc::as_ptr(l) as usize))
}

impl<S: 'static> Widget<S> for Panel<S> {
    type State = PanelState;

    fn env(&self, env: &mut Env) {
        on_new_surface(env);
        env.size = self.size.unwrap_or(env.size);
    }
    fn build(&mut self, st: &mut PanelState, cx: &mut BuildCx<S>) {
        self.menu = self.menu.resolved(&cx.core.edits.or(cx.core.own_edits));
        // The menu may have changed while it is open.
        let valid = |i: &usize| self.menu.items.get(*i).is_some_and(MenuItem::enabled);
        st.link.active.set(st.link.active.get().filter(valid));
        let opens = |i: &usize| valid(i) && self.menu.items[*i].submenu.is_some();
        st.link.open.set(st.link.open.get().filter(opens));
        st.over = st.over.filter(|i| *i < self.menu.items.len());
        let checks = self.menu.items.iter().any(|i| i.mark.is_some());
        let icons = self.menu.items.iter().any(|i| i.icon.is_some());
        for index in 0..self.menu.items.len() {
            let row = Row {
                menu: self.menu.clone(),
                index,
                link: st.link.clone(),
                checks,
                icons,
                size: self.size,
                bar: self.bar.clone(),
            };
            cx.children.push(row.el());
        }
    }
    fn layout(&mut self, st: &mut PanelState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let m = Metrics::new(cx.env().size);
        let mut w = c.min.w.max(120.0);
        for i in 0..cx.child_count() {
            w = w.max(cx.layout_child(i, Constraints::up_to(size(380.0, m.row))).w + INSET * 2.0);
        }
        w = w.min(c.max.w);
        let mut y = INSET;
        let mut start = 0.0;
        for (i, item) in self.menu.items.iter().enumerate() {
            let h = item.height(&m);
            cx.layout_child(i, Constraints::tight(size(w - INSET * 2.0, h)));
            if self.start == Start::Row(i) {
                start = y + h / 2.0;
            }
            y += h;
        }
        let mut own = c.clamp(size(w, y + INSET));
        if own.h < y && own.h > m.row * 3.0 {
            // A row that is cut in half shows that there is more.
            own.h -= ((own.h - INSET) / m.row - 0.5).fract() * m.row;
        }
        st.scroll.set_sizes(own, size(w, y + INSET));
        if st.since.is_none() {
            st.since = Some(cx.now());
            if let Start::Row(i) = self.start {
                st.link.active.set(Some(i));
                st.scroll.jump_to(pt(0.0, start - own.h / 2.0));
            }
        }
        self.place(st.scroll.offset.y, &m, |i, at| cx.place_child(i, at));
        own
    }
    fn paint(&mut self, st: &mut PanelState, cx: &mut PaintCx<S>) {
        if let Some(t) = st.timer {
            if cx.now() >= t {
                st.timer = None;
                st.link.active.set(st.over);
                let open = st.over.filter(|i| self.menu.items[*i].submenu.is_some());
                if let Some(i) = open {
                    st.link.row.set(cx.child_bounds(i));
                }
                if st.link.open.replace(open) != open {
                    cx.request_rebuild();
                }
            } else {
                cx.wake_after(t - cx.now());
            }
        }
        if st.scroll.tick(cx.now()) {
            cx.request_frame();
        }
        let r = cx.bounds();
        if let Some(p) = &self.parent {
            p.sub.set(r);
        }
        let m = Metrics::new(cx.env().size);
        self.scroll_at_edge(st, cx, &m);
        self.place(st.scroll.offset.y, &m, |i, at| cx.place_child(i, at));
        let glass = cx.theme().glass_panel;
        cx.scene.glass(Glass::new(r, RADIUS, glass));
        let scrolls = st.scroll.max_offset().y > 0.0;
        if scrolls {
            cx.scene.push_clip(r.expand_xy(0.0, -1.0), RADIUS);
        }
        cx.paint_children();
        if scrolls {
            cx.scene.pop_clip();
            st.scroll.paint_bars(cx, r, Insets::xy(0.0, RADIUS / 2.0));
        }
    }
    fn event(&mut self, st: &mut PanelState, cx: &mut EventCx<S>, e: &Event) {
        let used = match e {
            Event::PointerMove(p) => {
                st.mouse = (!p.touch).then_some(p.pos);
                self.hover(st, cx, p.pos);
                cx.request_frame();
                true
            }
            Event::PointerDown(p) => {
                st.pressed = true;
                self.hover(st, cx, p.pos);
                // A finger slides over the rows unless it is needed for scrolling.
                if p.touch && st.scroll.max_offset().y == 0.0 {
                    cx.lock_pointer();
                }
                true
            }
            Event::PointerUp(p) => {
                // The press that opened the menu can end on an item, but a quick click
                // must not choose what happened to appear under the pointer.
                let held = st.since.is_some_and(|s| cx.now() - s > 0.35);
                if (std::mem::take(&mut st.pressed) || st.travel > 6.0 || held)
                    && let Some(i) = self.row_at(cx, p.pos)
                {
                    self.select(st, cx, i, false);
                }
                true
            }
            Event::PointerCancel => {
                st.pressed = false;
                false
            }
            Event::PointerLeave => {
                (st.over, st.timer, st.mouse) = (None, None, None);
                st.link.active.set(st.link.open.get());
                cx.request_frame();
                false
            }
            Event::Wheel(w) => {
                if st.scroll.wheel(w, false, true, cx.now()) {
                    st.pressed = false;
                    st.link.active.set(None);
                    if st.link.open.take().is_some() {
                        cx.request_rebuild();
                    }
                    cx.request_frame();
                }
                true
            }
            Event::FocusIn => {
                let first = match self.start {
                    Start::Nowhere => None,
                    Start::First => self.step(None, false),
                    Start::Row(i) => Some(i),
                };
                self.go(st, cx, st.link.active.get().or(first));
                true
            }
            Event::KeyDown(k) => self.on_key(st, cx, k),
            _ => false,
        };
        if used {
            cx.stop();
        }
    }
    fn access(&self, _: &PanelState, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(Role::Menu, self.name.clone()))
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
    fn clips(&self) -> bool {
        true
    }
}
impl<S: 'static> Panel<S> {
    fn place(&self, offset: f32, m: &Metrics, mut put: impl FnMut(usize, Point)) {
        let mut y = INSET - offset;
        for (i, item) in self.menu.items.iter().enumerate() {
            put(i, pt(INSET, y));
            y += item.height(m);
        }
    }
}

/// Resets what a floating surface must not inherit from the place it was opened from.
pub(crate) fn on_new_surface(env: &mut Env) {
    env.foreground = None;
    env.font = None;
    (env.on_glass, env.grouped) = (true, false);
    env.safe_area = Insets::ZERO;
    (env.explained, env.sheet, env.grid) = (false, false, false);
    env.area = None;
}

/// One line of an open menu. The panel around it handles input.
struct Row<S: 'static> {
    menu: Menu<S>,
    index: usize,
    link: Rc<Link>,
    /// Whether any item has a mark or an icon, so that labels line up.
    checks: bool,
    icons: bool,
    size: Option<ControlSize>,
    bar: Option<Rc<BarLink>>,
}
impl_view!(Row<S>);
impl<S: 'static> Row<S> {
    fn item(&self) -> &MenuItem<S> {
        &self.menu.items[self.index]
    }
    fn lead(&self, m: &Metrics) -> f32 {
        PAD + if self.checks { m.check } else { 0.0 } + if self.icons { m.icon_column } else { 0.0 }
    }
    fn style(&self, env: &Env) -> TextStyle {
        match self.item().kind {
            Kind::Header => env.theme.typography.caption.clone().size(env.size.font_size() - 2.5).weight(600.0),
            _ => item_font(env),
        }
    }
}
impl<S: 'static> Widget<S> for Row<S> {
    type State = ();
    fn env(&self, env: &mut Env) {
        env.disabled |= self.item().kind == Kind::Item && !self.item().enabled();
    }
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        if self.link.open.get() == Some(self.index)
            && let Some(m) = &self.item().submenu
        {
            let panel = Panel {
                menu: m.clone(),
                name: self.item().label.clone(),
                start: Start::First,
                size: self.size,
                parent: Some(self.link.clone()),
                bar: self.bar.clone(),
            };
            // The first item of the submenu lines up with this one.
            let rect = self.link.row.get().expand_xy(0.0, INSET);
            let placement = Placement::AnchoredTo { rect, side: Edge::Right, align: AnchorAlign::Start, gap: 3.0 };
            let panel = panel.key(submenu_key(&self.link));
            cx.overlay(
                Overlay::new(panel).placement(placement).modal(false).dismissable(false).take_focus(false).menu(),
            );
        }
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let m = Metrics::new(env.size);
        let item = self.item();
        if item.kind == Kind::Separator {
            return c.clamp(size(0.0, item.height(&m)));
        }
        let lead = if item.kind == Kind::Header { PAD } else { self.lead(&m) };
        let mut w = lead + cx.text(&item.label, &self.style(&env), TextOptions::default()).size().w.ceil() + PAD + 2.0;
        if let Some(s) = &item.shortcut {
            w += 28.0 + cx.text(&s.label(), &item_font(&env), TextOptions::default()).size().w.ceil();
        } else if item.submenu.is_some() {
            w += 28.0 + m.icon;
        }
        c.clamp(size(w, item.height(&m)))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (r, k, m) = (cx.bounds(), &env.theme.colors, Metrics::new(env.size));
        let item = self.item();
        let mid = r.center().y;
        match item.kind {
            Kind::Separator => {
                let px = 1.0 / cx.scale_factor();
                cx.scene.fill(rect(r.x + PAD, (mid / px).round() * px, r.w - PAD * 2.0, px), 0.0, k.separator);
                return;
            }
            Kind::Header => {
                let l = cx.text(&item.label, &self.style(&env), TextOptions::single_line(r.w - PAD * 2.0));
                cx.scene.text(&l, pt(r.x + PAD, mid + 1.0 - l.size().h / 2.0), k.secondary_label);
                return;
            }
            Kind::Item => {}
        }
        let active = self.link.active.get() == Some(self.index);
        let t = &env.theme;
        let (mut label, mut detail) =
            (if item.destructive { cx.ink(k.red, r) } else { env.label() }, k.secondary_label);
        if active {
            let (fill, ink) = t.fill_color(if item.destructive { k.red } else { env.tint });
            cx.scene.fill(r, RADIUS - INSET, fill);
            label = ink;
            detail = label.fade(0.78);
        }
        if env.disabled {
            (label, detail) = (label.fade(0.36), detail.fade(0.5));
        }
        let glyph = |x: f32, s: f32| rect(x, mid - s / 2.0, s, s);
        let mut x = r.x + PAD;
        if self.checks {
            if let Some(Mark::Check(true) | Mark::Radio(true)) = item.mark {
                cx.scene.icon(icons::CHECK, glyph(x - 2.0, m.icon - 1.0), 2.6, label);
            }
            x += m.check;
        }
        if let Some(i) = item.icon {
            cx.scene.icon(i, glyph(x, m.icon), 2.0, label);
        }
        let mut end = r.right() - PAD;
        if let Some(s) = &item.shortcut {
            let l = cx.text(&s.label(), &item_font(&env), TextOptions::default());
            end -= l.size().w;
            cx.scene.text(&l, pt(end, mid - l.size().h / 2.0), detail);
        } else if item.submenu.is_some() {
            let s = m.icon - 1.5;
            end -= s;
            cx.scene.icon(icons::CHEVRON_RIGHT, glyph(end + 3.0, s), 2.4, detail);
        }
        let x = r.x + self.lead(&m);
        let l = cx.text(&item.label, &self.style(&env), TextOptions::single_line((end - x).max(0.0)));
        cx.scene.text(&l, pt(x, mid - l.size().h / 2.0), label);
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::OverlayDismissed(_) => {
                self.link.open.set(None);
                cx.focus();
                cx.request_rebuild();
            }
            Event::Activate if self.item().enabled() => {
                let item = self.item();
                if item.submenu.is_some() {
                    self.link.row.set(cx.bounds());
                    self.link.open.set(Some(self.index));
                    cx.cx().focus(submenu_key(&self.link));
                    cx.request_rebuild();
                    return;
                }
                if let Some(a) = &item.action {
                    cx.emit(a);
                }
                if !item.keep_open {
                    cx.dismiss_overlay_chain();
                }
            }
            _ => {}
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let item = self.item();
        let role = match (item.kind, item.mark) {
            (Kind::Separator, _) => return None,
            (Kind::Header, _) => Role::Heading,
            (_, None) => Role::MenuItem,
            (_, Some(Mark::Check(_))) => Role::MenuItemCheckBox,
            (_, Some(Mark::Radio(_))) => Role::MenuItemRadio,
        };
        let mut n = cx.node(role, item.label.clone());
        if item.kind == Kind::Item {
            n.add_action(accesskit::Action::Click);
        }
        if let Some(Mark::Check(on) | Mark::Radio(on)) = item.mark {
            n.set_toggled(on.into());
        }
        if let Some(s) = &item.shortcut {
            n.set_keyboard_shortcut(s.label());
        }
        if item.submenu.is_some() {
            n.set_has_popup(HasPopup::Menu);
            n.set_expanded(self.link.open.get() == Some(self.index));
        }
        Some(n)
    }
    fn focusable(&self) -> bool {
        self.item().kind == Kind::Item
    }
}

// ---- menu button ---------------------------------------------------------------

/// The button part of a [`menu_button`]: a label, which gets a small chevron, or any
/// [`Button`].
pub struct MenuLabel<S: 'static>(Button<S>);
impl<S: 'static> From<&str> for MenuLabel<S> {
    fn from(l: &str) -> Self {
        MenuLabel(button(l).trailing_icon(icons::CHEVRON_DOWN))
    }
}
impl<S: 'static> From<String> for MenuLabel<S> {
    fn from(l: String) -> Self {
        l.as_str().into()
    }
}
impl<S: 'static> From<Button<S>> for MenuLabel<S> {
    fn from(b: Button<S>) -> Self {
        MenuLabel(b)
    }
}

/// A button that opens a menu. Create one with [`menu_button`].
#[must_use]
pub struct MenuButton<S: 'static> {
    button: Button<S>,
    menu: Menu<S>,
}
/// A button that opens a menu. Press, drag to an item and release, or click twice.
/// Shortcuts in the menu work while the button is on screen.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # show(
/// menu_button("Sort by", menu([menu_item("Name"), menu_item("Date")]))
/// # ); show(
/// menu_button(icon_button(icons::ELLIPSIS, "More"), menu([menu_item("Rename")]))
/// # );
/// # }
/// ```
pub fn menu_button<S: 'static>(label: impl Into<MenuLabel<S>>, menu: Menu<S>) -> MenuButton<S> {
    MenuButton { button: label.into().0, menu }
}
impl_view!(MenuButton<S>);

/// Press feedback of a control together with the menu it has open.
#[doc(hidden)]
#[derive(Default)]
pub struct MenuButtonState {
    press: PressState,
    open: Option<Opened>,
}
impl MenuButtonState {
    /// Handles everything that opens and closes the menu.
    fn event<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event, empty: bool) {
        let how = match e {
            Event::OverlayDismissed(_) => {
                self.open = None;
                cx.request_rebuild();
                return;
            }
            _ if cx.is_disabled() => return,
            // Menus open as soon as the mouse button goes down, so that an item can be
            // chosen with one movement. A finger might be about to scroll instead.
            Event::PointerDown(p) if p.button == PointerButton::Primary && !p.touch => {
                self.press.at = p.pos;
                cx.stop();
                How::Mouse
            }
            Event::KeyDown(k) if k.is(NamedKey::ArrowDown) || k.is(NamedKey::ArrowUp) => {
                cx.stop();
                How::Keys
            }
            _ if self.press.event(cx, e) => {
                if matches!(e, Event::PointerUp(_)) {
                    How::Touch
                } else {
                    How::Keys
                }
            }
            _ => return,
        };
        if !empty {
            self.open = Some(Opened::new(cx, how, cx.bounds()));
            cx.request_rebuild();
        }
    }
    /// The menu that should be on screen, if any.
    fn shown<S: 'static>(&mut self, cx: &BuildCx<S>) -> Option<Opened> {
        self.open = self.open.filter(|o| o.holds(cx));
        self.open
    }
}

impl<S: 'static> Widget<S> for MenuButton<S> {
    type State = MenuButtonState;
    fn build(&mut self, st: &mut MenuButtonState, cx: &mut BuildCx<S>) {
        self.menu.register(cx);
        if let Some(o) = st.shown(cx) {
            let below = Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Start, gap: 6.0 };
            show(cx, &self.menu, self.button.name(), &o, Start::Nowhere, below);
        }
    }
    fn layout(&mut self, st: &mut MenuButtonState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        self.button.layout(&mut st.press, cx, c)
    }
    fn paint(&mut self, st: &mut MenuButtonState, cx: &mut PaintCx<S>) {
        // The button stays lit while its menu is open.
        let pressed = st.press.pressed;
        if st.open.is_some() {
            st.press.stay_pressed();
        }
        self.button.paint(&mut st.press, cx);
        st.press.pressed = pressed;
    }
    fn event(&mut self, st: &mut MenuButtonState, cx: &mut EventCx<S>, e: &Event) {
        st.event(cx, e, self.menu.items.is_empty());
    }
    fn access(&self, st: &MenuButtonState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = Widget::<S>::access(&self.button, &st.press, cx)?;
        n.set_has_popup(HasPopup::Menu);
        n.set_expanded(st.open.is_some());
        Some(n)
    }
    fn adapts(&self) -> bool {
        Widget::<S>::adapts(&self.button)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

// ---- context menu --------------------------------------------------------------

/// Behind [`View::context_menu`].
pub(crate) struct ContextMenu<S: 'static> {
    pub menu: Menu<S>,
    /// Opens when a finger rests on it, too.
    pub touch: bool,
}
/// Opens and closes a menu that belongs to a place rather than a button.
#[derive(Default)]
pub(crate) struct ContextMenuState(Option<Opened>);
impl ContextMenuState {
    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }
    pub fn close(&mut self) {
        self.0 = None;
    }
    /// Opens the menu clear of a finger at `at`, from the next build on.
    pub fn open_for_touch<S: 'static>(&mut self, cx: &PaintCx<S>, at: Rect) {
        self.0 = Some(Opened { how: How::Touch, window: cx.window_size(), active: cx.is_window_active(), at });
    }
    /// Moves a menu that opened for a finger, to keep clear of `at`.
    pub fn stay_clear_of(&mut self, at: Rect) {
        if let Some(o) = self.0.as_mut().filter(|o| matches!(o.how, How::Touch)) {
            o.at = at.union(&o.at);
        }
    }
    pub fn show<S: 'static>(&mut self, cx: &mut BuildCx<S>, menu: &Menu<S>) {
        self.0 = self.0.filter(|o| o.holds(cx));
        let Some(o) = self.0 else { return };
        let placement = match o.how {
            How::Mouse => Placement::At(o.at.origin()),
            How::Touch => {
                // Clear of the finger.
                let rect = o.at.expand(14.0);
                Placement::AnchoredTo { rect, side: Edge::Bottom, align: AnchorAlign::Center, gap: 0.0 }
            }
            How::Keys => Placement::AnchoredTo { rect: o.at, side: Edge::Bottom, align: AnchorAlign::Start, gap: 4.0 },
        };
        show(cx, menu, &tr("Context menu"), &o, Start::Nowhere, placement);
    }
    /// Opens the menu if the event asks for it and closes it once it was dismissed. `at`
    /// is where it appears for the keyboard. Returns whether that was all there is to do.
    pub fn event<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event, at: impl FnOnce(&EventCx<S>) -> Rect) -> bool {
        match e {
            Event::OverlayDismissed(_) => {
                self.0 = None;
                cx.request_rebuild();
                return true;
            }
            _ if cx.is_disabled() => return false,
            Event::PointerDown(p) if p.button == PointerButton::Secondary => {
                let how = if p.touch { How::Touch } else { How::Mouse };
                self.open(cx, how, Rect::from_origin_size(p.pos, Size::ZERO));
            }
            Event::KeyDown(k) if k.is(NamedKey::ContextMenu) || (k.is(NamedKey::F10) && k.mods == Modifiers::SHIFT) => {
                self.open(cx, How::Keys, at(cx));
            }
            _ => return false,
        }
        true
    }
    fn open<S: 'static>(&mut self, cx: &mut EventCx<S>, how: How, at: Rect) {
        self.0 = Some(Opened::new(cx, how, at));
        cx.stop();
        cx.request_rebuild();
    }
}

impl<S: 'static> Menu<S> {
    /// Runs the item with this shortcut, if there is one.
    pub(crate) fn run_shortcut(&self, cx: &mut EventCx<S>, e: &Event) -> bool {
        let Event::KeyDown(k) = e else { return false };
        let (k, mut hit) = (cx.real_key(k), None);
        self.shortcuts(&mut |s, a| {
            if hit.is_none() && s.matches(&k) {
                hit = Some(a.clone());
            }
        });
        let Some(a) = hit.filter(|_| !cx.is_disabled()) else { return false };
        cx.emit(&a);
        cx.stop();
        true
    }
}

impl<S: 'static> Widget<S> for ContextMenu<S> {
    type State = ContextMenuState;
    fn build(&mut self, st: &mut ContextMenuState, cx: &mut BuildCx<S>) {
        st.show(cx, &self.menu);
    }
    fn paint(&mut self, st: &mut ContextMenuState, cx: &mut PaintCx<S>) {
        cx.paint_children();
        if st.is_open() && cx.env().row {
            // Shows which row the menu is about, whatever is selected.
            cx.scene.stroke(cx.bounds().expand_xy(-6.0, -1.0), 8.0, 2.0, cx.env().ring());
        }
        cx.focus_ring(cx.bounds(), 8.0);
    }
    fn event(&mut self, st: &mut ContextMenuState, cx: &mut EventCx<S>, e: &Event) {
        if self.menu.items.is_empty() && !matches!(e, Event::OverlayDismissed(_)) {
            return;
        }
        if !self.touch && matches!(e, Event::PointerDown(p) if p.touch) {
            return;
        }
        let at = |cx: &EventCx<S>| {
            let focused = cx.core.focus.and_then(|f| cx.children.iter().find_map(|c| c.find(f)));
            focused.map_or(cx.bounds(), |f| f.node.rect())
        };
        let pressed = match e {
            Event::KeyDown(k) => k.is_activation() && !k.repeat && cx.is_focused(),
            _ => *e == Event::Activate,
        };
        if pressed && !cx.is_disabled() {
            st.open(cx, How::Keys, cx.bounds());
        } else if !st.event(cx, e, at) {
            self.menu.run_shortcut(cx, e);
        }
    }
    fn access(&self, _: &ContextMenuState, cx: &AccessCx) -> Option<accesskit::Node> {
        // Only shows up if the keyboard stops here.
        if cx.node.env.row {
            return None;
        }
        let mut n = cx.node(accesskit::Role::Button, "");
        n.set_has_popup(HasPopup::Menu);
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    /// The menu of something without controls would otherwise be out of reach. In rows, the
    /// list opens it.
    fn focusable_alone(&self, _: &ContextMenuState, env: &Env) -> bool {
        !self.menu.items.is_empty() && !env.row && !env.disabled
    }
}

// ---- menu bar ------------------------------------------------------------------

/// What a menu bar shares with its titles and the menu it has open.
#[derive(Default)]
struct BarLink {
    open: Cell<Option<usize>>,
    by_keys: Cell<bool>,
    titles: RefCell<Vec<Rect>>,
    /// The title that arrow keys are on. Only this one takes part in Tab navigation.
    current: Cell<usize>,
    /// What had focus before the keyboard moved into the bar.
    before: Cell<Option<Id>>,
    /// The title that got the focus last.
    focused: Cell<Option<Id>>,
}
impl BarLink {
    fn show(&self, i: usize, by_keys: bool) {
        self.open.set(Some(i));
        self.by_keys.set(by_keys);
        self.current.set(i);
    }
    /// Opens the neighbouring menu.
    fn step<S: 'static>(&self, cx: &mut EventCx<S>, d: isize) {
        self.show(self.neighbour(d), true);
        cx.request_rebuild();
    }
    fn neighbour(&self, d: isize) -> usize {
        (self.current.get() as isize + d).rem_euclid(self.titles.borrow().len().max(1) as isize) as usize
    }
}
fn title_key(l: &Rc<BarLink>, i: usize) -> u64 {
    key_of(("menu title", Rc::as_ptr(l) as usize, i))
}

/// The menus of a window. Create one with [`menu_bar`].
#[must_use]
pub struct MenuBar<S: 'static> {
    menus: Rc<Menus<S>>,
}
/// Menus with their titles.
pub(crate) type Menus<S> = [(String, Menu<S>)];

/// The menus of a window: a row at the top of it on Windows and Linux, and the bar at the top of
/// the screen on macOS. Shortcuts in the menus work everywhere in the window.
///
/// On Windows and Linux, F10 or tapping Alt moves the keyboard to the bar, and Alt with the first
/// letter of a title opens that menu. When there is not enough room for all titles, they move
/// into a single menu.
///
/// On macOS, the bar takes no room in the window. It shows the menus of the active window, or
/// those of the main window if that one has none. What every app has there need not be written:
/// the menu of the app, Edit, Window and Quit are added. What belongs into the menu of the app
/// moves there: settings, which are the item with the shortcut `cmd+,`, quitting, which has
/// `cmd+q`, and the item that is marked with [`about`](MenuItem::about). So write the menus once,
/// as they are right for Windows and Linux.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # impl App { fn new_file(&mut self) {} }
/// # fn view(app: &App) -> impl View<App> {
/// menu_bar([
///     (
///         "File",
///         menu([
///             menu_item("New").shortcut("cmd+n").on_select(|app: &mut App, _| app.new_file()),
///             menu_item("Settings…").shortcut("cmd+,").on_select(|_, cx| cx.open_window("settings")),
///             menu_item("Quit").shortcut("cmd+q").on_select(|_, cx| cx.close_window()),
///         ]),
///     ),
///     ("Edit", edit_menu()),
///     ("View", menu([menu_item("Zoom in").shortcut("cmd+plus")])),
/// ])
/// # }
/// ```
pub fn menu_bar<S: 'static, T: Into<String>>(menus: impl IntoIterator<Item = (T, Menu<S>)>) -> MenuBar<S> {
    MenuBar { menus: menus.into_iter().map(|(t, m)| (t.into(), m)).collect() }
}
impl_view!(MenuBar<S>);

#[doc(hidden)]
#[derive(Default)]
pub struct MenuBarState {
    link: Rc<BarLink>,
    window: Size,
    collapsed: bool,
}

impl<S: 'static> MenuBar<S> {
    fn title_width(&self, cx: &mut LayoutCx<S>, t: &str) -> f32 {
        let font = item_font(cx.env());
        cx.text(t, &font, TextOptions::default()).size().w.ceil() + 20.0
    }
}
impl<S: 'static> Widget<S> for MenuBar<S> {
    type State = MenuBarState;
    fn build(&mut self, st: &mut MenuBarState, cx: &mut BuildCx<S>) {
        for (_, m) in self.menus.iter() {
            m.register(cx);
        }
        if cx.core.system_menus {
            return;
        }
        let link = &st.link;
        let all;
        let shown = if st.collapsed {
            let items = self.menus.iter().map(|(t, m)| menu_item(t.clone()).submenu(m.clone()));
            all = [(tr("Menu"), menu(items))];
            &all[..]
        } else {
            &self.menus[..]
        };
        if !cfg!(target_os = "macos") {
            let l = link.clone();
            let enter: Action<S> = Rc::new(move |_, cx| {
                // The user may also have left the bar with the pointer or the Tab key.
                let inside = cx.core.focus.is_some() && cx.core.focus == l.focused.get();
                if let Some(f) = l.before.take().filter(|_| inside) {
                    return cx.core.set_focus(Some(f), true);
                }
                l.before.set(cx.core.focus);
                l.current.set(0);
                cx.focus(title_key(&l, 0));
            });
            for key in [NamedKey::Alt, NamedKey::F10] {
                cx.shortcut(Shortcut { key: Key::Named(key), mods: Modifiers::NONE }, enter.clone());
            }
            for (i, (t, _)) in shown.iter().enumerate() {
                if let Some(c) = t.chars().next() {
                    let l = link.clone();
                    let key = Key::Character(c.to_lowercase().to_string().into());
                    let mods = Modifiers { alt: true, ..Modifiers::NONE };
                    cx.shortcut(Shortcut { key, mods }, Rc::new(move |_, _| l.show(i, true)));
                }
            }
        }
        if st.window != cx.window_size() || !cx.is_window_active() || cx.is_disabled() {
            link.open.set(None);
        }
        st.window = cx.window_size();
        for (i, (t, m)) in shown.iter().enumerate() {
            let title = Title { label: t.clone(), index: i, collapsed: st.collapsed, link: link.clone() };
            cx.children.push(title.key(title_key(link, i)));
            let Some(rect) = link.titles.borrow().get(i).copied().filter(|_| link.open.get() == Some(i)) else {
                continue;
            };
            // Watches the pointer, so that moving to another title opens its menu.
            let watcher = Overlay::new(El::new(Watcher(link.clone()))).placement(Placement::Fill);
            cx.overlay(watcher.transition(Transition::None).dismissable(false).take_focus(false));
            let start = if link.by_keys.get() { Start::First } else { Start::Nowhere };
            let (menu, name, bar) = (m.clone(), t.clone(), Some(link.clone()));
            let panel = Panel { menu, name, start, size: None, parent: None, bar };
            let below = Placement::AnchoredTo { rect, side: Edge::Bottom, align: AnchorAlign::Start, gap: 5.0 };
            cx.overlay(Overlay::new(panel.el()).key(i as u64 + 1).placement(below).modal(false).menu());
        }
    }
    fn layout(&mut self, st: &mut MenuBarState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        if cx.core.system_menus {
            return c.min;
        }
        let all: f32 = self.menus.iter().map(|(t, _)| self.title_width(cx, t)).sum();
        let collapsed = all > c.max.w && self.menus.len() > 1;
        if collapsed != st.collapsed {
            st.collapsed = collapsed;
            st.link.open.set(None);
            st.link.current.set(0);
            cx.request_rebuild();
        }
        let h = Metrics::new(cx.env().size).row;
        let mut x = 0.0;
        for i in 0..cx.child_count() {
            let s = cx.layout_child(i, Constraints::new(size(0.0, h), size(c.max.w, h)));
            cx.place_child(i, pt(x, 0.0));
            x += s.w;
        }
        c.clamp(size(x, h))
    }
    fn paint(&mut self, st: &mut MenuBarState, cx: &mut PaintCx<S>) {
        let mut titles = st.link.titles.borrow_mut();
        titles.clear();
        titles.extend((0..cx.child_count()).map(|i| cx.child_bounds(i)));
        drop(titles);
        cx.paint_children();
    }
    fn event(&mut self, st: &mut MenuBarState, cx: &mut EventCx<S>, e: &Event) {
        if let Event::OverlayDismissed(_) = e {
            st.link.open.set(None);
            cx.request_rebuild();
        }
    }
    fn access(&self, _: &MenuBarState, cx: &AccessCx) -> Option<accesskit::Node> {
        (!cx.core.system_menus).then(|| cx.node(Role::MenuBar, tr("Menu bar")))
    }
    fn menus(&self) -> Option<Rc<Menus<S>>> {
        Some(self.menus.clone())
    }
}

struct Watcher(Rc<BarLink>);
impl<S: 'static> Widget<S> for Watcher {
    type State = ();
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if let Event::PointerMove(p) = e {
            let over = self.0.titles.borrow().iter().position(|r| r.contains(p.pos));
            if over.is_some_and(|i| self.0.open.get().is_some_and(|o| o != i)) {
                self.0.show(over.unwrap_or_default(), false);
                cx.request_rebuild();
            }
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// One title in a menu bar.
struct Title {
    label: String,
    index: usize,
    collapsed: bool,
    link: Rc<BarLink>,
}
impl_view!(Title);
/// Tells a title from other elements.
pub(crate) fn title_type() -> std::any::TypeId {
    std::any::TypeId::of::<(Title, ())>()
}
impl<S: 'static> Widget<S> for Title {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let font = item_font(cx.env());
        let w = if self.collapsed {
            Metrics::new(cx.env().size).icon + 16.0
        } else {
            cx.text(&self.label, &font, TextOptions::default()).size().w.ceil() + 20.0
        };
        c.clamp(size(w, c.max.h))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let (r, k) = (cx.bounds(), &env.theme.colors);
        let lit = self.link.open.get() == Some(self.index) || cx.is_focused();
        if lit || cx.is_hovered() {
            cx.scene.fill(r, 8.0, if lit { k.fill } else { k.tertiary_fill });
        }
        let c = env.label().fade(if env.disabled { 0.42 } else { 1.0 });
        if self.collapsed {
            let s = Metrics::new(env.size).icon;
            cx.scene.icon(icons::MENU, Rect::from_center_size(r.center(), Size::square(s)), 2.0, c);
            return;
        }
        let l = cx.text(&self.label, &item_font(&env), TextOptions::default());
        cx.scene.text(&l, pt(r.x + 10.0, r.center().y - l.size().h / 2.0), c);
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            return;
        }
        match e {
            Event::FocusIn => return self.link.focused.set(Some(cx.id())),
            Event::PointerDown(p) if p.button == PointerButton::Primary => self.link.show(self.index, false),
            Event::Activate => self.link.show(self.index, true),
            Event::KeyDown(k) if k.is_activation() || k.is(NamedKey::ArrowDown) || k.is(NamedKey::ArrowUp) => {
                // Closing the menu then also leaves the bar.
                if let Some(f) = self.link.before.take() {
                    cx.core.set_focus(Some(f), true);
                }
                self.link.show(self.index, true)
            }
            Event::KeyDown(k) if k.is(NamedKey::ArrowLeft) || k.is(NamedKey::ArrowRight) => {
                let to = self.link.neighbour(if k.is(NamedKey::ArrowRight) { 1 } else { -1 });
                self.link.current.set(to);
                cx.cx().focus(title_key(&self.link, to));
            }
            Event::KeyDown(k) if k.is(NamedKey::Escape) => match self.link.before.take() {
                Some(f) => cx.core.set_focus(Some(f), true),
                None => cx.blur(),
            },
            _ => return,
        }
        cx.stop();
        cx.request_rebuild();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::MenuItem, self.label.clone());
        n.add_action(accesskit::Action::Click);
        n.set_has_popup(HasPopup::Menu);
        n.set_expanded(self.link.open.get() == Some(self.index));
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.link.current.get() == self.index
    }
}

// ---- picker --------------------------------------------------------------------

/// Shows the current one of several choices and a menu with all of them. Create one
/// with [`picker`].
pub struct Picker<S: 'static, T: 'static> {
    choices: Vec<Choice<T>>,
    value: Binding<S, T>,
    on_change: Option<OnChange<S, T>>,
    label: String,
    placeholder: String,
}
/// A pop-up button to choose one of several values. The menu opens with the current
/// choice on top of the button.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { sort: Sort }
/// # #[derive(Clone, PartialEq)]
/// # enum Sort { Name, Date }
/// # fn view(app: &App) -> impl View<App> {
/// picker([(Sort::Name, "Name"), (Sort::Date, "Date modified")], bind!(app.sort)).label("Sort by")
/// # }
/// ```
pub fn picker<S: 'static, T: Clone + PartialEq + 'static, C: Into<Choice<T>>>(
    choices: impl IntoIterator<Item = C>,
    value: impl Into<Binding<S, T>>,
) -> Picker<S, T> {
    Picker {
        choices: choices.into_iter().map(Into::into).collect(),
        value: value.into(),
        on_change: None,
        label: String::new(),
        placeholder: tr("Choose…"),
    }
}
impl<S: 'static, T: Clone + PartialEq + 'static> Picker<S, T> {
    /// Runs after a different value was chosen.
    pub fn on_change(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
    /// What screen readers say the choice is about. Not shown.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// Shown when the value is not among the choices.
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }

    fn current(&self) -> Option<usize> {
        self.choices.iter().position(|c| c.value == self.value.value)
    }
    fn setter(&self, i: usize) -> Action<S> {
        let (v, set, then) = (self.choices[i].value.clone(), self.value.set.clone(), self.on_change.clone());
        let same = Some(i) == self.current();
        Rc::new(move |s, cx| {
            for f in set.iter().chain(&then).filter(|_| !same) {
                f(s, v.clone(), cx);
            }
        })
    }
    fn has_icons(&self) -> bool {
        self.choices.iter().any(|c| c.icon.is_some())
    }
}
impl<S: 'static, T: Clone + PartialEq + 'static> View<S> for Picker<S, T> {
    fn el(self) -> El<S> {
        El::new(self)
    }
}

/// Space after the arrows in the closed picker.
const PICKER_END: f32 = 9.0;

impl<S: 'static, T: Clone + PartialEq + 'static> Widget<S> for Picker<S, T> {
    type State = MenuButtonState;
    fn build(&mut self, st: &mut MenuButtonState, cx: &mut BuildCx<S>) {
        let Some(o) = st.shown(cx) else { return };
        let current = self.current();
        let m = menu(self.choices.iter().enumerate().map(|(i, c)| {
            let item = menu_item(c.label.clone()).selected(Some(i) == current);
            MenuItem { icon: c.icon, action: Some(self.setter(i)), ..item }
        }));
        let Some(i) = current else {
            let below = Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Start, gap: 6.0 };
            show(cx, &m, &self.label, &o, Start::Nowhere, below);
            return;
        };
        let cs = if o.how == How::Touch { cx.env().size.max(ControlSize::Large) } else { cx.env().size };
        let metrics = Metrics::new(cs);
        // Moved away from the button only as far as needed to fit into the window.
        let h = metrics.row * self.choices.len() as f32 + INSET * 2.0;
        let top = o.at.center().y - INSET - metrics.row * (i as f32 + 0.5);
        let top = top.min(o.window.h - 8.0 - h).max(8.0);
        // Labels line up with the one in the button.
        let x = o.at.x + cx.env().size.padding() - INSET - PAD - metrics.check;
        let rect = rect(x, top, o.at.right() - x, 0.0);
        let over = Placement::AnchoredTo { rect, side: Edge::Bottom, align: AnchorAlign::Start, gap: 0.0 };
        show(cx, &m, &self.label, &o, Start::Row(i), over);
    }
    fn layout(&mut self, _: &mut MenuButtonState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let font = item_font(&env);
        let mut widest = 0f32;
        // As wide as the widest choice, so that the control keeps its size.
        for l in self.choices.iter().map(|c| &c.label).chain(self.current().is_none().then_some(&self.placeholder)) {
            widest = widest.max(cx.text(l, &font, TextOptions::default()).size().w.ceil());
        }
        let icon = if self.has_icons() { Metrics::new(env.size).icon_column } else { 0.0 };
        let l = cx.text("x", &font, TextOptions::default());
        let h = env.size.height();
        cx.set_baseline(Some(((h - l.size().h) / 2.0).round() + l.baseline()));
        let mut w = env.size.padding() + icon + widest + 6.0 + env.size.icon_size() + PICKER_END;
        // Below each other in a form, all of them end up as wide as the widest.
        if let Some(shared) = env.pickers.as_ref().filter(|_| c.min.w < w) {
            let (widest, narrower) = shared.get();
            shared.set((widest.max(w), narrower || widest > 0.0 && w > widest));
            w = w.max(widest);
        }
        c.clamp(size(w, h))
    }
    fn paint(&mut self, st: &mut MenuButtonState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.press.animate(cx);
        let env = cx.env().clone();
        let (r, m) = (cx.bounds(), Metrics::new(env.size));
        let radius = r.h / 2.0;
        let mid = r.center().y;
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        paint_quiet(cx, r, radius, press, hover);
        let current = self.current().map(|i| &self.choices[i]);
        let mut x = r.x + env.size.padding();
        if let Some(i) = current.and_then(|c| c.icon) {
            cx.scene.icon(i, rect(x, mid - m.icon / 2.0, m.icon, m.icon), 2.0, env.label());
        }
        x += if self.has_icons() { m.icon_column } else { 0.0 };
        let s = env.size.icon_size() - 2.0;
        let end = r.right() - PICKER_END - s;
        let (label, color): (_, Color) =
            current.map_or((&self.placeholder, Emphasis::Secondary.color(&env)), |c| (&c.label, env.label()));
        let l = cx.text(label, &item_font(&env), TextOptions::single_line((end - 4.0 - x).max(0.0)));
        cx.scene.text(&l, pt(x, mid - l.size().h / 2.0), color);
        cx.scene.icon(icons::CHEVRONS_UP_DOWN, rect(end, mid - s / 2.0, s, s), 2.2, Emphasis::Secondary.color(&env));
        cx.scene.pop_opacity();
        cx.focus_ring(r, radius);
    }
    fn event(&mut self, st: &mut MenuButtonState, cx: &mut EventCx<S>, e: &Event) {
        let n = self.choices.len();
        let to = match e {
            Event::Increment => self.current().map_or(Some(0), |i| Some(i + 1)).filter(|i| *i < n),
            Event::Decrement => self.current().and_then(|i| i.checked_sub(1)),
            Event::SetValue(l) => self.choices.iter().position(|c| c.label == *l),
            _ => {
                st.event(cx, e, self.choices.is_empty());
                return;
            }
        };
        if let Some(i) = to.filter(|_| !cx.is_disabled()) {
            cx.emit(&self.setter(i));
        }
    }
    fn access(&self, st: &MenuButtonState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::ComboBox, self.label.clone());
        n.set_value(self.current().map_or(&self.placeholder, |i| &self.choices[i].label).clone());
        n.set_has_popup(HasPopup::Menu);
        n.set_expanded(st.open.is_some());
        for a in [accesskit::Action::Click, accesskit::Action::Increment, accesskit::Action::Decrement] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagonal_movement_towards_a_submenu_is_recognised() {
        let sub = rect(200.0, 100.0, 150.0, 200.0);
        let from = pt(100.0, 110.0);
        assert!(heads_for(from, pt(110.0, 125.0), sub), "down and to the right");
        assert!(!heads_for(from, pt(101.0, 125.0), sub), "straight down");
        assert!(!heads_for(from, pt(90.0, 112.0), sub), "away");
        assert!(!heads_for(from, pt(110.0, 125.0), Rect::ZERO));
        // The submenu may also be on the left.
        assert!(heads_for(from, pt(90.0, 118.0), rect(-160.0, 100.0, 150.0, 200.0)));
    }
}
