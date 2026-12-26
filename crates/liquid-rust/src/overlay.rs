//! Content that floats above the window: menus, popovers, sheets, alerts, tooltips.

use std::hash::{BuildHasher, Hash};

use foldhash::quality::FixedState;
use std::rc::Rc;

use crate::el::{El, Id};
use crate::{Animated, Edge, Env, Point, Rect, Size, Spring, pt, rect};

/// Position along the edge an overlay is attached to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnchorAlign {
    /// At its left or top.
    Start,
    /// In the middle.
    #[default]
    Center,
    /// At its right or bottom.
    End,
}

/// Where an overlay goes. All placements are kept inside the window.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// Next to the element that declared it. Flips to the other side if there is
    /// more room there.
    Anchored { side: Edge, align: AnchorAlign, gap: f32 },
    /// Next to a rectangle in window coordinates.
    AnchoredTo { rect: Rect, side: Edge, align: AnchorAlign, gap: f32 },
    /// Top left corner at a point, as for context menus.
    At(Point),
    /// In the middle of the window.
    Center,
    /// Attached to an edge of the window at a distance, centred along it.
    Edge(Edge, f32),
    /// Covers the window.
    Fill,
}

/// How an overlay appears and disappears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transition {
    /// Grows out of what it belongs to. A glass panel flows out of a glass button like a drop,
    /// and back into it. Fades if motion is to be reduced.
    #[default]
    Pop,
    /// Grows out of the control that was just clicked, wherever that is, and back into it.
    /// Settles from slightly larger if there was none. For alerts and sheets.
    Zoom,
    /// Becomes visible where it is.
    Fade,
    /// Moves in from an edge of the window.
    Slide(Edge),
    /// Is there at once.
    None,
}
impl Transition {
    pub(crate) fn spring(self, leaving: bool) -> Spring {
        match self {
            _ if leaving => Spring::FADE,
            Transition::Pop => Spring::SNAPPY,
            Transition::Fade | Transition::None => Spring::FADE,
            Transition::Zoom | Transition::Slide(_) => Spring::PAGE,
        }
    }
}

/// Floating content declared with [`BuildCx::overlay`](crate::BuildCx::overlay).
///
/// The widget that declares an overlay owns it. When the user presses Escape or clicks
/// elsewhere, the owner receives [`Event::OverlayDismissed`](crate::Event) and decides
/// what to do, normally by not declaring the overlay in the next build.
#[must_use]
pub struct Overlay<S: 'static> {
    pub(crate) content: El<S>,
    pub(crate) key: u64,
    pub(crate) placement: Placement,
    pub(crate) transition: Transition,
    pub(crate) scrim: f32,
    pub(crate) modal: bool,
    pub(crate) dismissable: bool,
    pub(crate) take_focus: bool,
    pub(crate) match_width: bool,
    pub(crate) menu: bool,
    pub(crate) grow_from: Option<Point>,
    /// Moves up when there is a tab bar at the bottom of the window.
    pub(crate) above_tabs: bool,
}
impl<S: 'static> Overlay<S> {
    /// A modal overlay below its owner that closes on an outside click.
    pub fn new(content: El<S>) -> Self {
        Overlay {
            content,
            key: 0,
            placement: Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Center, gap: 8.0 },
            transition: Transition::Pop,
            scrim: 0.0,
            modal: true,
            dismissable: true,
            take_focus: true,
            match_width: false,
            menu: false,
            grow_from: None,
            above_tabs: false,
        }
    }
    /// Tells apart several overlays of one owner. Passed back when dismissed.
    pub fn key(mut self, k: u64) -> Self {
        self.key = k;
        self
    }
    /// Where it goes. The default is below its owner.
    pub fn placement(mut self, p: Placement) -> Self {
        self.placement = p;
        self
    }
    /// How it appears and disappears. The default is [`Transition::Pop`].
    pub fn transition(mut self, t: Transition) -> Self {
        self.transition = t;
        self
    }
    /// Darkens the window behind the overlay by this much, `0..=1`.
    pub fn scrim(mut self, a: f32) -> Self {
        self.scrim = a;
        self
    }
    /// Whether input to everything beneath is blocked.
    pub fn modal(mut self, m: bool) -> Self {
        self.modal = m;
        self
    }
    /// Whether Escape and clicks outside ask the owner to close it.
    pub fn dismissable(mut self, d: bool) -> Self {
        self.dismissable = d;
        self
    }
    /// Whether keyboard focus moves into the overlay when it opens. It returns to
    /// where it was when the overlay closes.
    pub fn take_focus(mut self, f: bool) -> Self {
        self.take_focus = f;
        self
    }
    /// Makes the content at least as wide as the anchor.
    pub fn match_width(mut self, m: bool) -> Self {
        self.match_width = m;
        self
    }
    /// The window position [`Transition::Pop`] grows from, instead of the anchor's edge.
    pub fn grow_from(mut self, p: Point) -> Self {
        self.grow_from = Some(p);
        self
    }
    /// Marks a menu, so that choosing an item in a submenu closes its parents too.
    pub fn menu(mut self) -> Self {
        self.menu = true;
        self
    }
}

/// How a panel is drawn while it is on its way. What paints it uses this, and so does what
/// finds out what was clicked, so that the two always agree.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    /// Its content is drawn at this size, seen from `anchor`, and then moved by `offset`.
    pub scale: f32,
    pub anchor: Point,
    pub offset: Point,
    /// What it covers of the window.
    pub shape: Rect,
    /// How much of its content can be seen, from 0 to 1.
    pub seen: f32,
}
impl Flight {
    /// Before it has been drawn for the first time.
    pub const AHEAD: Flight =
        Flight { scale: 1.0, anchor: Point::ZERO, offset: Point::ZERO, shape: Rect::ZERO, seen: 0.0 };

    /// Whether there is enough to see to know what one presses.
    pub fn is_clear(&self) -> bool {
        self.seen >= 0.5
    }
    /// Where something is drawn that the layout has at `r`.
    pub fn drawn(&self, r: Rect) -> Rect {
        let o = self.anchor + (r.origin() - self.anchor) * self.scale + self.offset;
        Rect::from_origin_size(o, Size::new(r.w * self.scale, r.h * self.scale))
    }
    /// Where the layout has what is drawn at `p`.
    pub fn laid_out(&self, p: Point) -> Point {
        self.anchor + (p - self.offset - self.anchor) / self.scale.max(0.01)
    }
}

pub(crate) struct Entry<S: 'static> {
    pub id: Id,
    pub owner: Id,
    pub env: Rc<Env>,
    pub spec: Overlay<S>,
    pub presence: Animated<f32>,
    pub leaving: bool,
    /// How much of it the user has left in view while dragging it away.
    pub shown: f32,
    /// The point the pop transition grows from.
    pub pivot: Point,
    /// What it belongs to and grows from, in window coordinates.
    pub from: Rect,
    /// What was clicked to open it, and where that is.
    pub source: Option<(Id, Rect)>,
    /// Whether it flows out of the glass of what it belongs to, once that is known. It stays
    /// that way until it has arrived.
    pub flows: Option<bool>,
    /// How it was drawn last, unless it was at rest.
    pub flight: Option<Flight>,
    pub restore_focus: Option<Id>,
    pub fresh: bool,
    /// Counts up, so that what opened later has a larger number.
    pub opened: u64,
}

impl<S: 'static> Entry<S> {
    /// Whether it is on its way out of what it belongs to, or back.
    pub fn grows(&self) -> bool {
        let rests = !self.leaving && self.presence.is_settled() && self.presence.value() == 1.0;
        let origin = match self.spec.transition {
            Transition::Pop => true,
            // Something as large as the panel is no place to come from.
            Transition::Zoom => self.source.is_some_and(|s| s.1.h < self.spec.content.node.size.h / 2.0),
            _ => false,
        };
        origin && !self.env.theme.reduce_motion && !rests
    }
}

/// Turns a string into an overlay or element key.
pub fn key_of(k: impl Hash) -> u64 {
    FixedState::default().hash_one(k)
}

const MARGIN: f32 = 8.0;

/// With less room than this beside its anchor, an overlay rather covers the anchor.
const LEAST: f32 = 200.0;

/// The space available to an overlay's content.
pub(crate) fn available(p: Placement, anchor: Rect, win: Size) -> Size {
    let full = Size::new((win.w - MARGIN * 2.0).max(0.0), (win.h - MARGIN * 2.0).max(0.0));
    match p {
        Placement::Fill => win,
        Placement::Anchored { side, gap, .. } | Placement::AnchoredTo { side, gap, .. } => match side {
            Edge::Top | Edge::Bottom => {
                let above = anchor.y - gap - MARGIN;
                let below = win.h - anchor.bottom() - gap - MARGIN;
                Size::new(full.w, above.max(below).clamp(LEAST.min(full.h), full.h))
            }
            Edge::Left | Edge::Right => {
                let left = anchor.x - gap - MARGIN;
                let right = win.w - anchor.right() - gap - MARGIN;
                Size::new(left.max(right).clamp(LEAST.min(full.w), full.w), full.h)
            }
        },
        Placement::Edge(e, d) => match e {
            Edge::Top | Edge::Bottom => Size::new((win.w - d * 2.0).max(0.0), (win.h - d - MARGIN).max(0.0)),
            Edge::Left | Edge::Right => Size::new((win.w - d - MARGIN).max(0.0), (win.h - d * 2.0).max(0.0)),
        },
        _ => full,
    }
}

/// What an overlay grows out of, if that is more than a point.
pub(crate) fn source(p: Placement, anchor: Rect, pivot: Point) -> Option<Rect> {
    match p {
        // Beside a row, such as a submenu.
        Placement::AnchoredTo { side: Edge::Left | Edge::Right, .. } => {
            Some(Rect::from_center_size(pt(pivot.x, anchor.center().y), Size::new(24.0, anchor.h)))
        }
        Placement::Anchored { .. } | Placement::AnchoredTo { .. } => Some(anchor),
        _ => None,
    }
}

/// Returns the content's rectangle and the point it grows from.
pub(crate) fn place(p: Placement, anchor: Rect, s: Size, win: Size) -> (Rect, Point) {
    let clamp = |v: f32, len: f32, max: f32| v.min(max - MARGIN - len).max(MARGIN);
    match p {
        Placement::Fill => (rect(0.0, 0.0, s.w, s.h), pt(win.w / 2.0, win.h / 2.0)),
        Placement::Center => {
            let r = rect(((win.w - s.w) / 2.0).round(), ((win.h - s.h) / 2.0).round(), s.w, s.h);
            (r, r.center())
        }
        Placement::At(o) => {
            // Menus open towards the free side, like native ones.
            let x = if o.x + s.w > win.w - MARGIN { o.x - s.w } else { o.x };
            let y = if o.y + s.h > win.h - MARGIN { o.y - s.h } else { o.y };
            (rect(clamp(x, s.w, win.w), clamp(y, s.h, win.h), s.w, s.h), o)
        }
        Placement::Edge(e, d) => {
            let (cx, cy) = (((win.w - s.w) / 2.0).round(), ((win.h - s.h) / 2.0).round());
            let r = match e {
                Edge::Top => rect(cx, d, s.w, s.h),
                Edge::Bottom => rect(cx, win.h - d - s.h, s.w, s.h),
                Edge::Left => rect(d, cy, s.w, s.h),
                Edge::Right => rect(win.w - d - s.w, cy, s.w, s.h),
            };
            (r, r.center())
        }
        Placement::Anchored { side, align, gap } | Placement::AnchoredTo { side, align, gap, .. } => {
            let a = anchor;
            let flip = |need: f32, here: f32, there: f32| need > here && there > here;
            let side = match side {
                Edge::Bottom if flip(s.h + gap + MARGIN, win.h - a.bottom(), a.y) => Edge::Top,
                Edge::Top if flip(s.h + gap + MARGIN, a.y, win.h - a.bottom()) => Edge::Bottom,
                Edge::Right if flip(s.w + gap + MARGIN, win.w - a.right(), a.x) => Edge::Left,
                Edge::Left if flip(s.w + gap + MARGIN, a.x, win.w - a.right()) => Edge::Right,
                other => other,
            };
            let along = |start: f32, len: f32, own: f32| match align {
                AnchorAlign::Start => start,
                AnchorAlign::Center => start + (len - own) / 2.0,
                AnchorAlign::End => start + len - own,
            };
            let (x, y) = match side {
                Edge::Top => (along(a.x, a.w, s.w), a.y - gap - s.h),
                Edge::Bottom => (along(a.x, a.w, s.w), a.bottom() + gap),
                Edge::Left => (a.x - gap - s.w, along(a.y, a.h, s.h)),
                Edge::Right => (a.right() + gap, along(a.y, a.h, s.h)),
            };
            let r = rect(clamp(x, s.w, win.w).round(), clamp(y, s.h, win.h).round(), s.w, s.h);
            let c = a.center();
            let pivot = match side {
                Edge::Top => pt(c.x.clamp(r.x, r.right()), r.bottom()),
                Edge::Bottom => pt(c.x.clamp(r.x, r.right()), r.y),
                Edge::Left => pt(r.right(), c.y.clamp(r.y, r.bottom())),
                Edge::Right => pt(r.x, c.y.clamp(r.y, r.bottom())),
            };
            (r, pivot)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_overlays_flip_and_stay_inside() {
        let win = Size::new(400.0, 300.0);
        let p = Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Start, gap: 4.0 };
        let s = Size::new(120.0, 100.0);
        let (r, _) = place(p, rect(20.0, 20.0, 60.0, 30.0), s, win);
        assert_eq!((r.x, r.y), (20.0, 54.0));
        let (r, pivot) = place(p, rect(350.0, 250.0, 40.0, 30.0), s, win);
        assert_eq!(r.y, 146.0);
        assert!(r.right() <= 392.0);
        assert_eq!(pivot.y, r.bottom());
        // Larger than the window: pinned to the top left margin.
        let (r, _) = place(p, rect(0.0, 0.0, 10.0, 10.0), Size::new(900.0, 900.0), win);
        assert_eq!((r.x, r.y), (8.0, 8.0));
        // No room on either side: it covers the anchor instead of becoming tiny.
        let a = rect(0.0, 0.0, 400.0, 300.0);
        let most = available(p, a, win);
        let (r, _) = place(p, a, most, win);
        assert_eq!((most.h, r.bottom()), (LEAST, 292.0));
    }
}
