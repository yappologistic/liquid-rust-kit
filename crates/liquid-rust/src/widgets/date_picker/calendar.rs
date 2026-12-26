//! A month at a glance.

use std::rc::Rc;

use super::super::badge::also;
use super::{Date, DateLocale, Weekday};
use crate::{
    AccessCx, Animated, Binding, Color, Constraints, Corners, Cx, El, Emphasis, Event, EventCx, Key, KeyEvent,
    LayoutCx, Local, NamedKey, PaintCx, Point, PointerButton, PressState, Rect, Size, Spring, TextOptions, View,
    WheelPhase, Widget, icon_button, icons, impl_view, pt, rect, row, size, spacer, with_state,
};

/// The first and the last day of a selection, both included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DateRange {
    /// The first day.
    pub start: Date,
    /// The last day, which is part of the range.
    pub end: Date,
}
impl DateRange {
    /// Accepts the days in either order.
    pub fn new(a: Date, b: Date) -> Self {
        DateRange { start: a.min(b), end: a.max(b) }
    }
    /// Number of days, at least 1.
    pub fn days(&self) -> i64 {
        self.end.days_since(self.start) + 1
    }
    /// Whether `d` lies between the ends or is one of them.
    pub fn contains(&self, d: Date) -> bool {
        (self.start..=self.end).contains(&d)
    }
}

/// What a [`calendar`] can edit: a [`Date`], an `Option<Date>` that may start out
/// empty, or a [`DateRange`].
pub trait DateValue: Copy + 'static {
    /// Whether the user picks two days instead of one.
    const RANGE: bool = false;
    /// What is selected, if anything.
    fn range(self) -> Option<DateRange>;
    /// The value for a new selection.
    fn from_range(r: DateRange) -> Self;
}
impl DateValue for Date {
    fn range(self) -> Option<DateRange> {
        Some(DateRange::new(self, self))
    }
    fn from_range(r: DateRange) -> Self {
        r.start
    }
}
impl DateValue for Option<Date> {
    fn range(self) -> Option<DateRange> {
        self.and_then(Date::range)
    }
    fn from_range(r: DateRange) -> Self {
        Some(r.start)
    }
}
impl DateValue for DateRange {
    const RANGE: bool = true;
    fn range(self) -> Option<DateRange> {
        Some(DateRange::new(self.start, self.end))
    }
    fn from_range(r: DateRange) -> Self {
        r
    }
}
impl DateValue for Option<DateRange> {
    const RANGE: bool = true;
    fn range(self) -> Option<DateRange> {
        self.and_then(DateRange::range)
    }
    fn from_range(r: DateRange) -> Self {
        Some(r)
    }
}

/// A [`DateValue`] or a [`Binding`] to one, as accepted by [`calendar`].
pub trait DateSource<S: 'static> {
    /// What is being picked.
    type Value: DateValue;
    /// The value and how to change it.
    fn binding(self) -> Binding<S, Self::Value>;
}
impl<S: 'static, V: DateValue> DateSource<S> for Binding<S, V> {
    type Value = V;
    fn binding(self) -> Self {
        self
    }
}
impl<S: 'static, V: DateValue> DateSource<S> for V {
    type Value = V;
    fn binding(self) -> Binding<S, V> {
        self.into()
    }
}

/// Shows a month and lets the user pick days. Create one with [`calendar`].
#[must_use]
pub struct Calendar<S: 'static, V> {
    value: Binding<S, V>,
    locale: Rc<DateLocale>,
    week_start: Option<Weekday>,
    min: Date,
    max: Date,
    today: Option<Date>,
    allowed: Option<Rc<dyn Fn(Date) -> bool>>,
    marks: Option<Rc<dyn Fn(Date) -> Option<Color>>>,
    closes: bool,
}

/// A month grid. Whether it selects one day or a range depends on the type of the
/// value, see [`DateValue`].
///
/// ```
/// # use liquid_rust::*;
/// # struct App { due: Option<Date>, stay: DateRange }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # show(
/// calendar(bind!(app.due)) // app.due: Date or Option<Date>
/// # ); show(
/// calendar(bind!(app.stay)).min(Date::today()) // app.stay: DateRange
/// # );
/// # }
/// ```
///
/// Arrow keys move by day and week, Page Up and Down by month and with Shift by year,
/// Home and End within the week. The title zooms out to months and years.
pub fn calendar<S: 'static, B: DateSource<S>>(value: B) -> Calendar<S, B::Value> {
    Calendar {
        value: value.binding(),
        locale: DateLocale::shared(),
        week_start: None,
        min: Date::MIN,
        max: Date::MAX,
        today: None,
        allowed: None,
        marks: None,
        closes: false,
    }
}
impl<S: 'static, V: DateValue> Calendar<S, V> {
    /// Runs when the user picks something.
    pub fn on_change(mut self, f: impl Fn(&mut S, V, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// Names and conventions; the default comes from [`DateLocale::set_default`].
    pub fn locale(mut self, l: impl Into<Rc<DateLocale>>) -> Self {
        self.locale = l.into();
        self
    }
    /// Overrides the first day of the week.
    pub fn week_start(mut self, d: Weekday) -> Self {
        self.week_start = Some(d);
        self
    }
    /// The first day that can be picked.
    pub fn min(mut self, d: Date) -> Self {
        self.min = d;
        self
    }
    /// The last day that can be picked.
    pub fn max(mut self, d: Date) -> Self {
        self.max = d;
        self
    }
    /// Overrides which day is marked as today. The default is [`Date::today`].
    pub fn today(mut self, d: Date) -> Self {
        self.today = Some(d);
        self
    }
    /// Only days for which `f` is true can be picked.
    pub fn allow(mut self, f: impl Fn(Date) -> bool + 'static) -> Self {
        self.allowed = Some(Rc::new(f));
        self
    }
    /// Puts a dot below days, for example those with events.
    pub fn marks(mut self, f: impl Fn(Date) -> Option<Color> + 'static) -> Self {
        self.marks = Some(Rc::new(f));
        self
    }
    /// Closes the surrounding overlay once a day has been picked.
    pub(super) fn closes_overlay(mut self) -> Self {
        self.closes = true;
        self
    }

    fn can_pick(&self, d: Date) -> bool {
        (self.min..=self.max).contains(&d) && self.allowed.as_ref().is_none_or(|f| f(d))
    }
    fn limit(&self, d: Date) -> Date {
        // `clamp` would panic if the limits are the wrong way round.
        d.min(self.max).max(self.min)
    }
}

/// How far the calendar is zoomed out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Level {
    #[default]
    Days,
    Months,
    Years,
}
impl Level {
    fn columns(self) -> usize {
        if self == Level::Days { 7 } else { 3 }
    }
    fn rows(self) -> usize {
        if self == Level::Days { 6 } else { 4 }
    }
    /// Moves by cells.
    fn step(self, d: Date, n: i32) -> Date {
        match self {
            Level::Days => d.add_days(n as i64),
            Level::Months => d.add_months(n),
            Level::Years => d.add_years(n),
        }
    }
    fn step_page(self, d: Date, n: i32) -> Date {
        match self {
            Level::Days => d.add_months(n),
            Level::Months => d.add_years(n),
            Level::Years => d.add_years(n.saturating_mul(12)),
        }
    }
    fn page(self, d: Date) -> i32 {
        match self {
            Level::Days => d.month_index(),
            Level::Months => d.year(),
            Level::Years => d.year().div_euclid(12),
        }
    }
    /// Whether two dates share a cell.
    fn same_cell(self, a: Date, b: Date) -> bool {
        match self {
            Level::Days => a == b,
            Level::Months => a.month_index() == b.month_index(),
            Level::Years => a.year() == b.year(),
        }
    }
}

/// Where the user is in the calendar, which is not the app's business.
struct Nav {
    /// Any day on the page being shown.
    shown: Date,
    cursor: Date,
    level: Level,
    /// Pages between the current page and what is on screen.
    slide: Animated<f32>,
    appear: Animated<f32>,
    /// The first day of a range while the second one is being picked.
    anchor: Option<Date>,
    hover: Option<Date>,
    pressed: Option<Date>,
    selected: Option<DateRange>,
    /// Centre of the selected day, so that it can move from day to day.
    dot: Animated<Point>,
    /// How far fingers have moved sideways, until that turned the page.
    swipe: Option<f32>,
    swiped_at: f64,
}
impl Nav {
    fn new(selected: Option<DateRange>, at: Date) -> Self {
        Nav {
            shown: at,
            cursor: at,
            level: Level::Days,
            slide: Animated::new(0.0),
            appear: Animated::new(1.0),
            anchor: None,
            hover: None,
            pressed: None,
            selected,
            dot: Animated::default(),
            swipe: None,
            swiped_at: 0.0,
        }
    }
    /// Moves to the page with `d`.
    fn show(&mut self, d: Date) {
        let by = self.level.page(d) - self.level.page(self.shown);
        self.shown = d;
        if by != 0 {
            // Long jumps look like a single page turn. The speed is kept, so that
            // quick clicks run together.
            let speed = self.slide.velocity();
            self.slide.snap(self.slide.value() + by.signum() as f32);
            self.slide.set_velocity(speed);
            self.slide.set_target(0.0);
            self.dot = Animated::default();
            self.hover = None;
        }
    }
    fn set_level(&mut self, l: Level) {
        self.level = l;
        self.slide = Animated::new(0.0);
        self.appear = Animated::new(0.0);
        self.hover = None;
        self.dot = Animated::default();
    }
}

impl<S: 'static, V: DateValue> View<S> for Calendar<S, V> {
    fn el(self) -> El<S> {
        let selected = self.value.value.range();
        let first = self.limit(selected.map_or_else(|| self.today.unwrap_or_else(Date::today), |r| r.start));
        with_state(
            move || Nav::new(selected, first),
            move |nav| {
                {
                    let mut n = nav.borrow_mut();
                    if n.selected != selected {
                        n.selected = selected;
                        if let Some(r) = selected.filter(|r| !r.contains(n.cursor) || !V::RANGE) {
                            n.cursor = r.start;
                            n.show(r.start);
                        }
                    }
                }
                let cal = Rc::new(self);
                let header = Self::header(&cal, nav);
                let grid_first = cal.closes;
                let grid = El::new(Grid { cal, nav: nav.clone(), children: Vec::new() });
                El::with_children(Page { grid_first }, if grid_first { vec![grid, header] } else { vec![header, grid] })
            },
        )
    }
}

impl<S: 'static, V: DateValue> Calendar<S, V> {
    /// What is shown, such as "June 2026".
    fn page_name(&self, n: &Nav) -> String {
        let shown = n.shown;
        match n.level {
            Level::Days => as_title(&self.locale.format_month(shown)),
            Level::Months => self.locale.digits(shown.year()),
            Level::Years => {
                let first = shown.year().div_euclid(12) * 12;
                self.locale.digits(format!("{first} – {}", first + 11))
            }
        }
    }
    /// The name of what is shown, and buttons to go elsewhere.
    fn header(cal: &Rc<Self>, nav: &Local<Nav>) -> El<S> {
        let n = nav.borrow();
        let name = cal.page_name(&n);
        let arrow = |icon, label: &str, by| {
            let possible = cal.can_turn(&n, by);
            let (cal, nav) = (cal.clone(), nav.clone());
            icon_button(icon, label)
                .plain()
                .on_press(move |_, _| cal.turn(&mut nav.borrow_mut(), by))
                .disabled(!possible)
        };
        row((
            Title { name, nav: nav.clone(), last: n.level == Level::Years },
            spacer(),
            arrow(icons::CHEVRON_LEFT, &cal.locale.previous, -1),
            arrow(icons::CHEVRON_RIGHT, &cal.locale.next, 1),
        ))
        .gap(2.0)
        .el()
    }
}

/// Many languages write months with a small letter, but not at the beginning.
fn as_title(t: &str) -> String {
    let mut rest = t.chars();
    rest.next().map(|c| c.to_uppercase().chain(rest).collect()).unwrap_or_default()
}

/// Puts the header above the grid and makes it just as wide.
struct Page {
    /// Popovers focus what comes first, and there the arrow keys should pick a day.
    grid_first: bool,
}
impl<S: 'static> Widget<S> for Page {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let top = cx.env().size.height() + 4.0;
        let (at, header) = if self.grid_first { (0, 1) } else { (1, 0) };
        let grid = cx.layout_child(at, c.shrink(0.0, top));
        cx.layout_child(header, Constraints::tight(size(grid.w, top - 4.0)));
        cx.place_child(at, pt(0.0, top));
        c.clamp(size(grid.w, grid.h + top))
    }
}

/// Names the page and zooms out.
struct Title {
    name: String,
    nav: Local<Nav>,
    last: bool,
}
impl_view!(Title);
impl Title {
    fn text<S: 'static>(&self, env: &crate::Env, width: f32, cx: &mut PaintCx<S>) -> std::sync::Arc<crate::TextLayout> {
        cx.text(&self.name, &title_font(env), TextOptions::single_line(width))
    }
}
fn title_font(env: &crate::Env) -> crate::TextStyle {
    env.theme.typography.headline.clone().size(env.size.font_size() * 1.12).weight(650.0)
}
impl<S: 'static> Widget<S> for Title {
    type State = PressState;
    fn layout(&mut self, _: &mut PressState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let t = cx.text(&self.name, &title_font(&env), TextOptions::default()).size();
        c.clamp(size((t.w + 8.0 + env.size.icon_size() + 6.0).ceil(), env.size.height()))
    }
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let env = cx.env().clone();
        let r = cx.bounds();
        let icon = env.size.icon_size() * 0.85;
        let t = self.text(&env, r.w - icon - 12.0, cx);
        if !self.last {
            cx.scene.fill(r, r.h / 3.0, env.theme.colors.tertiary_fill.fade((hover * 0.6 + press).min(1.0)));
        }
        let color = env.label().fade(if env.disabled { 0.42 } else { 1.0 });
        cx.scene.text(&t, pt(r.x + 8.0, r.center().y - t.size().h / 2.0), color);
        if !self.last {
            let at = rect(r.x + 8.0 + t.size().w + 3.0, r.center().y - icon / 2.0, icon, icon);
            cx.scene.icon(icons::CHEVRON_RIGHT, at, 2.8, env.tint_ink().fade(color.a));
        }
        cx.focus_ring(r, r.h / 3.0);
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if !self.last && st.event(cx, e) {
            let mut n = self.nav.borrow_mut();
            let up = if n.level == Level::Days { Level::Months } else { Level::Years };
            n.set_level(up);
            cx.request_rebuild();
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Button, self.name.clone());
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        !self.last
    }
}

/// The days, months or years of one page. It draws all cells by itself, because two
/// pages are visible while one slides past the other.
struct Grid<S: 'static, V> {
    cal: Rc<Calendar<S, V>>,
    nav: Local<Nav>,
    /// The cell each child stands for.
    children: Vec<usize>,
}

impl<S: 'static, V: DateValue> Calendar<S, V> {
    /// The date in cell `i` of the page `delta` pages after the one with `shown`.
    fn date_at(&self, level: Level, shown: Date, delta: i32, i: usize) -> Option<Date> {
        let page = level.step_page(shown, delta);
        if level.page(page) != level.page(shown) + delta {
            return None; // beyond the end of the calendar
        }
        match level {
            Level::Days => {
                let start = self.week_start.unwrap_or(self.locale.week_start);
                let first = page.first_of_month();
                let n = first.to_days() - first.weekday().days_after(start) as i64 + i as i64;
                (Date::MIN.to_days()..=Date::MAX.to_days()).contains(&n).then(|| Date::from_days(n))
            }
            Level::Months => Some(Date::clamped(page.year(), i as u8 + 1, 1)),
            Level::Years => Date::new(page.year().div_euclid(12) * 12 + i as i32, 1, 1),
        }
    }
    fn can_turn(&self, n: &Nav, by: i32) -> bool {
        let (l, to) = (n.level, n.level.step_page(n.shown, by));
        l.page(to) != l.page(n.shown) && (l.page(self.min)..=l.page(self.max)).contains(&l.page(to))
    }
    fn turn(&self, n: &mut Nav, by: i32) {
        if self.can_turn(n, by) {
            n.cursor = self.limit(n.level.step_page(n.cursor, by));
            n.show(n.level.step_page(n.shown, by));
        }
    }
    /// Whether anything in the cell of `d` can be picked.
    fn cell_enabled(&self, level: Level, d: Date) -> bool {
        match level {
            Level::Days => self.can_pick(d),
            _ => (level.page_of_cell(self.min)..=level.page_of_cell(self.max)).contains(&level.page_of_cell(d)),
        }
    }
    fn cell_name(&self, level: Level, d: Date) -> String {
        match level {
            Level::Days => self.locale.digits(d.day()),
            // Short names are for use after a day, where some languages change them.
            Level::Months if !self.locale.months_after_day[0].is_empty() => self.locale.month(d).to_owned(),
            Level::Months => self.locale.short_months[d.month() as usize - 1].clone(),
            Level::Years => self.locale.digits(d.year()),
        }
    }

    /// Chooses the cell of `d`, which means zooming in unless days are shown.
    fn pick(&self, n: &mut Nav, d: Date, cx: &mut EventCx<S>) {
        if !self.cell_enabled(n.level, d) {
            return;
        }
        if n.level != Level::Days {
            let to = match n.level {
                Level::Years => Date::clamped(d.year(), n.cursor.month(), n.cursor.day()),
                _ => Date::clamped(d.year(), d.month(), n.cursor.day()),
            };
            n.cursor = self.limit(to);
            n.shown = n.cursor;
            n.set_level(if n.level == Level::Years { Level::Months } else { Level::Days });
            cx.request_rebuild();
            return;
        }
        n.cursor = d;
        n.show(d);
        let range = match n.anchor.take().filter(|_| V::RANGE) {
            Some(a) => DateRange::new(a, d),
            None => {
                n.anchor = V::RANGE.then_some(d);
                DateRange::new(d, d)
            }
        };
        n.selected = Some(range);
        if let Some(set) = &self.value.set {
            cx.change(set, V::from_range(range));
        }
        if self.closes && n.anchor.is_none() {
            cx.dismiss_overlay();
        }
        cx.request_rebuild();
    }

    fn on_key(&self, n: &mut Nav, k: &KeyEvent, cx: &mut EventCx<S>) -> bool {
        if k.mods.ctrl || k.mods.alt || k.mods.meta {
            return false;
        }
        let Key::Named(key) = &k.key else { return false };
        let (level, across) = (n.level, n.level.columns() as i32);
        let column = match level {
            Level::Days => n.cursor.weekday().days_after(self.week_start.unwrap_or(self.locale.week_start)) as i32,
            Level::Months => (n.cursor.month() as i32 - 1) % 3,
            Level::Years => n.cursor.year().rem_euclid(12) % 3,
        };
        let to = match key {
            NamedKey::ArrowLeft => level.step(n.cursor, -1),
            NamedKey::ArrowRight => level.step(n.cursor, 1),
            NamedKey::ArrowUp => level.step(n.cursor, -across),
            NamedKey::ArrowDown => level.step(n.cursor, across),
            NamedKey::Home => level.step(n.cursor, -column),
            NamedKey::End => level.step(n.cursor, across - 1 - column),
            NamedKey::PageUp if k.mods.shift => level.step_page(n.cursor, -12),
            NamedKey::PageDown if k.mods.shift => level.step_page(n.cursor, 12),
            NamedKey::PageUp => level.step_page(n.cursor, -1),
            NamedKey::PageDown => level.step_page(n.cursor, 1),
            NamedKey::Enter | NamedKey::Space => {
                self.pick(n, n.cursor, cx);
                return true;
            }
            NamedKey::Escape if level != Level::Days => {
                n.set_level(Level::Days);
                n.shown = n.cursor;
                cx.request_rebuild();
                return true;
            }
            NamedKey::Escape if n.anchor.is_some() => {
                n.anchor = None;
                cx.request_frame();
                return true;
            }
            _ => return false,
        };
        n.cursor = self.limit(to);
        n.hover = None;
        n.show(n.cursor);
        cx.request_rebuild();
        true
    }
}
impl Level {
    /// Numbers cells so that they can be compared.
    fn page_of_cell(self, d: Date) -> i64 {
        match self {
            Level::Days => d.to_days(),
            Level::Months => d.month_index() as i64,
            Level::Years => d.year() as i64,
        }
    }
}

/// Where the cells of a page are.
#[derive(Clone, Copy)]
struct Cells {
    area: Rect,
    level: Level,
}
impl Cells {
    fn new(r: Rect, level: Level, heading: f32) -> Self {
        let top = if level == Level::Days { heading } else { 0.0 };
        Cells { area: rect(r.x, r.y + top, r.w, (r.h - top).max(0.0)), level }
    }
    fn rect(&self, i: usize) -> Rect {
        let (w, h) = (self.area.w / self.level.columns() as f32, self.area.h / self.level.rows() as f32);
        let (col, row) = (i % self.level.columns(), i / self.level.columns());
        rect(self.area.x + col as f32 * w, self.area.y + row as f32 * h, w, h)
    }
    fn index(&self, p: Point) -> Option<usize> {
        if self.area.is_empty() || !self.area.contains(p) {
            return None;
        }
        let col = (p.x - self.area.x) / self.area.w * self.level.columns() as f32;
        let row = (p.y - self.area.y) / self.area.h * self.level.rows() as f32;
        Some((row as usize * self.level.columns() + col as usize).min(self.level.columns() * self.level.rows() - 1))
    }
}

fn cell_side(env: &crate::Env) -> f32 {
    env.size.height() + 4.0
}
fn heading(env: &crate::Env) -> f32 {
    env.size.height() * 0.8
}

impl<S: 'static, V: DateValue> Grid<S, V> {
    /// The range to show: the selection, or what it would become with the next click.
    fn highlight(&self, n: &Nav, focused: bool) -> Option<DateRange> {
        match n.anchor {
            Some(a) => Some(DateRange::new(a, n.hover.or(focused.then_some(n.cursor)).unwrap_or(a))),
            None => self.cal.value.value.range(),
        }
    }

    fn paint_page(&self, n: &mut Nav, cx: &mut PaintCx<S>, cells: Cells, delta: i32, dx: f32) {
        let env = cx.env().clone();
        let (k, level) = (&env.theme.colors, n.level);
        let focus = cx.is_focus_visible() && delta == 0;
        let today = self.cal.today.unwrap_or_else(Date::today);
        let range = self.highlight(n, focus);
        let cell = cells.rect(0);
        let round = if level == Level::Days { cell.w.min(cell.h) - 3.0 } else { cell.h.min(env.size.height() * 1.25) };
        let shape = |r: Rect| {
            let w = if level == Level::Days { round } else { (r.w - 8.0).max(round) };
            Rect::from_center_size(r.center(), size(w, round))
        };
        let count = level.columns() * level.rows();
        let page = level.page(n.shown) + delta;
        let on_page = |d: Date| level != Level::Days || level.page(d) == page;
        let date = |i| self.cal.date_at(level, n.shown, delta, i);

        if let Some(r) = range.filter(|r| level == Level::Days && r.start != r.end) {
            // One band per week, rounded where the range or the month ends.
            for week in (0..count).step_by(7) {
                let inside = |i: &usize| date(*i).is_some_and(|d| r.contains(d) && on_page(d));
                let mut days = (week..week + 7).filter(inside);
                let Some(a) = days.next() else { continue };
                let b = days.next_back().unwrap_or(a);
                let (ra, rb) = (shape(cells.rect(a)), shape(cells.rect(b)));
                let band = rect(ra.x + dx, ra.y, rb.right() - ra.x, round);
                cx.scene.fill(band, round / 2.0, env.tint_bar().alpha(if env.theme.is_dark() { 0.28 } else { 0.16 }));
            }
        }
        let base = env.theme.typography.body.clone().size(env.size.font_size() * 1.05).tabular();
        // In a narrow calendar all of them get smaller together, instead of touching.
        let longest = if level == Level::Days { 27..28 } else { 0..count };
        let names = longest.filter_map(date).map(|d| self.cal.cell_name(level, d));
        let bold = base.clone().weight(650.0);
        let widest = names.map(|n| cx.text(&n, &bold, TextOptions::default()).size().w).fold(1.0, f32::max);
        let room = cell.w - if level == Level::Days { 5.0 } else { 24.0 };
        let base = base.clone().size(base.size * (room / widest).clamp(0.6, 1.0));
        let (fill, ink) = env.tint_fill();
        for i in 0..count {
            let Some(d) = date(i) else { continue };
            let r = cells.rect(i).translate(pt(dx, 0.0));
            let s = shape(r);
            let here = on_page(d);
            let enabled = self.cal.cell_enabled(level, d);
            let selected =
                here && range.is_some_and(|x| level.same_cell(d, x.start) || (level == Level::Days && d == x.end));
            let hovered = enabled && n.hover == Some(d) && !env.disabled;
            if selected {
                let mut s = s;
                if delta == 0 && !V::RANGE && level == Level::Days {
                    let at = cx.animate(&mut n.dot, s.center() - cells.area.origin(), Spring::SNAPPY);
                    s = Rect::from_center_size(cells.area.origin() + at, s.size());
                }
                cx.scene.fill(s, Corners::CAPSULE, fill.lighten(if hovered { 0.1 } else { 0.0 }));
            } else if hovered {
                cx.scene.fill(
                    s,
                    Corners::CAPSULE,
                    if range.is_some_and(|r| r.contains(d)) { env.tint_bar().alpha(0.2) } else { k.tertiary_fill },
                );
            }
            let is_today = level.same_cell(d, today);
            let color = match () {
                _ if selected => ink,
                _ if !here || !enabled => Emphasis::Quaternary.color(&env),
                _ if is_today => env.tint_ink(),
                _ => env.label(),
            };
            let font = base.clone().weight(if selected || is_today { 650.0 } else { 420.0 });
            let t = cx.text(&self.cal.cell_name(level, d), &font, TextOptions::default());
            let c = s.center();
            let mark = self.cal.marks.as_ref().filter(|_| level == Level::Days && here).and_then(|f| f(d));
            // Make room for the dot, but keep the number close to the middle.
            let up = if mark.is_some() { round * 0.06 } else { 0.0 };
            cx.scene.text(&t, pt(c.x - t.size().w / 2.0, c.y - t.size().h / 2.0 - up), color);
            if let Some(m) = mark {
                let dot = Rect::from_center_size(pt(c.x, c.y + round * 0.33), Size::square(round * 0.13));
                cx.scene.fill(dot, Corners::CAPSULE, if selected { color } else { m });
            }
            if focus && here && level.same_cell(d, n.cursor) {
                cx.scene.stroke(s.expand(3.0), Corners::CAPSULE, 2.5, env.ring());
            }
        }
    }
}

impl<S: 'static, V: DateValue> Widget<S> for Grid<S, V> {
    type State = ();

    fn build(&mut self, _: &mut (), cx: &mut crate::BuildCx<S>) {
        // Screen readers get an element for every cell on the page.
        let n = self.nav.borrow();
        let selected = self.cal.value.value.range();
        for i in 0..n.level.columns() * n.level.rows() {
            let Some(date) = self.cal.date_at(n.level, n.shown, 0, i) else { continue };
            if n.level == Level::Days && n.level.page(date) != n.level.page(n.shown) {
                continue;
            }
            let label = match n.level {
                Level::Days => self.cal.locale.format_long(date),
                Level::Months => self.cal.locale.format_month(date),
                Level::Years => self.cal.locale.digits(date.year()),
            };
            let selected = selected.is_some_and(|r| match n.level {
                Level::Days => r.contains(date),
                l => l.same_cell(date, r.start),
            });
            let enabled = self.cal.cell_enabled(n.level, date);
            let (cal, nav) = (self.cal.clone(), self.nav.clone());
            cx.children.push(El::new(Cell { cal, nav, date, label, selected, enabled }));
            self.children.push(i);
        }
    }

    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let side = cell_side(&env);
        let own = c.clamp(size(side * 7.0, side * 6.0 + heading(&env)));
        let level = self.nav.borrow().level;
        let cells = Cells::new(Rect::from_origin_size(Point::ZERO, own), level, heading(&env));
        for (child, cell) in self.children.iter().enumerate() {
            let r = cells.rect(*cell);
            cx.layout_child(child, Constraints::tight(r.size()));
            cx.place_child(child, r.origin());
        }
        own
    }

    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let nav = self.nav.clone();
        let n = &mut *nav.borrow_mut();
        let cells = Cells::new(r, n.level, heading(&env));
        if cx.reduces_motion() && n.slide.value() != 0.0 {
            // The other page appears in place.
            n.slide.snap(0.0);
            n.appear = Animated::new(0.0);
        }
        let slide = cx.animate(&mut n.slide, 0.0, Spring::SMOOTH);
        let appear = cx.fade(&mut n.appear, 1.0, Spring::SMOOTH);
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 } * appear.clamp(0.0, 1.0));
        cx.scene.push_transform(1.0 - 0.08 * cx.swell(1.0 - appear), r.center(), Point::ZERO);
        if n.level == Level::Days {
            let start = self.cal.week_start.unwrap_or(self.cal.locale.week_start).index();
            let font = env.theme.typography.caption.clone().size(env.size.font_size() * 0.8).weight(560.0);
            // Long names are smaller, all of them, rather than run into each other.
            let names = &self.cal.locale.short_weekdays;
            let widest = names.iter().map(|n| cx.text(n, &font, TextOptions::default()).size().w).fold(1.0, f32::max);
            let fits = ((cells.rect(0).w - 5.0) / widest).clamp(0.75, 1.0);
            let font = font.clone().size(font.size * fits);
            for i in 0..7 {
                let cell = cells.rect(i);
                let t = cx.text(&names[(start + i) % 7], &font, TextOptions::single_line(cell.w));
                let y = r.y + (heading(&env) - t.size().h) / 2.0;
                cx.scene.text(&t, pt(cell.center().x - t.size().w / 2.0, y), Emphasis::Secondary.color(&env));
            }
        }
        // The focus ring of cells at the edge reaches a little further.
        cx.scene.push_clip(cells.area.expand(4.0), 0.0);
        let from = (-slide).floor() as i32;
        for delta in from..=from + 1 {
            let dx = cx.to_pixels((delta as f32 + slide) * (r.w + 8.0));
            if dx.abs() < r.w + 8.0 {
                self.paint_page(n, cx, cells, delta, dx);
            }
        }
        cx.scene.pop_clip();
        cx.scene.pop_transform();
        cx.scene.pop_opacity();
    }

    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            return;
        }
        let nav = self.nav.clone();
        let n = &mut *nav.borrow_mut();
        let cells = Cells::new(cx.bounds(), n.level, heading(cx.env()));
        let at = |n: &Nav, p: Point| cells.index(p).and_then(|i| self.cal.date_at(n.level, n.shown, 0, i));
        match e {
            Event::PointerMove(p) => {
                let d = at(n, p.pos);
                if n.hover != d {
                    n.hover = d;
                    cx.request_frame();
                }
                // Dragging selects a range in one go.
                if let (Some(from), Some(to)) = (n.pressed, d)
                    && V::RANGE
                    && n.level == Level::Days
                    && n.anchor.is_none()
                    && from != to
                    && self.cal.can_pick(from)
                {
                    n.anchor = Some(from);
                }
            }
            Event::PointerLeave => {
                n.hover = None;
                cx.request_frame();
            }
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                n.pressed = at(n, p.pos);
                cx.focus();
                cx.capture_pointer();
                cx.stop();
            }
            Event::PointerUp(p) => {
                let Some(from) = n.pressed.take() else { return };
                match at(n, p.pos) {
                    Some(d) if d == from || n.anchor.is_some() => self.cal.pick(n, d, cx),
                    _ => {}
                }
                if p.touch {
                    n.hover = None;
                }
            }
            Event::PointerCancel => {
                n.pressed = None;
                n.hover = None;
                cx.request_frame();
            }
            // Sideways swipes turn pages; everything else scrolls what is around.
            Event::Wheel(w) if w.precise && w.phase != WheelPhase::Began && w.delta.x.abs() > w.delta.y.abs() => {
                cx.stop();
                if cx.now() - n.swiped_at > 0.25 {
                    n.swipe = Some(0.0);
                }
                n.swiped_at = cx.now();
                let way = n.swipe.unwrap_or(0.0) + w.delta.x;
                if n.swipe.is_none() || way.abs() < 50.0 {
                    n.swipe = n.swipe.map(|_| way);
                    return;
                }
                // One page per swipe.
                n.swipe = None;
                self.cal.turn(n, -way.signum() as i32);
                cx.request_rebuild();
            }
            Event::KeyDown(k) if self.cal.on_key(n, k, cx) => cx.stop(),
            _ => {}
        }
    }

    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let n = self.nav.borrow();
        let mut node = cx.node(accesskit::Role::Grid, self.cal.page_name(&n));
        node.set_value(self.cal.locale.format_long(n.cursor));
        let at = |cell: &usize| self.cal.date_at(n.level, n.shown, 0, *cell);
        if let Some(i) = self.children.iter().position(|c| at(c).is_some_and(|d| n.level.same_cell(d, n.cursor))) {
            cx.set_active_child(i);
        }
        Some(node)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// A cell as assistive technology sees it. The grid does the drawing.
struct Cell<S: 'static, V> {
    cal: Rc<Calendar<S, V>>,
    nav: Local<Nav>,
    date: Date,
    label: String,
    selected: bool,
    enabled: bool,
}
impl<S: 'static, V: DateValue> Widget<S> for Cell<S, V> {
    type State = ();
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if *e == Event::Activate && !cx.is_disabled() {
            let nav = self.nav.clone();
            self.cal.pick(&mut nav.borrow_mut(), self.date, cx);
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::GridCell, self.label.clone());
        n.set_selected(self.selected);
        n.add_action(accesskit::Action::Click);
        if !self.enabled {
            n.set_disabled();
        }
        Some(n)
    }
}
