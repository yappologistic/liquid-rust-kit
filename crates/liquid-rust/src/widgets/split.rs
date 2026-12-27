//! A window split into a floating sidebar, content and an optional inspector.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::view::wrap;
use crate::widgets::badge::also;
use crate::widgets::drag::{Target, drop_zone};
use crate::widgets::modifiers::{Cover, EnvMod};
use crate::widgets::navigation::{BAR_HEIGHT, EDGE, Swipe, SwipeStep};
use crate::widgets::window::{controls_lead, sidebar_strip};
use crate::words::tr;
use crate::{
    AccessCx, Action, Align, Animated, BadgeContent, Binding, BuildCx, Color, Constraints, Corners, Cursor, Cx, Decor,
    El, Event, EventCx, GlassKind, Icon, Id, LayoutCx, NamedKey, PaintCx, Point, PointerButton, PressState, Rect,
    Shortcut, Size, Spring, TextOptions, View, Widget, column, key_of, pt, rect, scroll, size,
};

/// Space between a panel and the edges of the window.
const INSET: f32 = 8.0;
const RADIUS: f32 = 18.0;
/// The content never becomes narrower than this for the sake of a panel.
const MIN_CONTENT: f32 = 240.0;
/// Below this width, a panel next to the content would leave too little of it. The same
/// as [`ViewCx::is_compact`](crate::ViewCx::is_compact).
const COMPACT: f32 = 640.0;

/// A sidebar next to content. Create one with [`split_view`].
#[must_use]
pub struct SplitView<S: 'static> {
    sidebar: Panel<S>,
    inspector: Option<Panel<S>>,
    content: El<S>,
    behind: Option<El<S>>,
    full_bleed: bool,
    window_bar: bool,
}
struct Panel<S: 'static> {
    content: El<S>,
    shown: Binding<S, bool>,
    width: Binding<S, f32>,
    limits: (f32, f32),
}
impl<S: 'static> Panel<S> {
    fn new(content: impl View<S>, width: f32) -> Self {
        Panel { content: content.el(), shown: true.into(), width: width.into(), limits: (180.0, 400.0) }
    }
    fn limit(&mut self, min: f32, max: f32) {
        let min = min.max(80.0);
        self.limits = (min, max.max(min));
    }
}

/// Shows `sidebar` on a floating glass panel next to `content`. The user can resize the
/// panel by dragging its edge, and hide it by dragging it almost shut.
///
/// Where there is no room for both, the sidebar is a drawer that slides over the content.
/// It also opens with a swipe from the edge of a touch screen. When a window becomes too
/// narrow the sidebar hides, setting the value given to [`shown`](SplitView::shown), and
/// returns when there is room again.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { section: u32, show_sidebar: bool, show_details: bool }
/// # fn page(_: &App) -> El<App> { spacer() }
/// # fn details(_: &App) -> El<App> { spacer() }
/// # fn view(app: &App) -> impl View<App> {
/// # let sections = [sidebar_section("", [sidebar_item(0, "Inbox")])];
/// split_view(sidebar(sections, bind!(app.section)), page(app))
///     .shown(bind!(app.show_sidebar))
///     .inspector(details(app), bind!(app.show_details))
/// # }
/// ```
pub fn split_view<S: 'static>(sidebar: impl View<S>, content: impl View<S>) -> SplitView<S> {
    SplitView {
        sidebar: Panel::new(sidebar, 240.0),
        inspector: None,
        content: content.el(),
        behind: None,
        full_bleed: false,
        window_bar: false,
    }
}
impl<S: 'static> SplitView<S> {
    /// Whether the sidebar is visible. Changes are animated.
    pub fn shown(mut self, b: impl Into<Binding<S, bool>>) -> Self {
        self.sidebar.shown = b.into();
        self
    }
    /// The sidebar's width: a fixed value to start with, or a binding if the app wants to
    /// remember what the user chose.
    pub fn width(mut self, w: impl Into<Binding<S, f32>>) -> Self {
        self.sidebar.width = w.into();
        self
    }
    /// How narrow and wide the user can make the sidebar.
    pub fn limits(mut self, min: f32, max: f32) -> Self {
        self.sidebar.limit(min, max);
        self
    }
    /// Adds a panel at the trailing end, for details about what is selected.
    pub fn inspector(mut self, v: impl View<S>, shown: impl Into<Binding<S, bool>>) -> Self {
        self.inspector = Some(Panel { shown: shown.into(), ..Panel::new(v, 260.0) });
        self
    }
    /// Like [`width`](SplitView::width), for the inspector.
    pub fn inspector_width(mut self, w: impl Into<Binding<S, f32>>) -> Self {
        if let Some(i) = &mut self.inspector {
            i.width = w.into();
        }
        self
    }
    /// A view that fills the whole area and shows through the panels, such as a picture
    /// or a gradient.
    pub fn behind(mut self, v: impl View<S>) -> Self {
        self.behind = Some(v.el());
        self
    }
    /// Lets the content reach beneath the panels, which then show it through their glass.
    ///
    /// Pages made with [`scroll_page`](crate::scroll_page), [`list_page`](crate::list_page)
    /// or [`fixed_page`](crate::fixed_page), also inside navigation stacks and tab views,
    /// keep their text and controls clear of the panels. Do the same for other views with
    /// [`safe_area`](crate::safe_area()).
    pub fn full_bleed(mut self) -> Self {
        self.full_bleed = true;
        self
    }
    /// Leaves room for the window buttons, in windows with an [integrated title
    /// bar](crate::App::integrated_title_bar): above the sidebar's content on macOS, and
    /// above the inspector elsewhere, where a [`Toolbar::window_bar`](crate::Toolbar::window_bar)
    /// in [`full_bleed`](SplitView::full_bleed) content reaches across it. In a
    /// right-to-left interface it is the other way round.
    pub fn window_bar(mut self) -> Self {
        self.window_bar = true;
        self
    }
}
impl<S: 'static> View<S> for SplitView<S> {
    fn el(self) -> El<S> {
        // The sidebar comes last, so that it lies above everything else.
        let panels = [self.inspector, Some(self.sidebar)];
        let SplitView { content, behind, full_bleed, window_bar, .. } = self;
        El::new(SplitBox {
            panels,
            content: Some(content),
            behind,
            full_bleed,
            window_bar,
            bar_above: false,
            sidebar_at: 0,
        })
    }
}

/// The part of a panel that it shares with its handle and the areas for swiping.
#[derive(Default)]
struct PanelState {
    /// 0 is hidden, 1 is in place.
    shown: Animated<f32>,
    /// Opacity, which changes in place of `shown` if motion is reduced.
    fade: Animated<f32>,
    /// It makes room for the content instead of closing like a drawer.
    yields: bool,
    /// Where `shown` was when a finger caught it.
    caught: f32,
    /// A finger controls `shown`.
    dragged: bool,
    /// What the user chose, if the app does not keep the width itself.
    width: Option<f32>,
    /// The width in use.
    actual: f32,
    limits: (f32, f32),
    /// Slides over the content instead of standing next to it. `None` before the first layout.
    drawer: Option<bool>,
    /// The panel was closed for lack of room and comes back when there is some.
    parked: bool,
    /// Treats the panel as hidden until the app's state says so as well.
    hold: bool,
    open: bool,
}
type Shared = Rc<RefCell<PanelState>>;

struct SplitBox<S: 'static> {
    panels: [Option<Panel<S>>; 2],
    content: Option<El<S>>,
    behind: Option<El<S>>,
    full_bleed: bool,
    window_bar: bool,
    /// Whether the inspector stays below a toolbar.
    bar_above: bool,
    /// The index of the first part of the sidebar.
    sidebar_at: usize,
}
#[derive(Default)]
struct SplitState {
    panels: [Shared; 2],
    /// Whether an open drawer keeps input from the content.
    covered: Rc<Cell<bool>>,
    /// What the content was told about the panels at both sides that lie above it.
    insets: (f32, f32),
    /// Fingers that push out a drawer.
    swipe: Swipe,
}
impl SplitState {
    /// Space the panels take up at both sides once nothing moves any more.
    fn resting_insets(&self) -> (f32, f32) {
        let of = |i: usize| {
            let s = self.panels[i].borrow();
            if s.open && s.drawer == Some(false) { s.actual + INSET } else { 0.0 }
        };
        (of(1), of(0))
    }
}

const SIDES: [Side; 2] = [Side::Trailing, Side::Leading];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Leading,
    Trailing,
}
impl Side {
    /// Turns movement to the right into movement that opens the panel.
    fn sign(self) -> f32 {
        if self == Side::Leading { 1.0 } else { -1.0 }
    }
    fn name(self) -> &'static str {
        if self == Side::Leading { "sidebar" } else { "inspector" }
    }
}
/// Children: what is behind, the content, then these for each panel.
const PER_PANEL: usize = 4;
const SCRIM: usize = 0;
const PANEL: usize = 1;
const HANDLE: usize = 2;
const STRIP: usize = 3;

impl<S: 'static> Widget<S> for SplitBox<S> {
    type State = SplitState;

    fn build(&mut self, st: &mut SplitState, cx: &mut BuildCx<S>) {
        let mut parts = Vec::new();
        let lead = controls_lead(cx.env());
        self.bar_above = self.window_bar && self.full_bleed && !lead;
        for ((panel, shared), side) in self.panels.iter_mut().zip(&st.panels).zip(SIDES) {
            // After what is behind everything, the content and the parts so far.
            self.sidebar_at = 2 + parts.len();
            let Some(p) = panel else {
                shared.take();
                continue;
            };
            let mut content = std::mem::replace(&mut p.content, ().el());
            if self.window_bar && lead && side == Side::Leading {
                let parts = (sidebar_strip(), content.flex(1.0));
                content = column(parts).gap(0.0).items(Align::Stretch).el();
            }
            let mut s = shared.borrow_mut();
            s.hold &= p.shown.value;
            let open = p.shown.value && !s.hold;
            let drawer = s.drawer == Some(true);
            let key = key_of((cx.node.id, side.name()));
            if open && !s.open && drawer && cx.core.focus_visible {
                cx.core.focus_key = Some(key);
            }
            s.open = open;
            if let Some(set) = p.shown.set.clone().filter(|_| open && drawer) {
                let close: Action<S> = Rc::new(move |s, cx| set(s, false, cx));
                cx.shortcut(Shortcut { key: crate::Key::Named(NamedKey::Escape), mods: Default::default() }, close);
            }
            let grip = |scrim| {
                let used = drawer && open == scrim && p.shown.set.is_some();
                El::new(Grip { shared: shared.clone(), side, scrim, used, shown: p.shown.clone() })
            };
            let mut decor = Decor::new(RADIUS).glass(GlassKind::Panel).clip();
            decor.resting = !drawer;
            let glass = content.decor(decor);
            let mut body = El::with_children(Cover(Rc::new(Cell::new(!open))), vec![glass]);
            body.key = Some(key);
            let handle = El::new(Handle {
                shared: shared.clone(),
                side,
                used: open && !drawer,
                shown: p.shown.clone(),
                width: p.width.clone(),
            });
            parts.extend([grip(true), body, handle, grip(false)]);
        }
        let is_open_drawer = |s: &Shared| s.borrow().open && s.borrow().drawer == Some(true);
        if st.swipe.is_active() && !st.panels.iter().any(is_open_drawer) {
            // The app was quicker, so there is nothing left to push out.
            st.swipe = Swipe::default();
            st.panels.iter().for_each(|s| s.borrow_mut().dragged = false);
        }
        if self.full_bleed {
            st.insets = st.resting_insets();
        }
        let (left, right) = st.insets;
        let content = self.content.take().unwrap_or_else(|| ().el());
        let content = wrap(
            content,
            EnvMod(Rc::new(move |e| {
                e.safe_area.left += left;
                e.safe_area.right += right;
            })),
        );
        cx.children.push(self.behind.take().el());
        cx.children.push(El::with_children(Cover(st.covered.clone()), vec![content]));
        cx.children.extend(parts);
    }

    fn first_read(&self) -> usize {
        self.sidebar_at
    }
    fn pane(&self, i: usize) -> bool {
        i == 1 || i >= 2 && (i - 2) % PER_PANEL == PANEL
    }
    fn layout(&mut self, st: &mut SplitState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = c.biggest_or(size(960.0, 640.0));
        let sidebar_min = self.panels[1].as_ref().map_or(0.0, |p| p.limits.0);
        // Widths first: panels must leave room for the content and for each other.
        let mut taken = 0.0;
        for (i, (panel, shared)) in self.panels.iter().zip(&st.panels).enumerate().rev() {
            let Some(p) = panel else { continue };
            let mut s = shared.borrow_mut();
            // The sidebar matters more, so the inspector is the first to give way.
            let needed = if SIDES[i] == Side::Leading { COMPACT } else { COMPACT + sidebar_min };
            let drawer = own.w < needed;
            if s.drawer.replace(drawer) != Some(drawer) {
                adapt(p, &mut s, drawer, cx);
            }
            let target = if s.open { 1.0 } else { 0.0 };
            if !s.dragged {
                cx.animate(&mut s.shown, target, Spring::PAGE);
            }
            s.yields &= !s.shown.is_settled() && !s.open;
            let wish = if p.width.set.is_some() { p.width.value } else { s.width.unwrap_or(p.width.value) };
            let wish = if wish.is_finite() { wish } else { p.limits.0 };
            let room = if drawer { own.w - 56.0 } else { own.w - taken - MIN_CONTENT - INSET };
            s.limits = (p.limits.0, p.limits.1.min(room).max(p.limits.0.min(own.w - INSET * 2.0)));
            s.actual = wish.clamp(s.limits.0.min(s.limits.1), s.limits.1).max(0.0);
            if !drawer && s.open {
                taken += s.actual + INSET;
            }
        }

        // Content that knows about the panels is moved only while they are moving.
        let (mut left, mut right) = (-st.insets.0, -st.insets.1);
        let mut covered = false;
        let mut at = 2;
        for ((panel, shared), side) in self.panels.iter().zip(&st.panels).zip(SIDES) {
            if panel.is_none() {
                continue;
            }
            let s = shared.borrow();
            let (t, drawer, w) = (s.shown.value(), s.drawer == Some(true), s.actual);
            let visible = if cx.env().theme.reduce_motion && s.fade.value() > 0.0 { 1.0 } else { t };
            let leading = side == Side::Leading;
            // Hidden panels wait outside, far enough for their shadow.
            let x = INSET - cx.core.to_pixels((1.0 - visible) * (w + 60.0));
            let x = if leading { x } else { own.w - x - w };
            let top = if self.bar_above && !leading && !drawer { BAR_HEIGHT } else { INSET };
            let body = rect(x, top, w, (own.h - top - INSET).max(0.0));
            let edge = if leading { body.right() } else { body.x };
            let handle = if s.open && !drawer { rect(edge - 4.0, body.y, 8.0, body.h) } else { Rect::ZERO };
            let strip = rect(if leading { 0.0 } else { own.w - EDGE }, 0.0, EDGE, own.h);
            let scrim = if drawer { Rect::from_origin_size(Point::ZERO, own) } else { Rect::ZERO };
            for (i, r) in [(SCRIM, scrim), (PANEL, body), (HANDLE, handle), (STRIP, strip)] {
                cx.layout_child(at + i, Constraints::tight(r.size()));
                cx.place_child(at + i, r.origin());
            }
            at += PER_PANEL;
            covered |= drawer && s.open;
            if !drawer || s.yields {
                *(if leading { &mut left } else { &mut right }) += cx.core.to_pixels((w + INSET) * t);
            }
        }
        st.covered.set(covered);
        cx.layout_child(0, Constraints::tight(own));
        cx.place_child(0, Point::ZERO);
        cx.layout_child(1, Constraints::tight(size((own.w - left - right).max(0.0), own.h)));
        cx.place_child(1, pt(left, 0.0));
        if self.full_bleed && st.insets != st.resting_insets() {
            cx.request_rebuild();
        }
        own
    }

    fn paint(&mut self, st: &mut SplitState, cx: &mut PaintCx<S>) {
        cx.scene.push_clip(cx.bounds(), 0.0);
        cx.paint_child(0);
        cx.paint_child(1);
        cx.children[1].node.covered = None;
        let mut at = 2;
        for (panel, shared) in self.panels.iter().zip(&st.panels) {
            if panel.is_none() {
                continue;
            }
            let (t, drawer, alpha) = {
                let mut s = shared.borrow_mut();
                let (t, open) = (s.shown.value(), s.open as u8 as f32);
                let fade = if s.dragged {
                    s.fade.snap(1.0);
                    1.0
                } else {
                    cx.fade(&mut s.fade, open, Spring::FADE)
                };
                let drawer = s.drawer == Some(true) && !s.yields;
                if cx.reduces_motion() && !s.dragged { (fade, drawer, fade) } else { (t, drawer, 1.0) }
            };
            if t > 0.0 {
                if drawer {
                    let dark = cx.theme().is_dark();
                    let r = cx.child_bounds(at + SCRIM);
                    cx.scene.fill(r, 0.0, Color::black(if dark { 0.45 } else { 0.22 } * t.min(1.0)));
                }
                cx.scene.push_appearance(alpha);
                cx.paint_child(at + PANEL);
                cx.paint_child(at + HANDLE);
                if !shared.borrow().open && alpha > 0.5 {
                    cx.children[1].node.covered = Some(cx.child_bounds(at + PANEL));
                }
                cx.scene.pop_opacity();
            }
            at += PER_PANEL;
        }
        cx.scene.pop_clip();
    }

    /// An open drawer can be pushed out from anywhere, unless what is there scrolls sideways.
    fn event(&mut self, st: &mut SplitState, cx: &mut EventCx<S>, e: &Event) {
        let is_open = |s: &Shared| s.borrow().open && s.borrow().drawer == Some(true);
        let Some(i) = st.panels.iter().position(is_open) else { return };
        let Some(set) = self.panels[i].as_ref().and_then(|p| p.shown.set.as_ref()) else { return };
        let step = match e {
            Event::Wheel(w) if w.precise => st.swipe.wheel(cx, w, -SIDES[i].sign()),
            Event::PointerCancel => st.swipe.event(cx, e),
            _ => None,
        };
        let Some(step) = step else { return };
        cx.request_layout();
        if !follow(&st.panels[i], SIDES[i], true, step) {
            cx.change(set, false);
        }
    }
}

/// Reacts to a panel turning into a drawer or back.
fn adapt<S: 'static>(p: &Panel<S>, s: &mut PanelState, drawer: bool, cx: &mut LayoutCx<S>) {
    let set = |cx: &mut LayoutCx<S>, v: bool| {
        if let Some(set) = p.shown.set.clone() {
            // Layout has no access to the app, so this waits for the next frame.
            cx.cx().after(0.0, move |s: &mut S, cx| set(s, v, cx));
        }
    };
    if drawer {
        // A drawer that opens by itself would only be in the way.
        if s.open {
            (s.parked, s.hold, s.open, s.yields) = (true, true, false, true);
            set(cx, false);
        }
    } else {
        if std::mem::take(&mut s.parked) && !p.shown.value {
            set(cx, true);
        }
        s.hold = false;
    }
    // Handles, swipes and shortcuts depend on this.
    cx.request_rebuild();
}

/// The edge of a panel, which resizes it.
struct Handle<S: 'static> {
    shared: Shared,
    side: Side,
    used: bool,
    shown: Binding<S, bool>,
    width: Binding<S, f32>,
}
#[derive(Default)]
struct HandleState {
    /// Pointer position and width when the drag began.
    drag: Option<(f32, f32)>,
    glow: Animated<f32>,
}
impl<S: 'static> Handle<S> {
    fn resize(&self, cx: &mut EventCx<S>, w: f32) {
        let (lo, hi) = self.shared.borrow().limits;
        let w = w.min(hi).max(lo);
        match &self.width.set {
            Some(set) => cx.change(set, w),
            None => self.shared.borrow_mut().width = Some(w),
        }
        cx.request_layout();
    }
    fn show(&self, cx: &mut EventCx<S>, v: bool) {
        if let Some(set) = self.shown.set.as_ref().filter(|_| self.shown.value != v) {
            cx.change(set, v);
        }
    }
}
impl<S: 'static> Widget<S> for Handle<S> {
    type State = HandleState;
    fn layout(&mut self, _: &mut HandleState, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, st: &mut HandleState, cx: &mut PaintCx<S>) {
        let on = st.drag.is_some() || (self.used && (cx.is_hovered() || cx.is_focus_visible()));
        let t = cx.animate(&mut st.glow, on as u8 as f32, Spring::QUICK);
        let r = cx.bounds();
        if t > 0.01 && !r.is_empty() {
            let c = if cx.is_focus_visible() { cx.env().tint } else { cx.theme().colors.tertiary_label };
            let bar = Rect::from_center_size(r.center(), size(4.0, 40.0f32.min(r.h)));
            cx.scene.fill(bar, Corners::CAPSULE, c.fade(t));
        }
    }
    fn event(&mut self, st: &mut HandleState, cx: &mut EventCx<S>, e: &Event) {
        let (width, limits) = {
            let s = self.shared.borrow();
            (s.actual, s.limits)
        };
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary && self.used => {
                cx.stop();
                cx.lock_pointer();
                st.drag = Some((p.pos.x, width));
                if p.clicks == 2 {
                    // Back to the width the app started with.
                    st.drag = None;
                    self.shared.borrow_mut().width = None;
                    cx.request_layout();
                }
            }
            Event::PointerMove(p) => {
                if let Some((from, start)) = st.drag {
                    let w = start + (p.pos.x - from) * self.side.sign();
                    // Dragged almost shut, it closes, and opens again on the way back.
                    self.show(cx, w > limits.0 * 0.6 || self.shown.set.is_none());
                    self.resize(cx, w);
                }
            }
            Event::PointerUp(_) | Event::PointerCancel => {
                st.drag = None;
                cx.request_frame();
            }
            Event::KeyDown(k) => {
                let to = match () {
                    _ if k.is(NamedKey::ArrowLeft) => width - 16.0 * self.side.sign(),
                    _ if k.is(NamedKey::ArrowRight) => width + 16.0 * self.side.sign(),
                    _ if k.is(NamedKey::Home) => limits.0,
                    _ if k.is(NamedKey::End) => limits.1,
                    _ => return,
                };
                cx.stop();
                self.resize(cx, to);
            }
            Event::Increment => self.resize(cx, width + 16.0),
            Event::Decrement => self.resize(cx, width - 16.0),
            _ => {}
        }
    }
    fn access(&self, _: &HandleState, cx: &AccessCx) -> Option<accesskit::Node> {
        if !self.used {
            return None;
        }
        let s = self.shared.borrow();
        let mut n = cx.node(
            accesskit::Role::Splitter,
            tr(if self.side == Side::Leading { "Resize sidebar" } else { "Resize inspector" }),
        );
        n.set_numeric_value(s.actual.round() as f64);
        n.set_min_numeric_value(s.limits.0 as f64);
        n.set_max_numeric_value(s.limits.1 as f64);
        n.add_action(accesskit::Action::Increment);
        n.add_action(accesskit::Action::Decrement);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        self.used
    }
    fn focusable(&self) -> bool {
        self.used
    }
    fn cursor(&self, _: &HandleState) -> Option<Cursor> {
        Some(Cursor::ColResize)
    }
}

/// Moves a drawer with fingers. Returns whether it should be open.
fn follow(shared: &Shared, side: Side, was_open: bool, step: SwipeStep) -> bool {
    let mut s = shared.borrow_mut();
    let w = (s.actual + INSET).max(1.0);
    if !std::mem::replace(&mut s.dragged, matches!(step, SwipeStep::Moved(_))) {
        s.caught = s.shown.value();
    }
    match step {
        SwipeStep::Moved(d) => {
            let at = s.caught + d * side.sign() / w;
            s.shown.snap(at.clamp(0.0, 1.0));
            was_open
        }
        SwipeStep::Ended(v) => {
            let v = v * side.sign();
            s.shown.set_velocity(v / w);
            v > 300.0 || (v > -300.0 && s.shown.value() > 0.5)
        }
        SwipeStep::Cancelled => was_open,
    }
}

/// Moves a drawer with the finger: from the edge of the window to open it, or anywhere
/// outside it to close it, where a tap does the same.
struct Grip<S: 'static> {
    shared: Shared,
    side: Side,
    scrim: bool,
    used: bool,
    shown: Binding<S, bool>,
}
impl<S: 'static> Widget<S> for Grip<S> {
    type State = Swipe;
    fn layout(&mut self, _: &mut Swipe, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn event(&mut self, st: &mut Swipe, cx: &mut EventCx<S>, e: &Event) {
        let Some(set) = &self.shown.set else { return };
        let tap = matches!(e, Event::PointerUp(_)) && !st.is_active();
        let step = st.event(cx, e);
        if self.scrim && (tap || matches!(e, Event::Activate)) {
            return cx.change(set, false);
        }
        let Some(step) = step else { return };
        let open = follow(&self.shared, self.side, self.scrim, step);
        cx.request_layout();
        if open != self.scrim {
            cx.change(set, open);
        }
    }
    fn access(&self, _: &Swipe, cx: &AccessCx) -> Option<accesskit::Node> {
        if !(self.scrim && self.used) {
            return None;
        }
        let mut n = cx.node(
            accesskit::Role::Button,
            tr(if self.side == Side::Leading { "Close sidebar" } else { "Close inspector" }),
        );
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        self.used && self.scrim
    }
    fn hit_test_touch(&self) -> bool {
        self.used
    }
}

// ---- sidebar -----------------------------------------------------------------

/// A row of a [`sidebar`]. Create one with [`sidebar_item`].
#[must_use]
pub struct SidebarItem<T> {
    value: T,
    face: RowFace,
}
#[derive(Clone)]
struct RowFace {
    label: String,
    icon: Option<Icon>,
    badge: Option<String>,
}
/// A row that stands for `value`.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { due: u32 }
/// # #[derive(Clone, PartialEq)]
/// # enum Place { Today, List(u32) }
/// # fn view(app: &App) -> SidebarItem<Place> {
/// sidebar_item(Place::Today, "Today").icon(icons::SUN).badge(app.due)
/// # }
/// ```
pub fn sidebar_item<T>(value: T, label: impl Into<String>) -> SidebarItem<T> {
    SidebarItem { value, face: RowFace { label: label.into(), icon: None, badge: None } }
}
impl<T> SidebarItem<T> {
    /// An icon before the label.
    pub fn icon(mut self, i: Icon) -> Self {
        self.face.icon = Some(i);
        self
    }
    /// A short text at the trailing end, such as a count. Zero and `None` show nothing.
    pub fn badge(mut self, b: impl Into<BadgeContent>) -> Self {
        self.face.badge = b.into().short().map(|b| if b.is_empty() { "•".into() } else { b });
        self
    }
}

/// Rows under a heading. Create one with [`sidebar_section`].
#[must_use]
pub struct SidebarSection<T> {
    title: String,
    items: Vec<SidebarItem<T>>,
}
/// Groups rows under a heading, which can be empty.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # #[derive(Clone, PartialEq)]
/// # enum Place { Today, List(u32) }
/// # fn view(app: &App) -> SidebarSection<Place> {
/// sidebar_section("Lists", [sidebar_item(Place::List(1), "Shopping"), sidebar_item(Place::List(2), "Books")])
/// # }
/// ```
pub fn sidebar_section<T>(
    title: impl Into<String>,
    items: impl IntoIterator<Item = SidebarItem<T>>,
) -> SidebarSection<T> {
    SidebarSection { title: title.into(), items: items.into_iter().collect() }
}

/// A list of places to go. Create one with [`sidebar`].
#[must_use]
pub struct Sidebar<S: 'static, T> {
    sections: Vec<SidebarSection<T>>,
    selection: Binding<S, T>,
    targets: Vec<RowTarget<S, T>>,
}
/// What the row that stands for a value does with things that are dropped on it.
type RowTarget<S, T> = Box<dyn Fn(&T) -> Target<S>>;
/// A scrolling list for choosing what the rest of the window shows. The arrow keys move
/// the selection.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { lists: Vec<List>, place: Place }
/// # #[derive(Clone, PartialEq)]
/// # enum Place { Today, List(u32) }
/// # struct List { id: u32, name: String, open: u32 }
/// # fn view(app: &App) -> impl View<App> {
/// sidebar(
///     [
///         sidebar_section("", [sidebar_item(Place::Today, "Today").icon(icons::SUN)]),
///         sidebar_section("Lists", app.lists.iter().map(|l| {
///             sidebar_item(Place::List(l.id), &l.name).icon(icons::LIST).badge(l.open)
///         })),
///     ],
///     bind!(app.place),
/// )
/// # }
/// ```
pub fn sidebar<S: 'static, T: Clone + PartialEq + 'static>(
    sections: impl IntoIterator<Item = SidebarSection<T>>,
    selection: impl Into<Binding<S, T>>,
) -> Sidebar<S, T> {
    Sidebar { sections: sections.into_iter().collect(), selection: selection.into(), targets: Vec::new() }
}
impl<S: 'static, T: Clone + PartialEq + 'static> Sidebar<S, T> {
    /// Runs after the user chose something else, in addition to what a binding does.
    pub fn on_change(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        also(&mut self.selection, f);
        self
    }
    /// Runs `f` with the value of a row and with what was dropped on it, from a view that is
    /// [`draggable`](View::draggable). `accepts` says which rows take what, and those light up.
    /// Call it once for each type of thing that can be dropped.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # #[derive(Clone, PartialEq)] enum Place { Inbox, List(u32) }
    /// # #[derive(Clone)] struct Tasks(Vec<u32>);
    /// # struct App { place: Place }
    /// # impl App { fn move_to(&mut self, _: Tasks, _: u32) {} }
    /// # fn view(app: &App, sections: Vec<SidebarSection<Place>>) -> impl View<App> {
    /// sidebar(sections, bind!(app.place)).on_drop_if(
    ///     |_: &App, place, _: &Tasks| matches!(place, Place::List(_)),
    ///     |app, place, tasks, _| {
    ///         if let Place::List(id) = place {
    ///             app.move_to(tasks, id);
    ///         }
    ///     },
    /// )
    /// # }
    /// ```
    pub fn on_drop_if<V: Clone + 'static>(
        mut self,
        accepts: impl Fn(&S, &T, &V) -> bool + 'static,
        f: impl Fn(&mut S, T, V, &mut Cx) + 'static,
    ) -> Self {
        let (accepts, f) = (Rc::new(accepts), Rc::new(f));
        self.targets.push(Box::new(move |t| {
            let (accepts, f, here, to) = (accepts.clone(), f.clone(), t.clone(), t.clone());
            Target::new(move |s, v| accepts(s, &here, v), Rc::new(move |s, v, cx| f(s, to.clone(), v, cx)))
        }));
        self
    }
}
impl<S: 'static, T: Clone + PartialEq + 'static> View<S> for Sidebar<S, T> {
    fn el(self) -> El<S> {
        let Binding { value: current, set } = self.selection;
        let mut selected = None;
        let mut actions = Vec::new();
        let mut targets = Vec::new();
        let sections = self.sections.into_iter().map(|s| {
            let rows = s.items.into_iter().map(|i| {
                if i.value == current {
                    selected = Some(actions.len());
                }
                let set = set.clone();
                targets.push(self.targets.iter().map(|t| t(&i.value)).collect());
                actions.push(set.map(|set| -> Action<S> { Rc::new(move |s, cx| set(s, i.value.clone(), cx)) }));
                i.face
            });
            (s.title, rows.collect())
        });
        let sections = sections.collect();
        El::new(SidebarBox { sections, selected, actions, targets })
    }
}

struct SidebarBox<S: 'static> {
    sections: Vec<(String, Vec<RowFace>)>,
    selected: Option<usize>,
    /// How to select each row, in order.
    actions: Vec<Option<Action<S>>>,
    /// What can be dropped on each row.
    targets: Vec<Vec<Target<S>>>,
}
const ROW_RADIUS: f32 = 9.0;
fn row_key(id: Id, i: usize) -> u64 {
    key_of((id, "row", i))
}
impl<S: 'static> Widget<S> for SidebarBox<S> {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        let mut rows: Vec<El<S>> = Vec::new();
        let mut i = 0;
        let mut targets = std::mem::take(&mut self.targets).into_iter();
        for (title, items) in std::mem::take(&mut self.sections) {
            if !title.is_empty() {
                let top = if rows.is_empty() { 6.0 } else { 18.0 };
                let head = crate::text(title).caption().weight(650.0).secondary().single_line();
                rows.push(head.padding((top, 10.0, 5.0, 10.0)));
            }
            for face in items {
                let selected = self.selected == Some(i);
                let row = Row { face, selected, active: self.selected.unwrap_or(0) == i, go: self.actions[i].clone() };
                let row = El { shape: Some(ROW_RADIUS.into()), ..El::new(row) };
                let targets = targets.next().into_iter().flatten();
                rows.push(targets.fold(row, drop_zone).key(row_key(cx.node.id, i)));
                i += 1;
            }
        }
        let list = column(rows).gap(2.0).items(Align::Stretch);
        cx.children.push(scroll(list).content_inset(10.0).el());
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        let Event::KeyDown(k) = e else { return };
        let last = self.actions.len().saturating_sub(1);
        let to = match self.selected {
            _ if k.is(NamedKey::Home) => 0,
            _ if k.is(NamedKey::End) => last,
            Some(i) if k.is(NamedKey::ArrowDown) => (i + 1).min(last),
            Some(i) if k.is(NamedKey::ArrowUp) => i.saturating_sub(1),
            None if k.is(NamedKey::ArrowDown) || k.is(NamedKey::ArrowUp) => 0,
            _ => return,
        };
        cx.stop();
        if self.selected != Some(to)
            && let Some(Some(a)) = self.actions.get(to)
        {
            cx.emit(a);
            let key = row_key(cx.id(), to);
            cx.cx().focus(key);
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::ListBox, tr("Sidebar")))
    }
}

struct Row<S: 'static> {
    face: RowFace,
    selected: bool,
    /// The list is one stop for the Tab key, at the selected row.
    active: bool,
    go: Option<Action<S>>,
}
impl<S: 'static> Widget<S> for Row<S> {
    type State = PressState;
    fn layout(&mut self, _: &mut PressState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(size(c.max.w.min(400.0), cx.env().size.height()))
    }
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let (r, env) = (cx.bounds(), cx.env().clone());
        let colors = &env.theme.colors;
        let radius = ROW_RADIUS;
        let fill = if self.selected { colors.secondary_fill } else { env.label().alpha(hover * 0.04 + press * 0.05) };
        cx.scene.fill(r, radius, fill);

        let fade = if env.disabled { 0.45 } else { 1.0 };
        let font = env.theme.typography.body.clone().size(env.size.font_size());
        let font = font.weight(if self.selected { 600.0 } else { 450.0 });
        let middle = r.center().y;
        let mut left = r.x + 10.0;
        let mut right = r.right() - 10.0;
        if let Some(i) = self.face.icon {
            let s = env.size.icon_size() + 1.0;
            cx.scene.icon(i, rect(left, middle - s / 2.0, s, s), 2.0, env.tint_ink().fade(fade));
            left += s + 9.0;
        }
        if let Some(b) = &self.face.badge {
            let style = env.theme.typography.footnote.clone().weight(500.0).tabular();
            let l = cx.text(b, &style, TextOptions::single_line(r.w * 0.4));
            right -= l.size().w;
            cx.scene.text(&l, pt(right, middle - l.size().h / 2.0), colors.secondary_label.fade(fade));
            right -= 8.0;
        }
        let l = cx.text(&self.face.label, &font, TextOptions::single_line((right - left).max(1.0)));
        cx.scene.text(&l, pt(left, middle - l.size().h / 2.0), env.label().fade(fade));
        if cx.is_focus_visible() {
            cx.scene.stroke(r, radius, 2.0, env.ring());
        }
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if matches!(e, Event::PointerDown(p) if p.button == PointerButton::Primary) && self.go.is_some() {
            // So that the arrow keys work after a click.
            cx.focus();
        }
        if st.event(cx, e)
            && let Some(a) = &self.go
        {
            cx.emit(a);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::ListBoxOption, self.face.label.clone());
        n.set_selected(self.selected);
        if let Some(b) = &self.face.badge {
            n.set_description(b.clone());
        }
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        self.active
    }
}
