//! What text fields and text editors have in common: caret, selection, keyboard, mouse,
//! input methods, undo and drawing the text itself.

mod document;
mod handles;
mod history;
mod runs;

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use super::menu::ContextMenuState;
use crate::core::Clipboard;
use crate::el::stroke_ring;
use crate::words::tr;
use crate::{
    AccessCx, Action, Animated, Binding, BuildCx, Color, Corners, Cursor, Env, Event, EventCx, Glass, Icon, ImeEvent,
    Insets, Key, KeyEvent, LayoutDirection, Menu, Modifiers, NamedKey, OnChange, PaintCx, Point, PointerButton,
    PointerEvent, Rect, ScrollState, Shortcut, Spring, TextAlign, TextOptions, TextSpan, TextStyle, TextSystem,
    WheelEvent, icons, menu, menu_item, menu_separator, pt, rect, size,
};
use document::{Caret, Preedit, characters, diff};
pub(crate) use document::{Document, Look, range_rects, word_rects};
use handles::{Handles, Pull, Side, Spot};
use history::{Edit, History, Kind};
use runs::Run;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EditCommand {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}
impl EditCommand {
    pub const ALL: [EditCommand; 6] = {
        use EditCommand::*;
        [Undo, Redo, Cut, Copy, Paste, SelectAll]
    };
    /// One of the [built-in words](crate::BUILT_IN_WORDS).
    pub fn name(self) -> &'static str {
        ["Undo", "Redo", "Cut", "Copy", "Paste", "Select all"][self as usize]
    }
    pub fn icon(self) -> Icon {
        use icons::*;
        [UNDO_2, REDO_2, SCISSORS, COPY, CLIPBOARD_PASTE, TEXT_CURSOR][self as usize]
    }
    pub fn shortcut(self) -> Shortcut {
        let keys = ["cmd+z", "cmd+shift+z", "cmd+x", "cmd+c", "cmd+v", "cmd+a"][self as usize];
        Shortcut::parse(keys).expect("a valid shortcut")
    }
}
/// What can be done to the text that has the focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Edits([bool; 6]);
impl Edits {
    #[cfg(any(test, target_os = "macos"))]
    pub const ALL: Edits = Edits([true; 6]);
    pub fn new(can: impl Fn(EditCommand) -> bool) -> Self {
        Edits(EditCommand::ALL.map(can))
    }
    pub fn has(&self, c: EditCommand) -> bool {
        self.0[c as usize]
    }
    pub fn or(self, other: Edits) -> Self {
        Edits::new(|c| self.has(c) || other.has(c))
    }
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
    /// Text that is there to be read, without a caret and without a place in the order of
    /// the Tab key.
    pub display: bool,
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
    /// Lets the app know and change what is selected.
    pub selection: Option<Binding<S, Range<usize>>>,
    /// Marked parts of the text, in order.
    pub highlights: Vec<Range<usize>>,
}
impl<S: 'static> Editable<S> {
    pub fn new(b: crate::Binding<S, String>, multiline: bool) -> Self {
        Editable {
            value: b.value,
            set: b.set,
            multiline,
            read_only: false,
            secure: false,
            display: false,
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
            selection: None,
            highlights: Vec::new(),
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
            _ => env.theme.typography.body.clone().size(env.size.font_size()),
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
            n.add_action(accesskit::Action::ReplaceSelectedText);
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
        /// Connects what is selected, as a range of bytes in the text. If nothing is, the
        /// range is empty and lies where the caret is.
        ///
        /// When the app sets another range, that is selected and scrolled into view. It is
        /// visible even if the focus is elsewhere, such as in a field for searching.
        ///
        /// ```
        /// # use liquid_rust::*;
        /// # struct App { text: String, selected: std::ops::Range<usize> }
        /// # impl App {
        /// fn find(&mut self, word: &str) {
        ///     let from = self.selected.end.min(self.text.len());
        ///     if let Some(i) = self.text[from..].find(word) {
        ///         self.selected = from + i..from + i + word.len();
        ///     }
        /// }
        /// # }
        /// # fn view(app: &App) -> impl View<App> {
        /// text_editor(bind!(app.text)).selection(bind!(app.selected))
        /// # }
        /// ```
        pub fn selection(mut self, b: impl Into<Binding<S, std::ops::Range<usize>>>) -> Self {
            self.ed.selection = Some(b.into());
            self
        }
        /// Marks parts of the text, such as everything that a search has found. Ranges are in
        /// bytes.
        pub fn highlights(mut self, ranges: impl IntoIterator<Item = std::ops::Range<usize>>) -> Self {
            self.ed.highlights = ranges.into_iter().filter(|r| !r.is_empty()).collect();
            self.ed.highlights.sort_by_key(|r| r.start);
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
        /// Refuses text beyond this many characters. Without this, a text field takes
        /// 32,000, and a text editor any number.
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
    /// Like the start and end of the paragraph, but goes on to the next one from there.
    ParaUp,
    ParaDown,
    Up,
    Down,
    PageUp,
    PageDown,
    Start,
    End,
}
impl Motion {
    fn is_vertical(self) -> bool {
        matches!(self, Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown)
    }
}
const ALL: Do = Do::Command(EditCommand::SelectAll);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Command(EditCommand),
    /// Extends the selection if the flag is set.
    Move(Motion, bool),
    /// Deletes the selection, or up to where the motion leads.
    Delete(Motion),
    /// Cuts the rest of the paragraph without touching the clipboard.
    Kill,
    /// Inserts what was killed last.
    Yank,
    /// Swaps the characters around the caret.
    Transpose,
    /// Breaks the line behind the caret.
    OpenLine,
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
            NamedKey::Backspace if !mac && alt && !ctrl && !meta => Do::Command(if shift { Redo } else { Undo }),
            NamedKey::Backspace if mac && ctrl && !meta => Do::Delete(Left),
            // Goes from tab to tab.
            NamedKey::PageUp | NamedKey::PageDown if !mac && ctrl => return None,
            _ if foreign => return None,
            NamedKey::ArrowLeft if mac && meta => Do::Move(LineStart, shift),
            NamedKey::ArrowRight if mac && meta => Do::Move(LineEnd, shift),
            NamedKey::ArrowUp if mac && meta => Do::Move(Start, shift),
            NamedKey::ArrowDown if mac && meta => Do::Move(End, shift),
            NamedKey::ArrowLeft => Do::Move(if word { WordLeft } else { Left }, shift),
            NamedKey::ArrowRight => Do::Move(if word { WordRight } else { Right }, shift),
            NamedKey::ArrowUp => Do::Move(if word { ParaUp } else { Up }, shift),
            NamedKey::ArrowDown => Do::Move(if word { ParaDown } else { Down }, shift),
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
                "k" => Do::Kill,
                "y" => Do::Yank,
                "t" => Do::Transpose,
                "o" => Do::OpenLine,
                "v" => Do::Move(PageDown, shift),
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
/// A selection being made with the mouse or a handle.
#[derive(Clone, Debug)]
struct Drag {
    unit: Unit,
    /// What a finger moves.
    handle: Option<Side>,
    /// What the press selected, which stays selected whatever the direction.
    from: Range<usize>,
    /// Where the press was, if it was on the selection, which then moves instead.
    carries: Option<Point>,
    pointer: Point,
    last: f64,
}
/// The pointer has to move this far before it takes the selection along.
const PICK_UP: f32 = 4.0;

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
    handles: Rc<Handles>,
    /// The caret or selection was last placed with a finger, so it has handles.
    by_touch: bool,
    /// The first handle moves the caret, or the anchor if this is set. Changes while the
    /// second handle is held, so that a finger can take its end past the other one.
    swapped: bool,
    /// From the finger to the middle of the line it moves.
    grab: Point,
    /// When the handle of a lone caret goes away.
    handle_until: f64,
    /// Showing all of the text would move away from what was pressed.
    stay: bool,
    /// Nothing happened since something was killed, so that more can be added to it.
    killing: bool,
    /// What is being composed replaced a selection, which one undo has to bring back.
    composed_over: bool,
    /// The selection that the app knows about.
    told: Option<Range<usize>>,
    /// The app has selected something that has to be scrolled into view.
    lead: bool,
    /// The app has selected something since the last time the text got the focus.
    given: bool,
    /// Chosen from the menu, to be run once that has closed.
    chosen: Rc<Cell<Option<EditCommand>>>,
}

const BLINK: f64 = 0.53;
/// Stop blinking after this long, so that an abandoned window does not keep waking up.
const BLINK_FOR: f64 = 20.0;
const CARET_WIDTH: f32 = 2.0;
/// Characters that fit into a field without a limit of its own. A single line is laid out as
/// a whole, which would take too long for a book that was pasted by mistake.
const LONGEST_LINE: usize = 32_000;
/// How long a lone caret has a handle.
const HANDLE_FOR: f64 = 4.0;

/// Assistive technology gets to see a long text in part: blocks of this many paragraphs,
/// the one with the caret and its neighbours. That is several screens in both directions,
/// and the part does not change with every line the caret moves.
const BLOCK: usize = 128;
/// And no more than about this many runs, for paragraphs that are very long.
const MOST_RUNS: usize = 768;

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
        self.doc.set_look(Look { style, wrap: Some(w), align, direction, ..Default::default() });
        if y > 0.0 && before != (self.doc.para_y(i), self.doc.height()) {
            self.scroll.shift(self.doc.para_y(i) - before.0);
        }
    }
    /// Lays out on one line.
    pub fn one_line(&mut self, style: TextStyle, masked: bool) {
        self.doc.set_look(Look { style, masked, single_line: true, ..Default::default() });
    }
    /// Lays out in one piece, the way text that cannot be selected is.
    pub fn display(&mut self, style: TextStyle, spans: &[TextSpan], opts: TextOptions) {
        let TextOptions { max_width: wrap, align, max_lines, direction, balance, .. } = opts;
        let (spans, direction) = (spans.to_vec(), direction.unwrap_or_default());
        let look = Look { style, wrap, align, direction, spans, max_lines, balance, ..Look::verbatim() };
        self.doc.set_look(look);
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
        if let Some(d) = &mut self.drag {
            d.from = map(d.from.start)..map(d.from.end).max(map(d.from.start));
        }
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
    /// Selects what the app wants to be selected, if that is something new.
    pub fn adopt<S>(&mut self, o: &Editable<S>) {
        let Some(b) = o.selection.as_ref().filter(|b| self.told.as_ref() != Some(&b.value)) else { return };
        let r = &b.value;
        let [start, end] = [r.start, r.end.max(r.start)].map(|at| {
            let at = at.min(self.doc.end());
            (0..=at).rev().find(|i| self.doc.text().is_char_boundary(*i)).unwrap_or(0)
        });
        // The first time it may only be where the app starts.
        let news = self.told.is_some() || !r.is_empty();
        self.told = Some(r.clone());
        if (start..end) != self.selection() {
            self.history.close();
            self.place(start, Caret { at: end, upstream: end > start });
            self.goal_x = None;
        }
        (self.lead, self.given) = (news, news && !self.focused);
    }
    /// Tells the app what is selected now.
    fn report<S: 'static>(&mut self, cx: &mut EventCx<S>, o: &Editable<S>) {
        let sel = self.selection();
        if let Some(set) = o.selection.as_ref().and_then(|b| b.set.as_ref())
            && self.told.as_ref() != Some(&sel)
        {
            self.told = Some(sel.clone());
            cx.change(set, sel);
        }
    }
    fn place(&mut self, anchor: usize, caret: Caret) {
        (self.anchor, self.caret, self.killing) = (anchor, caret, false);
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
    /// Selects nothing, and leaves the caret where it is.
    fn deselect(&mut self) {
        self.place(self.caret.at, self.caret);
    }
    /// Forgets what was true of the text before the user changed it.
    fn changed(&mut self, now: f64) {
        self.goal_x = None;
        // A selection that is being made starts over from the caret.
        if let Some(d) = &mut self.drag {
            d.from = self.caret.at..self.caret.at;
        }
        self.touch(now);
    }
    /// Shows a steady caret and keeps it in view.
    fn touch(&mut self, now: f64) {
        (self.blink_from, self.follow) = (now, true);
    }

    fn target(&mut self, sys: &mut TextSystem, m: Motion) -> Caret {
        let (d, c) = (&mut self.doc, self.caret);
        let para = d.whole_para(c.at);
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
            Motion::ParaUp if c.at > para.start => Caret::new(para.start),
            Motion::ParaUp => {
                let above = d.before(sys, para.start).start;
                Caret::new(d.whole_para(above).start)
            }
            Motion::ParaDown if cfg!(windows) => Caret::new(d.after(sys, para.end).end),
            Motion::ParaDown if c.at < para.end => Caret { at: para.end, upstream: true },
            Motion::ParaDown => {
                let below = d.after(sys, para.end).end;
                Caret { at: d.whole_para(below).end, upstream: true }
            }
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
    /// On macOS, a selection counts as a whole: moving starts from the side it leads to, and
    /// extending it to an edge never makes it smaller.
    fn prepare(&mut self, sys: &mut TextSystem, m: Motion, extend: bool) {
        use Motion::*;
        let rtl = self.doc.is_rtl(sys, self.caret.at);
        let back = match m {
            Left | WordLeft | LineStart => !rtl,
            Right | WordRight | LineEnd => rtl,
            Up | PageUp | ParaUp | ParaStart | Start => true,
            Down | PageDown | ParaDown | ParaEnd | End => false,
        };
        let edge = matches!(m, LineStart | LineEnd | ParaUp | ParaDown | ParaStart | ParaEnd | Start | End);
        if edge || !extend {
            let (sel, goal) = (self.selection(), self.goal_x);
            let (anchor, caret) = if back { (sel.end, sel.start) } else { (sel.start, sel.end) };
            self.place(
                anchor,
                Caret { at: caret, upstream: if caret == self.caret.at { self.caret.upstream } else { !back } },
            );
            self.goal_x = goal;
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
        if cfg!(target_os = "macos") && !sel.is_empty() {
            self.prepare(sys, m, extend);
        }
        let to = self.target(sys, m);
        let goal = self.goal_x;
        self.move_to(to, extend, now);
        if m.is_vertical() {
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
        self.changed(now);
        true
    }
    /// Replaces the selection with text the user typed, pasted or dictated.
    fn insert<S: 'static>(&mut self, cx: &EventCx<S>, o: &Editable<S>, new: &str, kind: Kind) -> bool {
        let now = cx.now();
        let new = clean(new, o.multiline);
        let sel = self.selection();
        let mut new = new.as_str();
        if let Some(max) = o.max_length.or((!o.multiline).then_some(LONGEST_LINE)) {
            let used = self.doc.text().chars().count() - self.doc.text()[sel.clone()].chars().count();
            new = &new[..cut(&mut cx.text_system().borrow_mut(), new, max.saturating_sub(used))];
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
    /// Deletes up to the end of the paragraph, or the line break if that is all there is, and
    /// returns what that was.
    fn kill(&mut self, sys: &mut TextSystem, now: f64) -> String {
        let r = self.caret.at..self.target(sys, Motion::ParaEnd).at;
        let r = if self.selection().is_empty() { r } else { self.selection() };
        let r = if r.is_empty() { self.doc.after(sys, r.start) } else { r };
        let killed = self.doc.text()[r.clone()].to_owned();
        self.replace(r, "", Kind::Single, now);
        killed
    }
    /// Swaps the characters before and after the caret, or the last two of a paragraph.
    fn transpose(&mut self, sys: &mut TextSystem, now: f64) -> bool {
        let (at, para) = (self.caret.at, self.doc.whole_para(self.caret.at));
        if at == para.start || !self.selection().is_empty() {
            return false;
        }
        let b = if at < para.end { self.doc.after(sys, at) } else { self.doc.character_before(sys, at) };
        if b.start == para.start {
            return false;
        }
        let a = self.doc.character_before(sys, b.start);
        let text = self.doc.text();
        let new = format!("{}{}", &text[b.clone()], &text[a.clone()]);
        self.replace(a.start..b.end, &new, Kind::Single, now)
    }
    /// Indents or outdents all paragraphs the selection touches.
    fn shift_lines(&mut self, indent: &str, out: bool, now: f64) -> bool {
        let sel = self.selection();
        let range = self.doc.whole_para(sel.start).start..self.doc.whole_para(sel.end).end;
        let old = &self.doc.text()[range.clone()];
        let mut new = String::new();
        for line in old.split_inclusive('\n') {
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
        let (start, single, grown) = (range.start, !old.contains('\n'), new.len() as isize - range.len() as isize);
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

    /// Shows the menu and the handles, if there are any. Called while the owner is built.
    pub fn show_overlays<S: 'static>(&mut self, cx: &mut BuildCx<S>, o: &Editable<S>) {
        self.show_menu(cx, o);
        // Above the menu, so that they can be moved without closing it first.
        if self.by_touch {
            self.handles.show(cx);
        }
    }
    fn show_menu<S: 'static>(&mut self, cx: &mut BuildCx<S>, o: &Editable<S>) {
        if !self.menu.is_open() {
            return;
        }
        if let Some(m) = &o.menu {
            return self.menu.show(cx, m);
        }
        let item = |c: EditCommand| {
            let chosen = self.chosen.clone();
            let mut item = menu_item(tr(c.name())).icon(c.icon()).disabled(!self.can(c, o));
            item.shortcut = Some(c.shortcut());
            item.on_select(move |_: &mut S, _| chosen.set(Some(c)))
        };
        let mut items = Vec::new();
        if o.is_editable() {
            items.extend([item(EditCommand::Undo), item(EditCommand::Redo), menu_separator(), item(EditCommand::Cut)]);
        }
        items.push(item(EditCommand::Copy));
        if o.is_editable() {
            items.push(item(EditCommand::Paste));
        }
        items.extend([menu_separator(), item(EditCommand::SelectAll)]);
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
    /// Says what a menu can do while the text has the focus.
    fn tell_edits<S: 'static>(&self, cx: &mut PaintCx<S>, o: &Editable<S>) {
        if cx.core.focus == Some(cx.id()) && !cx.is_disabled() {
            cx.core.edits = Edits::new(|c| self.can(c, o));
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
                Some(t) => self.insert(cx, o, &t, Kind::Single),
                None => false,
            },
            EditCommand::SelectAll => {
                self.history.close();
                self.goal_x = None;
                self.place(0, Caret { at: self.doc.end(), upstream: true });
                self.blink_from = now;
                self.offer_primary(&cx.core.clipboard, o);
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
                    self.changed(now);
                }
                sel.is_some()
            }
        };
        self.finish(cx, o, changed);
    }
    /// Makes what is selected available to the middle mouse button.
    fn offer_primary<S>(&self, c: &Clipboard, o: &Editable<S>) {
        if Clipboard::PRIMARY && !o.secure && self.anchor != self.caret.at {
            c.set_primary(&self.doc.text()[self.selection()]);
        }
    }

    /// Reports a change to the app and makes sure that the result will be seen.
    fn finish<S: 'static>(&mut self, cx: &mut EventCx<S>, o: &Editable<S>, changed: bool) {
        cx.request_frame();
        if changed {
            self.hide_handles(cx);
        }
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
    /// Scrolls to something inside the text, in window coordinates.
    pub fn reveal(&mut self, r: Rect) -> bool {
        let to = r.translate(self.scroll.offset - self.view.origin());
        let seen = |y| self.view.contains(pt(self.view.x, y));
        // It is on its way to the caret already, and may be what asked for this.
        if self.follow || seen(r.y) && seen(r.bottom()) {
            return false;
        }
        self.scroll.reveal(rect(0.0, to.y, 0.0, to.h), 4.0);
        self.scroll.is_moving()
    }
    fn caret_rect(&mut self, sys: &mut TextSystem) -> Rect {
        self.doc.caret_rect(sys, self.caret)
    }

    // ---- events ----------------------------------------------------------------

    pub fn event<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event, o: &Editable<S>) {
        self.handle(cx, e, o);
        self.report(cx, o);
    }
    fn handle<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event, o: &Editable<S>) {
        if cx.is_disabled() {
            if *e != Event::FocusOut {
                return;
            }
            // Focus leaves all the same, but the text must not change any more.
            self.doc.set_preedit(None);
        }
        let now = cx.now();
        // Text is the same whichever way the interface runs, so all of this works in real
        // window coordinates and with the real arrow keys.
        let (given, turned) = (e, cx.node.mirror.map(|w| e.mirrored(w)));
        let e = turned.as_ref().unwrap_or(given);
        if let Event::PointerDown(p) = e
            && p.button == PointerButton::Secondary
        {
            self.secondary_press(cx, p, o);
        }
        let caret = self.caret_rect(&mut cx.text_system().borrow_mut()).translate(self.origin);
        let caret = cx.node.to_window(caret);
        if self.menu.event(cx, given, |_| caret) {
            if let Event::PointerDown(p) = e
                && p.touch
            {
                let around = self.selection_bounds(&mut cx.text_system().borrow_mut());
                self.menu.stay_clear_of(cx.node.to_window(around));
            }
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
            // A tap goes to what is around text that is only there to be read, such as the
            // row of a list, unless it is about a selection.
            Event::PointerDown(p) | Event::PointerUp(p)
                if o.display && p.touch && p.clicks < 2 && self.selection().is_empty() => {}
            Event::PointerDown(p) if p.button == PointerButton::Middle => self.middle_press(cx, p, o),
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
                    if o.display && !self.selection().is_empty() {
                        // It cannot scroll by itself.
                        self.reveal_caret(cx);
                    }
                }
            }
            Event::PointerUp(p) => {
                if p.touch && self.view.expand(12.0).contains(p.pos) {
                    self.press(cx, p, o);
                    self.touched(cx, o);
                }
                if let Some(d) = self.drag.take() {
                    if let Some(from) = d.carries {
                        self.put_down(cx, p, o, from);
                    }
                    self.offer_primary(&cx.core.clipboard, o);
                    if o.display && !p.touch && p.clicks < 2 && !p.mods.shift && self.selection().is_empty() {
                        cx.pass_click(p);
                    }
                }
            }
            Event::PointerCancel => self.drag = None,
            Event::KeyDown(k) => self.key(cx, k, o),
            Event::Ime(e) if o.is_editable() => {
                cx.stop();
                self.ime(cx, e, o);
            }
            // The menu borrows the focus. To the user and the app the text keeps it.
            Event::FocusIn if self.focused => {}
            Event::FocusOut if !self.focused => {}
            Event::FocusOut if self.menu.is_open() => cx.set_ime_area(None),
            Event::FocusIn => {
                self.focused = true;
                self.tab_free = false;
                self.touch(now);
                let pressed = std::mem::take(&mut self.pressed_focus);
                self.stay = pressed && o.display;
                let given = std::mem::take(&mut self.given);
                let back = cx.core.focus_back == Some(cx.id());
                if !pressed && !o.multiline && !given && !back {
                    self.place(0, Caret { at: self.doc.end(), upstream: true });
                }
                if let Some(f) = &o.on_focus {
                    cx.change(f, true);
                }
            }
            Event::FocusOut => {
                self.end_composing(cx, o);
                self.focused = false;
                self.drag = None;
                self.history.close();
                self.hide_handles(cx);
                if o.display {
                    self.deselect();
                }
                cx.set_ime_area(None);
                if let Some(f) = &o.on_focus {
                    cx.change(f, false);
                }
                cx.request_frame();
            }
            Event::SetValue(v) if o.is_editable() => {
                self.end_composing(cx, o);
                self.place(0, Caret::new(self.doc.end()));
                let changed = self.insert(cx, o, v, Kind::Single);
                self.finish(cx, o, changed);
            }
            Event::ReplaceSelection(v) if o.is_editable() => {
                self.end_composing(cx, o);
                let changed = self.insert(cx, o, v, Kind::Single);
                self.finish(cx, o, changed);
            }
            Event::SelectText(s) => {
                self.end_composing(cx, o);
                if let (Some(anchor), Some(caret)) = (self.place_of(cx, s.anchor), self.place_of(cx, s.focus)) {
                    self.history.close();
                    self.goal_x = None;
                    self.place(anchor.at, caret);
                    self.touch(now);
                    self.hide_handles(cx);
                    if o.display {
                        self.focus(cx);
                    }
                    self.finish(cx, o, false);
                }
            }
            Event::ScrollIntoView(_) if std::mem::take(&mut self.stay) => cx.stop(),
            _ => {}
        }
    }

    /// Inserts the primary selection where the middle button was pressed.
    fn middle_press<S: 'static>(&mut self, cx: &mut EventCx<S>, p: &PointerEvent, o: &Editable<S>) {
        if !o.is_editable() {
            return;
        }
        let Some(t) = cx.core.clipboard.primary() else { return };
        cx.stop();
        self.end_composing(cx, o);
        self.hide_handles(cx);
        let hit = self.doc.hit(&mut cx.text_system().borrow_mut(), p.pos - self.origin);
        self.move_to(hit, false, cx.now());
        self.focus(cx);
        let changed = self.insert(cx, o, &t, Kind::Single);
        self.finish(cx, o, changed);
    }

    // ---- fingers ---------------------------------------------------------------

    /// Shows handles after a finger placed the caret or selected something.
    fn touched<S: 'static>(&mut self, cx: &mut EventCx<S>, o: &Editable<S>) {
        let lone = self.selection().is_empty();
        if lone && (o.display || !o.is_editable() || self.doc.end() == 0) {
            return self.hide_handles(cx);
        }
        (self.by_touch, self.swapped) = (true, false);
        self.handle_until = cx.now() + HANDLE_FOR;
        cx.request_rebuild();
    }
    fn hide_handles<S: 'static>(&mut self, cx: &mut EventCx<S>) {
        if std::mem::take(&mut self.by_touch) {
            self.handles.hide();
            cx.request_rebuild();
        }
    }
    /// The part of the selection that can be seen, in window coordinates.
    fn selection_bounds(&mut self, sys: &mut TextSystem) -> Rect {
        let a = self.doc.caret_rect(sys, Caret::new(self.anchor));
        let r = a.union(&self.caret_rect(sys)).translate(self.origin);
        Rect::from_points(
            pt(r.x.clamp(self.view.x, self.view.right()), r.y.clamp(self.view.y, self.view.bottom())),
            pt(r.right().clamp(self.view.x, self.view.right()), r.bottom().clamp(self.view.y, self.view.bottom())),
        )
    }

    /// Follows a finger that holds a handle. Runs while painting, after which the handles
    /// are drawn in their new places.
    fn follow_finger<S: 'static>(&mut self, cx: &mut PaintCx<S>, sys: &mut TextSystem, o: &Editable<S>) {
        let Some(Pull { handle, from, to, ended }) = self.handles.pull.get() else { return };
        let now = cx.now();
        if self.drag.as_ref().is_none_or(|d| d.handle.is_none()) {
            let Some(spot) = self.handles.spots[handle].get() else { return self.handles.pull.set(None) };
            if spot.side != Side::Caret && (handle == 0) == self.swapped {
                // Moves the end that stayed put until now.
                self.swapped = !self.swapped;
                let (anchor, at) = (self.caret.at, self.anchor);
                self.place(anchor, Caret { at, upstream: at > anchor });
            }
            // The finger is beside the line it is about.
            self.grab = spot.line.center() - from;
            let (unit, from) = (Unit::Character, self.anchor..self.anchor);
            self.drag = Some(Drag {
                unit,
                handle: Some(spot.side),
                from,
                carries: None,
                pointer: spot.line.center(),
                last: now,
            });
            if self.menu.is_open() {
                self.menu.close();
                cx.request_rebuild();
            }
        }
        let to_line = to + self.grab;
        if let Some(d) = &mut self.drag
            && d.pointer.distance(to_line) > 0.01
        {
            d.pointer = to_line;
            self.drag_to(sys, now);
        }
        self.handle_until = now + HANDLE_FOR;
        if ended {
            (self.drag, self.follow) = (None, false);
            self.handles.pull.set(None);
            self.history.close();
            self.offer_primary(&cx.core.clipboard, o);
            // What the fingers selected is probably about to be copied. A tap on the handle
            // of the caret asks for the menu.
            if !self.selection().is_empty() || from.distance(to) < 4.0 {
                let at = self.selection_bounds(sys);
                self.menu.open_for_touch(cx, cx.node.to_window(at));
                cx.request_rebuild();
            }
        }
    }
    /// Tells the handles where they belong. Called while the text is clipped to what can
    /// be seen of it.
    fn place_handles<S: 'static>(&mut self, cx: &mut PaintCx<S>, sys: &mut TextSystem) {
        if !self.by_touch {
            return;
        }
        let now = cx.now();
        let sel = self.selection();
        let held = self.drag.as_ref().is_some_and(|d| d.handle.is_some());
        if sel.is_empty() && !held && !self.menu.is_open() {
            if now >= self.handle_until {
                self.by_touch = false;
                self.handles.hide();
                return cx.request_rebuild();
            }
            cx.wake_after(self.handle_until - now + 0.001);
        }
        let clip = cx.scene.clip_bounds().map_or(self.view, |c| c.intersect(&self.view.expand_xy(CARET_WIDTH, 0.0)));
        let mut spot = |c: Caret, side| {
            let line = self.doc.caret_rect(sys, c).translate(self.origin);
            let seen = clip.expand(1.0).contains(line.center());
            let rtl = self.doc.is_rtl(sys, c.at);
            seen.then_some(Spot { line, side, rtl })
        };
        let (caret, anchor) = if sel.is_empty() {
            (spot(self.caret, Side::Caret), None)
        } else {
            let start = spot(Caret::new(sel.start), Side::Start);
            let end = spot(Caret { at: sel.end, upstream: true }, Side::End);
            if self.caret.at == sel.start { (start, end) } else { (end, start) }
        };
        let (first, second) = if self.swapped && !sel.is_empty() { (anchor, caret) } else { (caret, anchor) };
        self.handles.spots[0].set(first);
        self.handles.spots[1].set(second);
    }

    /// Selects what the menu will be about.
    fn secondary_press<S: 'static>(&mut self, cx: &mut EventCx<S>, p: &PointerEvent, o: &Editable<S>) {
        self.end_composing(cx, o);
        let sys = cx.text_system();
        let sys = &mut *sys.borrow_mut();
        let at = p.pos - self.origin;
        let hit = self.doc.hit(sys, at);
        let sel = self.selection();
        if sel.is_empty() || !(sel.start..=sel.end).contains(&hit.at) {
            self.move_to(hit, false, cx.now());
            if cfg!(target_os = "macos") || p.touch {
                let w = self.doc.word_at(sys, at);
                self.place(w.start, Caret { at: w.end, upstream: true });
                self.offer_primary(&cx.core.clipboard, o);
            }
        }
        if p.touch {
            self.touched(cx, o);
        } else {
            self.hide_handles(cx);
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
        self.end_composing(cx, o);
        let now = cx.now();
        let sys = cx.text_system();
        let sys = &mut *sys.borrow_mut();
        let at = p.pos - self.origin;
        let unit = match p.clicks.max(1) % 3 {
            1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Paragraph,
        };
        if !p.touch {
            self.hide_handles(cx);
        }
        let from = self.unit_at(sys, unit, at);
        let below = o.multiline && at.y > self.doc.height();
        let may_carry = self.focused && o.is_editable() && !p.touch && !p.mods.shift && unit == Unit::Character;
        if may_carry && self.is_on_selection(sys, at) {
            let (from, carries) = (self.selection(), Some(p.pos));
            self.drag = Some(Drag { unit, handle: None, from, carries, pointer: p.pos, last: now });
        } else if p.mods.shift && unit == Unit::Character {
            // Goes on from where the selection started.
            let from = self.anchor..self.anchor;
            self.drag = Some(Drag { unit, handle: None, from, carries: None, pointer: p.pos, last: now });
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
            self.drag = Some(Drag { unit, handle: None, from, carries: None, pointer: p.pos, last: now });
        }
        self.focus(cx);
    }
    pub fn cursor(&self) -> Option<Cursor> {
        let carries = self.drag.as_ref().is_some_and(|d| d.carries.is_some_and(|p| p != d.pointer));
        Some(if carries { Cursor::Default } else { Cursor::Text })
    }
    fn is_on_selection(&mut self, sys: &mut TextSystem, p: Point) -> bool {
        let (sel, mut on) = (self.selection(), false);
        let i = self.doc.para_at_y(p.y);
        self.doc.selection_rects(sys, i, &sel, self.view.w, |r| on |= r.contains(p));
        on
    }
    /// Where the selection would go if it was let go of now.
    fn target_of_carried(&mut self, sys: &mut TextSystem) -> Option<Caret> {
        let d = self.drag.as_ref()?;
        let moved = (d.pointer - d.carries?).length() > PICK_UP;
        let (p, near) = (d.pointer - self.origin, self.view.expand(12.0).contains(d.pointer));
        (moved && near).then(|| self.doc.hit(sys, p))
    }
    /// Ends a press on the selection by moving or copying it to where the pointer is.
    fn put_down<S: 'static>(&mut self, cx: &mut EventCx<S>, p: &PointerEvent, o: &Editable<S>, from: Point) {
        let (now, sel) = (cx.now(), self.selection());
        let to = self.doc.hit(&mut cx.text_system().borrow_mut(), p.pos - self.origin);
        if (p.pos - from).length() <= PICK_UP {
            return self.move_to(to, false, now);
        }
        let copy = if cfg!(target_os = "macos") { p.mods.alt } else { p.mods.ctrl };
        let inside = (sel.start..=sel.end).contains(&to.at);
        if !self.view.expand(12.0).contains(p.pos) || !copy && inside {
            return;
        }
        self.history.close();
        let text = self.doc.text()[sel.clone()].to_owned();
        let (start, changed) = if copy {
            self.place(to.at, to);
            (to.at, self.insert(cx, o, &text, Kind::Single))
        } else {
            // One change, so that it is undone in one step.
            let (r, new) = if to.at < sel.start {
                (to.at..sel.end, format!("{text}{}", &self.doc.text()[to.at..sel.start]))
            } else {
                (sel.start..to.at, format!("{}{text}", &self.doc.text()[sel.end..to.at]))
            };
            let changed = self.replace(r.clone(), &new, Kind::Single, now);
            let end = if to.at < sel.start { to.at + text.len() } else { r.end };
            self.place(end, Caret { at: end, upstream: true });
            (end - text.len(), changed)
        };
        if changed {
            self.anchor = start;
        }
        self.finish(cx, o, changed);
    }
    fn unit_at(&mut self, sys: &mut TextSystem, unit: Unit, p: Point) -> Range<usize> {
        match unit {
            Unit::Character => {
                let at = self.doc.hit(sys, p).at;
                at..at
            }
            Unit::Word => self.doc.word_at(sys, p),
            Unit::Paragraph => self.doc.paragraph_at(sys, p),
        }
    }
    /// Extends the selection to the pointer, by whole words after a double click.
    fn drag_to(&mut self, sys: &mut TextSystem, now: f64) {
        let Some(d) = self.drag.clone().filter(|d| d.carries.is_none()) else { return };
        let p = d.pointer - self.origin;
        let to = self.unit_at(sys, d.unit, p);
        let (anchor, caret) = if to.start < d.from.start {
            (d.from.end, Caret::new(to.start))
        } else if d.unit == Unit::Character {
            (d.from.start, self.doc.hit(sys, p))
        } else {
            (d.from.start, Caret { at: to.end.max(d.from.end), upstream: true })
        };
        let anchor = match d.handle {
            Some(Side::Caret) => caret.at,
            // Without a selection the handles would be gone.
            Some(_) if anchor == caret.at => return,
            _ => anchor,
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
        self.composed_over = false;
        let KeyEvent { mods, .. } = *k;
        let bare = !mods.ctrl && !mods.alt && !mods.meta;
        let edit = o.is_editable();
        let mac = cfg!(target_os = "macos");
        if o.display {
            // Everything else, such as scrolling with the arrow keys, is not for text that
            // is only there to be read.
            let extends = |d: &Do| matches!(d, Do::Command(_) | Do::Move(_, true));
            if !binding(k, mac).is_some_and(|d| extends(&d) && self.anchor != self.caret.at || d == ALL) {
                return;
            }
        }
        if k.is(NamedKey::Enter) {
            if o.multiline && edit && bare {
                cx.stop();
                let line = self.doc.whole_para(self.selection().start);
                let line = &self.doc.text()[line.start..self.selection().start];
                let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
                let new = format!("\n{}", if o.indent.is_some() { &line[..lead] } else { "" });
                let changed = self.insert(cx, o, &new, Kind::Typing);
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
        if k.is(NamedKey::Escape) && self.drag.take_if(|d| d.carries.is_some()).is_some() {
            cx.request_frame();
            return cx.stop();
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
                    self.insert(cx, o, indent, Kind::Typing)
                };
                self.finish(cx, o, changed);
            }
            return;
        }
        if k.is(NamedKey::Shift) {
            // Only the start of Shift+Tab.
            return;
        }
        self.tab_free = false;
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
                if o.multiline || !m.is_vertical() {
                    cx.stop();
                } else {
                    cx.core.key_taken = matches!(m, Motion::Up | Motion::Down);
                }
                if extend {
                    self.offer_primary(&cx.core.clipboard, o);
                }
                self.hide_handles(cx);
                self.finish(cx, o, false);
            }
            Some(Do::Delete(m)) if edit => {
                cx.stop();
                let changed = self.delete(&mut cx.text_system().borrow_mut(), m, now);
                self.finish(cx, o, changed);
            }
            Some(Do::Kill) if edit => {
                cx.stop();
                let more = self.killing;
                let killed = self.kill(&mut cx.text_system().borrow_mut(), now);
                let changed = !killed.is_empty();
                if changed && !o.secure {
                    if !more {
                        cx.core.killed.clear();
                    }
                    cx.core.killed.push_str(&killed);
                }
                self.finish(cx, o, changed);
                self.killing = more || changed;
            }
            Some(Do::Yank) if edit => {
                cx.stop();
                let killed = cx.core.killed.clone();
                let changed = !killed.is_empty() && self.insert(cx, o, &killed, Kind::Single);
                self.finish(cx, o, changed);
            }
            Some(Do::Transpose) if edit => {
                cx.stop();
                let changed = !o.secure && self.transpose(&mut cx.text_system().borrow_mut(), now);
                self.finish(cx, o, changed);
            }
            Some(Do::OpenLine) if edit && o.multiline => {
                cx.stop();
                let changed = self.insert(cx, o, "\n", Kind::Single);
                let at = self.caret.at - changed as usize;
                self.place(at, Caret::new(at));
                self.finish(cx, o, changed);
            }
            Some(_) => {}
            None => {
                if let Some(t) = typed(k, mac).filter(|_| edit) {
                    cx.stop();
                    let changed = self.insert(cx, o, t, Kind::Typing);
                    self.finish(cx, o, changed);
                }
            }
        }
    }

    /// Keeps text that was being composed, before something else happens.
    fn end_composing<S: 'static>(&mut self, cx: &mut EventCx<S>, o: &Editable<S>) {
        let Some(p) = self.doc.preedit().cloned() else { return };
        self.doc.set_preedit(None);
        // The input method must not go on with it elsewhere.
        cx.core.ime_restart = true;
        let changed = self.insert_composed(cx, o, &p.text, Kind::Single);
        self.finish(cx, o, changed);
    }
    fn insert_composed<S: 'static>(&mut self, cx: &EventCx<S>, o: &Editable<S>, new: &str, kind: Kind) -> bool {
        let changed = self.insert(cx, o, new, kind);
        if std::mem::take(&mut self.composed_over) && changed {
            self.history.join();
        }
        changed
    }
    fn ime<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &ImeEvent, o: &Editable<S>) {
        let now = cx.now();
        let changed = match e {
            // A secret must not be spelled out while it is composed.
            ImeEvent::Preedit(..) if o.secure => false,
            ImeEvent::Preedit(t, active) if !t.is_empty() => {
                let sel = self.selection();
                let changed = !sel.is_empty() && self.replace(sel, "", Kind::Single, now);
                if self.doc.preedit().is_none() {
                    self.composed_over = changed;
                }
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
                self.insert_composed(cx, o, t, Kind::Typing)
            }
        };
        cx.request_layout();
        self.finish(cx, o, changed);
    }

    // ---- drawing ---------------------------------------------------------------

    /// Draws the text into `view`, scrolled so that the caret is visible. `inset` is
    /// space around the text that scrolls with it.
    pub fn paint<S: 'static>(&mut self, cx: &mut PaintCx<S>, o: &Editable<S>, view: Rect, inset: Insets) {
        self.tell_edits(cx, o);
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
        self.follow_finger(cx, sys, o);
        self.autoscroll(cx, sys, view, o.multiline);
        let shift = if o.multiline { inset.left } else { self.scroll_line(sys, view, o.align, rtl) };
        if !o.multiline && self.scroll.tick(now) {
            cx.request_frame();
        }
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
                max_width: Some(wrap.unwrap_or(view.w)),
                max_lines: (!o.multiline).then_some(1),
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
            let c = env.foreground.map_or(env.theme.colors.secondary_label, |c| c.fade(0.7));
            cx.scene.text(&l, pt(x, origin.y), c);
        }

        let width = (view.w - inset.horizontal()).max(0.0);
        self.paint_highlights(cx, sys, visible.clone(), &o.highlights);
        self.paint_selection(cx, sys, visible.clone(), width, o.selection.is_some());
        self.doc.preedit_rects(sys, |r| cx.scene.fill(r.translate(origin), 3.0, env.tint_bar().alpha(0.18)));
        for i in visible.clone() {
            let mut l = self.doc.layout(sys, i);
            if !o.multiline && !self.focused && !o.secure && l.size().w > view.w && !l.parley().is_rtl() {
                let opts = TextOptions { max_width: Some(view.w), max_lines: Some(1), ..Default::default() };
                l = sys.layout(self.doc.text(), &o.font(&env, k), opts);
            }
            cx.scene.text(&l, pt(origin.x, snap(origin.y + self.doc.para_y(i))), env.label());
        }
        self.doc.trim(visible);
        if self.focused && !cx.is_disabled() {
            self.paint_caret(cx, sys, o, now);
        } else if self.focused {
            // Focus stays here in case the text becomes available again.
            self.doc.set_preedit(None);
            cx.set_ime_area(None);
        }
        self.place_handles(cx, sys);
        cx.scene.pop_clip();
        cx.scene.set_mirror(mirror);
    }

    /// Draws text that is only there to be read, at the place of its element.
    pub fn paint_display<S: 'static>(&mut self, cx: &mut PaintCx<S>, o: &Editable<S>, color: Color) {
        self.tell_edits(cx, o);
        let sys = cx.text_system();
        let sys = &mut *sys.borrow_mut();
        let l = self.doc.layout(sys, 0);
        // Where any other text would be, in real window coordinates.
        let r = cx.node.window_rect();
        let origin = cx.node.to_window(Rect::from_origin_size(cx.bounds().origin(), l.size())).origin();
        let mirror = cx.scene.set_mirror(None);
        (self.view, self.origin, self.follow) = (r, origin, false);
        self.follow_finger(cx, sys, o);
        self.paint_highlights(cx, sys, 0..1, &o.highlights);
        self.paint_selection(cx, sys, 0..1, r.right() - origin.x, false);
        // Just as text that cannot be selected does it, to the last bit.
        cx.scene.set_mirror(mirror);
        cx.scene.text(&l, cx.bounds().origin(), color);
        cx.scene.set_mirror(None);
        self.place_handles(cx, sys);
        cx.scene.set_mirror(mirror);
    }

    fn paint_highlights<S: 'static>(
        &mut self,
        cx: &mut PaintCx<S>,
        sys: &mut TextSystem,
        visible: Range<usize>,
        all: &[Range<usize>],
    ) {
        let c = cx.theme().highlight();
        for i in visible {
            let para = self.doc.para_range(i);
            let from = all.partition_point(|r| r.end <= para.start);
            for r in all[from..].iter().take_while(|r| r.start < para.end) {
                let origin = self.origin;
                self.doc.match_rects(sys, i, r, |r| cx.scene.fill(r.translate(origin), 3.0, c));
            }
        }
    }
    fn paint_selection<S: 'static>(
        &mut self,
        cx: &mut PaintCx<S>,
        sys: &mut TextSystem,
        visible: Range<usize>,
        width: f32,
        always: bool,
    ) {
        let sel = self.selection();
        if !self.focused && !always || sel.is_empty() {
            return;
        }
        let k = cx.scale_factor();
        let snap = |v: f32| (v * k).round() / k;
        let (env, origin) = (cx.env().clone(), self.origin);
        let mut rects: Vec<Rect> = Vec::new();
        for i in visible {
            self.doc.selection_rects(sys, i, &sel, width, |r| {
                let r = r.translate(origin);
                let (top, bottom) = (snap(r.y), snap(r.bottom()));
                rects.push(rect(r.x, top, r.w, bottom - top));
            });
        }
        let c = if cx.is_window_active() && self.focused {
            env.tint_bar().alpha(if env.theme.is_dark() { 0.42 } else { 0.24 })
        } else {
            env.theme.colors.fill
        };
        for (i, r) in rects.iter().enumerate() {
            let near = &rects[i.saturating_sub(4)..(i + 5).min(rects.len())];
            cx.scene.fill(*r, joined_corners(*r, near, 4.0), c);
        }
    }

    fn paint_caret<S: 'static>(&mut self, cx: &mut PaintCx<S>, sys: &mut TextSystem, o: &Editable<S>, now: f64) {
        let r = self.caret_rect(sys);
        let input = o.is_editable() && !o.secure && cx.is_window_active();
        let at = self.doc.active_rect(sys).unwrap_or(rect(r.x, r.y, CARET_WIDTH, r.h));
        let area = cx.node.to_window(at.translate(self.origin));
        cx.set_ime_area(input.then_some(area));
        if let Some(c) = self.target_of_carried(sys) {
            let r = self.doc.caret_rect(sys, c).translate(self.origin);
            return cx.scene.fill(
                rect(r.x - CARET_WIDTH / 2.0, r.y, CARET_WIDTH, r.h),
                Corners::CAPSULE,
                cx.env().tint_bar(),
            );
        }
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
        let c = cx.env().tint_bar();
        cx.scene.fill(rect(x, p.y + (r.h - h) / 2.0, CARET_WIDTH, h), Corners::CAPSULE, c);
    }

    /// Places a single line and returns how far it is moved by its alignment.
    fn scroll_line(&mut self, sys: &mut TextSystem, view: Rect, align: TextAlign, rtl_interface: bool) -> f32 {
        let l = self.doc.layout(sys, 0);
        let (w, rtl) = (l.parley().full_width(), l.parley().is_rtl());
        let free = view.w - w;
        self.scroll.set_sizes(view.size(), size(w + CARET_WIDTH, view.h));
        if !self.focused && !self.lead {
            // Shows the beginning again once editing is over.
            let x = if rtl { self.scroll.max_offset().x } else { 0.0 };
            self.scroll.jump_to(pt(x, 0.0));
        } else if std::mem::take(&mut self.follow) | std::mem::take(&mut self.lead) {
            let x = self.caret_rect(sys).x;
            let off = self.scroll.offset.x;
            // Leaves some of the text beyond the caret visible.
            let margin = (view.w * 0.2).min(24.0);
            let to = off.min(x - margin).max(x + margin - view.w);
            self.scroll.jump_to(pt(to, 0.0));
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
        if self.focused && self.follow || self.lead {
            let r = self.caret_rect(sys).translate(pt(0.0, inset.top));
            self.scroll.set_sizes(view.size(), content(&self.doc));
            let y = r.y - self.scroll.offset.y;
            if self.lead && (self.scroll.is_moving() || y < 0.0 || y + r.h > view.h) {
                // What the app leads to comes with some of what is around it.
                self.scroll.scroll_to(pt(0.0, r.y - view.h * 0.35));
            } else {
                self.scroll.reveal(rect(0.0, r.y, 0.0, r.h), inset.top.max(4.0));
            }
            // Paragraphs on the way may turn out larger than estimated, so keep
            // checking until the caret has been reached. Fingers go where they want.
            let moving = self.scroll.is_moving() && !self.scroll.is_held();
            (self.follow, self.lead) = (moving, moving && self.lead);
            if moving {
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
        self.scroll.jump_to(to);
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

// ---- accessibility -------------------------------------------------------------

/// Runs of one paragraph, and which of them are told about.
type Part = (usize, Rc<[Run]>, Range<usize>);

impl EditState {
    /// Describes the text, the caret and the selection. The value of the node is the text
    /// that the runs contain, because some systems count characters in one and look them
    /// up in the other.
    pub fn access<S>(&self, cx: &AccessCx, o: &Editable<S>, n: &mut accesskit::Node) {
        let sys = cx.core.text.clone();
        let parts = self.parts(&mut sys.borrow_mut(), o);
        let k = cx.scale_factor();
        let id = |i: usize, run: usize| cx.child_id((self.doc.serial(i), run));
        let mut value = String::new();
        for (i, runs, shown) in &parts {
            let at = self.origin + pt(0.0, self.doc.para_y(*i));
            for (j, run) in runs[shown.clone()].iter().enumerate().map(|(j, r)| (shown.start + j, r)) {
                let mut r = accesskit::Node::new(accesskit::Role::TextRun);
                value.push_str(&run.text);
                r.set_value(run.text.clone());
                r.set_character_lengths(run.lengths.clone());
                r.set_word_starts(run.words.clone());
                let scaled = |v: &[f32]| v.iter().map(|v| v * k).collect::<Vec<_>>();
                r.set_character_positions(scaled(&run.places));
                r.set_character_widths(scaled(&run.widths));
                r.set_text_direction(match run.rtl {
                    true => accesskit::TextDirection::RightToLeft,
                    false => accesskit::TextDirection::LeftToRight,
                });
                r.set_bounds(crate::ui::access_rect(cx.node.to_window(run.rect.translate(at)), k));
                if run.joined && j > shown.start {
                    r.set_previous_on_line(id(*i, j - 1));
                }
                if j + 1 < shown.end && runs[j + 1].joined {
                    r.set_next_on_line(id(*i, j + 1));
                }
                cx.child((self.doc.serial(*i), j), r);
            }
        }
        n.set_value(value);
        n.add_action(accesskit::Action::SetTextSelection);
        if o.display && !self.focused {
            return;
        }
        let position = |c: Caret| {
            let (i, run, character_index) = self.run_of(&parts, c)?;
            Some(accesskit::TextPosition { node: id(i, run), character_index })
        };
        let anchor = Caret { at: self.anchor, upstream: self.anchor > self.caret.at };
        let anchor = if self.anchor == self.caret.at { self.caret } else { anchor };
        if let (Some(anchor), Some(focus)) = (position(anchor), position(self.caret)) {
            n.set_text_selection(accesskit::TextSelection { anchor, focus });
        }
    }

    /// The part of the text that assistive technology is told about, which is all of it
    /// unless it is long. Screen readers follow the caret, so that is where the part is.
    fn parts<S>(&self, sys: &mut TextSystem, o: &Editable<S>) -> Vec<Part> {
        let d = &self.doc;
        let middle = if self.focused { d.para_at(self.caret.at) } else { d.para_at_y(self.scroll.offset.y) };
        let first = (middle / BLOCK).saturating_sub(1) * BLOCK;
        let end = ((middle / BLOCK + 2) * BLOCK).min(d.para_count());
        let own = d.runs(sys, middle, o.secure);
        let mut shown = 0..own.len();
        if own.len() > MOST_RUNS {
            let k = if self.focused { d.to_layout(middle, self.caret.at) } else { 0 };
            let at = own.partition_point(|r| r.stops.last().is_some_and(|e| *e < k));
            // Moves in steps, too.
            let from = (at / BLOCK).saturating_sub(1) * BLOCK;
            shown = from..(from + MOST_RUNS).min(own.len());
        }
        let mut count = shown.len();
        let mut parts = std::collections::VecDeque::from([(middle, own, shown)]);
        let (mut lo, mut hi) = (middle, middle + 1);
        'around: while lo > first || hi < end {
            for i in [(hi < end).then_some(hi), (lo > first).then(|| lo - 1)].into_iter().flatten() {
                let runs = d.runs(sys, i, o.secure);
                let all = 0..runs.len();
                count += all.len();
                if count > MOST_RUNS {
                    break 'around;
                }
                if i >= hi {
                    parts.push_back((i, runs, all));
                    hi += 1;
                } else {
                    parts.push_front((i, runs, all));
                    lo -= 1;
                }
            }
        }
        parts.into()
    }

    /// Paragraph, run and character of a place in the text. Places outside of `parts` are
    /// moved to the nearest end, unless nobody is using the text.
    fn run_of(&self, parts: &[Part], c: Caret) -> Option<(usize, usize, usize)> {
        let i = self.doc.para_of(c);
        let k = self.doc.to_layout(i, c.at);
        let (first, last) = (parts.first()?, parts.last()?);
        let end = |r: &Run| r.stops.last().copied().unwrap_or(0);
        let before = i < first.0 || i == first.0 && first.1[first.2.start].stops[0] > k;
        let after = i > last.0 || i == last.0 && end(&last.1[last.2.end - 1]) < k;
        if (before || after) && !self.focused {
            return None;
        }
        if before {
            return Some((first.0, first.2.start, 0));
        }
        if after {
            let run = last.2.end - 1;
            return Some((last.0, run, last.1[run].lengths.len()));
        }
        let (_, runs, shown) = parts.iter().find(|p| p.0 == i)?;
        let has = |j: &usize| runs[*j].stops[0] <= k && k <= end(&runs[*j]);
        let run = if c.upstream { shown.clone().find(has) } else { shown.clone().rev().find(has) }?;
        let stops = &runs[run].stops;
        Some((i, run, stops.partition_point(|s| *s < k).min(stops.len() - 1)))
    }

    /// The place in the text that assistive technology means.
    fn place_of<S: 'static>(&self, cx: &EventCx<S>, p: accesskit::TextPosition) -> Option<Caret> {
        let id = |serial: u64, run: usize| accesskit::NodeId(cx.id().child((serial, run)).0 as _);
        let (i, runs, run) = self.doc.find_run(|serial, run| id(serial, run) == p.node)?;
        let r = &runs[run];
        let k = p.character_index.min(r.lengths.len());
        let upstream = k == r.lengths.len() && k > 0 && !r.broken;
        Some(Caret { at: self.doc.position_in_text(i, r.stops[k]), upstream })
    }
}

/// How much of a text fits into so many characters without taking apart what looks like a
/// single one, such as a flag.
fn cut(sys: &mut TextSystem, t: &str, max: usize) -> usize {
    let Some((end, _)) = t.char_indices().nth(max) else { return t.len() };
    // Only what is near the end matters.
    let nearby = |mut i: std::str::CharIndices, n| i.nth(n).map(|(i, _)| i);
    let from = t[..end].char_indices().nth_back(63).map_or(0, |(i, _)| i);
    let to = nearby(t[end..].char_indices(), 64).map_or(t.len(), |i| end + i);
    let stops = characters(sys, &t[from..to]);
    from + stops[stops.partition_point(|s| from + s <= end) - 1]
}

/// Prepares text from outside for insertion.
fn clean(t: &str, multiline: bool) -> String {
    if multiline {
        // Long documents are pasted often, and nearly all of them are fine. The control characters
        // from U+0080 on begin with 0xc2.
        let odd = |b: u8| b < b' ' && !matches!(b, b'\n' | b'\t') || matches!(b, 0x7f | 0xc2);
        if !t.bytes().any(odd) {
            return t.to_owned();
        }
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
    let ring = env.ring();
    let red = if env.on_own_tint().is_some() { env.ink(k.red) } else { k.red };
    let ring = ring.mix(red, error);
    match surface {
        TextFieldStyle::Plain => return,
        TextFieldStyle::Glass if !env.on_glass => {
            cx.scene.glass(Glass::new(r, radius, env.theme.glass));
        }
        _ => {
            cx.scene.fill(r, radius, k.tertiary_fill.mix(k.secondary_fill, hover * (1.0 - focus)));
            // What is typed can be read on it, unless its ink was meant for a colour behind.
            if !env.theme.is_dark() && env.label_on(k.surface) == env.label() {
                cx.scene.fill(r, radius, k.surface.fade(focus * 0.85));
            }
            if env.theme.increase_contrast {
                cx.scene.stroke(r, radius, 1.0, k.tertiary_label);
            }
        }
    }
    cx.scene.stroke(r, radius, 1.5, red.fade(error * (1.0 - focus) * 0.9));
    // The ring closes in on the field as it appears.
    let gap = 3.0 + 3.0 * (1.0 - focus);
    stroke_ring(cx.scene, &env.theme, r.expand(gap), radius + gap, 3.0, ring.fade(focus));
}

/// The size of the surface around text: line height plus the padding of the control size.
pub(crate) fn control_height(env: &Env, line: f32) -> f32 {
    env.size.height().max((line + 6.0).ceil())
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
        assert_eq!(on(false, Backspace, "AS"), Some(Do::Command(Redo)));
        assert_eq!(on(false, NamedKey::PageDown, "C"), None, "goes to the next tab");

        assert_eq!(on(true, ArrowRight, "A"), Some(Do::Move(WordRight, false)));
        assert_eq!(on(true, ArrowRight, "MS"), Some(Do::Move(LineEnd, true)));
        assert_eq!(on(true, ArrowUp, "M"), Some(Do::Move(Start, false)));
        assert_eq!(on(true, ArrowRight, "C"), None, "switches spaces");
        assert_eq!(on(true, Backspace, "M"), Some(Do::Delete(LineStart)));
        assert_eq!(on(true, Backspace, "A"), Some(Do::Delete(WordLeft)));
        assert_eq!(ch(true, "Z", "MS"), Some(Do::Command(Redo)));
        assert_eq!(ch(true, "e", "C"), Some(Do::Move(ParaEnd, false)));
        assert_eq!(on(true, Backspace, "C"), Some(Do::Delete(Left)));
        assert_eq!((ch(true, "k", "C"), ch(true, "y", "C")), (Some(Do::Kill), Some(Do::Yank)));
        assert_eq!(ch(true, "c", "C"), None);
    }

    fn state(text: &str, anchor: usize, caret: usize) -> (EditState, TextSystem) {
        let (mut st, mut sys) = (EditState::default(), TextSystem::new());
        st.wrap_at(500.0, TextStyle::new(14.0, 400.0), TextAlign::Start, LayoutDirection::LeftToRight);
        st.replace(0..0, text, Kind::Single, 0.0);
        st.place(anchor, Caret::new(caret));
        st.doc.layout(&mut sys, 0);
        (st, sys)
    }

    #[test]
    fn paragraphs_are_passed_one_by_one() {
        let (mut st, mut sys) = state("one\ntwo\n\nfour", 10, 10);
        let mut stops = |m, n| {
            let mut to = || {
                st.go(&mut sys, m, false, 0.0);
                st.caret.at
            };
            (0..n).map(|_| to()).collect::<Vec<_>>()
        };
        assert_eq!(stops(Motion::ParaUp, 5), [9, 8, 4, 0, 0]);
        let down = if cfg!(windows) { [4, 8, 9, 13, 13] } else { [3, 7, 8, 13, 13] };
        assert_eq!(stops(Motion::ParaDown, 5), down);
    }

    #[test]
    fn selections_on_macos_only_grow_towards_edges() {
        let after = |anchor, caret, m, extend| {
            let (mut st, mut sys) = state("one two\nthree four\nfive", anchor, caret);
            st.prepare(&mut sys, m, extend);
            let to = st.target(&mut sys, m);
            st.move_to(to, extend, 0.0);
            (st.anchor, st.caret.at)
        };
        // From the middle of a line to its start, and then to its end.
        assert_eq!(after(12, 8, Motion::LineEnd, true), (8, 18));
        assert_eq!(after(12, 15, Motion::LineStart, true), (15, 8));
        assert_eq!(after(8, 12, Motion::Start, true), (12, 0));
        // The caret goes back and forth as everywhere else.
        assert_eq!(after(8, 13, Motion::WordLeft, true), (8, 8));
        // Without extending, motion starts from the side it goes to.
        assert_eq!(after(4, 10, Motion::LineStart, false), (0, 0));
        assert_eq!(after(10, 4, Motion::LineEnd, false), (18, 18));
        assert_eq!(after(0, 10, Motion::Up, false), (0, 0));
        assert!(after(10, 2, Motion::Down, false).1 > 18);
    }

    #[test]
    fn killing_and_transposing() {
        let (mut st, mut sys) = state("one two\nthree", 3, 3);
        assert_eq!(st.kill(&mut sys, 0.0), " two");
        assert_eq!(st.kill(&mut sys, 0.0), "\n");
        assert_eq!(st.text(), "onethree");
        assert!(st.transpose(&mut sys, 0.0));
        assert_eq!((st.text(), st.caret.at), ("ontehree", 4));
        let (mut st, mut sys) = state("a👨\u{200d}👩e\u{301}\nb", 15, 15);
        assert!(st.transpose(&mut sys, 0.0));
        assert_eq!(st.text(), "ae\u{301}👨\u{200d}👩\nb");
        for (text, at) in [("ab", 0), ("a", 1), ("a\nb", 2), ("", 0)] {
            let (mut st, mut sys) = state(text, at, at);
            assert!(!st.transpose(&mut sys, 0.0), "{text:?}");
        }
    }

    #[test]
    fn limits_do_not_cut_characters_apart() {
        let sys = &mut TextSystem::new();
        assert_eq!(cut(sys, "abc", 5), 3);
        assert_eq!(cut(sys, "abc", 2), 2);
        assert_eq!(cut(sys, "e\u{301}x", 1), 0);
        assert_eq!(cut(sys, "e\u{301}x", 2), 3);
        let family = "👨\u{200d}👩\u{200d}👧";
        assert_eq!(cut(sys, &format!("a{family}"), 4), 1);
        assert_eq!(cut(sys, &format!("a{family}b"), 6), 1 + family.len());
        assert_eq!(cut(sys, &"ab".repeat(1000), 999), 999);
        assert_eq!(cut(sys, "ab", 0), 0);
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
    #[test]
    fn no_control_character_can_be_pasted() {
        for c in (0..0x300).filter_map(char::from_u32) {
            let kept = clean(&format!("a{c}b"), true);
            let stays = !c.is_control() || matches!(c, '\n' | '\t' | '\r');
            let c = if c == '\r' { '\n' } else { c };
            assert_eq!(kept, if stays { format!("a{c}b") } else { "ab".into() }, "{c:?}");
        }
    }
}
