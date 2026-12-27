//! Sheets, alerts, action sheets, popovers and tooltips.
//!
//! All of them are presented by modifiers on [`View`], and whether they are open is
//! part of the app's state. When the user dismisses one, a callback asks the app to
//! change that state.

use std::cell::Cell;
use std::rc::Rc;

use accesskit::Role;

use super::menu::on_new_surface;
use super::scroll::{Trace, rubber, unrubber};
use crate::words::tr;
use crate::{
    AccessCx, Action, AnchorAlign, Animated, BuildCx, Constraints, ControlSize, Corners, Cx, Edge, El, Env, Event,
    EventCx, Glass, GlassShape, Icon, Insets, LayoutCx, NamedKey, Overlay, PaintCx, Placement, Point, PointerButton,
    Rect, Shortcut, Size, Spring, TextOptions, TextStyle, Transition, View, WheelPhase, Widget, button, column, icon,
    icon_button, icons, impl_view, pt, rect, scroll, size, text,
};

/// Windows narrower than this show sheets at the bottom edge.
const COMPACT: f32 = 640.0;

// ---- presenting ----------------------------------------------------------------

pub(crate) enum Modal<S: 'static> {
    Sheet(Sheet<S>),
    Popover(Popover<S>),
    Alert(Dialog<S>),
    ActionSheet(Dialog<S>),
}

/// Shows something above the window for as long as the app wants it. Behind
/// [`View::sheet`] and its relatives.
pub(crate) struct Presenter<S: 'static> {
    pub modal: Option<Modal<S>>,
    pub dismissed: Action<S>,
}
/// Where the presenting view is, shared with popovers for their arrow.
type Anchor = Rc<Cell<Rect>>;

impl<S: 'static> Widget<S> for Presenter<S> {
    type State = Anchor;
    fn build(&mut self, anchor: &mut Anchor, cx: &mut BuildCx<S>) {
        let compact = cx.window_size().w < COMPACT;
        let overlay = match self.modal.take() {
            None => return,
            Some(Modal::Sheet(s)) => s.overlay(compact, &self.dismissed),
            Some(Modal::Popover(p)) => p.overlay(anchor),
            Some(Modal::Alert(d)) => {
                let panel = d.panel(&self.dismissed, ALERT_WIDTH, true);
                Overlay::new(panel)
                    .placement(Placement::Center)
                    .transition(Transition::Zoom)
                    .scrim(0.2)
                    // The panel handles Escape itself. Clicking elsewhere is not an answer.
                    .dismissable(false)
            }
            Some(Modal::ActionSheet(d)) if compact => Overlay::new(d.panel(&self.dismissed, 460.0, true))
                .placement(Placement::Edge(Edge::Bottom, 10.0))
                .transition(Transition::Slide(Edge::Bottom))
                .scrim(0.2),
            Some(Modal::ActionSheet(d)) => popover(d.panel(&self.dismissed, 260.0, false)).inset(0.0).overlay(anchor),
        };
        cx.overlay(overlay);
    }
    fn paint(&mut self, anchor: &mut Anchor, cx: &mut PaintCx<S>) {
        anchor.set(cx.bounds());
        cx.paint_children();
    }
    fn event(&mut self, _: &mut Anchor, cx: &mut EventCx<S>, e: &Event) {
        if let Event::OverlayDismissed(_) = e {
            cx.emit(&self.dismissed);
        }
    }
}

// ---- sheet ---------------------------------------------------------------------

/// What [`View::sheet`] shows. An [`El`] can be used where one is expected; wrap views
/// with [`sheet`] to change how they are presented.
#[must_use]
pub struct Sheet<S: 'static> {
    content: El<S>,
    title: Option<String>,
    width: f32,
    inset: Insets,
    detents: Vec<f32>,
    dismissable: bool,
}
/// Wraps the content of a sheet to configure it.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { editing: bool }
/// # fn editor(_: &App) -> El<App> { spacer() }
/// # fn view(app: &App) -> impl View<App> {
/// # let page = text("Profile");
/// page.sheet(app.editing, |app: &mut App, _| app.editing = false, || {
///     sheet(editor(app)).title("Edit profile").detents([0.5, 1.0])
/// })
/// # }
/// ```
pub fn sheet<S: 'static>(content: impl View<S>) -> Sheet<S> {
    Sheet {
        content: content.el(),
        title: None,
        width: 460.0,
        inset: Insets::all(20.0),
        detents: Vec::new(),
        dismissable: true,
    }
}
impl<S: 'static> From<El<S>> for Sheet<S> {
    fn from(v: El<S>) -> Self {
        sheet(v)
    }
}
impl<S: 'static> Sheet<S> {
    /// Adds a header with a title and a close button.
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = Some(t.into());
        self
    }
    /// Width of the card in wide windows. The default is 460.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// Space around the content. The default is 20 on all sides.
    pub fn inset(mut self, i: impl Into<Insets>) -> Self {
        self.inset = super::stack::insets(i);
        self
    }
    /// Heights at which the sheet can rest in narrow windows, as shares of the window
    /// height. It opens at the first one. Without detents it is as tall as its content.
    pub fn detents(mut self, d: impl IntoIterator<Item = f32>) -> Self {
        self.detents = d.into_iter().filter(|d| d.is_finite()).collect();
        self
    }
    /// Whether the user can close it by clicking outside, dragging it down or pressing
    /// Escape. The default is yes.
    pub fn dismissable(mut self, d: bool) -> Self {
        self.dismissable = d;
        self
    }

    fn overlay(self, compact: bool, dismissed: &Action<S>) -> Overlay<S> {
        let mut inset = self.inset;
        let mut children = Vec::new();
        if let Some(t) = &self.title {
            inset.top = inset.top.min(4.0);
            children.push(text(t.clone()).headline().single_line().el());
            if self.dismissable {
                let close = dismissed.clone();
                let b = icon_button(icons::X, tr("Close")).on_press(move |s, cx| close(s, cx));
                children.push(b.control_size(ControlSize::Small));
            }
        }
        // First, so that focus starts in the content and not on the close button.
        children.insert(0, self.content.padding(inset));
        let panel = SheetPanel {
            compact,
            title: self.title,
            width: self.width,
            detents: self.detents,
            dismissable: self.dismissable,
        };
        let o = Overlay::new(El::with_children(panel, children)).scrim(0.22).dismissable(self.dismissable);
        if compact {
            o.placement(Placement::Edge(Edge::Bottom, 8.0)).transition(Transition::Slide(Edge::Bottom))
        } else {
            o.placement(Placement::Center).transition(Transition::Zoom)
        }
    }
}

/// How far a sheet can be pulled beyond where it may go.
const STRETCH: f32 = 40.0;

/// The surface of a sheet. Its children are the content, the title and the close button.
struct SheetPanel {
    compact: bool,
    title: Option<String>,
    width: f32,
    detents: Vec<f32>,
    dismissable: bool,
}

#[derive(Default)]
struct SheetState {
    /// How much of the sheet stands above its place. More than the largest height stretches
    /// it, less than the smallest one moves it down.
    extent: Animated<f32>,
    /// Possible heights in ascending order, and the current one.
    heights: Vec<f32>,
    detent: usize,
    drag: Option<Drag>,
}
/// A sheet being dragged. Positions are vertical window coordinates.
struct Drag {
    from: f32,
    at: f32,
    /// Extent at the start, had nothing resisted.
    height: f32,
    trace: Trace,
    /// The grabber was pressed, unlike when two fingers rest on the sheet.
    pressed: bool,
}
impl SheetState {
    fn range(&self) -> (f32, f32) {
        (self.heights.first().copied().unwrap_or(0.0), self.heights.last().copied().unwrap_or(0.0))
    }
    /// How far the sheet has moved down from its smallest height, or stretched beyond its
    /// largest one if negative.
    fn shift(&self) -> f32 {
        let ((lo, hi), at) = (self.range(), self.extent.value());
        (lo - at).max(0.0) - (at - hi).max(0.0)
    }
    /// The sheet follows a finger up to its largest height and then resists. One that has
    /// to stay does so below its smallest height, too.
    fn resist(&self, to: f32, stays: bool) -> f32 {
        let (lo, hi) = self.range();
        match to {
            _ if to > hi => hi + rubber(to - hi, STRETCH),
            _ if to < lo && stays => lo - rubber(lo - to, STRETCH),
            _ => to,
        }
    }
    fn begin(&mut self, y: f32, now: f64, pressed: bool) {
        let (at, (_, hi)) = (self.extent.value(), self.range());
        let height = if at > hi { hi + unrubber(at - hi, STRETCH) } else { at };
        self.drag = Some(Drag { from: y, at: y, height, trace: Trace::new(pt(0.0, y), now), pressed });
    }
    fn move_to(&mut self, y: f32, now: f64) {
        if let Some(d) = &mut self.drag {
            d.at = y;
            d.trace.add(pt(0.0, y), now);
        }
    }
    /// Settles at the nearest height. Returns the speed at which the sheet was thrown away,
    /// if it was.
    fn end(&mut self, now: f64) -> Option<f32> {
        let d = self.drag.take()?;
        let v = d.trace.velocity(now).y;
        if d.pressed && d.at == d.from && v == 0.0 {
            // A tap on the grabber goes to the next height.
            self.detent = (self.detent + 1) % self.heights.len().max(1);
            return None;
        }
        let to = d.height + d.from - d.at - v * 0.14;
        let distance = |h: &f32| (h - to).abs();
        let nearest = self.heights.iter().enumerate().min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)));
        self.detent = nearest.map_or(0, |n| n.0);
        if self.extent.value() <= self.range().1 {
            self.extent.set_velocity(-v);
        }
        self.heights.first().is_some_and(|h| to < h * 0.6).then_some(v)
    }
}

impl SheetPanel {
    fn header(&self) -> f32 {
        match (&self.title, self.compact) {
            (Some(_), true) => 58.0,
            (Some(_), false) => 52.0,
            (None, true) => 8.0,
            (None, false) => 0.0,
        }
    }
}
impl<S: 'static> Widget<S> for SheetPanel {
    type State = SheetState;
    fn env(&self, env: &mut Env) {
        on_new_surface(env);
        env.size = ControlSize::Regular;
        env.sheet = true;
    }
    fn layout(&mut self, st: &mut SheetState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let head = self.header();
        let room = (c.max.h - head).max(0.0);
        let w = if self.compact { c.max.w.min(COMPACT) } else { self.width.max(120.0).min(c.max.w) };
        let mut h = 0.0;
        if self.detents.is_empty() || !self.compact {
            h = head + cx.layout_child(0, Constraints::new(size(w, 0.0), size(w, room))).h;
        }
        if cx.core.grows == Some(cx.node.id) {
            cx.core.grows = None;
        }
        if self.compact {
            st.heights.clear();
            let win = cx.window_size().h;
            st.heights.extend(self.detents.iter().map(|d| (d * win).max(head + 60.0).min(c.max.h)));
            st.heights.sort_by(f32::total_cmp);
            if st.heights.is_empty() {
                st.heights.push(h);
            }
            st.detent = st.detent.min(st.heights.len() - 1);
            match &st.drag {
                Some(d) => st.extent.snap(st.resist(d.height + d.from - d.at, !self.dismissable)),
                None => {
                    cx.animate(&mut st.extent, st.heights[st.detent], Spring::SNAPPY);
                }
            }
            cx.core.grows = (st.detent + 1 < st.heights.len()).then_some(cx.node.id);
            let (lo, hi) = st.range();
            h = st.extent.value().min(hi).max(lo);
            // The window becomes lighter as the sheet is pulled down.
            cx.core.overlay_shown = 1.0 - (st.shift() / lo.max(1.0)).clamp(0.0, 1.0);
            if !self.detents.is_empty() {
                cx.layout_child(0, Constraints::tight(size(w, (h - head).max(0.0))));
            }
        } else {
            // The window has become wide beneath the finger.
            st.drag = None;
        }
        cx.place_child(0, pt(0.0, head));
        if self.title.is_some() {
            let mid = if self.compact { 34.0 } else { 27.0 };
            let s = cx.layout_child(1, Constraints::up_to(size((w - 96.0).max(0.0), 30.0)));
            cx.place_child(1, pt(((w - s.w) / 2.0).round(), (mid - s.h / 2.0).round()));
            if cx.child_count() > 2 {
                let s = cx.layout_child(2, Constraints::up_to(size(w, head)));
                cx.place_child(2, pt(w - s.w - 14.0, mid - s.h / 2.0));
            }
        }
        c.clamp(size(w, h))
    }
    fn paint(&mut self, st: &mut SheetState, cx: &mut PaintCx<S>) {
        let shift = cx.to_pixels(if self.compact { st.shift() } else { 0.0 });
        // The lower edge stays in place while the rest is pulled up.
        let r = cx.bounds();
        let r = rect(r.x, r.y, r.w, r.h + (-shift).max(0.0));
        let radius = 28f32.min(r.h / 2.0);
        cx.scene.push_transform(1.0, Point::ZERO, pt(0.0, shift));
        let glass = cx.theme().glass_panel;
        cx.scene.glass(Glass::new(r, radius, glass));
        cx.scene.push_clip(r, radius);
        cx.paint_children();
        if self.compact {
            let c = cx.theme().colors.tertiary_label;
            cx.scene.fill(rect(r.center().x - 18.0, r.y + 6.0, 36.0, 5.0), Corners::CAPSULE, c);
        }
        cx.scene.pop_clip();
        cx.scene.pop_transform();
    }
    fn event(&mut self, st: &mut SheetState, cx: &mut EventCx<S>, e: &Event) {
        let now = cx.now();
        match e {
            Event::KeyDown(k) if k.is(NamedKey::Escape) && !self.dismissable => cx.stop(),
            // Presses must not reach what the sheet covers.
            Event::PointerDown(p) => {
                cx.stop();
                let grabbed = p.pos.y < cx.bounds().y + self.header().max(28.0);
                if self.compact && grabbed && p.button == PointerButton::Primary {
                    st.begin(p.pos.y, now, true);
                    cx.lock_pointer();
                }
            }
            Event::PointerMove(p) if st.drag.is_some() => {
                st.move_to(p.pos.y, now);
                cx.request_layout();
            }
            Event::PointerUp(_) | Event::PointerCancel if st.drag.is_some() => self.release(st, cx),
            // Swipes that nothing inside can use for scrolling move the sheet.
            Event::Wheel(w) if self.compact && w.precise => {
                // At its full height, there is nothing to gain from pulling it up.
                let up = w.delta.y < 0.0 && st.detent + 1 >= st.heights.len();
                if w.phase == WheelPhase::Began && (up || w.delta.x.abs() > w.delta.y.abs()) {
                    return;
                }
                match w.phase {
                    WheelPhase::Began => st.begin(w.pos.y, now, false),
                    WheelPhase::Moved => {
                        if let Some(y) = st.drag.as_ref().map(|d| d.at) {
                            st.move_to(y + w.delta.y, now);
                            cx.request_layout();
                        }
                    }
                    WheelPhase::Ended => self.release(st, cx),
                }
                cx.stop();
            }
            _ => {}
        }
    }
    fn access(&self, _: &SheetState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::Dialog, self.title.clone().unwrap_or_default());
        n.set_modal();
        Some(n)
    }
    fn focusable_alone(&self, _: &SheetState, _: &Env) -> bool {
        // Otherwise screen readers would not notice a sheet with nothing but text.
        true
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn clips(&self) -> bool {
        true
    }
}
impl SheetPanel {
    fn release<S: 'static>(&self, st: &mut SheetState, cx: &mut EventCx<S>) {
        if let Some(speed) = st.end(cx.now())
            && self.dismissable
        {
            // It leaves as fast as it was thrown.
            cx.core.thrown = speed.max(0.0);
            cx.dismiss_overlay();
        }
        cx.request_layout();
    }
}

// ---- popover -------------------------------------------------------------------

/// What [`View::popover`] shows. An [`El`] can be used where one is expected; wrap views
/// with [`popover`] to change how they are presented.
#[must_use]
pub struct Popover<S: 'static> {
    content: El<S>,
    side: Edge,
    inset: Insets,
}
/// Wraps the content of a popover to configure it.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { explaining: bool }
/// # fn view(app: &App) -> impl View<App> {
/// # let info_button = icon_button(icons::INFO, "Info");
/// info_button.popover(app.explaining, |app: &mut App, _| app.explaining = false, || {
///     popover("Only you can see this.").side(Edge::Right)
/// })
/// # }
/// ```
pub fn popover<S: 'static>(content: impl View<S>) -> Popover<S> {
    Popover { content: content.el(), side: Edge::Bottom, inset: Insets::all(16.0) }
}
impl<S: 'static> From<El<S>> for Popover<S> {
    fn from(v: El<S>) -> Self {
        popover(v)
    }
}
impl<S: 'static> Popover<S> {
    /// The preferred side of the anchor. The opposite one is used if there is more
    /// room. The default is below.
    pub fn side(mut self, s: Edge) -> Self {
        self.side = s;
        self
    }
    /// Space around the content. The default is 16 on all sides.
    pub fn inset(mut self, i: impl Into<Insets>) -> Self {
        self.inset = super::stack::insets(i);
        self
    }
    fn overlay(self, anchor: &Anchor) -> Overlay<S> {
        let panel = El::with_children(PopoverPanel(anchor.clone()), vec![self.content.padding(self.inset)]);
        Overlay::new(panel).placement(Placement::Anchored { side: self.side, align: AnchorAlign::Center, gap: 11.0 })
    }
}

struct PopoverPanel(Anchor);
/// Diameter of the drop that makes the bump of a popover.
const DROP: f32 = 28.0;
impl PopoverPanel {
    /// A bump in the glass that points at the anchor.
    fn arrow(&self, r: Rect, radius: f32) -> Option<Rect> {
        let a = self.0.get();
        let c = a.center();
        // It stays clear of the rounded corners.
        let along = |v: f32, lo: f32, hi: f32| v.min(hi - radius - 4.0).max(lo + radius + 4.0);
        let (x, y) = (along(c.x, r.x, r.right()), along(c.y, r.y, r.bottom()));
        // A drop that lies almost all inside the panel. The light in a small one that sat on
        // the edge would not go together with that of the panel around it.
        let deep = DROP / 2.0 - 6.5;
        let middle = if r.y >= a.bottom() {
            pt(x, r.y + deep)
        } else if r.bottom() <= a.y {
            pt(x, r.bottom() - deep)
        } else if r.x >= a.right() {
            pt(r.x + deep, y)
        } else if r.right() <= a.x {
            pt(r.right() - deep, y)
        } else {
            return None;
        };
        Some(Rect::from_center_size(middle, Size::square(DROP)))
    }
}
impl<S: 'static> Widget<S> for PopoverPanel {
    type State = ();
    fn env(&self, env: &mut Env) {
        on_new_surface(env);
        env.size = ControlSize::Regular;
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let radius = 20f32.min(r.h / 2.0).min(r.w / 2.0);
        let mut shapes = vec![GlassShape { rect: r, radii: radius.into() }];
        shapes.extend(self.arrow(r, radius).map(|rect| GlassShape { rect, radii: Corners::CAPSULE }));
        let glass = cx.theme().glass_panel;
        cx.scene.glass(Glass::merged(shapes, 9.0, glass));
        cx.scene.push_clip(r, radius);
        cx.paint_children();
        cx.scene.pop_clip();
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if let Event::PointerDown(_) = e {
            cx.stop();
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::Dialog, "");
        n.set_modal();
        Some(n)
    }
    fn focusable_alone(&self, _: &(), _: &Env) -> bool {
        true
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn clips(&self) -> bool {
        true
    }
}

// ---- alert and action sheet ----------------------------------------------------

const ALERT_WIDTH: f32 = 290.0;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DialogRole {
    Default,
    Normal,
    Destructive,
    Cancel,
}

/// A question with a few buttons, for [`View::alert`] and [`View::action_sheet`].
/// Create one with [`dialog`].
#[must_use]
pub struct Dialog<S: 'static> {
    title: String,
    message: String,
    icon: Option<Icon>,
    content: Option<El<S>>,
    buttons: Vec<(String, DialogRole, Option<Action<S>>)>,
}
/// A question or message. Every button closes the dialog after running its action.
/// Without any buttons there is a single "OK".
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # impl App { fn delete(&mut self) {} }
/// # fn view(app: &App) -> Dialog<App> {
/// dialog("Delete this photo?")
///     .message("This cannot be undone.")
///     .destructive_action("Delete", |app: &mut App, _| app.delete())
///     .cancel("Cancel")
/// # }
/// ```
pub fn dialog<S: 'static>(title: impl Into<String>) -> Dialog<S> {
    Dialog { title: title.into(), message: String::new(), icon: None, content: None, buttons: Vec::new() }
}
impl<S: 'static> Dialog<S> {
    /// Smaller text below the title.
    pub fn message(mut self, m: impl Into<String>) -> Self {
        self.message = m.into();
        self
    }
    /// An icon above the title.
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// Shown between the message and the buttons, for example a text field.
    pub fn content(mut self, v: impl View<S>) -> Self {
        self.content = Some(v.el());
        self
    }
    fn button(mut self, l: impl Into<String>, role: DialogRole, a: Option<Action<S>>) -> Self {
        self.buttons.push((l.into(), role, a));
        self
    }
    /// A button that runs `f`.
    pub fn action(self, label: impl Into<String>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.button(label, DialogRole::Normal, Some(Rc::new(f)))
    }
    /// The highlighted button, which Enter presses.
    pub fn default_action(self, label: impl Into<String>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.button(label, DialogRole::Default, Some(Rc::new(f)))
    }
    /// For actions that lose data. Enter does not press it.
    pub fn destructive_action(self, label: impl Into<String>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.button(label, DialogRole::Destructive, Some(Rc::new(f)))
    }
    /// A button that only closes the dialog, as Escape does.
    pub fn cancel(self, label: impl Into<String>) -> Self {
        self.button(label, DialogRole::Cancel, None)
    }

    fn panel(mut self, dismissed: &Action<S>, width: f32, glass: bool) -> El<S> {
        if self.buttons.is_empty() {
            self = self.button(tr("OK"), DialogRole::Default, None);
        }
        if !glass && self.buttons.len() > 1 {
            // Popovers are cancelled by clicking elsewhere.
            self.buttons.retain(|b| b.1 != DialogRole::Cancel);
        }
        // The most important one comes first, leaving always comes last.
        self.buttons.sort_by_key(|b| if b.1 == DialogRole::Destructive { DialogRole::Normal } else { b.1 });
        let mut enter = None;
        let labels = self.buttons.iter().map(|b| b.0.clone());
        let question = std::iter::once(self.title.clone()).chain(labels).collect();
        let buttons: Vec<El<S>> = self
            .buttons
            .into_iter()
            .map(|(label, role, action)| {
                let done = dismissed.clone();
                let run: Action<S> = Rc::new(move |s, cx| {
                    if let Some(a) = &action {
                        a(s, cx);
                    }
                    done(s, cx);
                });
                if role == DialogRole::Default {
                    enter = enter.take().or(Some(run.clone()));
                }
                let b = button(label).on_press(move |s, cx| run(s, cx));
                match role {
                    DialogRole::Default => b.prominent(),
                    DialogRole::Destructive => b.bordered().destructive(),
                    _ => b.bordered(),
                }
                .el()
            })
            .collect();
        let has_content = self.content.is_some();
        let mut head = column(Vec::<El<S>>::new()).gap(4.0);
        if let Some(i) = self.icon {
            head = head.child(icon(i).size(30.0).weight(1.8).el().padding((0.0, 0.0, 6.0, 0.0)));
        }
        head = head.child(text(self.title.clone()).headline().balanced());
        if !self.message.is_empty() {
            // Scrolls only if the window is too small for all of it.
            head = head.child(scroll(text(self.message.clone()).callout().secondary().balanced()));
        }
        let mut body = column((head.padding((4.0, 6.0, 0.0, 6.0)),));
        if let Some(c) = self.content {
            body = body.child(c);
        }
        let count = buttons.len();
        body = body.child(El::with_children(Buttons { question }, buttons));
        let panel = DialogPanel {
            title: self.title,
            message: self.message,
            width,
            glass,
            has_content,
            buttons: count,
            enter,
            escape: dismissed.clone(),
        };
        El::with_children(panel, vec![body.gap(16.0).items(crate::Align::Stretch).padding(16.0)])
    }
}

/// Buttons next to each other if two of them fit, otherwise one below the other.
struct Buttons {
    /// The title and what the buttons say.
    question: Vec<String>,
}
#[derive(Default)]
struct ButtonsState {
    side_by_side: bool,
    question: Vec<String>,
}
impl<S: 'static> Widget<S> for Buttons {
    type State = ButtonsState;
    fn env(&self, env: &mut Env) {
        env.size = ControlSize::Large;
    }
    fn layout(&mut self, st: &mut ButtonsState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        const GAP: f32 = 8.0;
        if st.question != self.question {
            st.question.clone_from(&self.question);
            // A press is an answer to the question that was there when it began.
            let pressed = cx.core.capture;
            cx.core.not_meant |= pressed.is_some_and(|p| cx.children.iter().any(|c| c.find(p).is_some()));
        }
        let n = cx.child_count();
        let w = c.max.w;
        let half = (w - GAP) / 2.0;
        let fits = n == 2 && (0..n).all(|i| cx.layout_child(i, Constraints::UNBOUNDED).w <= half);
        st.side_by_side = fits;
        let mut y = 0.0;
        for i in 0..n {
            let width = if fits { half } else { w };
            let h = cx.layout_child(i, Constraints::new(size(width, 0.0), size(width, f32::INFINITY))).h;
            if fits {
                // The most important one goes to the trailing side.
                cx.place_child(i, pt((n - 1 - i) as f32 * (half + GAP), 0.0));
                y = h + GAP;
            } else {
                cx.place_child(i, pt(0.0, y));
                y += h + GAP;
            }
        }
        c.clamp(size(w, (y - GAP).max(0.0)))
    }
    fn event(&mut self, st: &mut ButtonsState, cx: &mut EventCx<S>, e: &Event) {
        let Event::KeyDown(k) = e else { return };
        // The first one is on the trailing side or at the top.
        let (first, last) = match st.side_by_side {
            true => (NamedKey::ArrowRight, NamedKey::ArrowLeft),
            false => (NamedKey::ArrowUp, NamedKey::ArrowDown),
        };
        let at = cx.core.focus.and_then(|f| cx.children.iter().position(|c| c.find(f).is_some()));
        let to = match at {
            Some(i) if k.is(first) => i.saturating_sub(1),
            Some(i) if k.is(last) => (i + 1).min(cx.child_count() - 1),
            _ => return,
        };
        cx.stop();
        cx.focus_child(to);
    }
}

struct DialogPanel<S: 'static> {
    title: String,
    message: String,
    width: f32,
    /// Off when the panel is part of a popover.
    glass: bool,
    has_content: bool,
    buttons: usize,
    enter: Option<Action<S>>,
    escape: Action<S>,
}
impl<S: 'static> Widget<S> for DialogPanel<S> {
    type State = ();
    fn env(&self, env: &mut Env) {
        on_new_surface(env);
        env.size = ControlSize::Regular;
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let w = self.width.min(c.max.w);
        c.clamp(cx.layout_child(0, Constraints::new(size(w, 0.0), size(w, c.max.h))))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        if self.glass {
            let (r, glass) = (cx.bounds(), cx.theme().glass_panel);
            cx.scene.glass(Glass::new(r, 28.0, glass));
        }
        cx.paint_children();
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::KeyDown(k) if k.is(NamedKey::Enter) && !k.repeat => {
                if let Some(a) = &self.enter {
                    cx.emit(a);
                }
            }
            Event::KeyDown(k) if k.is(NamedKey::Escape) => cx.emit(&self.escape),
            // From the dialog itself, the arrow keys go to the button that is safe to press.
            Event::KeyDown(k) if cx.is_focused() && k.is_arrow() => {
                let mut stops = Vec::new();
                cx.children[0].focus_order(None, &mut stops);
                let first = stops.len() - self.buttons;
                let safe = if self.enter.is_some() { first } else { stops.len() - 1 };
                cx.core.set_focus(Some(stops[safe]), true);
            }
            Event::PointerDown(_) => {}
            _ => return,
        }
        cx.stop();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::AlertDialog, self.title.clone());
        n.set_description(self.message.clone());
        n.set_modal();
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    /// Focus rests on the dialog itself, so that Enter means the default button. With
    /// custom content it starts there instead.
    fn focusable(&self) -> bool {
        !self.has_content
    }
}

// ---- tooltip -------------------------------------------------------------------

thread_local! {
    /// When a tooltip was last visible. Its neighbours then appear without a delay.
    static LAST_TIP: Cell<f64> = const { Cell::new(f64::NEG_INFINITY) };
}

/// Behind [`View::tooltip`].
pub(crate) struct Tooltip {
    text: String,
    shortcut: Option<Shortcut>,
    /// It comes with a control, and the app may have said something better around that.
    fallback: bool,
}
impl Tooltip {
    pub fn new(text: String) -> Self {
        Tooltip { text, shortcut: None, fallback: false }
    }
    /// What a control says about itself.
    pub fn fallback(text: String, shortcut: Option<Shortcut>) -> Self {
        Tooltip { text, shortcut, fallback: true }
    }
}
#[derive(Default)]
pub(crate) struct TooltipState {
    entered: f64,
    due: Option<f64>,
    shown: bool,
}
impl<S: 'static> Widget<S> for Tooltip {
    type State = TooltipState;
    fn env(&self, env: &mut Env) {
        env.explained |= !self.fallback;
    }
    fn build(&mut self, st: &mut TooltipState, cx: &mut BuildCx<S>) {
        let silent = self.fallback && cx.env().explained || self.text.is_empty() && self.shortcut.is_none();
        if st.shown && !silent {
            let tip =
                Tip { text: self.text.clone(), keys: self.shortcut.as_ref().map_or(String::new(), Shortcut::label) };
            let below = Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Center, gap: 7.0 };
            let o = Overlay::new(tip.el()).placement(below).transition(Transition::Fade);
            cx.overlay(o.modal(false).dismissable(false).take_focus(false));
        }
    }
    fn paint(&mut self, st: &mut TooltipState, cx: &mut PaintCx<S>) {
        let now = cx.now();
        // Any press or key means that the user already knows what to do.
        if cx.core.last_press >= st.entered && (st.shown || st.due.is_some()) {
            st.due = None;
            if std::mem::take(&mut st.shown) {
                cx.request_rebuild();
            }
        }
        match st.due {
            Some(t) if now >= t => {
                (st.due, st.shown) = (None, true);
                cx.request_rebuild();
            }
            Some(t) => cx.wake_after(t - now),
            None => {}
        }
        cx.paint_children();
    }
    fn event(&mut self, st: &mut TooltipState, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerEnter => {
                let recent = cx.now() - LAST_TIP.get() < 0.4;
                st.entered = cx.now();
                st.due = Some(cx.now() + if recent { 0.0 } else { 0.6 });
                cx.request_frame();
            }
            Event::PointerLeave => {
                st.due = None;
                if std::mem::take(&mut st.shown) {
                    LAST_TIP.set(cx.now());
                    cx.request_rebuild();
                }
            }
            _ => {}
        }
    }
    fn access(&self, _: &TooltipState, cx: &AccessCx) -> Option<accesskit::Node> {
        cx.describe(&self.text);
        None
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// The bubble. It is not hit by the pointer and cannot take focus.
struct Tip {
    text: String,
    /// The keys that do the same.
    keys: String,
}
impl_view!(Tip);
impl Tip {
    fn font(env: &Env) -> TextStyle {
        env.theme.typography.footnote.clone().weight(450.0)
    }
    fn options(wrap: f32) -> TextOptions {
        TextOptions { balance: true, ..TextOptions::width(wrap) }
    }
}
impl<S: 'static> Widget<S> for Tip {
    type State = f32;
    fn env(&self, env: &mut Env) {
        on_new_surface(env);
    }
    fn layout(&mut self, wrap: &mut f32, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        *wrap = (c.max.w - 20.0).clamp(0.0, 260.0);
        let font = Self::font(cx.env());
        let keys = cx.text(&self.keys, &font, TextOptions::default()).size();
        let s = cx.text(&self.text, &font, Self::options(*wrap)).size();
        let gap = if self.text.is_empty() || self.keys.is_empty() { 0.0 } else { 10.0 };
        c.clamp(size(s.w.ceil() + gap + keys.w.ceil() + 20.0, s.h.max(keys.h).ceil() + 11.0))
    }
    fn paint(&mut self, wrap: &mut f32, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        cx.scene.glass(Glass::new(r, 10f32.min(r.h / 2.0), env.theme.glass_bubble()));
        let l = cx.text(&self.text, &Self::font(&env), Self::options(*wrap));
        cx.scene.text(&l, pt(r.x + 10.0, r.center().y - l.size().h / 2.0), env.label());
        let keys = cx.text(&self.keys, &Self::font(&env), TextOptions::default());
        let at = pt(r.right() - 10.0 - keys.size().w, r.center().y - keys.size().h / 2.0);
        cx.scene.text(&keys, at, env.theme.colors.secondary_label);
    }
    fn access(&self, _: &f32, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::Tooltip, self.text.clone());
        if !self.keys.is_empty() {
            n.set_keyboard_shortcut(self.keys.clone());
        }
        Some(n)
    }
}
