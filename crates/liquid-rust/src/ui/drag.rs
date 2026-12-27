//! Carries views to others while the pointer drags them.

use std::any::Any;
use std::rc::Rc;

use super::{Layer, Ui};
use crate::el::{Constraints, El, Id};
use crate::event::*;
use crate::widgets::drag::{Load, Part, place_at, shape};
use crate::widgets::menu::on_new_surface;
use crate::{Animated, Color, Corners, Cursor, Cx, Env, Point, Rect, Scene, Size, Spring, View, pt};

/// How far a mouse has to move to pick a view up.
const LIFT: f32 = 4.0;
/// How far from the edge of something that scrolls the pointer makes it do so.
const ZONE: f32 = 48.0;
/// Everything smaller than this can be seen whole beneath a pointer.
const LARGEST: Size = Size::new(320.0, 240.0);

/// A press on something that can be dragged.
pub(super) struct Offer {
    source: Id,
    at: Point,
}
pub(super) struct Drag {
    source: Id,
    value: Rc<dyn Any>,
    /// What is carried, where it was picked up.
    picture: Scene,
    from: Rect,
    shape: Corners,
    back: Color,
    /// It is not a picture of the view itself, which stays where it is.
    own_preview: bool,
    start: Point,
    /// The pointer has been elsewhere, so letting go means something.
    moved: bool,
    way: Way,
    offset: Animated<Point>,
    lift: Animated<f32>,
    last: f64,
}
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Held,
    /// Nothing took it.
    Back,
    Landed,
}

impl<S: 'static> Ui<S> {
    /// Whether the pointer carries something.
    pub(super) fn carries(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.way == Way::Held)
    }
    /// The element at the end of `path` and those around it, from the outside in.
    pub(super) fn along(&self, (layer, path): &(Layer, Vec<usize>)) -> Vec<&El<S>> {
        let mut el = self.tree(*layer);
        let mut all: Vec<_> = el.into_iter().collect();
        for i in path {
            el = el.and_then(|e| e.children.get(*i));
            all.extend(el);
        }
        all
    }

    /// Notes what a press could drag.
    pub(super) fn offer_drag(&mut self, at: Point) {
        (self.offer, self.core.can_carry) = (None, false);
        let Some(hit) = self.hits(at).into_iter().next() else { return };
        let all = self.along(&hit);
        let Some(i) = all.iter().rposition(|e| matches!(e.part, Some(Part::Source(_)))) else { return };
        // A control inside that follows the pointer needs it for itself.
        let busy = self.core.capture.is_some_and(|c| all[i + 1..].iter().any(|e| e.node.id == c));
        if !all[i].node.env.disabled && (!busy || self.core.soft_press) {
            self.offer = Some(Offer { source: all[i].node.id, at });
            self.core.can_carry = true;
        }
    }
    /// Picks a view up once the pointer has gone far enough.
    pub(super) fn pull(&mut self, app: &mut S) {
        let Some((o, p)) = self.offer.as_ref().zip(self.pointer) else { return };
        let ready = if self.core.capture_locked {
            // A list that can be reordered moves the row by itself while it is inside.
            let holder = self.core.capture.and_then(|c| self.rect_of(c));
            holder.is_some_and(|r| !r.expand(8.0).contains(p))
        } else {
            // Fingers have to rest first, since they may want to scroll.
            !self.core.pointer_is_touch && o.at.distance(p) >= LIFT
        };
        // The picture of it is taken where it belongs.
        let flies = self.locate(o.source).is_some_and(|at| self.flight(at.0).is_some());
        if ready && !flies {
            self.pick_up(app);
        }
    }
    /// Picks up what was pressed. Returns whether there was anything.
    pub(super) fn pick_up(&mut self, app: &mut S) -> bool {
        let Some(Offer { source, at: start }) = self.offer.take() else { return false };
        self.cancel_press(app);
        // The press may have changed what is selected.
        self.catch_up(app);
        (self.drag, self.core.dragged) = (None, None);
        let Some(at) = self.locate(source) else { return false };
        let Some((load, env, own)) = self.along(&at).last().and_then(|e| match &e.part {
            Some(Part::Source(f)) => Some((f(app), e.node.env.clone(), e.children[0].shape)),
            _ => None,
        }) else {
            return false;
        };
        self.warn_if_useless(&load);
        let mut picture = Scene::new();
        let own_preview = load.preview.is_some();
        let (from, shape) = match load.preview {
            Some(el) => (self.draw_preview(app, el, &env, start, &mut picture), 12.0.into()),
            None => {
                let tree = match at.0 {
                    Layer::Root => self.root.as_mut(),
                    Layer::Overlay(i) => self.overlays.get_mut(i).map(|o| &mut o.spec.content),
                };
                let Some(el) = tree.and_then(|t| t.at_mut(&at.1)) else { return false };
                el.children[0].picture(&mut self.core, &mut picture);
                let r = el.node.window_rect();
                (r, shape(&env, own, r))
            }
        };
        // The text of a selected row is made for the colour of the selection.
        let k = &env.theme.colors;
        let selected = env.row && env.foreground.is_some() && !own_preview;
        let back = match () {
            _ if selected => env.theme.fill_color(env.tint).0,
            _ if env.theme.is_dark() => k.raised,
            _ => k.surface,
        };
        self.drag = Some(Drag {
            source,
            value: load.value,
            picture,
            from,
            shape,
            back,
            own_preview,
            start,
            moved: false,
            way: Way::Held,
            offset: Animated::new(Point::ZERO),
            lift: Animated::new(0.0),
            last: self.core.now,
        });
        // What has a preview of its own may stand for more than this one view.
        self.core.dragged = (!own_preview).then_some(source);
        self.update_hover(app);
        self.carry(app);
        true
    }
    /// Finds a mistake that is easy to make, such as dragging a `&str` to what takes a `String`.
    fn warn_if_useless(&mut self, load: &Load<S>) {
        fn any<S>(el: &El<S>, f: &impl Fn(&El<S>) -> bool) -> bool {
            f(el) || el.children.iter().any(|c| any(c, f))
        }
        let takes = |e: &El<S>| matches!(&e.part, Some(Part::Target(t)) if t.type_name == load.type_name);
        if !self.trees().any(|t| any(t, &takes)) {
            let m = format!("nothing in the window takes a `{}` that is dropped on it", load.type_name);
            self.core.mistake(m);
        }
    }
    /// Draws the preview an app has made, next to the pointer. Returns where it is.
    fn draw_preview(&mut self, app: &S, el: El<S>, env: &Env, at: Point, scene: &mut Scene) -> Rect {
        let mut env = env.clone();
        on_new_surface(&mut env);
        (env.disabled, env.on_glass, env.row) = (false, false, false);
        let mut el = el.padding((8.0, 12.0));
        // Nobody can use it, so it has no menus or shortcuts.
        let mut own = Default::default();
        el.attach_root(Id(2), &Rc::new(env), &mut self.core, &mut own);
        let s = el.do_layout(Constraints::up_to(LARGEST), app, &mut self.core, &mut own);
        // It leaves the place that would take it in view, and a finger does not cover it.
        el.node.pos = match self.core.pointer_is_touch {
            true => at - pt(s.w / 2.0, s.h + 30.0),
            false if el.node.env.direction.is_rtl() => at + pt(-s.w - 6.0, 8.0),
            false => at + pt(6.0, 8.0),
        };
        el.do_paint(Point::ZERO, &mut self.core, scene);
        el.node.window_rect()
    }

    /// The pointer has moved, or something beneath it has.
    pub(super) fn carry(&mut self, app: &S) {
        let Some(p) = self.pointer.filter(|_| self.carries()) else { return };
        let target = self.target_at(app, p);
        if let Some(d) = &mut self.drag {
            d.moved |= d.start.distance(p) > 9.0;
        }
        let source = self.drag.as_ref().map(|d| d.source);
        let place = target.zip(source).and_then(|(id, source)| {
            let el = self.find(id)?;
            let column = matches!(&el.part, Some(Part::Target(t)) if t.between).then(|| &el.children[0])?;
            let p = self.locate(id).map_or(p, |at| self.laid_out(at.0, p));
            Some(place_at(column, source, p.y))
        });
        self.core.frame |= self.core.drop_target != target || self.core.drop_place != place;
        (self.core.drop_target, self.core.drop_place) = (target, place);
        self.core.cursor = Cursor::Grabbing;
    }
    fn target_at(&self, app: &S, p: Point) -> Option<Id> {
        let d = self.drag.as_ref()?;
        let all = self.along(&self.hits(p).into_iter().next()?);
        // Back where it came from, it is not dropped on what is around it either.
        if all.iter().any(|e| e.node.id == d.source) {
            return None;
        }
        let takes = |e: &&&El<S>| match &e.part {
            Some(Part::Target(t)) => !e.node.env.disabled && (t.accepts)(app, &*d.value),
            _ => false,
        };
        all.iter().rev().find(takes).map(|e| e.node.id)
    }
    /// Lets go. Without `take`, everything stays as it was.
    pub(super) fn let_go(&mut self, app: &mut S, take: bool) {
        self.carry(app);
        self.core.dragged = None;
        let index = self.core.drop_place.take().map_or(0, |p| p.index);
        let target = self.core.drop_target.take().filter(|_| take);
        let Some(d) = self.drag.as_mut().filter(|d| d.way == Way::Held) else { return };
        let (value, moved) = (d.value.clone(), d.moved);
        d.way = if target.is_some() { Way::Landed } else { Way::Back };
        self.core.frame = true;
        let target = target.and_then(|id| match &self.find(id)?.part {
            Some(Part::Target(t)) => Some(t.clone()),
            _ => None,
        });
        if let Some(t) = target {
            (t.take)(app, &*value, index, &mut Cx { core: &mut self.core });
            (self.core.changed, self.core.rebuild) = (true, true);
        } else if take && !moved && self.core.pointer_is_touch {
            // A finger that only rested may have wanted the menu.
            self.pointer_button(app, PointerButton::Secondary, true);
            self.pointer_button(app, PointerButton::Secondary, false);
        }
        self.update_hover(app);
    }

    /// Scrolls whatever the pointer is near the edge of.
    pub(super) fn scroll_near_edges(&mut self, app: &mut S) {
        let now = self.core.now;
        let Some(d) = self.drag.as_mut().filter(|d| d.way == Way::Held) else { return };
        let dt = (now - std::mem::replace(&mut d.last, now)).clamp(0.0, 0.05) as f32;
        let Some(p) = self.pointer.filter(|_| d.moved) else { return };
        let mut areas = Vec::new();
        for hit in self.hits(p) {
            let p = self.laid_out(hit.0, p);
            for e in self.along(&hit).into_iter().rev().filter(|e| e.w.clips()) {
                let r = e.node.window_rect();
                // How far into the zone at either end. Small areas have small zones.
                let near = |v: f32, lo: f32, hi: f32| {
                    let zone = ZONE.min((hi - lo) / 4.0).max(1.0);
                    ((v - (hi - zone)).max(0.0) - (lo + zone - v).max(0.0)) / zone
                };
                let v = pt(near(p.x, r.x, r.right()), near(p.y, r.y, r.bottom()));
                if v != Point::ZERO && !areas.iter().any(|(id, _)| *id == e.node.id) {
                    areas.push((e.node.id, v * (700.0 * dt)));
                }
            }
        }
        for (id, d) in areas {
            // One direction at a time. The trace of the other says that this is no notch of a
            // wheel, which areas that only go sideways would take for themselves.
            let down = pt(f32::MIN_POSITIVE, -d.y);
            let along = pt(-d.x, 0.0);
            for delta in [down, along].into_iter().filter(|d| d.x.abs() + d.y.abs() > 0.001) {
                let e = WheelEvent { pos: p, delta, precise: false, phase: WheelPhase::Moved, mods: Modifiers::NONE };
                if self.send(app, id, &Event::Wheel(e), false) {
                    self.core.frame = true;
                    return;
                }
            }
        }
    }

    /// Draws what is carried above everything else.
    pub(super) fn paint_drag(&mut self) {
        let home = self.drag.as_ref().and_then(|d| self.rect_of(d.source));
        let Some(d) = &mut self.drag else { return };
        let calm = self.theme.reduce_motion;
        if d.way == Way::Back && home.is_none() {
            // It was scrolled away or removed.
            d.way = Way::Landed;
        }
        let (to, lift, spring) = match d.way {
            Way::Held => (self.pointer.map_or(Point::ZERO, |p| p - d.start), 1.0, Spring::INTERACTIVE),
            Way::Back => {
                let home = home.filter(|_| !d.own_preview).map_or(Point::ZERO, |h| h.origin() - d.from.origin());
                (home, 0.0, Spring::SMOOTH)
            }
            Way::Landed => (d.offset.value(), 0.0, Spring::QUICK),
        };
        let moves = self.core.animate(&mut d.offset, to, spring, calm);
        let lifts = self.core.animate(&mut d.lift, lift, if lift > 0.0 { Spring::SNAPPY } else { spring }, calm);
        if !moves && !lifts && d.way != Way::Held {
            self.drag = None;
            return;
        }
        self.core.frame |= moves || lifts;
        let (offset, lift) = (d.offset.value(), d.lift.value().max(0.0));
        // Its own picture ends up where it came from. Anything else has to go.
        let stays = d.way != Way::Landed && !d.own_preview;
        let scale = if stays { 1.0 + 0.03 * lift } else { 0.75 + 0.25 * lift };
        let shown = if stays { 1.0 - 0.06 * lift } else { 0.94 * lift };
        let scene = &mut self.scene;
        scene.push_opacity(shown);
        scene.push_transform(scale, d.start, offset);
        let dark = self.theme.is_dark();
        let shadow = Color::black(if dark { 0.5 } else { 0.22 } * lift);
        scene.shadow(d.from, d.shape, 16.0, pt(0.0, 6.0), shadow, true);
        scene.fill(d.from, d.shape, d.back.fade((lift * 4.0).min(1.0)));
        scene.pop_transform();
        scene.picture(&d.picture, scale, d.start, offset);
        scene.pop_opacity();
    }
}
