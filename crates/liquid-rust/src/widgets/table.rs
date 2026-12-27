//! Tables with sortable, resizable columns and as many rows as you like.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::list::{KeySelection, LIFT, ListSelection, PerRow, RowSpec, Wide};
use crate::{
    AccessCx, Align, Animated, Binding, BuildCx, Color, Constraints, Cursor, Cx, El, Env, Event, EventCx, Glass,
    GlassStyle, Insets, LayoutCx, LazyList, ListHandle, Menu, Modifiers, NamedKey, OnChange, PaintCx, Point,
    PointerButton, PointerEvent, PressState, Rect, Size, Spring, TextOptions, TextStyle, View, Widget, pt, rect, size,
};

const HEADER: f32 = 30.0;
/// Space on both sides of a cell's content.
const PAD: f32 = 8.0;
/// Space on both sides of all columns, which is where the row highlight starts.
const SIDE: f32 = 6.0;

/// The column a table is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TableSort {
    /// The index of the column, as it was when the table was created.
    pub column: usize,
    /// Whether the largest come first.
    pub descending: bool,
}

/// One column of a [`table`]. Create one with [`table_column`].
#[must_use]
pub struct TableColumn<S: 'static> {
    /// Which of the app's columns it is, wherever the user has moved it.
    index: usize,
    title: String,
    cell: PerRow<S, El<S>>,
    /// A fixed width, or a share of the free space.
    width: Option<f32>,
    share: f32,
    min: f32,
    align: Align,
    sortable: bool,
    resizable: bool,
}

/// `cell` builds the content for a row from the app's state, like the rows of a
/// [`lazy_list`](crate::lazy_list). Use [`single_line`](crate::Text::single_line) for
/// texts that should be shortened instead of wrapped.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { songs: Vec<Song> }
/// # struct Song { year: u32 }
/// # fn view(app: &App) -> TableColumn<App> {
/// table_column("Year", |app: &App, i| text(app.songs[i].year.to_string())).width(70.0).align(Align::End)
/// # }
/// ```
pub fn table_column<S: 'static, V: View<S>>(
    title: impl Into<String>,
    cell: impl Fn(&S, usize) -> V + 'static,
) -> TableColumn<S> {
    TableColumn {
        index: 0,
        title: title.into(),
        cell: Box::new(move |app, i| cell(app, i).el()),
        width: None,
        share: 1.0,
        min: 60.0,
        align: Align::Start,
        sortable: false,
        resizable: true,
    }
}
impl<S: 'static> TableColumn<S> {
    /// A width that does not depend on that of the table.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    /// The column's share of the space left by columns with a fixed width. The default
    /// is an equal share.
    pub fn flex(mut self, share: f32) -> Self {
        (self.width, self.share) = (None, share.max(0.01));
        self
    }
    /// The column does not get narrower than this; the table scrolls sideways instead.
    pub fn min_width(mut self, w: f32) -> Self {
        self.min = w.max(24.0);
        self
    }
    /// Where the title and cells sit in the column. Numbers read best at the end.
    pub fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
    /// Lets the user sort by this column. See [`Table::sort`].
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }
    /// Keeps the user from changing the width. Otherwise the line after the title can be
    /// dragged, and a double click on it makes the column as wide as its content.
    pub fn fixed(mut self) -> Self {
        self.resizable = false;
        self
    }
}

/// Rows of cells below a header that stays in view. Create one with [`table`].
#[must_use]
pub struct Table<S: 'static> {
    columns: Rc<Vec<TableColumn<S>>>,
    list: LazyList<S>,
    label: String,
    sort: Option<Binding<S, Option<TableSort>>>,
    order: Option<Binding<S, Vec<usize>>>,
    on_resize: Option<OnChange<S, (usize, f32)>>,
    menu: Option<RowMenu<S>>,
}
type RowMenu<S> = Rc<dyn Fn(&S, usize) -> Menu<S>>;

/// Creates a table with `count` rows, of which only the visible ones are created.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { files: Vec<File>, sort: Option<TableSort>, selected: Selection }
/// # struct File { name: String }
/// # impl File { fn size_text(&self) -> String { String::new() } }
/// # impl App { fn sort_files(&mut self) {} }
/// # fn view(app: &App) -> impl View<App> {
/// table(
///     [
///         table_column("Name", |app: &App, i| text(&app.files[i].name).single_line()).flex(2.0).sortable(),
///         table_column("Size", |app: &App, i| app.files[i].size_text()).width(90.0).align(Align::End).sortable(),
///     ],
///     app.files.len(),
/// )
/// .sort(bind!(app.sort).and_then(|app, _| app.sort_files()))
/// .selection(bind!(app.selected))
/// # }
/// ```
pub fn table<S: 'static>(columns: impl IntoIterator<Item = TableColumn<S>>, count: usize) -> Table<S> {
    let columns = columns.into_iter().enumerate().map(|(index, c)| TableColumn { index, ..c });
    Table {
        columns: Rc::new(columns.collect()),
        // The real row builder needs the table's state, so it is set in `build`.
        list: LazyList::from_spec(count, |_, _| RowSpec::row(().el())),
        label: String::new(),
        sort: None,
        order: None,
        on_resize: None,
        menu: None,
    }
}
impl<S: 'static> RowSpec<S> {
    fn row(el: El<S>) -> Self {
        RowSpec { el, role: accesskit::Role::Row, level: 0, expanded: None, place: None }
    }
}

impl<S: 'static> Table<S> {
    /// The column that rows are sorted by. Clicking the header of a column that is
    /// [`sortable`](TableColumn::sortable) changes it; the app then sorts its data, for
    /// example in [`Binding::and_then`].
    pub fn sort(mut self, b: impl Into<Binding<S, Option<TableSort>>>) -> Self {
        self.sort = Some(b.into());
        self
    }
    /// The order in which the columns are shown, by their index. The user changes it by
    /// dragging titles, on touch screens after holding them for a moment, or with Alt and an
    /// arrow key. Columns that are not in it come last, so an empty one is a good start.
    ///
    /// Nothing else has to know: [`sort`](Self::sort) and [`on_resize`](Self::on_resize) go on
    /// using the index that a column had when the table was created.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { names: Vec<String>, order: Vec<usize> }
    /// # fn view(app: &App) -> impl View<App> {
    /// # let columns = [table_column("Name", |app: &App, i| text(&app.names[i]))];
    /// table(columns, app.names.len()).order(bind!(app.order))
    /// # }
    /// ```
    pub fn order(mut self, b: impl Into<Binding<S, Vec<usize>>>) -> Self {
        self.order = Some(b.into());
        self
    }
    /// Runs `f` with a column's index and new width after the user has resized it, for
    /// apps that want to remember it.
    pub fn on_resize(mut self, f: impl Fn(&mut S, usize, f32, &mut Cx) + 'static) -> Self {
        self.on_resize = Some(Rc::new(move |s, (column, width), cx| f(s, column, width, cx)));
        self
    }
    /// Gives every other row a background, which helps the eye in wide tables.
    pub fn zebra(mut self) -> Self {
        self.list.zebra = true;
        self
    }
    /// What screen readers call the table.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// See [`LazyList::selection`].
    pub fn selection<T: ListSelection>(self, b: Binding<S, T>) -> Self {
        self.rows(|l| l.selection(b))
    }
    /// See [`LazyList::selection_by_key`]. The same rows stay selected when the table is
    /// sorted.
    pub fn selection_by_key<K: std::hash::Hash + 'static, T: KeySelection<K>>(
        self,
        key: impl Fn(&S, usize) -> K + 'static,
        b: Binding<S, T>,
    ) -> Self {
        self.rows(|l| l.selection_by_key(key, b))
    }
    /// See [`LazyList::on_activate`].
    pub fn on_activate(self, f: impl Fn(&mut S, usize, &mut Cx) + 'static) -> Self {
        self.rows(|l| l.on_activate(f))
    }
    /// A menu for each row, on a right click, a long press or the menu key. If the row is
    /// part of the selection, `menu` can offer something for all of it.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { songs: Vec<Song>, queue: Vec<u32> }
    /// # struct Song { id: u32 }
    /// # fn view(app: &App, songs: Table<App>) -> impl View<App> {
    /// songs.row_menu(|app: &App, i| {
    ///     let id = app.songs[i].id;
    ///     menu([menu_item("Add to queue").on_select(move |app: &mut App, _| app.queue.push(id))])
    /// })
    /// # }
    /// ```
    pub fn row_menu(mut self, menu: impl Fn(&S, usize) -> Menu<S> + 'static) -> Self {
        self.menu = Some(Rc::new(menu));
        self
    }
    /// See [`LazyList::type_to_select`].
    pub fn type_to_select(self, name: impl Fn(&S, usize) -> String + 'static) -> Self {
        self.rows(|l| l.type_to_select(name))
    }
    /// See [`LazyList::row_key`]. With it, sorting moves rows to their new place.
    pub fn row_key<K: std::hash::Hash>(self, f: impl Fn(&S, usize) -> K + 'static) -> Self {
        self.rows(|l| l.row_key(f))
    }
    /// See [`LazyList::handle`].
    pub fn handle(self, h: &ListHandle) -> Self {
        self.rows(|l| l.handle(h))
    }
    /// Gives access to everything else that a [`LazyList`] can do.
    pub fn rows(mut self, f: impl FnOnce(LazyList<S>) -> LazyList<S>) -> Self {
        self.list = f(self.list);
        self
    }
}
impl<S: 'static> View<S> for Table<S> {
    fn el(self) -> El<S> {
        let Table { columns, list, label, sort, order, on_resize, menu } = self;
        let count = list.count;
        El::new(TableBox { columns, list: Some(list), count, label, sort, order, on_resize, menu, top: 0.0 })
    }
}

/// Column widths and places, shared by the header and all rows. Everything is in the order
/// in which the columns are shown.
#[derive(Default)]
struct Widths {
    /// Set by the user.
    custom: RefCell<Vec<Option<f32>>>,
    /// `(position, width)` as laid out last.
    spans: RefCell<Vec<(f32, f32)>>,
    offset: Rc<Cell<Point>>,
    fitting: Cell<Option<Fitting>>,
    /// The index of each column.
    order: RefCell<Vec<usize>>,
    /// How far each column still is from its place, after the order has changed.
    shift: RefCell<Vec<Animated<f32>>>,
    carried: Cell<Option<Carried>>,
    /// The column that the user has moved last.
    moved: Cell<Option<usize>>,
    /// How far the carried title is from the place of its column.
    lead: RefCell<Animated<f32>>,
    /// Scrolls sideways while a title is held at an edge, in pixels per second.
    push: Rc<Cell<f32>>,
}
/// A title that the user moves to another place, or that is on its way there.
#[derive(Clone, Copy)]
struct Carried {
    column: usize,
    held: bool,
    /// The title's distance from the pointer, and where the pointer is.
    from: f32,
    at: f32,
}
/// A column whose line was double clicked. It goes back to the width that the app has
/// chosen, or becomes as wide as its content if it has that width already.
#[derive(Clone, Copy)]
struct Fitting {
    place: usize,
    /// Its width before.
    before: f32,
    /// The widest cell so far.
    cell: f32,
}
impl Widths {
    fn span(&self, i: usize) -> (f32, f32) {
        self.spans.borrow().get(i).copied().unwrap_or_default()
    }
    fn place(&self, column: usize) -> Option<usize> {
        self.order.borrow().iter().position(|c| *c == column)
    }
    fn held(&self) -> Option<Carried> {
        self.carried.get().filter(|c| c.held)
    }
    fn shift(&self, i: usize) -> f32 {
        self.shift.borrow().get(i).map_or(0.0, |s| s.value())
    }
    /// Changes the order. Columns go to their new place from where they are now.
    fn arrange(&self, order: Vec<usize>) {
        let from: Vec<_> = order.iter().map(|c| self.place(*c)).collect();
        let (mut custom, mut spans, mut shift) =
            (self.custom.borrow_mut(), self.spans.borrow_mut(), self.shift.borrow_mut());
        let mut x = SIDE;
        let (old, moved) = (spans.clone(), std::mem::take(&mut *shift));
        spans.clear();
        for p in &from {
            let (before, w) = p.and_then(|p| old.get(p)).copied().unwrap_or((x, 0.0));
            let on_the_way = p.and_then(|p| moved.get(p)).map_or(0.0, |s| s.value());
            shift.push(Animated::new(before + on_the_way - x));
            spans.push((x, w));
            x += w;
        }
        *custom = from.iter().map(|p| custom.get((*p)?).copied()?).collect();
        *self.order.borrow_mut() = order;
    }
    /// The order after moving the column at `from`.
    fn with(&self, from: usize, to: usize) -> Vec<usize> {
        let mut order = self.order.borrow().clone();
        let c = order.remove(from);
        order.insert(to, c);
        order
    }
    /// Lets the columns make way for the one that is held. Returns `true` if they have to.
    fn make_way(&self) -> bool {
        let Some(c) = self.held() else { return false };
        let Some(place) = self.place(c.column) else { return false };
        let left = c.at + c.from + self.offset.get().x;
        let right = left + self.span(place).1;
        let middle = |i: usize| self.span(i).0 + self.span(i).1 / 2.0;
        let mut to = place;
        while to + 1 < self.order.borrow().len() && right > middle(to + 1) {
            to += 1;
        }
        while to > 0 && to <= place && left < middle(to - 1) {
            to -= 1;
        }
        if to != place {
            self.arrange(self.with(place, to));
        }
        to != place
    }
    /// Distributes `room` and returns the width of all columns together.
    fn fit<S>(&self, columns: &[TableColumn<S>], room: f32) -> f32 {
        let mut custom = self.custom.borrow_mut();
        custom.resize(columns.len(), None);
        let mut widths: Vec<_> =
            columns.iter().zip(custom.iter()).map(|(c, w)| w.or(c.width).map(|w| w.max(c.min))).collect();
        let mut free = room - 2.0 * SIDE - widths.iter().flatten().sum::<f32>();
        // Columns whose share is below their minimum get the minimum, which leaves less
        // for the others, so look again until nothing changes.
        loop {
            let open = || columns.iter().enumerate().filter(|(i, _)| widths[*i].is_none());
            let shares: f32 = open().map(|(_, c)| c.share).sum();
            let short = open().find(|(_, c)| free * c.share / shares < c.min).map(|(i, c)| (i, c.min));
            if let Some((i, w)) = short {
                widths[i] = Some(w);
                free -= w;
                continue;
            }
            let last: Vec<_> = open().map(|(i, c)| (i, free * c.share / shares)).collect();
            last.into_iter().for_each(|(i, w)| widths[i] = Some(w));
            break;
        }
        let mut x = SIDE;
        let mut spans = self.spans.borrow_mut();
        spans.clear();
        for w in widths {
            let w = w.unwrap_or(0.0).round();
            spans.push((x, w));
            x += w;
        }
        // Rounding must not make the table scroll by a pixel.
        if x + SIDE - room < 1.0 { room.min(x + SIDE) } else { x + SIDE }
    }
    /// Changes the width of column `i` while the columns before it stay as they are.
    fn resize<S>(&self, columns: &[TableColumn<S>], i: usize, w: f32) -> f32 {
        let mut custom = self.custom.borrow_mut();
        for (c, (_, w)) in custom.iter_mut().zip(self.spans.borrow().iter()).take(i) {
            c.get_or_insert(*w);
        }
        let w = w.clamp(columns[i].min, 4000.0);
        if let Some(c) = custom.get_mut(i) {
            *c = Some(w);
        }
        w
    }
}

struct TableBox<S: 'static> {
    columns: Rc<Vec<TableColumn<S>>>,
    list: Option<LazyList<S>>,
    count: usize,
    label: String,
    sort: Option<Binding<S, Option<TableSort>>>,
    order: Option<Binding<S, Vec<usize>>>,
    on_resize: Option<OnChange<S, (usize, f32)>>,
    menu: Option<RowMenu<S>>,
    top: f32,
}
impl<S: 'static> Widget<S> for TableBox<S> {
    type State = Rc<Widths>;

    fn env(&self, env: &mut Env) {
        env.font.get_or_insert_with(|| env.theme.typography.callout.clone());
    }
    fn build(&mut self, st: &mut Rc<Widths>, cx: &mut BuildCx<S>) {
        let Some(mut list) = self.list.take() else { return };
        let movable = self.order.as_ref().is_some_and(|o| o.set.is_some()) && !cx.env().disabled;
        if !movable || st.order.borrow().len() != self.columns.len() {
            // Nobody will say when the title is let go.
            st.carried.set(st.carried.get().filter(|c| !c.held));
        }
        if st.held().is_none() {
            let order = self.order();
            if *st.order.borrow() != order {
                st.arrange(order);
            }
        }
        if let Some(columns) = Rc::get_mut(&mut self.columns) {
            columns.sort_by_key(|c| st.place(c.index));
        }
        if self.sort.as_ref().is_some_and(|s| s.set.is_some()) && !self.columns.iter().any(|c| c.sortable) {
            let m = format!("no column of the table {:?} is .sortable(), so .sort(..) has no effect", self.label);
            cx.core.mistake(m);
        }
        self.top = list.inset.top;
        list.inset = Insets { top: self.top + HEADER, ..list.inset };
        list.header = self.top + HEADER;
        list.role = accesskit::Role::RowGroup;
        list.label = self.label.clone();
        let (columns, widths, menu) = (self.columns.clone(), st.clone(), self.menu.take());
        list.row = Box::new(move |app, i| {
            let cell = |(place, c): (usize, &TableColumn<S>)| {
                El::with_children(TableCell { place }, vec![(c.cell)(app, i)]).key(c.index)
            };
            let cells = columns.iter().enumerate().map(cell).collect();
            let row = El::with_children(Cells { columns: columns.clone(), widths: widths.clone() }, cells);
            RowSpec::row(match &menu {
                Some(menu) => row.context_menu(menu(app, i)),
                None => row,
            })
        });
        let (columns, widths) = (self.columns.clone(), st.clone());
        list.wide = Some(Wide {
            fit: Rc::new(move |w| widths.fit(&columns, w)),
            offset: st.offset.clone(),
            push: st.push.clone(),
        });

        let mut heads = Vec::new();
        // The Tab key stops once, and the arrow keys go through the titles from there.
        let movable = self.order.as_ref().is_some_and(|o| o.set.is_some());
        let usable = |c: &TableColumn<S>| movable || c.sortable && self.sort.is_some();
        let stops: Vec<usize> = (0..self.columns.len()).filter(|i| usable(&self.columns[*i])).collect();
        let sorted = self.sort.as_ref().and_then(|s| s.value).map(|s| s.column);
        let stop = stops.iter().copied().find(|i| Some(self.columns[*i].index) == sorted).or(stops.first().copied());
        for (place, c) in self.columns.iter().enumerate() {
            let (columns, widths, on_resize) = (self.columns.clone(), st.clone(), self.on_resize.clone());
            let set_order = self.order.as_ref().and_then(|o| o.set.clone());
            let head = Head { place, columns, widths, on_resize, sort: self.sort.clone(), set_order };
            let mut head = El::new(head).key(("title", c.index));
            head.passed = stop != Some(place);
            heads.push(head);
        }
        for (place, c) in self.columns.iter().enumerate().filter(|(_, c)| c.resizable) {
            let (columns, widths, on_resize) = (self.columns.clone(), st.clone(), self.on_resize.clone());
            heads.push(El::new(Grip { place, columns, widths, on_resize }).key(("line", c.index)));
        }
        let header = Header { count: self.columns.len(), stops, widths: st.clone(), grips: self.grips() };
        *cx.children = vec![list.el(), El::with_children(header, heads)];
    }
    fn layout(&mut self, st: &mut Rc<Widths>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        // The list goes first because it determines the column widths.
        let mut s = cx.layout_child(0, c);
        if let Some(Fitting { place: i, before, cell }) = st.fitting.take().filter(|f| f.place < self.columns.len()) {
            let mut w = st.span(i).1;
            if w == before {
                let style = title_style(cx.theme());
                let title = cx.text(&self.columns[i].title, &style, TextOptions::default()).size().w + ARROW;
                // Never so wide that nothing else can be seen.
                let content = (title.max(cell) + 2.0 * PAD).ceil().min(s.w - 2.0 * SIDE);
                w = st.resize(&self.columns, i, content);
                s = cx.layout_child(0, c);
            }
            if let Some(f) = self.on_resize.clone() {
                let column = self.columns[i].index;
                cx.cx().after(0.0, move |app: &mut S, cx| f(app, (column, w), cx));
            }
        }
        cx.place_child(0, Point::ZERO);
        cx.layout_child(1, Constraints::tight(size(s.w, HEADER)));
        cx.place_child(1, pt(0.0, self.top));
        s
    }
    fn event(&mut self, _: &mut Rc<Widths>, cx: &mut EventCx<S>, e: &Event) {
        // From the titles to the rows.
        if let Event::KeyDown(k) = e
            && k.is(NamedKey::ArrowDown)
            && k.mods == Modifiers::NONE
            && cx.focused_child() == Some(1)
            && cx.enter_child(0)
        {
            cx.stop();
        }
    }
    fn paint(&mut self, st: &mut Rc<Widths>, cx: &mut PaintCx<S>) {
        for s in st.shift.borrow_mut().iter_mut() {
            cx.animate(s, 0.0, Spring::SNAPPY);
        }
        cx.paint_children();
    }
    fn access(&self, _: &Rc<Widths>, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Table, self.label.clone());
        n.set_row_count(self.count);
        n.set_column_count(self.columns.len());
        Some(n)
    }
}
impl<S: 'static> TableBox<S> {
    /// The index of all columns as the app wants them to be shown.
    fn order(&self) -> Vec<usize> {
        let n = self.columns.len();
        let mut order: Vec<usize> = Vec::with_capacity(n);
        for c in self.order.iter().flat_map(|o| o.value.iter().copied()).chain(0..n) {
            if c < n && !order.contains(&c) {
                order.push(c);
            }
        }
        order
    }
    /// Columns that can be resized, in the order of their grips.
    fn grips(&self) -> Vec<usize> {
        (0..self.columns.len()).filter(|i| self.columns[*i].resizable).collect()
    }
}

/// Places the cells of one row.
struct Cells<S: 'static> {
    columns: Rc<Vec<TableColumn<S>>>,
    widths: Rc<Widths>,
}
impl<S: 'static> Widget<S> for Cells<S> {
    /// Where the cells belong.
    type State = Vec<Point>;
    fn layout(&mut self, st: &mut Vec<Point>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        st.clear();
        let mut h = cx.env().size.height() - 2.0;
        if let Some(mut fitting) = self.widths.fitting.get() {
            let w = cx.layout_child(fitting.place, Constraints::UNBOUNDED).w;
            // What fills any width does not ask for one.
            if w < 4000.0 {
                fitting.cell = fitting.cell.max(w);
                self.widths.fitting.set(Some(fitting));
            }
        }
        for i in 0..cx.child_count() {
            let w = (self.widths.span(i).1 - 2.0 * PAD).max(0.0);
            // A small control fits as it is, so that editing in place does not move other rows.
            h = h.max(cx.layout_child(i, Constraints::up_to(size(w, f32::INFINITY))).h + 6.0);
        }
        for i in 0..cx.child_count() {
            let ((x, w), s) = (self.widths.span(i), cx.child_size(i));
            let free = w - 2.0 * PAD - s.w;
            let dx = align_offset(self.columns[i].align, free);
            st.push(pt((x + PAD + dx).round(), ((h - s.h) / 2.0).round()));
            cx.place_child(i, st[i]);
        }
        cx.set_text_inset(Some(SIDE + PAD));
        size(c.max.w, h)
    }
    fn paint(&mut self, st: &mut Vec<Point>, cx: &mut PaintCx<S>) {
        for (i, at) in st.iter().enumerate() {
            let shift = self.widths.shift(i);
            cx.place_child(i, *at + pt(cx.to_pixels(shift), 0.0));
            // The moved column fades in at its place, since text that passes over other text
            // is hard to look at.
            let fades = shift != 0.0 && self.widths.moved.get() == Some(self.columns[i].index);
            if fades {
                cx.scene.push_opacity((1.0 - shift.abs() / 24.0).max(0.0));
            }
            cx.paint_child(i);
            if fades {
                cx.scene.pop_opacity();
            }
        }
    }
}
fn align_offset(a: Align, free: f32) -> f32 {
    match a {
        Align::Center => (free / 2.0).max(0.0),
        Align::End => free.max(0.0),
        _ => 0.0,
    }
}

struct TableCell {
    place: usize,
}
impl<S: 'static> Widget<S> for TableCell {
    type State = ();
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Cell, "");
        n.set_column_index(self.place);
        Some(n)
    }
}

/// The bar with the column titles. Its children are the titles, then the grips.
struct Header {
    count: usize,
    /// The titles that do something.
    stops: Vec<usize>,
    widths: Rc<Widths>,
    grips: Vec<usize>,
}
impl Header {
    /// Horizontal position of each child, relative to the header.
    fn x(&self, child: usize) -> f32 {
        let x = match child.checked_sub(self.count) {
            None if self.carried() == Some(child) => self.widths.span(child).0 + self.widths.lead.borrow().value(),
            None => self.widths.span(child).0 + self.widths.shift(child),
            Some(g) => {
                let (x, w) = self.widths.span(self.grips[g]);
                x + w + self.widths.shift(self.grips[g]) - Grip::<()>::WIDTH / 2.0
            }
        };
        x - self.widths.offset.get().x
    }
    fn carried(&self) -> Option<usize> {
        self.widths.place(self.widths.carried.get()?.column)
    }
    /// Moves the carried title with the pointer, or to its place after it was let go.
    fn carry<S: 'static>(&self, cx: &mut PaintCx<S>) {
        const ZONE: f32 = 40.0;
        let before = self.widths.push.take();
        // The rows may have scrolled beneath it.
        if self.widths.make_way() {
            cx.request_rebuild();
        }
        let (Some(c), Some(place)) = (self.widths.carried.get(), self.carried()) else { return };
        let mut lead = self.widths.lead.borrow_mut();
        if !c.held {
            cx.animate(&mut lead, 0.0, Spring::SNAPPY);
            if lead.is_settled() {
                self.widths.carried.set(None);
            }
            return;
        }
        let (r, (x, w)) = (cx.bounds(), self.widths.span(place));
        let left = c.at + c.from;
        lead.snap(left.clamp(-w / 2.0, r.w - w / 2.0) + self.widths.offset.get().x - x);
        let over = if left < 0.0 { left } else { (left + w - r.w).max(0.0) };
        let push = over.clamp(-ZONE, ZONE) * 14.0;
        self.widths.push.set(push);
        // Once the rows move, they ask for frames themselves until they reach the end.
        if push != before {
            cx.request_frame();
        }
    }
}
impl<S: 'static> Widget<S> for Header {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        for i in 0..cx.child_count() {
            let w = if i < self.count { self.widths.span(i).1 } else { Grip::<()>::WIDTH };
            cx.layout_child(i, Constraints::tight(size(w, HEADER)));
            cx.place_child(i, pt(self.x(i), 0.0));
        }
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        self.carry(cx);
        let r = cx.bounds();
        let c = cx.theme().colors.clone();
        let y = self.widths.offset.get().y;
        let covered = (y / 12.0).clamp(0.0, 1.0);
        if covered > 0.0 && !cx.env().on_glass {
            paint_bar(cx, r, covered);
        }
        let px = 1.0 / cx.scale_factor();
        cx.scene.fill(rect(r.x, r.bottom() - px, r.w, px), 0.0, c.separator);
        cx.scene.push_clip(r, 0.0);
        for i in 0..cx.child_count() {
            cx.place_child(i, pt(self.x(i), 0.0));
        }
        let carried = self.carried();
        (0..cx.child_count()).filter(|i| Some(*i) != carried).for_each(|i| cx.paint_child(i));
        carried.into_iter().for_each(|i| cx.paint_child(i));
        cx.scene.pop_clip();
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        // Rows beneath must not be selected by a click between the titles.
        if matches!(e, Event::PointerDown(_)) {
            cx.stop();
        }
        let Event::KeyDown(k) = e else { return };
        let by = if k.is(NamedKey::ArrowLeft) { -1 } else { 1 };
        if k.mods == Modifiers::NONE
            && (k.is(NamedKey::ArrowLeft) || k.is(NamedKey::ArrowRight))
            && let Some(at) = cx.focused_child().and_then(|i| self.stops.iter().position(|s| *s == i))
        {
            if let Some(next) = at.checked_add_signed(by).and_then(|i| self.stops.get(i)) {
                cx.focus_child(*next);
            }
            cx.stop();
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::Row, ""))
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn clips(&self) -> bool {
        true
    }
}
/// Blurs the rows that have scrolled beneath the header.
fn paint_bar<S: 'static>(cx: &mut PaintCx<S>, r: Rect, amount: f32) {
    let theme = cx.theme().clone();
    let solid = if theme.reduce_transparency { 1.0 } else { 0.72 };
    let flat = GlassStyle {
        blur: 9.0,
        bezel: 0.0,
        thickness: 0.0,
        dispersion: 0.0,
        saturation: 1.4,
        tint: theme.colors.background.alpha(solid),
        adapt: 0.3,
        rim: 0.0,
        edge: 0.0,
        ..theme.glass.no_shadow()
    };
    cx.scene.glass(Glass::new(r, 0.0, flat).opacity(amount));
}

fn title_style(theme: &crate::Theme) -> TextStyle {
    TextStyle { weight: 600.0, size: 11.5, ..theme.typography.caption.clone() }
}
/// Room for the arrow next to a title.
const ARROW: f32 = 12.0;

/// The title of a column. Clicking it sorts, and dragging it moves the column.
struct Head<S: 'static> {
    place: usize,
    columns: Rc<Vec<TableColumn<S>>>,
    widths: Rc<Widths>,
    on_resize: Option<OnChange<S, (usize, f32)>>,
    sort: Option<Binding<S, Option<TableSort>>>,
    set_order: Option<OnChange<S, Vec<usize>>>,
}
#[derive(Default)]
struct HeadState {
    press: PressState,
    /// Where and when the pointer went down, until it is clear that it moves the column.
    down: Option<(PointerEvent, f64)>,
    lift: Animated<f32>,
    /// How visible the arrow is, and which way it points from 1 (up) to -1.
    shown: Animated<f32>,
    dir: Animated<f32>,
}
impl<S: 'static> Head<S> {
    fn column(&self) -> &TableColumn<S> {
        &self.columns[self.place]
    }
    /// `Some(descending)` if the table is sorted by this column.
    fn sorted(&self) -> Option<bool> {
        self.sort.as_ref()?.value.filter(|s| s.column == self.column().index).map(|s| s.descending)
    }
    fn sortable(&self) -> bool {
        self.column().sortable && self.sort.is_some()
    }
    fn is_held(&self) -> bool {
        self.widths.held().is_some_and(|c| c.column == self.column().index)
    }
    /// Picks the column up, with the pointer at `at`.
    fn pick_up(&self, st: &mut HeadState, down: PointerEvent, at: f32) {
        (st.down, st.press.pressed) = (None, false);
        let left = self.widths.span(self.place).0 + self.widths.shift(self.place) - self.widths.offset.get().x;
        let carried = Carried { column: self.column().index, held: true, from: left - down.pos.x, at };
        self.widths.carried.set(Some(carried));
        self.widths.moved.set(Some(carried.column));
    }
    /// Follows a press that may move the column. Returns `true` if it does.
    fn drag(&self, st: &mut HeadState, cx: &mut EventCx<S>, e: &Event) -> bool {
        let Some(set) = self.set_order.as_ref().filter(|_| !cx.is_disabled()) else {
            st.down = None;
            return false;
        };
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                st.down = Some((*p, cx.now()));
                cx.capture_pointer();
                cx.request_frame();
            }
            Event::PointerMove(p) => {
                if let Some((down, _)) = st.down
                    && !down.touch
                    && (p.pos.x - down.pos.x).abs() > LIFT
                {
                    self.pick_up(st, down, p.pos.x);
                    cx.lock_pointer();
                }
                if !self.is_held() {
                    return false;
                }
                let held = self.widths.held().map(|c| Carried { at: p.pos.x, ..c });
                self.widths.carried.set(held);
                if self.widths.make_way() {
                    cx.request_rebuild();
                }
                cx.request_frame();
                return true;
            }
            Event::PointerUp(_) | Event::PointerCancel => {
                st.down = None;
                if self.is_held() {
                    let dropped = self.widths.held().map(|c| Carried { held: false, ..c });
                    self.widths.carried.set(dropped);
                    if matches!(e, Event::PointerUp(_)) {
                        cx.change(set, self.widths.order.borrow().clone());
                    }
                    cx.request_rebuild();
                    return true;
                }
            }
            Event::KeyDown(k) if k.mods.alt && (k.is(NamedKey::ArrowLeft) || k.is(NamedKey::ArrowRight)) => {
                let by = if k.is(NamedKey::ArrowLeft) { -1 } else { 1 };
                if let Some(to) = self.place.checked_add_signed(by).filter(|to| *to < self.columns.len()) {
                    self.widths.moved.set(Some(self.column().index));
                    cx.change(set, self.widths.with(self.place, to));
                }
                cx.stop();
                return true;
            }
            _ => {}
        }
        false
    }
}
impl<S: 'static> Widget<S> for Head<S> {
    type State = HeadState;
    fn paint(&mut self, st: &mut HeadState, cx: &mut PaintCx<S>) {
        // Holding a finger picks the column up.
        if let Some((down, since)) = st.down.filter(|(p, _)| p.touch && self.set_order.is_some() && !cx.is_disabled()) {
            let left = since + 0.4 - cx.now();
            if left <= 0.0 {
                self.pick_up(st, down, down.pos.x);
                cx.core.capture_locked = true;
                cx.request_frame();
            } else {
                cx.wake_after(left);
            }
        }
        let r = cx.bounds();
        let c = cx.theme().colors.clone();
        let lift = cx.animate(&mut st.lift, self.is_held() as u8 as f32, Spring::SNAPPY).clamp(0.0, 1.0);
        if lift > 0.0 {
            // It has to cover other titles as soon as it can touch them.
            let (area, dark) = (r.expand(-3.0), cx.theme().is_dark());
            let shade = Color::black((if dark { 0.45 } else { 0.16 }) * lift);
            cx.scene.shadow(area, 6.0, 8.0, pt(0.0, 2.0), shade, true);
            cx.scene.fill(area, 6.0, if dark { c.raised } else { c.surface }.fade((lift * 4.0).min(1.0)));
        }
        let sorted = self.sorted();
        let shown = cx.animate(&mut st.shown, sorted.is_some() as u8 as f32, Spring::QUICK);
        let dir = cx.animate(&mut st.dir, if sorted == Some(true) { -1.0 } else { 1.0 }, Spring::SNAPPY);
        let area = rect(r.x + 2.0, r.y + 3.0, r.w - 4.0, r.h - 6.0);
        if self.sortable() {
            let (press, hover) = st.press.animate(cx);
            cx.scene.fill(area, 6.0, c.fill.fade((hover * 0.35 + press * 0.5).clamp(0.0, 1.0)));
        }
        let style = title_style(cx.theme());
        let arrow = if self.sortable() { ARROW } else { 0.0 };
        let room = (r.w - 2.0 * PAD - arrow * shown).max(0.0);
        let t = cx.text(&self.column().title, &style, TextOptions::single_line(room));
        let end = self.column().align == Align::End;
        let x = r.x + PAD + align_offset(self.column().align, r.w - 2.0 * PAD - t.size().w);
        let ink = if sorted.is_some() { cx.env().label() } else { c.secondary_label };
        cx.scene.text(&t, pt(x.round(), (r.center().y - t.size().h / 2.0).round()), ink);
        let at = pt(if end { x - ARROW + 3.0 } else { x + t.size().w + ARROW - 3.0 }, r.center().y);
        let (dx, dy, ink) = (3.2, 1.7 * dir, ink.fade(shown.clamp(0.0, 1.0)));
        cx.scene.line(at + pt(-dx, dy), at + pt(0.0, -dy), 1.5, ink);
        cx.scene.line(at + pt(0.0, -dy), at + pt(dx, dy), 1.5, ink);
        if cx.is_focus_visible() {
            cx.scene.stroke(area, 6.0, 2.0, cx.env().ring());
        }
    }
    fn event(&mut self, st: &mut HeadState, cx: &mut EventCx<S>, e: &Event) {
        if self.drag(st, cx, e) {
            return;
        }
        let by = match e {
            Event::KeyDown(k) if k.mods.shift && k.is(NamedKey::ArrowRight) => 16.0,
            Event::KeyDown(k) if k.mods.shift && k.is(NamedKey::ArrowLeft) => -16.0,
            Event::Increment => 16.0,
            Event::Decrement => -16.0,
            _ => 0.0,
        };
        if by != 0.0 && self.column().resizable && !cx.is_disabled() {
            let w = self.widths.resize(&self.columns, self.place, self.widths.span(self.place).1 + by);
            cx.request_layout();
            if let Some(f) = &self.on_resize {
                cx.change(f, (self.column().index, w));
            }
            return cx.stop();
        }
        if self.sortable()
            && st.press.event(cx, e)
            && let Some(set) = self.sort.as_ref().and_then(|s| s.set.as_ref())
        {
            let descending = self.sorted() == Some(false);
            cx.change(set, Some(TableSort { column: self.column().index, descending }));
        }
    }
    fn access(&self, _: &HeadState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::ColumnHeader, self.column().title.clone());
        n.set_column_index(self.place);
        if let Some(d) = self.sorted() {
            n.set_sort_direction(if d {
                accesskit::SortDirection::Descending
            } else {
                accesskit::SortDirection::Ascending
            });
        }
        if self.sortable() {
            n.add_action(accesskit::Action::Click);
        }
        if self.column().resizable {
            n.add_action(accesskit::Action::Increment);
            n.add_action(accesskit::Action::Decrement);
        }
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.sortable() || self.set_order.is_some()
    }
}

/// The line between two titles, which can be dragged to resize the column before it.
struct Grip<S: 'static> {
    place: usize,
    columns: Rc<Vec<TableColumn<S>>>,
    widths: Rc<Widths>,
    on_resize: Option<OnChange<S, (usize, f32)>>,
}
impl<S: 'static> Grip<S> {
    const WIDTH: f32 = 11.0;
}
#[derive(Default)]
struct GripState {
    /// Distance from the pointer to the column's end while dragging, and the width before.
    grab: Option<(f32, f32)>,
    glow: Animated<f32>,
}
impl<S: 'static> Widget<S> for Grip<S> {
    type State = GripState;
    fn paint(&mut self, st: &mut GripState, cx: &mut PaintCx<S>) {
        let on = st.grab.is_some() || cx.is_hovered();
        let k = cx.animate(&mut st.glow, on as u8 as f32, Spring::QUICK).clamp(0.0, 1.0);
        let r = cx.bounds();
        let color: Color = cx.theme().colors.separator.mix(cx.env().tint, k);
        let (w, h) = (1.0 + k, 12.0 + 6.0 * k);
        cx.scene.fill(Rect::from_center_size(r.center(), size(w, h)), 1.0, color);
    }
    fn event(&mut self, st: &mut GripState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            st.grab = None;
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.stop();
                if p.clicks == 2 {
                    let (place, before) = (self.place, self.widths.span(self.place).1);
                    if let Some(w) = self.widths.custom.borrow_mut().get_mut(place) {
                        *w = None;
                    }
                    self.widths.fitting.set(Some(Fitting { place, before, cell: 0.0 }));
                    return cx.request_layout();
                }
                let (x, w) = self.widths.span(self.place);
                st.grab = Some((p.pos.x + self.widths.offset.get().x - x - w, w));
                cx.lock_pointer();
            }
            Event::PointerMove(p) => {
                if let Some((grab, _)) = st.grab {
                    let x = p.pos.x + self.widths.offset.get().x - grab;
                    self.widths.resize(&self.columns, self.place, x - self.widths.span(self.place).0);
                    cx.request_layout();
                }
            }
            Event::PointerUp(_) | Event::PointerCancel => {
                let w = self.widths.span(self.place).1;
                if st.grab.take().is_some_and(|(_, before)| before != w)
                    && let Some(f) = &self.on_resize
                {
                    cx.change(f, (self.columns[self.place].index, w));
                }
            }
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn cursor(&self, _: &GripState) -> Option<Cursor> {
        Some(Cursor::ColResize)
    }
}
