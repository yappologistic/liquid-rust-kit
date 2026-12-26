//! Rows with a standard layout, and the cards that group them.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::{
    AccessCx, Action, Align, Children, Color, Constraints, ControlSize, Cx, El, Emphasis, Event, EventCx, Gradient,
    Icon, LayoutCx, PaintCx, PressState, Rect, Scene, Scroll, Size, TextLayout, TextOptions, TextStyle, View, Widget,
    column, icons, pt, rect, scroll, size,
};

/// Corner radius of cards that group rows.
const CARD_RADIUS: f32 = 14.0;
/// The widest that titles are next to a control that takes all the width it can get.
const TITLES: f32 = 220.0;
/// Wider than any control needs to be.
const HUGE: f32 = 10_000.0;
/// Space between a row's highlight and the card.
const HIGHLIGHT_GAP: f32 = 4.0;

enum Leading {
    Icon(Icon, Option<Color>),
    Tile(Icon, Color),
}

/// A row with a title and optional extras. Create one with [`list_row`].
///
/// Works in a [`section`], where it can lead somewhere when pressed, and in a
/// [`lazy_list`](crate::lazy_list). [`ControlSize`] sets how dense it is.
#[must_use]
pub struct ListRow<S: 'static> {
    title: String,
    subtitle: String,
    detail: String,
    leading: Option<Leading>,
    leading_view: Option<El<S>>,
    trailing: Option<El<S>>,
    chevron: bool,
    checked: Option<bool>,
    destructive: bool,
    single_line: bool,
    action: Option<Action<S>>,
}

/// A row that takes the available width. Everything but the title is optional.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { page: Page }
/// # enum Page { Wifi }
/// # fn view(app: &App, cx: &ViewCx) -> impl View<App> {
/// list_row("Wi-Fi")
///     .icon_tile(icons::WIFI, cx.theme.colors.blue)
///     .detail("Home")
///     .chevron()
///     .on_press(|app: &mut App, _| app.page = Page::Wifi)
/// # }
/// ```
pub fn list_row<S: 'static>(title: impl Into<String>) -> ListRow<S> {
    ListRow {
        title: title.into(),
        subtitle: String::new(),
        detail: String::new(),
        leading: None,
        leading_view: None,
        trailing: None,
        chevron: false,
        checked: None,
        destructive: false,
        single_line: false,
        action: None,
    }
}
/// A label with a control at the end of the row, for use in a [`section`]. Text fields and
/// other controls that fill the row line up with each other unless they have a width of
/// their own.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { volume: f32 }
/// # fn view(app: &App) -> impl View<App> {
/// form_row("Volume", slider(0.0..=1.0, bind!(app.volume)).label("Volume").width(180.0))
/// # }
/// ```
pub fn form_row<S: 'static>(label: impl Into<String>, control: impl View<S>) -> ListRow<S> {
    list_row(label).trailing(control)
}

impl<S: 'static> ListRow<S> {
    /// Smaller text below the title.
    pub fn subtitle(mut self, t: impl Into<String>) -> Self {
        self.subtitle = t.into();
        self
    }
    /// Quiet text at the end of the row, such as the current value of a setting.
    pub fn detail(mut self, t: impl Into<String>) -> Self {
        self.detail = t.into();
        self
    }
    /// An icon before the title, in the tint colour.
    pub fn icon(mut self, i: Icon) -> Self {
        self.leading = Some(Leading::Icon(i, None));
        self
    }
    /// An icon before the title, in a colour of its own.
    pub fn icon_colored(mut self, i: Icon, c: Color) -> Self {
        self.leading = Some(Leading::Icon(i, Some(c)));
        self
    }
    /// A white icon on a coloured tile before the title.
    pub fn icon_tile(mut self, i: Icon, c: Color) -> Self {
        self.leading = Some(Leading::Tile(i, c));
        self
    }
    /// Any view before the title, such as an avatar.
    pub fn leading(mut self, v: impl View<S>) -> Self {
        self.leading_view = Some(v.el());
        self
    }
    /// Any view at the end of the row, such as a switch.
    pub fn trailing(mut self, v: impl View<S>) -> Self {
        self.trailing = Some(v.el());
        self
    }
    /// Shows that the row leads to more.
    pub fn chevron(mut self) -> Self {
        self.chevron = true;
        self
    }
    /// Reserves space for a check mark at the end and shows it if `on`, for choosing
    /// one of several rows.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
    /// Colours the title as a warning, for rows that delete something.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    /// Shortens long texts instead of wrapping them.
    pub fn single_line(mut self) -> Self {
        self.single_line = true;
        self
    }
    /// Makes the whole row a button.
    pub fn on_press(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some(Rc::new(f));
        self
    }
}
impl<S: 'static> View<S> for ListRow<S> {
    fn el(mut self) -> El<S> {
        let has = (self.leading_view.is_some(), self.trailing.is_some());
        let children = self.leading_view.take().into_iter().chain(self.trailing.take()).collect();
        El::with_children(
            RowBox { row: self, has_leading: has.0, has_trailing: has.1, texts: Texts::default() },
            children,
        )
    }
}

/// Measurements that depend on the control size.
struct Metrics {
    height: f32,
    pad: f32,
    /// Between the leading icon and the text, and before trailing items.
    gap: f32,
    tile: f32,
}
impl Metrics {
    fn of(s: ControlSize) -> Self {
        let m = |height, pad, gap, tile| Metrics { height, pad, gap, tile };
        match s {
            ControlSize::Small => m(28.0, 12.0, 8.0, 18.0),
            ControlSize::Regular => m(44.0, 14.0, 12.0, 28.0),
            ControlSize::Large => m(54.0, 16.0, 14.0, 34.0),
            ControlSize::ExtraLarge => m(64.0, 18.0, 16.0, 40.0),
        }
    }
}

/// Laid out texts with their positions relative to the row.
#[derive(Default)]
struct Texts {
    title: Option<(Arc<TextLayout>, crate::Point)>,
    subtitle: Option<(Arc<TextLayout>, crate::Point)>,
    detail: Option<(Arc<TextLayout>, crate::Point)>,
}

struct RowBox<S: 'static> {
    row: ListRow<S>,
    has_leading: bool,
    has_trailing: bool,
    texts: Texts,
}
impl<S: 'static> RowBox<S> {
    fn title_style(&self, env: &crate::Env) -> TextStyle {
        let base = env.font.clone().unwrap_or_else(|| env.theme.typography.body.clone());
        base.size(env.size.font_size() + 0.5)
    }
}

impl<S: 'static> Widget<S> for RowBox<S> {
    type State = PressState;

    fn layout(&mut self, _: &mut PressState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let m = Metrics::of(env.size);
        let row = &self.row;
        let title_style = self.title_style(&env);
        let small = env.theme.typography.footnote.clone().size(env.size.font_size() - 1.5);
        let natural =
            |cx: &mut LayoutCx<S>, t: &str, s: &TextStyle| cx.text(t, s, TextOptions::default()).size().w.ceil();
        let title_w = natural(cx, &row.title, &title_style);
        let width = if c.max.w.is_finite() { c.max.w } else { c.min.w.max(320.0) };

        let mut x = m.pad;
        let mut height = m.height;
        let free = Constraints::up_to(size(width, f32::INFINITY));
        if self.has_leading {
            let s = cx.layout_child(0, free);
            height = height.max(s.h + 12.0);
            x += s.w + m.gap;
        } else if self.row.leading.is_some() {
            x += m.tile + m.gap;
        }
        // From the trailing end inwards: chevron or check mark, control, detail text.
        let mut end = width - m.pad;
        if row.chevron {
            end -= 14.0;
        }
        if row.checked.is_some() {
            end -= 20.0;
        }
        // The title gives way to a control, but only up to a point.
        let room = (end - x).max(0.0);
        let title_min = title_w.min(room * 0.4);
        let trailing = self.has_leading as usize;
        let mut trailing_size = Size::ZERO;
        if self.has_trailing {
            let most = (room - title_min - m.gap).max(0.0);
            let mut control = |w: f32| cx.layout_child(trailing, Constraints::up_to(size(w, f32::INFINITY)));
            trailing_size = control(most);
            if trailing_size.w >= most && title_w > 0.0 {
                // Text fields and others that take all there is start at the same place in
                // every row, however long the titles are. Those that are only wide do not.
                let fills = control(HUGE).w >= HUGE;
                let own = (room - (room * 0.4).min(TITLES) - m.gap).max(0.0);
                trailing_size = control(if fills { own } else { most });
            }
            height = height.max(trailing_size.h + 12.0);
            end -= trailing_size.w;
        }
        let trailing_x = end;
        if self.has_trailing {
            end -= m.gap;
        }
        let mut detail = None;
        if !row.detail.is_empty() {
            let left = (end - x - title_min - m.gap).max(0.0);
            let l = cx.text(&row.detail, &title_style, TextOptions::single_line(left));
            end -= l.size().w.ceil();
            detail = Some((l, end));
            end -= m.gap;
        }
        let lines = row.single_line.then_some(1);
        let opts = TextOptions { max_width: Some((end - x).max(0.0)), max_lines: lines, ..Default::default() };
        let title = cx.text(&row.title, &title_style, opts);
        let subtitle = (!row.subtitle.is_empty()).then(|| cx.text(&row.subtitle, &small, opts));
        let text_h = title.size().h + subtitle.as_ref().map_or(0.0, |s| s.size().h + 1.0);
        height = c.clamp(size(width, height.max((text_h + 16.0).ceil()))).h;

        let y = ((height - text_h) / 2.0).round();
        let baseline = y + title.baseline();
        // Next to several lines, detail stays in the middle; otherwise it shares the title's line.
        let single = subtitle.is_none() && title.line_count() == 1;
        let sub_y = y + title.size().h + 1.0;
        self.texts = Texts {
            title: Some((title, pt(x, y))),
            subtitle: subtitle.map(|s| (s, pt(x, sub_y))),
            detail: detail.map(|(l, dx)| {
                let dy = if single { baseline - l.baseline() } else { ((height - l.size().h) / 2.0).round() };
                (l, pt(dx, dy))
            }),
        };
        if self.has_leading {
            let s = cx.child_size(0);
            cx.place_child(0, pt(m.pad, ((height - s.h) / 2.0).round()));
        }
        if self.has_trailing {
            cx.place_child(trailing, pt(trailing_x, ((height - trailing_size.h) / 2.0).round()));
        }
        cx.set_baseline(Some(baseline));
        cx.set_text_inset(Some(x));
        size(c.clamp(size(width, height)).w, height)
    }

    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let m = Metrics::of(env.size);
        let colors = &env.theme.colors;
        let area = r.expand(-HIGHLIGHT_GAP);
        let radius = (CARD_RADIUS - HIGHLIGHT_GAP).min(area.h / 2.0);
        if self.row.action.is_some() {
            let (press, hover) = st.animate(cx);
            cx.scene.fill(area, radius, colors.fill.fade((hover * 0.3 + press * 0.6).clamp(0.0, 1.0)));
        }
        let dim = if env.disabled { 0.42 } else { 1.0 };
        cx.scene.push_opacity(dim);
        let slot = rect(r.x + m.pad, r.center().y - m.tile / 2.0, m.tile, m.tile);
        match self.row.leading {
            _ if self.has_leading => {}
            Some(Leading::Tile(i, c)) => paint_tile(cx.scene, i, c, slot),
            Some(Leading::Icon(i, c)) => {
                let c = c.filter(|_| env.foreground.is_none()).unwrap_or(env.foreground.unwrap_or(env.tint_ink()));
                cx.scene.icon(i, Rect::from_center_size(slot.center(), Size::square(m.tile * 0.72 + 1.0)), 2.0, c);
            }
            None => {}
        }
        let secondary = Emphasis::Secondary.color(&env);
        let title_color = if self.row.destructive && env.foreground.is_none() {
            env.theme.text_color(colors.red)
        } else {
            env.label()
        };
        for (t, color) in
            [(&self.texts.title, title_color), (&self.texts.subtitle, secondary), (&self.texts.detail, secondary)]
        {
            if let Some((l, p)) = t {
                cx.scene.text(l, r.origin() + *p, color);
            }
        }
        let end = r.right() - m.pad;
        if self.row.chevron {
            let at = pt(end - 4.0, r.center().y);
            let c = Emphasis::Tertiary.color(&env);
            cx.scene.icon(icons::CHEVRON_RIGHT, Rect::from_center_size(at, Size::square(15.0)), 2.8, c);
        }
        if self.row.checked == Some(true) {
            let c = env.foreground.unwrap_or(env.tint_ink());
            cx.scene.icon(
                icons::CHECK,
                Rect::from_center_size(pt(end - 8.0, r.center().y), Size::square(16.0)),
                2.8,
                c,
            );
        }
        cx.scene.pop_opacity();
        cx.paint_children();
        if cx.is_focus_visible() {
            cx.scene.stroke(area, radius, 2.5, env.ring());
        }
    }

    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if let Some(a) = &self.row.action
            && st.event(cx, e)
        {
            cx.emit(a);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        use accesskit::Role;
        let press = self.row.action.is_some();
        let role = match self.row.checked {
            Some(_) if press => Role::RadioButton,
            _ if press => Role::Button,
            _ => Role::Group,
        };
        let mut n = cx.node(role, self.row.title.clone());
        if !self.row.subtitle.is_empty() {
            n.set_description(self.row.subtitle.clone());
        }
        if !self.row.detail.is_empty() {
            n.set_value(self.row.detail.clone());
        }
        if let Some(on) = self.row.checked {
            n.set_toggled(on.into());
        }
        if press {
            n.add_action(accesskit::Action::Click);
        }
        Some(n)
    }
    fn hit_test(&self) -> bool {
        self.row.action.is_some()
    }
    fn focusable(&self) -> bool {
        self.row.action.is_some()
    }
}

fn paint_tile(scene: &mut Scene, i: Icon, c: Color, r: Rect) {
    let radius = r.w * 0.27;
    scene.fill(r, radius, Gradient::vertical(&[c.lighten(0.14), c.darken(0.03)]));
    scene.stroke(r, radius, 0.5, Color::white(0.22));
    // White reads well on every tile colour because the icons are bold.
    scene.icon(i, Rect::from_center_size(r.center(), Size::square(r.w * 0.62)), 2.2, Color::WHITE);
}

/// A card with rows and a title above it. The title is a string or another view, and `()` if
/// there is none.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { dark: bool, page: u32 }
/// # fn view(app: &App) -> impl View<App> {
/// section("Display", (
///     form_row("Dark mode", toggle("Dark mode", bind!(app.dark)).hide_label()),
///     list_row("Text size").detail("Medium").chevron().on_press(|app: &mut App, _| app.page = 2),
/// ))
/// .footer("Changes apply to all windows.")
/// # }
/// ```
///
/// Rows are separated by lines that start at their text. Views other than
/// [`list_row`] and [`form_row`] get the same margins as these.
pub fn section<S: 'static>(title: impl View<S>, rows: impl Children<S>) -> Section<S> {
    Section { title: title.el(), rows: rows.into_children(), footer: ().el() }
}
/// Rows that belong together. Create one with [`section`].
#[must_use]
pub struct Section<S: 'static> {
    title: El<S>,
    rows: Vec<El<S>>,
    footer: El<S>,
}
impl<S: 'static> Section<S> {
    /// Smaller text below the card that explains it. Can be another view as well.
    pub fn footer(mut self, v: impl View<S>) -> Self {
        self.footer = v.el();
        self
    }
}
impl<S: 'static> View<S> for Section<S> {
    fn el(self) -> El<S> {
        let mut children = vec![Note { header: true }.wrap(self.title)];
        children.extend(self.rows);
        children.push(Note { header: false }.wrap(self.footer));
        El::with_children(SectionBox { card: Rect::ZERO, lines: Vec::new(), pickers: Rc::default() }, children)
    }
}

/// Stacks sections in a scrolling page with comfortable margins, as in settings.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { mute: bool }
/// # fn view(app: &App) -> impl View<App> {
/// form((
///     section("Sound", toggle("Mute", bind!(app.mute))),
///     section("Account", list_row("Sign out").destructive()).footer("You stay signed in elsewhere."),
/// ))
/// # }
/// ```
pub fn form<S: 'static>(sections: impl Children<S>) -> Scroll<S> {
    let page = column(sections).gap(24.0).items(Align::Stretch).fill_width().max_width(680.0);
    scroll(page.padding(20.0).position_in(Align::Center, Align::Start))
}

/// Sets the text style of a header or footer.
struct Note {
    header: bool,
}
impl Note {
    fn wrap<S: 'static>(self, v: impl View<S>) -> El<S> {
        El::with_children(self, vec![v.el()])
    }
}
impl<S: 'static> Widget<S> for Note {
    type State = ();
    fn env(&self, env: &mut crate::Env) {
        let t = &env.theme.typography;
        env.font = Some(if self.header { t.callout.clone().weight(600.0) } else { t.footnote.clone() });
        env.foreground = Some(Emphasis::Secondary.color(env));
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        cx.as_one();
        self.header.then(|| cx.node(accesskit::Role::Heading, ""))
    }
}

struct SectionBox {
    card: Rect,
    /// Separators as `(start, position)` relative to the section.
    lines: Vec<(f32, f32)>,
    /// See [`crate::Env::pickers`].
    pickers: Rc<Cell<(f32, bool)>>,
}
impl SectionBox {
    const SIDE: f32 = 14.0;

    /// Places the rows below each other, and returns where they end.
    fn layout_rows<S: 'static>(&mut self, cx: &mut LayoutCx<S>, rows: &[usize], w: f32) -> f32 {
        let mut y = self.card.y;
        self.lines.clear();
        for i in rows {
            let full = Constraints::new(size(w, 0.0), size(w, f32::INFINITY));
            let mut h = cx.layout_child(*i, full).h;
            let inset = cx.child_text_inset(*i);
            if inset.is_some() {
                cx.place_child(*i, pt(0.0, y));
            } else {
                // Only rows know their margins.
                let inner = full.shrink(2.0 * Self::SIDE, 0.0);
                h = cx.layout_child(*i, inner).h + 20.0;
                cx.place_child(*i, pt(Self::SIDE, y + 10.0));
            }
            y += h;
            if Some(i) != rows.last() && h > 0.0 {
                self.lines.push((inset.unwrap_or(Self::SIDE), y));
            }
        }
        y
    }
}
impl<S: 'static> Widget<S> for SectionBox {
    type State = ();
    fn env(&self, env: &mut crate::Env) {
        env.pickers = Some(self.pickers.clone());
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let side = Self::SIDE;
        let w = if c.max.w.is_finite() { c.max.w } else { c.min.w.max(320.0) };
        let text = Constraints::up_to(size((w - 2.0 * side).max(0.0), f32::INFINITY));
        let mut y = 0.0;
        let header = cx.layout_child(0, text);
        cx.place_child(0, pt(side, 0.0));
        // An empty string is as high as a line, but has no width.
        if header.h > 0.0 && header.w > 0.0 {
            y += header.h + 7.0;
        }
        self.card = rect(0.0, y, w, 0.0);
        let last = cx.child_count() - 1;
        let rows: Vec<usize> = (1..last).filter(|i| !cx.child_absent(*i)).collect();
        self.pickers.set((0.0, false));
        y = self.layout_rows(cx, &rows, w);
        if self.pickers.get().1 {
            // Now that the widest picker is known.
            y = self.layout_rows(cx, &rows, w);
        }
        self.card.h = y - self.card.y;
        let footer = cx.layout_child(last, text);
        cx.place_child(last, pt(side, y + 7.0));
        if footer.h > 0.0 && footer.w > 0.0 {
            y += footer.h + 7.0;
        }
        c.clamp(size(w, y))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let o = cx.bounds().origin();
        let card = self.card.translate(o);
        let env = cx.env().clone();
        let c = &env.theme.colors;
        cx.scene.fill(card, CARD_RADIUS, if env.on_glass { c.tertiary_fill } else { c.surface });
        if env.theme.increase_contrast {
            cx.scene.stroke(card, CARD_RADIUS, 1.0, c.separator);
        }
        let px = 1.0 / cx.scale_factor();
        for (x, y) in &self.lines {
            let y = ((o.y + y) / px).round() * px - px;
            cx.scene.fill(rect(card.x + x, y, card.w - x - 14.0, px), 0.0, c.separator);
        }
        cx.paint_children();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::Group, ""))
    }
}
