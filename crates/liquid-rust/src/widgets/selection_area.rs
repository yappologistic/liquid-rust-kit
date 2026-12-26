//! Selecting across several texts.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use super::editing::{Document, EditCommand, Edits, Look};
use super::menu::ContextMenuState;
use super::modifiers::EnvMod;
use crate::core::Clipboard;
use crate::words::tr;
use crate::{
    BuildCx, Cursor, El, Event, EventCx, Id, Key, KeyEvent, NamedKey, PaintCx, Point, PointerButton, PointerEvent,
    Rect, Size, View, Widget, icons, menu, menu_item, pt, view::wrap,
};

/// Lets people select across all the [`text`](crate::text())s in a view with the mouse, such as an
/// article made of headings and paragraphs, and copy that. Each text starts on a line of its own
/// in the copy unless it stands beside the one before.
///
/// The Tab key does not stop here, and what the texts look like does not change. Buttons, links
/// and fields inside work as usual. Rows of a long list that are not on screen cannot be
/// selected. For a single text there is [`Text::selectable`](crate::Text::selectable).
///
/// ```
/// # use liquid_rust::*;
/// # struct App { article: Vec<String> }
/// # fn view(app: &App) -> impl View<App> {
/// selection_area(column((text("The lighthouse").title(), column(app.article.iter().map(text)))))
/// # }
/// ```
pub fn selection_area<S: 'static>(content: impl View<S>) -> El<S> {
    El::with_children(SelectionArea, vec![content.el()])
}

/// What the area shares with the texts inside.
#[derive(Debug, Default)]
pub(crate) struct Area {
    texts: RefCell<HashMap<Id, (Rc<str>, Look)>>,
    selected: RefCell<HashMap<Id, Range<usize>>>,
    /// How many texts there have to be before it is worth looking for those that are gone.
    many: Cell<usize>,
}
impl Area {
    /// Called by every text that is laid out.
    pub fn put(&self, id: Id, text: &str, look: Look) {
        self.texts.borrow_mut().insert(id, (text.into(), look));
    }
    pub fn selected(&self, id: Id) -> Option<Range<usize>> {
        self.selected.borrow().get(&id).cloned()
    }
    /// Forgets rows that a list has let go of, now and then.
    fn tidy<S: 'static>(&self, inside: &[El<S>]) {
        let mut texts = self.texts.borrow_mut();
        if texts.len() > self.many.get().max(500) {
            let mut left = HashMap::with_capacity(texts.len() / 2);
            inside.iter().for_each(|c| c.each_id(&mut |id| left.extend(texts.remove_entry(&id))));
            self.many.set(left.len() * 2);
            *texts = left;
        }
    }
}

/// A text and where it is in the window.
struct Piece {
    id: Id,
    rect: Rect,
    text: Rc<str>,
    look: Look,
}
impl Piece {
    fn document(&self) -> Document {
        let mut d = Document::default();
        d.replace(0..0, &self.text);
        d.set_look(self.look.clone());
        d
    }
    /// How far away a point is. What is beside it is nearer than what is above or below.
    fn distance(&self, p: Point) -> f32 {
        let r = self.rect;
        let (dx, dy) = ((r.x - p.x).max(p.x - r.right()).max(0.0), (r.y - p.y).max(p.y - r.bottom()).max(0.0));
        dx + dy * 1000.0
    }
}
fn pieces<S: 'static>(el: &El<S>, area: &Area, out: &mut Vec<Piece>) {
    if let Some((text, look)) = area.texts.borrow().get(&el.node.id) {
        out.push(Piece { id: el.node.id, rect: el.node.window_rect(), text: text.clone(), look: look.clone() });
    }
    if !el.w.inert() {
        el.reading_order().for_each(|c| pieces(c, area, out));
    }
}

/// A text by its place in reading order, and an offset in it.
type Place = (usize, usize);

struct SelectionArea;
#[derive(Default)]
struct AreaState {
    area: Rc<Area>,
    /// Where the selection starts and ends, in the order in which that was chosen.
    ends: Option<[(Id, usize); 2]>,
    /// What the press selected: nothing, a word or a paragraph.
    drag: Option<(u32, Place, Place)>,
    over_text: bool,
    menu: ContextMenuState,
    /// Chosen from the menu: copying, or selecting everything.
    chosen: Rc<Cell<Option<bool>>>,
}
impl AreaState {
    fn pieces<S: 'static>(&self, cx: &EventCx<S>) -> Vec<Piece> {
        let mut all = Vec::new();
        cx.children.iter().for_each(|c| pieces(c, &self.area, &mut all));
        all
    }
    fn select<S: 'static>(&mut self, cx: &mut EventCx<S>, all: &[Piece], from: Place, to: Place) {
        self.ends = Some([from, to].map(|(i, at)| (all[i].id, at)));
        let (from, to) = (from.min(to), from.max(to));
        let within = |i: usize| {
            let start = if i == from.0 { from.1 } else { 0 };
            start..if i == to.0 { to.1 } else { all[i].text.len() }
        };
        let ranges = (from.0..=to.0).map(|i| (all[i].id, within(i))).filter(|r| !r.1.is_empty());
        self.area.selected.replace(ranges.collect());
        cx.request_frame();
    }
    fn clear<S: 'static>(&mut self, cx: &mut EventCx<S>) {
        (self.ends, self.drag) = (None, None);
        self.area.selected.borrow_mut().clear();
        cx.request_frame();
    }
    fn select_all<S: 'static>(&mut self, cx: &mut EventCx<S>) {
        let all = self.pieces(cx);
        if let Some(last) = all.len().checked_sub(1) {
            self.select(cx, &all, (0, 0), (last, all[last].text.len()));
        }
    }
    fn copied<S: 'static>(&self, cx: &EventCx<S>) -> String {
        let (mut out, mut before) = (String::new(), None::<Rect>);
        for p in self.pieces(cx) {
            let Some(part) = self.area.selected(p.id) else { continue };
            out.push_str(match before {
                None => "",
                Some(b) if p.rect.y < b.bottom() - 1.0 && p.rect.bottom() > b.y + 1.0 => " ",
                // Paragraphs with space between them keep some of it.
                Some(b) if p.rect.y - b.bottom() > 6.0 => "\n\n",
                Some(_) => "\n",
            });
            out.push_str(p.text.get(part).unwrap_or_default());
            before = Some(p.rect);
        }
        out
    }
    /// What is at a point: a place, or everything around it that a double or triple click
    /// selects.
    fn unit<S: 'static>(cx: &EventCx<S>, all: &[Piece], p: Point, clicks: u32) -> Option<(Place, Place)> {
        let near = |a: &usize, b: &usize| all[*a].distance(p).total_cmp(&all[*b].distance(p));
        let i = (0..all.len()).min_by(near)?;
        let (sys, mut doc) = (cx.text_system(), all[i].document());
        let sys = &mut *sys.borrow_mut();
        let (r, w) = (all[i].rect, doc.layout(sys, 0).size().w);
        let left = if all[i].look.direction.is_rtl() { r.right() - w } else { r.x };
        let at = p - pt(left, r.y);
        let r = match clicks {
            1 => {
                let at = doc.hit(sys, at).at;
                at..at
            }
            2 => doc.word_at(sys, at),
            _ => doc.paragraph_at(sys, at),
        };
        Some(((i, r.start), (i, r.end)))
    }
    fn press<S: 'static>(&mut self, cx: &mut EventCx<S>, p: &PointerEvent, at: Point) {
        let all = self.pieces(cx);
        let clicks = (p.clicks.max(1) - 1) % 3 + 1;
        let Some((mut from, mut to)) = Self::unit(cx, &all, at, clicks) else { return };
        let anchor = self.ends.and_then(|[a, _]| Some((all.iter().position(|p| p.id == a.0)?, a.1)));
        if let Some(a) = anchor.filter(|_| p.mods.shift && clicks == 1) {
            (from, to) = (a, a);
        }
        self.drag = Some((clicks, from, to));
        self.extend(cx, at);
        cx.focus();
    }
    fn extend<S: 'static>(&mut self, cx: &mut EventCx<S>, at: Point) {
        let all = self.pieces(cx);
        let Some((clicks, from, to)) = self.drag.filter(|d| d.2.0 < all.len()) else { return };
        let Some((a, b)) = Self::unit(cx, &all, at, clicks) else { return };
        if a < from { self.select(cx, &all, to, a) } else { self.select(cx, &all, from, b.max(to)) }
    }
    fn copy<S: 'static>(&self, cx: &mut EventCx<S>) {
        let t = self.copied(cx);
        cx.cx().set_clipboard(t);
    }
    fn is_empty(&self) -> bool {
        self.area.selected.borrow().is_empty()
    }
}

impl<S: 'static> Widget<S> for SelectionArea {
    type State = AreaState;
    fn build(&mut self, st: &mut AreaState, cx: &mut BuildCx<S>) {
        // They come back when they are laid out, those that are still there.
        st.area.texts.borrow_mut().clear();
        let area = st.area.clone();
        let content = cx.children.remove(0);
        cx.children.push(wrap(content, EnvMod(Rc::new(move |e| e.area = Some(area.clone())))));
        if st.menu.is_open() {
            let item = |label, icon, keys, all| {
                let chosen = st.chosen.clone();
                menu_item(tr(label)).icon(icon).shortcut(keys).on_select(move |_: &mut S, _| chosen.set(Some(all)))
            };
            let copy = item("Copy", icons::COPY, "cmd+c", false).disabled(st.is_empty());
            st.menu.show(cx, &menu([copy, item("Select all", icons::TEXT_CURSOR, "cmd+a", true)]));
        }
    }
    fn paint(&mut self, st: &mut AreaState, cx: &mut PaintCx<S>) {
        if cx.core.focus == Some(cx.id()) {
            cx.core.edits = Edits::new(|c| match c {
                EditCommand::Copy => !st.is_empty(),
                c => c == EditCommand::SelectAll,
            });
        }
        cx.paint_children();
        st.area.tidy(cx.children);
    }
    fn event(&mut self, st: &mut AreaState, cx: &mut EventCx<S>, e: &Event) {
        // Text is the same whichever way the interface runs.
        let real = |cx: &EventCx<S>, p: Point| cx.node.to_window(Rect::from_origin_size(p, Size::ZERO)).origin();
        if let Event::PointerDown(p) = e
            && p.button == PointerButton::Secondary
        {
            let (all, at) = (st.pieces(cx), real(cx, p.pos));
            if let Some((from, to)) = AreaState::unit(cx, &all, at, 2) {
                let part = st.area.selected(all[from.0].id);
                if part.is_none_or(|part| part.start > from.1 || part.end < to.1) {
                    st.select(cx, &all, from, to);
                }
                cx.focus();
            }
        }
        let own = cx.bounds();
        if st.menu.event(cx, e, |_| own) {
            if matches!(e, Event::OverlayDismissed(_)) {
                cx.focus();
                match st.chosen.take() {
                    Some(true) => st.select_all(cx),
                    Some(false) => st.copy(cx),
                    None => {}
                }
            }
            return;
        }
        match e {
            // A finger scrolls. It selects by resting on a word.
            Event::PointerDown(p) if p.button == PointerButton::Primary && !p.touch => {
                cx.capture_pointer();
                cx.stop();
                st.press(cx, p, real(cx, p.pos));
            }
            Event::PointerDown(p) if p.touch && !st.is_empty() => st.clear(cx),
            Event::PointerMove(p) => {
                if st.drag.is_some() {
                    st.extend(cx, real(cx, p.pos));
                    // Dragged past the edge, it goes on.
                    cx.scroll_into_view(Rect::from_center_size(p.pos - own.origin(), Size::square(1.0)));
                }
                let at = real(cx, p.pos);
                st.over_text = st.pieces(cx).iter().any(|t| t.rect.contains(at));
            }
            Event::PointerUp(p) if st.drag.take().is_some() => {
                if st.is_empty() {
                    cx.pass_click(p);
                } else if Clipboard::PRIMARY {
                    cx.core.clipboard.set_primary(&st.copied(cx));
                }
            }
            Event::PointerCancel => st.drag = None,
            // It gets the focus where it was pressed, which is in view.
            Event::ScrollIntoView(r) if cx.is_own_place(*r) => cx.stop(),
            Event::KeyDown(k) if cx.is_focused() => {
                let k = &cx.real_key(k);
                match () {
                    _ if asks_for(k, "c") && !st.is_empty() => st.copy(cx),
                    _ if k.is(NamedKey::Copy) && !st.is_empty() => st.copy(cx),
                    _ if asks_for(k, "a") => st.select_all(cx),
                    _ if k.is(NamedKey::Escape) && !st.is_empty() => st.clear(cx),
                    _ => return,
                }
                cx.stop();
            }
            Event::FocusOut if !st.menu.is_open() => st.clear(cx),
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn cursor(&self, st: &AreaState) -> Option<Cursor> {
        (st.over_text || st.drag.is_some()).then_some(Cursor::Text)
    }
}
fn asks_for(k: &KeyEvent, letter: &str) -> bool {
    k.mods == crate::Modifiers::COMMAND && matches!(&k.key, Key::Character(c) if c.eq_ignore_ascii_case(letter))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraints, Harness, LayoutCx, column, lazy_list, selection_area, text};

    #[test]
    fn rows_that_were_scrolled_away_are_forgotten() {
        /// Shows what the area knows to the test.
        struct Spy(Rc<RefCell<Rc<Area>>>);
        impl Widget<()> for Spy {
            type State = ();
            fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<()>, _: Constraints) -> Size {
                self.0.replace(cx.env().area.clone().expect("it is within the area"));
                Size::ZERO
            }
        }
        let area: Rc<RefCell<Rc<Area>>> = Rc::default();
        let spy = area.clone();
        let mut h = Harness::with_size((), 300.0, 400.0, move |_, _| {
            let list = lazy_list(1_000_000, |_: &(), i| text(format!("row {i}"))).row_height(20.0);
            selection_area(column((El::new(Spy(spy.clone())), list.flex(1.0)))).el()
        });
        for _ in 0..1000 {
            h.wheel(pt(100.0, 200.0), -400.0);
        }
        let known = area.borrow().texts.borrow().len();
        assert!(known > 10 && known < 1000, "{known}");
        h.click(pt(100.0, 200.0));
        h.shortcut("cmd+a");
        assert!(area.borrow().selected.borrow().len() > 10);
    }
}
