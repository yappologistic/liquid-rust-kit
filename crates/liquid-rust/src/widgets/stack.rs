//! Layout containers.

use crate::el::within_reach;
use crate::{
    Align, Animated, Children, Color, Constraints, El, Env, Event, EventCx, Insets, Key, LayoutCx, Modifiers, NamedKey,
    PaintCx, Point, Rect, Size, Spring, View, Widget, pt, rect, size,
};

/// How children are spread along a row or column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    /// At the leading or top end.
    #[default]
    Start,
    /// In the middle.
    Center,
    /// At the trailing or bottom end.
    End,
    /// The first and last child touch the ends.
    SpaceBetween,
}

/// Arranges children in a line. Create one with [`row`] or [`column()`].
///
/// Children get their natural size. If they do not fit, the largest ones give way
/// first. Children with [`flex`](View::flex) share whatever space is left.
#[must_use]
pub struct Stack<S: 'static> {
    horizontal: bool,
    gap: f32,
    align: Align,
    justify: Justify,
    children: Vec<El<S>>,
}

/// Places children next to each other, vertically centred.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// row((icon(icons::USER), text("Ada"), spacer(), button("Message"))).gap(12.0)
/// # }
/// ```
pub fn row<S: 'static>(children: impl Children<S>) -> Stack<S> {
    Stack {
        horizontal: true,
        gap: 8.0,
        align: Align::Center,
        justify: Justify::Start,
        children: children.into_children(),
    }
}
/// Places children one below the other, aligned to the leading edge.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// column((text("Kyoto").title(), text("12 photos").secondary())).gap(2.0).items(Align::Center)
/// # }
/// ```
pub fn column<S: 'static>(children: impl Children<S>) -> Stack<S> {
    Stack { horizontal: false, align: Align::Start, ..row(children) }
}

impl<S: 'static> Stack<S> {
    /// Space between children. The default is 8.
    pub fn gap(mut self, g: f32) -> Self {
        self.gap = or_none(g);
        self
    }
    /// Position of children across the stack.
    pub fn items(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
    /// Position of children along the stack.
    pub fn justify(mut self, j: Justify) -> Self {
        self.justify = j;
        self
    }
    /// Adds a view after the others.
    pub fn child(mut self, v: impl View<S>) -> Self {
        self.children.push(v.el());
        self
    }
    /// Adds several views after the others.
    pub fn children(mut self, v: impl Children<S>) -> Self {
        self.children.extend(v.into_children());
        self
    }
}
impl<S: 'static> View<S> for Stack<S> {
    fn el(self) -> El<S> {
        let Stack { horizontal, gap, align, justify, children } = self;
        El::with_children(Line { horizontal, gap, align, justify }, children)
    }
}

struct Line {
    horizontal: bool,
    gap: f32,
    align: Align,
    justify: Justify,
}
impl Line {
    /// Swaps width and height for columns, so that `w` is always the main axis.
    fn s(&self, s: Size) -> Size {
        if self.horizontal { s } else { size(s.h, s.w) }
    }
    fn p(&self, main: f32, cross: f32) -> Point {
        if self.horizontal { pt(main, cross) } else { pt(cross, main) }
    }
    fn con(&self, min: Size, max: Size) -> Constraints {
        Constraints::new(self.s(min), self.s(max))
    }
}

/// Reduces sizes until they add up to `avail`, taking from the largest first.
fn shrink_to_fit(sizes: &mut [(usize, f32)], avail: f32) {
    sizes.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut left = avail.max(0.0);
    let n = sizes.len();
    for (i, s) in sizes.iter_mut().enumerate() {
        s.1 = s.1.min(left / (n - i) as f32);
        left -= s.1;
    }
}

impl<S: 'static> Widget<S> for Line {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let n = cx.child_count();
        let (min, max) = (self.s(c.min), self.s(c.max));
        let present = (0..n).filter(|i| !cx.child_absent(*i)).count();
        let gaps = self.gap * present.saturating_sub(1) as f32;
        let tight_cross = min.h == max.h;
        let stretch = |cx: &LayoutCx<S>, i: usize| cx.child_align(i).unwrap_or(self.align) == Align::Stretch;
        let cross_min = |cx: &LayoutCx<S>, i: usize| if tight_cross && stretch(cx, i) { max.h } else { 0.0 };

        let total_flex: f32 = (0..n).map(|i| cx.child_flex(i)).sum();
        let flexible = total_flex > 0.0 && max.w.is_finite();
        let mut sizes = vec![Size::ZERO; n];
        let mut used = gaps;
        for (i, out) in sizes.iter_mut().enumerate() {
            if flexible && cx.child_flex(i) > 0.0 {
                continue;
            }
            let k = self.con(size(0.0, cross_min(cx, i)), size(f32::INFINITY, max.h));
            *out = self.s(cx.layout_child(i, k));
            used += out.w;
        }
        if used > max.w + 0.01 {
            let mut fixed: Vec<_> =
                (0..n).filter(|i| !(flexible && cx.child_flex(*i) > 0.0)).map(|i| (i, sizes[i].w)).collect();
            shrink_to_fit(&mut fixed, max.w - gaps);
            for (i, w) in fixed {
                if w + 0.01 < sizes[i].w {
                    let k = self.con(size(0.0, cross_min(cx, i)), size(w, max.h));
                    sizes[i] = self.s(cx.layout_child(i, k));
                }
            }
            used = gaps + sizes.iter().map(|s| s.w).sum::<f32>();
        }
        if flexible {
            let free = (max.w - used).max(0.0);
            for (i, out) in sizes.iter_mut().enumerate() {
                let f = cx.child_flex(i);
                if f > 0.0 {
                    let w = free * f / total_flex;
                    *out = self.s(cx.layout_child(i, self.con(size(w, cross_min(cx, i)), size(w, max.h))));
                    // Remaining children must not be affected by one that overflows.
                    out.w = w;
                }
            }
            used = used.max(max.w);
        }

        let baseline_row =
            self.horizontal && (0..n).any(|i| cx.child_align(i).unwrap_or(self.align) == Align::Baseline);
        let mut top = 0f32;
        if baseline_row {
            for (i, s) in sizes.iter().enumerate() {
                if cx.child_align(i).unwrap_or(self.align) == Align::Baseline {
                    top = top.max(cx.child_baseline(i).unwrap_or(s.h));
                }
            }
        }
        let mut cross = min.h;
        for (i, s) in sizes.iter().enumerate() {
            let shift = if baseline_row && cx.child_align(i).unwrap_or(self.align) == Align::Baseline {
                top - cx.child_baseline(i).unwrap_or(s.h)
            } else {
                0.0
            };
            cross = cross.max(s.h + shift);
        }
        cross = cross.min(max.h);
        if !tight_cross {
            for (i, s) in sizes.iter_mut().enumerate() {
                if stretch(cx, i) && s.h != cross {
                    let w = s.w;
                    *s = self.s(cx.layout_child(i, self.con(size(w, cross), size(w, cross))));
                }
            }
        }

        let spread = self.justify != Justify::Start && max.w.is_finite();
        let main = if spread { max.w } else { used.clamp(min.w, max.w.max(min.w)) };
        let free = (main - used).max(0.0);
        let (mut at, extra) = match self.justify {
            Justify::Start => (0.0, 0.0),
            Justify::Center => (free / 2.0, 0.0),
            Justify::End => (free, 0.0),
            Justify::SpaceBetween if present > 1 => (0.0, free / (present - 1) as f32),
            Justify::SpaceBetween => (0.0, 0.0),
        };
        // Whole device pixels keep edges sharp, and motion as fine as the screen allows.
        let scale = cx.scale_factor();
        let snap = |v: f32| (v * scale).round() / scale;
        let mut baseline = None;
        for (i, s) in sizes.iter().enumerate() {
            let y = match cx.child_align(i).unwrap_or(self.align) {
                Align::Start | Align::Stretch => 0.0,
                Align::Center => (cross - s.h) / 2.0,
                Align::End => cross - s.h,
                Align::Baseline if self.horizontal => top - cx.child_baseline(i).unwrap_or(s.h),
                Align::Baseline => 0.0,
            };
            let p = self.p(snap(at), snap(y));
            cx.place_child(i, p);
            if baseline.is_none() {
                baseline = cx.child_baseline(i).map(|b| b + p.y);
            }
            if !cx.child_absent(i) {
                at += s.w + self.gap + extra;
            }
        }
        cx.set_baseline(baseline);
        c.clamp(self.s(size(main, cross)))
    }
}

/// Takes up free space in a row or column.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// row((text("Total"), spacer(), text("24.50")))
/// # }
/// ```
pub fn spacer<S: 'static>() -> El<S> {
    View::<S>::flex((), 1.0)
}
/// A fixed gap in a row or column.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// column((text("Welcome").title(), gap(24.0), button("Start")))
/// # }
/// ```
pub fn gap<S: 'static>(length: f32) -> El<S> {
    View::<S>::size((), length, length)
}

/// Layers children on top of each other; the last one is in front. Each child gets the
/// full space, so use [`position_in`](View::position_in) to put it somewhere.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { photo: Image }
/// # fn view(app: &App) -> impl View<App> {
/// # let photo = image(app.photo.clone());
/// layers((photo.fill(), text("Kyoto").headline().padding(16.0).position_in(Align::Start, Align::End)))
/// # }
/// ```
pub fn layers<S: 'static>(children: impl Children<S>) -> El<S> {
    El::with_children(Layers, children.into_children())
}
struct Layers;
impl<S: 'static> Widget<S> for Layers {
    type State = ();
}

/// Lets children flow into as many lines as needed.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { tags: Vec<String> }
/// # fn view(app: &App) -> impl View<App> {
/// wrap_row(8.0, app.tags.iter().map(chip))
/// # }
/// ```
pub fn wrap_row<S: 'static>(gap: impl Into<Gaps>, children: impl Children<S>) -> El<S> {
    El::with_children(Flow { gap: gap.into().or_none() }, children.into_children())
}
struct Flow {
    gap: Gaps,
}
impl<S: 'static> Widget<S> for Flow {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let (mut x, mut y, mut line_h, mut w) = (0f32, 0f32, 0f32, 0f32);
        let mut line: Vec<(usize, f32)> = Vec::new();
        // Children of different heights are centred on their line, as in a row.
        let finish = |cx: &mut LayoutCx<S>, line: &mut Vec<(usize, f32)>, y: f32, h: f32| {
            for (i, x) in line.drain(..) {
                cx.place_child(i, pt(x, y + (h - cx.child_size(i).h) / 2.0));
            }
        };
        for i in 0..cx.child_count() {
            let s = cx.layout_child(i, Constraints::up_to(size(c.max.w, f32::INFINITY)));
            if cx.child_absent(i) {
                continue;
            }
            if x > 0.0 && x + s.w > c.max.w + 0.01 {
                finish(cx, &mut line, y, line_h);
                y += line_h + self.gap.lines;
                (x, line_h) = (0.0, 0.0);
            }
            line.push((i, x));
            x += s.w + self.gap.columns;
            line_h = line_h.max(s.h);
            w = w.max(x - self.gap.columns);
        }
        finish(cx, &mut line, y, line_h);
        c.clamp(size(w, y + line_h))
    }
}

/// Columns of equal width that adapt to the space: as many as fit with at least
/// `min_width` each. All cells are built, so use [`lazy_grid`](crate::lazy_grid()) for more than
/// a few hundred.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { photos: Vec<Image> }
/// # fn view(app: &App) -> impl View<App> {
/// grid(160.0, 12.0, app.photos.iter().map(|p| image(p.clone()).aspect_ratio(1.0)))
/// # }
/// ```
pub fn grid<S: 'static>(min_width: f32, gap: impl Into<Gaps>, children: impl Children<S>) -> El<S> {
    El::with_children(Grid { min_width, gap: gap.into().or_none(), columns: None }, children.into_children())
}
/// A fixed number of columns of equal width.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// grid_columns(3, 8.0, (1..=9).map(|n| button(n.to_string()).fill_width()))
/// # }
/// ```
pub fn grid_columns<S: 'static>(columns: usize, gap: impl Into<Gaps>, children: impl Children<S>) -> El<S> {
    El::with_children(
        Grid { min_width: 0.0, gap: gap.into().or_none(), columns: Some(columns.max(1)) },
        children.into_children(),
    )
}
/// The space between the cells of a grid, or in a flow: the same in both directions, or `(columns, lines)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gaps {
    /// Between columns.
    pub columns: f32,
    /// Between lines.
    pub lines: f32,
}
impl Gaps {
    fn or_none(self) -> Self {
        Gaps { columns: or_none(self.columns), lines: or_none(self.lines) }
    }
}
/// No gap instead of one that is not a number or has no end.
pub(crate) fn or_none(gap: f32) -> f32 {
    if gap.is_finite() { within_reach(gap) } else { 0.0 }
}
pub(crate) fn insets(i: impl Into<Insets>) -> Insets {
    let i = i.into();
    Insets::new(or_none(i.top), or_none(i.right), or_none(i.bottom), or_none(i.left))
}
impl From<f32> for Gaps {
    fn from(g: f32) -> Self {
        Gaps { columns: g, lines: g }
    }
}
impl From<(f32, f32)> for Gaps {
    fn from((columns, lines): (f32, f32)) -> Self {
        Gaps { columns, lines }
    }
}
/// Lets the children glide to their new places when the number of columns changes, such as
/// when a sidebar opens. Otherwise they stay where the layout has put them.
#[derive(Default)]
struct Reflow {
    columns: usize,
    /// Where the children were when that happened, and where they belong.
    from: Vec<Point>,
    to: Vec<Point>,
    way: Animated<f32>,
}
impl Reflow {
    fn at(&self, i: usize) -> Point {
        self.from.get(i).map_or(self.to[i], |from| from.lerp(self.to[i], self.way.value()))
    }
    fn layout(&mut self, columns: usize, to: Vec<Point>) {
        if self.columns != columns && self.to.len() == to.len() {
            self.from = (0..to.len()).map(|i| self.at(i)).collect();
            self.way.snap(0.0);
        } else if self.to.len() != to.len() {
            self.from.clear();
        }
        (self.columns, self.to) = (columns, to);
    }
    fn paint<S: 'static>(&mut self, cx: &mut PaintCx<S>) {
        if !self.from.is_empty() {
            if cx.animate(&mut self.way, 1.0, Spring::SMOOTH) == 1.0 {
                self.from.clear();
            }
            for i in 0..self.to.len() {
                cx.place_child(i, self.at(i));
            }
        }
        cx.paint_children();
    }
}

struct Grid {
    min_width: f32,
    gap: Gaps,
    columns: Option<usize>,
}
impl<S: 'static> Widget<S> for Grid {
    type State = Reflow;
    fn layout(&mut self, st: &mut Reflow, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let cells: Vec<usize> = (0..cx.child_count()).filter(|i| !cx.child_absent(*i)).collect();
        let n = cells.len();
        let (g, between) = (self.gap.columns, self.gap.lines);
        let w = if c.max.w.is_finite() { c.max.w } else { (self.min_width.max(80.0) + g) * n as f32 - g };
        let fit = ((w + g) / (self.min_width + g).max(1.0)).floor().max(1.0) as usize;
        let cols = self.columns.unwrap_or(fit);
        let cell = ((w - g * (cols - 1) as f32) / cols as f32).max(0.0);
        let (mut y, mut at) = (0.0, vec![Point::ZERO; cx.child_count()]);
        for line in cells.chunks(cols) {
            let mut h = 0f32;
            for &i in line {
                h = h.max(cx.layout_child(i, Constraints::new(size(cell, 0.0), size(cell, f32::INFINITY))).h);
            }
            for (column, &i) in line.iter().enumerate() {
                // Cells in a line have equal height, so that cards line up.
                if cx.child_size(i).h != h {
                    cx.layout_child(i, Constraints::tight(size(cell, h)));
                }
                at[i] = pt(column as f32 * (cell + g), y);
                cx.place_child(i, at[i]);
            }
            y += h + between;
        }
        st.layout(cols, at);
        c.clamp(size(w.max(0.0), (y - between).max(0.0)))
    }
    fn paint(&mut self, st: &mut Reflow, cx: &mut PaintCx<S>) {
        st.paint(cx);
    }
    fn env(&self, env: &mut Env) {
        env.grid = true;
    }
    /// The arrow keys go from cell to cell, unless what is inside uses them itself.
    fn event(&mut self, st: &mut Reflow, cx: &mut EventCx<S>, e: &Event) {
        let Event::KeyDown(k) = e else { return };
        if k.mods != Modifiers::NONE || cx.core.key_taken {
            return;
        }
        let line = st.columns as isize;
        let by = match k.key {
            Key::Named(NamedKey::ArrowLeft) => -1,
            Key::Named(NamedKey::ArrowRight) => 1,
            Key::Named(NamedKey::ArrowUp) => -line,
            Key::Named(NamedKey::ArrowDown) => line,
            _ => return,
        };
        let Some(at) = cx.focused_child() else { return };
        // Past cells without anything to focus.
        let mut next = at.checked_add_signed(by).filter(|i| *i < cx.children.len());
        while let Some(i) = next {
            if cx.enter_child(i) {
                return cx.stop();
            }
            next = i.checked_add_signed(by).filter(|i| *i < cx.children.len());
        }
    }
}

/// Columns of equal width for children of different heights, such as the cards of a
/// dashboard. Each child goes where there is most room, so that no gaps remain. As many
/// columns as fit with at least `min_width` each, but no more than there are children.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { notes: Vec<String> }
/// # fn view(app: &App) -> impl View<App> {
/// masonry(240.0, 16.0, app.notes.iter().map(|n| card(text(n))))
/// # }
/// ```
pub fn masonry<S: 'static>(min_width: f32, gap: impl Into<Gaps>, children: impl Children<S>) -> El<S> {
    El::with_children(Masonry { min_width, gap: gap.into().or_none() }, children.into_children())
}
struct Masonry {
    min_width: f32,
    gap: Gaps,
}
impl<S: 'static> Widget<S> for Masonry {
    type State = Reflow;
    fn layout(&mut self, st: &mut Reflow, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let cells: Vec<usize> = (0..cx.child_count()).filter(|i| !cx.child_absent(*i)).collect();
        let (g, lines) = (self.gap.columns, self.gap.lines);
        let w = if c.max.w.is_finite() { c.max.w } else { (self.min_width.max(80.0) + g) * cells.len() as f32 - g };
        let fit = ((w + g) / (self.min_width + g).max(1.0)).floor().max(1.0) as usize;
        let cols = fit.min(cells.len()).max(1);
        let cell = ((w - g * (cols - 1) as f32) / cols as f32).max(0.0);
        let (mut ends, mut at) = (vec![0f32; cols], vec![Point::ZERO; cx.child_count()]);
        for i in cells {
            let h = cx.layout_child(i, Constraints::new(size(cell, 0.0), size(cell, f32::INFINITY))).h;
            // Ties go to the first column, so that the first children form the first line.
            let column = (0..cols).fold(0, |best, k| if ends[k] < ends[best] - 0.5 { k } else { best });
            at[i] = pt(column as f32 * (cell + g), ends[column]);
            cx.place_child(i, at[i]);
            ends[column] += h + lines;
        }
        let h = ends.iter().fold(0f32, |a, b| a.max(*b)) - lines;
        st.layout(cols, at);
        c.clamp(size(w.max(0.0), h.max(0.0)))
    }
    fn paint(&mut self, st: &mut Reflow, cx: &mut PaintCx<S>) {
        st.paint(cx);
    }
}

/// A thin separator line across a row or column.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// column((text("Above"), divider(), text("Below")))
/// # }
/// ```
pub fn divider() -> Divider {
    Divider { vertical: false, inset: Insets::ZERO, color: None }
}
/// A thin line. Create one with [`divider`].
#[must_use]
pub struct Divider {
    vertical: bool,
    inset: Insets,
    color: Option<Color>,
}
impl Divider {
    /// For use in rows. Its height is that of the tallest neighbour.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
    /// Space at the leading end, to line up with text after an icon.
    pub fn leading(mut self, i: f32) -> Self {
        self.inset.left = i;
        self
    }
    /// Overrides the colour of the theme.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
}
impl<S: 'static> View<S> for Divider {
    fn el(self) -> El<S> {
        let mut e = El::new(self);
        e.align = Some(Align::Stretch);
        e
    }
}
impl<S: 'static> Widget<S> for Divider {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        // One device pixel, whatever the scale.
        let px = 1.0 / cx.scale_factor();
        let s = if self.vertical { size(px, c.min.h) } else { size(c.min.w, px) };
        c.clamp(s)
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let c = self.color.unwrap_or(cx.theme().colors.separator);
        let px = 1.0 / cx.scale_factor();
        let b = cx.bounds().inset(self.inset);
        let snap = |v: f32| (v / px).round() * px;
        let r: Rect = if self.vertical { rect(snap(b.x), b.y, px, b.h) } else { rect(b.x, snap(b.y), b.w, px) };
        cx.scene.fill(r, 0.0, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_takes_from_the_largest() {
        let mut s = vec![(0, 100.0), (1, 20.0), (2, 200.0)];
        shrink_to_fit(&mut s, 180.0);
        s.sort_by_key(|s| s.0);
        assert_eq!(s, vec![(0, 80.0), (1, 20.0), (2, 80.0)]);
    }
}
