//! Toolbars, pages with large titles, navigation stacks and tab bars.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use crate::el::Keep;
use crate::view::wrap;
use crate::widgets::badge::also;
use crate::widgets::bars::{self, BarPicture, Morph, Stage};
use crate::widgets::modifiers::{Cover, EnvMod, Padding};
use crate::widgets::scroll::{Refresh, Trace, catch_up};
use crate::widgets::toggle::{INERTIA, LENS};
use crate::widgets::window::controls_lead;
use crate::words::tr;
use crate::{
    AccessCx, Action, Align, Animated, BadgeContent, Binding, BuildCx, Button, Children, Color, Constraints, Corners,
    Cx, El, Env, Event, EventCx, Glass, GlassShape, GlassStyle, Icon, Id, Insets, LayoutCx, LazyList, MenuItem,
    NamedKey, OnChange, PaintCx, Point, PointerButton, PressState, Rect, Scene, Shortcut, Size, Spring, TextLayout,
    TextOptions, TextStyle, TextSystem, View, WheelEvent, WheelPhase, Widget, WindowControlsStyle, column, icon_button,
    icons, key_of, menu, menu_button, pt, rect, row, scroll, size, window_controls, window_drag_area,
};

/// Keeps `child` clear of the floating bars around it, such as a [`tab_view`]'s or a
/// [`bottom_bar`](View::bottom_bar). Pages made with [`scroll_page`], [`list_page`] and [`fixed_page`] do this by themselves.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { map: Image, tab: u32 }
/// # fn view(app: &App) -> impl View<App> {
/// # let tabs = [tab(0, icons::MAP_PIN, "Map")];
/// let map = layers((image(app.map.clone()).fill(), safe_area(text("Kyoto").title())));
/// tab_view(tabs, bind!(app.tab), map)
/// # }
/// ```
pub fn safe_area<S: 'static>(child: impl View<S>) -> El<S> {
    El::with_children(SafeArea, vec![child.el()])
}
struct SafeArea;
impl<S: 'static> Widget<S> for SafeArea {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        let area = cx.env().safe_area;
        let inner = std::mem::take(cx.children).into_iter().map(|c| wrap(without_safe_area(c), Padding(area)));
        cx.children.extend(inner.collect::<Vec<_>>());
    }
}
fn without_safe_area<S: 'static>(child: El<S>) -> El<S> {
    wrap(child, EnvMod(Rc::new(|e| e.safe_area = Insets::ZERO)))
}

/// Floats its second child above the end of the first, which is told how much room to leave.
pub(crate) struct BottomBar;
impl<S: 'static> Widget<S> for BottomBar {
    type State = f32; // the height of the bar
    fn build(&mut self, h: &mut f32, cx: &mut BuildCx<S>) {
        let h = *h;
        if let Some(content) = cx.children.first_mut() {
            let inner = std::mem::replace(content, ().el());
            *content = wrap(inner, EnvMod(Rc::new(move |e| e.safe_area.bottom += h)));
        }
        // For toasts, which keep clear of whatever is at the bottom of the window.
        cx.core.tabs = cx.core.tabs.max(cx.env().safe_area.bottom + h);
    }
    fn layout(&mut self, h: &mut f32, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = c.biggest_or(size(480.0, 480.0));
        let area = cx.env().safe_area;
        let free = (own.w - area.horizontal()).max(0.0);
        let bar = cx.layout_child(1, Constraints::up_to(size(free, own.h)));
        if bar.h != *h {
            *h = bar.h;
            cx.request_rebuild();
        }
        cx.layout_child(0, Constraints::tight(own));
        cx.place_child(0, Point::ZERO);
        cx.place_child(1, pt(area.left + ((free - bar.w) / 2.0).round(), own.h - area.bottom - bar.h));
        own
    }
}

// ---- toolbar -----------------------------------------------------------------

/// A bar with a title and floating controls. Create one with [`toolbar`].
#[must_use]
pub struct Toolbar<S: 'static> {
    title: String,
    leading: Vec<El<S>>,
    trailing: Vec<El<S>>,
    back: Option<(String, Action<S>)>,
    large_title: bool,
    pub(super) window_bar: bool,
    height: f32,
    offset: Option<Offset>,
    appearance: Option<crate::Appearance>,
    stage: Option<Rc<Stage>>,
}
/// Where a page is scrolled to, for the things that move with it.
type Offset = Rc<Cell<Point>>;

pub(crate) const BAR_HEIGHT: f32 = 52.0;
/// Height of controls in a toolbar.
const ITEM: f32 = 36.0;
/// Space between a toolbar's items and its ends.
const BAR_MARGIN: f32 = 12.0;

/// A bar with a title in the middle and controls floating on glass at both ends.
///
/// Usually passed to [`scroll_page`], which lets content scroll beneath it. Group
/// related buttons with [`toolbar_group`]. When the controls change, or another page of a
/// [`navigation_stack`] takes over, the groups flow into the new ones, and an icon that is in
/// both stays.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { sidebar: bool }
/// # impl App { fn archive(&mut self) {} fn delete(&mut self) {} }
/// # fn view(app: &App) -> impl View<App> {
/// toolbar("Inbox")
///     .leading(toolbar_button(icons::PANEL_LEFT, "Sidebar").on_press(|app: &mut App, _| app.sidebar ^= true))
///     .trailing(toolbar_group((
///         toolbar_button(icons::ARCHIVE, "Archive").on_press(|app: &mut App, _| app.archive()),
///         toolbar_button(icons::TRASH, "Delete").on_press(|app: &mut App, _| app.delete()),
///     )))
/// # }
/// ```
pub fn toolbar<S: 'static>(title: impl Into<String>) -> Toolbar<S> {
    Toolbar {
        title: title.into(),
        leading: Vec::new(),
        trailing: Vec::new(),
        back: None,
        large_title: true,
        window_bar: false,
        height: BAR_HEIGHT,
        offset: None,
        appearance: None,
        stage: None,
    }
}
impl<S: 'static> From<&str> for Toolbar<S> {
    fn from(title: &str) -> Self {
        toolbar(title)
    }
}
impl<S: 'static> From<String> for Toolbar<S> {
    fn from(title: String) -> Self {
        toolbar(title)
    }
}
impl<S: 'static> Toolbar<S> {
    /// Adds a control or group at the leading end.
    pub fn leading(mut self, v: impl View<S>) -> Self {
        self.leading.push(v.el());
        self
    }
    /// Adds a control or group at the trailing end.
    pub fn trailing(mut self, v: impl View<S>) -> Self {
        self.trailing.push(v.el());
        self
    }
    /// Shows the title only in the bar, also at the top of a [`scroll_page`].
    pub fn inline_title(mut self) -> Self {
        self.large_title = false;
        self
    }
    /// Makes this bar the window's title bar as well: its empty parts move the window,
    /// and it holds the window buttons, or leaves room for them on macOS. For windows
    /// with an [integrated title bar](crate::App::integrated_title_bar).
    pub fn window_bar(mut self) -> Self {
        self.window_bar = true;
        self
    }
    /// Makes the bar light or dark to suit what is behind it, such as a photo.
    pub fn appearance(mut self, a: crate::Appearance) -> Self {
        self.appearance = Some(a);
        self
    }
    /// As low as a title bar.
    pub(crate) fn compact(mut self) -> Self {
        self.height = 44.0;
        self
    }
}
impl<S: 'static> View<S> for Toolbar<S> {
    fn el(self) -> El<S> {
        let Toolbar { title, mut leading, trailing, back, window_bar, height, offset, appearance, stage, .. } = self;
        if let Some((title, go)) = back {
            leading.insert(0, El::new(BackButton { title, go }));
        }
        let items = |v: Vec<El<S>>| row(v.into_iter().map(|e| El::with_children(Item, vec![e])).collect::<Vec<_>>());
        let mut children = vec![items(leading).el(), items(trailing).el()];
        let no_controls = Rc::new(Cell::new(false));
        if window_bar {
            children.push(El::with_children(Cover(no_controls.clone()), vec![window_controls().el()]));
        }
        let bar = El::with_children(Bar { title, height, offset, no_controls, stage }, children);
        let bar = if window_bar { window_drag_area(bar) } else { bar };
        match appearance {
            Some(a) => View::appearance(bar, a),
            None => bar,
        }
    }
}

/// A button for a [`toolbar_group`]: an icon without a background of its own. For a
/// button that stands alone use [`icon_button`], which brings its own glass.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # impl App { fn share(&mut self) {} }
/// # fn view(app: &App) -> impl View<App> {
/// toolbar_button(icons::SHARE, "Share").on_press(|app: &mut App, _| app.share())
/// # }
/// ```
pub fn toolbar_button<S: 'static>(icon: Icon, label: impl Into<String>) -> Button<S> {
    icon_button(icon, label).plain()
}

/// Joins related toolbar buttons on one capsule of glass. Where there is no room for all
/// of them, the last ones move into a menu.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// toolbar_group((toolbar_button(icons::UNDO, "Undo"), toolbar_button(icons::REDO, "Redo")))
/// # }
/// ```
pub fn toolbar_group<S: 'static>(items: impl Children<S>) -> El<S> {
    El::with_children(Group { items: 0 }, items.into_children())
}
struct Group {
    items: usize,
}
#[derive(Default)]
struct GroupState {
    /// Which items are in the menu for lack of room, and last whether there is no menu.
    hidden: Vec<Rc<Cell<bool>>>,
}
const GROUP_PAD: f32 = 2.0;
const GROUP_GAP: f32 = 2.0;

/// What stands for an element in a menu, looking through modifiers.
fn as_menu_item<S: 'static>(e: &El<S>, env: &Env) -> Option<MenuItem<S>> {
    let mut env = env.clone();
    e.w.env(&mut env);
    match (e.w.menu_item(), e.children.as_slice()) {
        (Some(i), _) if env.disabled => Some(i.disabled(true)),
        (Some(i), _) => Some(i),
        (None, [child]) => as_menu_item(child, &env),
        _ => None,
    }
}

impl<S: 'static> Widget<S> for Group {
    type State = GroupState;
    fn env(&self, env: &mut Env) {
        // Plain buttons use the tint colour unless told otherwise.
        let label = if env.on_glass { env.label() } else { env.label_on(env.theme.colors.raised) };
        env.foreground = Some(label);
    }
    fn build(&mut self, st: &mut GroupState, cx: &mut BuildCx<S>) {
        let items: Vec<_> = std::mem::take(cx.children).into_iter().filter(|e| !e.absent).collect();
        self.items = items.len();
        // Opening the menu builds everything anew, so it always has the right items.
        let missing = |i: usize| st.hidden.len() == items.len() + 1 && st.hidden[i].get();
        let some = (0..items.len()).any(missing);
        let entries = items.iter().enumerate().filter(|(i, _)| !some || missing(*i));
        let entries: Vec<_> = entries.filter_map(|(_, e)| as_menu_item(e, cx.env())).collect();
        let more = menu_button(toolbar_button(icons::ELLIPSIS, tr("More")), menu(entries)).el();
        st.hidden.resize_with(items.len() + 1, Default::default);
        for (e, hidden) in items.into_iter().chain([more]).zip(&st.hidden) {
            // Until the layout decides. Shortcuts work either way.
            hidden.set(false);
            let e = wrap(e, EnvMod(Rc::new(|e| (e.on_glass, e.grouped) = (true, true))));
            cx.children.push(El::with_children(Cover(hidden.clone()), vec![e]));
        }
    }
    fn layout(&mut self, st: &mut GroupState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let pad = GROUP_PAD * 2.0;
        let (n, room) = (self.items, c.max.w - pad);
        let free = Constraints::up_to(size(f32::INFINITY, (c.max.h - pad).max(0.0)));
        let mut sizes: Vec<Size> = (0..=n).map(|i| cx.layout_child(i, free)).collect();
        let cost = |s: &Size| s.w + GROUP_GAP;
        let all: f32 = sizes[..n].iter().map(cost).sum::<f32>() - GROUP_GAP;
        let menu = all > room + 0.01;
        if menu {
            // What cannot be in a menu stays, and takes its share first.
            let env = cx.env().clone();
            let fixed: Vec<bool> = (0..n).map(|i| as_menu_item(&cx.children[i], &env).is_none()).collect();
            let kept = |fixed: &[bool]| (0..n).filter(|i| fixed[*i]).map(|i| cost(&sizes[i])).sum::<f32>();
            let mut left = room - sizes[n].w - kept(&fixed);
            for i in 0..n {
                let fits = fixed[i] || cost(&sizes[i]) <= left;
                if !fixed[i] {
                    // Once one is missing, so are those after it.
                    left = if fits { left - cost(&sizes[i]) } else { 0.0 };
                }
                st.hidden[i].set(!fits);
            }
        }
        st.hidden[n].set(!menu);
        if !menu {
            st.hidden[..n].iter().for_each(|h| h.set(false));
        }
        let shown = |i: usize| !st.hidden[i].get();
        let used: f32 = (0..=n).filter(|i| shown(*i)).map(|i| cost(&sizes[i])).sum::<f32>() - GROUP_GAP;
        if used > room + 0.01 {
            // Not even that fits, so everything becomes narrower.
            let k = (room / used).max(0.0);
            for (i, s) in sizes.iter_mut().enumerate().filter(|(i, _)| shown(*i)) {
                *s = cx.layout_child(i, Constraints::up_to(size(s.w * k, free.max.h)));
            }
        }
        let h = (0..=n).filter(|i| shown(*i)).map(|i| sizes[i].h).fold(0.0, f32::max);
        let own = c.clamp(size(used.max(0.0).min(room) + pad, h + pad));
        let mut x = GROUP_PAD;
        for i in (0..=n).filter(|i| shown(*i)) {
            cx.place_child(i, pt(x, (own.h - sizes[i].h) / 2.0));
            x += cost(&sizes[i]);
        }
        own
    }
    fn paint(&mut self, st: &mut GroupState, cx: &mut PaintCx<S>) {
        bar_glass(cx, vec![GlassShape { rect: cx.bounds(), radii: Corners::CAPSULE }], 0.0, (Point::ZERO, 0.0));
        for (i, hidden) in st.hidden.iter().enumerate() {
            if !hidden.get() {
                cx.paint_child(i);
            }
        }
    }
    fn event(&mut self, _: &mut GroupState, cx: &mut EventCx<S>, e: &Event) {
        // A press between two buttons must not reach what is beneath.
        if matches!(e, Event::PointerDown(p) if p.button == PointerButton::Primary) {
            cx.stop();
        }
    }
    fn adapts(&self) -> bool {
        true
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// Everyday glass, or a quiet fill where there is glass beneath already.
///
/// `light` is where the pointer touches it and how strongly.
fn bar_glass<S: 'static>(cx: &mut PaintCx<S>, shapes: Vec<GlassShape>, merge: f32, light: (Point, f32)) {
    if cx.env().on_glass {
        let fill = cx.theme().colors.tertiary_fill;
        for s in shapes {
            cx.scene.fill(s.rect, s.radii, fill);
        }
    } else {
        let style = cx.theme().glass;
        cx.scene.glass(Glass::merged(shapes, merge, style).glow(light.0, 60.0, light.1));
    }
}

/// Gives controls that stand directly in a toolbar the height of the bar's groups.
struct Item;
impl<S: 'static> Widget<S> for Item {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let min = if is_control(&cx.children[0]) { Size::square(ITEM).min(c.max) } else { Size::ZERO };
        let s = cx.layout_child(0, Constraints::new(min, c.max));
        cx.place_child(0, Point::ZERO);
        c.clamp(s)
    }
}
/// Looks through modifiers, which all have exactly one child.
fn is_control<S: 'static>(e: &El<S>) -> bool {
    e.w.focusable() || matches!(e.children.as_slice(), [c] if is_control(c))
}

/// Goes back to the page before, which it names.
struct BackButton<S: 'static> {
    title: String,
    go: Action<S>,
}
impl<S: 'static> BackButton<S> {
    const ICON: f32 = 18.0;
    /// Room before the title, and after it.
    const PAD: (f32, f32) = (30.0, 15.0);

    fn font(env: &Env) -> TextStyle {
        env.theme.typography.body.clone().weight(550.0)
    }
}
impl<S: 'static> Widget<S> for BackButton<S> {
    type State = PressState;
    fn layout(&mut self, _: &mut PressState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let font = Self::font(cx.env());
        let w = cx.text(&self.title, &font, TextOptions::single_line(150.0)).size().w.ceil();
        let w = if w > 0.0 { w + Self::PAD.0 + Self::PAD.1 } else { ITEM };
        // Without room for a few letters the arrow has to do.
        let w = if c.max.w < 80.0 { ITEM } else { w };
        c.clamp(size(w, ITEM))
    }
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let r = cx.bounds();
        let shape = st.push_drop(cx, r, press);
        let (color, dark, on_glass) = (cx.env().label(), cx.theme().is_dark(), cx.env().on_glass);
        let light = press * 0.28 + hover * if dark { 0.03 } else { 0.08 };
        bar_glass(cx, vec![GlassShape { rect: shape, radii: Corners::CAPSULE }], 0.0, (st.at, light));
        if on_glass {
            cx.scene.fill(r, Corners::CAPSULE, color.alpha(hover * 0.05 + press * 0.07));
        }
        let x = if r.w > ITEM { r.x + 9.0 } else { r.center().x - Self::ICON / 2.0 - 1.0 };
        let icon = rect(x, r.center().y - Self::ICON / 2.0, Self::ICON, Self::ICON);
        cx.scene.icon(icons::CHEVRON_LEFT, icon, 2.4, color);
        let room = r.w - Self::PAD.0 - Self::PAD.1 + 1.0;
        if room > 10.0 {
            let font = Self::font(cx.env());
            let l = cx.text(&self.title, &font, TextOptions::single_line(room));
            cx.scene.text(&l, pt(r.x + Self::PAD.0, r.center().y - l.size().h / 2.0), color);
        }
        cx.focus_ring(r, r.h / 2.0);
        cx.scene.pop_transform();
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if st.event(cx, e) {
            cx.emit(&self.go);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Button, tr("Back"));
        n.set_description(self.title.clone());
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn adapts(&self) -> bool {
        true
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// Lays out a toolbar: leading items, trailing items and maybe the window buttons.
struct Bar {
    title: String,
    height: f32,
    offset: Option<Offset>,
    /// The window's buttons are elsewhere, because the bar is not in their corner.
    no_controls: Rc<Cell<bool>>,
    /// The stack that it is part of.
    stage: Option<Rc<Stage>>,
}
impl Bar {
    /// Whether the window's buttons, or the room for them, belong in this bar.
    fn has_controls<S: 'static>(&self, env: &Env, bounds: Rect, window: Size, children: &[El<S>]) -> bool {
        let native = WindowControlsStyle::platform() == WindowControlsStyle::Native;
        children.len() > 2
            && if controls_lead(env) { bounds.x < 40.0 } else { !native || window.w - bounds.right() < 40.0 }
    }
}
#[doc(hidden)]
#[derive(Default)]
pub struct BarState {
    /// Where the title may go, relative to the bar.
    free: (f32, f32),
    /// Whether the window's buttons were not here when the bar was drawn last. Only then
    /// it is certain where the bar is.
    no_controls: bool,
    morph: Morph,
}
/// The names of all controls in a part of a toolbar.
fn name_controls<S: 'static>(e: &El<S>, names: &mut Vec<String>) {
    match e.w.menu_item() {
        Some(i) => names.push(i.label),
        None if e.w.focusable() => names.push(String::new()),
        None => e.children.iter().for_each(|c| name_controls(c, names)),
    }
}
impl<S: 'static> Widget<S> for Bar {
    type State = BarState;
    fn build(&mut self, st: &mut BarState, cx: &mut BuildCx<S>) {
        let mut names = Vec::new();
        for end in &cx.children[..2] {
            name_controls(end, &mut names);
            names.push(String::from("|"));
        }
        st.morph.set_controls(names, cx.env().direction.is_rtl());
    }
    fn layout(&mut self, st: &mut BarState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = size(c.biggest_or(size(480.0, 0.0)).w, c.clamp(size(0.0, self.height)).h);
        let (mut left, mut right) = (BAR_MARGIN, own.w - BAR_MARGIN);
        self.no_controls.set(st.no_controls);
        if cx.children.len() > 2 && !st.no_controls {
            let s = cx.layout_child(2, Constraints::up_to(own));
            let lead = controls_lead(cx.env());
            match WindowControlsStyle::platform() {
                // Only the bar in the corner of the window has to make room.
                WindowControlsStyle::Native if lead => left += s.w,
                WindowControlsStyle::Native => right -= s.w,
                style => {
                    // Rectangular buttons belong in the very corner.
                    let flush = style == WindowControlsStyle::Flush;
                    let inset = if flush { 0.0 } else { BAR_MARGIN };
                    let y = if flush { 0.0 } else { ((own.h - s.h) / 2.0).round() };
                    let x = if lead { inset } else { own.w - inset - s.w };
                    cx.place_child(2, pt(x, y));
                    if lead {
                        left = x + s.w + BAR_MARGIN;
                    } else {
                        right = x - BAR_MARGIN;
                    }
                }
            }
        }
        let room = |w: f32| Constraints::up_to(size(w.max(0.0), own.h));
        let y = |s: Size| ((own.h - s.h) / 2.0).round();
        // Trailing controls are the page's own, so navigation gives way first.
        let t = cx.layout_child(1, room(right - left - ITEM - 8.0));
        cx.place_child(1, pt(right - t.w, y(t)));
        let l = cx.layout_child(0, room(right - left - t.w - 8.0));
        cx.place_child(0, pt(left, y(l)));
        let gap = |w: f32| if w > 0.0 { w + BAR_MARGIN } else { 0.0 };
        st.free = (left + gap(l.w), right - gap(t.w));
        own
    }
    fn paint(&mut self, st: &mut BarState, cx: &mut PaintCx<S>) {
        // The title takes over once the large one has moved beneath the bar.
        let mut ends = [cx.scene.len(); 5];
        let show = self.offset.as_ref().map_or(1.0, |o| ((o.get().y - 24.0) / 16.0).clamp(0.0, 1.0));
        let free = st.free;
        let room = free.1 - free.0;
        if show > 0.0 && room > 20.0 {
            let r = cx.bounds();
            let style = cx.theme().typography.title3.clone().size(15.0);
            let l = cx.text(&self.title, &style, TextOptions::single_line(room));
            // Centred in the bar if possible, otherwise as close as the controls allow.
            let x = ((r.w - l.size().w) / 2.0).clamp(free.0, (free.1 - l.size().w).max(free.0));
            let y = (r.h - l.size().h) / 2.0 + (1.0 - show) * 6.0;
            let color = cx.env().label().fade(show * if cx.is_window_active() { 1.0 } else { 0.6 });
            cx.scene.text(&l, r.origin() + pt(x.round(), y), color);
        }
        // Where two toolbars turn into each other, nobody means the one that is not seen.
        let faint = self.stage.as_ref().is_some_and(|s| s.shift.get().is_some() && s.share.get() < bars::SEEN);
        cx.children[..2].iter_mut().for_each(|c| c.node.faint = faint);
        for i in 0..3 {
            ends[i + 1] = cx.scene.len();
            if i < cx.child_count() && (i < 2 || !self.no_controls.get()) {
                cx.paint_child(i);
            }
        }
        ends[4] = cx.scene.len();
        let parts = std::array::from_fn(|i| ends[i]..ends[i + 1]);
        st.morph.note(cx.scene, &parts);
        match self.stage.as_ref().filter(|s| s.shift.get().is_some()) {
            Some(stage) => {
                let picture = BarPicture::take(cx.scene, parts, cx.env().direction.is_rtl());
                stage.bar.replace(Some(picture));
                st.morph.finish();
            }
            None => st.morph.paint(cx, parts),
        }
        st.no_controls = !self.has_controls(cx.env(), cx.bounds(), cx.window_size(), cx.children);
        if cx.child_count() > 2 && st.no_controls != self.no_controls.get() {
            cx.request_layout();
        }
    }
    fn access(&self, _: &BarState, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::Toolbar, self.title.clone()))
    }
}

// ---- pages -------------------------------------------------------------------

/// A page with a toolbar. Create one with [`scroll_page`], [`list_page`] or
/// [`fixed_page`].
#[must_use]
pub struct PageView<S: 'static> {
    pub(super) toolbar: Toolbar<S>,
    body: Body<S>,
    pinned: Option<El<S>>,
    bottom: Option<El<S>>,
    margin: f32,
    refresh: Option<Refresh<S>>,
}

/// A page whose content scrolls beneath a floating [`toolbar`]. The title starts out
/// large above the content and moves into the bar when that scrolls.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { sounds: bool }
/// # fn messages(_: &App) -> El<App> { spacer() }
/// # fn show(_: impl View<App>) {}
/// # fn view(app: &App) {
/// # show(
/// scroll_page("Settings", column((text("General").headline(), toggle("Sounds", bind!(app.sounds)))))
/// # ); show(
/// scroll_page(toolbar("Inbox").trailing(icon_button(icons::PENCIL, "Write")), messages(app))
/// # );
/// # }
/// ```
pub fn scroll_page<S: 'static>(toolbar: impl Into<Toolbar<S>>, content: impl View<S>) -> PageView<S> {
    PageView {
        toolbar: toolbar.into(),
        body: Body::Scroll(content.el()),
        pinned: None,
        bottom: None,
        margin: MARGIN,
        refresh: None,
    }
}
/// Like [`scroll_page`], for a [`lazy_list`](crate::lazy_list()) or a
/// [`lazy_grid`](crate::lazy_grid()), which scroll by themselves. Rows and cells pass beneath
/// the toolbar, and beneath the tab bar of a [`tab_view`].
///
/// ```
/// # use liquid_rust::*;
/// # struct App { mail: Vec<Mail>, query: String }
/// # struct Mail { subject: String }
/// # fn view(app: &App) -> impl View<App> {
/// list_page("Inbox", lazy_list(app.mail.len(), |app: &App, i| list_row(&app.mail[i].subject)))
///     .pinned(search_field(bind!(app.query)))
/// # }
/// ```
pub fn list_page<S: 'static>(toolbar: impl Into<Toolbar<S>>, list: LazyList<S>) -> PageView<S> {
    let margin = if list.is_grid() { MARGIN } else { 0.0 };
    PageView {
        toolbar: toolbar.into(),
        body: Body::List(Box::new(list)),
        pinned: None,
        bottom: None,
        margin,
        refresh: None,
    }
}
/// A page whose content takes up exactly the space below the [`toolbar`], for content
/// that scrolls by itself or not at all.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { note: String }
/// # fn view(app: &App) -> impl View<App> {
/// fixed_page("Notes", text_editor(bind!(app.note)).fill()).margin(20.0)
/// # }
/// ```
pub fn fixed_page<S: 'static>(toolbar: impl Into<Toolbar<S>>, content: impl View<S>) -> PageView<S> {
    PageView {
        toolbar: toolbar.into(),
        body: Body::Fixed(content.el()),
        pinned: None,
        bottom: None,
        margin: 0.0,
        refresh: None,
    }
}
impl<S: 'static> PageView<S> {
    /// Space at both sides of the content. The default is 20, or 0 for a [`fixed_page`] and for
    /// the rows of a [`list_page`].
    pub fn margin(mut self, m: f32) -> Self {
        self.margin = m;
        self
    }
    /// Runs `f` when the user pulls the page down. See
    /// [`Scroll::on_refresh`](crate::Scroll::on_refresh). A [`fixed_page`] cannot be pulled.
    pub fn on_refresh(mut self, refreshing: bool, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.refresh = Some(Refresh { active: refreshing, run: Rc::new(f) });
        self
    }
    /// A single line of controls beneath the title that stays in view while the content
    /// scrolls, such as a search field or a segmented control.
    pub fn pinned(mut self, v: impl View<S>) -> Self {
        self.pinned = Some(v.el());
        self
    }
    /// See [`View::bottom_bar`]. This one goes with the page, also in a
    /// [`navigation_stack`] or a [`list_detail`](crate::list_detail()).
    pub fn bottom_bar(mut self, bar: impl View<S>) -> Self {
        self.bottom = Some(bar.el());
        self
    }
}
impl<S: 'static> View<S> for PageView<S> {
    fn el(mut self) -> El<S> {
        let window_bar = self.toolbar.window_bar;
        let bottom = self.bottom.take();
        let page =
            El::new(PageBox { page: Some(self), window_bar, top: 0.0, collapses: false, pinned: false, stage: None });
        match bottom {
            Some(bar) => page.bottom_bar(bar),
            None => page,
        }
    }
}

enum Body<S: 'static> {
    Scroll(El<S>),
    Fixed(El<S>),
    List(Box<LazyList<S>>),
}

/// Height of the line of pinned controls.
const PINNED: f32 = 48.0;
/// Space at both sides of what a page shows, and below it.
const MARGIN: f32 = 20.0;

/// What a page and its parts tell each other.
#[derive(Clone, Default)]
struct PageState {
    offset: Offset,
    /// Height of the large title.
    title: Rc<Cell<f32>>,
}

struct PageBox<S: 'static> {
    page: Option<PageView<S>>,
    window_bar: bool,
    /// Bottom of the toolbar, and whether the title above pinned controls scrolls away.
    top: f32,
    collapses: bool,
    pinned: bool,
    stage: Option<Rc<Stage>>,
}
impl<S: 'static> PageBox<S> {
    /// Where the pinned controls are now.
    fn pinned_at(&self, st: &PageState) -> f32 {
        let title = if self.collapses { st.title.get() } else { 0.0 };
        self.top + if title > 0.0 { (title - st.offset.get().y).max(0.0) } else { 0.0 }
    }
}
impl<S: 'static> Widget<S> for PageBox<S> {
    type State = PageState;
    fn build(&mut self, st: &mut PageState, cx: &mut BuildCx<S>) {
        let Some(PageView { mut toolbar, body, pinned, margin, refresh, .. }) = self.page.take() else { return };
        let area = cx.env().safe_area;
        // Beneath another bar this is not the top of the window.
        toolbar.window_bar &= area.top == 0.0;
        self.window_bar = toolbar.window_bar;
        self.stage = toolbar.stage.clone();
        self.pinned = pinned.is_some();
        let top = area.top + toolbar.height;
        self.top = top;
        let left = area.left + margin;
        let extra = if self.pinned { PINNED } else { 0.0 };
        self.collapses = toolbar.large_title && !matches!(body, Body::Fixed(_));
        let title = LargeTitle { title: toolbar.title.clone(), state: st.clone(), painted: true };
        if self.collapses {
            toolbar.offset = Some(st.offset.clone());
        }
        let below = if area.bottom > 0.0 { area.bottom + 16.0 } else { 0.0 };
        let fades = (top + extra + 20.0, below);
        let mut hidden = None;
        let body = match body {
            Body::Scroll(content) => {
                let mut parts = Vec::new();
                if self.collapses {
                    parts.push(El::new(title));
                }
                if self.pinned {
                    parts.push(View::<S>::height((), extra));
                }
                parts.push(without_safe_area(content));
                let mut page = scroll(column(parts).gap(0.0).items(Align::Stretch))
                    .content_inset((top, margin, area.bottom + 20.0, left))
                    .edge_fade(fades.0, fades.1)
                    .offset_into(st.offset.clone());
                page.refresh = refresh;
                page.el()
            }
            Body::Fixed(content) => {
                let inset = Insets::new(top + extra, margin, area.bottom, left);
                wrap(without_safe_area(content), Padding(inset))
            }
            Body::List(list) => {
                let (given, below) = (list.inset, if list.is_grid() { MARGIN } else { 12.0 });
                let mut list = list.edge_fade(fades.0, fades.1).content_inset(Insets {
                    top: top + given.top,
                    right: margin + given.right,
                    bottom: area.bottom + below + given.bottom,
                    left: left + given.left,
                });
                if refresh.is_some() {
                    list.refresh = refresh;
                }
                if self.collapses {
                    // The list draws the title, and this speaks for it.
                    hidden = Some(El::new(LargeTitle { painted: false, ..title.clone() }));
                }
                let title = self.collapses.then_some(title);
                // Above what is in the rows, or above the cells.
                let x = if list.is_grid() { list.inset.left } else { left + 14.0 };
                list.lead = Some(Lead { title, state: st.clone(), base: list.inset.top, extra, x });
                without_safe_area(list.el())
            }
        };
        cx.children.extend([body, toolbar.el()]);
        // One line, whatever the view would like.
        cx.children.extend(
            pinned.map(|v| wrap(v, Padding(Insets::new(0.0, margin.max(14.0), 0.0, area.left + margin.max(14.0))))),
        );
        cx.children.extend(hidden);
    }
    fn first_read(&self) -> usize {
        1
    }
    fn pane(&self, _: usize) -> bool {
        true
    }
    fn layout(&mut self, st: &mut PageState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = c.biggest_or(size(480.0, 480.0));
        let area = cx.env().safe_area;
        let hidden = 2 + self.pinned as usize;
        if cx.child_count() > hidden {
            let w = own.w - area.horizontal() - 40.0;
            cx.layout_child(hidden, Constraints::up_to(size(w.max(1.0), f32::INFINITY)));
            cx.place_child(hidden, pt(area.left + 20.0, self.top));
        }
        // Content passes beneath bars at every side but the one with the scroll indicator.
        cx.layout_child(0, Constraints::tight(size((own.w - area.right).max(0.0), own.h)));
        if self.pinned {
            let s = cx.layout_child(2, Constraints::tight(size((own.w - area.right).max(0.0), PINNED - 12.0)));
            debug_assert!(s.h <= PINNED);
            cx.place_child(2, pt(0.0, self.pinned_at(st)));
        }
        // The window's buttons belong in its corner, above any inspector.
        let right = if self.window_bar && !controls_lead(cx.env()) { 0.0 } else { area.right };
        let w = (own.w - area.left - right).max(0.0);
        cx.layout_child(1, Constraints::new(size(w, 0.0), size(w, own.h)));
        cx.place_child(1, pt(area.left, area.top));
        own
    }
    fn paint(&mut self, st: &mut PageState, cx: &mut PaintCx<S>) {
        cx.paint_child(0);
        if self.pinned {
            // The content has just told how far it is scrolled.
            let y = self.pinned_at(st);
            let title = if self.collapses { st.title.get() } else { 0.0 };
            let beneath = ((st.offset.get().y - title) / 16.0).clamp(0.0, 1.0);
            if beneath > 0.0 {
                // Controls are hard to read with text right behind them.
                let r = cx.bounds();
                let c = cx.theme().colors.background;
                let c = c.alpha(if cx.theme().reduce_transparency { 1.0 } else { 0.95 } * beneath);
                let h = y + PINNED - 8.0;
                cx.scene.fill(rect(r.x, r.y, r.w, h), 0.0, c);
                cx.scene.fill(rect(r.x, r.y + h, r.w, 18.0), 0.0, crate::Gradient::vertical(&[c, c.alpha(0.0)]));
            }
            cx.place_child(2, pt(0.0, y));
            cx.paint_child(2);
        }
        // While pages move, their toolbars stay.
        let area = cx.env().safe_area;
        let shift = self.stage.as_ref().and_then(|s| s.shift.get()).unwrap_or(0.0);
        cx.place_child(1, pt(area.left - shift, area.top));
        cx.paint_child(1);
        let hidden = self.stage.as_ref().and_then(|s| s.hidden.get());
        cx.children.iter_mut().enumerate().filter(|c| c.0 != 1).for_each(|(_, c)| c.node.covered = hidden);
        // A page that is covered in the end is not drawn again, but moves back to its place.
        cx.place_child(1, pt(area.left, area.top));
    }
}

/// The part of a [`list_page`] that scrolls above the rows.
pub(crate) struct Lead {
    title: Option<LargeTitle>,
    state: PageState,
    /// Bottom of the toolbar.
    base: f32,
    /// Height of what is pinned below the title.
    extra: f32,
    x: f32,
}
impl Lead {
    /// Space above the rows.
    pub fn top(&self) -> f32 {
        self.base + self.title.as_ref().map_or(0.0, |_| self.state.title.get()) + self.extra
    }
    /// Where the scroll indicator starts.
    pub fn base(&self) -> f32 {
        self.base
    }
    /// Where something that stays above the rows is once the large title has gone.
    pub fn pinned(&self) -> f32 {
        self.base + self.extra
    }
    pub fn paint<S: 'static>(&self, cx: &mut PaintCx<S>, scrolled: f64) {
        self.state.offset.set(pt(0.0, scrolled as f32));
        let (r, h) = (cx.bounds(), self.state.title.get());
        let y = self.base - scrolled as f32;
        if let Some(t) = self.title.as_ref().filter(|_| y + h > 0.0) {
            t.draw(cx, rect(r.x + self.x, r.y + y, (r.w - self.x - 20.0).max(1.0), h));
        }
    }
}

#[derive(Clone)]
struct LargeTitle {
    title: String,
    state: PageState,
    painted: bool,
}
impl LargeTitle {
    fn text(&self, sys: &Rc<RefCell<TextSystem>>, env: &Env, w: f32) -> Arc<TextLayout> {
        let direction = Some(env.direction);
        let opts = TextOptions { max_width: Some(w), max_lines: Some(2), direction, ..Default::default() };
        sys.borrow_mut().layout(&self.title, &env.theme.typography.large_title, opts)
    }
    fn draw<S: 'static>(&self, cx: &mut PaintCx<S>, r: Rect) {
        let l = self.text(&cx.text_system(), cx.env(), r.w);
        // Pulling the page down stretches the title a little.
        let pull = 1.0 + (-self.state.offset.get().y / 900.0).clamp(0.0, 0.12);
        cx.scene.push_transform(pull, pt(r.x, r.bottom()), Point::ZERO);
        let color = cx.env().label();
        cx.scene.text(&l, r.origin(), color);
        cx.scene.pop_transform();
    }
}
impl<S: 'static> Widget<S> for LargeTitle {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let h = self.text(&cx.text_system(), cx.env(), c.max.w).size().h;
        let s = c.clamp(size(c.max.w, h.ceil() + 12.0));
        self.state.title.set(s.h);
        s
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        if self.painted {
            self.draw(cx, cx.bounds());
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::Heading, self.title.clone()))
    }
}

// ---- navigation stack --------------------------------------------------------

/// Pages on top of each other. Create one with [`navigation_stack`].
#[must_use]
pub struct NavigationStack<S: 'static, P> {
    path: Binding<S, Vec<P>>,
    pages: Vec<(u64, PageView<S>)>,
}

/// Shows the last page of `path`, or `root` while the path is empty. Pushing a value
/// onto the path in your app's state slides its page in, and removing it slides the page
/// out again.
///
/// Every page but the root gets a button back to the page before. Alt+Left, Cmd+[, the
/// back button of a mouse, a swipe from the left edge and one with two fingers on a trackpad
/// do the same. Pages that are covered keep their scroll offset and other local state.
///
/// ```
/// # use liquid_rust::*;
/// #[derive(Clone, Hash)]
/// enum Place { Album(u32), Photo(u32) }
///
/// # struct App { path: Vec<Place> }
/// # impl App { fn album_name(&self, _: u32) -> String { String::new() } }
/// # fn albums(_: &App) -> El<App> { spacer() }
/// # fn album(_: &App, _: u32) -> El<App> { spacer() }
/// # fn photo(_: &App, _: u32) -> El<App> { spacer() }
/// # fn view(app: &App) -> impl View<App> {
/// navigation_stack(bind!(app.path), scroll_page("Library", albums(app)), |place| match place {
///     Place::Album(id) => scroll_page(app.album_name(*id), album(app, *id)),
///     Place::Photo(id) => fixed_page("Photo", photo(app, *id)),
/// })
/// # }
/// ```
///
/// If one place in the interface shows different stacks at different times, give each a
/// [`key`](View::key).
pub fn navigation_stack<S: 'static, P: Clone + Hash + 'static>(
    path: impl Into<Binding<S, Vec<P>>>,
    root: PageView<S>,
    page: impl Fn(&P) -> PageView<S>,
) -> NavigationStack<S, P> {
    let path = path.into();
    let rest = path.value.iter().enumerate().map(|(i, p)| (key_of((i, p)), page(p)));
    let pages = std::iter::once((key_of("root"), root)).chain(rest).collect();
    NavigationStack { path, pages }
}
impl<S: 'static, P: Clone + 'static> NavigationStack<S, P> {
    /// Also called with the shorter path when the user goes back.
    pub fn on_change(mut self, f: impl Fn(&mut S, Vec<P>, &mut Cx) + 'static) -> Self {
        also(&mut self.path, f);
        self
    }
}
impl<S: 'static, P: Clone + 'static> View<S> for NavigationStack<S, P> {
    fn el(self) -> El<S> {
        let Binding { mut value, set } = self.path;
        value.pop();
        let back = set.filter(|_| self.pages.len() > 1);
        let back = back.map(|set| -> Action<S> { Rc::new(move |s, cx| set(s, value.clone(), cx)) });
        let mut e = El::new(NavBox { pages: self.pages, back });
        e.keep = Keep::Children;
        e
    }
}

struct NavBox<S: 'static> {
    pages: Vec<(u64, PageView<S>)>,
    back: Option<Action<S>>,
}

/// A page that can be seen, at rest or on its way in or out.
struct Layer {
    page: u64,
    /// How far it is out of view: 0 is in place, 1 is gone.
    out: Animated<f32>,
    leaves: bool,
    dragged: bool,
}
impl Layer {
    fn new(page: u64, out: f32) -> Self {
        Layer { page, out: Animated::new(out), leaves: false, dragged: false }
    }
}
/// What the stack shares with the strip that follows swipes.
#[derive(Default)]
struct Track {
    /// From the bottom to the top. There is only one while nothing moves.
    layers: RefCell<Vec<Layer>>,
    width: Cell<f32>,
    /// How far out the page was when the fingers caught it.
    from: Cell<f32>,
}
impl Track {
    /// Moves page `over` off page `under`. Returns whether it was thrown out.
    fn follow(&self, over: u64, under: u64, step: SwipeStep) -> bool {
        let mut layers = self.layers.borrow_mut();
        if !layers.iter().any(|l| l.page == over) {
            layers.push(Layer::new(over, 0.0));
        }
        if layers[0].page == over {
            layers.insert(0, Layer::new(under, 0.0));
        }
        let Some(l) = layers.iter_mut().find(|l| l.page == over) else { return false };
        let w = self.width.get().max(1.0);
        if !std::mem::take(&mut l.dragged) {
            self.from.set(l.out.value());
        }
        match step {
            SwipeStep::Moved(d) => {
                l.dragged = true;
                l.out.snap((self.from.get() + d / w).clamp(0.0, 1.0));
                false
            }
            SwipeStep::Ended(v) => {
                l.out.set_velocity(v / w);
                v > 300.0 || (v > -300.0 && l.out.value() > 0.5)
            }
            SwipeStep::Cancelled => false,
        }
    }
}
struct NavState<S: 'static> {
    /// The visible page and how deep it is.
    top: Option<(u64, usize)>,
    track: Rc<Track>,
    /// Pages that are no longer in the path but have not left the screen yet.
    gone: Vec<El<S>>,
    /// What had keyboard focus in each covered page.
    focus: Vec<Option<Id>>,
    moved: bool,
    /// Two fingers on a trackpad that go back.
    swipe: Swipe,
    stage: Rc<Stage>,
}
impl<S: 'static> Default for NavState<S> {
    fn default() -> Self {
        NavState {
            top: None,
            track: Default::default(),
            gone: Vec::new(),
            focus: Vec::new(),
            moved: false,
            swipe: Swipe::default(),
            stage: Default::default(),
        }
    }
}

impl<S: 'static> Widget<S> for NavBox<S> {
    type State = NavState<S>;

    fn build(&mut self, st: &mut NavState<S>, cx: &mut BuildCx<S>) {
        let old = cx.take_previous();
        let pages = std::mem::take(&mut self.pages);
        let depth = pages.len() - 1;
        let top = pages[depth].0;
        let in_path = |k: Option<u64>| pages.iter().any(|p| Some(p.0) == k);

        // Coming back to a page that is still leaving continues where it was.
        for mut g in std::mem::take(&mut st.gone) {
            if in_path(g.key) {
                g.collect_states(&mut cx.shared.states);
            } else {
                st.gone.push(g);
            }
        }
        let before = st.top.replace((top, depth));
        let mut layers = st.track.layers.borrow_mut();
        if layers.is_empty() {
            layers.push(Layer::new(top, 0.0));
        }
        if let Some((prev, prev_depth)) = before
            && prev != top
        {
            // What followed a finger goes on by itself: the strip that did is another one now.
            layers.iter_mut().for_each(|l| l.dragged = false);
            let mut at = layers.iter().position(|l| l.page == top);
            if depth < prev_depth {
                if at.is_none() {
                    layers.insert(0, Layer::new(top, 0.0));
                    at = Some(0);
                }
                // Everything above moves out of the way.
                for l in layers.iter_mut().skip(at.map_or(0, |i| i + 1)) {
                    l.leaves = true;
                }
            } else if at.is_none() {
                at = Some(layers.len());
                layers.push(Layer::new(top, 1.0));
            }
            if let Some(l) = at.and_then(|i| layers.get_mut(i)) {
                l.leaves = false;
            }
            for mut e in old {
                if !in_path(e.key) && layers.iter().any(|l| Some(l.page) == e.key) {
                    e.restore_states(&mut cx.shared.states);
                    st.gone.push(e);
                }
            }
            st.moved = true;
            st.swipe = Swipe::default();
        }
        drop(layers);

        let mut title = String::new();
        for (i, (key, mut page)) in pages.into_iter().enumerate() {
            let name = page.toolbar.title.clone();
            // Only the top page can be reached, so all back buttons do the same.
            page.toolbar.back = self.back.clone().filter(|_| i > 0).map(|b| (title, b));
            title = name;
            page.toolbar.stage = Some(st.stage.clone());
            let mut e = El::with_children(NavPage { covered: i < depth }, vec![page.el()]);
            e.key = Some(key);
            cx.children.push(e);
        }
        if let Some(back) = &self.back {
            let arrow = if cx.env().direction.is_rtl() { "alt+right" } else { "alt+left" };
            for keys in [arrow, "cmd+["] {
                cx.shortcut(Shortcut::parse(keys).expect("valid shortcut"), back.clone());
            }
            let under = cx.children[depth - 1].key.unwrap_or_default();
            cx.children.push(El::new(SwipeBack { over: top, under, track: st.track.clone(), back: back.clone() }));
        }
    }

    fn layout(&mut self, st: &mut NavState<S>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = c.biggest_or(size(480.0, 480.0));
        st.track.width.set(own.w);
        let pages = st.top.map_or(0, |t| t.1 + 1);
        for i in 0..cx.child_count() {
            let s = if i < pages { own } else { size(EDGE, own.h) };
            cx.layout_child(i, Constraints::tight(s));
            let x = if i < pages { 0.0 } else { cx.env().safe_area.left };
            cx.place_child(i, pt(x, 0.0));
        }
        if std::mem::take(&mut st.moved) {
            self.move_focus(st, cx, pages - 1);
        }
        own
    }

    fn paint(&mut self, st: &mut NavState<S>, cx: &mut PaintCx<S>) {
        if st.top.is_none() {
            return;
        }
        let mut layers = st.track.layers.borrow_mut();
        for l in layers.iter_mut().filter(|l| !l.dragged) {
            cx.fade(&mut l.out, l.leaves as u8 as f32, Spring::PAGE);
        }
        let moved = layers.len() > 1;
        layers.retain(|l| l.dragged || !(l.leaves && l.out.is_settled()));
        // What lies beneath a page at rest cannot be seen.
        let resting = |l: &Layer| !l.dragged && !l.leaves && l.out.is_settled();
        if let Some(base) = layers.iter().rposition(resting) {
            layers.drain(..base);
        }
        st.gone.retain(|g| layers.iter().any(|l| Some(l.page) == g.key));
        if let [only] = &layers[..]
            && resting(only)
        {
            if moved {
                // Covered pages are not drawn, so they have to go back to their place now. What
                // they have opened may still be there.
                for i in 0..cx.child_count() {
                    let x = cx.child_bounds(i).x - cx.bounds().x;
                    if x < 0.0 {
                        cx.place_child(i, Point::ZERO);
                        cx.children[i].position(cx.node.origin);
                    }
                }
            }
            st.stage.hidden.set(None);
            paint_page(cx, &mut st.gone, only.page, 0.0);
            return;
        }

        let r = cx.bounds();
        // Pages without a background of their own must not overlap.
        let see_through = cx.env().on_glass;
        let bg = cx.theme().colors.background;
        let k = if cx.theme().is_dark() { 2.6 } else { 1.0 };
        cx.scene.push_clip(r, 0.0);
        let mut bars = Vec::new();
        // How much of a page is covered by those on top of it.
        let covered = |i: usize| 1.0 - layers[i + 1..].iter().map(|l| l.out.value()).product::<f32>();
        // How far a page is out of place, or whether it has faded out.
        let place = |i: usize, l: &Layer| match l.out.value() {
            out if cx.reduces_motion() => (out > 0.5) as u8 as f32,
            out => out - covered(i) * if see_through { 1.0 } else { 0.3 },
        };
        let places: Vec<_> = layers.iter().enumerate().map(|(i, l)| cx.to_pixels(place(i, l) * r.w)).collect();
        for (i, l) in layers.iter().enumerate() {
            let (out, covered) = (l.out.value(), covered(i));
            let edge = places[i + 1..].iter().copied().fold(r.w, f32::min).max(0.0);
            let hides = !see_through && edge < r.w;
            st.stage.hidden.set(hides.then(|| rect(r.x + edge, r.y, r.w - edge, r.h)));
            if cx.reduces_motion() {
                let shown = if i == 0 { 1.0 } else { 1.0 - out };
                cx.scene.push_opacity(if see_through { shown * (1.0 - covered) } else { shown });
                if i > 0 && !see_through {
                    cx.scene.fill(r, 0.0, bg);
                }
                paint_page(cx, &mut st.gone, l.page, 0.0);
                cx.scene.pop_opacity();
                continue;
            }
            let at = places[i];
            if i > 0 && !see_through {
                let over = r.translate(pt(at, 0.0));
                let shown = 1.0 - out;
                cx.scene.fill(rect(r.x, r.y, at.max(0.0), r.h), 0.0, Color::black(0.10 * k * shown));
                cx.scene.shadow(over, 0.0, 22.0, Point::ZERO, Color::black(0.16 * k * shown), true);
                cx.scene.fill(over, 0.0, bg);
            }
            // On glass, toolbars have none of their own that others could come out of.
            st.stage.shift.set((!see_through).then_some(at));
            let there = if i == 0 { 1.0 } else { (1.0 - out).clamp(0.0, 1.0) };
            let share = there * (1.0 - covered.clamp(0.0, 1.0));
            st.stage.share.set(share);
            paint_page(cx, &mut st.gone, l.page, at);
            st.stage.shift.set(None);
            if let Some(bar) = st.stage.bar.take() {
                let way = (out - covered).clamp(-1.0, 1.0);
                let way = if cx.env().direction.is_rtl() { -way } else { way };
                bars.push((bar, share, way));
            }
        }
        if !bars.is_empty() {
            // Their parts are where they belong in the window already.
            let mut all = Scene::new();
            let mirror = cx.scene.set_mirror(None);
            if let Some(clip) = cx.scene.clip_bounds() {
                all.push_clip(clip, 0.0);
            }
            cx.scene.set_mirror(mirror);
            let layers: Vec<_> =
                bars.iter().map(|(bar, share, way)| bars::Layer { bar, share: *share, way: *way }).collect();
            bars::blend(&mut all, &layers, false);
            cx.scene.append(all);
        }
        cx.scene.pop_clip();
    }

    fn event(&mut self, st: &mut NavState<S>, cx: &mut EventCx<S>, e: &Event) {
        let (Some(back), Some((over, depth))) = (&self.back, st.top) else { return };
        let step = match e {
            Event::PointerDown(p) if p.button == PointerButton::Back && !cx.is_disabled() => {
                cx.stop();
                return cx.emit(back);
            }
            // A finger on the screen starts from the edge, where nothing else reacts to it.
            Event::Wheel(w) if w.precise && !(w.phase == WheelPhase::Began && cx.core.pointer_is_touch) => {
                st.swipe.wheel(cx, w, 1.0)
            }
            Event::PointerCancel => st.swipe.event(cx, e),
            _ => None,
        };
        let under = depth.checked_sub(1).and_then(|i| cx.children[i].key);
        if let (Some(step), Some(under)) = (step, under) {
            cx.request_frame();
            if st.track.follow(over, under, step) {
                cx.emit(back);
            }
        }
    }
    fn hit_test(&self) -> bool {
        self.back.is_some()
    }
}

/// Paints a page of the stack moved sideways, whether it is in the path or leaving.
fn paint_page<S: 'static>(cx: &mut PaintCx<S>, gone: &mut [El<S>], key: u64, x: f32) {
    if let Some(i) = cx.children.iter().position(|c| c.key == Some(key)) {
        cx.place_child(i, pt(x, 0.0));
        cx.paint_child(i);
    } else if let Some(g) = gone.iter_mut().find(|g| g.key == Some(key)) {
        g.node.pos = pt(x, 0.0);
        g.do_paint(cx.node.origin, cx.core, cx.scene);
    }
}

impl<S: 'static> NavBox<S> {
    /// For keyboard users, focus follows into a new page and returns to where it was
    /// when they go back.
    fn move_focus(&self, st: &mut NavState<S>, cx: &mut LayoutCx<S>, depth: usize) {
        let focus = cx.core.focus;
        let from = focus.and_then(|f| cx.children.iter().position(|c| c.find(f).is_some()));
        if let Some(i) = from.filter(|i| *i < depth) {
            st.focus.resize(depth, None);
            st.focus[i] = focus;
            if cx.core.focus_visible {
                // The page's content rather than its back button, if there is anything.
                let page = &cx.children[depth];
                let mut order = Vec::new();
                if let Some(content) = page.children.first().and_then(|p| p.children.first()) {
                    content.focus_order(None, &mut order);
                }
                page.focus_order(None, &mut order);
                cx.core.set_focus(order.first().copied(), true);
            }
        } else if let Some(saved) = st.focus.get(depth).copied() {
            st.focus.truncate(depth);
            let lost = focus.is_none_or(|f| st.gone.iter().any(|g| g.find(f).is_some()));
            let known = saved.filter(|f| cx.children[depth].find(*f).is_some());
            if cx.core.focus_visible && lost && known.is_some() {
                cx.core.set_focus(known, true);
            }
        }
    }
}

struct NavPage {
    covered: bool,
}
impl<S: 'static> Widget<S> for NavPage {
    type State = ();
    fn inert(&self) -> bool {
        self.covered
    }
}

/// How close to the edge of the screen a swipe has to start.
pub(crate) const EDGE: f32 = 18.0;

/// Follows a finger that drags the top page away.
struct SwipeBack<S: 'static> {
    over: u64,
    under: u64,
    track: Rc<Track>,
    back: Action<S>,
}
/// A sideways swipe, once it is clear that it is one.
#[derive(Default)]
pub(crate) struct Swipe {
    start: Option<Point>,
    active: bool,
    /// How far it went before it was recognised.
    slack: f32,
    /// How far fingers on a trackpad have gone.
    way: f32,
    trace: Trace,
}
/// How far a finger moves before it is clear what it wants.
const SLOP: f32 = 4.0;
pub(crate) enum SwipeStep {
    /// Total distance so far.
    Moved(f32),
    /// The finger was lifted at this speed, in pixels per second.
    Ended(f32),
    Cancelled,
}
impl Swipe {
    /// Tracks a press that began on this widget. Vertical movement is left to scrolling.
    pub fn event<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event) -> Option<SwipeStep> {
        if cx.is_disabled() {
            return self.cancel();
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                *self = Swipe { start: Some(p.pos), trace: Trace::new(p.pos, cx.now()), ..Swipe::default() };
                cx.capture_pointer();
                cx.stop();
                None
            }
            Event::PointerMove(p) => {
                self.trace.add(p.pos, cx.now());
                let d = p.pos - self.start?;
                if !self.active && d.x.abs() > SLOP && d.x.abs() > d.y.abs() {
                    self.active = true;
                    cx.lock_pointer();
                    self.slack = SLOP.copysign(d.x);
                }
                self.active.then_some(SwipeStep::Moved(catch_up(d.x, self.slack)))
            }
            Event::PointerUp(_) => {
                let s = std::mem::take(self);
                s.active.then(|| SwipeStep::Ended(s.trace.velocity(cx.now()).x))
            }
            Event::PointerCancel => self.cancel(),
            _ => None,
        }
    }
    fn cancel(&mut self) -> Option<SwipeStep> {
        std::mem::take(self).active.then_some(SwipeStep::Cancelled)
    }
    /// Follows fingers on a trackpad, or on something that scrolls, if they set out to the
    /// side of `sign`.
    pub fn wheel<S: 'static>(&mut self, cx: &mut EventCx<S>, w: &WheelEvent, sign: f32) -> Option<SwipeStep> {
        if cx.is_disabled() {
            return self.cancel();
        }
        if w.phase == WheelPhase::Began {
            *self = Swipe::default();
            if w.delta.x * sign > w.delta.y.abs() {
                (self.active, self.trace) = (true, Trace::new(Point::ZERO, cx.now()));
                cx.stop();
            }
            return None;
        }
        if !self.active {
            return None;
        }
        cx.stop();
        if w.phase == WheelPhase::Ended {
            // Only a touch screen says how fast the finger was.
            let v = if w.delta.x != 0.0 { w.delta.x } else { self.trace.velocity(cx.now()).x };
            *self = Swipe::default();
            return Some(SwipeStep::Ended(v));
        }
        self.way += w.delta.x;
        self.trace.add(pt(self.way, 0.0), cx.now());
        Some(SwipeStep::Moved(self.way))
    }
    pub fn is_active(&self) -> bool {
        self.active
    }
}
impl<S: 'static> Widget<S> for SwipeBack<S> {
    type State = Swipe;
    fn layout(&mut self, _: &mut Swipe, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn event(&mut self, st: &mut Swipe, cx: &mut EventCx<S>, e: &Event) {
        let Some(step) = st.event(cx, e) else { return };
        cx.request_frame();
        if self.track.follow(self.over, self.under, step) {
            // The app changes the path, and the slide goes on from here.
            cx.emit(&self.back);
        }
    }
    fn hit_test(&self) -> bool {
        false
    }
    fn hit_test_touch(&self) -> bool {
        true
    }
}

// ---- tab bar -----------------------------------------------------------------

/// One entry of a [`tab_bar`]. Create one with [`tab`].
#[must_use]
pub struct Tab<T> {
    value: T,
    face: TabFace,
}
#[derive(Clone)]
struct TabFace {
    label: String,
    icon: Icon,
    badge: Option<String>,
}
impl TabFace {
    /// The text of the badge and how large the badge is. An empty one is a dot.
    fn badge(&self, env: &Env, sys: &RefCell<TextSystem>) -> Option<(Arc<TextLayout>, Size)> {
        let b = self.badge.as_ref()?;
        let style = env.theme.typography.caption.clone().size(10.0).weight(650.0);
        let l = sys.borrow_mut().layout(b, &style, TextOptions::single_line(44.0));
        let s = if b.is_empty() { Size::square(8.0) } else { size((l.size().w + 8.0).max(15.0), 15.0) };
        Some((l, s))
    }
}
/// A tab that stands for `value`.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { unread: u32 }
/// # #[derive(Clone, PartialEq)]
/// # enum Part { Home, Saved }
/// # fn view(app: &App) -> Tab<Part> {
/// tab(Part::Home, icons::HOUSE, "Home").badge(app.unread)
/// # }
/// ```
pub fn tab<T>(value: T, icon: Icon, label: impl Into<String>) -> Tab<T> {
    Tab { value, face: TabFace { label: label.into(), icon, badge: None } }
}
impl<T> Tab<T> {
    /// A short text in a red capsule, such as a number of new messages. Zero and `None`
    /// show nothing, and an empty text shows a dot.
    pub fn badge(mut self, b: impl Into<BadgeContent>) -> Self {
        self.face.badge = b.into().short();
        self
    }
}

/// Switches between the main parts of an app. Create one with [`tab_bar`].
#[must_use]
pub struct TabBar<S: 'static, T> {
    tabs: Vec<Tab<T>>,
    selection: Binding<S, T>,
    action: Option<(Icon, String, Action<S>)>,
}

/// A floating capsule of glass with a tab for each part of the app. The selection can be
/// dragged from tab to tab. Icons are above their labels in compact windows and next to
/// them otherwise.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { part: Part }
/// # #[derive(Clone, PartialEq)]
/// # enum Part { Home, Saved }
/// # fn view(app: &App) -> impl View<App> {
/// tab_bar([tab(Part::Home, icons::HOUSE, "Home"), tab(Part::Saved, icons::HEART, "Saved")], bind!(app.part))
/// # }
/// ```
pub fn tab_bar<S: 'static, T: Clone + PartialEq + 'static>(
    tabs: impl IntoIterator<Item = Tab<T>>,
    selection: impl Into<Binding<S, T>>,
) -> TabBar<S, T> {
    TabBar { tabs: tabs.into_iter().collect(), selection: selection.into(), action: None }
}
impl<S: 'static, T: Clone + PartialEq + 'static> TabBar<S, T> {
    /// Runs after the user chose something else, in addition to what a binding does.
    pub fn on_change(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        also(&mut self.selection, f);
        self
    }
    /// Adds a round button next to the tabs, typically for search.
    pub fn action(mut self, icon: Icon, label: impl Into<String>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some((icon, label.into(), Rc::new(f)));
        self
    }
    fn selected(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.value == self.selection.value)
    }
}
impl<S: 'static, T: Clone + PartialEq + 'static> View<S> for TabBar<S, T> {
    fn el(self) -> El<S> {
        let selected = self.selected();
        let (values, tabs): (Vec<T>, Vec<TabFace>) = self.tabs.into_iter().map(|t| (t.value, t.face)).unzip();
        let select = self
            .selection
            .set
            .map(|set| -> OnChange<S, usize> { Rc::new(move |s, i, cx| set(s, values[i].clone(), cx)) });
        El::new(TabBox { tabs, selected, select, action: self.action })
    }
}

struct TabBox<S: 'static> {
    tabs: Vec<TabFace>,
    selected: Option<usize>,
    select: Option<OnChange<S, usize>>,
    action: Option<(Icon, String, Action<S>)>,
}
#[derive(Default)]
struct TabState {
    /// Tabs and the capsule around them, relative to the bar.
    tiles: Vec<Rect>,
    body: Rect,
    compact: bool,
    blob: Animated<Rect>,
    /// 1 while the selection is lifted off the bar by a finger.
    lift: Animated<f32>,
    merge: Animated<f32>,
    /// Speed of the selection, smoothed and in hundreds of pixels per second.
    speed: Animated<f32>,
    /// Where a finger was last, for the light inside the glass.
    light: f32,
    /// Where the pointer drags the selection to, relative to the bar.
    drag: Option<f32>,
    hover: Option<f32>,
    /// 1 while only the current tab is left of the bar.
    fold: Animated<f32>,
    /// Room for the labels, whatever the fold.
    widths: Vec<f32>,
    /// Pressed while folded, which opens the bar.
    opening: bool,
}
impl TabState {
    fn tile_at(&self, x: f32) -> Option<usize> {
        let near = |r: &Rect| (r.center().x - x).abs();
        (0..self.tiles.len()).min_by(|a, b| near(&self.tiles[*a]).total_cmp(&near(&self.tiles[*b])))
    }
}

const TAB_PAD: f32 = 4.0;
const TAB_GAP: f32 = 10.0;
/// Height of the bar in compact and in wide windows.
const TAB_HEIGHT: (f32, f32) = (58.0, 40.0);
/// Size of what is left of it while folded.
const TAB_FOLDED: f32 = 48.0;

fn between(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl<S: 'static> TabBox<S> {
    fn font(env: &Env, compact: bool) -> TextStyle {
        if compact {
            env.theme.typography.caption.clone().size(10.5).weight(560.0)
        } else {
            env.theme.typography.body.clone().size(13.5).weight(550.0)
        }
    }
    fn key(id: Id, i: usize) -> u64 {
        key_of((id, "tab", i))
    }
    /// What choosing tab `i` does, unless it is selected already.
    fn choose(&self, i: usize) -> Option<Action<S>> {
        let f = self.select.clone().filter(|_| self.selected != Some(i))?;
        Some(Rc::new(move |s, cx| f(s, i, cx)))
    }
}

impl<S: 'static> Widget<S> for TabBox<S> {
    type State = TabState;

    fn build(&mut self, st: &mut TabState, cx: &mut BuildCx<S>) {
        if cx.is_disabled() {
            (st.drag, st.opening) = (None, false);
        }
        for (i, t) in self.tabs.iter().enumerate() {
            // Like radio buttons, the tabs are one stop for the Tab key.
            let active = self.selected.unwrap_or(0) == i;
            let selected = self.selected == Some(i);
            let e = El::new(TabItem { label: t.label.clone(), selected, active, choose: self.choose(i) });
            cx.children.push(e.key(TabBox::<S>::key(cx.node.id, i)));
        }
        let (n, at) = (self.tabs.len(), self.selected.unwrap_or(0));
        let mut keys = Vec::new();
        if n > 1 {
            keys.extend([("ctrl+tab".to_owned(), (at + 1) % n), ("ctrl+shift+tab".to_owned(), (at + n - 1) % n)]);
            keys.extend((0..n.min(9)).map(|i| (format!("cmd+{}", i + 1), i)));
        }
        for (key, i) in keys {
            if let (Some(s), Some(a)) = (Shortcut::parse(&key), self.choose(i)) {
                cx.shortcut(s, a);
            }
        }
        if let Some((icon, label, go)) = self.action.take() {
            cx.children.push(El::new(TabAction { icon, label, go }));
        }
    }

    fn layout(&mut self, st: &mut TabState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        st.compact = cx.window_size().w < 640.0;
        let full = if st.compact { TAB_HEIGHT.0 } else { TAB_HEIGHT.1 };
        let folded = cx.core.fold.enabled && cx.core.fold.folded;
        let fold = cx.animate(&mut st.fold, folded as u8 as f32, Spring::SMOOTH).clamp(0.0, 1.0);
        cx.core.fold.amount = fold;
        let h = between(full, TAB_FOLDED, fold);
        let font = TabBox::<S>::font(cx.env(), st.compact);
        let n = self.tabs.len();
        let extra = if cx.child_count() > n { h + TAB_GAP } else { 0.0 };
        let room = if cx.child_count() > n { full + TAB_GAP } else { 0.0 };
        let mut widths = Vec::with_capacity(n);
        for t in &self.tabs {
            let w = cx.text(&t.label, &font, TextOptions::default()).size().w.ceil();
            let badge = t.badge(cx.env(), &cx.text_system()).map_or(0.0, |(_, s)| s.w);
            widths.push(if st.compact {
                // A wide badge at the corner of the icon stays within the round end of its tab.
                (w + 22.0).max(badge * 2.0 + 34.0).clamp(66.0, 96.0)
            } else {
                16.0 + 6.0 + w + if badge > 0.0 { 6.0 + badge } else { 0.0 } + 30.0
            });
        }
        let total: f32 = widths.iter().sum();
        let room = (c.max.w - room - TAB_PAD * 2.0).max(0.0);
        let k = if total > room { room / total } else { 1.0 };
        let mut x = TAB_PAD;
        st.tiles.clear();
        st.widths.clear();
        for (i, w) in widths.into_iter().enumerate() {
            st.widths.push(w * k);
            // All but the current tab give up their room.
            let left = if self.selected.unwrap_or(0) == i { TAB_FOLDED - TAB_PAD * 2.0 } else { 0.0 };
            let r = rect(x, TAB_PAD, between(w * k, left, fold), h - TAB_PAD * 2.0);
            cx.layout_child(i, Constraints::tight(r.size()));
            cx.place_child(i, r.origin());
            st.tiles.push(r);
            x = r.right();
        }
        st.body = rect(0.0, 0.0, x + TAB_PAD, h);
        if extra > 0.0 {
            cx.layout_child(n, Constraints::tight(Size::square(h)));
            cx.place_child(n, pt(st.body.w + TAB_GAP, 0.0));
        }
        c.clamp(size(st.body.w + extra, h))
    }

    fn paint(&mut self, st: &mut TabState, cx: &mut PaintCx<S>) {
        let o = cx.bounds().origin();
        let env = cx.env().clone();
        let colors = &env.theme.colors;
        let mut shapes = vec![GlassShape { rect: st.body.translate(o), radii: Corners::CAPSULE }];
        if cx.child_count() > self.tabs.len() {
            shapes.push(GlassShape { rect: cx.child_bounds(self.tabs.len()), radii: Corners::CAPSULE });
        }
        cx.scene.push_opacity(if env.disabled { 0.5 } else { 1.0 });
        // Touching the bar makes both pieces flow together.
        let action = cx.children.get(self.tabs.len()).map(|c| c.node.id);
        let held = st.drag.is_some() || (action.is_some() && cx.core.capture == action);
        let merge = cx.animate(&mut st.merge, if held { 24.0 } else { 14.0 }, Spring::SNAPPY);
        // It is also lifted on its way to another tab, until it is nearly there.
        let away = |t: &Rect| st.blob.target().is_some() && (st.blob.value().x - t.x).abs() > t.w * 0.1;
        let folds = st.fold.value() > 0.0;
        let lifted = st.drag.is_some() || !folds && self.selected.and_then(|i| st.tiles.get(i)).is_some_and(away);
        let lift = cx.animate(&mut st.lift, lifted as u8 as f32, Spring::SNAPPY).max(0.0);
        if let Some(x) = st.drag {
            st.light = x.clamp(0.0, st.body.w);
        }
        bar_glass(cx, shapes, merge.max(0.0), (o + pt(st.light, st.body.h / 2.0), lift.clamp(0.0, 1.0) * 0.16));
        let target = match (st.drag, self.selected) {
            (Some(x), _) => st.tile_at(x).map(|i| {
                let t = st.tiles[i];
                rect((x - t.w / 2.0).clamp(TAB_PAD, (st.body.w - TAB_PAD - t.w).max(TAB_PAD)), t.y, t.w, t.h)
            }),
            (None, Some(i)) => st.tiles.get(i).copied(),
            (None, None) => None,
        };
        let fold = st.fold.value().clamp(0.0, 1.0);
        if cx.core.focus_visible && cx.children.iter().any(|c| cx.core.focus == Some(c.node.id)) {
            cx.core.fold_tabs(false);
        }
        let mut blob = None;
        if let Some(t) = target {
            if fold > 0.0 {
                // Folding moves the tab, and the selection with it.
                st.blob.snap(t);
            }
            // It catches up with a finger before it sticks to it.
            let far = (st.blob.value().x - t.x).abs() > t.w * 0.4;
            let spring = match st.drag {
                Some(_) if !far => Spring::INTERACTIVE,
                _ => Spring::SMOOTH,
            };
            let r = cx.animate(&mut st.blob, t, spring);
            // Fast movement stretches it like a drop.
            let speed = cx.animate(&mut st.speed, st.blob.velocity().x.abs() / 100.0, INERTIA) * 100.0;
            let stretch = (speed / 5000.0).clamp(0.0, 0.22);
            blob = Some(r.scale_centered(1.0 + stretch, 1.0 - stretch * 0.6).translate(o));
        }

        if let Some(x) = st.hover.filter(|_| st.drag.is_none() && cx.is_hovered())
            && let Some(i) = st.tile_at(x).filter(|i| Some(*i) != self.selected)
        {
            cx.scene.fill(st.tiles[i].translate(o), Corners::CAPSULE, colors.label.alpha(0.045));
        }
        if let Some(b) = blob {
            cx.scene.fill(b, Corners::CAPSULE, colors.secondary_fill.fade((1.0 - lift).max(0.0) * (1.0 - fold)));
        }
        let clear = !env.on_glass;
        let lens = blob.map(|b| if clear { b.expand_xy(7.0 * lift, 6.0 * lift) } else { b });
        let lift = lift.min(1.0);
        let font = TabBox::<S>::font(&env, st.compact);
        let tab = |cx: &mut PaintCx<S>, i: usize, color: Color, shown: f32| {
            if shown <= 0.0 {
                return;
            }
            let current = self.selected.unwrap_or(0) == i;
            cx.scene.push_opacity(shown * if current { 1.0 } else { 1.0 - fold * 2.5 });
            paint_tab(cx, &self.tabs[i], st.tiles[i].translate(o), st.widths[i], &font, st.compact, fold, color);
            cx.scene.pop_opacity();
        };
        let label = if env.on_glass { env.label() } else { env.label_on(colors.raised) };
        // Readable on the tile, which is darker than the bar in light mode and lighter in dark
        // mode. Dark glass is a little lighter than any background.
        let bar = if env.theme.is_dark() { colors.raised.lighten(0.05) } else { colors.background };
        let seen = cx.scene.mean_color(blob.unwrap_or(cx.bounds()), bar);
        let least = env.theme.text_contrast();
        let harder = seen.contrast(colors.label) < bar.contrast(colors.label);
        // A little more than enough, as it is not equally bright everywhere.
        let (bar, least) = if harder { (seen, least * 1.1) } else { (bar, least) };
        let chosen = match env.on_own_tint() {
            // The glass has the colour of the tint already.
            Some(_) => label,
            None => env.tint.legible_on(colors.secondary_fill.over(bar), least),
        };
        // Tabs lie beneath the lens, which bends them at its rim, and once more on it, where
        // they are sharp and have the colour of the selection.
        let lit = |i: usize| {
            let r = st.tiles[i].translate(o);
            lens.map_or(0.0, |b| b.intersect(&r).w.max(0.0) / r.w.max(1.0))
        };
        for i in 0..self.tabs.len() {
            // Twice in the same place would look bold, unless there is glass in between.
            let inside = (lit(i) * 2.0 - 1.0).max(0.0);
            tab(cx, i, label.mix(chosen, inside), 1.0 - inside * (1.0 - lift * 4.0).max(0.0));
        }
        if let Some(b) = lens {
            let scale = if clear { 1.0 + (LENS - 1.0) * lift } else { 1.0 };
            if clear && lift > 0.01 {
                // At its rim the glass also shows what lies right beneath, in the same colour.
                cx.scene.push_clip(b, b.h.min(b.w) / 2.0);
                for i in (0..self.tabs.len()).filter(|i| lit(*i) > 0.0) {
                    tab(cx, i, env.tint_ink(), lift);
                }
                cx.scene.pop_clip();
                let (dark, solid) = (env.theme.is_dark(), env.theme.reduce_transparency);
                let style = GlassStyle {
                    blur: 0.0,
                    thickness: 12.0,
                    bezel: 9.0,
                    tint: if solid { colors.surface.alpha(0.9) } else { Color::white(if dark { 0.06 } else { 0.18 }) },
                    shadow: Color::black(if dark { 0.35 } else { 0.18 }),
                    ..env.theme.glass_clear
                };
                cx.scene.glass(Glass::new(b, Corners::CAPSULE, style).magnify(scale).opacity(lift));
            }
            let flat = b.expand(-4.0 * lift);
            cx.scene.push_clip(flat, flat.h.min(flat.w) / 2.0);
            cx.scene.push_transform(scale, b.center(), Point::ZERO);
            for i in (0..self.tabs.len()).filter(|i| lit(*i) > 0.0) {
                tab(cx, i, chosen, 1.0);
            }
            cx.scene.pop_transform();
            cx.scene.pop_clip();
        }
        cx.paint_children();
        cx.scene.pop_opacity();
    }

    fn event(&mut self, st: &mut TabState, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            return;
        }
        let o = cx.bounds().origin();
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.stop();
                st.opening = cx.core.fold.enabled && cx.core.fold.folded && st.body.contains(p.pos - o);
                if st.opening {
                    cx.lock_pointer();
                } else if self.select.is_some() && st.body.contains(p.pos - o) {
                    st.drag = Some(p.pos.x - o.x);
                    // Sliding along the bar must not scroll what is beneath.
                    cx.lock_pointer();
                    cx.request_frame();
                }
            }
            Event::PointerMove(p) => {
                st.hover = st.body.contains(p.pos - o).then_some(p.pos.x - o.x);
                if st.drag.is_some() {
                    st.drag = Some(p.pos.x - o.x);
                }
                cx.request_frame();
            }
            Event::PointerUp(p) => {
                if std::mem::take(&mut st.opening) && cx.bounds().expand(20.0).contains(p.pos) {
                    cx.core.fold_tabs(false);
                }
                if let Some(i) = st.drag.take().and_then(|x| st.tile_at(x))
                    && cx.bounds().expand(40.0).contains(p.pos)
                    && let Some(a) = self.choose(i)
                {
                    cx.emit(&a);
                }
                cx.request_frame();
            }
            Event::PointerCancel => {
                (st.drag, st.opening) = (None, false);
                cx.request_frame();
            }
            Event::PointerLeave => st.hover = None,
            Event::KeyDown(k) => {
                let (n, at) = (self.tabs.len(), self.selected.unwrap_or(0));
                let to = match () {
                    _ if n == 0 => return,
                    _ if k.is(NamedKey::ArrowLeft) => (at + n - 1) % n,
                    _ if k.is(NamedKey::ArrowRight) => (at + 1) % n,
                    _ if k.is(NamedKey::Home) => 0,
                    _ if k.is(NamedKey::End) => n - 1,
                    _ => return,
                };
                cx.stop();
                if let Some(a) = self.choose(to) {
                    cx.emit(&a);
                }
                let key = TabBox::<S>::key(cx.id(), to);
                cx.cx().focus(key);
            }
            _ => {}
        }
    }
    fn access(&self, _: &TabState, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::TabList, ""))
    }
    fn adapts(&self) -> bool {
        true
    }
    fn hit_test(&self) -> bool {
        true
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_tab<S: 'static>(
    cx: &mut PaintCx<S>,
    t: &TabFace,
    r: Rect,
    width: f32,
    font: &TextStyle,
    compact: bool,
    fold: f32,
    color: Color,
) {
    let icon = if compact { 21.0 } else { 16.0 };
    let gap = if compact { 3.0 } else { 6.0 };
    let badge = t.badge(cx.env(), &cx.text_system());
    // Beside the label it has room of its own, and all three stand in the middle.
    let after = badge.as_ref().filter(|_| !compact).map_or(0.0, |(_, s)| s.w + gap);
    let room = width - if compact { 6.0 } else { icon + gap + after + 12.0 };
    let label = (room > 12.0).then(|| cx.text(&t.label, font, TextOptions::single_line(room)));
    let text = label.as_ref().map_or(Size::ZERO, |l| l.size());
    let c = r.center();
    let (icon_at, text_at) = if compact {
        // Without its label, the icon moves to the middle.
        let y = c.y - (icon + (gap + text.h) * (1.0 - fold)) / 2.0;
        (pt(c.x, y + icon / 2.0), pt(c.x - text.w / 2.0, y + icon + gap))
    } else {
        let x = c.x - (icon + gap + text.w + after) / 2.0;
        (pt(x + icon / 2.0, c.y), pt(x + icon + gap, c.y - text.h / 2.0))
    };
    let icon_box = Rect::from_center_size(icon_at, Size::square(icon));
    cx.scene.icon(t.icon, icon_box, 2.1, color);
    if let Some(l) = &label {
        cx.scene.text(l, text_at, color.fade((1.0 - fold * 2.5).max(0.0)));
    }
    if let Some((l, s)) = badge {
        let (red, ink) = cx.theme().fill_color(cx.theme().colors.red);
        let pill = match &label {
            Some(_) if !compact => rect(text_at.x + text.w + gap, c.y - s.h / 2.0, s.w, s.h),
            // At the corner of the icon. Wide ones grow away from it.
            _ => rect(icon_box.right() + 1.0 - s.h / 3.0, icon_box.y + 3.0 - s.h / 2.0, s.w, s.h),
        };
        cx.scene.fill(pill, Corners::CAPSULE, red);
        cx.scene.text(&l, pill.center() - pt(l.size().w / 2.0, l.size().h / 2.0), ink);
    }
}

/// The tab that screen readers and keyboard focus see. The bar draws all of them.
struct TabItem<S: 'static> {
    label: String,
    selected: bool,
    active: bool,
    choose: Option<Action<S>>,
}
impl<S: 'static> Widget<S> for TabItem<S> {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        // Between the tile and the edge of the bar, clear of the badge.
        let r = cx.bounds().expand(-1.0);
        cx.focus_ring(r, r.h / 2.0);
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if let (Event::Activate, Some(a), false) = (e, &self.choose, cx.is_disabled()) {
            cx.emit(a);
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Tab, self.label.clone());
        n.set_selected(self.selected);
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn focusable(&self) -> bool {
        self.active
    }
}

/// The round button that shares the bar's glass.
struct TabAction<S: 'static> {
    icon: Icon,
    label: String,
    go: Action<S>,
}
impl<S: 'static> Widget<S> for TabAction<S> {
    type State = PressState;
    fn layout(&mut self, _: &mut PressState, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let (r, color) = (cx.bounds(), cx.env().label());
        cx.scene.fill(r.expand(-TAB_PAD), Corners::CAPSULE, color.alpha(hover * 0.045 + press * 0.07));
        let side = if r.h > TAB_HEIGHT.1 { 22.0 } else { 17.0 };
        cx.scene.push_transform(1.0 + cx.swell(press) * 0.12, r.center(), Point::ZERO);
        cx.scene.icon(self.icon, Rect::from_center_size(r.center(), Size::square(side)), 2.2, color);
        cx.scene.pop_transform();
        cx.focus_ring(r.expand(-3.0), r.h / 2.0);
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if st.event(cx, e) {
            cx.emit(&self.go);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Button, self.label.clone());
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// The parts of an app behind a [`tab_bar`]. Create one with [`tab_view`].
#[must_use]
pub struct TabView<S: 'static, T> {
    bar: TabBar<S, T>,
    content: El<S>,
    window_bar: bool,
    folds: bool,
}

/// Shows `content`, the view for the selected tab, with a [`tab_bar`] floating above it:
/// at the bottom of compact windows, where thumbs are, and at the top of others.
///
/// Every tab keeps its scroll offsets and other local state while another one is shown.
/// Content reaches beneath the bar; see [`safe_area`].
///
/// ```
/// # use liquid_rust::*;
/// # struct App { part: Part }
/// # #[derive(Clone, PartialEq)]
/// # enum Part { Home, Saved }
/// # fn home(_: &App) -> El<App> { spacer() }
/// # fn saved(_: &App) -> El<App> { spacer() }
/// # fn view(app: &App) -> impl View<App> {
/// # let tabs = [tab(Part::Home, icons::HOUSE, "Home"), tab(Part::Saved, icons::HEART, "Saved")];
/// tab_view(tabs, bind!(app.part), match app.part {
///     Part::Home => home(app),
///     Part::Saved => saved(app),
/// })
/// # }
/// ```
pub fn tab_view<S: 'static, T: Clone + PartialEq + 'static>(
    tabs: impl IntoIterator<Item = Tab<T>>,
    selection: impl Into<Binding<S, T>>,
    content: impl View<S>,
) -> TabView<S, T> {
    TabView { bar: tab_bar(tabs, selection), content: content.el(), window_bar: false, folds: false }
}
impl<S: 'static, T: Clone + PartialEq + 'static> TabView<S, T> {
    /// Runs after the user chose something else, in addition to what a binding does.
    pub fn on_change(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        self.bar = self.bar.on_change(f);
        self
    }
    /// Adds a round button next to the tabs, typically for search.
    pub fn action(mut self, icon: Icon, label: impl Into<String>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.bar = self.bar.action(icon, label, f);
        self
    }
    /// Lets the row of a bar at the top move the window and hold its buttons, for windows
    /// with an [integrated title bar](crate::App::integrated_title_bar). In compact
    /// windows, where the tabs are at the bottom, that remains the task of the page's
    /// [`toolbar`](Toolbar::window_bar).
    pub fn window_bar(mut self) -> Self {
        self.window_bar = true;
        self
    }
    /// In compact windows, folds the bar into a circle with the current tab while content
    /// scrolls down beneath it, which leaves more room to read. Scrolling up or tapping the
    /// circle opens it again.
    pub fn folds_on_scroll(mut self) -> Self {
        self.folds = true;
        self
    }
}
impl<S: 'static, T: Clone + PartialEq + 'static> View<S> for TabView<S, T> {
    fn el(self) -> El<S> {
        let selected = self.bar.selected();
        let tabs = self.bar.tabs.iter().map(|t| t.value.clone()).collect();
        let pages = TabPages { first_read: 0, tabs, selected, window_bar: self.window_bar, folds: self.folds };
        let mut e = El::with_children(pages, vec![self.content, self.bar.el()]);
        e.keep = Keep::Children;
        e
    }
}

struct TabPages<T> {
    first_read: usize,
    tabs: Vec<T>,
    selected: Option<usize>,
    window_bar: bool,
    folds: bool,
}
struct TabPagesState<S: 'static, T> {
    /// The tabs that there are, and a number for each. Tabs can move, come and go.
    known: Vec<(T, u64)>,
    next: u64,
    shown: Option<u64>,
    /// Pages of other tabs as they were left. They cost nothing while hidden.
    hidden: HashMap<u64, El<S>>,
}
impl<S: 'static, T> Default for TabPagesState<S, T> {
    fn default() -> Self {
        // The number 0 is for the page of no tab at all.
        TabPagesState { known: Vec::new(), next: 1, shown: None, hidden: HashMap::new() }
    }
}
impl<S: 'static, T: Clone + PartialEq> TabPagesState<S, T> {
    /// Numbers the tabs that are new and forgets those that are gone.
    fn learn(&mut self, tabs: &[T]) {
        self.known.retain(|(t, _)| tabs.contains(t));
        for t in tabs {
            if self.known.iter().all(|k| k.0 != *t) {
                self.known.push((t.clone(), self.next));
                self.next += 1;
            }
        }
        self.hidden.retain(|key, _| *key == 0 || self.known.iter().any(|k| k.1 == *key));
    }
    fn key(&self, tab: Option<&T>) -> u64 {
        self.known.iter().find(|k| Some(&k.0) == tab).map_or(0, |k| k.1)
    }
}
/// Distance of the bar from the edge of the window.
const TAB_MARGIN: f32 = 12.0;

impl<S: 'static, T: Clone + PartialEq + 'static> Widget<S> for TabPages<T> {
    type State = TabPagesState<S, T>;
    fn build(&mut self, st: &mut TabPagesState<S, T>, cx: &mut BuildCx<S>) {
        let old = cx.take_previous();
        st.learn(&self.tabs);
        let key = st.key(self.selected.map(|i| &self.tabs[i]));
        if let Some(left) = st.shown.replace(key).filter(|k| *k != key) {
            cx.core.fold_tabs(false);
            let stays = left == 0 || st.known.iter().any(|k| k.1 == left);
            if let Some(mut e) = old.into_iter().find(|e| stays && e.key == Some(left)) {
                e.restore_states(&mut cx.shared.states);
                st.hidden.insert(left, e);
            }
            if let Some(mut e) = st.hidden.remove(&key) {
                e.collect_states(&mut cx.shared.states);
            }
        }
        let compact = cx.window_size().w < 640.0;
        let env = EnvMod(Rc::new(move |e: &mut Env| {
            if compact {
                e.safe_area.bottom += TAB_HEIGHT.0 + TAB_MARGIN;
            } else {
                e.safe_area.top += TAB_HEIGHT.1 + TAB_MARGIN;
            }
        }));
        if compact {
            cx.core.tabs = cx.env().safe_area.bottom + TAB_HEIGHT.0 + TAB_MARGIN;
            cx.core.fold.enabled = self.folds;
        }
        let mut page = El::with_children(env, vec![cx.children.remove(0)]);
        page.key = Some(key);
        cx.children.insert(0, page);
        self.window_bar &= !compact && cx.env().safe_area.top == 0.0;
        if self.window_bar {
            cx.children.insert(1, toolbar("").window_bar().el());
        }
        self.first_read = if compact { 0 } else { cx.children.len() - 1 };
    }
    fn first_read(&self) -> usize {
        self.first_read
    }
    fn pane(&self, _: usize) -> bool {
        true
    }
    fn layout(&mut self, _: &mut TabPagesState<S, T>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = c.biggest_or(size(480.0, 480.0));
        cx.layout_child(0, Constraints::tight(own));
        cx.place_child(0, Point::ZERO);
        let area = cx.env().safe_area;
        let free = own.w - area.horizontal();
        let tabs = cx.child_count() - 1;
        let bar = cx.layout_child(tabs, Constraints::up_to(size((free - TAB_MARGIN * 2.0).max(0.0), own.h)));
        let compact = cx.window_size().w < 640.0;
        let y = if compact {
            own.h - area.bottom - TAB_MARGIN - bar.h
        } else if self.window_bar {
            cx.layout_child(1, Constraints::new(size(own.w - area.left, 0.0), size(own.w - area.left, own.h)));
            cx.place_child(1, pt(area.left, 0.0));
            ((BAR_HEIGHT - bar.h) / 2.0).round()
        } else {
            area.top + TAB_MARGIN
        };
        // Folded, it makes way to where lines begin.
        let x = between((free - bar.w) / 2.0, TAB_MARGIN + 8.0, if compact { cx.core.fold.amount } else { 0.0 });
        let k = cx.scale_factor();
        cx.place_child(tabs, pt(area.left + (x * k).round() / k, y));
        own
    }
}
