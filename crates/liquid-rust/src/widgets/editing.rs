//! What text fields and text editors have in common: caret, selection, keyboard, mouse,
//! input methods, undo and drawing the text itself.

mod document;
mod history;

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use super::menu::ContextMenuState;
use crate::words::tr;
use crate::{
    Action, Animated, BuildCx, Corners, Env, Event, EventCx, Glass, Icon, ImeEvent, Insets, Key, KeyEvent,
    LayoutDirection, Menu, Modifiers, NamedKey, OnChange, PaintCx, Point, PointerButton, PointerEvent, Rect,
    ScrollState, Spring, TextAlign, TextOptions, TextStyle, TextSystem, WheelEvent, icons, menu, menu_item,
    menu_separator, pt, rect, size,
};
use document::{Caret, Document, Look, Preedit, diff};
use history::{Edit, History, Kind};

/// The surface a text field or text editor is drawn on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextFieldStyle {
    /// A quiet fill with rounded corners.
    #[default]
    Filled,
    /// Clear glass, for fields that float over content. Falls back to a fill when
    /// already on glass.
    Glass,
    /// Only the text.
    Plain,
}

/// What an edit menu offers. The keyboard goes through the same commands.
///
/// A menu asks [`EditState::can`] which items to enable, and runs one with
/// [`EditState::run`] from the event handler of the widget that owns the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditCommand {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// The part of a field's or editor's description that concerns the text.
pub(crate) struct Editable<S: 'static> {
    pub value: String,
    /// Without it the text can only be read and selected.
    pub set: Option<OnChange<S, String>>,
    pub multiline: bool,
    pub read_only: bool,
    /// Shows bullets, and never lets the text out.
    pub secure: bool,
    pub max_length: Option<usize>,
    /// What the Tab key inserts. `None` lets it move focus.
    pub indent: Option<String>,
    pub label: String,
    pub placeholder: String,
    pub text_style: Option<TextStyle>,
    pub align: TextAlign,
    pub surface: TextFieldStyle,
    pub on_submit: Option<Action<S>>,
    pub on_focus: Option<OnChange<S, bool>>,
    /// Replaces the menu with Cut, Copy and Paste.
    pub menu: Option<Menu<S>>,
}
impl<S: 'static> Editable<S> {
    pub fn new(b: crate::Binding<S, String>, multiline: bool) -> Self {
        Editable {
            value: b.value,
            set: b.set,
            multiline,
            read_only: false,
            secure: false,
            max_length: None,
            indent: None,
            label: String::new(),
            placeholder: String::new(),
            text_style: None,
            align: TextAlign::Start,
            surface: TextFieldStyle::Filled,
            on_submit: None,
            on_focus: None,
            menu: None,
        }
    }
    pub fn is_editable(&self) -> bool {
        self.set.is_some() && !self.read_only
    }
    /// The text style with lines of a whole number of device pixels, so that all lines
    /// are equally far apart.
    pub fn font(&self, env: &Env, scale: f32) -> TextStyle {
        let mut s = match (&self.text_style, &env.font) {
            (Some(s), _) | (None, Some(s)) => s.clone(),
            _ => env.theme.type_.body.clone().size(env.size.font_size()),
        };
        s.line_height = (s.size * s.line_height * scale).round() / scale / s.size.max(0.1);
        s
    }
    pub fn describe(&self, n: &mut accesskit::Node) {
        if !self.placeholder.is_empty() {
            n.set_placeholder(self.placeholder.clone());
        }
        if self.is_editable() {
            n.add_action(accesskit::Action::SetValue);
        } else {
            n.set_read_only();
        }
    }
}

/// Adds the builder methods that fields and editors share.
macro_rules! editable_builders {
    () => {
        /// Runs after the user changed the text. With a plain value instead of a
        /// binding, this has to store it.
        pub fn on_change(mut self, f: impl Fn(&mut S, String, &mut Cx) + 'static) -> Self {
            self.ed.set = Some(match self.ed.set.take() {
                None => Rc::new(f),
                Some(set) => Rc::new(move |s, v: String, cx| {
                    set(s, v.clone(), cx);
                    f(s, v, cx);
                }),
            });
            self
        }
        /// Runs when the text gains (`true`) or loses (`false`) keyboard focus.
        pub fn on_focus_change(mut self, f: impl Fn(&mut S, bool, &mut Cx) + 'static) -> Self {
            self.ed.on_focus = Some(Rc::new(f));
            self
        }
        /// Shows this menu on a right click or long press, instead of the one with Cut,
        /// Copy and Paste.
        pub fn context_menu(mut self, m: crate::Menu<S>) -> Self {
            self.ed.menu = Some(m);
            self
        }
        /// Shown while the text is empty.
        pub fn placeholder(mut self, t: impl Into<String>) -> Self {
            self.ed.placeholder = t.into();
            self
        }
        /// What screen readers call it. Defaults to the placeholder.
        pub fn label(mut self, t: impl Into<String>) -> Self {
            self.ed.label = t.into();
            self
        }
        /// Refuses text beyond this many characters.
        pub fn max_length(mut self, n: usize) -> Self {
            self.ed.max_length = Some(n);
            self
        }
        /// Lets the text be selected and copied, but not changed.
        pub fn read_only(mut self, on: bool) -> Self {
            self.ed.read_only = on;
            self
        }
        /// Font, size and weight. The default is body text in the current control size.
        pub fn text_style(mut self, s: TextStyle) -> Self {
            self.ed.text_style = Some(s);
            self
        }
        /// Where lines go when there is space left. The default follows the direction of
        /// the text.
        pub fn text_align(mut self, a: TextAlign) -> Self {
            self.ed.align = a;
            self
        }
        /// What is drawn behind the text.
        pub fn style(mut self, s: TextFieldStyle) -> Self {
            self.ed.surface = s;
            self
        }
        /// Draws only the text, without a surface.
        pub fn plain(self) -> Self {
            self.style(TextFieldStyle::Plain)
        }
        /// Corner radius of the surface.
        pub fn radius(mut self, r: f32) -> Self {
            self.radius = Some(r);
            self
        }
    };
}
pub(crate) use editable_builders;

// ---- keyboard ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    ParaStart,
    ParaEnd,
    Up,
    Down,
    PageUp,
    PageDown,
    Start,
    End,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Command(EditCommand),
    /// Extends the selection if the flag is set.
    Move(Motion, bool),
    /// Deletes the selection, or up to where the motion leads.
    Delete(Motion),
}

/// What a key press means in text, by the conventions of macOS or everything else.
fn binding(k: &KeyEvent, mac: bool) -> Option<Do> {
    use EditCommand::*;
    use Motion::*;
    let Modifiers { shift, ctrl, alt, meta } = k.mods;
    let command = if mac { meta && !ctrl } else { ctrl && !meta };
    let word = if mac { alt } else { ctrl };
    let plain = !ctrl && !alt && !meta;
    // Combinations that belong to the system or the app.
    let foreign = if mac { ctrl } else { alt || meta };
    Some(match &k.key {
        Key::Named(n) => match n {
            NamedKey::Backspace if !mac && alt && !ctrl && !meta => Do::Command(Undo),
            _ if foreign => return None,
            NamedKey::ArrowLeft if mac && meta => Do::Move(LineStart, shift),
            NamedKey::ArrowRight if mac && meta => Do::Move(LineEnd, shift),
            NamedKey::ArrowUp if mac && meta => Do::Move(Start, shift),
            NamedKey::ArrowDown if mac && meta => Do::Move(End, shift),
            NamedKey::ArrowLeft => Do::Move(if word { WordLeft } else { Left }, shift),
            NamedKey::ArrowRight => Do::Move(if word { WordRight } else { Right }, shift),
            NamedKey::ArrowUp => Do::Move(if word { ParaStart } else { Up }, shift),
            NamedKey::ArrowDown => Do::Move(if word { ParaEnd } else { Down }, shift),
            NamedKey::Home => Do::Move(if command { Start } else { LineStart }, shift),
            NamedKey::End => Do::Move(if command { End } else { LineEnd }, shift),
            NamedKey::PageUp => Do::Move(PageUp, shift),
            NamedKey::PageDown => Do::Move(PageDown, shift),
            NamedKey::Backspace if mac && meta => Do::Delete(LineStart),
            NamedKey::Backspace => Do::Delete(if word { WordLeft } else { Left }),
            NamedKey::Delete if mac && meta => Do::Delete(LineEnd),
            NamedKey::Delete if !mac && shift && !ctrl => Do::Command(Cut),
            NamedKey::Delete => Do::Delete(if word { WordRight } else { Right }),
            NamedKey::Insert if ctrl => Do::Command(Copy),
            NamedKey::Insert if shift => Do::Command(Paste),
            NamedKey::Copy if plain => Do::Command(Copy),
            NamedKey::Cut if plain => Do::Command(Cut),
            NamedKey::Paste if plain => Do::Command(Paste),
            NamedKey::Undo if plain => Do::Command(Undo),
            NamedKey::Redo if plain => Do::Command(Redo),
            _ => return None,
        },
        Key::Character(c) => match c.to_lowercase().as_str() {
            _ if alt => return None,
            "a" if command && !shift => Do::Command(SelectAll),
            "c" if command && !shift => Do::Command(Copy),
            "x" if command && !shift => Do::Command(Cut),
            "v" if command => Do::Command(Paste),
            "z" if command => Do::Command(if shift { Redo } else { Undo }),
            "y" if command && !mac && !shift => Do::Command(Redo),
            // The classic control keys that every text view on macOS understands.
            c if mac && ctrl && !meta => match c {
                "a" => Do::Move(ParaStart, shift),
                "e" => Do::Move(ParaEnd, shift),
                "b" => Do::Move(Left, shift),
                "f" => Do::Move(Right, shift),
                "p" => Do::Move(Up, shift),
                "n" => Do::Move(Down, shift),
                "h" => Do::Delete(Left),
                "d" => Do::Delete(Right),
                "k" => Do::Delete(ParaEnd),
                _ => return None,
            },
            _ => return None,
        },
        _ => return None,
    })
}
/// The text a key press types, if it is not a shortcut.
fn typed(k: &KeyEvent, mac: bool) -> Option<&str> {
    let Modifiers { ctrl, alt, meta, .. } = k.mods;
    // Elsewhere than on macOS, Control and Alt together stand for AltGr.
    let types = !meta && if mac { !ctrl } else { ctrl == alt };
    k.text.as_deref().filter(|t| types && !t.is_empty() && !t.contains(char::is_control))
}

// ---- state -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unit {
    #[default]
    Character,
    Word,
    Paragraph,
}
/// A selection being made with the mouse.
#[derive(Clone, Debug)]
struct Drag {
    unit: Unit,
    /// What the press selected, which stays selected whatever the direction.
    from: Range<usize>,
    pointer: Point,
    last: f64,
}

/// Caret, selection and everything else that lasts between frames.
#[derive(Default)]
pub(crate) struct EditState {
    doc: Document,
    caret: Caret,
    /// The other end of the selection.
    anchor: usize,
    /// Horizontal position that moving up and down tries to keep.
    goal_x: Option<f32>,
    history: History,
    pub scroll: ScrollState,
    focused: bool,
    /// Focus is about to come from a press on the text.
    pressed_focus: bool,
    /// The app has not answered our last change yet.
    awaiting: bool,
    drag: Option<Drag>,
    /// The caret should be scrolled into view.
    follow: bool,
    /// Escape was pressed, so Tab moves on even where it normally indents.
    tab_free: bool,
    blink_from: f64,
    caret_at: Animated<Point>,
    /// Where the text is, in window coordinates, as last drawn.
    view: Rect,
    origin: Point,
    menu: ContextMenuState,
    /// Chosen from the menu, to be run once that has closed.
    chosen: Rc<Cell<Option<EditCommand>>>,
}

const BLINK: f64 = 0.53;
/// Stop blinking after this long, so that an abandoned window does not keep waking up.
const BLINK_FOR: f64 = 20.0;
const CARET_WIDTH: f32 = 2.0;

impl EditState {
    pub fn doc_mut(&mut self) -> &mut Document {
        &mut self.doc
    }
    pub fn text(&self) -> &str {
        self.doc.text()
    }
    pub fn is_empty(&self) -> bool {
        self.doc.end() == 0 && self.doc.preedit().is_none()
    }
    /// Wraps at a new width, with the text at the top of the view staying there.
    pub fn wrap_at(&mut self, w: f32, style: TextStyle, align: TextAlign, direction: LayoutDirection) {
        let y = self.scroll.offset.y;
        let i = self.doc.para_at_y(y);
        let before = (self.doc.para_y(i), self.doc.height());
        self.doc.set_look(Look { style, wrap: Some(w), align, direction, masked: false, single_line: false });
        if y > 0.0 && before != (self.doc.para_y(i), self.doc.height()) {
            self.scroll.shift(self.doc.para_y(i) - before.0);
        }
    }
    /// Lays out on one line.
    pub fn one_line(&mut self, style: TextStyle, masked: bool) {
        self.doc.set_look(Look { style, masked, single_line: true, ..Default::default() });
    }
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret.at)..self.anchor.max(self.caret.at)
    }

    /// Adopts the app's value if it differs from what is shown. `own` marks a change
    /// that the user asked for by other means, such as a clear button.
    pub fn sync(&mut self, value: &str, own: bool, now: f64) {
        let answered = std::mem::take(&mut self.awaiting);
        if self.doc.text() == value {
            return;
        }
        let (r, new) = diff(self.doc.text(), value);
        let new = new.to_owned();
        let old = self.doc.text()[r.clone()].to_owned();
        let map = |p: usize| {
            let end = r.start + new.len();
            if p >= r.end && (answered || own || p > r.start) {
                p - r.len() + new.len()
            } else if p <= r.start {
                p
            } else {
                // The same number of characters into the replaced part.
                let n = old[..p - r.start].chars().count();
                new.char_indices().nth(n).map_or(end, |(i, _)| r.start + i)
            }
        };
        let (anchor, caret) = (map(self.anchor), Caret { at: map(self.caret.at), ..self.caret });
        if own {
            let before = (self.anchor, self.caret.at);
            let (removed, inserted) = (old.clone(), new.clone());
            self.history.record(Edit { at: r.start, removed, inserted, before, time: now, ..Default::default() });
        } else if answered {
            self.history.amend(r.clone(), old.clone(), new.clone());
        } else {
            // Undoing into a different text would make no sense.
            self.history.clear();
        }
        self.doc.replace(r, &new);
        self.place(anchor, caret);
    }
    fn place(&mut self, anchor: usize, caret: Caret) {
        (self.anchor, self.caret) = (anchor, caret);
        if let Some(p) = self.doc.preedit().cloned() {
            self.doc.set_preedit(Some(Preedit { at: caret.at, ..p }));
        }
    }
    /// Moves the caret, keeping the other end of the selection if `extend` is set.
    fn move_to(&mut self, c: Caret, extend: bool, now: f64) {
        self.place(if extend { self.anchor } else { c.at }, c);
        self.history.close();
        self.goal_x = None;
        self.touch(now);
    }
    /// Shows a steady caret and keeps it in view.
    fn touch(&mut self, now: f64) {
        (self.blink_from, self.follow) = (now, true);
    }

    fn target(&mut self, sys: &mut TextSystem, m: Motion) -> Caret {
        let (d, c) = (&mut self.doc, self.caret);
        let para = d.para_range(d.para_at(c.at));
        match m {
            Motion::Left | Motion::Right => d.step(sys, c, m == Motion::Right),
            Motion::WordLeft | Motion::WordRight => {
                let l = d.para_at(c.at);
                let forward = (m == Motion::WordRight) != d.layout(sys, l).parley().is_rtl();
                if forward {
                    Caret { at: d.next_word(sys, c.at), upstream: !cfg!(windows) }
                } else {
                    Caret::new(d.previous_word(sys, c.at))
                }
            }
            Motion::LineStart | Motion::LineEnd => d.line_edge(sys, c, m == Motion::LineEnd),
            Motion::ParaStart => Caret::new(para.start),
            Motion::ParaEnd => Caret { at: para.end, upstream: true },
            Motion::Start => Caret::new(0),
            Motion::End => Caret { at: d.end(), upstream: true },
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown => {
                let r = d.caret_rect(sys, c);
                let x = *self.goal_x.get_or_insert(r.x);
                let page = (self.view.h - r.h).max(r.h);
                let to = match m {
                    Motion::Up => d.next_line(sys, c, false, x),
                    Motion::Down => d.next_line(sys, c, true, x),
                    Motion::PageUp => (r.y >= 1.0).then(|| d.hit(sys, pt(x, r.center().y - page))),
                    _ => (r.bottom() < d.height() - 1.0).then(|| d.hit(sys, pt(x, r.center().y + page))),
                };
                let up = matches!(m, Motion::Up | Motion::PageUp);
                to.unwrap_or(if up { Caret::new(0) } else { Caret::new(d.end()) })
            }
        }
    }
    fn go(&mut self, sys: &mut TextSystem, m: Motion, extend: bool, now: f64) {
        let sel = self.selection();
        if !extend && !sel.is_empty() && matches!(m, Motion::Left | Motion::Right) {
            // Collapses to the side the arrow points at.
            let l = self.doc.para_at(self.caret.at);
            let to_end = (m == Motion::Right) != self.doc.layout(sys, l).parley().is_rtl();
            self.move_to(Caret::new(if to_end { sel.end } else { sel.start }), false, now);
            return;
        }
        let to = self.target(sys, m);
        let goal = self.goal_x;
        self.move_to(to, extend, now);
        if matches!(m, Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown) {
            self.goal_x = goal;
        }
    }

    // ---- changes ---------------------------------------------------------------

    fn replace(&mut self, r: Range<usize>, new: &str, kind: Kind, now: f64) -> bool {
        let removed = self.doc.text()[r.clone()].to_owned();
        if removed == new {
            return false;
        }
        let before = (self.anchor, self.caret.at);
        self.doc.replace(r.clone(), new);
        let edit = Edit { at: r.start, removed, inserted: new.into(), before, kind, time: now, joined: false };
        self.history.record(edit);
        let at = r.start + new.len();
        self.place(at, Caret::new(at));
        self.goal_x = None;
        self.touch(now);
        true
    }
    /// Replaces the selection with text the user typed, pasted or dictated.
    fn insert<S>(&mut self, o: &Editable<S>, new: &str, kind: Kind, now: f64) -> bool {
        let new = clean(new, o.multiline);
        let sel = self.selection();
        let mut new = new.as_str();
        if let Some(max) = o.max_length {
            let used = self.doc.text().chars().count() - self.doc.text()[sel.clone()].chars().count();
            if let Some((end, _)) = new.char_indices().nth(max.saturating_sub(used)) {
                new = &new[..end];
            }
        }
        if new.is_empty() && kind == Kind::Typing {
            return false;
        }
        self.replace(sel, new, kind, now)
    }
    fn delete(&mut self, sys: &mut TextSystem, m: Motion, now: f64) -> bool {
        let sel = self.selection();
        if !sel.is_empty() {
            return self.replace(sel, "", Kind::Single, now);
        }
        let at = self.caret.at;
        let (r, kind) = match m {
            Motion::Left => (self.doc.before(sys, at), Kind::Typing),
            Motion::Right => (self.doc.after(sys, at), Kind::Typing),
            _ => {
                let mut to = match m {
                    // Deleting follows the text, not its direction on screen.
                    Motion::WordLeft => self.doc.previous_word(sys, at),
                    Motion::WordRight => self.doc.next_word(sys, at),
                    _ => self.target(sys, m).at,
                };
                // At the edge of a line, go on with the line break.
                if to == at && matches!(m, Motion::LineStart) {
                    to = self.doc.before(sys, at).start;
                } else if to == at && matches!(m, Motion::LineEnd | Motion::ParaEnd) {
                    to = self.doc.after(sys, at).end;
                }
                (at.min(to)..at.max(to), Kind::Single)
            }
        };
        self.replace(r, "", kind, now)
    }
    /// Indents or outdents all paragraphs the selection touches.
    fn shift_lines(&mut self, indent: &str, out: bool, now: f64) -> bool {
        let sel = self.selection();
        let (a, b) = (self.doc.para_at(sel.start), self.doc.para_at(sel.end));
        let range = self.doc.para_range(a).start..self.doc.para_range(b).end;
        let mut new = String::new();
        for i in a..=b {
            let line = &self.doc.text()[self.doc.full_para_range(i)];
            let line = &line[..line.len().min(range.end - self.doc.para_range(i).start)];
            if out {
                let spaces = line.bytes().take(indent.len().max(1)).take_while(|b| *b == b' ').count();
                new.push_str(line.strip_prefix('\t').unwrap_or(&line[spaces..]));
            } else {
                if !line.trim().is_empty() {
                    new.push_str(indent);
                }
                new.push_str(line);
            }
        }
        let (start, single, grown) = (range.start, a == b, new.len() as isize - range.len() as isize);
        if !self.replace(range, &new, Kind::Single, now) {
            return false;
        }
        if single {
            let at = sel.end.saturating_add_signed(grown).max(start);
            self.place(at, Caret::new(at));
        } else {
            self.place(start, Caret::new(start + new.len()));
        }
        true
    }

    /// Shows the menu if it is open. Called while the owner is built.
    pub fn show_menu<S: 'static>(&mut self, cx: &mut BuildCx<S>, o: &Editable<S>) {
        if !self.menu.is_open() {
            return;
        }
        if let Some(m) = &o.menu {
            return self.menu.show(cx, m);
        }
        let item = |c: EditCommand, label: &str, icon: Icon, keys: &str| {
            let chosen = self.chosen.clone();
            let item = menu_item(tr(label)).icon(icon).shortcut(keys).disabled(!self.can(c, o));
            item.on_select(move |_: &mut S, _| chosen.set(Some(c)))
        };
        let undo = o.is_editable().then(|| {
            [
                item(EditCommand::Undo, "Undo", icons::UNDO_2, "cmd+z"),
                item(EditCommand::Redo, "Redo", icons::REDO_2, "cmd+shift+z"),
                menu_separator(),
                item(EditCommand::Cut, "Cut", icons::SCISSORS, "cmd+x"),
            ]
        });
        let mut items: Vec<_> = undo.into_iter().flatten().collect();
        items.push(item(EditCommand::Copy, "Copy", icons::COPY, "cmd+c"));
        if o.is_editable() {
            items.push(item(EditCommand::Paste, "Paste", icons::CLIPBOARD_PASTE, "cmd+v"));
        }
        items.push(menu_separator());
        items.push(item(EditCommand::SelectAll, "Select all", icons::TEXT_CURSOR, "cmd+a"));
        self.menu.show(cx, &menu(items));
    }

    pub fn can<S>(&self, c: EditCommand, o: &Editable<S>) -> bool {
        let (edit, selected) = (o.is_editable(), self.anchor != self.caret.at);
        match c {
            EditCommand::Undo => edit && self.history.can_undo(),
            EditCommand::Redo => edit && self.history.can_redo(),
            EditCommand::Cut => edit && selected && !o.secure,
            EditCommand::Copy => selected && !o.secure,
            EditCommand::Paste => edit,
            EditCommand::SelectAll => self.doc.end() > 0,
        }
    }
    /// Deletes everything, as pressing Escape in a search field does.
    pub fn clear<S: 'static>(&mut self, cx: &mut EventCx<S>, o: &Editable<S>) {
        let changed = self.replace(0..self.doc.end(), "", Kind::Single, cx.now());
        self.finish(cx, o, changed);
    }
    /// Scrolls with the wheel. Returns whether there was anything to scroll.
    pub fn wheel(&mut self, w: &WheelEvent, now: f64) -> bool {
        self.follow = false;
        self.scroll.wheel(w, false, true, now)
    }
    /// Runs a command and tells the app about the result.
    pub fn run<S: 'static>(&mut self, cx: &mut EventCx<S>, c: EditCommand, o: &Editable<S>) {
        if !self.can(c, o) {
            return;
        }
        let now = cx.now();
        let sel = self.selection();
        if matches!(c, EditCommand::Cut | EditCommand::Copy) {
            cx.cx().set_clipboard(&self.doc.text()[sel.clone()]);
        }
        let changed = match c {
            EditCommand::Copy => false,
            EditCommand::Cut => self.replace(sel, "", Kind::Single, now),
            EditCommand::Paste => match cx.cx().clipboard() {
                Some(t) => self.insert(o, &t, Kind::Single, now),
                None => false,
            },
            EditCommand::SelectAll => {
                self.history.close();
                self.goal_x = None;
                self.place(0, Caret { at: self.doc.end(), upstream: true });
                self.blink_from = now;
                false
            }
            EditCommand::Undo | EditCommand::Redo => {
                let doc = &mut self.doc;
                let sel = match c {
                    EditCommand::Undo => self.history.undo(|r, s| doc.replace(r, s)),
                    _ => self.history.redo(|r, s| doc.replace(r, s)),
                };
                if let Some((anchor, caret)) = sel {
                    self.place(anchor, Caret::new(caret));
                    self.goal_x = None;
                    self.touch(now);
                }
                sel.is_some()
            }
        };
        self.finish(cx, o, changed);
    }
    /// Reports a change to the app and makes sure that the result will be seen.
    fn finish<S: 'static>(&mut self, cx: &mut EventCx<S>, o: &Editable<S>, changed: bool) {
        cx.request_frame();
        if changed && let Some(set) = &o.set {
            self.awaiting = true;
            cx.change(set, self.doc.text().to_owned());
        }
        if self.focused && self.follow {
            self.reveal_caret(cx);
        }
    }
    /// Asks the surroundings to scroll until the caret is visible.
    pub fn reveal_caret<S: 'static>(&mut self, cx: &mut EventCx<S>) {
        let r = self.caret_rect(&mut cx.text_system().borrow_mut());
        let mut at = r.translate(self.origin);
        if self.scroll.max_offset().y > 0.0 {
            // The view itself is going to scroll to the caret.
            at.y = at.y.min(self.view.bottom() - at.h).max(self.view.y);
        }
        let at = cx.node.to_window(rect(at.x, at.y, 1.0, at.h));
        cx.scroll_into_view(at.translate(-cx.bounds().origin()));
    }
    fn caret_rect(&mut self, sys: &mut TextSystem) -> Rect {
        self.doc.caret_rect(sys, self.caret)
    }

    // ---- events ----------------------------------------------------------------

    pub fn event<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event, o: &Editable<S>) {
        if cx.is_disabled() {
            return;
        }
        let now = cx.now();
        // Text is the same whichever way the interface runs, so all of this works in real
        // window coordinates and with the real arrow keys.
        let (given, turned) = (e, cx.node.mirror.map(|w| e.mirrored(w)));
        let e = turned.as_ref().unwrap_or(given);
        if let Event::PointerDown(p) = e
            && p.button == PointerButton::Secondary
        {
            self.secondary_press(cx, p.pos);
        }
        let caret = self.caret_rect(&mut cx.text_system().borrow_mut()).translate(self.origin);
        let caret = cx.node.to_window(caret);
        if self.menu.event(cx, given, |_| caret) {
            if matches!(e, Event::OverlayDismissed(_)) {
                cx.focus();
                if let Some(c) = self.chosen.take() {
                    self.run(cx, c, o);
                }
            }
            return;
        }
        if o.menu.as_ref().is_some_and(|m| m.run_shortcut(cx, given)) {
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.capture_pointer();
                cx.stop();
                // A touch may still turn into scrolling, so wait for its end.
                if !p.touch {
                    self.press(cx, p, o);
                }
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                if let Some(d) = &mut self.drag {
                    d.pointer = p.pos;
                    self.drag_to(&mut cx.text_system().borrow_mut(), now);
                    cx.request_frame();
                }
            }
            Event::PointerUp(p) => {
                if p.touch && self.view.expand(12.0).contains(p.pos) {
                    self.press(cx, p, o);
                }
                self.drag = None;
            }
            Event::PointerCancel => self.drag = None,
            Event::KeyDown(k) => self.key(cx, k, o),
            Event::Ime(e) if o.is_editable() => {
                cx.stop();
                self.ime(cx, e, o);
            }
            // The menu borrows the focus. To the user and the app the text keeps it.
            Event::FocusIn if self.focused => {}
            Event::FocusOut if self.menu.is_open() => cx.set_ime_area(None),
            Event::FocusIn => {
                self.focused = true;
                self.tab_free = false;
                self.touch(now);
                if !std::mem::take(&mut self.pressed_focus) && !o.multiline {
                    self.place(0, Caret { at: self.doc.end(), upstream: true });
                }
                if let Some(f) = &o.on_focus {
                    cx.change(f, true);
                }
            }
            Event::FocusOut => {
                // Text that was being composed is not lost.
                if let Some(p) = self.doc.preedit().cloned() {
                    self.doc.set_preedit(None);
                    let changed = self.insert(o, &p.text, Kind::Single, now);
                    self.finish(cx, o, changed);
                }
                self.focused = false;
                self.drag = None;
                self.history.close();
                cx.set_ime_area(None);
                if let Some(f) = &o.on_focus {
                    cx.change(f, false);
                }
                cx.request_frame();
            }
            Event::SetValue(v) if o.is_editable() => {
                self.place(0, Caret::new(self.doc.end()));
                let changed = self.insert(o, v, Kind::Single, now);
                self.finish(cx, o, changed);
            }
            _ => {}
        }
    }

    /// Selects what the menu will be about.
    fn secondary_press<S: 'static>(&mut self, cx: &mut EventCx<S>, pos: Point) {
        let sys = cx.text_system();
        let sys = &mut *sys.borrow_mut();
        let at = pos - self.origin;
        let hit = self.doc.hit(sys, at);
        let sel = self.selection();
        if sel.is_empty() || !(sel.start..=sel.end).contains(&hit.at) {
            self.move_to(hit, false, cx.now());
            if cfg!(target_os = "macos") {
                let w = self.doc.word_at(sys, at);
                self.place(w.start, Caret::new(w.end));
            }
        }
        self.focus(cx);
    }
    fn focus<S: 'static>(&mut self, cx: &mut EventCx<S>) {
        if !self.focused {
            self.pressed_focus = true;
            cx.focus();
        }
        cx.request_frame();
    }
    fn press<S: 'static>(&mut self, cx: &mut EventCx<S>, p: &PointerEvent, o: &Editable<S>) {
        let now = cx.now();
        let sys = cx.text_system();
        let sys = &mut *sys.borrow_mut();
        let at = p.pos - self.origin;
        let unit = match p.clicks.max(1) % 3 {
            1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Paragraph,
        };
        let from = self.unit_at(sys, unit, at);
        let below = o.multiline && at.y > self.doc.height();
        if p.mods.shift && unit == Unit::Character {
            // Goes on from where the selection started.
            self.drag = Some(Drag { unit, from: self.anchor..self.anchor, pointer: p.pos, last: now });
            self.drag_to(sys, now);
        } else {
            let caret = match unit {
                Unit::Character if below => Caret { at: self.doc.end(), upstream: true },
                Unit::Character => self.doc.hit(sys, at),
                _ => Caret { at: from.end, upstream: true },
            };
            self.move_to(caret, false, now);
            if unit != Unit::Character {
                self.anchor = from.start;
            }
            let from = self.selection();
            self.drag = Some(Drag { unit, from, pointer: p.pos, last: now });
        }
        self.focus(cx);
    }
    fn unit_at(&mut self, sys: &mut TextSystem, unit: Unit, p: Point) -> Range<usize> {
        match unit {
            Unit::Character => {
                let at = self.doc.hit(sys, p).at;
                at..at
            }
            Unit::Word => self.doc.word_at(sys, p),
            Unit::Paragraph => self.doc.full_para_range(self.doc.para_at_y(p.y)),
        }
    }
    /// Extends the selection to the pointer, by whole words after a double click.
    fn drag_to(&mut self, sys: &mut TextSystem, now: f64) {
        let Some(d) = self.drag.clone() else { return };
        let p = d.pointer - self.origin;
        let to = self.unit_at(sys, d.unit, p);
        let (anchor, caret) = if to.start < d.from.start {
            (d.from.end, Caret::new(to.start))
        } else if d.unit == Unit::Character {
            (d.from.start, self.doc.hit(sys, p))
        } else {
            (d.from.start, Caret { at: to.end.max(d.from.end), upstream: true })
        };
        if (anchor, caret) != (self.anchor, self.caret) {
            self.place(anchor, caret);
            self.goal_x = None;
            self.blink_from = now;
        }
    }

    fn key<S: 'static>(&mut self, cx: &mut EventCx<S>, k: &KeyEvent, o: &Editable<S>) {
        let now = cx.now();
        if self.doc.preedit().is_some() {
            // The input method uses the keys for itself.
            return cx.stop();
        }
        let KeyEvent { mods, .. } = *k;
        let bare = !mods.ctrl && !mods.alt && !mods.meta;
        let edit = o.is_editable();
        if k.is(NamedKey::Enter) {
            if o.multiline && edit && bare {
                cx.stop();
                let line = self.doc.para_range(self.doc.para_at(self.selection().start));
                let line = &self.doc.text()[line.start..self.selection().start];
                let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
                let new = format!("\n{}", if o.indent.is_some() { &line[..lead] } else { "" });
                let changed = self.insert(o, &new, Kind::Typing, now);
                self.finish(cx, o, changed);
            } else if let Some(a) = o.on_submit.as_ref().filter(|_| !o.multiline && bare) {
                cx.stop();
                self.history.close();
                if !k.repeat {
                    cx.emit(a);
                }
            }
            return;
        }
        if k.is(NamedKey::Escape) {
            self.tab_free = true;
            return;
        }
        if k.is(NamedKey::Tab) {
            if let Some(indent) = o.indent.as_ref().filter(|_| edit && bare && !self.tab_free) {
                cx.stop();
                let lines = self.doc.text()[self.selection()].contains('\n');
                let changed = if lines || mods.shift {
                    self.shift_lines(indent, mods.shift, now)
                } else {
                    self.insert(o, indent, Kind::Typing, now)
                };
                self.finish(cx, o, changed);
            }
            return;
        }
        self.tab_free = false;
        let mac = cfg!(target_os = "macos");
        match binding(k, mac) {
            Some(Do::Command(c)) => {
                // What cannot be done here is left for the app, for example to undo
                // something else.
                if self.can(c, o) {
                    cx.stop();
                    self.run(cx, c, o);
                }
            }
            Some(Do::Move(m, extend)) => {
                self.go(&mut cx.text_system().borrow_mut(), m, extend, now);
                // Lists of suggestions around a field are driven by the arrow keys.
                if o.multiline || !matches!(m, Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown) {
                    cx.stop();
                }
                self.finish(cx, o, false);
            }
            Some(Do::Delete(m)) if edit => {
                cx.stop();
                let changed = self.delete(&mut cx.text_system().borrow_mut(), m, now);
                self.finish(cx, o, changed);
            }
            Some(Do::Delete(_)) => {}
            None => {
                if let Some(t) = typed(k, mac).filter(|_| edit) {
                    cx.stop();
                    let changed = self.insert(o, t, Kind::Typing, now);
                    self.finish(cx, o, changed);
                }
            }
        }
    }

    fn ime<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &ImeEvent, o: &Editable<S>) {
        let now = cx.now();
        let changed = match e {
            // A secret must not be spelled out while it is composed.
            ImeEvent::Preedit(..) if o.secure => false,
            ImeEvent::Preedit(t, active) if !t.is_empty() => {
                let sel = self.selection();
                let changed = !sel.is_empty() && self.replace(sel, "", Kind::Single, now);
                let n = t.len();
                let (a, b) = active.unwrap_or((n, n));
                let valid = a <= b && t.is_char_boundary(a) && t.is_char_boundary(b);
                let p = Preedit { text: t.clone(), active: if valid { a..b } else { n..n }, at: self.caret.at };
                self.doc.set_preedit(Some(p));
                self.touch(now);
                changed
            }
            ImeEvent::Preedit(..) => {
                self.doc.set_preedit(None);
                false
            }
            ImeEvent::Commit(t) => {
                self.doc.set_preedit(None);
                self.insert(o, t, Kind::Typing, now)
            }
        };
        cx.request_layout();
        self.finish(cx, o, changed);
    }

    // ---- drawing ---------------------------------------------------------------

    /// Draws the text into `view`, scrolled so that the caret is visible. `inset` is
    /// space around the text that scrolls with it.
    pub fn paint<S: 'static>(&mut self, cx: &mut PaintCx<S>, o: &Editable<S>, view: Rect, inset: Insets) {
        let k = cx.scale_factor();
        let snap = |v: f32| (v * k).round() / k;
        let now = cx.now();
        let sys = cx.text_system();
        let sys = &mut *sys.borrow_mut();
        // Like events, drawing is done in real window coordinates.
        let rtl = cx.env().direction.is_rtl();
        let (view, inset) = (cx.node.to_window(view), if rtl { inset.mirrored() } else { inset });
        let mirror = cx.scene.set_mirror(None);
        self.view = view;
        self.autoscroll(cx, sys, view, o.multiline);
        let shift = if o.multiline { inset.left } else { self.scroll_line(sys, view, o.align, rtl) };
        let visible = if o.multiline { self.scroll_lines(cx, sys, view, inset) } else { 0..1 };
        let origin = pt(view.x + shift - self.scroll.offset.x, view.y + inset.top - self.scroll.offset.y);
        self.origin = pt(origin.x, snap(origin.y));
        let origin = self.origin;

        let env = cx.env().clone();
        // A caret at the very start or end is centred on the edge of the text.
        cx.scene.push_clip(if o.multiline { view } else { view.expand_xy(CARET_WIDTH, 0.0) }, 0.0);
        if self.is_empty() && !o.placeholder.is_empty() {
            let wrap = o.multiline.then_some((view.w - inset.horizontal()).max(0.0));
            let opts = TextOptions {
                max_width: wrap,
                align: if o.multiline { o.align } else { TextAlign::Start },
                direction: wrap.map(|_| env.direction),
                ..Default::default()
            };
            let l = sys.layout(&o.placeholder, &o.font(&env, k), opts);
            let free = if o.multiline && !rtl { 0.0 } else { (wrap.unwrap_or(view.w) - l.size().w).max(0.0) };
            let x = match o.align {
                TextAlign::Center => free / 2.0,
                a if (a == TextAlign::End) != rtl => free,
                _ => 0.0,
            };
            let x = if o.multiline { origin.x } else { view.x } + x;
            let c = env.foreground.map_or(env.theme.colors.tertiary_label, |c| c.fade(0.45));
            cx.scene.text(&l, pt(x, origin.y), c);
        }

        let sel = self.selection();
        if self.focused && !sel.is_empty() {
            let width = (view.w - inset.horizontal()).max(0.0);
            let mut rects: Vec<Rect> = Vec::new();
            for i in visible.clone() {
                self.doc.selection_rects(sys, i, &sel, width, |r| {
                    let r = r.translate(origin);
                    let (top, bottom) = (snap(r.y), snap(r.bottom()));
                    rects.push(rect(r.x, top, r.w, bottom - top));
                });
            }
            let c = if cx.is_window_active() {
                env.tint.alpha(if env.theme.is_dark() { 0.42 } else { 0.24 })
            } else {
                env.theme.colors.fill
            };
            for (i, r) in rects.iter().enumerate() {
                let near = &rects[i.saturating_sub(4)..(i + 5).min(rects.len())];
                cx.scene.fill(*r, joined_corners(*r, near, 4.0), c);
            }
        }
        self.doc.preedit_rects(sys, |r| cx.scene.fill(r.translate(origin), 3.0, env.tint.alpha(0.18)));
        for i in visible.clone() {
            let mut l = self.doc.layout(sys, i);
            if !o.multiline && !self.focused && !o.secure && l.size().w > view.w && !l.parley().is_rtl() {
                let opts = TextOptions { max_width: Some(view.w), max_lines: Some(1), ..Default::default() };
                l = sys.layout(self.doc.text(), &o.font(&env, k), opts);
            }
            cx.scene.text(&l, pt(origin.x, snap(origin.y + self.doc.para_y(i))), env.label());
        }
        self.doc.trim(visible);
        if self.focused {
            self.paint_caret(cx, sys, o, now);
        }
        cx.scene.pop_clip();
        cx.scene.set_mirror(mirror);
    }

    fn paint_caret<S: 'static>(&mut self, cx: &mut PaintCx<S>, sys: &mut TextSystem, o: &Editable<S>, now: f64) {
        let r = self.caret_rect(sys);
        let input = o.is_editable() && !o.secure && cx.is_window_active();
        let area = cx.node.to_window(rect(r.x, r.y, CARET_WIDTH, r.h).translate(self.origin));
        cx.set_ime_area(input.then_some(area));
        let to = r.origin();
        // The caret glides along a line, but jumps between lines and over long distances.
        if self.caret_at.target().is_none_or(|t| t.y != to.y || (t.x - to.x).abs() > r.h * 2.0) {
            self.caret_at.snap(to);
        }
        let at = cx.animate(&mut self.caret_at, to, Spring::new(0.1, 1.0));
        if self.anchor != self.caret.at || !o.is_editable() || !cx.is_window_active() {
            return;
        }
        let since = now - self.blink_from;
        let steady = cx.theme().reduce_motion || since >= BLINK_FOR;
        if !steady {
            cx.wake_after(BLINK - since.rem_euclid(BLINK) + 0.001);
            if (since / BLINK) as i64 % 2 == 1 {
                return;
            }
        }
        let h = (r.h * 0.94).min(o.font(cx.env(), 1.0).size * 1.4);
        let p = at + self.origin;
        let mut x = p.x - CARET_WIDTH / 2.0;
        if o.multiline {
            x = x.min(self.view.right() - CARET_WIDTH).max(self.view.x);
        }
        let c = cx.env().tint;
        cx.scene.fill(rect(x, p.y + (r.h - h) / 2.0, CARET_WIDTH, h), Corners::CAPSULE, c);
    }

    /// Places a single line and returns how far it is moved by its alignment.
    fn scroll_line(&mut self, sys: &mut TextSystem, view: Rect, align: TextAlign, rtl_interface: bool) -> f32 {
        let l = self.doc.layout(sys, 0);
        let (w, rtl) = (l.parley().full_width(), l.parley().is_rtl());
        let free = view.w - w;
        self.scroll.set_sizes(view.size(), size(w + CARET_WIDTH, view.h));
        if !self.focused {
            // Shows the beginning again once editing is over.
            let x = if rtl { self.scroll.max_offset().x } else { 0.0 };
            self.scroll.scroll_to(pt(x, 0.0), true);
        } else if std::mem::take(&mut self.follow) {
            let x = self.caret_rect(sys).x;
            let off = self.scroll.offset.x;
            // Leaves some of the text beyond the caret visible.
            let margin = (view.w * 0.2).min(24.0);
            let to = off.min(x - margin).max(x + margin - view.w);
            self.scroll.scroll_to(pt(to, 0.0), true);
        }
        let mut end = align == TextAlign::End || (rtl && matches!(align, TextAlign::Start | TextAlign::Justify));
        if rtl_interface {
            end = align != TextAlign::End;
        }
        match align {
            _ if free <= 0.0 => 0.0,
            TextAlign::Center => free / 2.0,
            _ if end => free,
            _ => 0.0,
        }
    }

    /// Advances scrolling and returns the paragraphs to draw.
    fn scroll_lines<S: 'static>(
        &mut self,
        cx: &mut PaintCx<S>,
        sys: &mut TextSystem,
        view: Rect,
        inset: Insets,
    ) -> Range<usize> {
        let content = |d: &Document| size(view.w, d.height() + inset.vertical());
        self.scroll.set_sizes(view.size(), content(&self.doc));
        if self.scroll.tick(cx.now()) {
            cx.request_frame();
        }
        if self.focused && self.follow {
            let r = self.caret_rect(sys).translate(pt(0.0, inset.top));
            self.scroll.set_sizes(view.size(), content(&self.doc));
            self.scroll.reveal(rect(0.0, r.y, 0.0, r.h), inset.top.max(4.0));
            // Paragraphs on the way may turn out larger than estimated, so keep
            // checking until the caret has been reached.
            self.follow = self.scroll.is_moving();
            if self.follow {
                cx.request_frame();
            }
        }
        // The visible part can be smaller than the view, inside another scroll view.
        let clip = cx.scene.clip_bounds().map_or(view, |c| c.intersect(&view));
        let top = |me: &Self| me.scroll.offset.y - inset.top + (clip.y - view.y);
        let first = self.doc.para_at_y(top(self));
        let mut i = first;
        while i < self.doc.para_count() && self.doc.para_y(i) < top(self) + clip.h {
            let before = self.doc.height();
            let above = self.doc.para_y(i) < top(self);
            self.doc.layout(sys, i);
            let grown = self.doc.height() - before;
            // An estimate above the view was off. Move along, so that what can be seen
            // stays in place.
            if above && grown != 0.0 && self.scroll.offset.y > 0.0 {
                self.scroll.shift(grown);
            }
            i += 1;
        }
        self.scroll.set_sizes(view.size(), content(&self.doc));
        first..i
    }

    /// Scrolls while a selection is dragged past the edge.
    fn autoscroll<S: 'static>(&mut self, cx: &mut PaintCx<S>, sys: &mut TextSystem, view: Rect, multiline: bool) {
        let now = cx.now();
        let Some(d) = &mut self.drag else { return };
        let dt = (now - d.last).clamp(0.0, 0.05) as f32;
        d.last = now;
        let p = d.pointer;
        let (past, axis) = if multiline {
            ((p.y - view.bottom()).max(0.0) + (p.y - view.y).min(0.0), pt(0.0, 1.0))
        } else {
            ((p.x - view.right()).max(0.0) + (p.x - view.x).min(0.0), pt(1.0, 0.0))
        };
        if past == 0.0 {
            return;
        }
        // Faster the further away the pointer is.
        let to = self.scroll.offset + axis * ((past * 10.0).clamp(-1500.0, 1500.0) * dt);
        let from = self.scroll.offset;
        self.scroll.scroll_to(to, true);
        let moved = self.scroll.offset - from;
        self.origin -= moved;
        self.follow = false;
        self.drag_to(sys, now);
        let end = self.scroll.clamp(from + axis * past.signum());
        if end != from {
            cx.request_frame();
        }
    }
}

/// Prepares text from outside for insertion.
fn clean(t: &str, multiline: bool) -> String {
    if multiline {
        let t = t.replace("\r\n", "\n").replace('\r', "\n");
        t.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
    } else {
        let t = t.trim_end_matches(['\r', '\n']).replace("\r\n", " ");
        t.chars().map(|c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c }).filter(|c| !c.is_control()).collect()
    }
}

/// Rounds only the corners of `r` that no other rectangle continues.
fn joined_corners(r: Rect, near: &[Rect], radius: f32) -> Corners {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
    let corner = |x: f32, above: bool| {
        let touches = |q: &&Rect| if above { (q.bottom() - r.y).abs() < 0.6 } else { (q.y - r.bottom()).abs() < 0.6 };
        let covered = near.iter().filter(touches).any(|q| q.x <= x + 0.5 && q.right() >= x - 0.5);
        if covered { 0.0 } else { radius }
    };
    Corners::new(corner(r.x, true), corner(r.right(), true), corner(r.right(), false), corner(r.x, false))
}

/// Draws what is behind the text, including the ring that shows focus.
pub(crate) fn paint_surface<S: 'static>(
    cx: &mut PaintCx<S>,
    surface: TextFieldStyle,
    r: Rect,
    radius: f32,
    (focus, hover, error): (f32, f32, f32),
) {
    let env = cx.env().clone();
    let k = &env.theme.colors;
    let accent = env.tint.mix(k.red, error);
    match surface {
        TextFieldStyle::Plain => return,
        TextFieldStyle::Glass if !env.on_glass => {
            cx.scene.glass(Glass::new(r, radius, env.theme.glass));
        }
        _ => {
            cx.scene.fill(r, radius, k.tertiary_fill.mix(k.secondary_fill, hover * (1.0 - focus)));
            if !env.theme.is_dark() {
                cx.scene.fill(r, radius, k.surface.fade(focus * 0.85));
            }
            if env.theme.increase_contrast {
                cx.scene.stroke(r, radius, 1.0, k.separator);
            }
        }
    }
    cx.scene.stroke(r, radius, 1.5, k.red.fade(error * (1.0 - focus) * 0.9));
    // The ring closes in on the field as it appears.
    let gap = 3.0 + 3.0 * (1.0 - focus);
    cx.scene.stroke(r.expand(gap), radius + gap, 3.0, accent.fade(0.5 * focus));
}

/// The size of the surface around text: line height plus the padding of the control size.
pub(crate) fn control_height(env: &Env, line: f32) -> f32 {
    env.size.height().max((line + 8.0).ceil())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, mods: &str) -> KeyEvent {
        let has = |m| mods.contains(m);
        KeyEvent {
            text: matches!(key, Key::Character(_)).then(|| "x".into()),
            mods: Modifiers { shift: has('S'), ctrl: has('C'), alt: has('A'), meta: has('M') },
            key,
            repeat: false,
        }
    }

    #[test]
    fn each_platform_has_its_own_keys() {
        use EditCommand::{Paste, Redo};
        use Motion::*;
        use NamedKey::{ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, Home, Insert};
        let on = |mac: bool, k: NamedKey, mods: &str| binding(&press(Key::Named(k), mods), mac);
        let ch = |mac: bool, c: &str, mods: &str| binding(&press(Key::Character(c.into()), mods), mac);
        for mac in [false, true] {
            assert_eq!(on(mac, ArrowLeft, "S"), Some(Do::Move(Left, true)));
            assert_eq!(on(mac, ArrowLeft, "CM"), None);
            assert_eq!(on(mac, Backspace, "S"), Some(Do::Delete(Left)));
            assert_eq!(ch(mac, "a", ""), None);
            assert_eq!(ch(mac, "s", if mac { "M" } else { "C" }), None, "the app may want it");
        }
        assert_eq!(on(false, ArrowRight, "C"), Some(Do::Move(WordRight, false)));
        assert_eq!(on(false, ArrowRight, "A"), None);
        assert_eq!(on(false, Home, "CS"), Some(Do::Move(Start, true)));
        assert_eq!(on(false, Delete, "C"), Some(Do::Delete(WordRight)));
        assert_eq!(on(false, Insert, "S"), Some(Do::Command(Paste)));
        assert_eq!(ch(false, "y", "C"), Some(Do::Command(Redo)));
        assert_eq!(ch(false, "Z", "CS"), Some(Do::Command(Redo)));
        assert_eq!(ch(false, "e", "C"), None);

        assert_eq!(on(true, ArrowRight, "A"), Some(Do::Move(WordRight, false)));
        assert_eq!(on(true, ArrowRight, "MS"), Some(Do::Move(LineEnd, true)));
        assert_eq!(on(true, ArrowUp, "M"), Some(Do::Move(Start, false)));
        assert_eq!(on(true, ArrowRight, "C"), None, "switches spaces");
        assert_eq!(on(true, Backspace, "M"), Some(Do::Delete(LineStart)));
        assert_eq!(on(true, Backspace, "A"), Some(Do::Delete(WordLeft)));
        assert_eq!(ch(true, "Z", "MS"), Some(Do::Command(Redo)));
        assert_eq!(ch(true, "e", "C"), Some(Do::Move(ParaEnd, false)));
        assert_eq!(ch(true, "c", "C"), None);
    }

    #[test]
    fn shortcuts_do_not_type_but_alt_characters_do() {
        let types = |mods: &str, mac: bool| typed(&press(Key::Character("x".into()), mods), mac).is_some();
        for mac in [false, true] {
            assert!(types("", mac) && types("S", mac));
            assert!(!types("C", mac) && !types("M", mac));
        }
        assert!(types("CA", false) && !types("A", false), "Control and Alt are AltGr");
        assert!(types("A", true) && !types("CA", true));
    }
}
