//! The element tree: [`El`], the [`Widget`] trait and the contexts passed to it.

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use foldhash::{HashMap, HashSet};

use crate::core::{Core, Cx, Wishes};
use crate::event::{Cursor, Event, KeyEvent, Shortcut};
use crate::overlay::{Overlay, key_of};
use crate::widgets::drag::Part;
use crate::widgets::menu::Menus;
use crate::{
    Animatable, Animated, Color, Env, Point, Rect, Scene, Size, Spring, TextLayout, TextOptions, TextStyle, Theme, size,
};

/// A callback that may change the app's state. The interface is rebuilt afterwards.
pub type Action<S> = Rc<dyn Fn(&mut S, &mut Cx)>;
/// A callback that receives a new value.
pub type OnChange<S, T> = Rc<dyn Fn(&mut S, T, &mut Cx)>;

/// Identifies an element across rebuilds. It depends on the element's position among
/// its siblings, or on its key if it has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);
impl Id {
    pub(crate) fn child(self, k: impl Hash) -> Id {
        // Zero is reserved for "no element".
        Id(key_of((self.0, k)).max(1))
    }
}

/// The smallest and largest size an element may take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constraints {
    /// The element may not be smaller than this.
    pub min: Size,
    /// The element may not be larger than this. Infinite inside scroll views.
    pub max: Size,
}
impl Constraints {
    /// Any size will do.
    pub const UNBOUNDED: Constraints = Constraints { min: Size::ZERO, max: size(f32::INFINITY, f32::INFINITY) };
    /// Sizes from `min` to `max`.
    pub fn new(min: Size, max: Size) -> Self {
        Constraints { min, max }
    }
    /// Exactly `s`.
    pub fn tight(s: Size) -> Self {
        Constraints { min: s, max: s }
    }
    /// Anything up to `s`.
    pub fn up_to(s: Size) -> Self {
        Constraints { min: Size::ZERO, max: s }
    }
    /// Drops the minimum.
    pub fn loose(self) -> Self {
        Constraints { min: Size::ZERO, ..self }
    }
    /// The size closest to `s` that is allowed.
    pub fn clamp(&self, s: Size) -> Size {
        s.min(self.max).max(self.min)
    }
    /// Removes `w` and `h` from the available space.
    pub fn shrink(&self, w: f32, h: f32) -> Self {
        let f = |s: Size| size((s.w - w).max(0.0), (s.h - h).max(0.0));
        Constraints { min: f(self.min), max: f(self.max) }
    }
    /// The largest size, or `fallback` in directions without a limit.
    pub fn biggest_or(&self, fallback: Size) -> Size {
        size(
            if self.max.w.is_finite() { self.max.w } else { fallback.w.max(self.min.w) },
            if self.max.h.is_finite() { self.max.h } else { fallback.h.max(self.min.h) },
        )
    }
}

/// The behaviour and look of one element.
///
/// A widget value is created afresh whenever the interface is rebuilt. Anything that
/// must survive, such as animation progress or a scroll position, belongs in
/// [`Widget::State`], which the framework keeps for as long as the element exists.
///
/// All methods have defaults, so a widget only implements what it needs:
///
/// 1. [`env`](Widget::env) adjusts what descendants inherit.
/// 2. [`build`](Widget::build) adds children and declares overlays.
/// 3. [`layout`](Widget::layout) sizes and places children.
/// 4. [`paint`](Widget::paint) draws, and runs for every frame while something of the element
///    can be seen.
/// 5. [`event`](Widget::event) reacts to input.
/// 6. [`access`](Widget::access) describes the widget to screen readers.
#[allow(unused_variables)]
pub trait Widget<S: 'static>: 'static {
    /// What lasts from one description of the interface to the next, such as animations.
    type State: Default + 'static;

    /// Changes what descendants inherit, such as the tint or the font.
    fn env(&self, env: &mut Env) {}
    /// Adds children and overlays after each run of the view function.
    fn build(&mut self, st: &mut Self::State, cx: &mut BuildCx<'_, S>) {}
    /// The default stacks all children on top of each other.
    fn layout(&mut self, st: &mut Self::State, cx: &mut LayoutCx<'_, S>, c: Constraints) -> Size {
        cx.layout_stacked(c)
    }
    /// Draws the widget. The default draws only the children.
    fn paint(&mut self, st: &mut Self::State, cx: &mut PaintCx<'_, S>) {
        cx.paint_children();
    }
    /// Events go to the innermost widget first and bubble up until one calls
    /// [`EventCx::stop`].
    fn event(&mut self, st: &mut Self::State, cx: &mut EventCx<'_, S>, e: &Event) {}
    /// Return a node to make the widget visible to assistive technology. Its bounds
    /// and children are filled in by the framework.
    fn access(&self, st: &Self::State, cx: &AccessCx<'_>) -> Option<accesskit::Node> {
        None
    }
    /// Whether the pointer hits the widget itself instead of passing through to what
    /// lies beneath. Containers normally let it pass.
    fn hit_test(&self) -> bool {
        false
    }
    /// Like [`hit_test`](Widget::hit_test), but for fingers. Lets areas that only exist
    /// for swiping stay out of the way of the mouse.
    fn hit_test_touch(&self) -> bool {
        self.hit_test()
    }
    /// Whether the Tab key can move focus here. Disabled widgets are always skipped.
    fn focusable(&self) -> bool {
        false
    }
    /// Whether the Tab key can move focus here if it finds nothing inside. For areas that
    /// scroll, whose content would otherwise be out of reach of the keyboard.
    fn focusable_alone(&self, st: &Self::State, env: &Env) -> bool {
        false
    }
    /// Whether the pointer cannot reach children outside this widget's bounds.
    fn clips(&self) -> bool {
        false
    }
    /// Whether it is small glass that turns light over something bright, and dark over
    /// something dark. While it is drawn, it then has the theme for the side that it is on, and
    /// so has everything inside. On other glass it never does.
    fn adapts(&self) -> bool {
        false
    }
    /// Whether children are hidden from input and assistive technology.
    fn inert(&self) -> bool {
        false
    }
    /// The child where reading and the Tab key start, going round to the ones before it at
    /// the end. For bars that are painted above the content but come first in reading.
    fn first_read(&self) -> usize {
        0
    }
    /// Whether child `i` is a part of the window that F6 goes to as a whole, such as a sidebar,
    /// a toolbar or a page.
    fn pane(&self, i: usize) -> bool {
        false
    }
    /// Whether the arrow keys go through results here. The Down key in a search field before
    /// it then goes on with the first one, as in lists.
    fn follows_search(&self) -> bool {
        false
    }
    /// The cursor to show over the widget.
    fn cursor(&self, st: &Self::State) -> Option<Cursor> {
        None
    }
    /// Whether content goes on moving by itself after a gesture, as in
    /// [`ScrollState::is_coasting`](crate::ScrollState::is_coasting). A finger that comes down
    /// on it only stops it, and does not press what happens to be there.
    fn is_coasting(&self, st: &Self::State) -> bool {
        false
    }
    /// What stands for the widget in a menu, for toolbars that have no room for it.
    fn menu_item(&self) -> Option<crate::MenuItem<S>> {
        None
    }
    /// The menus of the app, for the bar at the top of the screen on macOS.
    #[doc(hidden)]
    fn menus(&self) -> Option<Rc<Menus<S>>> {
        None
    }
}

/// Object-safe side of [`Widget`], bundled with its state.
pub(crate) trait AnyWidget<S: 'static> {
    fn state_type(&self) -> TypeId;
    fn take_state(&mut self) -> Option<Box<dyn Any>>;
    fn set_state(&mut self, s: Option<Box<dyn Any>>);
    fn env(&self, env: &mut Env);
    fn build(&mut self, cx: &mut BuildCx<'_, S>);
    fn layout(&mut self, cx: &mut LayoutCx<'_, S>, c: Constraints) -> Size;
    fn paint(&mut self, cx: &mut PaintCx<'_, S>);
    fn event(&mut self, cx: &mut EventCx<'_, S>, e: &Event);
    fn access(&self, cx: &AccessCx<'_>) -> Option<accesskit::Node>;
    fn hit_test(&self, touch: bool) -> bool;
    fn focusable(&self) -> bool;
    fn focusable_alone(&self, env: &Env) -> bool;
    fn clips(&self) -> bool;
    fn adapts(&self) -> bool;
    fn inert(&self) -> bool;
    fn first_read(&self) -> usize;
    fn pane(&self, i: usize) -> bool;
    fn follows_search(&self) -> bool;
    fn cursor(&self) -> Option<Cursor>;
    fn is_coasting(&self) -> bool;
    fn menu_item(&self) -> Option<crate::MenuItem<S>>;
    fn menus(&self) -> Option<Rc<Menus<S>>>;
}
struct Holder<S: 'static, W: Widget<S>> {
    w: W,
    st: Box<W::State>,
    _s: std::marker::PhantomData<fn(S)>,
}
impl<S: 'static, W: Widget<S>> AnyWidget<S> for Holder<S, W> {
    fn state_type(&self) -> TypeId {
        TypeId::of::<(W, W::State)>()
    }
    fn take_state(&mut self) -> Option<Box<dyn Any>> {
        // Stateless widgets are common, so avoid a map entry for each of them.
        (size_of::<W::State>() > 0).then(|| std::mem::take(&mut self.st) as Box<dyn Any>)
    }
    fn set_state(&mut self, s: Option<Box<dyn Any>>) {
        if let Some(Ok(s)) = s.map(|s| s.downcast()) {
            self.st = s;
        }
    }
    fn env(&self, env: &mut Env) {
        self.w.env(env)
    }
    fn build(&mut self, cx: &mut BuildCx<'_, S>) {
        self.w.build(&mut self.st, cx)
    }
    fn layout(&mut self, cx: &mut LayoutCx<'_, S>, c: Constraints) -> Size {
        self.w.layout(&mut self.st, cx, c)
    }
    fn paint(&mut self, cx: &mut PaintCx<'_, S>) {
        self.w.paint(&mut self.st, cx)
    }
    fn event(&mut self, cx: &mut EventCx<'_, S>, e: &Event) {
        self.w.event(&mut self.st, cx, e)
    }
    fn access(&self, cx: &AccessCx<'_>) -> Option<accesskit::Node> {
        self.w.access(&self.st, cx)
    }
    fn hit_test(&self, touch: bool) -> bool {
        if touch { self.w.hit_test_touch() } else { self.w.hit_test() }
    }
    fn focusable(&self) -> bool {
        self.w.focusable()
    }
    fn focusable_alone(&self, env: &Env) -> bool {
        self.w.focusable_alone(&self.st, env)
    }
    fn clips(&self) -> bool {
        self.w.clips()
    }
    fn adapts(&self) -> bool {
        self.w.adapts()
    }
    fn inert(&self) -> bool {
        self.w.inert()
    }
    fn first_read(&self) -> usize {
        self.w.first_read()
    }
    fn pane(&self, i: usize) -> bool {
        self.w.pane(i)
    }
    fn follows_search(&self) -> bool {
        self.w.follows_search()
    }
    fn menu_item(&self) -> Option<crate::MenuItem<S>> {
        self.w.menu_item()
    }
    fn menus(&self) -> Option<Rc<Menus<S>>> {
        self.w.menus()
    }
    fn cursor(&self) -> Option<Cursor> {
        self.w.cursor(&self.st)
    }
    fn is_coasting(&self) -> bool {
        self.w.is_coasting(&self.st)
    }
}

/// How a child wants to sit across a row or column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// At the top of a row, or at the leading side of a column.
    #[default]
    Start,
    /// In the middle.
    Center,
    /// At the bottom of a row, or at the trailing side of a column.
    End,
    /// Takes the full width of a column or height of a row.
    Stretch,
    /// Lines up first text baselines in a row.
    Baseline,
}

/// Framework bookkeeping for one element.
pub(crate) struct Node {
    pub id: Id,
    pub env: Rc<Env>,
    /// Relative to the parent.
    pub pos: Point,
    /// In window coordinates, updated by layout and paint.
    pub origin: Point,
    pub size: Size,
    pub baseline: Option<f32>,
    pub text_inset: Option<f32>,
    /// The width of the window if left and right are swapped here. `origin` then counts
    /// from the window's right edge. See [`El::attach`].
    pub mirror: Option<f32>,
    /// The width of the window if `mirror` is not what it is in the parent, so that
    /// everything passed between the two has to be converted.
    pub turn: Option<f32>,
    /// How far everything it drew last reaches, relative to where it is, if it would draw the
    /// same again. While that is out of sight, there is no need to paint.
    pub still: Option<Rect>,
    /// It only begins to appear. Nobody means it with a press, but what is seen beneath it.
    pub faint: bool,
    /// Where something is still drawn over it that is on its way out, in the coordinates of its
    /// parent. It can be scrolled there, but not pressed.
    pub covered: Option<Rect>,
}
/// How much of something new there has to be before it can be pressed.
pub(crate) const FAINT: f32 = 0.1;
impl Node {
    /// In the coordinates the widget works with.
    pub fn rect(&self) -> Rect {
        Rect::from_origin_size(self.origin, self.size)
    }
    /// Where the element really is in the window.
    pub fn window_rect(&self) -> Rect {
        self.to_window(self.rect())
    }
    /// Converts between the widget's coordinates and those of the window, both ways.
    pub fn to_window(&self, r: Rect) -> Rect {
        self.mirror.map_or(r, |w| r.mirrored(w))
    }
    /// `parent` is in the parent's coordinates.
    fn place(&mut self, parent: Point) {
        self.origin = parent + self.pos;
        if let Some(w) = self.turn {
            self.origin = self.rect().mirrored(w).origin();
        }
    }
    /// The rectangle in the parent's coordinates.
    fn rect_for_parent(&self) -> Rect {
        self.turn.map_or(self.rect(), |w| self.rect().mirrored(w))
    }
}

/// No element is larger or farther away than this. A size that comes from a division by zero must
/// not make the places of everything else useless, and with them what screen readers are told.
const FAR: f32 = 1.0e9;
/// Makes a coordinate of whatever an app has calculated.
pub(crate) fn within_reach(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(-FAR, FAR) }
}

/// A node of the interface: a widget and its children.
///
/// Elements are cheap descriptions that are thrown away and recreated whenever the
/// app's state changes. Functions return them, so that views of different types become one:
///
/// ```
/// # use liquid_rust::*;
/// struct App { photo: Option<Image> }
///
/// fn preview(app: &App) -> El<App> {
///     match &app.photo {
///         Some(photo) => image(photo.clone()).el(),
///         None => empty_state(icons::IMAGE, "No photo yet").el(),
///     }
/// }
/// ```
///
/// About two hundred can be inside each other. Beyond that, the main thread of Windows, which
/// has the smallest stack, may run out of it. Show what nests without end, such as replies to
/// replies, with an indentation in a flat [`lazy_list`](crate::lazy_list) or an
/// [`outline`](crate::outline).
#[must_use = "it only appears if the view function returns it"]
pub struct El<S: 'static> {
    pub(crate) w: Box<dyn AnyWidget<S>>,
    pub(crate) children: Vec<El<S>>,
    pub(crate) key: Option<u64>,
    pub(crate) flex: f32,
    pub(crate) align: Option<Align>,
    pub(crate) keep: Keep,
    /// Stands for a view that is not there, such as `None`.
    pub(crate) absent: bool,
    /// Adds something to its only child, rather than being a place for children.
    pub(crate) wraps: bool,
    /// Arrow keys bring the focus here from its siblings, and the Tab key passes it by.
    pub(crate) passed: bool,
    /// What it does when views are dragged to others.
    pub(crate) part: Option<Part<S>>,
    /// Its corners, if it has an edge that can be seen.
    pub(crate) shape: Option<crate::Corners>,
    pub(crate) node: Node,
}

/// Whether an element hands its children to the next one with its identity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Keep {
    #[default]
    No,
    /// Without their state, for showing what the app no longer describes. See
    /// [`BuildCx::take_previous`].
    Children,
    /// Just as they are. See [`BuildCx::keep_previous`].
    Whole,
}

/// Where [`States`] holds the children of an element that keeps them.
const KEPT: &str = "kept children";

thread_local! {
    static BLANK: Rc<Env> = Rc::new(Env::new(Rc::new(Theme::light())));
}

impl<S: 'static> El<S> {
    /// An element without children.
    pub fn new<W: Widget<S>>(w: W) -> Self {
        Self::with_children(w, Vec::new())
    }
    /// An element with children, which the widget lays out and paints.
    pub fn with_children<W: Widget<S>>(w: W, children: Vec<El<S>>) -> Self {
        El {
            w: Box::new(Holder { w, st: Default::default(), _s: std::marker::PhantomData }),
            children,
            key: None,
            flex: 0.0,
            align: None,
            keep: Keep::No,
            absent: false,
            wraps: false,
            passed: false,
            part: None,
            shape: None,
            node: Node {
                id: Id(0),
                env: BLANK.with(Rc::clone),
                pos: Point::ZERO,
                origin: Point::ZERO,
                size: Size::ZERO,
                baseline: None,
                text_inset: None,
                mirror: None,
                turn: None,
                still: None,
                faint: false,
                covered: None,
            },
        }
    }
    /// Moves the state of this subtree into `out` before the elements are dropped.
    pub(crate) fn collect_states(&mut self, out: &mut States) {
        if let Some(s) = self.w.take_state() {
            out.insert(self.node.id, s);
        }
        if self.keep != Keep::Whole {
            for c in &mut self.children {
                c.collect_states(out);
            }
        }
        if self.keep != Keep::No {
            out.insert(self.node.id.child(KEPT), Box::new(std::mem::take(&mut self.children)));
        }
    }
    /// Undoes [`El::collect_states`] for a subtree that stays on screen after all.
    pub(crate) fn restore_states(&mut self, from: &mut States) {
        if let Some(s) = from.remove(&self.node.id) {
            self.w.set_state(Some(s));
        }
        if self.keep != Keep::No
            && let Some(c) = from.remove(&self.node.id.child(KEPT)).and_then(|c| c.downcast().ok())
        {
            self.children = *c;
        }
        for c in &mut self.children {
            c.restore_states(from);
        }
    }
    /// [`attach`](El::attach) for an element without a parent. Its position is given in real
    /// window coordinates.
    pub(crate) fn attach_root(&mut self, id: Id, env: &Rc<Env>, core: &mut Core, shared: &mut Shared<S>) {
        self.attach(id, 0, env, core, shared);
        self.node.turn = self.node.mirror;
    }
    /// Assigns identity, environment and state, then lets the widget build children.
    ///
    /// Where the environment is right to left, widgets work in mirrored coordinates: `x`
    /// counts from the right edge of the window to the left. They go on thinking from left
    /// to right, and nothing has to be converted between them. Only where the direction
    /// changes, which is at the root or at [`View::direction`](crate::View::direction), do
    /// positions, events and the scene switch from one to the other.
    pub(crate) fn attach(&mut self, parent: Id, index: usize, env: &Rc<Env>, core: &mut Core, shared: &mut Shared<S>) {
        core.work.built += 1;
        self.node.id = match self.key {
            Some(k) => parent.child((k, self.w.state_type())),
            None => parent.child((index, self.w.state_type())),
        };
        self.node.env = self.inherit(env);
        let turned = self.node.env.direction != env.direction;
        self.node.mirror = self.node.env.direction.is_rtl().then_some(core.window.w);
        self.node.turn = turned.then_some(core.window.w);
        self.w.set_state(shared.states.remove(&self.node.id));
        let mut cx = BuildCx { core, node: &self.node, children: &mut self.children, shared };
        self.w.build(&mut cx);
        distinct_keys(&[], &mut self.children);
        let shortcuts = shared.shortcuts.len();
        // What was kept as a whole has been through this.
        let new = if self.keep == Keep::Whole { &mut [] } else { &mut self.children[..] };
        for (i, c) in new.iter_mut().enumerate() {
            c.attach(self.node.id, i, &self.node.env, core, shared);
        }
        if self.w.inert() {
            shared.shortcuts.truncate(shortcuts);
        }
    }
    pub(crate) fn do_layout(&mut self, c: Constraints, app: &S, core: &mut Core, shared: &mut Shared<S>) -> Size {
        core.work.laid_out += 1;
        self.node.still = None;
        (self.node.baseline, self.node.text_inset) = (None, None);
        let mut cx = LayoutCx { app, core, node: &mut self.node, children: &mut self.children, shared };
        let s = self.w.layout(&mut cx, c);
        self.node.size = size(s.w.clamp(0.0, FAR).max(0.0), s.h.clamp(0.0, FAR).max(0.0));
        self.node.size
    }
    /// Recomputes window positions of the subtree.
    pub(crate) fn position(&mut self, parent: Point) {
        self.node.place(parent);
        for c in &mut self.children {
            c.position(self.node.origin);
        }
    }
    pub(crate) fn do_paint(&mut self, parent: Point, core: &mut Core, scene: &mut Scene) {
        let before = self.node.origin;
        self.node.place(parent);
        let outside = self.node.turn.map(|_| scene.set_mirror(self.node.mirror));
        let from = scene.len();
        let at = scene.in_window(self.node.rect());
        let still = self.node.still.filter(|_| !core.repaint).zip(at).map(|(s, at)| s.translate(at.origin()));
        if still.is_some_and(|s| scene.hides(&s)) {
            scene.reach(still);
            if self.node.origin != before {
                self.children.iter_mut().for_each(|c| c.position(self.node.origin));
            }
        } else {
            core.work.painted += 1;
            let (extent, wishes) = (scene.start_extent(), core.take_wishes());
            if self.w.adapts()
                && !self.node.env.on_glass
                && let Some(env) = core.choose_side(self.node.id, &self.node.env, self.node.rect(), scene)
            {
                self.children.iter_mut().for_each(|c| c.recolor(&env));
                self.node.env = env;
            }
            let mut cx = PaintCx { core, node: &self.node, children: &mut self.children, scene };
            self.w.paint(&mut cx);
            let extent = scene.end_extent(extent).zip(at).map(|(e, at)| e.union(&at).translate(-at.origin()));
            core.involved |= core.involves(self.node.id);
            let own = core.take_wishes();
            self.node.still = extent.filter(|_| own == Wishes::default());
            core.add_wishes(own);
            core.add_wishes(wishes);
        }
        if let Some(m) = outside {
            scene.set_mirror(m);
        }
        if let Some(m) = core.marks.iter_mut().find(|m| m.0 == self.node.id) {
            m.1 = from..scene.len();
        }
    }
    /// Lets it and everything inside inherit something else until the next rebuild.
    fn recolor(&mut self, env: &Rc<Env>) {
        self.node.env = self.inherit(env);
        self.children.iter_mut().for_each(|c| c.recolor(&self.node.env));
    }
    /// What the children get from what it inherits itself.
    fn inherit(&self, env: &Rc<Env>) -> Rc<Env> {
        let mut e = (**env).clone();
        self.w.env(&mut e);
        if e.direction != env.direction {
            e.safe_area = e.safe_area.mirrored();
        }
        // Sharing the parent's environment is only possible when nothing changed.
        if same_env(&e, env) { env.clone() } else { Rc::new(e) }
    }
    /// Draws it into a scene of its own, without moving it.
    pub(crate) fn picture(&mut self, core: &mut Core, scene: &mut Scene) {
        scene.set_mirror(self.node.mirror);
        self.w.paint(&mut PaintCx { core, node: &self.node, children: &mut self.children, scene });
    }
    pub(crate) fn at_mut(&mut self, path: &[usize]) -> Option<&mut El<S>> {
        match path.split_first() {
            Some((i, rest)) => self.children.get_mut(*i)?.at_mut(rest),
            None => Some(self),
        }
    }
    pub(crate) fn find(&self, id: Id) -> Option<&El<S>> {
        if self.node.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }
    /// Passes the identity of everything in this subtree to `f`.
    pub(crate) fn each_id(&self, f: &mut impl FnMut(Id)) {
        f(self.node.id);
        self.children.iter().for_each(|c| c.each_id(f));
    }
    /// Whether `id` is in this subtree and can receive input.
    pub(crate) fn reaches(&self, id: Id) -> bool {
        self.node.id == id || (!self.w.inert() && self.children.iter().any(|c| c.reaches(id)))
    }
    /// Whether any of `ids` is in this subtree.
    pub(crate) fn has_any(&self, ids: &[Id]) -> bool {
        !ids.is_empty() && (ids.contains(&self.node.id) || self.children.iter().any(|c| c.has_any(ids)))
    }
    /// Child indices leading to `id`.
    pub(crate) fn path_to(&self, id: Id, path: &mut Vec<usize>) -> bool {
        if self.node.id == id {
            return true;
        }
        for (i, c) in self.children.iter().enumerate() {
            path.push(i);
            if c.path_to(id, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    /// Hands over the paths of everything at `p`, topmost first, until `found` has enough and
    /// returns `true`.
    pub(crate) fn hits(
        &self,
        p: Point,
        touch: bool,
        path: &mut Vec<usize>,
        found: &mut impl FnMut(&[usize]) -> bool,
    ) -> bool {
        let p = self.node.turn.map_or(p, |w| p.mirrored(w));
        let inside = self.node.rect().contains(p);
        if self.node.faint || (self.w.clips() && !inside) {
            return false;
        }
        if !self.w.inert() {
            for (i, c) in self.children.iter().enumerate().rev() {
                path.push(i);
                if c.hits(p, touch, path, found) {
                    return true;
                }
                path.pop();
            }
        }
        inside && self.w.hit_test(touch) && found(path)
    }
    /// Whether something that is on its way out is still drawn over the element at `path`.
    pub(crate) fn is_covered(&self, path: &[usize], p: Point) -> bool {
        if self.node.covered.is_some_and(|r| r.contains(p)) {
            return true;
        }
        let p = self.node.turn.map_or(p, |w| p.mirrored(w));
        path.split_first().is_some_and(|(i, rest)| self.children.get(*i).is_some_and(|c| c.is_covered(rest, p)))
    }
    /// Whether the pointer finds anything in here at all. It goes through a tooltip.
    pub(crate) fn can_be_hit(&self, touch: bool) -> bool {
        self.w.hit_test(touch) || !self.w.inert() && self.children.iter().any(|c| c.can_be_hit(touch))
    }
    /// Sends an event to the element at `path`, then to its ancestors until stopped.
    pub(crate) fn dispatch(
        &mut self,
        path: &[usize],
        e: &Event,
        bubble: bool,
        app: &mut S,
        core: &mut Core,
        stopped: &mut bool,
    ) {
        let turned = self.node.turn.map(|w| e.mirrored(w));
        let e = turned.as_ref().unwrap_or(e);
        self.node.still = None;
        if let Some((i, rest)) = path.split_first() {
            if let Some(c) = self.children.get_mut(*i) {
                c.dispatch(rest, e, bubble, app, core, stopped);
            }
            if *stopped || !bubble {
                return;
            }
        }
        let mut cx = EventCx { app, core, node: &mut self.node, children: &mut self.children, stopped };
        self.w.event(&mut cx, e);
        if *stopped {
            core.stopped_by = Some(self.node.id);
        }
    }
    /// Visits elements that can take focus, in reading order, and also `now` if it cannot
    /// any more.
    pub(crate) fn focus_order(&self, now: Option<Id>, out: &mut Vec<Id>) {
        let before = out.len();
        if self.w.focusable() && !self.passed && !self.node.env.disabled || now == Some(self.node.id) {
            out.push(self.node.id);
        }
        if !self.w.inert() {
            for c in self.reading_order() {
                c.focus_order(now, out);
            }
        }
        if out.len() == before && self.w.focusable_alone(&self.node.env) {
            out.push(self.node.id);
        }
    }
    /// Whether the Tab key stops at this element itself.
    pub(crate) fn is_tab_stop(&self) -> bool {
        let alone = || {
            let mut inside = Vec::new();
            self.focus_order(None, &mut inside);
            inside == [self.node.id]
        };
        self.w.focusable() && !self.node.env.disabled || self.w.focusable_alone(&self.node.env) && alone()
    }
    /// Everything that can get input, from the inside outwards.
    pub(crate) fn ids(&self, out: &mut Vec<Id>) {
        if !self.w.inert() {
            self.children.iter().for_each(|c| c.ids(out));
        }
        out.push(self.node.id);
    }
    pub(crate) fn reading_order(&self) -> impl Iterator<Item = &El<S>> {
        let (before, first) = self.children.split_at(self.w.first_read().min(self.children.len()));
        first.iter().chain(before)
    }
}

/// Gives siblings that share a key different ones. Data can hold the same thing twice, and
/// elements with equal identity would get each other's input.
fn distinct_keys<S: 'static>(others: &[&[El<S>]], new: &mut [El<S>]) {
    if new.iter().all(|c| c.key.is_none()) || new.len() + others.iter().map(|o| o.len()).sum::<usize>() < 2 {
        return;
    }
    let mut seen: HashSet<_> =
        others.iter().copied().flatten().filter_map(|c| c.key.map(|k| (k, c.w.state_type()))).collect();
    // Where to go on for a key that many share, or finding a free one would take ever longer.
    let mut last: HashMap<_, u64> = HashMap::default();
    for c in new {
        let ty = c.w.state_type();
        let Some(k) = c.key else { continue };
        if !seen.insert((k, ty)) {
            let free = last.entry((k, ty)).or_insert(k);
            *free = free.wrapping_add(1);
            while !seen.insert((*free, ty)) {
                *free = free.wrapping_add(1);
            }
            c.key = Some(*free);
        }
    }
}

pub(crate) fn same_env(a: &Env, b: &Env) -> bool {
    Rc::ptr_eq(&a.theme, &b.theme)
        && a.tint == b.tint
        && a.foreground == b.foreground
        && a.font == b.font
        && a.size == b.size
        && a.disabled == b.disabled
        && a.on_glass == b.on_glass
        && a.grouped == b.grouped
        && a.safe_area == b.safe_area
        && a.direction == b.direction
        && a.row == b.row
        && a.pickers.as_ref().map(Rc::as_ptr) == b.pickers.as_ref().map(Rc::as_ptr)
        && a.explained == b.explained
        && a.sheet == b.sheet
        && a.grid == b.grid
        && a.area.as_ref().map(Rc::as_ptr) == b.area.as_ref().map(Rc::as_ptr)
}

pub(crate) type States = HashMap<Id, Box<dyn Any>>;

/// Things collected while attaching elements.
pub(crate) struct Shared<S: 'static> {
    pub states: States,
    pub overlays: Vec<(Id, Rc<Env>, Overlay<S>)>,
    /// With the elements that declared them.
    pub shortcuts: Vec<(Id, Shortcut, Action<S>)>,
    /// Those from before the rebuild.
    pub old_shortcuts: Vec<(Id, Shortcut, Action<S>)>,
}
impl<S: 'static> Default for Shared<S> {
    fn default() -> Self {
        Shared { states: HashMap::default(), overlays: Vec::new(), shortcuts: Vec::new(), old_shortcuts: Vec::new() }
    }
}

macro_rules! common_cx {
    ($name:ident) => {
        impl<S: 'static> $name<'_, S> {
            /// Identifies the element for as long as it exists.
            pub fn id(&self) -> Id {
                self.node.id
            }
            /// What the element inherits from its ancestors.
            pub fn env(&self) -> &Rc<Env> {
                &self.node.env
            }
            /// The colours, text styles and materials to draw with.
            pub fn theme(&self) -> &Rc<Theme> {
                &self.node.env.theme
            }
            /// Seconds since the app started.
            pub fn now(&self) -> f64 {
                self.core.now
            }
            /// Device pixels per logical pixel.
            pub fn scale_factor(&self) -> f32 {
                self.core.scale
            }
            /// The size of the whole window.
            pub fn window_size(&self) -> Size {
                self.core.window
            }
            /// The element's rectangle in window coordinates. During layout this is
            /// still the result of the previous pass.
            ///
            /// In a right-to-left interface, `x` counts from the right edge of the window
            /// for everything a widget is told and says, so there is nothing to convert.
            pub fn bounds(&self) -> Rect {
                self.node.rect()
            }
            /// Whether the element or one around it is disabled.
            pub fn is_disabled(&self) -> bool {
                self.node.env.disabled
            }
            /// Whether the pointer is over this element or one of its descendants.
            pub fn is_hovered(&self) -> bool {
                !self.node.env.disabled && self.core.hover.contains(&self.node.id)
            }
            /// Whether keys go to this element.
            pub fn is_focused(&self) -> bool {
                self.core.focus == Some(self.node.id) && self.core.window_active && !self.node.env.disabled
            }
            /// Focused by keyboard, so a focus ring should be visible.
            pub fn is_focus_visible(&self) -> bool {
                self.is_focused() && self.core.focus_visible
            }
            /// Whether the pointer was pressed on this element and is still held.
            pub fn has_pointer(&self) -> bool {
                self.core.capture == Some(self.node.id)
            }
            /// Whether the window is the one that the user works in.
            pub fn is_window_active(&self) -> bool {
                self.core.window_active
            }
            /// Lays out text, using a cache that makes repeated calls free.
            pub fn text(&mut self, text: &str, style: &TextStyle, mut opts: TextOptions) -> Arc<TextLayout> {
                opts.direction = opts.direction.or(Some(self.node.env.direction));
                self.core.text.borrow_mut().layout(text, style, opts)
            }
            /// The text system, for rich text and custom layouts.
            pub fn text_system(&self) -> Rc<RefCell<crate::TextSystem>> {
                self.core.text.clone()
            }
            /// Draws another frame.
            pub fn request_frame(&mut self) {
                self.core.frame = true;
            }
            /// Draws another frame for motion that has no end, such as that of a spinner.
            /// Tests do not wait for it: see [`Harness::settle`](crate::Harness::settle).
            pub fn request_endless_frame(&mut self) {
                self.core.endless = true;
            }
            /// Runs layout again before the next frame.
            pub fn request_layout(&mut self) {
                self.core.stirred.push(self.node.id);
                self.core.relayout = true;
                self.core.frame = true;
            }
            /// Recreates the element tree before the next frame. Needed when widget
            /// state that [`Widget::build`] depends on has changed.
            pub fn request_rebuild(&mut self) {
                self.core.stirred.push(self.node.id);
                self.core.rebuild = true;
                self.core.frame = true;
            }
            /// Draws a frame after `seconds`, for blinking cursors and delays.
            pub fn wake_after(&mut self, seconds: f64) {
                let at = self.core.now + seconds;
                self.core.wake_at = Some(self.core.wake_at.map_or(at, |w| w.min(at)));
            }
            /// Tells the system where text is being edited, in window coordinates, so that
            /// input method popups appear next to it. Call whenever the caret moves;
            /// `None` ends text input.
            pub fn set_ime_area(&mut self, r: Option<Rect>) {
                self.core.ime_area = r.map(|r| self.node.to_window(r));
            }
            /// Access to app-level services such as the clipboard and windows.
            pub fn cx(&mut self) -> Cx<'_> {
                Cx { core: self.core }
            }
        }
    };
}
common_cx!(BuildCx);
common_cx!(LayoutCx);
common_cx!(PaintCx);
common_cx!(EventCx);

/// Passed to [`Widget::build`].
pub struct BuildCx<'a, S: 'static> {
    pub(crate) core: &'a mut Core,
    pub(crate) node: &'a Node,
    /// Push the children of the widget here.
    pub children: &'a mut Vec<El<S>>,
    pub(crate) shared: &'a mut Shared<S>,
}
impl<S: 'static> BuildCx<'_, S> {
    /// Shows content above the rest of the window for as long as it is declared in
    /// every build. Its disappearance is animated by the framework.
    pub fn overlay(&mut self, o: Overlay<S>) {
        self.shared.overlays.push((self.node.id, self.node.env.clone(), o));
    }
    /// The children from before the rebuild, for an element with [`El::keep`] set. Their
    /// state has been collected already.
    pub(crate) fn take_previous(&mut self) -> Vec<El<S>> {
        let old = self.shared.states.remove(&self.node.id.child(KEPT));
        old.and_then(|c| c.downcast().ok()).map_or_else(Vec::new, |c| *c)
    }
    /// Takes over the children from before the rebuild as they are, for an element with
    /// [`Keep::Whole`], if they are still `right`, as far as the element knows, and if nothing
    /// inside has asked for a rebuild. Returns whether it did.
    pub(crate) fn keep_previous(&mut self, right: bool) -> bool {
        let mut old = self.take_previous();
        // What belongs to an overlay cannot be declared again without making it again.
        let stirred = |c: &El<S>| c.has_any(&self.core.stirred) || c.has_any(&self.core.overlay_owners);
        if !right || old.iter().any(stirred) {
            old.iter_mut().for_each(|c| c.collect_states(&mut self.shared.states));
            return false;
        }
        for s in &self.shared.old_shortcuts {
            if old.iter().any(|c| c.has_any(&[s.0])) {
                self.shared.shortcuts.push(s.clone());
            }
        }
        *self.children = old;
        true
    }
    /// Runs `action` when the shortcut is pressed anywhere in the window.
    pub fn shortcut(&mut self, s: Shortcut, action: Action<S>) {
        if !self.node.env.disabled {
            self.shared.shortcuts.push((self.node.id, s, action));
        }
    }
}

/// Passed to [`Widget::layout`].
pub struct LayoutCx<'a, S: 'static> {
    pub(crate) app: &'a S,
    pub(crate) core: &'a mut Core,
    pub(crate) node: &'a mut Node,
    pub(crate) children: &'a mut Vec<El<S>>,
    pub(crate) shared: &'a mut Shared<S>,
}
impl<'a, S: 'static> LayoutCx<'a, S> {
    /// The app's state, for widgets that create children while they are laid out.
    pub fn app(&self) -> &'a S {
        self.core.uses_app.set(true);
        self.app
    }
    /// Changes the app's state after this layout, but before anyone sees it.
    pub(crate) fn before_paint(&mut self, f: impl FnOnce(&mut S, &mut crate::Cx) + 'static) {
        crate::Cx { core: self.core }.after(0.0, f);
        self.core.before_paint = true;
    }
    /// Whether anything inside has asked for a new layout.
    pub(crate) fn is_stirred(&self) -> bool {
        self.children.iter().any(|c| c.has_any(&self.core.stirred))
    }
    /// Runs `f`. Also returns whether it would come to the same result the next time.
    pub(crate) fn layout_apart(&mut self, f: impl FnOnce(&mut Self) -> Size) -> (Size, bool) {
        let (wishes, uses_app) = (self.core.take_wishes(), self.core.uses_app.replace(false));
        let size = f(self);
        let own = self.core.take_wishes();
        let lasts = own == Wishes::default() && !self.core.uses_app.get();
        self.core.add_wishes(own);
        self.core.add_wishes(wishes);
        self.core.uses_app.set(uses_app || self.core.uses_app.get());
        (size, lasts)
    }
    /// How many children there are.
    pub fn child_count(&self) -> usize {
        self.children.len()
    }
    /// Whether child `i` is `None` or `()` and should not even get a gap.
    pub fn child_absent(&self, i: usize) -> bool {
        let c = &self.children[i];
        (c.absent || self.core.system_menus && c.w.menus().is_some()) && c.flex == 0.0
    }
    /// The share of free space child `i` asked for with `flex`.
    pub fn child_flex(&self, i: usize) -> f32 {
        self.children[i].flex
    }
    /// What child `i` asked for with [`View::align`](crate::View::align).
    pub fn child_align(&self, i: usize) -> Option<Align> {
        self.children[i].align
    }
    /// Lets child `i` choose its size. Call it for every child, and then
    /// [`place_child`](Self::place_child).
    pub fn layout_child(&mut self, i: usize, c: Constraints) -> Size {
        self.children[i].do_layout(c, self.app, self.core, self.shared)
    }
    /// Distance from the top of child `i` to its first text baseline.
    pub fn child_baseline(&self, i: usize) -> Option<f32> {
        self.children[i].node.baseline
    }
    /// The size that child `i` chose.
    pub fn child_size(&self, i: usize) -> Size {
        self.children[i].node.size
    }
    /// Positions child `i` relative to this element.
    pub fn place_child(&mut self, i: usize, at: Point) {
        self.children[i].node.pos = Point::new(within_reach(at.x), within_reach(at.y));
    }
    /// Reports where this element's first text baseline is.
    pub fn set_baseline(&mut self, b: Option<f32>) {
        self.node.baseline = b;
    }
    /// Distance from the left of child `i` to its text, if it reports one.
    pub fn child_text_inset(&self, i: usize) -> Option<f32> {
        self.children[i].node.text_inset
    }
    /// Reports where this element's text starts, so that lists can align their
    /// separators with it.
    pub fn set_text_inset(&mut self, x: Option<f32>) {
        self.node.text_inset = x;
    }
    /// Gives every child the same space, one above the other, at the top left.
    pub fn layout_stacked(&mut self, c: Constraints) -> Size {
        let mut s = c.min;
        for i in 0..self.children.len() {
            s = s.max(self.layout_child(i, c));
            self.place_child(i, Point::ZERO);
        }
        if self.children.len() == 1 {
            self.node.baseline = self.children[0].node.baseline;
            self.node.text_inset = self.children[0].node.text_inset;
        }
        c.clamp(s)
    }
    /// Replaces the children during layout, for lists that only create visible rows.
    /// Give rows a key so that they keep their state while scrolling.
    pub fn set_children(&mut self, children: Vec<El<S>>) {
        self.splice_children(0..self.children.len(), children);
    }
    /// Replaces some of the children during layout and leaves the others alone, so that
    /// rows which stay visible need not be created again. All of them need a key,
    /// because their positions change.
    ///
    /// # Panics
    ///
    /// If the range is out of bounds.
    pub fn splice_children(&mut self, range: std::ops::Range<usize>, mut children: Vec<El<S>>) {
        for c in &mut self.children[range.clone()] {
            c.collect_states(&mut self.shared.states);
        }
        let (before, after) = (&self.children[..range.start], &self.children[range.end..]);
        distinct_keys(&[before, after], &mut children);
        for (i, c) in children.iter_mut().enumerate() {
            c.attach(self.node.id, range.start + i, &self.node.env, self.core, self.shared);
        }
        self.children.splice(range, children);
    }
    /// Like [`PaintCx::animate`], for values that affect layout.
    pub fn animate<T: Animatable>(&mut self, a: &mut Animated<T>, target: T, spring: Spring) -> T {
        let moving = self.core.animate(a, target, spring, self.node.env.theme.reduce_motion);
        if moving {
            self.core.layout_moves = true;
        }
        a.value()
    }
}

/// Passed to [`Widget::paint`].
pub struct PaintCx<'a, S: 'static> {
    pub(crate) core: &'a mut Core,
    pub(crate) node: &'a Node,
    pub(crate) children: &'a mut Vec<El<S>>,
    /// Everything to draw, from back to front.
    pub scene: &'a mut Scene,
}
impl<S: 'static> PaintCx<'_, S> {
    /// How many children there are.
    pub fn child_count(&self) -> usize {
        self.children.len()
    }
    /// Draws all children, in their order.
    pub fn paint_children(&mut self) {
        for i in 0..self.children.len() {
            self.paint_child(i);
        }
    }
    /// Draws child `i`.
    pub fn paint_child(&mut self, i: usize) {
        self.children[i].do_paint(self.node.origin, self.core, self.scene);
    }
    /// The rectangle of child `i` in window coordinates.
    pub fn child_bounds(&self, i: usize) -> Rect {
        let n = &self.children[i].node;
        Rect::from_origin_size(self.node.origin + n.pos, n.size)
    }
    /// Moves child `i` without running layout, which is how scrolling stays cheap.
    pub fn place_child(&mut self, i: usize, at: Point) {
        self.children[i].node.pos = Point::new(within_reach(at.x), within_reach(at.y));
    }
    /// Moves `a` towards `target` and returns its current value. Frames are drawn for
    /// as long as it moves. The first call jumps straight to the target.
    pub fn animate<T: Animatable>(&mut self, a: &mut Animated<T>, target: T, spring: Spring) -> T {
        if self.core.animate(a, target, spring, self.node.env.theme.reduce_motion) {
            self.core.frame = true;
        }
        a.value()
    }
    /// Like [`animate`](PaintCx::animate), for opacity and colours. With
    /// [`reduce_motion`](crate::Theme::reduce_motion) they still change softly, since
    /// nothing moves.
    pub fn fade<T: Animatable>(&mut self, a: &mut Animated<T>, target: T, spring: Spring) -> T {
        let spring = if self.reduces_motion() { Spring::FADE } else { spring };
        if self.core.animate(a, target, spring, false) {
            self.core.frame = true;
        }
        a.value()
    }
    /// How much press feedback may change the size of something.
    pub(crate) fn swell(&self, press: f32) -> f32 {
        if self.reduces_motion() { 0.0 } else { press }
    }
    /// See [`Core::to_pixels`].
    pub(crate) fn to_pixels(&self, d: f32) -> f32 {
        self.core.to_pixels(d)
    }
    pub(crate) fn reduces_motion(&self) -> bool {
        self.node.env.theme.reduce_motion
    }
    /// `c` for text and marks at `r`, where everything beneath has been drawn. On glass it gets
    /// lighter or darker, but only as much as it takes to read it over what is behind right now.
    pub(crate) fn ink(&self, c: Color, r: Rect) -> Color {
        let env = self.env();
        if !env.on_glass || env.on_own_tint().is_some() { env.ink(c) } else { self.ink_over(c, r) }
    }
    /// The same for something that is glass itself.
    pub(crate) fn ink_over(&self, c: Color, r: Rect) -> Color {
        let t = &self.env().theme;
        let ground = self.scene.mean_color(r, t.colors.background);
        // A little more than enough, as it is not equally bright everywhere.
        t.text_color(c).legible_on(ground, t.text_contrast() * 1.1)
    }
    /// Draws the keyboard focus ring just outside `r` if this element should show one. The
    /// ring closes in on the element when focus arrives and fades when it leaves.
    pub fn focus_ring(&mut self, r: Rect, radius: f32) {
        let on = self.is_focus_visible();
        let t = self.core.ring(self.node.id, on, self.reduces_motion());
        if t > 0.0 {
            let c = self.node.env.ring();
            // Where there is glass all around, the ring stays on it.
            let away = if self.node.env.grouped { 0.0 } else { 4.0 };
            let away = away + if self.reduces_motion() { 0.0 } else { 5.0 * (1.0 - t) };
            stroke_ring(self.scene, &self.node.env.theme, r.expand(away), radius + away, 2.5, c.fade(t));
        }
    }
}

/// A ring just inside `r`. On a photo or a colour like its own it is seen by the lines along it.
pub(crate) fn stroke_ring(scene: &mut Scene, theme: &Theme, r: Rect, radius: f32, width: f32, c: Color) {
    let line = if theme.is_dark() { Color::black(0.7) } else { Color::white(0.9) };
    let line = if theme.increase_contrast { line.alpha(1.0) } else { line };
    scene.stroke(r.expand(1.0), radius + 1.0, width + 2.0, line.fade(c.a));
    scene.stroke(r, radius, width, c);
}

/// Passed to [`Widget::event`].
pub struct EventCx<'a, S: 'static> {
    pub(crate) app: &'a mut S,
    pub(crate) core: &'a mut Core,
    pub(crate) node: &'a mut Node,
    pub(crate) children: &'a mut Vec<El<S>>,
    pub(crate) stopped: &'a mut bool,
}
impl<S: 'static> EventCx<'_, S> {
    /// The key as it is on the keyboard. The left and right arrow keys are otherwise swapped
    /// in a right-to-left interface, which is wrong for shortcuts and within text.
    pub fn real_key(&self, k: &KeyEvent) -> KeyEvent {
        if self.node.mirror.is_some() { k.mirrored() } else { k.clone() }
    }
    /// The child that has the focus itself or inside.
    pub(crate) fn focused_child(&self) -> Option<usize> {
        let f = self.core.focus?;
        self.children.iter().position(|c| c.find(f).is_some())
    }
    /// Sends the focus to the first place for it in a child. Returns whether there is one.
    pub(crate) fn enter_child(&mut self, i: usize) -> bool {
        let mut order = Vec::new();
        self.children[i].focus_order(None, &mut order);
        let first = order.first().copied();
        if first.is_some() {
            self.core.set_focus(first, true);
        }
        first.is_some()
    }
    /// Marks the event as handled, so that ancestors do not see it.
    pub fn stop(&mut self) {
        *self.stopped = true;
    }
    /// Runs an app callback and rebuilds the interface.
    pub fn emit(&mut self, a: &Action<S>) {
        a(self.app, &mut Cx { core: self.core });
        self.core.changed = true;
        self.request_rebuild();
    }
    /// Runs an app callback with a value and rebuilds the interface.
    pub fn change<T>(&mut self, f: &OnChange<S, T>, v: T) {
        f(self.app, v, &mut Cx { core: self.core });
        self.core.changed = true;
        self.request_rebuild();
    }
    /// Receives all pointer events until the button is released, wherever the pointer
    /// goes. Usually called on [`Event::PointerDown`].
    pub fn capture_pointer(&mut self) {
        self.core.capture = Some(self.node.id);
    }
    /// Offers a click to the elements around this one, as if it had not been in the way.
    /// Called on [`Event::PointerUp`].
    pub(crate) fn pass_click(&mut self, p: &crate::PointerEvent) {
        self.core.passed = Some((self.node.id, *p));
    }
    /// Keeps a touch from turning into scrolling, for sliders and the like.
    pub fn lock_pointer(&mut self) {
        self.core.capture = Some(self.node.id);
        self.core.capture_locked = true;
    }
    /// Ends [`capture_pointer`](Self::capture_pointer) before the button is released.
    pub fn release_pointer(&mut self) {
        if self.has_pointer() {
            self.core.capture = None;
            self.core.capture_locked = false;
        }
    }
    /// Whether the Tab key finds nothing inside.
    pub(crate) fn holds_no_stops(&self) -> bool {
        let mut inside = Vec::new();
        self.children.iter().for_each(|c| c.focus_order(None, &mut inside));
        inside.is_empty()
    }
    /// Takes keyboard focus.
    pub fn focus(&mut self) {
        self.core.set_focus(Some(self.node.id), false);
    }
    /// Gives keyboard focus to child `i`, for composite widgets such as menus where
    /// arrow keys move between children.
    pub fn focus_child(&mut self, i: usize) {
        if let Some(c) = self.children.get(i) {
            self.core.set_focus(Some(c.node.id), self.core.focus_visible);
        }
    }
    /// Offers a key press to child `i` and what it consists of, although the focus is
    /// here. Branches are not entered, since the key could be for any of them.
    pub(crate) fn offer_key(&mut self, i: usize, k: &KeyEvent) {
        let Some(child) = self.children.get_mut(i) else { return };
        let (mut path, mut el) = (Vec::new(), &*child);
        while let [only] = &el.children[..] {
            path.push(0);
            el = only;
        }
        child.dispatch(&path, &Event::KeyDown(k.clone()), true, self.app, self.core, self.stopped);
    }
    /// Gives up keyboard focus.
    pub fn blur(&mut self) {
        if self.core.focus == Some(self.node.id) {
            self.core.set_focus(None, false);
        }
    }
    /// Closes the overlay this widget is in, by telling its owner.
    pub fn dismiss_overlay(&mut self) {
        self.core.dismiss = Some((self.node.id, false));
    }
    /// Closes this overlay and the ones it was opened from, as when a menu item in a
    /// submenu is chosen.
    pub fn dismiss_overlay_chain(&mut self) {
        self.core.dismiss = Some((self.node.id, true));
    }
    /// Whether `r` is all of this element, up to what turning it round and back may cost.
    pub(crate) fn is_own_place(&self, r: Rect) -> bool {
        let own = self.node.rect();
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        near(r.x, own.x) && near(r.w, own.w) && (r.y, r.h) == (own.y, own.h)
    }
    /// Asks scrollable ancestors to show `r`, given relative to this element, once the
    /// interface is up to date again.
    pub fn scroll_into_view(&mut self, r: Rect) {
        self.core.reveal = Some((self.node.id, r));
        self.request_frame();
    }
    /// How many children there are.
    pub fn child_count(&self) -> usize {
        self.children.len()
    }
    /// The rectangle of child `i` in window coordinates.
    pub fn child_bounds(&self, i: usize) -> Rect {
        self.children[i].node.rect_for_parent()
    }
}

/// Passed to [`Widget::access`].
pub struct AccessCx<'a> {
    pub(crate) core: &'a Core,
    pub(crate) node: &'a Node,
    /// Parts of the widget that are not elements themselves.
    pub(crate) parts: RefCell<Vec<(accesskit::NodeId, accesskit::Node)>>,
    pub(crate) description: RefCell<Option<String>>,
    pub(crate) one: Cell<bool>,
    pub(crate) active: Cell<Option<usize>>,
}
impl<'a> AccessCx<'a> {
    pub(crate) fn new(core: &'a Core, node: &'a Node) -> Self {
        AccessCx {
            core,
            node,
            parts: Default::default(),
            description: Default::default(),
            one: Cell::new(false),
            active: Cell::new(None),
        }
    }
    /// What the element inherits from its ancestors.
    pub fn env(&self) -> &Env {
        &self.node.env
    }
    /// The element's rectangle in window coordinates, which count from the right edge in a
    /// right-to-left interface as everywhere else.
    pub fn bounds(&self) -> Rect {
        self.node.rect()
    }
    /// Device pixels per logical pixel. Positions in nodes are in device pixels.
    pub fn scale_factor(&self) -> f32 {
        self.core.scale
    }
    /// Adds a node below the one that is returned, for something that is drawn but has no
    /// element of its own, such as a bar in a chart. The key tells it apart from others.
    ///
    /// Its bounds are in the same coordinates as [`bounds`](AccessCx::bounds), times the
    /// scale factor.
    pub fn child(&self, key: impl Hash, mut node: accesskit::Node) -> accesskit::NodeId {
        if let (Some(w), Some(b)) = (self.node.mirror, node.bounds()) {
            let w = (w * self.core.scale) as f64;
            node.set_bounds(accesskit::Rect { x0: w - b.x1, x1: w - b.x0, ..b });
        }
        let id = self.child_id(key);
        self.parts.borrow_mut().push((id, node));
        id
    }
    pub(crate) fn child_id(&self, key: impl Hash) -> accesskit::NodeId {
        accesskit::NodeId(self.node.id.child(key).0 as _)
    }
    /// Describes the element inside this one, for wrappers without a node of their own.
    pub(crate) fn describe(&self, t: &str) {
        *self.description.borrow_mut() = Some(t.to_owned());
    }
    /// Makes one unit of the element and everything inside that can only be read.
    pub(crate) fn as_one(&self) {
        self.one.set(true);
    }
    /// Says which child the keys work on while the focus is on the element.
    pub(crate) fn set_active_child(&self, i: usize) {
        self.active.set(Some(i));
    }
    /// Starts a node with a role and a spoken label.
    pub fn node(&self, role: accesskit::Role, label: impl Into<String>) -> accesskit::Node {
        let mut n = accesskit::Node::new(role);
        let label = label.into();
        if !label.is_empty() {
            n.set_label(label);
        }
        if self.node.env.disabled {
            n.set_disabled();
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use accesskit::Role;

    use crate::*;

    /// Shows one item per child, creating them during layout: first all items, then one
    /// more each time the state grows.
    struct Items;
    struct Item;
    fn item(app: &[&'static str], i: usize) -> El<Vec<&'static str>> {
        let counted = with_state(
            || 0,
            |n: &Local<i32>| {
                *n.borrow_mut() += 1;
                text(format!("built {}", n.get()))
            },
        );
        El::with_children(Item, vec![text(app[i]).el(), counted.el()]).key(app[i])
    }
    impl Widget<Vec<&'static str>> for Items {
        type State = ();
        fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<Vec<&'static str>>, c: Constraints) -> Size {
            let app = cx.app();
            cx.set_children((1..app.len()).map(|i| item(app, i)).collect());
            // The first item joins the others, which stay.
            cx.splice_children(0..0, vec![item(app, 0)]);
            for i in 0..cx.child_count() {
                cx.layout_child(i, c);
                cx.place_child(i, pt(0.0, i as f32 * 40.0));
            }
            c.max
        }
    }
    impl Widget<Vec<&'static str>> for Item {
        type State = ();
        fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
            Some(cx.node(Role::ListItem, ""))
        }
    }

    #[test]
    fn children_created_during_layout_use_the_app_and_keep_their_state() {
        let mut h = Harness::with_size(vec!["a", "b"], 200.0, 200.0, |_, _| El::new(Items));
        let rows = |h: &Harness<Vec<&'static str>>| -> Vec<_> {
            h.nodes().into_iter().filter(|n| n.role == Role::ListItem).map(|n| (n.label, n.rect.y)).collect()
        };
        assert_eq!(rows(&h), [("a, built 1".into(), 0.0), ("b, built 1".into(), 40.0)]);
        h.state.insert(0, "c");
        h.input(Input::WindowActive(true));
        let labels: Vec<_> = rows(&h).into_iter().map(|r| r.0).collect();
        assert!(labels[0].starts_with("c, built 1") && labels[1].starts_with("a, built 2"), "{labels:?}");
    }

    #[test]
    fn text_insets_pass_through_modifiers() {
        struct Probe;
        impl Widget<f32> for Probe {
            type State = ();
            fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<f32>, c: Constraints) -> Size {
                let s = cx.layout_child(0, c);
                assert_eq!(cx.child_text_inset(0), Some(12.0));
                s
            }
        }
        struct Inset;
        impl Widget<f32> for Inset {
            type State = ();
            fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<f32>, _: Constraints) -> Size {
                cx.set_text_inset(Some(12.0));
                Size::ZERO
            }
        }
        Harness::new(0.0, |_, _| El::with_children(Probe, vec![El::new(Inset).decor(Decor::new(4.0))]));
    }
}
