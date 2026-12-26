//! Toasts: short messages that appear at the edge of the window and leave by themselves.

use std::fmt;
use std::rc::Rc;

use accesskit::{Live, Role};

use super::menu::on_new_surface;
use super::scroll::{Trace, rubber, unrubber};
use crate::el::FAINT;
use crate::words::tr;
use crate::{
    AccessCx, Action, Align, Animated, BuildCx, Color, Constraints, ControlSize, Cx, Edge, El, Env, Event, EventCx,
    Glass, Icon, Key, LayoutCx, Modifiers, Overlay, PaintCx, Placement, Point, PointerButton, Shortcut, Size, Spring,
    Theme, Transition, View, WheelPhase, Widget, button, column, icon, icon_button, icons, impl_view, pt, row, size,
    text,
};

/// Toasts on screen at the same time. Others wait for their turn.
const VISIBLE: usize = 3;
const GAP: f32 = 8.0;
/// Distance to the edge of the window.
const MARGIN: f32 = 16.0;

/// What a toast is about, which decides its icon and how urgently it is announced.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastKind {
    #[default]
    Plain,
    Info,
    Success,
    Warning,
    Error,
}
impl ToastKind {
    fn icon(self) -> Option<Icon> {
        Some(match self {
            ToastKind::Plain => return None,
            ToastKind::Info => icons::INFO,
            ToastKind::Success => icons::CIRCLE_CHECK,
            ToastKind::Warning => icons::TRIANGLE_EXCLAMATION_POINT,
            ToastKind::Error => icons::OCTAGON_EXCLAMATION_POINT,
        })
    }
    fn color(self, t: &Theme) -> Color {
        let k = &t.colors;
        t.mark_color(match self {
            ToastKind::Plain => k.label,
            ToastKind::Info => k.accent,
            ToastKind::Success => k.green,
            ToastKind::Warning => k.orange,
            ToastKind::Error => k.red,
        })
    }
}

/// Identifies a toast, to change or remove it later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ToastId(u64);

/// A short message. Create one with [`toast`] and show it with [`Toasts::push`].
#[must_use]
pub struct Toast<S: 'static> {
    title: String,
    message: String,
    kind: ToastKind,
    icon: Option<Icon>,
    action: Option<(String, Action<S>)>,
    undo: Option<Action<S>>,
    /// `None` until dismissed.
    seconds: Option<f64>,
}
/// A message to show with [`Toasts::push`].
///
/// ```
/// # use liquid_rust::*;
/// # struct App { toasts: Toasts<App> }
/// # impl App { fn undo(&mut self) {} }
/// # fn delete(app: &mut App, _: &mut Cx) {
/// app.toasts.push(toast("Photo deleted").icon(icons::TRASH).undo(|app: &mut App, _| app.undo()));
/// # }
/// ```
pub fn toast<S: 'static>(title: impl Into<String>) -> Toast<S> {
    Toast {
        title: title.into(),
        message: String::new(),
        kind: ToastKind::Plain,
        icon: None,
        action: None,
        undo: None,
        seconds: Some(4.0),
    }
}
impl<S: 'static> Toast<S> {
    /// A second, quieter line.
    pub fn message(mut self, m: impl Into<String>) -> Self {
        self.message = m.into();
        self
    }
    /// What the toast is about, which decides its icon.
    pub fn kind(mut self, k: ToastKind) -> Self {
        self.kind = k;
        self
    }
    /// Replaces the icon of the [`ToastKind`].
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    /// Adds a button. The toast closes when it is pressed, and stays a little longer
    /// to leave time for that.
    pub fn action(mut self, label: impl Into<String>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.action = Some((label.into(), Rc::new(f)));
        self.seconds = self.seconds.map(|s| s.max(7.0));
        self
    }
    /// Adds a button that takes back what the toast is about. Ctrl+Z (⌘Z on a Mac) does the
    /// same, also when the toast is long gone, and then goes on with the ones before it.
    ///
    /// `f` has to bring its own copy of what is to be restored. Apps that record every change
    /// in a [`History`](crate::History) have a shortcut for that already, and use
    /// [`action`](Toast::action).
    pub fn undo(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        self.undo = Some(Rc::new(f));
        self.seconds = self.seconds.map(|s| s.max(7.0));
        self
    }
    /// How long the toast stays. The default is 4 seconds, or 7 with a button.
    pub fn seconds(mut self, s: f64) -> Self {
        self.seconds = Some(if s.is_finite() { s.max(0.0) } else { 4.0 });
        self
    }
    /// Stays until it is dismissed by the user or the app, for work in progress.
    pub fn persistent(mut self) -> Self {
        self.seconds = None;
        self
    }
}
impl<S: 'static> From<&str> for Toast<S> {
    fn from(t: &str) -> Self {
        toast(t)
    }
}
impl<S: 'static> From<String> for Toast<S> {
    fn from(t: String) -> Self {
        toast(t)
    }
}

/// The toasts of an app, oldest first. Keep one in the app's state and show it with
/// [`toasts`].
pub struct Toasts<S: 'static> {
    list: Vec<(ToastId, Rc<Toast<S>>)>,
    next: u64,
    /// What can be taken back, the last at the end. The toasts themselves may be gone.
    undo: Vec<(ToastId, Action<S>)>,
}
/// Nobody remembers what they did before that.
const MOST_UNDO: usize = 50;
impl<S: 'static> Default for Toasts<S> {
    fn default() -> Self {
        Toasts { list: Vec::new(), next: 0, undo: Vec::new() }
    }
}
impl<S: 'static> Clone for Toasts<S> {
    fn clone(&self) -> Self {
        Toasts { list: self.list.clone(), next: self.next, undo: self.undo.clone() }
    }
}
impl<S: 'static> fmt::Debug for Toasts<S> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_list().entries(self.list.iter().map(|(_, t)| &t.title)).finish()
    }
}
impl<S: 'static> Toasts<S> {
    /// Shows a toast, after others if there are many. Strings can be used directly.
    pub fn push(&mut self, t: impl Into<Toast<S>>) -> ToastId {
        let id = ToastId(self.next);
        self.next += 1;
        self.update(id, t);
        id
    }
    /// Replaces the contents of a toast, for example when a task has finished, and
    /// starts its time anew. Shows it again if it is gone.
    pub fn update(&mut self, id: ToastId, t: impl Into<Toast<S>>) {
        let t = Rc::new(t.into());
        self.undo.retain(|u| u.0 != id);
        if let Some(f) = &t.undo {
            self.undo.push((id, f.clone()));
            let old = self.undo.len().saturating_sub(MOST_UNDO);
            self.undo.drain(..old);
        }
        match self.list.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.1 = t,
            None => self.list.push((id, t)),
        }
    }
    /// Takes a toast away, if it is still there.
    pub fn dismiss(&mut self, id: ToastId) {
        self.list.retain(|t| t.0 != id);
    }
    /// Removes them all, and forgets what could be undone.
    pub fn clear(&mut self) {
        self.list.clear();
        self.undo.clear();
    }
    /// How many toasts there are, with those that wait for their turn.
    pub fn len(&self) -> usize {
        self.list.len()
    }
    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

type Access<S> = Rc<dyn Fn(&mut S) -> &mut Toasts<S>>;

/// Takes back what toast `id` is about, or the last thing that can be.
fn undo<S: 'static>(access: &Access<S>, id: Option<ToastId>) -> Action<S> {
    let access = access.clone();
    Rc::new(move |s, cx| {
        let toasts = access(s);
        let i = id.map_or(toasts.undo.len().checked_sub(1), |id| toasts.undo.iter().position(|u| u.0 == id));
        if let Some((id, f)) = i.map(|i| toasts.undo.remove(i)) {
            toasts.dismiss(id);
            f(s, cx);
        }
    })
}

/// Shows the app's [`Toasts`] above everything else. Create one with [`toasts`].
#[must_use]
pub struct ToastHost<S: 'static> {
    items: Vec<(ToastId, Rc<Toast<S>>)>,
    can_undo: bool,
    access: Access<S>,
    edge: Edge,
}
/// Place this once, as the last of the [`layers`](crate::layers) of the window. The
/// second argument tells it how to reach the toasts to remove them.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { toasts: Toasts<App> }
/// # fn page(_: &App) -> El<App> { spacer() }
/// # fn view(app: &App) -> impl View<App> {
/// layers((page(app), toasts(&app.toasts, |app| &mut app.toasts)))
/// # }
/// ```
pub fn toasts<S: 'static>(list: &Toasts<S>, access: impl Fn(&mut S) -> &mut Toasts<S> + 'static) -> ToastHost<S> {
    ToastHost {
        items: list.list.iter().take(VISIBLE).cloned().collect(),
        can_undo: !list.undo.is_empty(),
        access: Rc::new(access),
        edge: Edge::Bottom,
    }
}
impl_view!(ToastHost<S>);
impl<S: 'static> ToastHost<S> {
    /// Shows toasts at the top of the window instead of the bottom.
    pub fn top(mut self) -> Self {
        self.edge = Edge::Top;
        self
    }
}
impl<S: 'static> Widget<S> for ToastHost<S> {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        if self.can_undo {
            let keys = Shortcut { key: Key::Character("z".into()), mods: Modifiers::COMMAND };
            cx.shortcut(keys, undo(&self.access, None));
        }
        // Declared even when empty, so that the last toast can animate out.
        let pile = Pile { items: std::mem::take(&mut self.items), access: self.access.clone(), edge: self.edge };
        let mut o = Overlay::new(El::new(pile))
            .placement(Placement::Edge(self.edge, MARGIN))
            .transition(Transition::None)
            .modal(false)
            .dismissable(false)
            .take_focus(false);
        o.above_tabs = true;
        cx.overlay(o);
    }
}

/// How far a toast can be pulled into the window.
const INWARD: f32 = 30.0;

/// The toasts on screen, newest next to the edge.
struct Pile<S: 'static> {
    items: Vec<(ToastId, Rc<Toast<S>>)>,
    access: Access<S>,
    edge: Edge,
}
struct PileState<S: 'static> {
    slots: Vec<Slot<S>>,
    drag: Option<Swipe>,
}
impl<S: 'static> Default for PileState<S> {
    fn default() -> Self {
        PileState { slots: Vec::new(), drag: None }
    }
}
/// A toast being dragged.
struct Swipe {
    slot: usize,
    /// Where the finger would be if the toast were in its place.
    from: Point,
    at: Point,
    trace: Trace,
}
struct Slot<S: 'static> {
    id: ToastId,
    toast: Rc<Toast<S>>,
    leaving: bool,
    /// Seconds until it leaves by itself, and when that was last updated.
    left: f64,
    counted: Option<f64>,
    height: f32,
    /// Distance to the edge that toasts come from.
    target: f32,
    at: Animated<f32>,
    /// From 0, beyond the edge, to 1 as it comes in.
    rise: Animated<f32>,
    /// From 1 to 0 as it leaves.
    show: Animated<f32>,
    pull: Animated<Point>,
    /// Where it goes after the user threw it away, relative to its place.
    thrown: Option<Point>,
}

impl<S: 'static> Slot<S> {
    fn is_gone(&self) -> bool {
        self.leaving && self.show.value() <= 0.0
    }
}

impl<S: 'static> Pile<S> {
    fn remover(&self, id: ToastId) -> Action<S> {
        let access = self.access.clone();
        Rc::new(move |s, _| access(s).dismiss(id))
    }
    /// Lets time pass for every toast unless the user is busy with one.
    fn count_down(&self, st: &mut PileState<S>, cx: &mut PaintCx<S>) {
        let now = cx.now();
        let focused = cx.core.focus.is_some_and(|f| cx.children.iter().any(|c| c.find(f).is_some()));
        let paused = cx.is_hovered() || focused || st.drag.is_some();
        let mut next = f64::INFINITY;
        for s in st.slots.iter_mut().filter(|s| !s.leaving && s.left.is_finite()) {
            if let Some(t) = s.counted {
                s.left -= now - t;
            }
            s.counted = (!paused).then_some(now);
            if paused {
                // Never vanishes right under the pointer that just left.
                s.left = s.left.max(1.5);
                continue;
            }
            if s.left <= 0.0 {
                s.left = f64::INFINITY;
                let remove = self.remover(s.id);
                cx.cx().after(0.0, move |s: &mut S, cx| remove(s, cx));
            } else {
                next = next.min(s.left);
            }
        }
        if next.is_finite() {
            cx.wake_after(next);
        }
    }
}
impl<S: 'static> Widget<S> for Pile<S> {
    type State = PileState<S>;
    fn build(&mut self, st: &mut PileState<S>, cx: &mut BuildCx<S>) {
        let dragged = st.drag.as_ref().and_then(|d| st.slots.get(d.slot)).map(|s| s.id);
        st.slots.retain(|s| !s.is_gone());
        for s in &mut st.slots {
            let new = self.items.iter().find(|i| i.0 == s.id);
            s.leaving = new.is_none();
            if let Some((_, t)) = new.filter(|n| !Rc::ptr_eq(&n.1, &s.toast)) {
                s.toast = t.clone();
                (s.left, s.counted) = (t.seconds.unwrap_or(f64::INFINITY), None);
            }
        }
        for (id, t) in &self.items {
            if st.slots.iter().all(|s| s.id != *id) {
                st.slots.push(Slot {
                    id: *id,
                    toast: t.clone(),
                    leaving: false,
                    left: t.seconds.unwrap_or(f64::INFINITY),
                    counted: None,
                    height: 0.0,
                    target: 0.0,
                    at: Animated::default(),
                    rise: Animated::new(0.0),
                    show: Animated::new(1.0),
                    pull: Animated::new(Point::ZERO),
                    thrown: None,
                });
            }
        }
        if let Some(d) = &mut st.drag {
            match st.slots.iter().position(|s| Some(s.id) == dragged && !s.leaving) {
                Some(i) => d.slot = i,
                None => st.drag = None,
            }
        }
        for s in &st.slots {
            let content = s.toast.content(self.remover(s.id), undo(&self.access, Some(s.id)), cx.theme());
            let card = Card { toast: s.toast.clone(), leaving: s.leaving };
            cx.children.push(El::with_children(card, vec![content]).key(s.id.0));
        }
    }
    fn layout(&mut self, st: &mut PileState<S>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let most = Constraints::up_to(size(c.max.w.min(440.0), c.max.h));
        let mut w = 0f32;
        for i in 0..cx.child_count() {
            w = w.max(cx.layout_child(i, most).w);
        }
        let mut y = 0.0;
        for (i, s) in st.slots.iter_mut().enumerate().rev() {
            s.height = cx.child_size(i).h;
            if !s.leaving {
                s.target = y;
                y += s.height + GAP;
            }
        }
        // An even width keeps the middle in place, whatever comes and goes.
        let own = size((w / 2.0).ceil() * 2.0, (y - GAP).max(0.0));
        for (i, s) in st.slots.iter().enumerate() {
            let top = if self.edge == Edge::Top { s.target } else { own.h - s.target - s.height };
            cx.place_child(i, pt(((own.w - cx.child_size(i).w) / 2.0).round(), top));
        }
        own
    }
    fn paint(&mut self, st: &mut PileState<S>, cx: &mut PaintCx<S>) {
        self.count_down(st, cx);
        let own = cx.bounds();
        let (dragged, outward) = (st.drag.as_ref().map(|d| d.slot), if self.edge == Edge::Top { -1.0 } else { 1.0 });
        for (i, s) in st.slots.iter_mut().enumerate() {
            let still = cx.reduces_motion();
            let at = cx.animate(&mut s.at, s.target, Spring::SNAPPY);
            let rise = cx.fade(&mut s.rise, 1.0, Spring::SNAPPY);
            let show = cx.fade(&mut s.show, if s.leaving { 0.0 } else { 1.0 }, Spring::FADE);
            if dragged != Some(i) {
                // It keeps the speed at which the finger let go, back or away.
                let to = s.thrown.filter(|_| s.leaving).unwrap_or(Point::ZERO);
                cx.animate(&mut s.pull, to, if s.leaving { Spring::SMOOTH } else { Spring::SNAPPY });
            }
            if s.is_gone() {
                // Drops the element for good.
                cx.request_rebuild();
                continue;
            }
            let card = cx.child_bounds(i).size();
            let at = s.target + cx.to_pixels(at - s.target);
            let top = if outward < 0.0 { at } else { own.h - at - s.height };
            // New ones rise from the edge. They leave in the direction they were thrown, or
            // shrink away.
            let shift = if still { 0.0 } else { outward * (1.0 - rise) * (s.height + MARGIN) };
            let scale = if still || s.thrown.is_some() { 1.0 } else { 0.85 + 0.15 * show };
            let pull = pt(cx.to_pixels(s.pull.value().x), cx.to_pixels(s.pull.value().y));
            // Presses have to find it where it is seen, or a new one takes those for the one that
            // still is where it is going to.
            cx.place_child(i, pt(((own.w - card.w) / 2.0).round(), top + cx.to_pixels(shift)) + pull);
            cx.scene.push_transform(scale, cx.child_bounds(i).center(), Point::ZERO);
            cx.scene.push_appearance(show.clamp(0.0, 1.0) * rise.clamp(0.0, 1.0));
            // What appears is fainter than that at first.
            cx.children[i].node.faint = rise < 3.0 * FAINT;
            cx.paint_child(i);
            cx.scene.pop_opacity();
            cx.scene.pop_transform();
        }
    }
    fn event(&mut self, st: &mut PileState<S>, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) => {
                cx.stop();
                if p.button == PointerButton::Primary && self.grab(st, cx, p.pos) {
                    cx.lock_pointer();
                }
            }
            Event::PointerMove(p) if cx.has_pointer() => self.pull(st, cx, |_| p.pos),
            Event::PointerUp(_) => self.let_go(st, cx, true),
            Event::PointerCancel => self.let_go(st, cx, false),
            // Two fingers on a trackpad push a toast aside. Up and down scrolls what is behind.
            Event::Wheel(w) if w.precise && w.phase == WheelPhase::Began => {
                if w.delta.x.abs() > w.delta.y.abs() && self.grab(st, cx, w.pos) {
                    cx.stop();
                }
            }
            Event::Wheel(w) if w.precise && st.drag.is_some() => {
                cx.stop();
                match w.phase {
                    WheelPhase::Ended => self.let_go(st, cx, true),
                    _ => self.pull(st, cx, |at| at + pt(w.delta.x, 0.0)),
                }
            }
            _ => {}
        }
    }
}
impl<S: 'static> Pile<S> {
    fn outward(&self) -> f32 {
        if self.edge == Edge::Top { -1.0 } else { 1.0 }
    }
    /// Takes hold of the toast at a position. Returns whether there is one.
    fn grab(&self, st: &mut PileState<S>, cx: &mut EventCx<S>, at: Point) -> bool {
        let Some(slot) = (0..cx.child_count()).find(|i| cx.child_bounds(*i).contains(at)) else { return false };
        let mut pull = st.slots[slot].pull.value();
        if pull.y * self.outward() < 0.0 {
            pull.y = unrubber(pull.y, INWARD);
        }
        st.drag = Some(Swipe { slot, from: at - pull, at, trace: Trace::new(at, cx.now()) });
        true
    }
    /// Moves the toast. `to` turns the last position of the pointer into the new one.
    fn pull(&self, st: &mut PileState<S>, cx: &mut EventCx<S>, to: impl FnOnce(Point) -> Point) {
        let Some(d) = &mut st.drag else { return };
        d.at = to(d.at);
        d.trace.add(d.at, cx.now());
        let mut pull = d.at - d.from;
        // It resists being pulled into the window.
        if pull.y * self.outward() < 0.0 {
            pull.y = rubber(pull.y, INWARD);
        }
        st.slots[d.slot].pull.snap(pull);
        cx.request_frame();
    }
    fn let_go(&self, st: &mut PileState<S>, cx: &mut EventCx<S>, may_leave: bool) {
        let Some(d) = st.drag.take() else { return };
        cx.request_frame();
        let velocity = d.trace.velocity(cx.now());
        let to = d.at - d.from + velocity * 0.12;
        let sideways = to.x.abs() > 90.0;
        let s = &mut st.slots[d.slot];
        s.pull.set_velocity(velocity);
        if may_leave && (sideways || to.y * self.outward() > 34.0) {
            let way = if sideways { pt(to.x.signum(), 0.0) } else { pt(0.0, self.outward()) };
            s.thrown = Some(s.pull.value() + way * 260.0);
            let id = s.id;
            cx.emit(&self.remover(id));
        }
    }
}

impl<S: 'static> Toast<S> {
    fn content(&self, remove: Action<S>, undo: Action<S>, theme: &Theme) -> El<S> {
        let mark = self.icon.or(self.kind.icon()).map(|i| {
            let i = icon(i).size(19.0).weight(2.1);
            // Without a kind the icon looks like the text.
            if self.kind == ToastKind::Plain { i } else { i.color(self.kind.color(theme)) }
        });
        let title = text(self.title.clone()).style(theme.typography.body.clone().size(13.5).weight(550.0)).max_lines(2);
        let message = (!self.message.is_empty()).then(|| text(self.message.clone()).callout().secondary().max_lines(3));
        let words = if message.is_some() { column((title, message)).gap(1.0).el() } else { title.el() };
        // The toast itself says this. What announces it would say the parts as well.
        let words = words.ignore_pointer();
        let end = match &self.action {
            Some((label, a)) => {
                let a = a.clone();
                let b = button(label.clone()).bordered().on_press(move |s, cx| {
                    a(s, cx);
                    remove(s, cx);
                });
                Some(b.control_size(ControlSize::Small))
            }
            None if self.undo.is_some() => {
                let b = button(tr("Undo")).bordered().on_press(move |s, cx| undo(s, cx));
                Some(b.control_size(ControlSize::Small))
            }
            None if self.seconds.is_none() => {
                let b = icon_button(icons::X, tr("Dismiss")).on_press(move |s, cx| remove(s, cx));
                Some(b.control_size(ControlSize::Small))
            }
            None => None,
        };
        let right = if end.is_some() { 10.0 } else { 18.0 };
        let mut parts: Vec<El<S>> = Vec::new();
        parts.extend(mark.map(View::el));
        parts.push(words);
        parts.extend(end.map(|e| e.padding((0.0, 0.0, 0.0, 6.0))));
        row(parts).gap(10.0).items(Align::Center).padding((10.0, right, 10.0, 16.0)).min_height(44.0)
    }
}

/// The surface of one toast.
struct Card<S: 'static> {
    toast: Rc<Toast<S>>,
    leaving: bool,
}
impl<S: 'static> Widget<S> for Card<S> {
    type State = ();
    fn env(&self, env: &mut Env) {
        on_new_surface(env);
        env.size = ControlSize::Regular;
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let (r, glass) = (cx.bounds(), cx.theme().glass_bubble());
        cx.scene.glass(Glass::new(r, 24f32.min(r.h / 2.0), glass));
        cx.paint_children();
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        if self.leaving {
            return None;
        }
        let urgent = matches!(self.toast.kind, ToastKind::Warning | ToastKind::Error);
        let t = &self.toast;
        let label = if t.message.is_empty() { t.title.clone() } else { format!("{}. {}", t.title, t.message) };
        let mut n = cx.node(if urgent { Role::Alert } else { Role::Status }, label);
        n.set_live(if urgent { Live::Assertive } else { Live::Polite });
        Some(n)
    }
    fn hit_test(&self) -> bool {
        !self.leaving
    }
    fn inert(&self) -> bool {
        self.leaving
    }
}
