//! Panels that flow out of what they belong to like a drop, and back into it.

use crate::core::Core;
use crate::overlay::{Entry, Flight, Transition};
use crate::{Corners, Glass, GlassShape, Point, Rect, Scene, Size, pt, rect};

/// How close two drops have to be to flow together, when that is strongest.
const FLOW: f32 = 28.0;

/// How far a panel has grown when it has let go of its button.
const APART: f32 = 0.9;

/// Draws a panel on its way, with `t` going from 0, where it still is the button, to 1.
pub(super) fn paint<S: 'static>(o: &mut Entry<S>, core: &mut Core, scene: &mut Scene, t: f32) {
    let t = t.max(0.0);
    let mut panel = Scene::new();
    // What is noted down while it draws would count from the start of this scene.
    let marks = std::mem::take(&mut core.marks);
    o.spec.content.do_paint(Point::ZERO, core, &mut panel);
    core.marks = marks;
    let Some((glass, content)) = panel.take_glass() else {
        let (scale, seen) = (0.72 + 0.28 * t, (t * 1.8).min(1.0));
        let mut f = Flight { scale, anchor: o.pivot, seen, ..Flight::AHEAD };
        f.shape = f.drawn(o.spec.content.node.window_rect());
        o.flight = Some(f);
        scene.push_appearance(seen);
        scene.picture(&panel, f.scale, f.anchor, f.offset);
        scene.pop_opacity();
        return;
    };
    let to = glass.bounds();
    let button = button(o, core, scene, &glass);
    let flows = *o.flows.get_or_insert(button.is_some());
    let from = match &button {
        Some((b, _)) if b.shapes[0].rect.w < o.from.w * 1.3 => b.shapes[0],
        // One of several on the same glass.
        _ if flows => GlassShape { rect: o.from, radii: Corners::all(o.from.h / 2.0) },
        _ => seed(o, to),
    };
    let drop = between(from.rect, to, t);
    let shape = |s: &GlassShape| GlassShape {
        rect: between(from.rect, s.rect, t),
        radii: mix(round(from), round(*s), t.min(1.0)),
    };
    let grown = Glass { shapes: glass.shapes.iter().map(shape).collect(), ..glass.clone() };
    match button {
        Some((b, on_it)) => {
            flow(scene, b, grown, t);
            scene.picture(&on_it, 1.0, Point::ZERO, Point::ZERO);
        }
        None if flows => scene.glass(grown),
        None => scene.glass(grown.opacity(glass.opacity * (t * 3.0).min(1.0))),
    }
    // What is on it stays with the side that faces the button.
    let near = from.rect.center();
    let part = pt(share(near.x, to.x, to.w), share(near.y, to.y, to.h));
    let at = |r: Rect| pt(r.x + r.w * part.x, r.y + r.h * part.y);
    // As wide as the drop, but at least half as large as it will be. One flows into the other.
    let wide = drop.w / to.w;
    let scale = 0.5 + 0.5 * (wide - 0.5 + ((wide - 0.5).powi(2) + 0.006 * (1.0 - wide).powi(2)).sqrt());
    scene.push_clip(drop, round(from).tl + (round(glass.shapes[0]).tl - round(from).tl) * t.min(1.0));
    let seen = smooth((t - 0.3) / 0.5);
    let f = Flight { scale, anchor: at(to), offset: at(drop) - at(to), shape: drop, seen };
    o.flight = Some(f);
    scene.push_opacity(seen);
    scene.picture(&content, f.scale, f.anchor, f.offset);
    scene.pop_opacity();
    scene.pop_clip();
}

/// Draws the button and the panel as one body of glass, which parts just before the end.
fn flow(scene: &mut Scene, button: Glass, mut panel: Glass, t: f32) {
    let on = (t / APART).min(1.0);
    let look = |k: f32| button.style.mix(&panel.style, smooth(k));
    if on < 1.0 {
        let style = look(on);
        panel.shapes.insert(0, button.shapes[0]);
        let merge = FLOW * (4.0 * on).min(1.0) * (1.0 - on) + panel.merge * on;
        scene.glass(Glass { shapes: panel.shapes, merge, style, ..button });
    } else {
        // They are two bodies again, and the button gets its own look back.
        let style = look(1.0 - ((t - APART) / (1.0 - APART)).min(1.0));
        scene.glass(Glass { style, ..button });
        scene.glass(panel);
    }
}

/// The glass that the panel can flow out of, and what is on it, taken out of the scene.
fn button<S: 'static>(o: &Entry<S>, core: &Core, scene: &mut Scene, panel: &Glass) -> Option<(Glass, Scene)> {
    if o.spec.scrim > 0.0 || o.flows == Some(false) {
        return None;
    }
    // It is empty if the button is gone or scrolled away. What is drawn there is something else.
    let items = core.marks.iter().find(|m| m.0 == o.owner && !m.1.is_empty())?.1.clone();
    scene.lift(items, o.from, panel)
}

/// Where a panel starts that has no glass to flow out of: as large as what it belongs to, but
/// beside it, so that its label can be read all the time.
fn seed<S: 'static>(o: &Entry<S>, to: Rect) -> GlassShape {
    if o.spec.transition == Transition::Zoom {
        // On its way through the window, it can start right on top.
        return GlassShape { rect: o.from, radii: Corners::all(o.from.h.min(40.0) / 2.0) };
    }
    let r = if o.from.is_empty() { Rect::from_center_size(o.pivot, Size::square(24.0)) } else { o.from };
    let (w, h) = (r.w.min(to.w), r.h.min(to.h / 2.0));
    let rect = rect(r.x.min(to.right() - w).max(to.x), r.y.min(to.bottom() - h).max(to.y), w, h);
    GlassShape { rect, radii: Corners::all(12.0) }
}

/// The side that leaves the button is a little behind the one that leads.
fn between(from: Rect, to: Rect, t: f32) -> Rect {
    let late = t * (0.55 + 0.45 * t);
    let edge = |a: f32, b: f32, outward: bool| a + (b - a) * if outward { t } else { late };
    let x = edge(from.x, to.x, to.x < from.x);
    let y = edge(from.y, to.y, to.y < from.y);
    let right = edge(from.right(), to.right(), to.right() > from.right());
    let bottom = edge(from.bottom(), to.bottom(), to.bottom() > from.bottom());
    rect(x, y, right - x, bottom - y)
}

/// Corners as they look: a radius cannot be more than half of a side.
fn round(s: GlassShape) -> Corners {
    s.radii.map(|r| r.min(s.rect.w / 2.0).min(s.rect.h / 2.0))
}
fn mix(a: Corners, b: Corners, t: f32) -> Corners {
    let f = |a: f32, b: f32| a + (b - a) * t;
    Corners { tl: f(a.tl, b.tl), tr: f(a.tr, b.tr), br: f(a.br, b.br), bl: f(a.bl, b.bl) }
}
/// How far along a length a position is.
fn share(at: f32, start: f32, len: f32) -> f32 {
    ((at - start) / len.max(1.0)).clamp(0.0, 1.0)
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_starts_as_the_button_and_ends_as_the_panel() {
        let (from, to) = (rect(300.0, 10.0, 40.0, 36.0), rect(150.0, 52.0, 220.0, 180.0));
        let same =
            |a: Rect, b: Rect| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs() < 0.01;
        assert!(same(between(from, to, 0.0), from));
        assert!(same(between(from, to, 1.0), to));
        // On the way, no edge turns back.
        let way: Vec<_> = (0..=20).map(|i| between(from, to, i as f32 / 20.0)).collect();
        for w in way.windows(2) {
            assert!(
                w[1].x <= w[0].x && w[1].y >= w[0].y && w[1].right() >= w[0].right() && w[1].bottom() > w[0].bottom()
            );
        }
    }
}
