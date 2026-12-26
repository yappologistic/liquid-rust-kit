//! What a text field offers to complete what is being typed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use accesskit::{Action as Act, Role};

use super::menu::{INSET, Metrics, PAD, RADIUS, item_font, on_new_surface};
use super::scroll::ScrollState;
use crate::{
    AccessCx, AnchorAlign, BuildCx, Constraints, Edge, El, Env, Event, EventCx, Glass, Id, Insets, KeyEvent, LayoutCx,
    NamedKey, Overlay, PaintCx, Placement, PressState, Size, TextOptions, Widget, pt, size,
};

/// More than this would not be read, and typing on narrows them down.
const MOST: usize = 100;
/// How many rows show without scrolling. The half says that there is more.
const ROWS: f32 = 7.5;
/// Tells the panel from the field's other overlays, such as its menu.
pub(super) const OVERLAY: u64 = 0x5C66;

/// What the app offers for a field.
pub(super) struct Suggestions {
    pub options: Vec<String>,
    /// Shows those that fit what was typed. Otherwise the app has picked them.
    pub filter: bool,
}

/// What a field remembers about its suggestions, shared with the panel that shows them.
pub(super) struct Suggesting {
    open: Cell<bool>,
    /// Shows all of them, whatever is in the field.
    all: Cell<bool>,
    /// The highlighted one.
    active: Cell<Option<usize>>,
    /// What is on offer right now.
    offered: RefCell<Vec<String>>,
    rows: RefCell<Vec<Id>>,
    /// When the panel was closed.
    closed: Cell<f64>,
}

impl Default for Suggesting {
    fn default() -> Self {
        Suggesting {
            open: Cell::new(false),
            all: Cell::new(false),
            active: Cell::new(None),
            offered: RefCell::default(),
            rows: RefCell::default(),
            closed: Cell::new(f64::NAN),
        }
    }
}

/// Runs with the text that was chosen.
pub(super) type Choose<S> = Rc<dyn Fn(&mut EventCx<S>, String)>;

/// Sorts what fits `typed`: first what starts with it, then where a word does, then the
/// rest. Upper and lower case count as the same.
fn matching(options: &[String], typed: &str) -> Vec<String> {
    let typed = typed.trim().to_lowercase();
    let mut found = Vec::new();
    for o in options {
        let low = o.to_lowercase();
        let Some(at) = low.find(&typed) else { continue };
        let begins = |i: usize| !low[..i].chars().next_back().is_some_and(char::is_alphanumeric);
        let rank = match at {
            0 => 0,
            _ if low.match_indices(&typed).any(|(i, _)| begins(i)) => 1,
            _ => 2,
        };
        found.push((rank, o));
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().take(MOST).map(|f| f.1.clone()).collect()
}

impl Suggesting {
    pub fn is_open(&self) -> bool {
        self.open.get() && !self.offered.borrow().is_empty()
    }
    /// Closes without a word, because the field cannot be used now.
    pub fn end(&self) {
        self.open.set(false);
        self.active.set(None);
    }
    pub fn active_row(&self) -> Option<Id> {
        self.active.get().filter(|_| self.is_open()).and_then(|i| self.rows.borrow().get(i).copied())
    }
    fn set_open<S: 'static>(&self, cx: &mut EventCx<S>, open: bool) {
        self.active.set(None);
        if self.open.replace(open) != open || open {
            cx.request_rebuild();
        }
    }
    /// The user has typed something.
    pub fn typed<S: 'static>(&self, cx: &mut EventCx<S>, text: &str) {
        self.all.set(false);
        self.set_open(cx, !text.trim().is_empty());
    }
    pub fn close<S: 'static>(&self, cx: &mut EventCx<S>) {
        if self.is_open() {
            self.closed.set(cx.now());
        }
        self.set_open(cx, false);
    }
    /// Shows everything there is, or closes the panel.
    pub fn toggle<S: 'static>(&self, cx: &mut EventCx<S>) {
        // The press of the same click has just closed it.
        if self.is_open() || self.closed.get() == cx.core.last_press {
            return self.close(cx);
        }
        self.show_all(cx);
    }
    fn show_all<S: 'static>(&self, cx: &mut EventCx<S>) {
        self.all.set(true);
        self.set_open(cx, true);
    }
    /// Handles a key before the field does. Returns whether the field should not see it.
    pub fn key<S: 'static>(&self, cx: &mut EventCx<S>, k: &KeyEvent, choose: &Choose<S>) -> bool {
        if k.mods.ctrl || k.mods.meta || k.mods.shift {
            return false;
        }
        let (n, active) = (self.offered.borrow().len(), self.active.get());
        let open = self.is_open();
        if k.is(NamedKey::ArrowDown) && !open {
            self.show_all(cx);
            return true;
        }
        if !open {
            return false;
        }
        if k.is(NamedKey::ArrowDown) {
            self.active.set(Some(active.map_or(0, |i| (i + 1) % n)));
        } else if k.is(NamedKey::ArrowUp) {
            self.active.set(Some(active.map_or(n - 1, |i| (i + n - 1) % n)));
        } else if k.is(NamedKey::Escape) {
            self.close(cx);
        } else if let Some(i) = active.filter(|_| k.is(NamedKey::Enter) || k.is(NamedKey::Tab)) {
            self.choose(cx, i, choose);
            // Tab goes on to the next field.
            return !k.is(NamedKey::Tab);
        } else {
            if k.is(NamedKey::Enter) {
                self.close(cx);
            }
            return false;
        }
        cx.request_layout();
        true
    }
    fn choose<S: 'static>(&self, cx: &mut EventCx<S>, i: usize, choose: &Choose<S>) {
        let text = self.offered.borrow().get(i).cloned();
        self.close(cx);
        if let Some(t) = text {
            choose(cx, t);
        }
    }
    /// Works out what to offer for `text`, and shows it.
    pub fn show<S: 'static>(
        self: &Rc<Self>,
        cx: &mut BuildCx<S>,
        s: &Suggestions,
        text: &str,
        label: &str,
        choose: Choose<S>,
    ) {
        let mut offered = Vec::new();
        if self.open.get() {
            offered = if self.all.get() || !s.filter {
                s.options.iter().take(MOST).cloned().collect()
            } else {
                matching(&s.options, text)
            };
            // There is nothing left to complete.
            if !self.all.get() && matches!(offered.as_slice(), [only] if only == text) {
                offered.clear();
            }
        }
        // The list can change at any moment, and Enter must not take something else then.
        let active = self.active.get().and_then(|i| self.offered.borrow().get(i).cloned());
        self.active.set(active.and_then(|a| offered.iter().position(|o| *o == a)));
        let any = !offered.is_empty();
        *self.offered.borrow_mut() = offered;
        if any {
            let panel = Panel { state: self.clone(), label: label.to_owned(), choose };
            let below = Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Start, gap: 5.0 };
            let overlay = Overlay::new(El::new(panel)).key(OVERLAY).placement(below).match_width(true);
            cx.overlay(overlay.modal(false).take_focus(false));
        }
    }
}

struct Panel<S: 'static> {
    state: Rc<Suggesting>,
    label: String,
    choose: Choose<S>,
}
#[derive(Default)]
struct PanelState {
    scroll: ScrollState,
    shown: Option<usize>,
    /// Where the pointer was. It has to move before it highlights anything.
    from: Option<crate::Point>,
}
impl<S: 'static> Widget<S> for Panel<S> {
    type State = PanelState;

    fn env(&self, env: &mut Env) {
        on_new_surface(env);
    }
    fn build(&mut self, _: &mut PanelState, cx: &mut BuildCx<S>) {
        let texts = self.state.offered.borrow();
        self.state.rows.borrow_mut().clear();
        cx.children.extend(texts.iter().enumerate().map(|(index, text)| {
            let row = Row {
                text: text.clone(),
                index,
                of: texts.len(),
                state: self.state.clone(),
                choose: self.choose.clone(),
            };
            El::new(row)
        }));
    }
    fn layout(&mut self, st: &mut PanelState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let (row, n) = (Metrics::new(cx.env().size).row, cx.child_count());
        let mut w = c.min.w;
        for i in 0..n {
            w = w.max(cx.layout_child(i, Constraints::up_to(size(c.max.w - INSET * 2.0, row))).w + INSET * 2.0);
        }
        let content = size(w, n as f32 * row + INSET * 2.0);
        let own = c.clamp(size(w, content.h.min(ROWS * row + INSET)));
        st.scroll.set_sizes(own, content);
        for i in 0..n {
            cx.layout_child(i, Constraints::tight(size(own.w - INSET * 2.0, row)));
            cx.place_child(i, pt(INSET, INSET + i as f32 * row - st.scroll.offset.y));
        }
        if let Some(i) = self.state.active.get().filter(|i| st.shown != Some(*i)) {
            st.scroll.reveal(crate::rect(0.0, INSET + i as f32 * row, own.w, row), INSET);
        }
        st.shown = self.state.active.get();
        own
    }
    fn paint(&mut self, st: &mut PanelState, cx: &mut PaintCx<S>) {
        if st.scroll.tick(cx.now()) {
            cx.request_frame();
        }
        let (r, row) = (cx.bounds(), Metrics::new(cx.env().size).row);
        for i in 0..cx.child_count() {
            cx.place_child(i, pt(INSET, INSET + i as f32 * row - st.scroll.offset.y));
        }
        let glass = cx.theme().glass_panel;
        cx.scene.glass(Glass::new(r, RADIUS, glass));
        cx.scene.push_clip(r.expand_xy(0.0, -1.0), RADIUS);
        cx.paint_children();
        cx.scene.pop_clip();
        st.scroll.paint_bars(cx, r, Insets::xy(0.0, RADIUS / 2.0));
    }
    fn event(&mut self, st: &mut PanelState, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerMove(p) => {
                let moved = st.from.replace(p.pos).is_some_and(|f| f != p.pos);
                let over = (0..cx.child_count()).find(|i| cx.child_bounds(*i).contains(p.pos));
                if moved && over.is_some() && over != self.state.active.get() {
                    // Without a new layout, so that nothing scrolls away from the pointer.
                    st.shown = over;
                    self.state.active.set(over);
                    cx.request_frame();
                }
            }
            Event::PointerLeave => {
                self.state.active.set(None);
                cx.request_frame();
            }
            Event::Wheel(w) => {
                if st.scroll.wheel(w, false, true, cx.now()) {
                    cx.request_frame();
                }
            }
            // The text keeps the focus.
            Event::PointerDown(_) => {}
            _ => return,
        }
        cx.stop();
    }
    fn access(&self, _: &PanelState, cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(Role::ListBox, self.label.clone()))
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn clips(&self) -> bool {
        true
    }
}

struct Row<S: 'static> {
    text: String,
    index: usize,
    of: usize,
    state: Rc<Suggesting>,
    choose: Choose<S>,
}
impl<S: 'static> Widget<S> for Row<S> {
    type State = PressState;
    fn build(&mut self, _: &mut PressState, cx: &mut BuildCx<S>) {
        self.state.rows.borrow_mut().push(cx.id());
    }
    fn layout(&mut self, _: &mut PressState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let font = item_font(cx.env());
        let w = cx.text(&self.text, &font, TextOptions::default()).size().w.ceil();
        c.clamp(size(w + PAD * 2.0, c.max.h))
    }
    fn paint(&mut self, _: &mut PressState, cx: &mut PaintCx<S>) {
        let (r, env) = (cx.bounds(), cx.env().clone());
        let mut color = env.label();
        if self.state.active.get() == Some(self.index) {
            let (fill, ink) = env.theme.fill_color(env.tint);
            cx.scene.fill(r, RADIUS - INSET, fill);
            color = ink;
        }
        let l = cx.text(&self.text, &item_font(&env), TextOptions::single_line(r.w - PAD * 2.0));
        cx.scene.text(&l, pt(r.x + PAD, r.center().y - l.size().h / 2.0), color);
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if st.event(cx, e) {
            self.state.choose(cx, self.index, &self.choose);
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(Role::ListBoxOption, self.text.clone());
        n.set_selected(self.state.active.get() == Some(self.index));
        n.set_position_in_set(self.index);
        n.set_size_of_set(self.of);
        n.add_action(Act::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
}
