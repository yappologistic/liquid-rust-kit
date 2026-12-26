//! Tables with sortable, resizable columns and as many rows as you like.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::list::{KeySelection, ListSelection, PerRow, RowSpec, Wide};
use crate::{
    AccessCx, Align, Animated, Binding, BuildCx, Color, Constraints, Cursor, Cx, El, Env, Event, EventCx, Glass,
    GlassStyle, Insets, LayoutCx, LazyList, ListHandle, NamedKey, OnChange, PaintCx, Point, PointerButton, PressState,
    Rect, Size, Spring, TextOptions, TextStyle, View, Widget, pt, rect, size,
};

const HEADER: f32 = 30.0;
/// Space on both sides of a cell's content.
const PAD: f32 = 8.0;
/// Space on both sides of all columns, which is where the row highlight starts.
const SIDE: f32 = 6.0;

/// The column a table is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TableSort {
    pub column: usize,
    pub descending: bool,
}

/// One column of a [`table`]. Create one with [`table_column`].
pub struct TableColumn<S: 'static> {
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
pub struct Table<S: 'static> {
    columns: Rc<Vec<TableColumn<S>>>,
    list: LazyList<S>,
    label: String,
    sort: Option<Binding<S, Option<TableSort>>>,
    on_resize: Option<OnChange<S, (usize, f32)>>,
}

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
    Table {
        columns: Rc::new(columns.into_iter().collect()),
        // The real row builder needs the table's state, so it is set in `build`.
        list: LazyList::from_spec(count, |_, _| RowSpec::row(().el())),
        label: String::new(),
        sort: None,
        on_resize: None,
    }
}
impl<S: 'static> RowSpec<S> {
    fn row(el: El<S>) -> Self {
        RowSpec { el, role: accesskit::Role::Row, level: 0, expanded: None, place: None }
    }
}

impl<S: 'static> Table<S> {
    /// The column that rows are sorted by. Clicking a header changes it; the app then
    /// sorts its data, for example in [`Binding::and_then`].
    pub fn sort(mut self, b: impl Into<Binding<S, Option<TableSort>>>) -> Self {
        self.sort = Some(b.into());
        self
    }
    /// Runs `f` with a column's index and new width after the user has resized it, for
    /// apps that want to remember it.
    pub fn on_resize(mut self, f: impl Fn(&mut S, (usize, f32), &mut Cx) + 'static) -> Self {
        self.on_resize = Some(Rc::new(f));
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
        let Table { columns, list, label, sort, on_resize } = self;
        let count = list.count;
        El::new(TableBox { columns, list: Some(list), count, label, sort, on_resize, top: 0.0 })
    }
}

/// Column widths, shared by the header and all rows.
#[derive(Default)]
struct Widths {
    /// Set by the user.
    custom: RefCell<Vec<Option<f32>>>,
    /// `(position, width)` as laid out last.
    spans: RefCell<Vec<(f32, f32)>>,
    offset: Rc<Cell<Point>>,
    fitting: Cell<Option<Fitting>>,
}
/// A column whose line was double clicked. It goes back to the width that the app has
/// chosen, or becomes as wide as its content if it has that width already.
#[derive(Clone, Copy)]
struct Fitting {
    index: usize,
    /// Its width before.
    before: f32,
    /// The widest cell so far.
    cell: f32,
}
impl Widths {
    fn span(&self, i: usize) -> (f32, f32) {
        self.spans.borrow().get(i).copied().unwrap_or_default()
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
    on_resize: Option<OnChange<S, (usize, f32)>>,
    top: f32,
}
impl<S: 'static> Widget<S> for TableBox<S> {
    type State = Rc<Widths>;

    fn env(&self, env: &mut Env) {
        env.font.get_or_insert_with(|| env.theme.type_.callout.clone());
    }
    fn build(&mut self, st: &mut Rc<Widths>, cx: &mut BuildCx<S>) {
        let Some(mut list) = self.list.take() else { return };
        self.top = list.inset.top;
        list.inset = Insets { top: self.top + HEADER, ..list.inset };
        list.header = self.top + HEADER;
        list.role = accesskit::Role::RowGroup;
        list.label = self.label.clone();
        let (columns, widths) = (self.columns.clone(), st.clone());
        list.row = Box::new(move |app, i| {
            let cell =
                |(index, c): (usize, &TableColumn<S>)| El::with_children(TableCell { index }, vec![(c.cell)(app, i)]);
            let cells = columns.iter().enumerate().map(cell).collect();
            RowSpec::row(El::with_children(Cells { columns: columns.clone(), widths: widths.clone() }, cells))
        });
        let (columns, widths) = (self.columns.clone(), st.clone());
        list.wide = Some(Wide { fit: Rc::new(move |w| widths.fit(&columns, w)), offset: st.offset.clone() });

        let mut heads = Vec::new();
        for (index, _) in self.columns.iter().enumerate() {
            let (columns, widths, on_resize) = (self.columns.clone(), st.clone(), self.on_resize.clone());
            heads.push(El::new(Head { index, columns, widths, on_resize, sort: self.sort.clone() }));
        }
        for (index, _) in self.columns.iter().enumerate().filter(|(_, c)| c.resizable) {
            let (columns, widths, on_resize) = (self.columns.clone(), st.clone(), self.on_resize.clone());
            heads.push(El::new(Grip { index, columns, widths, on_resize }));
        }
        let header = Header { count: self.columns.len(), widths: st.clone(), grips: self.grips() };
        *cx.children = vec![list.el(), El::with_children(header, heads)];
    }
    fn layout(&mut self, st: &mut Rc<Widths>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        // The list goes first because it determines the column widths.
        let mut s = cx.layout_child(0, c);
        if let Some(Fitting { index: i, before, cell }) = st.fitting.take() {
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
                cx.cx().after(0.0, move |app: &mut S, cx| f(app, (i, w), cx));
            }
        }
        cx.place_child(0, Point::ZERO);
        cx.layout_child(1, Constraints::tight(size(s.w, HEADER)));
        cx.place_child(1, pt(0.0, self.top));
        s
    }
    fn access(&self, _: &Rc<Widths>, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Table, self.label.clone());
        n.set_row_count(self.count);
        n.set_column_count(self.columns.len());
        Some(n)
    }
}
impl<S: 'static> TableBox<S> {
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
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let mut h = cx.env().size.height() - 2.0;
        if let Some(mut fitting) = self.widths.fitting.get() {
            let w = cx.layout_child(fitting.index, Constraints::UNBOUNDED).w;
            // What fills any width does not ask for one.
            if w < 4000.0 {
                fitting.cell = fitting.cell.max(w);
                self.widths.fitting.set(Some(fitting));
            }
        }
        for i in 0..cx.child_count() {
            let w = (self.widths.span(i).1 - 2.0 * PAD).max(0.0);
            h = h.max(cx.layout_child(i, Constraints::up_to(size(w, f32::INFINITY))).h + 8.0);
        }
        for i in 0..cx.child_count() {
            let ((x, w), s) = (self.widths.span(i), cx.child_size(i));
            let free = w - 2.0 * PAD - s.w;
            let dx = align_offset(self.columns[i].align, free);
            cx.place_child(i, pt((x + PAD + dx).round(), ((h - s.h) / 2.0).round()));
        }
        cx.set_text_inset(Some(SIDE + PAD));
        size(c.max.w, h)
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
    index: usize,
}
impl<S: 'static> Widget<S> for TableCell {
    type State = ();
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Cell, "");
        n.set_column_index(self.index);
        Some(n)
    }
}

/// The bar with the column titles. Its children are the titles, then the grips.
struct Header {
    count: usize,
    widths: Rc<Widths>,
    grips: Vec<usize>,
}
impl Header {
    /// Horizontal position of each child, relative to the header.
    fn x(&self, child: usize) -> f32 {
        let x = match child.checked_sub(self.count) {
            None => self.widths.span(child).0,
            Some(g) => {
                let (x, w) = self.widths.span(self.grips[g]);
                x + w - Grip::<()>::WIDTH / 2.0
            }
        };
        x - self.widths.offset.get().x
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
        cx.paint_children();
        cx.scene.pop_clip();
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        // Rows beneath must not be selected by a click between the titles.
        if matches!(e, Event::PointerDown(_)) {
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
    TextStyle { weight: 600.0, size: 11.5, ..theme.type_.caption.clone() }
}
/// Room for the arrow next to a title.
const ARROW: f32 = 12.0;

/// The title of a column. Clicking it sorts.
struct Head<S: 'static> {
    index: usize,
    columns: Rc<Vec<TableColumn<S>>>,
    widths: Rc<Widths>,
    on_resize: Option<OnChange<S, (usize, f32)>>,
    sort: Option<Binding<S, Option<TableSort>>>,
}
#[derive(Default)]
struct HeadState {
    press: PressState,
    /// How visible the arrow is, and which way it points from 1 (up) to -1.
    shown: Animated<f32>,
    dir: Animated<f32>,
}
impl<S: 'static> Head<S> {
    fn column(&self) -> &TableColumn<S> {
        &self.columns[self.index]
    }
    /// `Some(descending)` if the table is sorted by this column.
    fn sorted(&self) -> Option<bool> {
        self.sort.as_ref()?.value.filter(|s| s.column == self.index).map(|s| s.descending)
    }
    fn sortable(&self) -> bool {
        self.column().sortable && self.sort.is_some()
    }
}
impl<S: 'static> Widget<S> for Head<S> {
    type State = HeadState;
    fn paint(&mut self, st: &mut HeadState, cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let c = cx.theme().colors.clone();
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
            cx.scene.stroke(area, 6.0, 2.0, cx.env().tint.fade(0.65));
        }
    }
    fn event(&mut self, st: &mut HeadState, cx: &mut EventCx<S>, e: &Event) {
        let by = match e {
            Event::KeyDown(k) if k.mods.shift && k.is(NamedKey::ArrowRight) => 16.0,
            Event::KeyDown(k) if k.mods.shift && k.is(NamedKey::ArrowLeft) => -16.0,
            Event::Increment => 16.0,
            Event::Decrement => -16.0,
            _ => 0.0,
        };
        if by != 0.0 && self.column().resizable && !cx.is_disabled() {
            let w = self.widths.resize(&self.columns, self.index, self.widths.span(self.index).1 + by);
            cx.request_layout();
            if let Some(f) = &self.on_resize {
                cx.change(f, (self.index, w));
            }
            return cx.stop();
        }
        if self.sortable()
            && st.press.event(cx, e)
            && let Some(set) = self.sort.as_ref().and_then(|s| s.set.as_ref())
        {
            let descending = self.sorted() == Some(false);
            cx.change(set, Some(TableSort { column: self.index, descending }));
        }
    }
    fn access(&self, _: &HeadState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::ColumnHeader, self.column().title.clone());
        n.set_column_index(self.index);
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
        self.sortable()
    }
}

/// The line between two titles, which can be dragged to resize the column before it.
struct Grip<S: 'static> {
    index: usize,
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
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary && !cx.is_disabled() => {
                cx.stop();
                if p.clicks == 2 {
                    let (index, before) = (self.index, self.widths.span(self.index).1);
                    if let Some(w) = self.widths.custom.borrow_mut().get_mut(index) {
                        *w = None;
                    }
                    self.widths.fitting.set(Some(Fitting { index, before, cell: 0.0 }));
                    return cx.request_layout();
                }
                let (x, w) = self.widths.span(self.index);
                st.grab = Some((p.pos.x + self.widths.offset.get().x - x - w, w));
                cx.lock_pointer();
            }
            Event::PointerMove(p) => {
                if let Some((grab, _)) = st.grab {
                    let x = p.pos.x + self.widths.offset.get().x - grab;
                    self.widths.resize(&self.columns, self.index, x - self.widths.span(self.index).0);
                    cx.request_layout();
                }
            }
            Event::PointerUp(_) | Event::PointerCancel => {
                let w = self.widths.span(self.index).1;
                if st.grab.take().is_some_and(|(_, before)| before != w)
                    && let Some(f) = &self.on_resize
                {
                    cx.change(f, (self.index, w));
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
