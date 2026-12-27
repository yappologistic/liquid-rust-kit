//! Lists: long ones that only create the rows on screen, and grouped cards for
//! settings and forms.

use std::any::Any;
use std::cell::Cell;
use std::fmt;
use std::hash::Hash;
use std::ops::Range;
use std::rc::Rc;

use super::menu::{ContextMenu, menu, menu_item};
use super::navigation::Lead;
use super::scroll::{Refresh, Trace, catch_up, rubber, unrubber};
use crate::el::{FAINT, Keep};
use crate::fold::{fold, letters};
use crate::{
    AccessCx, Action, Animated, BuildCx, Color, Constraints, Corners, Cx, El, Env, Event, EventCx, Icon, Id, Insets,
    KeyEvent, LayoutCx, Modifiers, NamedKey, OnChange, PaintCx, Point, PointerButton, PointerEvent, Rect, ScrollState,
    ScrollStep, Size, Spring, TextOptions, View, WheelEvent, WheelPhase, Widget, key_of, pt, rect, size,
};

mod cells;
mod heights;
mod rows;
mod selection;

pub use cells::lazy_grid;
use cells::{Band, Cells, Way};
use heights::Heights;
pub use rows::*;
pub use selection::*;

/// More rows than this are never created at once, however small they are.
const MAX_ROWS: usize = 2000;
/// Height of the part of very long content that [`ScrollState`] describes at a time.
const PART: f64 = 100_000.0;
/// Space between a row's highlight and the edge of the row.
const MARGIN: f32 = 6.0;
const RADIUS: f32 = 8.0;
/// Space around a selected cell in which its colour can be seen, if there is that much.
const FRAME: f32 = 3.0;

/// A scrolling list that only creates the rows on screen, so that it works just as well
/// with a million rows as with ten. Create one with [`lazy_list`], or with [`lazy_grid`] for
/// several cells in a row.
#[must_use]
pub struct LazyList<S: 'static> {
    pub(crate) count: usize,
    /// Runs before the first layout after a rebuild, for lists whose rows depend on
    /// more than a count.
    pub(crate) prepare: Option<Prepare<S>>,
    pub(crate) row: PerRow<S, RowSpec<S>>,
    pub(crate) key: Option<PerRow<S, u64>>,
    pub(crate) picker: Option<Picker<S>>,
    pub(crate) on_activate: Option<OnChange<S, usize>>,
    pub(crate) on_key: Option<KeyHook<S>>,
    /// The words that typing looks for.
    pub(crate) words: Option<PerRow<S, String>>,
    pub(crate) wide: Option<Wide>,
    /// Puts several next to each other.
    cells: Option<Cells>,
    /// Height at the top that a header covers. On glass, where the header cannot be
    /// another layer of glass, rows end below it.
    pub(crate) header: f32,
    pub(crate) role: accesskit::Role,
    pub(crate) label: String,
    pub(crate) zebra: bool,
    pub(crate) inset: Insets,
    separators: bool,
    fades: (f32, f32),
    indicators: bool,
    estimate: Option<f32>,
    on_reorder: Option<OnChange<S, Reorder>>,
    on_delete: Option<Action<S>>,
    on_end: Option<Action<S>>,
    on_start: Option<Action<S>>,
    from_end: bool,
    pub(crate) refresh: Option<Refresh<S>>,
    /// The title of the section that a row belongs to.
    section: Option<PerRow<S, String>>,
    swipe: Option<PerRow<S, Vec<SwipeAction<S>>>>,
    handle: Option<ListHandle>,
    /// What a page shows above the rows.
    pub(crate) lead: Option<Lead>,
}
pub(crate) type Prepare<S> = Box<dyn Fn(&S) -> usize>;
/// Computes something for the row at an index.
pub(crate) type PerRow<S, T> = Box<dyn Fn(&S, usize) -> T>;

/// Which rows are selected, and how that changes.
pub(crate) struct Picker<S: 'static> {
    chosen: Chosen<S>,
    multiple: bool,
    set: Option<OnChange<S, Pick>>,
}
enum Chosen<S> {
    Rows(Selection),
    /// Known by keys, so only asked for rows that matter.
    Keys {
        contains: PerRow<S, bool>,
        count: usize,
    },
}
/// What the user does to the selection.
enum Pick {
    Rows(Selection),
    /// Selects these as well.
    Add(Range<usize>),
    Toggle(usize),
}
impl<S: 'static> Picker<S> {
    fn by_index<T: ListSelection>(b: crate::Binding<S, T>) -> Self {
        let now = b.value.to_selection();
        let set = b.set.map(|set| -> OnChange<S, Pick> {
            let now = now.clone();
            Rc::new(move |app, pick, cx| {
                let rows = match pick {
                    Pick::Rows(rows) => rows,
                    Pick::Add(more) => {
                        let mut rows = now.clone();
                        rows.insert_range(more);
                        rows
                    }
                    Pick::Toggle(i) => {
                        let mut rows = now.clone();
                        rows.toggle(i);
                        rows
                    }
                };
                set(app, T::from_selection(&rows), cx)
            })
        });
        Picker { chosen: Chosen::Rows(now), multiple: T::MULTIPLE, set }
    }
    /// `key` may return `None` for rows that are gone.
    pub fn by_key<K: 'static, T: KeySelection<K>>(
        key: impl Fn(&S, usize) -> Option<K> + 'static,
        b: crate::Binding<S, T>,
    ) -> Self {
        let (key, now) = (Rc::new(key), Rc::new(b.value));
        let set = b.set.map(|set| -> OnChange<S, Pick> {
            let (key, now) = (key.clone(), now.clone());
            Rc::new(move |app, pick, cx| {
                let next = match pick {
                    Pick::Rows(rows) => T::from_items(rows.iter().filter_map(|i| key(app, i)).collect()),
                    // What is selected but not in the list right now stays selected.
                    Pick::Add(more) => {
                        let mut next = T::clone(&now);
                        for k in more.filter_map(|i| key(app, i)) {
                            if !next.is_selected(&k) {
                                next.toggle(k);
                            }
                        }
                        next
                    }
                    Pick::Toggle(i) => {
                        let mut next = T::clone(&now);
                        key(app, i).into_iter().for_each(|k| next.toggle(k));
                        next
                    }
                };
                set(app, next, cx)
            })
        });
        let count = now.count();
        let contains = Box::new(move |app: &S, i| count > 0 && key(app, i).is_some_and(|k| now.is_selected(&k)));
        Picker { chosen: Chosen::Keys { contains, count }, multiple: T::MULTIPLE, set }
    }
    fn contains(&self, app: &S, i: usize) -> bool {
        match &self.chosen {
            Chosen::Rows(s) => s.contains(i),
            Chosen::Keys { contains, .. } => contains(app, i),
        }
    }
    /// Whether exactly these rows are selected.
    fn is(&self, app: &S, rows: &Selection) -> bool {
        match &self.chosen {
            Chosen::Rows(s) => s == rows,
            Chosen::Keys { contains, count } => rows.len() == *count && rows.iter().all(|i| contains(app, i)),
        }
    }
}
/// Content that can be wider than the list.
pub(crate) struct Wide {
    /// Width of the rows for a given visible width.
    pub fit: Rc<dyn Fn(f32) -> f32>,
    /// Receives the scroll position for whatever moves along.
    pub offset: Rc<Cell<Point>>,
    /// Scrolls sideways, in pixels per second.
    pub push: Rc<Cell<f32>>,
}
/// Sees key presses before the list, together with the current row.
pub(crate) type KeyHook<S> = Rc<dyn Fn(&mut S, usize, &KeyEvent, &mut Cx) -> KeyReply>;
pub(crate) enum KeyReply {
    Ignored,
    Handled,
    Select(usize),
}

/// A row and what assistive technology should know about it.
pub(crate) struct RowSpec<S: 'static> {
    pub el: El<S>,
    pub role: accesskit::Role,
    /// Depth in a tree, from 1.
    pub level: usize,
    pub expanded: Option<bool>,
    /// Position among siblings and their number, in a tree.
    pub place: Option<(usize, usize)>,
}

/// Creates a list of `count` rows. `row` builds the row at an index from the app's state
/// when it is about to become visible.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { files: Vec<File>, selected: Selection }
/// # struct File { id: u64, name: String }
/// # impl App { fn open(&mut self, _: usize) {} }
/// # fn view(app: &App) -> impl View<App> {
/// lazy_list(app.files.len(), |app: &App, i| list_row(&app.files[i].name))
///     .row_key(|app: &App, i| app.files[i].id)
///     .selection(bind!(app.selected))
///     .on_activate(|app, i, _| app.open(i))
/// # }
/// ```
///
/// # What rows can use
///
/// Rows are built while the interface is laid out, after the view function has
/// returned. Therefore the closure cannot borrow from the view function's arguments, and
/// receives the app's state instead, which is always current. It may capture copies of
/// other things. Every change to the app's state creates the visible rows anew.
///
/// # Size
///
/// The list fills the height it is given, or is as tall as its rows if there are few.
/// In a column, let it take the remaining space with [`flex`](View::flex). Rows may
/// have different heights, which need not be known in advance. A list shows a billion rows
/// at most.
///
/// # State of rows
///
/// What rows keep for themselves, such as with [`with_state`](crate::with_state), lasts
/// while they are on screen or close to it. Set a [`row_key`](LazyList::row_key) if rows
/// can be inserted, removed or moved, so that this state follows them, the rows on
/// screen stay where they are, and changes are animated.
pub fn lazy_list<S: 'static, V: View<S>>(count: usize, row: impl Fn(&S, usize) -> V + 'static) -> LazyList<S> {
    LazyList::from_spec(count, move |app, i| RowSpec::item(row(app, i).el()))
}

/// Beyond that, finding a row would take longer than a frame.
const MOST_ROWS: usize = 1_000_000_000;

impl<S: 'static> RowSpec<S> {
    fn item(el: El<S>) -> Self {
        RowSpec { el, role: accesskit::Role::ListItem, level: 0, expanded: None, place: None }
    }
}

impl<S: 'static> LazyList<S> {
    pub(crate) fn from_spec(count: usize, row: impl Fn(&S, usize) -> RowSpec<S> + 'static) -> Self {
        LazyList {
            count,
            prepare: None,
            row: Box::new(row),
            key: None,
            picker: None,
            on_activate: None,
            on_key: None,
            words: None,
            wide: None,
            cells: None,
            header: 0.0,
            role: accesskit::Role::List,
            label: String::new(),
            zebra: false,
            inset: Insets::ZERO,
            separators: false,
            fades: (0.0, 0.0),
            indicators: true,
            estimate: None,
            on_reorder: None,
            on_delete: None,
            on_end: None,
            on_start: None,
            from_end: false,
            refresh: None,
            section: None,
            swipe: None,
            handle: None,
            lead: None,
        }
    }
    pub(crate) fn is_grid(&self) -> bool {
        self.cells.is_some()
    }
    /// Identifies rows by something that stays the same when the data changes, such as
    /// a database id.
    pub fn row_key<K: Hash>(mut self, key: impl Fn(&S, usize) -> K + 'static) -> Self {
        self.key = Some(Box::new(move |app, i| key_of(key(app, i))));
        self
    }
    /// A guess for the height of rows that have not been visible yet. Without it the
    /// average of the known ones is used, which is fine unless rows vary a lot.
    pub fn row_height(mut self, estimate: f32) -> Self {
        self.estimate = Some(estimate);
        self
    }
    /// Lets the user select rows. The binding holds an `Option<usize>` for one row or a
    /// [`Selection`] for several.
    pub fn selection<T: ListSelection>(mut self, b: crate::Binding<S, T>) -> Self {
        self.picker = Some(Picker::by_index(b));
        self
    }
    /// Lets the user select rows, which are known by a key such as a database id instead of
    /// their index. The same things stay selected when rows are sorted, filtered, added or
    /// removed. The binding holds an `Option` of a key for one row, or a `HashSet` of keys for
    /// several.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { files: Vec<File>, selected: std::collections::HashSet<u64> }
    /// # struct File { id: u64, name: String }
    /// # fn view(app: &App) -> impl View<App> {
    /// lazy_list(app.files.len(), |app: &App, i| list_row(&app.files[i].name))
    ///     .selection_by_key(|app: &App, i| app.files[i].id, bind!(app.selected))
    ///     .on_delete(|app, _| app.files.retain(|f| !app.selected.contains(&f.id)))
    /// # }
    /// ```
    ///
    /// Every row needs a key of its own. It is the [`row_key`](LazyList::row_key) as well,
    /// unless there is another. Keys that are not in the list right now do no harm, and stay
    /// selected until the user selects something else.
    pub fn selection_by_key<K: Hash + 'static, T: KeySelection<K>>(
        mut self,
        key: impl Fn(&S, usize) -> K + 'static,
        b: crate::Binding<S, T>,
    ) -> Self {
        let key = Rc::new(key);
        if self.key.is_none() {
            let key = key.clone();
            self.key = Some(Box::new(move |app, i| key_of(key(app, i))));
        }
        self.picker = Some(Picker::by_key(move |app, i| Some(key(app, i)), b));
        self
    }
    /// Runs `f` with the index of a row that is double clicked, tapped or confirmed with
    /// Enter. In lists without selection a single click is enough.
    pub fn on_activate(mut self, f: impl Fn(&mut S, usize, &mut Cx) + 'static) -> Self {
        self.on_activate = Some(Rc::new(f));
        self
    }
    /// Lets the user drag rows to another place, on touch screens after holding them for
    /// a moment, or move the current one with Alt and the arrow keys. The app carries out
    /// the change, for example with [`Reorder::apply`].
    pub fn on_reorder(mut self, f: impl Fn(&mut S, Reorder, &mut Cx) + 'static) -> Self {
        self.on_reorder = Some(Rc::new(f));
        self
    }
    /// Lets the user find a row by typing how its text begins, while the list has the focus.
    /// Typing one letter again and again goes through all rows that begin with it. The rows
    /// have to be selectable.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { files: Vec<String>, selected: Option<usize> }
    /// # fn view(app: &App) -> impl View<App> {
    /// lazy_list(app.files.len(), |app: &App, i| list_row(&app.files[i]))
    ///     .selection(bind!(app.selected))
    ///     .type_to_select(|app, i| app.files[i].clone())
    /// # }
    /// ```
    pub fn type_to_select(mut self, text: impl Fn(&S, usize) -> String + 'static) -> Self {
        self.words = Some(Box::new(text));
        self
    }
    /// Runs `f` when Delete or Backspace is pressed in the list. If nothing is selected once
    /// the rows are gone, the list selects the next one.
    pub fn on_delete(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.on_delete = Some(Rc::new(f));
        self
    }
    /// Runs `f` once when the last rows come close, and again after the number of rows
    /// has changed, to load more of them.
    pub fn on_end_reached(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.on_end = Some(Rc::new(f));
        self
    }
    /// For conversations and logs: the list starts at its last row, and stays there while more
    /// is added unless the user has scrolled up. Together with a [`row_key`](Self::row_key),
    /// older rows can be added at the start without moving what is visible.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { messages: Vec<Message> }
    /// # struct Message { id: u64, text: String }
    /// # impl App { fn load_older(&mut self) {} }
    /// # fn view(app: &App) -> impl View<App> {
    /// lazy_list(app.messages.len(), |app: &App, i| text(&app.messages[i].text).padding(12.0))
    ///     .row_key(|app: &App, i| app.messages[i].id)
    ///     .starts_at_end()
    ///     .on_start_reached(|app, _| app.load_older())
    /// # }
    /// ```
    pub fn starts_at_end(mut self) -> Self {
        self.from_end = true;
        self
    }
    /// Like [`on_end_reached`](Self::on_end_reached), at the start of the list.
    pub fn on_start_reached(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.on_start = Some(Rc::new(f));
        self
    }
    /// Divides the list into sections: rows next to each other belong together if `title`
    /// returns the same for them, and it stands above the first of them. While a section
    /// scrolls past, its title stays at the top.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { people: Vec<String> }
    /// # fn view(app: &App) -> impl View<App> {
    /// // Sorted by name.
    /// lazy_list(app.people.len(), |app: &App, i| list_row(&app.people[i]))
    ///     .section_title(|app, i| app.people[i].chars().take(1).collect())
    /// # }
    /// ```
    pub fn section_title(mut self, title: impl Fn(&S, usize) -> String + 'static) -> Self {
        self.section = Some(Box::new(title));
        self
    }
    /// Runs `f` when the user pulls the list down beyond its first row. See
    /// [`Scroll::on_refresh`](crate::Scroll::on_refresh).
    pub fn on_refresh(mut self, refreshing: bool, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.refresh = Some(Refresh { active: refreshing, run: Rc::new(f) });
        self
    }
    /// Actions that appear when a row is swiped to the left on a touch screen or
    /// trackpad. Swiping all the way runs the first one. For everyone who cannot swipe, a
    /// right click and the menu key offer them in a menu, unless the row has a
    /// [context menu](crate::View::context_menu) of its own, which should then include them.
    pub fn swipe_actions<A: IntoIterator<Item = SwipeAction<S>>>(
        mut self,
        f: impl Fn(&S, usize) -> A + 'static,
    ) -> Self {
        self.swipe = Some(Box::new(move |app, i| f(app, i).into_iter().collect()));
        self
    }
    /// Lets the app scroll the list.
    pub fn handle(mut self, h: &ListHandle) -> Self {
        self.handle = Some(h.clone());
        self
    }
    /// Draws lines between rows, aligned with the text of rows made with [`list_row`].
    pub fn separators(mut self) -> Self {
        self.separators = true;
        self
    }
    /// Empty space around the rows that scrolls with them, like
    /// [`Scroll::content_inset`](crate::Scroll::content_inset).
    pub fn content_inset(mut self, i: impl Into<Insets>) -> Self {
        self.inset = super::stack::insets(i);
        self
    }
    /// Blurs rows close to the top and bottom, like
    /// [`Scroll::edge_fade`](crate::Scroll::edge_fade).
    pub fn edge_fade(mut self, top: f32, bottom: f32) -> Self {
        self.fades = (top, bottom);
        self
    }
    /// Hides the scroll bar. The list can still be scrolled.
    pub fn hide_indicators(mut self) -> Self {
        self.indicators = false;
        self
    }
    /// What screen readers call the list.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
}
impl<S: 'static> View<S> for LazyList<S> {
    fn el(self) -> El<S> {
        let top = self.inset.top;
        let mut e = El::new(ListBox { list: self, top, ready: false, actions: Vec::new(), section: Cell::new((0, 0)) });
        // Rows that are removed stay for a moment to fade.
        e.keep = Keep::Children;
        e
    }
}

/// Scrolls a [`lazy_list`] from the app. Keep it in the app's state, pass it to
/// [`LazyList::handle`], and call its methods in callbacks.
#[derive(Clone, Default)]
pub struct ListHandle(Rc<HandleState>);
#[derive(Default)]
struct HandleState {
    request: Cell<Option<(usize, Goal)>>,
    visible: Cell<(usize, usize)>,
}
impl fmt::Debug for ListHandle {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("ListHandle").field("visible", &self.visible()).finish()
    }
}
impl ListHandle {
    /// Scrolls just far enough to show row `i`.
    pub fn reveal(&self, i: usize) {
        self.0.request.set(Some((i, Goal::Nearest)));
    }
    /// Scrolls until row `i` is at the top.
    pub fn scroll_to(&self, i: usize) {
        self.0.request.set(Some((i, Goal::Top)));
    }
    /// Shows row `i` at the top right away.
    pub fn jump_to(&self, i: usize) {
        self.0.request.set(Some((i, Goal::Jump)));
    }
    /// The rows that were on screen in the last frame.
    pub fn visible(&self) -> Range<usize> {
        let (a, b) = self.0.visible.get();
        a..b
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Goal {
    Nearest,
    Top,
    Bottom,
    /// The end of the list, even if the last row is taller than the view.
    End,
    Jump,
}

#[derive(Clone, Copy)]
enum SwipeColor {
    Tint,
    Destructive,
    Own(Color),
}
impl SwipeColor {
    fn get(self, env: &Env) -> Color {
        match self {
            SwipeColor::Tint => env.tint,
            SwipeColor::Destructive => env.theme.colors.red,
            SwipeColor::Own(c) => c,
        }
    }
}

/// Something to do with a row, revealed by swiping. See [`LazyList::swipe_actions`].
#[must_use]
pub struct SwipeAction<S: 'static> {
    label: String,
    icon: Icon,
    color: SwipeColor,
    action: Option<Action<S>>,
}
/// An action for [`LazyList::swipe_actions`]. The label is below the icon in rows that are
/// high enough.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { mail: Vec<String> }
/// # fn view(app: &App) -> impl View<App> {
/// lazy_list(app.mail.len(), |app: &App, i| list_row(&app.mail[i])).swipe_actions(|_, i| {
///     [swipe_action(icons::TRASH, "Delete").destructive().on_press(move |app: &mut App, _| {
///         app.mail.remove(i);
///     })]
/// })
/// # }
/// ```
pub fn swipe_action<S: 'static>(icon: Icon, label: impl Into<String>) -> SwipeAction<S> {
    SwipeAction { label: label.into(), icon, color: SwipeColor::Tint, action: None }
}
impl<S: 'static> SwipeAction<S> {
    /// The default is the tint colour.
    pub fn color(mut self, c: Color) -> Self {
        self.color = SwipeColor::Own(c);
        self
    }
    /// Marks an action that deletes something, in red.
    pub fn destructive(mut self) -> Self {
        self.color = SwipeColor::Destructive;
        self
    }
    /// Runs `f` when the action is chosen.
    pub fn on_press(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some(Rc::new(f));
        self
    }
}

/// Offers in a menu what swiping the row does.
fn swipe_menu<S: 'static>(row: El<S>, actions: Vec<SwipeAction<S>>) -> El<S> {
    let items = actions.into_iter().filter_map(|a| {
        let run = a.action?;
        let item = menu_item(a.label).icon(a.icon).on_select(move |s: &mut S, cx: &mut Cx| run(s, cx));
        Some(if let SwipeColor::Destructive = a.color { item.destructive() } else { item })
    });
    // A resting finger may be about to move the row.
    crate::view::wrap(row, ContextMenu { menu: menu(items), touch: false })
}

// ---- the widget --------------------------------------------------------------

struct ListBox<S: 'static> {
    list: LazyList<S>,
    /// Where the first row starts when there is no spinner above it.
    top: f32,
    /// Whether rows have been created since the last rebuild.
    ready: bool,
    /// Actions of the row that is being swiped.
    actions: Vec<SwipeAction<S>>,
    /// The first item of a section and one further on in it, once that is known.
    section: Cell<(usize, usize)>,
}

#[derive(Default)]
struct ListState {
    scroll: ScrollState,
    heights: Heights,
    /// Index of the first row that exists. Rows are the first children, in order.
    start: usize,
    rows: Vec<Row>,
    /// How many cells there are in a line, and how wide each is. 0 if it is not a grid.
    columns: usize,
    cell: f32,
    /// What was at the top before the number of columns changed, and the position since.
    kept: Option<(usize, f64)>,
    /// Where the arrow keys go up and down, also past lines that are shorter.
    column: Option<usize>,
    /// Position of the first existing row in the content.
    first_top: f64,
    /// Where the last part that [`ScrollState`] can describe starts.
    last_part: f64,
    /// The topmost visible row and the one after it, to find them in changed data.
    anchor: Option<(usize, u64, Option<u64>)>,
    last_position: f64,
    /// Distance scrolled in the last frame.
    step: f32,
    goal: Option<(usize, Goal)>,
    /// Which row that is, to follow it when others arrive or go.
    goal_key: Option<(usize, u64)>,
    /// The goal has been turned into motion.
    gliding: bool,
    /// The row that the keyboard acts on, and the other end of a range selection.
    cursor: Option<usize>,
    pivot: Option<usize>,
    cursor_key: Option<u64>,
    /// The key of row `pivot`, as long as that is this index.
    pivot_key: Option<(usize, u64)>,
    /// The current row has been moved without selecting it.
    roams: bool,
    /// What took the place of the current row when that was removed. The keyboard goes on
    /// from here.
    resume: Option<usize>,
    /// The Delete key was pressed, and nothing has gone yet. The app may be asking first.
    deleting: bool,
    typed: TypeAhead,
    active: Option<Id>,
    press: Option<Press>,
    /// The pointer selects all rows that it passes. This is where it is, from the corner of
    /// the list.
    sweep: Option<Point>,
    /// The row it has reached.
    reached: Option<usize>,
    /// The other corner of the rectangle that selects cells.
    band: Option<Band>,
    /// The row that shows press feedback.
    glow: Option<u64>,
    glow_alpha: Animated<f32>,
    /// Keeps the feedback on the row while it fades out.
    last_glow: Option<u64>,
    drag: Option<Drag>,
    /// Where the pointer that drags a row has been.
    trace: Trace,
    /// The elements from before a rebuild, and the ones among them that fade out because
    /// their rows were removed. They are `El<S>`.
    before: Option<Box<dyn Any>>,
    gone: Vec<Gone>,
    /// The row that floats above the others, during a drag and just after.
    lifted: Option<u64>,
    lift: Animated<f32>,
    /// Rows have been given new keys because the user moved one.
    moved: bool,
    swipe: Option<Swipe>,
    /// The first row below the top if its section began earlier, and where the title is that
    /// stays there.
    pinned: Option<(usize, f32)>,
    /// The list shows its end or is on the way there, and follows it.
    at_end: bool,
    /// Numbers of rows for which the end and the start have been reported.
    end_seen: Option<usize>,
    start_seen: Option<usize>,
    last_frame: f64,
}

struct Row {
    key: u64,
    /// Relative to the first existing row.
    top: f32,
    /// Together with the title above it and the space below.
    h: f32,
    /// Height of the title above its line, and of the space below.
    lead: f32,
    below: f32,
    /// Its place in the line, and how far that is from the edge.
    column: usize,
    x: f32,
    /// The title of its section, and whether that begins with this row.
    section: Option<(String, bool)>,
    text_inset: Option<f32>,
    selected: bool,
    /// Where it was last drawn, from the corner of the list. `NaN` if it was not.
    drawn: f32,
    drawn_x: f32,
    /// Distance from its place while it moves there.
    dx: Animated<f32>,
    dy: Animated<f32>,
    fade: Animated<f32>,
}
impl Row {
    /// The title above the row.
    fn title(&self) -> Option<&str> {
        self.section.as_ref().filter(|s| s.1).map(|s| s.0.as_str())
    }
    /// Height without the title and the space around it.
    fn own(&self) -> f32 {
        self.h - self.lead - self.below
    }
    /// How far the title is from its place. It moves along with a row that stays below it.
    fn title_dy(&self) -> f32 {
        if self.dx.value().abs() < 0.5 { self.dy.value() } else { 0.0 }
    }
    /// Lets it move to its new place from where it was drawn. `x` and `base` are where the
    /// first row is.
    fn depart(&mut self, x: f32, base: f32, view: f32) {
        let (vx, vy) = (self.dx.velocity(), self.dy.velocity());
        self.dx.snap(self.drawn_x - x - self.x);
        self.dy.snap((self.drawn - base - self.top).clamp(-view, view));
        self.dx.set_velocity(vx);
        self.dy.set_velocity(vy);
    }
}
/// Height of a section's title.
const TITLE: f32 = 32.0;
/// A row that was removed and has not faded yet.
struct Gone {
    el: Box<dyn Any>,
    /// Position in the content.
    top: f64,
    x: f32,
    h: f32,
    fade: Animated<f32>,
    /// It had been swiped away, so that only its action was left to see.
    swiped: Option<SwipeColor>,
}
/// What has just been typed, to find something that begins with it.
#[derive(Default)]
pub(crate) struct TypeAhead {
    text: String,
    at: f64,
}
impl TypeAhead {
    /// Whether the next key goes on with a word.
    pub fn is_typing(&self, now: f64) -> bool {
        !self.text.is_empty() && now - self.at < 1.0
    }
    /// Adds what was typed. Returns the index of an item among `n` that begins with it,
    /// looking from `current` on. Typing one letter repeatedly goes through all that begin
    /// with it.
    pub fn find(
        &mut self,
        typed: &str,
        now: f64,
        current: Option<usize>,
        n: usize,
        mut text: impl FnMut(usize) -> Option<String>,
    ) -> Option<usize> {
        if !self.is_typing(now) {
            self.text.clear();
        }
        self.at = now;
        self.text.push_str(&fold(typed));
        let first = self.text.chars().next()?;
        let repeated = self.text.chars().all(|c| c == first);
        let word = if repeated { first.to_string() } else { self.text.clone() };
        let from = current.map_or(0, |i| i + repeated as usize);
        let begins = |t: String| {
            let mut own = letters(&t).map(|(_, c)| c);
            word.chars().all(|c| own.next() == Some(c))
        };
        (0..n).map(|d| (from + d) % n).find(|i| text(*i).is_some_and(begins))
    }
}
/// How far a mouse has to move to pick a row up.
pub(crate) const LIFT: f32 = 4.0;
struct Press {
    index: usize,
    at: PointerEvent,
    /// Where it began, from the corner of the list.
    start: Point,
    /// Where the pointer is now, from the corner of the list.
    now: Point,
    since: f64,
    /// Select only this row on release, because pressing might have started a drag.
    collapse: bool,
}
struct Drag {
    from: usize,
    to: usize,
    /// Where the pointer took hold of the row, from the corner of the row and of the list.
    grab: Point,
    start: Point,
    /// How far it went before the row came along.
    slack: Point,
    /// Where the pointer is, from the corner of the list.
    now: Point,
}
struct Swipe {
    key: u64,
    x: Animated<f32>,
    held: bool,
    /// Finger movement, before resistance.
    raw: f32,
    velocity: f32,
    last: f64,
    pressed: Option<usize>,
    full: Animated<f32>,
    /// Colour of the first action.
    color: SwipeColor,
}
impl Swipe {
    /// How far a row can be pulled to the side without actions.
    const SLACK: f32 = 36.0;
    const BUTTON: f32 = 74.0;
    /// Where the action buttons are, given the row's own rectangle.
    fn buttons(&self, row: Rect, n: usize) -> impl Iterator<Item = Rect> + use<> {
        let open = -self.x.value();
        let full = self.full.value().clamp(0.0, 1.0);
        let each = open / n.max(1) as f32;
        let mut right = row.right() - 4.0;
        // The first action is at the edge, and covers the others when fully swiped.
        (0..n).map(move |i| {
            let w = if i == 0 { each + (open - each) * full } else { each * (1.0 - full) };
            right -= w;
            rect(right + 4.0, row.y + 4.0, (w - 6.0).max(0.0), (row.h - 8.0).max(0.0))
        })
    }
}

impl ListState {
    /// Turns a press into dragging the row.
    fn lift(&mut self) {
        let Some(p) = self.press.take() else { return };
        self.lifted = self.row(p.index).map(|r| r.key);
        self.lift.snap(0.0);
        self.glow = None;
        let grab = p.start - self.row(p.index).map_or(Point::ZERO, |r| pt(r.drawn_x, r.drawn));
        let way = p.now - p.start;
        let slack = pt(way.x.clamp(-LIFT, LIFT), way.y.clamp(-LIFT, LIFT));
        self.drag = Some(Drag { from: p.index, to: p.index, grab, start: p.start, slack, now: p.now });
    }
    fn range(&self) -> Range<usize> {
        self.start..self.start + self.rows.len()
    }
    fn row(&self, i: usize) -> Option<&Row> {
        i.checked_sub(self.start).and_then(|k| self.rows.get(k))
    }
    /// The row or cell at a place, counted from the corner of the list.
    fn row_at(&self, p: Point) -> Option<usize> {
        if self.pinned.is_some_and(|(_, top)| (top..top + TITLE).contains(&p.y)) {
            return None;
        }
        let beside = |r: &Row| self.columns > 0 && !(r.drawn_x..r.drawn_x + self.cell).contains(&p.x);
        let there = |r: &Row| p.y >= r.drawn + r.lead && p.y < r.drawn + r.h - r.below && !beside(r);
        // Where rows pass each other, the last one is on top.
        self.rows.iter().rposition(|r| there(r) && r.fade.value() >= FAINT).map(|k| self.start + k)
    }
    /// How far ahead rows must exist so that the next frame can show them.
    fn margin(&self, view: f32) -> f32 {
        (self.step.abs() * 3.0).min(view)
    }
    /// Whether layout must run before scrolling can go on `ahead` pixels, normally
    /// because this would show rows that do not exist yet.
    fn needs_layout(&self, count: usize, inset: Insets, ahead: f32) -> bool {
        let top = self.scroll.position() - (inset.top + ahead) as f64;
        let bottom = top + (self.scroll.viewport.h + 2.0 * ahead) as f64;
        let end = self.first_top + self.rows.last().map_or(0.0, |r| r.top + r.h) as f64;
        let have = self.range();
        let missing = (have.start > 0 && top < self.first_top) || (have.end < count && bottom > end);
        (missing && have.len() < MAX_ROWS) || self.is_off_center()
    }
    /// Whether the position is close to an end of the described part, but not of the
    /// content.
    fn is_off_center(&self) -> bool {
        let above = self.scroll.position() - self.scroll.offset.y as f64;
        let y = self.scroll.offset.y as f64;
        (y < PART * 0.2 && above > 0.0) || (y > PART * 0.8 && above < self.last_part)
    }
    /// Puts the scroll position at `at`, moving the described part of the content
    /// along if it has come close to its end.
    fn place(&mut self, at: f64, total: f64, viewport: Size, width: f32) {
        self.last_part = (total - PART).max(0.0).floor();
        let above = self.scroll.position() - self.scroll.offset.y as f64;
        self.scroll.shift((at - above) as f32 - self.scroll.offset.y);
        let new = if self.is_off_center() { (at - PART / 2.0).round() } else { above }.clamp(0.0, self.last_part);
        self.scroll.set_beyond(new, (total - PART - new).max(0.0));
        self.scroll.shift((at - new) as f32 - self.scroll.offset.y);
        self.scroll.viewport = viewport;
        self.scroll.content = size(width, (total - new).min(PART) as f32);
    }
}

impl<S: 'static> ListBox<S> {
    /// The scroll indicators also go along a title that scrolls.
    fn bar_inset(&self) -> Insets {
        Insets { top: self.list.lead.as_ref().map_or(self.top, Lead::base), ..self.list.inset }
    }
    fn interactive(&self) -> bool {
        self.list.picker.is_some() || self.list.on_activate.is_some()
    }
    fn key(&self, app: &S, i: usize) -> u64 {
        self.list.key.as_ref().map_or(i as u64, |k| k(app, i))
    }
    /// Whether several rows can be selected.
    fn is_multiple(&self) -> bool {
        self.list.picker.as_ref().is_some_and(|p| p.multiple)
    }
    fn is_selected(&self, app: &S, i: usize) -> bool {
        self.list.picker.as_ref().is_some_and(|p| p.contains(app, i))
    }
    /// Lets the keyboard continue from the selected row, wherever that is by now. Rows on
    /// screen are found by themselves, and looking through all others can wait until a key
    /// is pressed.
    fn find_cursor(&self, st: &mut ListState, app: &S) {
        let Some(p) = &self.list.picker else { return };
        let Chosen::Keys { contains, count } = &p.chosen else { return };
        let lost = match st.cursor {
            Some(i) => *count == 1 && !contains(app, i),
            None => *count > 0,
        };
        if lost && let Some(i) = (0..self.list.count).find(|i| contains(app, *i)) {
            (st.cursor, st.pivot) = (Some(i), Some(i));
        }
    }

    /// Adapts to new data after a rebuild and returns the rows that used to exist.
    fn refresh(&mut self, st: &mut ListState, app: &S) -> Vec<Row> {
        self.ready = true;
        if let Some(p) = &self.list.prepare {
            self.list.count = p(app);
        }
        self.list.count = self.list.count.min(MOST_ROWS);
        let n = self.list.count;
        st.heights.set_estimate(self.estimate(st.columns));
        let at = st.scroll.position();
        // Looks for a row close to where it used to be. Rows that went somewhere else
        // entirely, as when sorting, are not followed.
        let find = |old: usize, is: &dyn Fn(usize) -> bool| {
            (0..10_000).flat_map(|d| [old + d, old.wrapping_sub(d)]).find(|i| *i < n && is(*i))
        };
        if let Some((old, key, next)) = st.anchor.take() {
            let next_is = |i: usize| next.is_none_or(|k| i < n && self.key(app, i) == k);
            // The view stays at the top if it was there, and otherwise with its rows.
            let found = (at > 0.5 || self.list.from_end)
                .then(|| find(old, &|i| self.key(app, i) == key && (i == old || next_is(i + 1))));
            if let Some(new) = found.flatten().filter(|new| *new != old) {
                let line = old - st.row(old).map_or(0, |r| r.column);
                let within = at - st.heights.top(line);
                st.heights.reset(n);
                let to = st.heights.top(self.line_anew(app, st.columns, new).start) + within;
                st.place(to, st.heights.total().max(to), st.scroll.viewport, st.scroll.content.w);
            }
        }
        if let Some((i, key)) = st.cursor.zip(st.cursor_key) {
            let new = find(i, &|i| self.key(app, i) == key);
            if new != st.cursor {
                let pivot = st.pivot_key.filter(|p| st.pivot == Some(p.0));
                let pivot = pivot.and_then(|(i, key)| find(i, &|i| self.key(app, i) == key));
                (st.cursor, st.pivot) = (new, new.and(pivot).or(new));
            }
            if new.is_none() {
                let after = st.rows.iter().skip((i + 1).saturating_sub(st.start));
                let next = after.into_iter().find_map(|r| find(i, &|i| self.key(app, i) == r.key));
                st.resume = Some(next.unwrap_or(n));
            }
        }
        if let Some((g, (i, key))) = st.goal.as_mut().zip(st.goal_key).filter(|(g, k)| g.0 == k.0)
            && let Some(new) = find(i, &|i| self.key(app, i) == key)
        {
            g.0 = new;
        }
        if st.heights.len() != n {
            st.heights.resize(n);
        }
        if let Some(Picker { chosen: Chosen::Rows(s), .. }) = &self.list.picker
            && s.len() == 1
            && st.cursor != s.first()
        {
            st.cursor = s.first();
            st.pivot = st.cursor;
        }
        st.cursor = st.cursor.filter(|i| *i < n);
        st.pivot = st.pivot.filter(|i| *i < n);
        // So does the pointer: it may have gone down on a row that is now elsewhere.
        let follow = |i: usize| st.row(i).and_then(|r| find(i, &|new| self.key(app, new) == r.key));
        let press = st.press.as_ref().and_then(|p| follow(p.index));
        let drag = st.drag.as_ref().and_then(|d| follow(d.from));
        if let (Some(p), Some(i)) = (&mut st.press, press) {
            p.index = i;
        } else {
            (st.press, st.glow) = (None, None);
            st.sweep = st.sweep.filter(|_| st.band.is_some());
        }
        if let (Some(d), Some(i)) = (&mut st.drag, drag) {
            (d.from, d.to) = (i, (i + d.to).saturating_sub(d.from).min(n - 1));
        } else {
            st.drag = None;
        }
        std::mem::take(&mut st.rows)
    }

    /// After the selected rows have been deleted, the next one is selected, so that the keys
    /// go on working and there is something to see next to the list. Apps can have chosen
    /// another one themselves.
    fn select_neighbour(&self, st: &mut ListState, cx: &mut LayoutCx<S>) {
        let Some((picker, set)) = self.list.picker.as_ref().and_then(|p| Some((p, p.set.clone()?))) else { return };
        let (n, app) = (self.list.count, cx.app());
        if n == 0 || (0..n).any(|i| picker.contains(app, i)) {
            return;
        }
        let i = st.cursor.or(st.resume).unwrap_or(0).min(n - 1);
        (st.cursor, st.pivot) = (Some(i), Some(i));
        (st.goal, st.gliding) = (Some((i, Goal::Nearest)), false);
        cx.before_paint(move |app, cx| set(app, Pick::Rows((i..i + 1).into()), cx));
    }

    fn begins_section(&self, app: &S, i: usize) -> bool {
        self.list.section.as_ref().is_some_and(|title| i == 0 || title(app, i - 1) != title(app, i))
    }

    fn make(&self, app: &S, i: usize, focused: bool) -> (El<S>, Row) {
        let RowSpec { el, role, level, expanded, place } = (self.list.row)(app, i);
        let el = match &self.list.swipe {
            Some(actions) => swipe_menu(el, actions(app, i)),
            None => el,
        };
        let key = self.key(app, i);
        let picker = self.list.picker.as_ref();
        let section = self.list.section.as_ref().map(|title| (title(app, i), self.begins_section(app, i)));
        let row = Row {
            key,
            top: 0.0,
            h: 0.0,
            lead: if section.as_ref().is_some_and(|s| s.1) { TITLE } else { 0.0 },
            below: 0.0,
            column: 0,
            x: 0.0,
            section,
            text_inset: None,
            selected: picker.is_some_and(|p| p.contains(app, i)),
            drawn: f32::NAN,
            drawn_x: f32::NAN,
            dx: Animated::default(),
            dy: Animated::default(),
            fade: Animated::default(),
        };
        let shell = Shell {
            index: i,
            role,
            level,
            expanded,
            place,
            title: row.title().map(str::to_owned),
            selected: picker.map(|_| row.selected),
            focused,
            select: picker.and_then(|p| p.set.clone()),
            activate: self.list.on_activate.clone(),
        };
        let mut el = El::with_children(shell, vec![el]);
        el.key = Some(key);
        (el, row)
    }

    fn measure(&self, st: &mut ListState, cx: &mut LayoutCx<S>, rows: Range<usize>, c: Constraints) {
        if self.list.cells.is_some() {
            return self.measure_cells(st, cx, rows);
        }
        for k in rows {
            let h = cx.layout_child(k, c).h + st.rows[k].lead;
            st.heights.set(st.start + k, h);
            st.rows[k].h = st.heights.get(st.start + k);
            st.rows[k].text_inset = cx.child_text_inset(k);
        }
    }

    /// Changes which rows exist, keeping those that stay.
    fn set_rows(&self, st: &mut ListState, cx: &mut LayoutCx<S>, want: Range<usize>, c: Constraints) {
        let (app, focused) = (cx.app(), cx.is_focused());
        let make = |r: Range<usize>| -> (Vec<El<S>>, Vec<Row>) { r.map(|i| self.make(app, i, focused)).unzip() };
        let have = st.range();
        if want.start >= have.end || want.end <= have.start {
            let (els, rows) = make(want.clone());
            cx.splice_children(0..have.len(), els);
            (st.rows, st.start) = (rows, want.start);
            self.arrange(st);
            self.measure(st, cx, 0..want.len(), c);
            return;
        }
        if want.end < have.end {
            let k = want.end - have.start;
            cx.splice_children(k..have.len(), Vec::new());
            st.rows.truncate(k);
        } else if want.end > have.end {
            let (els, rows) = make(have.end..want.end);
            cx.splice_children(have.len()..have.len(), els);
            st.rows.extend(rows);
            self.arrange(st);
            self.measure(st, cx, have.len()..st.rows.len(), c);
        }
        if want.start > have.start {
            let k = want.start - have.start;
            cx.splice_children(0..k, Vec::new());
            st.rows.drain(..k);
            st.start = want.start;
        } else if want.start < have.start {
            let (els, rows) = make(want.start..have.start);
            let k = els.len();
            cx.splice_children(0..0, els);
            st.rows.splice(0..0, rows);
            st.start = want.start;
            self.arrange(st);
            self.measure(st, cx, 0..k, c);
        }
    }

    /// Creates rows until the view is covered when scrolled to `at`. Returns the new
    /// position, which differs if rows above the anchor turned out to have another
    /// height than expected; the anchor row itself does not move on screen.
    fn cover(
        &self,
        st: &mut ListState,
        cx: &mut LayoutCx<S>,
        c: Constraints,
        view: f32,
        at: f64,
        (anchor, anchor_top): (usize, f64),
    ) -> f64 {
        // Rows are created a little ahead, in fewer but larger steps.
        let over = ((view * 0.5).clamp(100.0, 600.0) + st.margin(view)) as f64;
        // Estimates improve with every pass, so few are ever needed.
        for _ in 0..12 {
            let at = at + st.heights.top(anchor) - anchor_top;
            let (lo, hi) = (at - self.list.inset.top as f64, at - self.list.inset.top as f64 + view as f64);
            let rows = |extra: f64| st.heights.index_at(lo - extra)..st.heights.index_at(hi + extra) + 1;
            let (have, need) = (st.range(), rows(st.margin(view) as f64));
            if have.start <= need.start && need.end <= have.end {
                break;
            }
            let mut want = rows(over);
            want.end = want.end.min(want.start + MAX_ROWS);
            if have.start < want.end && want.start < have.end {
                let keep = rows(over * 2.0);
                want.start = want.start.min(have.start.max(keep.start));
                want.end = want.end.max(have.end.min(keep.end));
            }
            if let Some(d) = &st.drag {
                let all = want.start.min(d.from)..want.end.max(d.from + 1);
                if all.len() <= want.len() + MAX_ROWS {
                    want = all;
                } else {
                    // A key or the app has jumped far away, and the row stays behind.
                    st.drag = None;
                }
            }
            want = self.whole_lines(st, cx.app(), want);
            if want == have {
                break;
            }
            self.set_rows(st, cx, want, c);
            st.heights.update_estimate();
        }
        at + st.heights.top(anchor) - anchor_top
    }

    /// The scroll position that shows row `i` as asked.
    fn goal_position(&self, st: &ListState, app: &S, (i, goal): (usize, Goal), view: f32) -> f64 {
        let ((top, h), room) = (self.line_place(st, app, i), view - self.list.inset.vertical());
        let highest = top - self.covered(st, app, i) as f64;
        let to = match goal {
            Goal::Bottom => (top + (h - room) as f64).min(highest),
            Goal::End => f64::INFINITY,
            _ => highest,
        };
        to.clamp(0.0, self.max_position(st, view))
    }
    /// Follows the end of the list from the position `at`. A new row that is taller than the
    /// view stops with its beginning at the top, but whoever has read on stays at the end.
    fn follow(&self, st: &mut ListState, app: &S, at: f64, view: f32) {
        let last = self.list.count - 1;
        let read = at > self.goal_position(st, app, (last, Goal::Top), view) + 1.0;
        (st.goal, st.gliding) = (Some((last, if read { Goal::End } else { Goal::Bottom })), false);
    }
    /// Height of the title that covers row `i` when that is at the top.
    fn covered(&self, st: &ListState, app: &S, i: usize) -> f32 {
        if self.list.section.is_some() && !self.begins_section(app, self.line(st, app, i).start) { TITLE } else { 0.0 }
    }
    /// Height of all rows, without the space around them.
    fn total(&self, st: &ListState) -> f64 {
        (st.heights.total() - self.below() as f64).max(0.0)
    }
    fn max_position(&self, st: &ListState, view: f32) -> f64 {
        (self.total(st) + (self.list.inset.vertical() - view) as f64).max(0.0)
    }

    /// Lets rows that are no longer in the data fade instead of vanishing.
    fn see_off(
        &self,
        st: &mut ListState,
        cx: &mut LayoutCx<S>,
        old: &[Row],
        old_start: usize,
        matches: &[Option<usize>],
    ) {
        let before = st.before.take().and_then(|b| b.downcast::<Vec<El<S>>>().ok());
        let (app, n) = (cx.app(), self.list.count);
        let still_there = |j: usize, key: u64| {
            let near = (old_start + j).saturating_sub(1000)..(old_start + j + 1000).min(n);
            near.into_iter().any(|i| self.key(app, i) == key)
        };
        for mut el in before.into_iter().flat_map(|b| *b) {
            let Some(j) = old.iter().position(|o| Some(o.key) == el.key) else { continue };
            let o = &old[j];
            let seen = o.drawn + o.h > 0.0 && o.drawn < st.scroll.viewport.h;
            if !seen || matches.contains(&Some(j)) || still_there(j, o.key) {
                continue;
            }
            el.restore_states(&mut cx.shared.states);
            let swipe = st.swipe.as_ref().filter(|s| s.key == o.key && -s.raw >= cx.bounds().w);
            st.gone.push(Gone {
                el: Box::new(el),
                top: (o.drawn + o.lead - self.list.inset.top) as f64 + st.scroll.position(),
                x: o.drawn_x - self.list.inset.left + st.scroll.offset.x,
                h: o.own(),
                fade: Animated::new(1.0),
                swiped: swipe.map(|s| s.color),
            });
        }
    }
    fn paint_gone(&self, st: &mut ListState, cx: &mut PaintCx<S>, at: f64, x: f32) {
        let r = cx.bounds();
        for g in &mut st.gone {
            let t = cx.fade(&mut g.fade, 0.0, Spring::FADE);
            let Some(el) = g.el.downcast_mut::<El<S>>().filter(|_| t > 0.0) else { continue };
            let y = cx.to_pixels((g.top - at) as f32 + self.list.inset.top);
            cx.scene.push_opacity(t);
            if let Some(color) = g.swiped {
                let b = rect(r.x + 4.0, r.y + y + 4.0, r.w - 8.0, ((g.h - 8.0) * t).max(0.0));
                cx.scene.fill(b, (b.h / 2.0).min(16.0), color.get(cx.env()));
            } else {
                el.node.pos = pt(x + g.x, y);
                el.do_paint(cx.node.origin, cx.core, cx.scene);
            }
            cx.scene.pop_opacity();
        }
        st.gone.retain(|g| g.fade.value() > 0.0);
    }

    /// Lets rows that are at another place than before move there, and new ones appear.
    fn animate_changes(
        &self,
        st: &mut ListState,
        cx: &mut LayoutCx<S>,
        mut old: Vec<Row>,
        old_start: usize,
        old_count: usize,
        animate: bool,
    ) {
        let base = (st.first_top + self.list.inset.top as f64 - st.scroll.position()) as f32;
        let view = st.scroll.viewport.h;
        let start = st.start;
        let x = self.list.inset.left - st.scroll.offset.x;
        let cells = self.list.cells.is_some();
        let matches: Vec<_> = st.rows.iter().map(|r| old.iter().position(|o| o.key == r.key)).collect();
        for (k, (row, m)) in st.rows.iter_mut().zip(&matches).enumerate() {
            if let Some(o) = m.map(|j| &mut old[j]) {
                std::mem::swap(&mut row.dx, &mut o.dx);
                std::mem::swap(&mut row.dy, &mut o.dy);
                std::mem::swap(&mut row.fade, &mut o.fade);
                (row.drawn, row.drawn_x) = (o.drawn, o.drawn_x);
                let elsewhere = old_start + m.unwrap_or(0) != start + k || o.column != row.column;
                if animate && elsewhere && !row.drawn.is_nan() {
                    row.depart(x, base, view);
                }
            }
        }
        if !animate || old.iter().all(|o| o.drawn.is_nan()) {
            return;
        }
        self.see_off(st, cx, &old, old_start, &matches);
        if cells {
            // New ones appear where they belong.
            st.rows.iter_mut().zip(&matches).filter(|m| m.1.is_none()).for_each(|m| m.0.fade.snap(0.0));
            return;
        }
        let last = matches.iter().rposition(Option::is_some);
        // Inserted rows unfold from below the row before them. Rows that come into view
        // because others were removed move together with their neighbours.
        let mut delta = matches.iter().position(Option::is_some).map_or(0.0, |k| st.rows[k].dy.value());
        let mut seam = None;
        for (k, row) in st.rows.iter_mut().enumerate() {
            if matches[k].is_some() {
                delta = row.dy.value();
                seam = Some(row.top + delta + row.h);
                continue;
            }
            let inserted = last.is_some_and(|l| k < l) || self.list.count > old_count;
            let from = seam.filter(|_| inserted).map_or(delta, |s: f32| (s - row.top).clamp(-view, 0.0));
            row.dy.snap(from);
            row.fade.snap(0.0);
        }
    }

    // ---- input -------------------------------------------------------------------

    fn select(&self, cx: &mut EventCx<S>, s: Selection) {
        if let Some(p) = &self.list.picker
            && let Some(set) = &p.set
            && !p.is(cx.app, &s)
        {
            cx.change(set, Pick::Rows(s));
        }
    }
    /// Makes `i` the current row. `extend` selects everything from the last row that
    /// was chosen without it.
    fn go_to(&self, st: &mut ListState, cx: &mut EventCx<S>, i: usize, extend: bool) {
        (st.cursor, st.cursor_key, st.roams, st.column) = (Some(i), None, false, None);
        if extend && self.is_multiple() {
            let p = *st.pivot.get_or_insert(i);
            self.select(cx, (p.min(i)..p.max(i) + 1).into());
        } else {
            st.pivot = Some(i);
            self.select(cx, (i..i + 1).into());
        }
        cx.request_layout();
    }
    /// Selects or deselects one row, or selects everything up to it as well.
    fn toggle(&self, st: &mut ListState, cx: &mut EventCx<S>, i: usize, extend: bool) {
        let from = st.pivot.filter(|_| extend).unwrap_or(i);
        (st.cursor, st.pivot, st.cursor_key) = (Some(i), Some(from), None);
        let pick = if extend { Pick::Add(from.min(i)..from.max(i) + 1) } else { Pick::Toggle(i) };
        if let Some(set) = self.list.picker.as_ref().and_then(|p| p.set.as_ref()) {
            cx.change(set, pick);
        }
    }
    /// The row that the pointer has reached while it selects one after another.
    fn swept(&self, st: &ListState) -> Option<usize> {
        let y = st.sweep?.y;
        let last = st.range().end.checked_sub(1)?;
        let shown = |r: &Row| r.drawn + r.h > 0.0 && r.drawn < st.scroll.viewport.h;
        let first = st.rows.iter().position(shown)?;
        let below = st.rows.iter().rposition(|r| shown(r) && r.drawn <= y);
        Some((st.start + below.unwrap_or(first)).min(last))
    }
    fn activate(&self, cx: &mut EventCx<S>, i: usize) {
        if let Some(f) = &self.list.on_activate {
            cx.change(f, i);
        }
    }

    fn pointer_down(&mut self, st: &mut ListState, cx: &mut EventCx<S>, p: &PointerEvent) {
        let r = cx.bounds();
        if let Some(s) = &mut st.swipe {
            let row = st.rows.iter().find(|r| r.key == s.key).map(|w| rect(r.x, r.y + w.drawn + w.lead, r.w, w.own()));
            s.pressed = row.and_then(|row| s.buttons(row, self.actions.len()).position(|b| b.contains(p.pos)));
            if s.pressed.is_none() {
                s.raw = 0.0;
            }
            cx.capture_pointer();
            cx.request_frame();
            return cx.stop();
        }
        if !self.interactive() && self.list.on_reorder.is_none() {
            return;
        }
        if self.interactive() {
            cx.focus();
        }
        cx.stop();
        let multiple = self.is_multiple();
        let at = p.pos - r.origin();
        let Some(i) = st.row_at(at) else {
            if multiple && !p.touch {
                self.select(cx, Selection::new());
                if self.list.cells.is_some() {
                    st.band = Some(self.band(st, cx.app, at));
                    cx.capture_pointer();
                }
            }
            return;
        };
        cx.capture_pointer();
        cx.request_frame();
        let mut collapse = false;
        // A touch may still turn into scrolling, so it selects when it ends.
        if self.list.picker.is_some() && !p.touch {
            if multiple && p.mods.command() {
                self.toggle(st, cx, i, p.mods.shift);
            } else if multiple && p.mods.shift {
                self.go_to(st, cx, i, true);
            } else if self.is_selected(cx.app, i) {
                collapse = true;
            } else {
                self.go_to(st, cx, i, false);
            }
        }
        st.glow = st.row(i).filter(|_| p.touch || self.list.picker.is_none()).map(|r| r.key);
        st.trace = Trace::new(p.pos, cx.now());
        st.press = Some(Press { index: i, at: *p, start: at, now: at, since: cx.now(), collapse });
    }

    fn pointer_move(&mut self, st: &mut ListState, cx: &mut EventCx<S>, p: &PointerEvent) {
        let at = p.pos - cx.bounds().origin();
        st.trace.add(p.pos, cx.now());
        if let Some(d) = &mut st.drag {
            d.now = at;
            cx.request_frame();
        } else if let Some(b) = &st.band {
            if st.sweep.is_some() || b.from.distance(at) > LIFT {
                st.sweep = Some(at);
                self.select_band(st, cx);
            }
        } else if let Some(press) = &mut st.press {
            press.now = at;
            if p.touch || st.sweep.is_none() && press.at.pos.distance(p.pos) <= LIFT {
                return;
            }
            if self.list.on_reorder.is_some() {
                st.lift();
                cx.lock_pointer();
                cx.request_frame();
            } else if self.is_multiple() && !press.at.mods.command() && !cx.core.can_carry {
                if self.list.cells.is_some() && !press.at.mods.shift {
                    let from = press.start;
                    (st.press, st.sweep) = (None, Some(at));
                    st.band = Some(self.band(st, cx.app, from));
                    return self.select_band(st, cx);
                }
                if st.sweep.replace(at).is_none() && !press.at.mods.shift {
                    st.pivot = Some(press.index);
                }
                press.collapse = false;
                st.reached = self.swept(st);
                if let Some(i) = st.reached {
                    self.go_to(st, cx, i, true);
                }
                cx.request_frame();
            }
        }
    }

    fn pointer_up(&mut self, st: &mut ListState, cx: &mut EventCx<S>, p: &PointerEvent) {
        cx.request_frame();
        (st.glow, st.band) = (None, None);
        if let Some(s) = &mut st.swipe {
            // Any click puts the row back, whether or not it hit a button.
            s.raw = 0.0;
            if let Some(a) = s.pressed.take().and_then(|i| self.actions.get(i)?.action.clone()) {
                cx.emit(&a);
            }
        } else if let Some(d) = st.drag.take() {
            self.drop_row(st, cx, d);
        } else if st.sweep.take().is_some() {
            st.press = None;
        } else if let Some(press) = st.press.take() {
            let i = press.index;
            if st.row_at(p.pos - cx.bounds().origin()) != Some(i) || !cx.bounds().contains(p.pos) {
                return;
            }
            let single = self.list.picker.is_none();
            if (press.at.touch && !single) || (press.collapse && press.at.clicks < 2) {
                self.go_to(st, cx, i, false);
            }
            if single {
                (st.cursor, st.cursor_key) = (Some(i), None);
            }
            if press.at.touch || single || press.at.clicks == 2 {
                self.activate(cx, i);
            }
        }
    }

    fn drop_row(&mut self, st: &mut ListState, cx: &mut EventCx<S>, d: Drag) {
        let Drag { from, to, .. } = d;
        let base = (st.first_top + self.list.inset.top as f64 - st.scroll.position()) as f32;
        let x = self.list.inset.left - st.scroll.offset.x;
        if let Some(row) = from.checked_sub(st.start).and_then(|k| st.rows.get_mut(k)) {
            let v = st.trace.velocity(cx.now());
            row.dx.snap(row.drawn_x - x - row.x);
            row.dy.snap(row.drawn - base - row.top);
            row.dx.set_velocity(if self.list.cells.is_some() { v.x } else { 0.0 });
            row.dy.set_velocity(v.y);
        }
        if from == to {
            return;
        }
        self.reorder(st, cx, Reorder { from, to });
    }
    fn reorder(&mut self, st: &mut ListState, cx: &mut EventCx<S>, r: Reorder) {
        let Some(f) = &self.list.on_reorder else { return };
        if self.list.key.is_none() {
            // Without keys, rows are known by their index.
            for (k, row) in st.rows.iter_mut().enumerate() {
                let key = r.map(st.start + k) as u64;
                if st.lifted == Some(row.key) && st.start + k == r.from {
                    st.lifted = Some(key);
                }
                row.key = key;
            }
            st.moved = true;
        }
        (st.cursor, st.pivot, st.cursor_key) = (Some(r.to), Some(r.to), None);
        cx.change(f, r);
    }

    fn key_down(&mut self, st: &mut ListState, cx: &mut EventCx<S>, k: &KeyEvent) {
        let n = self.list.count;
        if n == 0 {
            return;
        }
        if st.drag.is_some() && k.is(NamedKey::Escape) {
            if let Some(d) = st.drag.take() {
                let from = d.from;
                self.drop_row(st, cx, Drag { to: from, ..d });
            }
            cx.request_frame();
            return cx.stop();
        }
        if !cx.is_focused() || !self.interactive() {
            // A control inside a row has the focus.
            return;
        }
        if matches!(k.key, crate::Key::Named(_)) {
            self.find_cursor(st, cx.app);
        }
        if let (Some(hook), Some(i)) = (&self.list.on_key, st.cursor) {
            match hook(cx.app, i, k, &mut Cx { core: cx.core }) {
                KeyReply::Ignored => {}
                KeyReply::Handled => {
                    cx.core.changed = true;
                    cx.request_rebuild();
                    return cx.stop();
                }
                KeyReply::Select(i) => {
                    self.move_to(st, cx, i.min(n - 1), false);
                    return cx.stop();
                }
            }
        }
        if let Some(row) = st.cursor.and_then(|i| i.checked_sub(st.start))
            && (k.is(NamedKey::ContextMenu) || (k.is(NamedKey::F10) && k.mods == Modifiers::SHIFT))
        {
            // The row may have a menu of its own.
            return cx.offer_key(row, k);
        }
        let multiple = self.is_multiple();
        let plain = !(k.mods.ctrl || k.mods.alt || k.mods.meta);
        if let Some(words) = &self.list.words
            && let Some(typed) = k.text.as_deref().filter(|t| plain && !t.contains(char::is_control))
            && (!k.is(NamedKey::Space) || st.typed.is_typing(cx.now()))
        {
            self.find_cursor(st, cx.app);
            let (now, app) = (cx.now(), &*cx.app);
            if let Some(i) = st.typed.find(typed, now, st.cursor, n, |i| Some(words(app, i))) {
                self.move_to(st, cx, i, false);
            }
            return cx.stop();
        }
        let crate::Key::Named(named) = &k.key else {
            if multiple && matches!(&k.key, crate::Key::Character(c) if c.eq_ignore_ascii_case("a")) && k.mods.command()
            {
                self.select(cx, Selection::all(n));
                cx.stop();
            }
            return;
        };
        let cursor = st.cursor;
        // Without a current row, the first press chooses the first one on screen.
        let first = st.heights.index_at(st.scroll.position());
        // What a search has found is looked through from the top.
        let resume = st.resume.filter(|_| cursor.is_none() && !cx.core.leaves_search);
        let by = Way::of(*named, self.list.cells.is_some());
        let up_or_down = matches!(by, Some(Way::Line(_))) || matches!(named, NamedKey::PageUp | NamedKey::PageDown);
        let next = match named {
            // The usual way on Windows and Linux to select rows that are not next to each other.
            _ if multiple
                && k.mods == Modifiers::COMMAND
                && !cfg!(target_os = "macos")
                && (*named == NamedKey::Space || by.is_some()) =>
            {
                if let Some(i) = cursor {
                    if let Some(by) = by {
                        let to = self.next_to(st, cx.app, i, by);
                        (st.cursor, st.pivot, st.cursor_key, st.roams) = (Some(to), Some(to), None, true);
                        self.show(st, cx, to);
                    } else {
                        self.toggle(st, cx, i, false);
                    }
                    cx.request_frame();
                }
                return cx.stop();
            }
            _ if by.is_some() && k.mods.alt && self.list.on_reorder.is_some() => {
                if let (Some(from), Some(by)) = (cursor, by) {
                    let to = self.next_to(st, cx.app, from, by);
                    if to != from {
                        self.reorder(st, cx, Reorder { from, to });
                        self.show(st, cx, to);
                    }
                }
                return cx.stop();
            }
            _ if !plain => return,
            NamedKey::Home => 0,
            NamedKey::End => n - 1,
            NamedKey::PageUp => self.a_page_from(st, cx.app, cursor.unwrap_or(first), -1),
            NamedKey::PageDown => self.a_page_from(st, cx.app, cursor.unwrap_or(first), 1),
            NamedKey::Enter | NamedKey::Space => {
                let Some(i) = cursor else { return };
                if *named == NamedKey::Space && self.list.picker.is_some() && !self.is_selected(cx.app, i) {
                    self.go_to(st, cx, i, false);
                } else if self.list.on_activate.is_some() && !k.repeat {
                    self.activate(cx, i);
                } else {
                    return;
                }
                return cx.stop();
            }
            NamedKey::Delete | NamedKey::Backspace => {
                if let Some(f) = &self.list.on_delete {
                    st.deleting = true;
                    cx.emit(f);
                    cx.stop();
                }
                return;
            }
            _ => match (by, resume) {
                (None, _) => return,
                // This is what comes after the one that was removed.
                (Some(Way::Line(1) | Way::Item(1)), Some(i)) => i.min(n - 1),
                (Some(by), _) => cursor.or(resume).map_or(first, |i| self.next_to(st, cx.app, i, by)),
            },
        };
        let column = up_or_down.then(|| self.column(st, cx.app, cursor.unwrap_or(next)));
        self.move_to(st, cx, next, k.mods.shift);
        st.column = column;
        cx.stop();
    }
    /// Scrolls by keyboard, unless the keys are for choosing rows.
    fn step(&self, st: &mut ListState, cx: &mut EventCx<S>, s: ScrollStep) {
        let n = self.list.count;
        if n == 0 || cx.is_focused() && self.interactive() {
            return;
        }
        // Rows that were never seen may not be as high as they are thought to be, so the ends
        // are places in the list and not offsets.
        st.goal = match s {
            ScrollStep::Start => Some((0, Goal::Top)),
            ScrollStep::End => Some((n - 1, Goal::Bottom)),
            _ => None,
        };
        if st.goal.is_some() {
            st.gliding = false;
            cx.request_layout();
        } else if !st.scroll.step(s, self.list.inset) {
            return;
        }
        cx.request_frame();
        cx.stop();
    }
    fn move_to(&self, st: &mut ListState, cx: &mut EventCx<S>, i: usize, extend: bool) {
        self.go_to(st, cx, i, extend);
        self.show(st, cx, i);
    }
    fn show(&self, st: &mut ListState, cx: &mut EventCx<S>, i: usize) {
        (st.goal, st.gliding) = (Some((i, Goal::Nearest)), false);
        cx.request_layout();
    }

    /// Returns whether a horizontal gesture on a row used the event.
    fn swipe(&mut self, st: &mut ListState, cx: &mut EventCx<S>, w: &WheelEvent) -> bool {
        let Some(actions) = self.list.swipe.as_ref().filter(|_| self.list.cells.is_none()) else { return false };
        let (now, width) = (cx.now(), cx.bounds().w);
        if w.phase == WheelPhase::Began {
            let row = st.row_at(w.pos - cx.bounds().origin());
            // A swipe that continues on the same row picks it up where it is.
            if let Some(s) = &mut st.swipe
                && row.and_then(|i| i.checked_sub(st.start)).is_none_or(|k| st.rows[k].key != s.key)
            {
                s.raw = 0.0;
                cx.request_frame();
                return false;
            }
            let sideways = w.delta.x.abs() > w.delta.y.abs();
            // Not while a button holds a row.
            let Some(i) = row.filter(|_| sideways && st.press.is_none() && st.drag.is_none()) else { return false };
            let key = self.key(cx.app, i);
            if st.swipe.is_none() {
                // There is nothing on the other side, but maybe around the list.
                if w.delta.x > 0.0 {
                    return false;
                }
                self.actions = actions(cx.app, i);
                if self.actions.is_empty() {
                    return false;
                }
                st.swipe = Some(Swipe {
                    key,
                    x: Animated::new(0.0),
                    held: false,
                    raw: 0.0,
                    velocity: 0.0,
                    last: now,
                    pressed: None,
                    full: Animated::new(0.0),
                    color: self.actions[0].color,
                });
            }
            if let Some(s) = &mut st.swipe {
                let x = s.x.value();
                s.raw = if x > 0.0 { unrubber(x, Swipe::SLACK) } else { x };
                (s.held, s.velocity, s.last) = (true, 0.0, now);
            }
            // The list had already been told that a gesture started.
            let end = WheelEvent { delta: Point::ZERO, phase: WheelPhase::Ended, ..*w };
            st.scroll.wheel(&end, true, true, now);
            return true;
        }
        let Some(s) = st.swipe.as_mut().filter(|s| s.held) else { return false };
        cx.request_frame();
        match w.phase {
            WheelPhase::Ended => {
                s.held = false;
                let v = if w.delta.x != 0.0 { w.delta.x } else { s.velocity };
                if s.raw < 0.0 {
                    s.x.set_velocity(v);
                }
                let open = Swipe::BUTTON * self.actions.len() as f32;
                if -s.raw > width * 0.6 {
                    s.raw = -width;
                    if let Some(a) = self.actions.first().and_then(|a| a.action.clone()) {
                        cx.emit(&a);
                    }
                } else if v < -300.0 || (-s.raw > open * 0.5 && v < 300.0) {
                    s.raw = -open;
                } else {
                    s.raw = 0.0;
                }
            }
            _ => {
                let dt = (now - s.last).clamp(0.002, 0.1) as f32;
                s.last = now;
                s.velocity += (w.delta.x / dt - s.velocity) * (1.0 - (-dt / 0.03).exp());
                s.raw = (s.raw + w.delta.x).max(-width);
            }
        }
        true
    }

    // ---- drawing -----------------------------------------------------------------

    /// Scrolls while a row is dragged or rows are selected near an edge.
    fn auto_scroll(&self, st: &mut ListState, cx: &mut PaintCx<S>, dt: f32) {
        const ZONE: f32 = 40.0;
        let Some(y) = st.drag.as_ref().map(|d| d.now).or(st.sweep).map(|p| p.y) else { return };
        let (top, bottom) = (self.list.inset.top + ZONE, st.scroll.viewport.h - self.list.inset.bottom - ZONE);
        let over = if y < top { y - top } else { (y - bottom).max(0.0) };
        // All rows from the dragged one to here exist, so do not go too far.
        let range = st.range();
        let too_far = |d: &Drag| if over < 0.0 { d.from > range.start + 400 } else { d.from + 400 < range.end };
        if over == 0.0 || st.drag.as_ref().is_some_and(too_far) {
            return;
        }
        let y = st.scroll.offset.y + over.clamp(-ZONE, ZONE) * 14.0 * dt;
        let to = st.scroll.clamp(pt(st.scroll.offset.x, y));
        if to != st.scroll.offset {
            st.scroll.offset = to;
            cx.request_frame();
        }
    }

    /// Finds where the dragged row would go and returns its position.
    fn drag_target(&self, st: &mut ListState, x: f32, base: f32) -> Option<Point> {
        if self.list.cells.is_some() {
            return self.drag_target_of_cell(st, x, base);
        }
        let start = st.start;
        let view = st.scroll.viewport.h;
        let d = st.drag.as_mut()?;
        let (h, lead) = st.rows.get(d.from.checked_sub(start)?).map(|r| (r.h, r.lead))?;
        let y = (d.start.y + catch_up(d.now.y - d.start.y, d.slack.y) - d.grab.y).clamp(-h * 0.5, view - h * 0.5);
        d.to = d.from;
        for (k, r) in st.rows.iter().enumerate() {
            let (i, middle) = (start + k, base + r.top + (r.lead + r.h) / 2.0);
            if i > d.from && y + h > middle {
                d.to = i;
            } else if i < d.from && y + lead < middle {
                d.to = d.to.min(i);
            }
        }
        Some(pt(x, y))
    }

    fn paint_row(&self, st: &mut ListState, cx: &mut PaintCx<S>, k: usize, lift: f32) {
        let list = &self.list;
        let r = cx.bounds();
        let (i, row) = (st.start + k, &st.rows[k]);
        let (x, y, h, key) = (row.drawn_x, row.drawn + row.lead, row.own(), row.key);
        let begins = |k: usize| st.rows.get(k).is_some_and(|r| r.title().is_some());
        let (first, last) = (begins(k), begins(k + 1));
        let area = rect(r.x + x, r.y + y, cx.child_bounds(k).w, h);
        let frame = list.cells.map(|c| c.frame(list.inset));
        let mark = frame.map_or(area.expand_xy(-MARGIN, 0.0), |f| area.expand(f));
        let c = cx.theme().colors.clone();
        let fade = row.fade.value();
        cx.children[k].node.faint = fade < FAINT;
        cx.scene.push_opacity(fade);

        let slide = self.paint_swipe(st, cx, key, area);
        let mark = mark.translate(pt(slide, 0.0));
        let is_selected = |k: Option<usize>| k.and_then(|k| st.rows.get(k)).is_some_and(|r| r.selected);
        let selected = is_selected(Some(k));
        let above = frame.is_none() && !first && is_selected(k.checked_sub(1));
        let below = frame.is_none() && !last && is_selected(Some(k + 1));
        // It has to cover other rows as soon as it can touch them.
        let solid = (lift * 4.0).min(1.0);
        if lift > 0.0 {
            let dark = cx.theme().is_dark();
            cx.scene.push_transform(1.0 + 0.015 * lift, area.center(), Point::ZERO);
            cx.scene.shadow(
                mark,
                RADIUS,
                14.0,
                pt(0.0, 5.0),
                Color::black((if dark { 0.45 } else { 0.16 }) * lift),
                true,
            );
            cx.scene.fill(mark, RADIUS, if dark { c.raised } else { c.surface }.fade(solid));
        }
        if selected {
            // Neighbouring selected rows form one shape.
            let corner = |joined: bool| if joined { RADIUS * solid } else { RADIUS };
            let (t, b) = (corner(above), corner(below));
            let color = if cx.is_focused() { cx.theme().fill_color(cx.env().tint).0 } else { c.fill };
            cx.scene.fill(mark, Corners::new(t, t, b, b), color);
        } else if list.zebra && i % 2 == 1 && solid < 1.0 {
            cx.scene.fill(mark, RADIUS, c.tertiary_fill.fade(0.6 * (1.0 - solid)));
        }
        if st.glow == Some(key) || st.glow_alpha.value() > 0.0 && st.last_glow == Some(key) {
            cx.scene.fill(mark, RADIUS, c.fill.fade(0.7 * st.glow_alpha.value()));
        }
        if st.cursor == Some(i) && (!selected || st.roams) && cx.is_focus_visible() {
            let ink = if selected { cx.theme().fill_color(cx.env().tint).1.fade(0.7) } else { cx.env().ring() };
            cx.scene.stroke(mark.expand(if selected { -2.0 } else { 0.0 }).expand_xy(0.0, -1.0), RADIUS, 2.0, ink);
        }
        if list.separators && frame.is_none() && i + 1 < list.count && !last && !selected && !below && solid < 1.0 {
            let px = 1.0 / cx.scale_factor();
            let inset = st.rows[k].text_inset.unwrap_or(14.0);
            let line = rect(area.x + inset + slide, area.bottom() - px, area.w - inset - 14.0, px);
            cx.scene.fill(line, 0.0, c.separator.fade(1.0 - solid));
        }
        cx.place_child(k, pt(x + slide, y));
        cx.paint_child(k);
        if selected && frame.is_some_and(|f| f < FRAME) {
            // There is no space to see it behind something like a photo.
            let color = cx.theme().fill_color(cx.env().tint).0;
            cx.scene.stroke(area, 4.0, 3.0, if cx.is_focused() { color } else { c.tertiary_label });
        }
        if lift > 0.0 {
            cx.scene.pop_transform();
        }
        cx.scene.pop_opacity();
    }

    /// Where titles stay, from the top of the list.
    fn pin(&self) -> f32 {
        self.list.lead.as_ref().map_or(self.top, Lead::pinned)
    }
    fn paint_title(&self, cx: &mut PaintCx<S>, title: &str, x: f32, y: f32) {
        let r = cx.bounds();
        let style = cx.theme().typography.subheadline.clone().weight(650.0);
        let indent = if self.list.cells.is_some() { 0.0 } else { 14.0 };
        let t = cx.text(title, &style, TextOptions::single_line((r.w - x - 2.0 * indent).max(0.0)));
        let at = pt(r.x + x + indent, r.y + y + ((TITLE - t.size().h) / 2.0).round() + 2.0);
        cx.scene.text(&t, at, cx.theme().colors.secondary_label);
    }
    /// Draws the titles of sections above their first rows, except for the one that has
    /// reached the top.
    fn paint_titles(&self, st: &ListState, cx: &mut PaintCx<S>, base: f32, x: f32) {
        for (k, r) in st.rows.iter().enumerate() {
            let Some(title) = r.title().filter(|_| st.pinned.is_none_or(|p| p.0 != k)) else { continue };
            // It stays while its first row is dragged away.
            let stays = st.lifted == Some(r.key) || self.list.cells.is_some() && st.drag.is_some();
            let y = cx.to_pixels(base + r.top + if stays { 0.0 } else { r.title_dy() });
            if y > self.pin() - 1.0 && y < cx.bounds().h {
                cx.scene.push_opacity(r.fade.value());
                self.paint_title(cx, title, x, y);
                cx.scene.pop_opacity();
            }
        }
    }
    fn pinned(&self, st: &ListState, base: f32) -> Option<(usize, f32)> {
        self.list.section.as_ref()?;
        let top = self.pin();
        let at = |r: &Row| base + r.top + r.title_dy();
        // Between two rows of a section as well, whichever side rounding puts them on.
        let k = st.rows.iter().position(|r| at(r) + r.h > top + 0.01)?;
        if st.rows[k].title().is_some() && at(&st.rows[k]) > top - 0.01 {
            return None;
        }
        // The next title pushes this one out.
        let next = st.rows[k + 1..].iter().find(|r| r.title().is_some());
        Some((k, next.map_or(top, |r| top.min(at(r) - TITLE))))
    }
    /// Draws the title of the section that scrolls past.
    fn paint_pinned(&self, st: &ListState, cx: &mut PaintCx<S>, x: f32) {
        let Some((k, y)) = st.pinned else { return };
        let Some((title, _)) = &st.rows[k].section else { return };
        let (r, top, y) = (cx.bounds(), self.pin(), cx.to_pixels(y));
        cx.scene.push_clip(rect(r.x, r.y + top, r.w, (r.h - top).max(0.0)), 0.0);
        if !cx.env().on_glass {
            let c = cx.theme().colors.background;
            let c = c.alpha(if cx.theme().reduce_transparency { 1.0 } else { 0.94 });
            let h = TITLE - 4.0;
            cx.scene.fill(rect(r.x, r.y + y, r.w, h), 0.0, c);
            cx.scene.fill(rect(r.x, r.y + y + h, r.w, 10.0), 0.0, crate::Gradient::vertical(&[c, c.alpha(0.0)]));
        }
        self.paint_title(cx, title, x, y);
        cx.scene.pop_clip();
    }

    /// Draws the actions next to a row that has been swiped, and returns how far the row
    /// has moved.
    fn paint_swipe(&self, st: &mut ListState, cx: &mut PaintCx<S>, key: u64, area: Rect) -> f32 {
        let Some(s) = st.swipe.as_mut().filter(|s| s.key == key) else { return 0.0 };
        let target = if s.raw > 0.0 { rubber(s.raw, Swipe::SLACK) } else { s.raw };
        if s.held {
            s.x.snap(target);
        } else {
            cx.animate(&mut s.x, target, Spring::SNAPPY);
        }
        cx.animate(&mut s.full, (-s.raw > area.w * 0.6) as u8 as f32, Spring::SNAPPY);
        let x = cx.to_pixels(s.x.value());
        let row = rect(area.x, area.y, cx.bounds().w, area.h);
        for (i, (b, a)) in s.buttons(row, self.actions.len()).zip(&self.actions).enumerate() {
            let shown = (b.w / 44.0).clamp(0.0, 1.0);
            if shown <= 0.05 {
                continue;
            }
            let (color, ink) = cx.theme().fill_color(a.color.get(cx.env()));
            let color = if s.pressed == Some(i) { color.darken(0.12) } else { color };
            cx.scene.push_opacity(shown);
            cx.scene.fill(b, (b.h / 2.0).min(16.0), color);
            let tall = b.h >= 40.0 && b.w >= Swipe::BUTTON * 0.7;
            let icon_y = b.center().y - if tall { 7.0 } else { 0.0 };
            cx.scene.icon(a.icon, Rect::from_center_size(pt(b.center().x, icon_y), Size::square(17.0)), 2.1, ink);
            if tall {
                let style = cx.theme().typography.caption.clone().size(10.0);
                let t = cx.text(&a.label, &style, TextOptions::single_line(b.w - 8.0));
                cx.scene.text(&t, pt(b.center().x - t.size().w / 2.0, icon_y + 10.0), ink);
            }
            cx.scene.pop_opacity();
        }
        x
    }
}

impl<S: 'static> Widget<S> for ListBox<S> {
    type State = ListState;

    fn build(&mut self, st: &mut ListState, cx: &mut BuildCx<S>) {
        st.before = Some(Box::new(cx.take_previous()));
    }
    fn layout(&mut self, st: &mut ListState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        st.scroll.tick(cx.now());
        if let Some(l) = &self.list.lead {
            self.top = l.top();
        }
        self.list.inset.top = self.top + st.scroll.set_refresh(self.list.refresh.as_ref());
        let old_count = st.heights.len();
        let old_start = st.start;
        if cx.is_disabled() {
            // Nothing tells a disabled list when the pointer goes up.
            (st.press, st.glow, st.drag, st.sweep, st.band) = (None, None, None, None, None);
            st.scroll.let_go();
        }
        let old = (!self.ready).then(|| self.refresh(st, cx.app()));

        let (n, inset) = (self.list.count, self.list.inset);
        if st.deleting && n < old_count {
            st.deleting = false;
            self.select_neighbour(st, cx);
        }
        let window = cx.window_size();
        let room = c.biggest_or(window);
        let visible_w = (room.w - inset.horizontal()).max(0.0);
        let row_w = self.list.wide.as_ref().map_or(visible_w, |w| (w.fit)(visible_w).max(visible_w));
        let rc = Constraints::new(size(row_w, 0.0), size(row_w, f32::INFINITY));

        let mut at = st.scroll.position();
        if !st.scroll.is_moving() {
            at = at.clamp(0.0, self.max_position(st, st.scroll.viewport.h.min(room.h)));
        }
        let app = cx.app();
        let anchor = |st: &ListState, at: f64| {
            // The row that begins here, even if the position is off by a rounding error.
            let i = self.line(st, app, st.heights.index_at(at + 0.5)).start;
            (i, st.heights.top(i))
        };
        let flows = self.fit_cells(st, cx, visible_w, &mut at);
        let mut fixed = anchor(st, at);
        self.measure(st, cx, 0..st.rows.len(), rc);
        st.heights.update_estimate();

        let height = |st: &ListState| {
            let content = (self.total(st) + inset.vertical() as f64).min(room.h as f64) as f32;
            c.clamp(size(room.w, content))
        };
        if st.gliding && !st.scroll.is_moving() {
            st.goal = None;
        }
        if n > 0 {
            if let Some(h) = &self.list.handle
                && let Some(r) = h.0.request.take()
            {
                (st.goal, st.gliding) = (Some(r), false);
            }
            let view = height(st).h;
            let leaves = st.goal.is_some() && !st.gliding;
            let follows = self.list.from_end && st.at_end && !leaves && !st.scroll.is_held();
            if self.list.from_end && old_count == 0 {
                (st.goal, st.gliding) = (Some((n - 1, Goal::Jump)), false);
            } else if follows {
                let end = self.max_position(st, view);
                if st.scroll.viewport.h != view && st.goal.is_none() {
                    at = end;
                    fixed = anchor(st, at);
                } else if end > at + 1.0 && st.goal.is_none_or(|g| g.0 != n - 1) {
                    self.follow(st, cx.app(), at, view);
                }
            }
            // There may be fewer rows than when it was set.
            st.goal.iter_mut().for_each(|g| g.0 = g.0.min(n - 1));
            if let Some((i, Goal::Nearest)) = st.goal.filter(|_| !st.gliding) {
                // Relative to where an earlier request is still heading.
                let dest = st.scroll.destination();
                let (top, h) = self.line_place(st, app, i);
                let end = dest + (view - inset.vertical()) as f64;
                let hidden = top - (self.covered(st, app, i) as f64) < dest;
                st.goal = Some((i, if hidden { Goal::Top } else { Goal::Bottom }));
                if !hidden && top + h as f64 <= end {
                    st.goal = None;
                }
            }
            if let Some((i, goal)) = st.goal.filter(|_| !st.gliding) {
                let to = self.goal_position(st, cx.app(), (i, goal), view);
                let far = (to - at).abs() > view as f64 * 2.5;
                if goal == Goal::Jump || far {
                    // Glide over the last bit only; nobody can follow more than that.
                    let short = if goal == Goal::Jump { 0.0 } else { view as f64 * (to - at).signum() };
                    st.scroll.jump_to(st.scroll.offset);
                    at = to - short;
                    fixed =
                        anchor(st, if goal == Goal::Jump { st.heights.top(self.line(st, app, i).start) } else { at });
                    st.step = 0.0;
                }
            }
            at = self.cover(st, cx, rc, view, at, fixed);
            if let Some((i, Goal::Jump)) = st.goal {
                st.goal = None;
                let to = self.goal_position(st, cx.app(), (i, Goal::Jump), view);
                let fixed = anchor(st, to);
                at = self.cover(st, cx, rc, view, to, fixed);
            }
            if follows && st.goal.is_none() && self.max_position(st, view) > at + 1.0 {
                // The last rows have become taller.
                self.follow(st, cx.app(), at, view);
            }
        } else {
            cx.set_children(Vec::new());
            (st.start, st.goal) = (0, None);
            st.rows.clear();
        }

        let own = height(st);
        let total = self.total(st) + inset.vertical() as f64;
        st.place(at, total, own, row_w + inset.horizontal());
        st.first_top = st.heights.top(st.start);
        let (mut top, mut line) = (0.0, 0.0);
        for r in &mut st.rows {
            if r.column == 0 {
                top += std::mem::replace(&mut line, r.h);
            }
            r.top = top;
        }
        if let Some(g) = st.goal {
            // Rows on the way may have changed where the goal is.
            let to = self.goal_position(st, cx.app(), g, own.h) - (st.scroll.position() - st.scroll.offset.y as f64);
            let to = pt(st.scroll.offset.x, to as f32);
            if cx.theme().reduce_motion {
                st.scroll.jump_to(to)
            } else {
                st.scroll.scroll_to(to)
            }
            st.gliding = true;
        }
        if let Some(old) = old {
            let moved = std::mem::take(&mut st.moved) || self.list.key.is_some() || flows;
            self.animate_changes(st, cx, old, old_start, old_count, moved);
            st.before = None;
            if let Some(s) = &st.swipe {
                match st.rows.iter().position(|r| r.key == s.key) {
                    Some(k) => {
                        self.actions = self.list.swipe.as_ref().map_or(Vec::new(), |f| f(cx.app(), st.start + k));
                    }
                    None => st.swipe = None,
                }
            }
        } else if flows {
            let base = (st.first_top + inset.top as f64 - st.scroll.position()) as f32;
            for r in &mut st.rows {
                if r.drawn.is_nan() {
                    r.fade.snap(0.0);
                } else {
                    r.depart(inset.left - st.scroll.offset.x, base, own.h);
                }
            }
        }
        st.kept = st.kept.map(|k| (k.0, st.scroll.position()));
        if let Some(Picker { chosen: Chosen::Keys { count: 1, .. }, .. }) = &self.list.picker
            && !st.cursor.is_some_and(|i| self.is_selected(cx.app(), i))
            && let Some(k) = st.rows.iter().position(|r| r.selected)
        {
            st.cursor = Some(st.start + k);
            st.pivot = st.cursor;
        }
        st.cursor_key = st.cursor.map(|i| self.key(cx.app(), i));
        st.pivot_key = st.pivot.map(|i| (i, self.key(cx.app(), i)));
        st.goal_key = st.goal.map(|g| (g.0, self.key(cx.app(), g.0)));
        st.active = st.cursor.filter(|i| st.range().contains(i)).map(|i| cx.children[i - st.start].node.id);
        // Drawing places the rows again, but the pointer looks for them before that.
        let base = (st.first_top + inset.top as f64 - st.scroll.position()) as f32;
        for (k, r) in st.rows.iter().enumerate() {
            let x = inset.left - st.scroll.offset.x + r.x + r.dx.value();
            cx.place_child(k, pt(x, base + r.top + r.dy.value() + r.lead));
        }

        own
    }

    fn paint(&mut self, st: &mut ListState, cx: &mut PaintCx<S>) {
        let now = cx.now();
        let dt = (now - st.last_frame).clamp(0.0, 0.05) as f32;
        st.last_frame = now;
        if st.scroll.tick(now) {
            cx.request_frame();
        } else if !st.scroll.is_moving() {
            st.scroll.offset = st.scroll.clamp(st.scroll.offset);
        }
        // Holding a finger still picks up a row.
        if let Some(p) = st.press.as_ref().filter(|p| p.at.touch && self.list.on_reorder.is_some()) {
            let left = p.since + 0.4 - now;
            if left <= 0.0 {
                st.lift();
                cx.core.capture_locked = true;
            } else {
                cx.wake_after(left);
            }
        }
        self.auto_scroll(st, cx, dt);
        if let Some(w) = self.list.wide.as_ref().filter(|w| w.push.get() != 0.0) {
            let to = st.scroll.clamp(st.scroll.offset + pt(w.push.get() * dt, 0.0));
            // Without time passed, it is only about to move.
            if to != st.scroll.offset || dt == 0.0 {
                st.scroll.offset = to;
                cx.request_frame();
            }
        }

        let (r, inset, k) = (cx.bounds(), self.list.inset, cx.scale_factor());
        let at = st.scroll.position();
        st.step = (at - st.last_position).clamp(-3000.0, 3000.0) as f32;
        st.last_position = at;
        let fast = st.scroll.is_moving() && st.step.abs() > r.h * 0.4;
        if fast || st.needs_layout(self.list.count, inset, st.margin(r.h)) {
            cx.request_layout();
        }
        // Whole device pixels keep text sharp while it rests. Positions are often halfway
        // between two, and must not go to the other one with the next rounding error.
        let snap = |v: f32| (v * k + 0.01).round() / k;
        let base = (st.first_top + inset.top as f64 - at) as f32;
        let x = snap(inset.left - st.scroll.offset.x);
        if let Some(w) = &self.list.wide {
            w.offset.set(st.scroll.offset);
        }

        let held = self.drag_target(st, x, base);
        let drag = st.drag.as_ref().map(|d| (d.from, d.to, st.row(d.from).map_or(0.0, Row::own)));
        let lift = cx.animate(&mut st.lift, held.is_some() as u8 as f32, Spring::SNAPPY).max(0.0);
        if held.is_none() && lift <= 0.0 {
            st.lifted = None;
        }
        let glow = cx.animate(&mut st.glow_alpha, st.glow.is_some() as u8 as f32, Spring::QUICK);
        if st.glow.is_some() || glow <= 0.0 {
            st.last_glow = st.glow;
        }

        st.pinned = self.pinned(st, base);
        // On glass, nothing can cover the rows without being seen.
        let header = match st.pinned {
            _ if !cx.env().on_glass => 0.0,
            Some((_, y)) => (y + TITLE).min(r.h),
            None => self.list.header.min(r.h),
        };
        cx.scene.push_clip(rect(r.x, r.y + header, r.w, r.h - header), 0.0);
        if let Some(l) = &self.list.lead {
            l.paint(cx, at - (inset.top - self.top) as f64);
        }
        st.scroll.paint_refresh(cx, self.bar_inset().top);
        self.paint_gone(st, cx, at, x);
        let mut on_top = None;
        let (mut first, mut last) = (None, 0);
        for k in 0..st.rows.len() {
            let i = st.start + k;
            let aside = match drag {
                Some((from, to, h)) if i > from && i <= to => self.aside(st, k, k - 1, -h),
                Some((from, to, h)) if i < from && i >= to => self.aside(st, k, k + 1, h),
                _ => Point::ZERO,
            };
            let row = &mut st.rows[k];
            if self.list.cells.is_some() {
                cx.animate(&mut row.dx, aside.x, Spring::SNAPPY);
            }
            cx.animate(&mut row.dy, aside.y, Spring::SNAPPY);
            cx.fade(&mut row.fade, 1.0, Spring::SMOOTH);
            row.drawn = snap(base + row.top + row.dy.value());
            row.drawn_x = snap(x + row.x + row.dx.value());
            if let (Some(p), true) = (held, drag.is_some_and(|d| d.0 == i)) {
                (row.drawn_x, row.drawn) = (snap(p.x), snap(p.y));
            }
            let on_screen = row.drawn + row.h > 0.0 && row.drawn < r.h;
            if on_screen && row.drawn + row.h > inset.top {
                first.get_or_insert(i);
                last = i + 1;
            }
            if st.lifted == Some(row.key) {
                on_top = Some(k);
            } else if on_screen {
                self.paint_row(st, cx, k, 0.0);
            } else {
                // Not drawn, but the pointer must not find it where it was before.
                let at = pt(row.drawn_x, row.drawn + row.lead);
                cx.place_child(k, at);
                cx.children[k].position(r.origin());
            }
        }
        if let Some(k) = on_top {
            self.paint_row(st, cx, k, lift);
        }
        self.paint_titles(st, cx, base, x);
        let moved = match &st.band {
            Some(b) => b.at != at,
            None => self.swept(st) != st.reached,
        };
        self.paint_band(st, cx, x);
        if st.sweep.is_some() && moved {
            // The rows have moved beneath the pointer that selects them.
            cx.core.point_again = Some(cx.node.id);
        }
        cx.scene.pop_clip();

        if let Some(f) = &self.list.on_end
            && st.end_seen != Some(self.list.count)
            && at + r.h as f64 >= self.max_position(st, r.h)
        {
            st.end_seen = Some(self.list.count);
            let f = f.clone();
            cx.cx().after(0.0, move |s: &mut S, cx| f(s, cx));
        }
        if let Some(f) = &self.list.on_start
            && st.start_seen != Some(self.list.count)
            && at <= r.h as f64
        {
            st.start_seen = Some(self.list.count);
            let f = f.clone();
            cx.cx().after(0.0, move |s: &mut S, cx| f(s, cx));
        }
        // On its way to another row, it leaves the end.
        let to_end = st.goal.is_none_or(|g| g.0 + 1 == self.list.count);
        st.at_end = to_end && (at + 1.0 >= self.max_position(st, r.h) || st.at_end && st.goal.is_some());
        let first = first.unwrap_or(last);
        let key = |i: usize| st.row(i).map(|r| r.key);
        st.anchor = key(first).map(|k| (first, k, key(first + 1)));
        if let Some(h) = &self.list.handle {
            h.0.visible.set((first, last));
        }
        if st.swipe.as_ref().is_some_and(|s| !s.held && s.raw == 0.0 && s.x.is_settled()) {
            st.swipe = None;
        }
        st.scroll.paint_fades(cx, r, self.list.fades);
        self.paint_pinned(st, cx, x);
        if self.list.indicators {
            st.scroll.paint_bars(cx, r, self.bar_inset());
        }
        if (st.cursor.is_none() || !self.interactive()) && cx.is_focus_visible() {
            cx.scene.stroke(r.expand(-1.0), RADIUS, 2.0, cx.env().ring());
        }
    }

    fn event(&mut self, st: &mut ListState, cx: &mut EventCx<S>, e: &Event) {
        let r = cx.bounds();
        let inset = self.list.inset;
        match e {
            Event::Wheel(w) => {
                st.goal = None;
                if self.swipe(st, cx, w) {
                    // The end is of interest to others that saw the beginning.
                    if w.phase != WheelPhase::Ended {
                        cx.stop();
                    }
                } else if st.scroll.wheel(w, self.list.wide.is_some(), true, cx.now()) {
                    cx.request_frame();
                    cx.stop();
                }
                if let Some(r) = self.list.refresh.as_ref().filter(|_| st.scroll.takes_pull()) {
                    cx.emit(&r.run);
                }
            }
            Event::Scroll(s) => self.step(st, cx, *s),
            Event::ScrollIntoView(t) if !t.is_empty() && !cx.is_own_place(*t) => {
                let y = (t.y - r.y) as f64;
                let title = if self.list.section.is_some() { TITLE } else { 0.0 };
                let shown = t.y >= r.y + inset.top + title && t.bottom() <= r.bottom() - inset.bottom;
                if !shown {
                    let row = st.heights.index_at(st.scroll.position() + y - inset.top as f64 + 1.0);
                    self.show(st, cx, row);
                }
            }
            // Rows look different while the list has the focus.
            Event::FocusIn | Event::FocusOut => {
                // Back from being asked, whatever the answer was.
                st.deleting &= *e == Event::FocusOut;
                cx.request_rebuild()
            }
            _ if cx.is_disabled() => {}
            _ if self.list.indicators && st.scroll.bar_event(cx, e, r, self.bar_inset()) => {
                st.goal = None;
            }
            Event::PointerDown(p) if p.button == PointerButton::Primary => self.pointer_down(st, cx, p),
            Event::PointerDown(p) if p.button == PointerButton::Secondary => {
                // A context menu acts on the selection, so it should include this row.
                if self.list.picker.is_some()
                    && let Some(i) = st.row_at(p.pos - r.origin()).filter(|i| !self.is_selected(cx.app, *i))
                {
                    self.go_to(st, cx, i, false);
                }
            }
            Event::PointerMove(p) if cx.has_pointer() => self.pointer_move(st, cx, p),
            Event::PointerUp(p) if cx.has_pointer() => self.pointer_up(st, cx, p),
            Event::PointerCancel => {
                (st.press, st.glow, st.sweep, st.band) = (None, None, None, None);
                if let Some(d) = st.drag.take() {
                    let from = d.from;
                    self.drop_row(st, cx, Drag { to: from, ..d });
                }
                if let Some(s) = &mut st.swipe {
                    s.pressed = None;
                    if std::mem::take(&mut s.held) {
                        s.raw = 0.0;
                    }
                }
                cx.request_frame();
            }
            Event::KeyDown(k) => self.key_down(st, cx, k),
            _ => {}
        }
        if st.needs_layout(self.list.count, inset, 0.0) {
            cx.request_layout();
        }
    }

    fn access(&self, st: &ListState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(self.list.role, self.list.label.clone());
        n.set_size_of_set(self.list.count);
        if self.list.picker.as_ref().is_some_and(|p| p.multiple) {
            n.set_multiselectable();
        }
        if let Some(id) = st.active {
            n.set_active_descendant(accesskit::NodeId(id.0 as _));
        }
        n.set_scroll_y(st.scroll.position());
        n.set_scroll_y_min(0.0);
        n.set_scroll_y_max(self.max_position(st, st.scroll.viewport.h));
        let wide = st.scroll.max_offset().x;
        if wide > 0.0 {
            n.set_scroll_x(st.scroll.offset.x as f64);
            n.set_scroll_x_min(0.0);
            n.set_scroll_x_max(wide as f64);
        }
        if self.list.refresh.as_ref().is_some_and(|r| r.active) {
            n.set_busy();
        }
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.interactive()
    }
    fn follows_search(&self) -> bool {
        self.interactive()
    }
    fn focusable_alone(&self, st: &ListState, _: &Env) -> bool {
        st.scroll.max_offset().y > 0.0
    }
    fn clips(&self) -> bool {
        true
    }
    fn is_coasting(&self, st: &ListState) -> bool {
        st.scroll.is_coasting()
    }
}

/// Surrounds each row. Adapts colours to the selection and speaks for the row.
struct Shell<S: 'static> {
    index: usize,
    role: accesskit::Role,
    level: usize,
    expanded: Option<bool>,
    place: Option<(usize, usize)>,
    /// The title of the section that begins here.
    title: Option<String>,
    /// `None` if rows cannot be selected.
    selected: Option<bool>,
    focused: bool,
    select: Option<OnChange<S, Pick>>,
    activate: Option<OnChange<S, usize>>,
}
impl<S: 'static> Widget<S> for Shell<S> {
    type State = ();
    fn env(&self, env: &mut Env) {
        env.row = true;
        if self.focused && self.selected == Some(true) {
            env.foreground = Some(env.on_tint());
        }
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if *e != Event::Activate || cx.is_disabled() {
            return;
        }
        // The first activation selects, as a click does, and the next one opens.
        match (&self.select, &self.activate) {
            (Some(f), _) if self.selected == Some(false) => {
                cx.change(f, Pick::Rows((self.index..self.index + 1).into()))
            }
            (_, Some(f)) => cx.change(f, self.index),
            _ => {}
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(self.role, "");
        if let Some(t) = &self.title {
            n.set_description(t.clone());
        }
        if let Some(s) = self.selected {
            n.set_selected(s);
        }
        if self.role == accesskit::Role::Row {
            n.set_row_index(self.index);
        } else {
            n.set_position_in_set(self.place.map_or(self.index, |p| p.0));
        }
        if let Some((_, siblings)) = self.place {
            n.set_size_of_set(siblings);
            n.set_level(self.level);
        }
        if let Some(e) = self.expanded {
            n.set_expanded(e);
        }
        if self.select.is_some() || self.activate.is_some() {
            n.add_action(accesskit::Action::Click);
        }
        Some(n)
    }
}
