//! Toolbars that stay in place while pages move beneath them, and turn into each other.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use crate::{Animated, Corners, Glass, GlassShape, GlassStyle, PaintCx, Point, Rect, Scene, Spring, pt, rect};

/// How close two groups have to be to flow together, when that is strongest.
const FLOW: f32 = 14.0;

/// A title that comes in follows the one that goes at this distance. Neither goes further than
/// this.
const GAP: f32 = 12.0;
const FURTHEST: f32 = 110.0;

/// With less of a toolbar than this, its controls can hardly be seen.
pub(super) const SEEN: f32 = 0.4;

/// Controls have less space, and must not run into those that stay.
const NUDGE: f32 = 14.0;

/// What a page stack and the toolbars of its pages share.
#[derive(Default)]
pub(super) struct Stage {
    /// How far the page that is being drawn is out of place, if its toolbar is to stay.
    pub shift: Cell<Option<f32>>,
    /// How much of that toolbar there is, up to 1.
    pub share: Cell<f32>,
    /// What a page that is on its way out still hides of the one that is being drawn.
    pub hidden: Cell<Option<Rect>>,
    /// The toolbar of the page that has just been drawn.
    pub bar: RefCell<Option<BarPicture>>,
}

/// A toolbar as it was drawn, taken apart.
#[derive(Default)]
pub(super) struct BarPicture {
    title: End,
    /// The left end and the right one.
    ends: [End; 2],
    window: Vec<Scene>,
}
/// Controls that stand together, or the title.
#[derive(Default)]
struct End {
    /// From the outside to the middle.
    glass: Vec<(GlassShape, GlassStyle, f32)>,
    items: Vec<Item>,
}
struct Item {
    scene: Scene,
    at: Rect,
    /// The glass that it lies on.
    on: Option<usize>,
}
/// The title, both ends in the direction of reading and the window's buttons.
pub(super) type Parts = [Range<usize>; 4];

impl BarPicture {
    /// Takes the toolbar out of the scene.
    pub fn take(scene: &mut Scene, parts: Parts, rtl: bool) -> Self {
        let [title, lead, trail, window] = parts.map(|p| scene.take(p));
        let (left, right) = if rtl { (trail, lead) } else { (lead, trail) };
        BarPicture { title: End::new(title, false), ends: [End::new(left, false), End::new(right, true)], window }
    }
}
impl End {
    fn new(parts: Vec<Scene>, right: bool) -> Self {
        let mut end = End::default();
        let mut rest = Vec::new();
        for mut part in parts {
            match part.take_glass() {
                Some((g, _)) => end.glass.extend(g.shapes.iter().map(|s| (*s, g.style, g.opacity))),
                None => rest.push(part),
            }
        }
        let outside = |r: Rect| if right { -r.right() } else { r.x };
        end.glass.sort_by(|a, b| outside(a.0.rect).total_cmp(&outside(b.0.rect)));
        let place = |scene: Scene| {
            let at = scene.bounds();
            let on = end.glass.iter().position(|g| g.0.rect.expand(0.5).contains_rect(&at));
            Item { scene, at, on }
        };
        end.items = rest.into_iter().map(place).collect();
        end
    }
}

/// A toolbar on its way in or out.
pub(super) struct Layer<'a> {
    pub bar: &'a BarPicture,
    /// How much of it there is. All of them together are 1.
    pub share: f32,
    /// Where its page is: from 1 when it is about to come in, over 0, to -1 when another one
    /// covers it. All of them are 0 while the page stays.
    pub way: f32,
}

/// Draws the toolbars as one, which is somewhere between all of them. Where `calm`, nothing
/// changes its place, and one fades into the other.
pub(super) fn blend(scene: &mut Scene, layers: &[Layer], calm: bool) {
    let moves = !calm && layers.iter().any(|l| l.way != 0.0);
    let mut each = |of: &dyn Fn(&BarPicture) -> &End, from: f32, distance: f32| {
        let ends: Vec<_> = layers.iter().map(|l| (of(l.bar), l.share, l.way * distance)).collect();
        blend_end(scene, &ends, calm, if moves { from } else { 0.4 });
    };
    // Both titles can be seen side by side.
    let width = |l: &Layer| l.bar.title.items.iter().map(|i| i.at.w).fold(0.0, f32::max);
    let distance = GAP + layers.iter().map(|l| width(l) * l.share).sum::<f32>();
    each(&|b| &b.title, 0.2, distance.min(FURTHEST));
    each(&|b| &b.ends[0], 0.28, NUDGE);
    each(&|b| &b.ends[1], 0.28, NUDGE);
    // These are the same everywhere.
    if let Some(l) = layers.iter().rfind(|l| !l.bar.window.is_empty()) {
        l.bar.window.iter().for_each(|w| scene.picture(w, 1.0, Point::ZERO, Point::ZERO));
    }
}

/// One end of a toolbar, how much of it there is and how far it is out of place.
type Share<'a> = (&'a End, f32, f32);

/// Something can be seen as soon as there is more of it than `from`.
fn blend_end(scene: &mut Scene, ends: &[Share], calm: bool, from: f32) {
    let motion = if calm { 0.0 } else { 1.0 };
    let same = |e: &Share| e.0.glass.iter().map(|g| g.0.rect).eq(ends[0].0.glass.iter().map(|g| g.0.rect));
    let glass = if calm && !ends.iter().all(same) {
        ends.iter().for_each(|e| drop(blend_glass(scene, &[*e], 0.0)));
        Vec::new()
    } else {
        blend_glass(scene, ends, motion)
    };
    for group in groups(ends, calm) {
        let share: f32 = group.iter().map(|(e, _)| ends[*e].1).sum();
        let (mut center, mut clip, mut aside) = (Point::ZERO, None, 0.0);
        for (e, i) in &group {
            let (end, share_of_it, shift) = ends[*e];
            let item = &end.items[*i];
            let own = item.at.center();
            // It moves along with the glass that it lies on.
            let at = item.on.filter(|_| !calm).map_or(own, |k| {
                clip = Some(glass[k]);
                carried(own, end.glass[k].0.rect, glass[k].rect)
            });
            let part = share_of_it / share.max(1.0e-4);
            center += at * part;
            aside += shift * part;
        }
        // What is in all of them stays.
        center.x += aside * (2.0 - 2.0 * share).clamp(0.0, 1.0);
        let (e, i) = group[0];
        let (item, shown) = (&ends[e].0.items[i], smooth((share - from) / 0.6));
        if let Some(c) = clip {
            scene.push_clip(c.rect, c.radii.tl.min(c.rect.h / 2.0));
        }
        scene.push_opacity(shown);
        scene.picture(&item.scene, 1.0 - 0.2 * motion * (1.0 - shown), item.at.center(), center - item.at.center());
        scene.pop_opacity();
        if clip.is_some() {
            scene.pop_clip();
        }
    }
}

/// Draws the glass and returns its shapes, from the outside to the middle.
fn blend_glass(scene: &mut Scene, ends: &[Share], motion: f32) -> Vec<GlassShape> {
    let mut ends: Vec<_> = ends.iter().filter(|e| !e.0.glass.is_empty()).map(|e| (&e.0.glass, e.1)).collect();
    let there: f32 = ends.iter().map(|e| e.1).sum();
    let most = ends.iter().map(|e| e.1).fold(0.0, f32::max);
    ends.iter_mut().for_each(|e| e.1 /= there.max(1.0e-4));
    // Where one of them has more groups than another, these part from its innermost one.
    let of = |e: usize, k: usize| ends[e].0[k.min(ends[e].0.len() - 1)];
    let bodies = ends.iter().map(|e| e.0.len()).max().unwrap_or(0);
    let mut all: Vec<Glass> = Vec::new();
    for k in 0..bodies {
        let mut now = (GlassShape { rect: Rect::ZERO, radii: Corners::ZERO }, of(0, k).1, 0.0);
        let mut sum = 0.0;
        for (e, (_, share)) in ends.iter().enumerate() {
            let (shape, style, opacity) = of(e, k);
            sum += share;
            now.0 = added(now.0, scaled(shape, *share));
            now.1 = now.1.mix(&style, if sum > 0.0 { share / sum } else { 0.0 });
            now.2 += opacity * share;
        }
        // Glass that comes out of nothing also grows a little.
        let less = 0.15 * motion * (there.min(1.0) - 1.0);
        now.0.rect = now.0.rect.expand_xy(now.0.rect.w * less, now.0.rect.h * less);
        // Only glass of the same colour can flow together.
        let alike = k > 0 && (0..ends.len()).all(|e| of(e, k).1.tint == of(e, k - 1).1.tint);
        match all.last_mut().filter(|_| alike) {
            Some(g) => g.shapes.push(now.0),
            None => all.push(Glass::new(now.0.rect, now.0.radii, now.1).opacity(now.2 * smooth(there))),
        }
    }
    let shapes = all.iter().flat_map(|g| g.shapes.clone()).collect();
    for g in all.into_iter().filter(|_| there > 0.001) {
        // Where groups still lie on each other, flowing together would only make them thicker.
        let apart = |w: &[GlassShape]| 1.0 - w[0].rect.intersect(&w[1].rect).w / (FLOW * 2.5);
        let apart = g.shapes.windows(2).map(apart).fold(1.0, f32::min).max(0.0);
        let merge = FLOW * apart * (4.0 * (1.0 - most)).clamp(0.0, 1.0);
        scene.glass(Glass { merge, ..g });
    }
    shapes
}

/// Items that are in several of the toolbars, as an end and an index in it, topmost first.
/// Such an item moves to its new place, while the others fade. Where it is `calm`, only what
/// has the same place already counts.
fn groups(ends: &[Share], calm: bool) -> Vec<Vec<(usize, usize)>> {
    let mut groups: Vec<Vec<(usize, usize)>> = Vec::new();
    for (e, (end, ..)) in ends.iter().enumerate().rev() {
        for (i, item) in end.items.iter().enumerate() {
            let same = |g: &&mut Vec<(usize, usize)>| {
                let other = &ends[g[0].0].0.items[g[0].1];
                let near = !calm || (other.at.center() - item.at.center()).length() < 0.5;
                near && g.iter().all(|m| m.0 != e) && other.scene.starts_like(&item.scene)
            };
            match groups.iter_mut().find(same) {
                Some(g) => g.push((e, i)),
                None => groups.push(vec![(e, i)]),
            }
        }
    }
    groups
}

/// Where a point of `from` is in `to`.
fn carried(p: Point, from: Rect, to: Rect) -> Point {
    let part = |at: f32, start: f32, len: f32| (at - start) / len.max(1.0);
    pt(to.x + to.w * part(p.x, from.x, from.w), to.y + to.h * part(p.y, from.y, from.h))
}
fn scaled(s: GlassShape, k: f32) -> GlassShape {
    let r = s.rect;
    let radii = s.radii.map(|c| c.min(r.w / 2.0).min(r.h / 2.0) * k);
    GlassShape { rect: rect(r.x * k, r.y * k, r.w * k, r.h * k), radii }
}
fn added(a: GlassShape, b: GlassShape) -> GlassShape {
    let (p, q, r, s) = (a.rect, b.rect, a.radii, b.radii);
    let radii = Corners { tl: r.tl + s.tl, tr: r.tr + s.tr, br: r.br + s.br, bl: r.bl + s.bl };
    GlassShape { rect: rect(p.x + q.x, p.y + q.y, p.w + q.w, p.h + q.h), radii }
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Lets a toolbar turn into itself with other controls.
#[derive(Default)]
pub(super) struct Morph {
    /// The controls there are, by name.
    controls: Vec<String>,
    /// What was drawn last.
    last: Option<(Scene, Parts)>,
    /// Earlier states that can still be seen, from the oldest on, and how far each had come.
    under: Vec<(BarPicture, Animated<f32>)>,
    now: Animated<f32>,
}
impl Morph {
    /// Tells which controls there are now.
    pub fn set_controls(&mut self, controls: Vec<String>, rtl: bool) {
        if self.controls == controls {
            return;
        }
        self.controls = controls;
        // Something that never stops changing, such as a number that counts, would never arrive
        // if it started again each time. Nobody presses that many buttons so quickly.
        if self.under.len() > 7 {
            return;
        }
        if let Some((mut scene, parts)) = self.last.take() {
            let bar = BarPicture::take(&mut scene, parts, rtl);
            self.under.push((bar, std::mem::replace(&mut self.now, Animated::new(0.0))));
        }
    }
    /// Remembers what has just been drawn.
    pub fn note(&mut self, scene: &Scene, parts: &Parts) {
        let all = parts[0].start..parts[3].end;
        let local = parts.clone().map(|p| p.start - all.start..p.end - all.start);
        self.last = Some((scene.part(all), local));
    }
    /// Leaves only what is there now.
    pub fn finish(&mut self) {
        self.under.clear();
    }
    /// Mixes what has just been drawn with what was there before.
    pub fn paint<S: 'static>(&mut self, cx: &mut PaintCx<S>, parts: Parts) {
        if self.under.is_empty() {
            return;
        }
        let calm = cx.reduces_motion();
        let now = cx.fade(&mut self.now, 1.0, Spring::PAGE);
        if self.now.is_settled() {
            return self.finish();
        }
        for (_, a) in self.under.iter_mut().skip(1) {
            cx.fade(a, 1.0, Spring::PAGE);
        }
        let top = BarPicture::take(cx.scene, parts, cx.env().direction.is_rtl());
        let mut left = 1.0 - now;
        let mut layers = vec![Layer { bar: &top, share: now, way: 0.0 }];
        for (i, (bar, a)) in self.under.iter().enumerate().rev() {
            let share = if i == 0 { 1.0 } else { a.value() } * left;
            left -= share;
            layers.insert(0, Layer { bar, share, way: 0.0 });
        }
        let mut mixed = Scene::new();
        blend(&mut mixed, &layers, calm);
        cx.scene.append(mixed);
    }
}
