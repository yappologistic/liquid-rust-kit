//! The knobs that a finger can move the ends of a selection with.

use std::cell::Cell;
use std::rc::Rc;

use crate::{
    BuildCx, Constraints, Corners, El, Env, Event, EventCx, LayoutCx, LayoutDirection, Overlay, PaintCx, Placement,
    Point, PointerButton, Rect, Size, Transition, Widget, pt, rect,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    /// Above the first character.
    Start,
    /// Below the last one.
    End,
    /// Below the caret, while nothing is selected.
    Caret,
}

/// Where a handle is shown: the line box at its place in the text, in window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spot {
    pub line: Rect,
    pub side: Side,
    /// In text that runs from right to left.
    pub rtl: bool,
}
impl Spot {
    const RADIUS: f32 = 6.0;
    /// Comfortable for a fingertip.
    const TARGET: f32 = 44.0;

    fn knob(&self) -> Point {
        let l = self.line;
        match self.side {
            Side::Start => pt(l.x, l.y - Self::RADIUS + 1.0),
            Side::End => pt(l.x, l.bottom() + Self::RADIUS - 1.0),
            Side::Caret => pt(l.x, l.bottom() + Self::RADIUS + 2.0),
        }
    }
    /// Leans away from the selection, so that the handles of a short word do not get in
    /// each other's way.
    fn target(&self) -> Rect {
        let out = if self.rtl { -10.0 } else { 10.0 };
        let lean = match self.side {
            Side::Start => pt(-out, -4.0),
            Side::End => pt(out, 4.0),
            Side::Caret => pt(0.0, 8.0),
        };
        Rect::from_center_size(self.knob() + lean, Size::square(Self::TARGET))
    }
}

/// A finger on a handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pull {
    pub handle: usize,
    pub from: Point,
    pub to: Point,
    pub ended: bool,
}

/// What the text and its handles tell each other. The text says where they are while it
/// paints, which is before they do, and at the same time learns where fingers went.
#[derive(Default)]
pub(super) struct Handles {
    pub spots: [Cell<Option<Spot>>; 2],
    pub pull: Cell<Option<Pull>>,
}
impl Handles {
    /// Floats above everything, because handles stick out of the field and its
    /// surroundings.
    pub fn show<S: 'static>(self: &Rc<Self>, cx: &mut BuildCx<S>) {
        let handles = (0..2).map(|i| El::new(Handle { all: self.clone(), i })).collect();
        let o = Overlay::new(El::with_children(Pair(self.clone()), handles)).key(crate::key_of("handles"));
        let o = o.placement(Placement::At(Point::ZERO)).transition(Transition::None);
        cx.overlay(o.modal(false).dismissable(false).take_focus(false));
    }
    pub fn hide(&self) {
        self.spots.iter().for_each(|s| s.set(None));
        self.pull.set(None);
    }
}

/// Takes no space, so that a press beside the handles counts as outside.
struct Pair(Rc<Handles>);
impl<S: 'static> Widget<S> for Pair {
    type State = ();
    fn env(&self, env: &mut Env) {
        // Places in text are in real window coordinates.
        env.direction = LayoutDirection::LeftToRight;
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, _: Constraints) -> Size {
        for i in 0..2 {
            cx.layout_child(i, Constraints::tight(Size::square(Spot::TARGET)));
        }
        Size::ZERO
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        for (i, s) in self.0.spots.iter().enumerate() {
            if let Some(s) = s.get() {
                cx.place_child(i, s.target().origin() - cx.bounds().origin());
                cx.paint_child(i);
            }
        }
    }
}

struct Handle {
    all: Rc<Handles>,
    i: usize,
}
impl<S: 'static> Widget<S> for Handle {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let Some(s) = self.all.spots[self.i].get() else { return };
        let c = cx.env().tint_bar();
        let knob = Rect::from_center_size(s.knob(), Size::square(Spot::RADIUS * 2.0));
        if s.side != Side::Caret {
            cx.scene.fill(rect(s.line.x - 1.0, s.line.y, 2.0, s.line.h), 0.0, c);
        }
        cx.scene.fill(knob, Corners::CAPSULE, c);
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.lock_pointer();
                cx.stop();
                self.all.pull.set(Some(Pull { handle: self.i, from: p.pos, to: p.pos, ended: false }));
            }
            Event::PointerMove(p) if cx.has_pointer() => {
                self.all.pull.set(self.all.pull.get().map(|l| Pull { to: p.pos, ..l }));
            }
            Event::PointerUp(_) | Event::PointerCancel => {
                self.all.pull.set(self.all.pull.get().map(|l| Pull { ended: true, ..l }));
            }
            _ => return,
        }
        cx.request_frame();
    }
    /// The mouse does not need handles.
    fn hit_test_touch(&self) -> bool {
        self.all.spots[self.i].get().is_some()
    }
}
