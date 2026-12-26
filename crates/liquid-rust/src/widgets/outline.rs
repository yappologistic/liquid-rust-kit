//! Trees whose branches open and close, and single sections that do.

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;

use super::list::{KeyReply, Picker, RowSpec, Selection};
use crate::widgets::badge::also;
use crate::words::tr;
use crate::{
    AccessCx, Action, Animated, Binding, BuildCx, Color, Constraints, Cx, El, Env, Event, EventCx, LayoutCx, LazyList,
    NamedKey, OnChange, PaintCx, Point, PressState, Scene, Size, Spring, TextOptions, TextStyle, View, Widget, action,
    key_of, pt, size,
};

/// Indentation of each level.
const INDENT: f32 = 16.0;
/// Width of the space for the chevron.
const CHEVRON: f32 = 24.0;
/// Deeper levels are not shown, which also ends trees that contain themselves.
const MAX_DEPTH: usize = 100;

/// Computes something for an item.
type PerItem<S, T, R> = Rc<dyn Fn(&S, &T) -> R>;
type Customize<S> = Box<dyn FnOnce(LazyList<S>) -> LazyList<S>>;

/// A tree with branches that open and close. Create one with [`outline`].
pub struct Outline<S: 'static, T: 'static> {
    roots: Vec<T>,
    children: PerItem<S, T, Vec<T>>,
    row: PerItem<S, T, El<S>>,
    expanded: Option<Binding<S, HashSet<T>>>,
    select: Option<Select<S, T>>,
    on_activate: Option<OnChange<S, T>>,
    custom: Option<Customize<S>>,
}
/// The app's selection, translated from and to row indices.
struct Select<S: 'static, T> {
    multiple: bool,
    contains: Box<dyn Fn(&T) -> bool>,
    set: Option<OnChange<S, Vec<T>>>,
}

/// Creates a tree. Items are known by a value of your choice, such as an id or a path.
/// `children` returns those below an item, and `row` shows one. Both receive the app's
/// state and run only for what is open and visible, so the tree can be huge.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { roots: Vec<u32>, open_folders: std::collections::HashSet<u32>, folder: Option<u32> }
/// # impl App {
/// #     fn children(&self, _: u32) -> Vec<u32> { Vec::new() }
/// #     fn name(&self, _: u32) -> String { String::new() }
/// # }
/// # fn view(app: &App) -> impl View<App> {
/// outline(app.roots.clone(), |app: &App, id| app.children(*id), |app: &App, id| app.name(*id))
///     .expanded(bind!(app.open_folders))
///     .selection(bind!(app.folder))
/// # }
/// ```
///
/// The left and right arrow keys close and open branches and move between levels.
pub fn outline<S: 'static, T: Clone + Eq + Hash + 'static, V: View<S>>(
    roots: impl Into<Vec<T>>,
    children: impl Fn(&S, &T) -> Vec<T> + 'static,
    row: impl Fn(&S, &T) -> V + 'static,
) -> Outline<S, T> {
    Outline {
        roots: roots.into(),
        children: Rc::new(children),
        row: Rc::new(move |app, t| row(app, t).el()),
        expanded: None,
        select: None,
        on_activate: None,
        custom: None,
    }
}

/// App state that can hold what is selected in an [`outline`]: `Option<T>` for at most
/// one item, `HashSet<T>` for any number.
pub trait OutlineSelection<T>: Clone + 'static {
    const MULTIPLE: bool;
    fn is_selected(&self, item: &T) -> bool;
    fn from_items(items: Vec<T>) -> Self;
}
impl<T: Clone + PartialEq + 'static> OutlineSelection<T> for Option<T> {
    const MULTIPLE: bool = false;
    fn is_selected(&self, item: &T) -> bool {
        self.as_ref() == Some(item)
    }
    fn from_items(items: Vec<T>) -> Self {
        items.into_iter().next()
    }
}
impl<T: Clone + Eq + Hash + 'static> OutlineSelection<T> for HashSet<T> {
    const MULTIPLE: bool = true;
    fn is_selected(&self, item: &T) -> bool {
        self.contains(item)
    }
    fn from_items(items: Vec<T>) -> Self {
        items.into_iter().collect()
    }
}

impl<S: 'static, T: Clone + Eq + Hash + 'static> Outline<S, T> {
    /// The items whose children are shown. Without it, the tree remembers this by
    /// itself for as long as it exists.
    pub fn expanded(mut self, b: impl Into<Binding<S, HashSet<T>>>) -> Self {
        self.expanded = Some(b.into());
        self
    }
    /// Lets the user select items.
    pub fn selection<B: OutlineSelection<T>>(mut self, b: Binding<S, B>) -> Self {
        let set = b.set.map(|set| -> OnChange<S, Vec<T>> { Rc::new(move |s, v, cx| set(s, B::from_items(v), cx)) });
        let value = b.value;
        self.select = Some(Select { multiple: B::MULTIPLE, contains: Box::new(move |t| value.is_selected(t)), set });
        self
    }
    /// Runs `f` when an item is double clicked, tapped or confirmed with Enter. Without
    /// it, this opens and closes branches.
    pub fn on_activate(mut self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        self.on_activate = Some(Rc::new(f));
        self
    }
    /// Gives access to everything else that a [`LazyList`] can do, such as insets.
    pub fn rows(mut self, f: impl FnOnce(LazyList<S>) -> LazyList<S> + 'static) -> Self {
        self.custom = Some(Box::new(f));
        self
    }
}
impl<S: 'static, T: Clone + Eq + Hash + 'static> View<S> for Outline<S, T> {
    fn el(self) -> El<S> {
        El::new(OutlineBox(Some(self)))
    }
}

/// A visible item.
struct Item<T> {
    id: T,
    depth: usize,
    parent: Option<usize>,
    /// Position among its siblings, and their number.
    place: (usize, usize),
}
struct Tree<T> {
    /// Visible items from top to bottom, as of the last rebuild.
    items: RefCell<Vec<Item<T>>>,
    /// Which branches are open, unless the app says so.
    open: RefCell<HashSet<T>>,
}
/// Opens or closes a branch.
type SetOpen<S, T> = Rc<dyn Fn(&mut S, &T, bool, &mut Cx)>;

/// The tree outlives rebuilds; everything else is made anew.
struct TreeState<T>(Rc<Tree<T>>);
impl<T> Default for TreeState<T> {
    fn default() -> Self {
        TreeState(Rc::new(Tree { items: RefCell::default(), open: RefCell::default() }))
    }
}

struct OutlineBox<S: 'static, T: 'static>(Option<Outline<S, T>>);
impl<S: 'static, T: Clone + Eq + Hash + 'static> Widget<S> for OutlineBox<S, T> {
    type State = TreeState<T>;

    fn build(&mut self, st: &mut TreeState<T>, cx: &mut BuildCx<S>) {
        let Some(o) = self.0.take() else { return };
        let Outline { roots, children, row, expanded, select, on_activate, custom } = o;
        let tree = st.0.clone();
        if let Some(b) = &expanded {
            tree.open.borrow_mut().clone_from(&b.value);
        }
        let set_open: SetOpen<S, T> = Rc::new({
            let (tree, set) = (tree.clone(), expanded.and_then(|b| b.set));
            move |app, id, open, cx| {
                let mut now = tree.open.borrow().clone();
                if open {
                    now.insert(id.clone())
                } else {
                    now.remove(id)
                };
                match &set {
                    Some(f) => f(app, now, cx),
                    None => drop(tree.open.replace(now)),
                }
            }
        });

        let mut list = LazyList::from_spec(0, {
            let (tree, children, set_open) = (tree.clone(), children.clone(), set_open.clone());
            move |app, i| {
                let items = tree.items.borrow();
                let item = &items[i];
                let open = (!children(app, &item.id).is_empty()).then(|| tree.open.borrow().contains(&item.id));
                let chevron = open.map(|open| {
                    let (id, set_open) = (item.id.clone(), set_open.clone());
                    El::new(Chevron { open, action: action(move |app, cx| set_open(app, &id, !open, cx)) })
                });
                RowSpec {
                    el: El::with_children(Branch { depth: item.depth }, vec![row(app, &item.id), chevron.el()]),
                    role: accesskit::Role::TreeItem,
                    level: item.depth + 1,
                    expanded: open,
                    place: Some(item.place),
                }
            }
        });
        list.role = accesskit::Role::Tree;
        list.key = Some(Box::new({
            let tree = tree.clone();
            move |_, i| key_of(&tree.items.borrow()[i].id)
        }));
        let (multiple, contains, set) = match select {
            Some(s) => (s.multiple, s.contains, s.set),
            None => (false, Box::new(|_: &T| false) as Box<dyn Fn(&T) -> bool>, None),
        };
        list.picker = set.map(|set| Picker {
            // Filled in by `prepare`, once it is known what is visible.
            current: Selection::new(),
            multiple,
            set: Some(Rc::new({
                let tree = tree.clone();
                move |app, s: Selection, cx| {
                    let ids = s.iter().filter_map(|i| Some(tree.items.borrow().get(i)?.id.clone())).collect();
                    set(app, ids, cx)
                }
            })),
        });
        list.prepare = Some(Box::new({
            let (tree, children) = (tree.clone(), children.clone());
            move |app| {
                let items = tree.flatten(app, &roots, &children);
                let chosen = items.iter().enumerate().filter(|(_, t)| contains(&t.id)).map(|(i, _)| i).collect();
                let count = items.len();
                tree.items.replace(items);
                (count, chosen)
            }
        }));
        list.on_activate = Some(Rc::new({
            let (tree, children, set_open) = (tree.clone(), children.clone(), set_open.clone());
            move |app, i, cx| {
                let Some(id) = tree.items.borrow().get(i).map(|t| t.id.clone()) else { return };
                if let Some(f) = &on_activate {
                    f(app, id, cx);
                } else if !children(app, &id).is_empty() {
                    let open = tree.open.borrow().contains(&id);
                    set_open(app, &id, !open, cx);
                }
            }
        }));
        list.on_key = Some(Rc::new(move |app, i, k, cx| {
            let right = k.is(NamedKey::ArrowRight);
            if k.mods != Default::default() || !(right || k.is(NamedKey::ArrowLeft)) {
                return KeyReply::Ignored;
            }
            let Some((id, parent)) = tree.items.borrow().get(i).map(|t| (t.id.clone(), t.parent)) else {
                return KeyReply::Ignored;
            };
            let branch = !children(app, &id).is_empty();
            let open = branch && tree.open.borrow().contains(&id);
            if right && open {
                return KeyReply::Select(i + 1);
            }
            if right && branch || open {
                set_open(app, &id, right, cx);
            } else if let Some(p) = parent.filter(|_| !right) {
                return KeyReply::Select(p);
            }
            KeyReply::Handled
        }));
        let list = match custom {
            Some(f) => f(list),
            None => list,
        };
        cx.children.push(list.el());
    }
}

impl<T: Clone + Eq + Hash> Tree<T> {
    /// Lists everything inside open branches.
    fn flatten<S>(&self, app: &S, roots: &[T], children: &PerItem<S, T, Vec<T>>) -> Vec<Item<T>> {
        let open = self.open.borrow();
        let mut out: Vec<Item<T>> = Vec::new();
        // Items still to be visited, the next one last.
        let mut todo: Vec<Item<T>> = Vec::new();
        let visit = |todo: &mut Vec<Item<T>>, ids: Vec<T>, depth: usize, parent: Option<usize>| {
            let n = ids.len();
            let items = ids.into_iter().enumerate().rev();
            todo.extend(items.map(|(i, id)| Item { id, depth, parent, place: (i, n) }));
        };
        visit(&mut todo, roots.to_vec(), 0, None);
        while let Some(item) = todo.pop() {
            if item.depth < MAX_DEPTH && open.contains(&item.id) {
                visit(&mut todo, children(app, &item.id), item.depth + 1, Some(out.len()));
            }
            out.push(item);
        }
        out
    }
}

/// Indents a row and places the chevron before it. The content is the first child.
struct Branch {
    depth: usize,
}
impl<S: 'static> Widget<S> for Branch {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        // Very deep levels stay readable in narrow places.
        let x = (8.0 + self.depth as f32 * INDENT).min(c.max.w * 0.5);
        let room = (c.max.w - x - CHEVRON - 12.0).max(0.0);
        let s = cx.layout_child(0, Constraints::up_to(size(room, f32::INFINITY)));
        let h = s.h.max(cx.env().size.height() - 4.0);
        cx.place_child(0, pt(x + CHEVRON, ((h - s.h) / 2.0).round()));
        cx.layout_child(1, Constraints::up_to(size(CHEVRON, h)));
        cx.place_child(1, pt(x, 0.0));
        cx.set_text_inset(Some(x + CHEVRON));
        size(c.max.w, h)
    }
}

/// Draws a chevron pointing right, turned clockwise by `turn` quarters.
fn paint_chevron(scene: &mut Scene, at: Point, turn: f32, color: Color) {
    let (sin, cos) = (turn * std::f32::consts::FRAC_PI_2).sin_cos();
    let p = |x: f32, y: f32| at + pt(x * cos - y * sin, x * sin + y * cos);
    scene.line(p(-1.8, -3.8), p(2.0, 0.0), 1.7, color);
    scene.line(p(2.0, 0.0), p(-1.8, 3.8), 1.7, color);
}

/// Opens and closes a branch.
struct Chevron<S: 'static> {
    open: bool,
    action: Action<S>,
}
#[derive(Default)]
struct ChevronState {
    press: PressState,
    turn: Animated<f32>,
}
impl<S: 'static> Widget<S> for Chevron<S> {
    type State = ChevronState;
    fn layout(&mut self, _: &mut ChevronState, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, st: &mut ChevronState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.press.animate(cx);
        let turn = cx.animate(&mut st.turn, self.open as u8 as f32, Spring::SNAPPY);
        let env = cx.env().clone();
        let quiet = env.foreground.map_or(env.theme.colors.secondary_label, |c| c.fade(0.8));
        let color = quiet.mix(env.label(), (hover * 0.6 + press).clamp(0.0, 1.0));
        let at = cx.bounds().center();
        paint_chevron(cx.scene, at, turn, color);
    }
    fn event(&mut self, st: &mut ChevronState, cx: &mut EventCx<S>, e: &Event) {
        if st.press.event(cx, e) {
            cx.emit(&self.action);
        }
    }
    fn access(&self, _: &ChevronState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::DisclosureTriangle, tr(if self.open { "Collapse" } else { "Expand" }));
        n.set_expanded(self.open);
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// A title that shows or hides the content below it.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { show_advanced: bool, log: bool }
/// # fn view(app: &App) -> impl View<App> {
/// disclosure("Advanced", bind!(app.show_advanced), toggle("Log everything", bind!(app.log)))
/// # }
/// ```
///
/// Closed content does not exist, so state of its own starts afresh when it is opened.
pub fn disclosure<S: 'static>(
    title: impl Into<String>,
    open: impl Into<Binding<S, bool>>,
    content: impl View<S>,
) -> Disclosure<S> {
    Disclosure { title: title.into(), open: open.into(), content: Some(content.el()) }
}
/// Create one with [`disclosure`].
pub struct Disclosure<S: 'static> {
    title: String,
    open: Binding<S, bool>,
    content: Option<El<S>>,
}
impl<S: 'static> Disclosure<S> {
    /// Runs after the user opened or closed it, in addition to what a binding does.
    pub fn on_change(mut self, f: impl Fn(&mut S, bool, &mut Cx) + 'static) -> Self {
        also(&mut self.open, f);
        self
    }
}
impl<S: 'static> View<S> for Disclosure<S> {
    fn el(self) -> El<S> {
        El::new(DisclosureBox(self))
    }
}

struct DisclosureBox<S: 'static>(Disclosure<S>);
#[derive(Default)]
struct DisclosureState {
    /// How much of the content is visible, from 0 to 1.
    shown: Animated<f32>,
    /// Its opacity, which is all that changes softly if motion is reduced.
    fade: Animated<f32>,
}
impl<S: 'static> Widget<S> for DisclosureBox<S> {
    type State = DisclosureState;

    fn build(&mut self, st: &mut DisclosureState, cx: &mut BuildCx<S>) {
        let d = &mut self.0;
        cx.children.push(El::new(DisclosureHead { title: std::mem::take(&mut d.title), open: d.open.clone() }));
        st.shown.set_target(d.open.value as u8 as f32);
        // Neither Tab nor screen readers may find closed content.
        if d.open.value || !st.shown.is_settled() {
            cx.children.extend(d.content.take());
        } else {
            st.fade.snap(0.0);
        }
    }
    fn layout(&mut self, st: &mut DisclosureState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let shown = &mut st.shown;
        let c = Constraints::new(size(c.min.w, 0.0), c.max);
        let mut s = cx.layout_child(0, c);
        cx.place_child(0, Point::ZERO);
        cx.set_baseline(cx.child_baseline(0));
        if cx.child_count() > 1 {
            let k = cx.animate(shown, self.0.open.value as u8 as f32, Spring::SMOOTH).clamp(0.0, 1.0);
            let content = cx.layout_child(1, c.shrink(0.0, s.h));
            cx.place_child(1, pt(0.0, s.h));
            s = size(s.w.max(content.w), s.h + cx.core.to_pixels(content.h * k));
            if !self.0.open.value && shown.is_settled() {
                cx.request_rebuild();
            }
        }
        c.clamp(s)
    }
    fn paint(&mut self, st: &mut DisclosureState, cx: &mut PaintCx<S>) {
        cx.paint_child(0);
        if cx.child_count() < 2 {
            return;
        }
        let shown = &st.shown;
        if cx.reduces_motion() {
            let fade = cx.fade(&mut st.fade, self.0.open.value as u8 as f32, Spring::FADE);
            cx.scene.push_opacity(fade);
            cx.paint_child(1);
            return cx.scene.pop_opacity();
        }
        st.fade.snap(1.0);
        if shown.is_settled() {
            return cx.paint_child(1);
        }
        let (r, top) = (cx.bounds(), cx.child_bounds(0).bottom());
        cx.scene.push_clip(crate::rect(r.x, top, r.w, r.bottom() - top), 0.0);
        cx.scene.push_opacity(shown.value());
        cx.paint_child(1);
        cx.scene.pop_opacity();
        cx.scene.pop_clip();
    }
    fn clips(&self) -> bool {
        true
    }
}

struct DisclosureHead<S: 'static> {
    title: String,
    open: Binding<S, bool>,
}
impl<S: 'static> DisclosureHead<S> {
    fn style(&self, env: &Env) -> TextStyle {
        env.font.clone().unwrap_or_else(|| env.theme.type_.body.clone()).size(env.size.font_size() + 0.5).weight(550.0)
    }
}
impl<S: 'static> Widget<S> for DisclosureHead<S> {
    type State = ChevronState;
    fn layout(&mut self, _: &mut ChevronState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let style = self.style(cx.env());
        let t = cx.text(&self.title, &style, TextOptions::width((c.max.w - 22.0).max(0.0)));
        let h = (t.size().h + 10.0).ceil().max(cx.env().size.height());
        cx.set_baseline(Some(((h - t.size().h) / 2.0).round() + t.baseline()));
        c.clamp(size(t.size().w.ceil() + 30.0, h))
    }
    fn paint(&mut self, st: &mut ChevronState, cx: &mut PaintCx<S>) {
        let (press, _) = st.press.animate(cx);
        let turn = cx.animate(&mut st.turn, self.open.value as u8 as f32, Spring::SNAPPY);
        let env = cx.env().clone();
        let r = cx.bounds();
        let dim = if env.disabled { 0.42 } else { 1.0 - 0.35 * press.clamp(0.0, 1.0) };
        cx.scene.push_opacity(dim);
        paint_chevron(cx.scene, pt(r.x + 8.0, r.center().y), turn, env.tint);
        let style = self.style(&env);
        let t = cx.text(&self.title, &style, TextOptions::width((r.w - 22.0).max(0.0)));
        cx.scene.text(&t, pt(r.x + 22.0, (r.center().y - t.size().h / 2.0).round()), env.label());
        cx.scene.pop_opacity();
        if cx.is_focus_visible() {
            cx.scene.stroke(r.expand(-1.0), 7.0, 2.0, env.tint.fade(0.65));
        }
    }
    fn event(&mut self, st: &mut ChevronState, cx: &mut EventCx<S>, e: &Event) {
        // The arrow keys work as in a tree.
        let wanted = match e {
            Event::KeyDown(k) if k.is(NamedKey::ArrowRight) => Some(true),
            Event::KeyDown(k) if k.is(NamedKey::ArrowLeft) => Some(false),
            _ => None,
        };
        let pressed = st.press.event(cx, e);
        if (pressed || wanted == Some(!self.open.value))
            && !cx.is_disabled()
            && let Some(set) = &self.open.set
        {
            cx.change(set, !self.open.value);
            cx.stop();
        }
    }
    fn access(&self, _: &ChevronState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::DisclosureTriangle, self.title.clone());
        n.set_expanded(self.open.value);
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
