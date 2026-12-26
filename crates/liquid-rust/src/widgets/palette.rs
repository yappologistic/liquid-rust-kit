//! The command palette, which finds everything an app can do by typing.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use accesskit::{Action as Act, Live, Role};

use super::menu::{INSET, Kind, Mark, Menu, MenuItem, on_new_surface};
use super::scroll::ScrollState;
use super::text_field::text_field;
use crate::view::wrap;
use crate::words::tr;
use crate::{
    AccessCx, Animated, Binding, BuildCx, Color, Constraints, ControlSize, Edge, El, Env, Event, EventCx, Glass, Icon,
    Id, Insets, KeyEvent, LayoutCx, NamedKey, Overlay, PaintCx, Placement, Point, PressState, Shortcut, Size, Spring,
    TextLayout, TextOptions, TextSpan, TextStyle, Transition, View, Widget, icons, pt, rect, size,
};
use fuzzy::{Hit, Query};

mod fuzzy;

/// Windows narrower than this give it all their width.
const COMPACT: f32 = 640.0;
const RADIUS: f32 = 20.0;
/// Space before and after what is in a row.
const PAD: f32 = 12.0;
/// How many rows show without scrolling. The half says that there is more.
const ROWS: f32 = 9.5;
/// How many commands count as recent.
const RECENT: usize = 5;
/// How many rows exist above and below those that can be seen.
const SPARE: usize = 4;

/// Finds everything an app can do by typing. Create one with [`command_palette`].
#[must_use]
pub struct CommandPalette<S: 'static> {
    menus: Vec<(String, Menu<S>)>,
    placeholder: Option<String>,
    shortcut: Shortcut,
    recent: Option<Binding<S, Vec<String>>>,
}
/// A panel that finds commands by a few of their letters: `nw` finds "New window". It takes
/// the same menus as a [`menu_bar`](crate::menu_bar), so an app that has one gets it nearly
/// for free. Show it with [`View::command_palette`]:
///
/// ```
/// # use liquid_rust::*;
/// struct App { finding: bool, notes: Vec<String> }
///
/// fn menus(app: &App) -> [(&'static str, Menu<App>); 2] {
///     [
///         ("File", menu([menu_item("New note").icon(icons::FILE).shortcut("cmd+n").on_select(|app: &mut App, _| {
///             app.notes.push(String::new());
///         })])),
///         ("Edit", menu([menu_item("Delete all notes").on_select(|app: &mut App, _| app.notes.clear())])),
///     ]
/// }
/// fn view(app: &App, _: &ViewCx) -> El<App> {
///     column((menu_bar(menus(app)), text(format!("{} notes", app.notes.len())).center().flex(1.0)))
///         .command_palette(bind!(app.finding), command_palette(menus(app)))
/// }
/// ```
///
/// The name of each menu is the title of a section, submenus and
/// [`menu_header`](crate::menu_header)s say more about the commands in them, and shortcuts
/// work while the palette is closed, too. Commands that are disabled are left out. Those that
/// were used last come first.
///
/// Many thousands of commands are no problem. Create such a menu once and keep it in the
/// app's state, since cloning a [`Menu`] is cheap.
pub fn command_palette<S: 'static, T: Into<String>>(
    menus: impl IntoIterator<Item = (T, Menu<S>)>,
) -> CommandPalette<S> {
    CommandPalette {
        menus: menus.into_iter().map(|(t, m)| (t.into(), m)).collect(),
        placeholder: None,
        shortcut: Shortcut::parse("cmd+k").expect("a valid shortcut"),
        recent: None,
    }
}
impl<S: 'static> CommandPalette<S> {
    /// Opens and closes it. The default is `"cmd+k"`, which is Ctrl+K on Windows and Linux.
    ///
    /// # Panics
    ///
    /// If the shortcut cannot be parsed. See [`Shortcut::parse`].
    pub fn shortcut(mut self, s: &str) -> Self {
        self.shortcut = Shortcut::parse(s).unwrap_or_else(|| panic!("invalid shortcut {s:?}"));
        self
    }
    /// What to say while nothing has been typed. The default is "Search commands".
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = Some(p.into());
        self
    }
    /// Keeps what was used last in the app's state, to save it with
    /// [`data_folder`](crate::data_folder) for the next start. Otherwise, the palette
    /// remembers it for as long as the app runs.
    pub fn recent(mut self, b: impl Into<Binding<S, Vec<String>>>) -> Self {
        self.recent = Some(b.into());
        self
    }
}

/// Behind [`View::command_palette`].
pub(crate) fn present<S: 'static>(v: impl View<S>, open: Binding<S, bool>, p: CommandPalette<S>) -> El<S> {
    wrap(v, Presenter { open, palette: Rc::new(p) })
}
struct Presenter<S: 'static> {
    open: Binding<S, bool>,
    palette: Rc<CommandPalette<S>>,
}

/// What the parts of a palette share for as long as the view around it exists.
#[derive(Default)]
struct Shared {
    open: Cell<bool>,
    query: RefCell<String>,
    /// The number of the highlighted command among those that were found.
    active: Cell<usize>,
    /// Its name, to find it again when the commands change.
    active_name: RefCell<String>,
    /// The names of what was used last, latest first.
    recent: RefCell<Vec<String>>,
    /// The rows that exist, by number.
    rows: RefCell<HashMap<usize, Id>>,
}

impl<S: 'static> Presenter<S> {
    fn set(&self, cx: &mut EventCx<S>, open: bool) {
        if let Some(set) = &self.open.set {
            cx.change(set, open);
        }
    }
}
impl<S: 'static> Widget<S> for Presenter<S> {
    type State = Rc<Shared>;
    fn build(&mut self, st: &mut Rc<Shared>, cx: &mut BuildCx<S>) {
        for (_, m) in &self.palette.menus {
            m.register(cx);
        }
        if let Some(set) = self.open.set.clone() {
            cx.shortcut(self.palette.shortcut.clone(), Rc::new(move |app, cx| set(app, true, cx)));
        }
        let open = self.open.value && !cx.is_disabled();
        if open && !st.open.get() {
            st.query.take();
            st.active.set(0);
            st.active_name.take();
        }
        st.open.set(open);
        if !open {
            return;
        }
        let win = cx.window_size();
        let top = if win.w < COMPACT { 12.0 } else { (win.h * 0.14).clamp(12.0, 120.0).round() };
        let panel = El::new(Panel { palette: self.palette.clone(), shared: st.clone(), found: Rc::default(), top });
        let overlay = Overlay::new(panel).placement(Placement::Edge(Edge::Top, top)).transition(Transition::Zoom);
        cx.overlay(overlay.scrim(0.12));
    }
    fn event(&mut self, _: &mut Rc<Shared>, cx: &mut EventCx<S>, e: &Event) {
        if let Event::OverlayDismissed(_) = e {
            self.set(cx, false);
        }
    }
}

// ---- finding -------------------------------------------------------------------

/// Something that can be done.
struct Command<S: 'static> {
    menu: Menu<S>,
    index: usize,
    /// The menus and headers it is in, without the first one.
    place: Rc<str>,
    section: usize,
    icon: Option<Icon>,
}
impl<S: 'static> Command<S> {
    fn item(&self) -> &MenuItem<S> {
        &self.menu.items[self.index]
    }
    fn is_on(&self) -> bool {
        matches!(self.item().mark, Some(Mark::Check(true) | Mark::Radio(true)))
    }
    /// Where it is, starting with the menu.
    fn path(&self, sections: &[(String, Menu<S>)]) -> String {
        join(&sections[self.section].0, &self.place)
    }
    /// Tells it from the others, now and after the next start.
    fn name(&self, sections: &[(String, Menu<S>)]) -> String {
        join(&self.path(sections), &self.item().label)
    }
    fn is_named(&self, name: &str, sections: &[(String, Menu<S>)]) -> bool {
        // Nearly all of them end in something else, which is quick to see.
        name.ends_with(&self.item().label) && self.name(sections) == name
    }
}
fn join(a: &str, b: &str) -> String {
    if a.is_empty() || b.is_empty() { format!("{a}{b}") } else { format!("{a} › {b}") }
}

/// Collects what can be done in a menu and those inside it.
fn collect<S: 'static>(m: &Menu<S>, section: usize, place: &Rc<str>, icon: Option<Icon>, out: &mut Vec<Command<S>>) {
    let mut under = place.clone();
    for (index, i) in m.items.iter().enumerate() {
        match i.kind {
            Kind::Header => under = join(place, &i.label).into(),
            Kind::Separator => under = place.clone(),
            Kind::Item if !i.enabled() => {}
            Kind::Item => {
                let icon = i.icon.or(icon);
                if let Some(m) = &i.submenu {
                    collect(m, section, &join(&under, &i.label).into(), icon, out);
                } else if i.action.is_some() {
                    out.push(Command { menu: m.clone(), index, place: under.clone(), section, icon });
                }
            }
        }
    }
}

enum Line<S: 'static> {
    Header(String),
    Command {
        command: Command<S>,
        /// Its number among the commands that were found.
        number: usize,
        /// What it is in, as far as nothing else says so.
        path: String,
        /// Which parts of the texts were typed.
        hit: Hit,
    },
}

/// What the palette shows at the moment.
struct Found<S: 'static> {
    lines: Vec<Line<S>>,
    /// The line of every command.
    commands: Vec<usize>,
    /// Whether any has an icon or a check mark, so that labels line up.
    icons: bool,
}
impl<S: 'static> Default for Found<S> {
    fn default() -> Self {
        Found { lines: Vec::new(), commands: Vec::new(), icons: false }
    }
}
impl<S: 'static> Found<S> {
    fn push(&mut self, command: Command<S>, path: String, hit: Hit) {
        self.icons |= command.icon.is_some() || command.is_on();
        let number = self.commands.len();
        self.commands.push(self.lines.len());
        self.lines.push(Line::Command { command, number, path, hit });
    }
    fn command(&self, number: usize) -> Option<&Command<S>> {
        match &self.lines[*self.commands.get(number)?] {
            Line::Command { command, .. } => Some(command),
            Line::Header(_) => None,
        }
    }
    fn new(p: &CommandPalette<S>, typed: &str, recent: &[String]) -> Self {
        let mut all = Vec::new();
        for (section, (_, m)) in p.menus.iter().enumerate() {
            collect(m, section, &"".into(), None, &mut all);
        }
        // The place among those that were used last.
        let age = |c: &Command<S>| recent.iter().take(RECENT).position(|r| c.is_named(r, &p.menus));
        let query = Query::new(typed);
        let mut found = Found::default();
        if query.is_empty() {
            found.everything(p, all, age);
            return found;
        }
        let rank = |c: Command<S>| Some((query.rank(&c.item().label, || c.path(&p.menus))?, c));
        let mut hits: Vec<_> = all.into_iter().filter_map(rank).collect();
        let least = Query::least(hits.iter().map(|h| h.0.score).max().unwrap_or(0));
        hits.retain(|h| h.0.score >= least);
        // The order of the menus decides between equals.
        hits.sort_by_cached_key(|(h, c)| {
            let lately = age(c).map_or(0, |a| 8 - a as i32);
            (-h.score - lately, c.item().label.chars().count())
        });
        for (hit, c) in hits {
            let path = c.path(&p.menus);
            found.push(c, path, hit);
        }
        found
    }
    /// Shows all commands by section, and first those that were used last.
    fn everything(&mut self, p: &CommandPalette<S>, all: Vec<Command<S>>, age: impl Fn(&Command<S>) -> Option<usize>) {
        let (mut last, rest): (Vec<_>, Vec<_>) = all.into_iter().map(|c| (age(&c), c)).partition(|(a, _)| a.is_some());
        last.sort_by_key(|(age, _)| *age);
        if !last.is_empty() {
            self.lines.push(Line::Header(tr("Recent")));
        }
        for (_, c) in last {
            let path = c.path(&p.menus);
            self.push(c, path, Hit::default());
        }
        let mut section = None;
        for (_, c) in rest {
            let title = &p.menus[c.section].0;
            if section.replace(c.section) != Some(c.section) && !title.is_empty() {
                self.lines.push(Line::Header(title.clone()));
            }
            let place = c.place.to_string();
            self.push(c, place, Hit::default());
        }
    }
}

// ---- the panel -----------------------------------------------------------------

struct Panel<S: 'static> {
    palette: Rc<CommandPalette<S>>,
    shared: Rc<Shared>,
    found: Rc<Found<S>>,
    /// How far it is from the top of the window.
    top: f32,
}
#[derive(Default)]
struct PanelState {
    height: Animated<f32>,
}

impl<S: 'static> Panel<S> {
    fn compact(&self, win: Size) -> bool {
        win.w < COMPACT
    }
    fn head(&self, env: &Env) -> f32 {
        env.size.height() + 18.0
    }
    /// Highlights the command `d` further on, around the ends if `wrap`.
    fn step(&self, cx: &mut EventCx<S>, d: isize, wrap: bool) {
        let n = self.found.commands.len() as isize;
        if n > 0 {
            let to = self.shared.active.get() as isize + d;
            self.shared.active.set(if wrap { to.rem_euclid(n) } else { to.clamp(0, n - 1) } as usize);
            self.shared.name_active(self.palette.as_ref(), &self.found);
            cx.request_layout();
        }
    }
    fn key(&self, cx: &mut EventCx<S>, k: &KeyEvent) {
        const PAGE: isize = ROWS as isize - 1;
        let e = Event::KeyDown(k.clone());
        match () {
            _ if k.is(NamedKey::ArrowDown) => self.step(cx, 1, true),
            _ if k.is(NamedKey::ArrowUp) => self.step(cx, -1, true),
            _ if k.is(NamedKey::PageDown) => self.step(cx, PAGE, false),
            _ if k.is(NamedKey::PageUp) => self.step(cx, -PAGE, false),
            _ if k.is(NamedKey::Enter) => {
                if !k.repeat {
                    run(cx, &self.palette, &self.shared, &self.found, self.shared.active.get());
                }
            }
            // The text keeps the focus.
            _ if k.is(NamedKey::Tab) => {}
            _ if self.palette.shortcut.matches(&cx.real_key(k)) => cx.dismiss_overlay(),
            _ if self.palette.menus.iter().any(|(_, m)| m.run_shortcut(cx, &e)) => cx.dismiss_overlay(),
            _ => return,
        }
        cx.stop();
    }
}
impl Shared {
    fn name_active<S: 'static>(&self, p: &CommandPalette<S>, found: &Found<S>) {
        let name = found.command(self.active.get()).map(|c| c.name(&p.menus));
        self.active_name.replace(name.unwrap_or_default());
    }
}

/// Does what was chosen and closes the palette.
fn run<S: 'static>(cx: &mut EventCx<S>, p: &CommandPalette<S>, shared: &Shared, found: &Found<S>, number: usize) {
    let Some(c) = found.command(number) else { return };
    let name = c.name(&p.menus);
    let mut recent = p.recent.as_ref().map_or_else(|| shared.recent.borrow().clone(), |r| r.value.clone());
    recent.retain(|r| *r != name);
    recent.insert(0, name);
    recent.truncate(RECENT);
    match p.recent.as_ref().map(|r| &r.set) {
        Some(Some(set)) => cx.change(set, recent),
        Some(None) => {}
        None => _ = shared.recent.replace(recent),
    }
    if let Some(a) = &c.item().action {
        cx.emit(a);
    }
    if !c.item().keep_open {
        cx.dismiss_overlay();
    }
}

impl<S: 'static> Widget<S> for Panel<S> {
    type State = PanelState;
    fn env(&self, env: &mut Env) {
        on_new_surface(env);
        env.size = ControlSize::Regular;
    }
    fn build(&mut self, _: &mut PanelState, cx: &mut BuildCx<S>) {
        let (p, shared) = (&self.palette, &self.shared);
        let found = {
            let own = shared.recent.borrow();
            let recent = p.recent.as_ref().map_or(own.as_slice(), |r| r.value.as_slice());
            Found::new(p, &shared.query.borrow(), recent)
        };
        // The commands can change at any moment, and Enter must not run something else then.
        let name = shared.active_name.borrow().clone();
        let is_same = |i: &usize| found.command(*i).is_some_and(|c| c.is_named(&name, &p.menus));
        let at = shared.active.get();
        let at = if is_same(&at) { Some(at) } else { (0..found.commands.len()).find(is_same) };
        shared.active.set(at.unwrap_or(0));
        shared.name_active(p, &found);
        self.found = Rc::new(found);

        let (typed, row) = (shared.clone(), shared.clone());
        let query = Binding::new(shared.query.borrow().clone(), move |_: &mut S, q: String, _| {
            typed.query.replace(q);
            typed.active.set(0);
            typed.active_name.take();
        });
        let hint = p.placeholder.clone().unwrap_or_else(|| tr("Search commands"));
        let font = cx.theme().typography.body.clone().size(if self.compact(cx.window_size()) { 17.0 } else { 18.0 });
        let field = text_field(query).placeholder(hint).plain().text_style(font).icon(icons::SEARCH);
        cx.children.push(field.drives(Rc::new(move || row.rows.borrow().get(&row.active.get()).copied())).el());
        let results = Results { palette: p.clone(), shared: shared.clone(), found: self.found.clone() };
        cx.children.push(El::new(results));
    }
    fn layout(&mut self, st: &mut PanelState, cx: &mut LayoutCx<S>, _: Constraints) -> Size {
        let (win, env) = (cx.window_size(), cx.env().clone());
        let w = if self.compact(win) { win.w - 24.0 } else { 600.0 };
        let head = self.head(&env);
        let field = cx.layout_child(0, Constraints::up_to(size(w - PAD * 2.0 - INSET * 2.0, head)));
        cx.place_child(0, pt(INSET + PAD, ((head - field.h) / 2.0).round()));
        let room = (win.h - self.top - 12.0 - head).max(0.0);
        let list = cx.layout_child(1, Constraints::up_to(size(w, room)));
        cx.place_child(1, pt(0.0, head));
        size(w, head + cx.animate(&mut st.height, list.h, Spring::SNAPPY).clamp(0.0, room)).max(Size::ZERO)
    }
    fn paint(&mut self, _: &mut PanelState, cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let (glass, line) = (cx.theme().glass_panel, cx.theme().colors.separator);
        cx.scene.glass(Glass::new(r, RADIUS, glass));
        cx.scene.push_clip(r, RADIUS);
        cx.paint_children();
        let px = 1.0 / cx.scale_factor();
        let y = r.y + self.head(cx.env()) - px;
        cx.scene.fill(rect(r.x, y, r.w, px), 0.0, line);
        cx.scene.pop_clip();
    }
    fn event(&mut self, _: &mut PanelState, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::KeyDown(k) => self.key(cx, k),
            // Presses must not reach what it covers, and the text keeps the focus.
            Event::PointerDown(_) | Event::Wheel(_) => cx.stop(),
            _ => {}
        }
    }
    fn access(&self, _: &PanelState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::Dialog, tr("Commands"));
        n.set_modal();
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn clips(&self) -> bool {
        true
    }
}

// ---- the list ------------------------------------------------------------------

/// The commands that were found. Only the rows that can be seen exist.
struct Results<S: 'static> {
    palette: Rc<CommandPalette<S>>,
    shared: Rc<Shared>,
    found: Rc<Found<S>>,
}
#[derive(Default)]
struct ResultsState {
    scroll: ScrollState,
    /// Where every line starts, and where the last one ends.
    starts: Vec<f32>,
    /// The lines that exist.
    exist: Range<usize>,
    /// What was highlighted and typed when it was last scrolled there.
    shown: Option<(usize, String)>,
    /// Where the pointer was. It has to move before it highlights anything.
    from: Option<Point>,
}
/// The heights of a command and of a header.
fn heights(win: Size) -> (f32, f32) {
    if win.w < COMPACT { (44.0, 34.0) } else { (36.0, 30.0) }
}
impl ResultsState {
    fn visible(&self) -> Range<usize> {
        let (top, end) = (self.scroll.offset.y, self.scroll.offset.y + self.scroll.viewport.h);
        let lines = self.starts.len().saturating_sub(1);
        let first = self.starts.partition_point(|y| *y <= top).saturating_sub(1).min(lines);
        first..self.starts.partition_point(|y| *y < end).min(lines).max(first)
    }
    fn place(&self, mut put: impl FnMut(usize, Point)) {
        for (i, line) in self.exist.clone().enumerate() {
            put(i, pt(INSET, (self.starts[line] - self.scroll.offset.y).round()));
        }
    }
}
impl<S: 'static> Widget<S> for Results<S> {
    type State = ResultsState;
    fn layout(&mut self, st: &mut ResultsState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let (row, header) = heights(cx.window_size());
        let height = |l: &Line<S>| if matches!(l, Line::Header(_)) { header } else { row };
        let mut y = INSET;
        st.starts.clear();
        for l in &self.found.lines {
            st.starts.push(y);
            y += height(l);
        }
        st.starts.push(y);
        let content = if self.found.lines.is_empty() { row * 2.5 } else { y + INSET };
        let own = c.clamp(size(c.max.w, content.min(ROWS * row)));
        st.scroll.set_sizes(own, size(own.w, content));
        let now = (self.shared.active.get(), self.shared.query.borrow().clone());
        if st.shown.as_ref() != Some(&now) {
            if st.shown.as_ref().is_none_or(|s| s.1 != now.1) {
                st.scroll.jump_to(Point::ZERO);
            } else if let Some(i) = self.found.commands.get(now.0) {
                // The title above the first row comes into view with it.
                let first = if now.0 == 0 { 0.0 } else { st.starts[*i] };
                st.scroll.reveal(rect(0.0, first, own.w, st.starts[i + 1] - first), INSET);
            }
            st.shown = Some(now);
        }
        let seen = st.visible();
        st.exist = seen.start.saturating_sub(SPARE)..(seen.end + SPARE).min(self.found.lines.len());
        self.shared.rows.borrow_mut().clear();
        let rows = st.exist.clone().map(|line| {
            let (palette, shared, found) = (self.palette.clone(), self.shared.clone(), self.found.clone());
            El::new(Row { palette, shared, found, line }).key(line)
        });
        cx.set_children(rows.collect());
        for (i, line) in st.exist.clone().enumerate() {
            cx.layout_child(i, Constraints::tight(size(own.w - INSET * 2.0, height(&self.found.lines[line]))));
        }
        st.place(|i, at| cx.place_child(i, at));
        own
    }
    fn paint(&mut self, st: &mut ResultsState, cx: &mut PaintCx<S>) {
        if st.scroll.tick(cx.now()) {
            cx.request_frame();
        }
        let seen = st.visible();
        if seen.start < st.exist.start || seen.end > st.exist.end {
            cx.request_layout();
        }
        st.place(|i, at| cx.place_child(i, at));
        let r = cx.bounds();
        cx.scene.push_clip(r, 0.0);
        cx.paint_children();
        if self.found.lines.is_empty() {
            let (font, color) = (cx.theme().typography.body.clone(), cx.theme().colors.secondary_label);
            let l = cx.text(&tr("No results"), &font, TextOptions::default());
            cx.scene.text(&l, r.center() - pt(l.size().w, l.size().h) / 2.0, color);
        }
        cx.scene.pop_clip();
        st.scroll.paint_bars(cx, r, Insets::new(0.0, 0.0, RADIUS / 2.0, 0.0));
    }
    fn event(&mut self, st: &mut ResultsState, cx: &mut EventCx<S>, e: &Event) {
        let view = cx.bounds();
        if st.scroll.bar_event(cx, e, view, Insets::new(0.0, 0.0, RADIUS / 2.0, 0.0)) {
            return;
        }
        match e {
            Event::PointerMove(p) => {
                let moved = st.from.replace(p.pos).is_some_and(|f| f != p.pos);
                let over = (0..cx.child_count()).find(|i| cx.child_bounds(*i).contains(p.pos));
                let over = over.and_then(|i| self.found.lines.get(st.exist.start + i));
                if let (true, Some(Line::Command { number, .. })) = (moved, over)
                    && *number != self.shared.active.get()
                {
                    // Nothing scrolls away from the pointer.
                    st.shown = Some((*number, self.shared.query.borrow().clone()));
                    self.shared.active.set(*number);
                    self.shared.name_active(&self.palette, &self.found);
                    cx.request_frame();
                }
            }
            Event::Wheel(w) if st.scroll.wheel(w, false, true, cx.now()) => cx.request_frame(),
            _ => {}
        }
    }
    fn access(&self, _: &ResultsState, cx: &AccessCx) -> Option<accesskit::Node> {
        if !self.found.lines.is_empty() {
            return Some(cx.node(Role::ListBox, tr("Commands")));
        }
        let mut n = cx.node(Role::Status, tr("No results"));
        n.set_live(Live::Polite);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn clips(&self) -> bool {
        true
    }
}

struct Row<S: 'static> {
    palette: Rc<CommandPalette<S>>,
    shared: Rc<Shared>,
    found: Rc<Found<S>>,
    line: usize,
}
impl<S: 'static> Row<S> {
    fn line(&self) -> &Line<S> {
        &self.found.lines[self.line]
    }
    fn number(&self) -> Option<usize> {
        match self.line() {
            Line::Command { number, .. } => Some(*number),
            Line::Header(_) => None,
        }
    }
    fn paint_command(&self, cx: &mut PaintCx<S>, c: &Command<S>, path: &str, hit: &Hit, active: bool) {
        let (r, env) = (cx.bounds(), cx.env().clone());
        let item = c.item();
        let (t, k, mid) = (&env.theme, &env.theme.colors, r.center().y);
        let (mut label, mut quiet) =
            (if item.destructive { t.text_color(k.red) } else { env.label() }, k.secondary_label);
        let mut found = if item.destructive { label } else { t.text_color(env.tint) };
        if active {
            let (fill, ink) = t.fill_color(if item.destructive { k.red } else { env.tint });
            cx.scene.fill(r, RADIUS - INSET - 2.0, fill);
            (label, quiet, found) = (ink, ink.fade(0.78), ink);
        }
        let style = t.typography.body.clone().size(if r.h > 40.0 { 16.0 } else { 14.5 }).weight(450.0);
        let mut x = r.x + PAD;
        if self.found.icons {
            let s = style.size + 2.0;
            let at = rect(x, mid - s / 2.0, s, s);
            if c.is_on() {
                cx.scene.icon(icons::CHECK, at, 2.6, label);
            } else if let Some(i) = c.icon {
                cx.scene.icon(i, at, 2.0, if active { label } else { quiet });
            }
            // In line with what is typed above.
            x += (env.size.icon_size() * 1.45).max(s + 7.0);
        }
        let mut end = r.right() - PAD;
        let put = |cx: &mut PaintCx<S>, l: &Arc<TextLayout>, x: f32, c: Color| {
            cx.scene.text(l, pt(x, mid - l.size().h / 2.0), c);
        };
        if let Some(s) = &item.shortcut {
            let small = style.clone().size(style.size - 1.0);
            let l = cx.text(&s.label(), &small, TextOptions::default());
            // The name matters more.
            if l.size().w < (end - x) * 0.4 {
                end -= l.size().w;
                put(cx, &l, end, quiet);
                end -= 14.0;
            }
        }
        let l = rich(cx, &item.label, &style, &hit.label, found, end - x);
        put(cx, &l, x, label);
        x += l.size().w + 9.0;
        if !path.is_empty() && end - x > 32.0 {
            let small = style.clone().size(style.size - 1.5);
            let l = rich(cx, path, &small, &hit.path, found, end - x);
            put(cx, &l, x, quiet);
        }
    }
}
/// One line of text in which what was typed stands out.
fn rich<S: 'static>(
    cx: &PaintCx<S>,
    text: &str,
    style: &TextStyle,
    parts: &[Range<usize>],
    color: Color,
    width: f32,
) -> Arc<TextLayout> {
    let bold = style.clone().weight(650.0);
    let span = |range: &Range<usize>| TextSpan { range: range.clone(), style: bold.clone(), color: Some(color) };
    let spans: Vec<_> = parts.iter().map(span).collect();
    let options = TextOptions { direction: Some(cx.env().direction), ..TextOptions::single_line(width.max(0.0)) };
    cx.text_system().borrow_mut().layout_rich(text, style, &spans, options)
}
impl<S: 'static> Widget<S> for Row<S> {
    type State = PressState;
    fn build(&mut self, _: &mut PressState, cx: &mut BuildCx<S>) {
        if let Some(n) = self.number() {
            self.shared.rows.borrow_mut().insert(n, cx.id());
        }
    }
    fn layout(&mut self, _: &mut PressState, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut PressState, cx: &mut PaintCx<S>) {
        match self.line() {
            Line::Header(t) => {
                let r = cx.bounds();
                let style = cx.theme().typography.caption.clone().size(12.0).weight(600.0);
                let l = cx.text(t, &style, TextOptions::single_line(r.w - PAD * 2.0));
                let color = cx.theme().colors.secondary_label;
                cx.scene.text(&l, pt(r.x + PAD, r.bottom() - l.size().h - 5.0), color);
            }
            Line::Command { command, number, path, hit } => {
                self.paint_command(cx, command, path, hit, self.shared.active.get() == *number)
            }
        }
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if let Some(n) = self.number()
            && st.event(cx, e)
        {
            run(cx, &self.palette, &self.shared, &self.found, n);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let (command, number, path) = match self.line() {
            Line::Header(t) => return Some(cx.node(Role::Label, t.clone())),
            Line::Command { command, number, path, .. } => (command, *number, path),
        };
        let item = command.item();
        let mut n = cx.node(Role::ListBoxOption, item.label.clone());
        n.set_selected(self.shared.active.get() == number);
        n.set_position_in_set(number + 1);
        n.set_size_of_set(self.found.commands.len());
        n.add_action(Act::Click);
        if !path.is_empty() {
            n.set_description(path.clone());
        }
        if let Some(s) = &item.shortcut {
            n.set_keyboard_shortcut(s.label());
        }
        if let Some(Mark::Check(on) | Mark::Radio(on)) = item.mark {
            n.set_toggled(on.into());
        }
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
}
