//! What is different in a list that puts several cells next to each other.
//!
//! A line of cells is what a row is elsewhere. Heights are still kept for each cell, as its share
//! of the line, so that nobody has to know where the lines of a long grid begin.

use super::*;
use crate::Gaps;

/// How the cells of a grid are arranged.
#[derive(Clone, Copy)]
pub(super) struct Cells {
    min_width: f32,
    gap: Gaps,
}
impl Cells {
    /// How many fit next to each other, and how wide each is.
    fn fit(&self, room: f32) -> (usize, f32) {
        let gap = self.gap.columns;
        let n = ((room + gap) / (self.min_width + gap).max(1.0)).floor().clamp(1.0, MAX_COLUMNS);
        (n as usize, ((room - gap * (n - 1.0)) / n).max(0.0))
    }
    /// How far the colour of a selected cell reaches into the space around it, where the
    /// grid leaves `inset` at its sides.
    pub fn frame(&self, inset: Insets) -> f32 {
        let between = self.gap.columns.min(self.gap.lines) / 2.0 - 1.0;
        between.min(inset.left).min(inset.right).clamp(0.0, 5.0)
    }
}
const MAX_COLUMNS: f32 = 200.0;
/// So far back, every title is looked at to find where a section begins. Longer ones are taken
/// to be in one piece.
const NEAR: usize = 2000;

/// The [`grid`](crate::grid()) for thousands of cells: it only creates those on screen, and
/// scrolls by itself. Cells are of equal width, at least `min_width`, and as many fit into a line
/// as there is room for. All of a line are as tall as the tallest of them.
///
/// It is a [`lazy_list`] in every other way: `cell` builds the cell at an index from the app's
/// state, and selection, sections, moving cells, a [`ListHandle`] and all the rest have the same
/// methods. The arrow keys go in all four directions, and dragging from the space between cells
/// selects those within a rectangle.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { photos: Vec<Photo>, selected: Selection }
/// # struct Photo { small: Image, month: String }
/// # impl App { fn open(&mut self, _: usize) {} }
/// # fn view(app: &App) -> impl View<App> {
/// lazy_grid(140.0, 12.0, app.photos.len(), |app: &App, i| {
///     image(app.photos[i].small.clone()).aspect_ratio(1.0).radius(10.0)
/// })
/// .section_title(|app, i| app.photos[i].month.clone())
/// .selection(bind!(app.selected))
/// .on_activate(|app, i, _| app.open(i))
/// .content_inset(16.0)
/// # }
/// ```
///
/// Lines, stripes and swiping are only for rows: [`separators`](LazyList::separators) does
/// nothing here, and [`swipe_actions`](LazyList::swipe_actions) are only in the context menu.
pub fn lazy_grid<S: 'static, V: View<S>>(
    min_width: f32,
    gap: impl Into<Gaps>,
    count: usize,
    cell: impl Fn(&S, usize) -> V + 'static,
) -> LazyList<S> {
    let gap: Gaps = gap.into();
    let gap = Gaps { columns: gap.columns.max(0.0), lines: gap.lines.max(0.0) };
    LazyList { cells: Some(Cells { min_width: min_width.max(1.0), gap }), ..lazy_list(count, cell) }
}

/// Where a key leads.
#[derive(Clone, Copy)]
pub(super) enum Way {
    /// To the line above or below.
    Line(isize),
    /// To the cell before or after.
    Item(isize),
}
impl Way {
    pub fn of(k: NamedKey, in_grid: bool) -> Option<Self> {
        match k {
            NamedKey::ArrowUp => Some(Way::Line(-1)),
            NamedKey::ArrowDown => Some(Way::Line(1)),
            NamedKey::ArrowLeft if in_grid => Some(Way::Item(-1)),
            NamedKey::ArrowRight if in_grid => Some(Way::Item(1)),
            _ => None,
        }
    }
}

/// A corner of the rectangle that selects what is in it, from where the pointer went down.
pub(super) struct Band {
    /// From the corner of the list.
    pub from: Point,
    /// The line that it was in, and the place from the corner of that, which scrolls.
    line: usize,
    corner: Point,
    /// The scroll position when the selection was made.
    pub at: f64,
}

impl<S: 'static> ListBox<S> {
    /// Space below each line.
    pub(super) fn below(&self) -> f32 {
        self.list.cells.map_or(0.0, |c| c.gap.lines)
    }
    /// The app's guess for a row, or for the share that each cell has in a line.
    pub(super) fn estimate(&self, columns: usize) -> Option<f32> {
        self.list.estimate.map(|e| (e + self.below()) / columns.max(1) as f32)
    }

    // ---- lines ---------------------------------------------------------------------

    /// The cells in the line of cell `i`, or just row `i`.
    pub(super) fn line(&self, st: &ListState, app: &S, i: usize) -> Range<usize> {
        match st.row(i).filter(|_| self.list.cells.is_some()) {
            Some(r) => self.line_from(app, st.columns, i - r.column),
            None => self.line_anew(app, st.columns, i),
        }
    }
    /// The same without looking at the cells there are, which may belong to earlier data.
    pub(super) fn line_anew(&self, app: &S, columns: usize, i: usize) -> Range<usize> {
        // Without cells, there is nothing to ask the app for a title of.
        if self.list.cells.is_none() || i >= self.list.count {
            return i..i + 1;
        }
        self.line_from(app, columns, i - (i - self.section_start(app, i)) % columns.max(1))
    }
    fn line_from(&self, app: &S, columns: usize, start: usize) -> Range<usize> {
        let end = (start + columns.max(1)).min(self.list.count).max(start + 1);
        let Some(title) = self.list.section.as_ref().filter(|_| end > start + 1) else { return start..end };
        let own = title(app, start);
        start..(start + 1..end).find(|i| title(app, *i) != own).unwrap_or(end)
    }
    /// The first cell of the section that cell `i` belongs to. It begins a line.
    fn section_start(&self, app: &S, i: usize) -> usize {
        let Some(title) = &self.list.section else { return 0 };
        let (first, last) = self.section.get();
        let known = |i: usize| last > first && (first..=last).contains(&i);
        if known(i) {
            return first;
        }
        let own = title(app, i);
        let same = |i: usize| title(app, i) == own;
        let mut a = i;
        while a > 0 && i - a < NEAR && same(a - 1) {
            a = if known(a - 1) { first } else { a - 1 };
        }
        if a > 0 && i - a >= NEAR && same(a - 1) {
            let (mut other, mut step) = (None, NEAR);
            while a > 0 && other.is_none() {
                let b = a.saturating_sub(step);
                if same(b) {
                    a = b
                } else {
                    other = Some(b)
                }
                step *= 2;
            }
            while let Some(b) = other.filter(|b| a - b > 1) {
                let middle = b + (a - b) / 2;
                if same(middle) { a = middle } else { other = Some(middle) }
            }
        }
        self.section.set((a, i));
        a
    }
    /// The same cells and all others in their lines.
    pub(super) fn whole_lines(&self, st: &ListState, app: &S, r: Range<usize>) -> Range<usize> {
        if self.list.cells.is_none() || r.is_empty() {
            return r;
        }
        self.line(st, app, r.start).start..self.line(st, app, r.end - 1).end
    }
    /// Where the line of cell `i` starts, together with the title above it, and its height.
    pub(super) fn line_place(&self, st: &ListState, app: &S, i: usize) -> (f64, f32) {
        if self.list.cells.is_none() {
            return (st.heights.top(i), st.heights.get(i));
        }
        let line = self.line(st, app, i);
        let height: f32 = line.clone().map(|i| st.heights.get(i)).sum();
        (st.heights.top(line.start), height - self.below())
    }

    // ---- layout --------------------------------------------------------------------

    /// Finds out how many cells fit. Returns whether that is another number than before, so that
    /// they move to other places. What was at the top stays there.
    pub(super) fn fit_cells(&self, st: &mut ListState, cx: &mut LayoutCx<S>, room: f32, at: &mut f64) -> bool {
        let Some(cells) = self.list.cells else { return false };
        let (before, now) = ((st.columns, st.cell), cells.fit(room));
        if before == now {
            return false;
        }
        let (app, n) = (cx.app(), self.list.count);
        let kept = st.kept.filter(|k| k.0 < n && (k.1 - *at).abs() < 0.5);
        let top = (n > 0 && before.0 > 0).then(|| {
            let i = kept.map_or_else(|| self.line(st, app, st.heights.index_at(*at + 0.5)).start, |k| k.0);
            let (top, h) = self.line_place(st, app, i);
            (i, (*at - top) / (h as f64).max(1.0))
        });
        (st.columns, st.cell) = now;
        st.heights.reset(n);
        st.heights.set_estimate(self.estimate(st.columns));
        if !st.rows.is_empty() && now.0 != before.0 {
            // They have to begin with a line again.
            let have = st.range();
            let first = self.line_anew(app, now.0, have.start).start;
            let last = self.line_anew(app, now.0, have.end - 1).end;
            self.set_rows(st, cx, first..last, Constraints::UNBOUNDED);
        }
        self.arrange(st);
        self.measure_cells(st, cx, 0..st.rows.len());
        st.heights.update_estimate();
        if let Some((i, share)) = top {
            let (top, h) = self.line_place(st, app, i);
            *at = (top + share * h as f64).clamp(0.0, self.max_position(st, st.scroll.viewport.h));
            st.kept = Some((i, *at));
        }
        before.0 != 0 && before.0 != now.0
    }
    /// Gives each cell its place in a line. The first one there is begins a line.
    pub(super) fn arrange(&self, st: &mut ListState) {
        let Some(cells) = self.list.cells else { return };
        let (mut column, mut lead) = (0, 0.0);
        for r in &mut st.rows {
            if r.title().is_some() || column == st.columns {
                column = 0;
            }
            if column == 0 {
                lead = if r.title().is_some() { TITLE } else { 0.0 };
            }
            (r.column, r.lead, r.below) = (column, lead, cells.gap.lines);
            r.x = column as f32 * (st.cell + cells.gap.columns);
            column += 1;
        }
    }
    pub(super) fn measure_cells(&self, st: &mut ListState, cx: &mut LayoutCx<S>, cells: Range<usize>) {
        let w = st.cell;
        let mut start = cells.start;
        while start < cells.end {
            let more = st.rows[start + 1..cells.end].iter().take_while(|r| r.column > 0).count();
            let line = start..start + 1 + more;
            start = line.end;
            let free = Constraints::new(size(w, 0.0), size(w, f32::INFINITY));
            let h = line.clone().map(|k| cx.layout_child(k, free).h).filter(|h| h.is_finite()).fold(0.0, f32::max);
            for k in line.clone() {
                // Cells next to each other are equally tall, so that cards line up.
                if cx.child_size(k).h != h {
                    cx.layout_child(k, Constraints::tight(size(w, h)));
                }
            }
            let all = h + st.rows[line.start].lead + st.rows[line.start].below;
            for k in line.clone() {
                st.heights.set(st.start + k, all / line.len() as f32);
                st.rows[k].h = all;
            }
        }
    }

    // ---- keyboard ------------------------------------------------------------------

    /// The column in which the arrow keys go up and down from cell `i`.
    pub(super) fn column(&self, st: &ListState, app: &S, i: usize) -> usize {
        st.column.unwrap_or_else(|| i - self.line(st, app, i).start)
    }
    /// Where a key leads from row or cell `i`. It stays there if there is nothing in that
    /// direction.
    pub(super) fn next_to(&self, st: &ListState, app: &S, i: usize, by: Way) -> usize {
        let n = self.list.count;
        let step = |d: isize| i.saturating_add_signed(d).min(n - 1);
        let Way::Line(d) = by else {
            let Way::Item(d) = by else { return i };
            return step(d);
        };
        if self.list.cells.is_none() {
            return step(d);
        }
        let line = self.line(st, app, i);
        let other = if d < 0 { line.start.checked_sub(1) } else { Some(line.end).filter(|e| *e < n) };
        other.map_or(i, |j| {
            let line = self.line(st, app, j);
            (line.start + self.column(st, app, i)).min(line.end - 1)
        })
    }
    /// The row or cell that is as far away from `i` as the list is high.
    pub(super) fn a_page_from(&self, st: &ListState, app: &S, i: usize, dir: isize) -> usize {
        let view = (st.scroll.viewport.h - self.list.inset.vertical()).max(1.0) as f64;
        let line = self.line(st, app, st.heights.index_at(self.line_place(st, app, i).0 + dir as f64 * view + 0.5));
        if line.contains(&i) {
            return self.next_to(st, app, i, Way::Line(dir));
        }
        (line.start + self.column(st, app, i)).min(line.end - 1)
    }

    // ---- selecting with a rectangle ------------------------------------------------

    /// Notes where the pointer went down, for a rectangle from there.
    pub(super) fn band(&self, st: &ListState, app: &S, from: Point) -> Band {
        let (x, y) = self.in_content(st, from);
        let line = if self.list.count == 0 { 0 } else { self.line(st, app, st.heights.index_at(y)).start };
        Band { from, line, corner: pt(x, (y - st.heights.top(line)) as f32), at: st.scroll.position() }
    }
    /// A place in the list, from the corner of the first cell.
    fn in_content(&self, st: &ListState, p: Point) -> (f32, f64) {
        let inset = self.list.inset;
        (p.x - inset.left + st.scroll.offset.x, (p.y - inset.top) as f64 + st.scroll.position())
    }
    /// Selects the cells that the rectangle touches.
    pub(super) fn select_band(&self, st: &mut ListState, cx: &mut EventCx<S>) {
        cx.request_frame();
        let (Some(cells), Some(to), Some(b)) = (self.list.cells, st.sweep, &mut st.band) else { return };
        b.at = st.scroll.position();
        let (corner, line) = (b.corner, b.line);
        let n = self.list.count;
        if n == 0 {
            return;
        }
        let from = st.heights.top(line.min(n - 1)) + corner.y as f64;
        let (x, y) = self.in_content(st, to);
        let (top, bottom) = (from.min(y), from.max(y));
        let step = st.cell + cells.gap.columns;
        // The first column that ends beyond the left side, and the first beyond the right one.
        let first = (((x.min(corner.x) - st.cell) / step).floor() + 1.0).max(0.0) as usize;
        let end = ((x.max(corner.x) / step).ceil().max(0.0) as usize).min(st.columns);
        let mut chosen = Selection::new();
        let mut line = self.line(st, cx.app, st.heights.index_at(top));
        let mut at = st.heights.top(line.start);
        while at < bottom {
            let h: f64 = line.clone().map(|i| st.heights.get(i) as f64).sum();
            let title = if self.begins_section(cx.app, line.start) { TITLE as f64 } else { 0.0 };
            if at + title < bottom && at + h - cells.gap.lines as f64 > top {
                chosen.insert_range((line.start + first).min(line.end)..(line.start + end).min(line.end));
            }
            if line.end >= n {
                break;
            }
            (at, line) = (at + h, self.line(st, cx.app, line.end));
        }
        let ends = chosen.first().zip(chosen.last());
        let (pivot, cursor) = ends.map(|(a, b)| if y < from { (b, a) } else { (a, b) }).unzip();
        (st.cursor, st.pivot, st.cursor_key, st.column) = (cursor, pivot, None, None);
        self.select(cx, chosen);
    }
    pub(super) fn paint_band(&self, st: &ListState, cx: &mut PaintCx<S>, x: f32) {
        let (Some(b), Some(to)) = (&st.band, st.sweep) else { return };
        let y = st.heights.top(b.line) - st.scroll.position() + (b.corner.y + self.list.inset.top) as f64;
        let r = cx.bounds();
        // Far away, it does not have to be exact.
        let from = pt(x + b.corner.x, y.clamp(-1000.0, r.h as f64 + 1000.0) as f32);
        let band = Rect::from_points(from, to).translate(r.origin());
        let tint = cx.env().tint;
        cx.scene.fill(band, 3.0, tint.alpha(0.14));
        cx.scene.stroke(band, 3.0, 1.0, tint.alpha(0.6));
    }

    // ---- moving a cell --------------------------------------------------------------

    /// How far cell `k` is from its place while it makes room, where `to` is. Rows go up or
    /// down `by`.
    pub(super) fn aside(&self, st: &ListState, k: usize, to: usize, by: f32) -> Point {
        let Some(to) = st.rows.get(to).filter(|_| self.list.cells.is_some()) else { return pt(0.0, by) };
        let from = &st.rows[k];
        pt(to.x - from.x, to.top + to.lead - from.top - from.lead)
    }
    /// Finds the place that the dragged cell is closest to, and returns its position.
    pub(super) fn drag_target_of_cell(&self, st: &mut ListState, x: f32, base: f32) -> Option<Point> {
        let (start, w, view) = (st.start, st.cell, st.scroll.viewport);
        let d = st.drag.as_mut()?;
        let own = st.rows.get(d.from.checked_sub(start)?)?;
        let way = d.now - d.start;
        let p = d.start + pt(catch_up(way.x, d.slack.x), catch_up(way.y, d.slack.y)) - d.grab;
        let p = pt(p.x.clamp(-w / 2.0, view.w - w / 2.0), p.y.clamp(-own.h / 2.0, view.h - own.h / 2.0));
        let at = p + pt(0.0, own.lead);
        let away = |r: &Row| (pt(x + r.x, base + r.top + r.lead) - at).length();
        let nearest = (0..st.rows.len()).min_by(|a, b| away(&st.rows[*a]).total_cmp(&away(&st.rows[*b])))?;
        d.to = start + nearest;
        Some(p)
    }
}
