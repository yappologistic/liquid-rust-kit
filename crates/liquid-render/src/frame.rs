//! Decides what to draw: only what has changed since the last frame, without what is
//! hidden anyway, and with as little copying and blurring for glass as possible.
//!
//! Everything here is in device pixels.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};

use crate::scene::{Clip, Round};
use crate::{Rect, Size, pt, rect};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Quad {
    pub bounds: [f32; 4],
    pub shape: [f32; 4],
    pub radii: [f32; 4],
    pub color: [f32; 4],
    pub params: [f32; 4],
    pub uv: [f32; 4],
    pub clip: [f32; 4],
    /// Kind, clip radius, opacity, index of the gradient or -1. If several rounded clips
    /// apply, or one that is cut off, the radius is negative and says where they are:
    /// `-1 - i` for `Frame::shapes[i]` and those after it.
    pub misc: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct PaintData {
    pub geo: [f32; 4],
    pub info: [f32; 4],
    pub offsets: [f32; 8],
    pub colors: [[f32; 4]; 8],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct GlassQuad {
    pub bounds: [f32; 4],
    pub clip: [f32; 4],
    /// Clip radius as in [`Quad`], index of the glass.
    pub misc: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct GlassData {
    pub tint: [f32; 4],
    pub shadow: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
    /// First shape, number of shapes, mode, edge or the number of blurred levels.
    pub e: [u32; 4],
    pub f: [f32; 4],
    pub flat: [f32; 4],
}
/// Part of a body of glass, or a rounded clip. For the latter, `r` is the radius and how many
/// belong together.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct ShapeData {
    pub c: [f32; 4],
    pub r: [f32; 4],
}

/// One thing in a frame, back to front.
pub(crate) struct Item {
    pub kind: Kind,
    /// Everything it may change is in here.
    pub bounds: Rect,
    /// The same without the soft shadow around glass, which neighbours need not refract.
    pub visible: Rect,
    pub solid: Option<Solid>,
    pub backdrop: Option<Backdrop>,
}
#[derive(Clone)]
pub(crate) enum Kind {
    Quads { range: Range<u32>, image: Option<u64> },
    Glass(u32),
}

/// A shape filled with a single opaque colour.
#[derive(Clone, Copy)]
pub(crate) struct Solid {
    pub rect: Rect,
    pub radius: f32,
    pub clip: Clip,
    pub color: [f32; 4],
}
impl Solid {
    /// Whether nothing beneath can be seen anywhere in `r`.
    fn covers(&self, r: &Rect) -> bool {
        Round { rect: self.rect, radius: self.radius }.holds(r) && self.clip.holds(r)
    }
}

/// What glass needs to know about the picture behind it.
#[derive(Clone)]
pub(crate) struct Backdrop {
    /// Where the glass shows it.
    pub body: Rect,
    /// The part of the backdrop that visibly affects the glass. Content that only touches
    /// the faint outer reach of the blur is not worth another copy.
    pub core: Rect,
    /// Everything that affects the glass at all.
    pub reach: Rect,
    /// The same in whole texels of all blurred levels.
    pub region: Region,
    /// Set if the blurred levels hold it: how many of the first items it shows.
    pub kept: Option<usize>,
}

/// A place that looks different from the last frame.
struct Change {
    bounds: Rect,
    visible: Rect,
    /// What was blurred when at least this many items had been drawn shows it.
    after: usize,
}
impl Change {
    /// Whether it changes what glass shows whose backdrop was blurred after `n` items. The
    /// rules are the same as for sharing a capture in a single frame.
    fn concerns(&self, b: &Backdrop, n: usize) -> bool {
        self.visible.intersects(&b.core) || self.after <= n && self.bounds.intersects(&b.reach)
    }
}

/// A part of the backdrop to prepare for glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Region {
    pub rect: Rect,
    /// How many blurred levels are needed.
    pub levels: u32,
    /// Whether the picture without any blur is needed as well.
    pub sharp: bool,
}
impl Region {
    fn serves(&self, o: &Region) -> bool {
        self.rect.contains_rect(&o.rect) && self.levels >= o.levels && self.sharp >= o.sharp
    }
    fn join(&self, o: &Region) -> Region {
        Region { rect: self.rect.union(&o.rect), levels: self.levels.max(o.levels), sharp: self.sharp || o.sharp }
    }
}

pub(crate) enum Op {
    /// What follows only draws in this part of the window.
    Within(Rect),
    /// Replaces everything that is there, unlike all others.
    Erase(u32),
    Quads {
        range: Range<u32>,
        image: Option<u64>,
    },
    Capture(Vec<Region>),
    Glass(Range<u32>),
}

/// What one frame cost. Useful for tests and performance overlays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStats {
    /// Shapes, letters, icons and pictures that were drawn.
    pub quads: usize,
    /// Bodies of glass that were drawn.
    pub glasses: usize,
    /// Calls to the graphics card.
    pub draw_calls: usize,
    /// How many times the backdrop had to be blurred.
    pub captures: usize,
    /// Render passes, without the one that shows the result in a window.
    pub passes: usize,
    /// Pixels that shaders worked on. One that is covered several times counts each time.
    pub shaded: u64,
    /// Texture reads in shaders, estimated for glass from the size of its rim.
    pub samples: u64,
    /// Pixels copied from one texture to another.
    pub copied: u64,
    /// Glyphs and icons that the processor had to draw because they were new.
    pub rasterized: usize,
    /// Bytes of glyphs, icons and pictures that were sent to the graphics card.
    pub uploaded: u64,
}
impl FrameStats {
    fn shade(&mut self, r: Rect, samples: u64) {
        let area = r.w as u64 * r.h as u64;
        self.shaded += area;
        self.samples += area * samples;
    }
}

#[derive(Default)]
pub(crate) struct Frame {
    pub quads: Vec<Quad>,
    pub paints: Vec<PaintData>,
    pub glass_quads: Vec<GlassQuad>,
    pub glasses: Vec<GlassData>,
    pub shapes: Vec<ShapeData>,
    pub items: Vec<Item>,
    pub ops: Vec<Op>,
    /// The parts of the window that `ops` draw. They do not overlap.
    pub damage: Vec<Rect>,
    /// What the whole window is filled with before anything is drawn, if all of it is.
    pub clear: Option<[f32; 4]>,
}

/// Sums up what has changed in a few parts of the window that do not overlap, in whole pixels.
fn parts(changed: &[Rect], window: &Rect) -> Vec<Rect> {
    /// How many there can be, and how many pixels more to draw are better than another one.
    const MOST: usize = 4;
    const SMALL: f32 = 8192.0;
    let area = |r: &Rect| r.w * r.h;
    let mut parts: Vec<Rect> = Vec::new();
    for c in changed {
        let out = Rect::from_points(pt(c.x.floor(), c.y.floor()), pt(c.right().ceil(), c.bottom().ceil()));
        let mut new = out.intersect(window);
        if new.is_empty() {
            continue;
        }
        loop {
            // Joining them has to draw this much more.
            let more = |p: &Rect| area(&p.union(&new)) - area(p) - area(&new);
            let near = |p: &Rect| p.intersects(&new) || more(p) < SMALL;
            let nearest = || (0..parts.len()).min_by(|a, b| more(&parts[*a]).total_cmp(&more(&parts[*b])));
            let full = parts.len() == MOST;
            let Some(i) = parts.iter().position(near).or_else(|| nearest().filter(|_| full)) else { break };
            new = new.union(&parts.swap_remove(i));
        }
        parts.push(new);
    }
    parts
}

impl Frame {
    pub fn clear(&mut self) {
        self.quads.clear();
        self.paints.clear();
        self.glass_quads.clear();
        self.glasses.clear();
        self.shapes.clear();
        self.items.clear();
        self.ops.clear();
    }

    /// The colour in all of `reach` if there is only one, as it would come out of an 8 bit
    /// texture. `clear` is the premultiplied colour beneath everything.
    pub fn flat(&self, reach: &Rect, clear: [f32; 4]) -> Option<[f32; 4]> {
        let mut color = clear;
        for i in self.items.iter().rev() {
            if let Some(s) = i.solid.filter(|s| s.covers(reach)) {
                color = s.color;
                break;
            }
            if i.bounds.intersects(reach) {
                return None;
            }
        }
        Some(color.map(|v| (v * 255.0).round() / 255.0))
    }

    /// Adds a list of rounded clips and returns what stands for it in place of a radius.
    pub fn add_clip(&mut self, c: &Clip) -> f32 {
        let (first, n) = (self.shapes.len(), c.rounds().count());
        self.shapes.extend(c.rounds().map(|r| {
            let at = r.rect.center();
            ShapeData { c: [at.x, at.y, r.rect.w / 2.0, r.rect.h / 2.0], r: [r.radius, n as f32, 0.0, 0.0] }
        }));
        -1.0 - first as f32
    }
    /// The list that `radius` stands for, if it does.
    fn clip(&self, radius: f32) -> &[ShapeData] {
        if radius >= 0.0 {
            return &[];
        }
        let first = (-1.0 - radius) as usize;
        &self.shapes[first..first + self.shapes[first].r[1] as usize]
    }

    fn same(&self, a: &Item, old: &Frame, b: &Item) -> bool {
        // By their bits, since nothing that depends on them can differ then.
        fn eq<T: Pod>(a: &[T], b: &[T]) -> bool {
            bytemuck::cast_slice::<T, u8>(a) == bytemuck::cast_slice::<T, u8>(b)
        }
        if a.bounds != b.bounds {
            return false;
        }
        match (&a.kind, &b.kind) {
            (Kind::Quads { range: r, image: i }, Kind::Quads { range: s, image: j }) => {
                let (r, s) = (r.start as usize..r.end as usize, s.start as usize..s.end as usize);
                let (q, p) = (&self.quads[r], &old.quads[s]);
                if i != j || q.len() != p.len() {
                    return false;
                }
                // The same gradient or clip may be at another place in the list.
                let paint = |f: &Frame, q: &Quad| (q.misc[3] >= 0.0).then(|| f.paints[q.misc[3] as usize]);
                let clip = |f: &Frame, qs: &[Quad]| f.clip(qs.iter().map(|q| q.misc[1]).fold(0.0, f32::min)).to_vec();
                let placed = |q: &Quad| q.misc[1] < 0.0 || q.misc[3] >= 0.0;
                if !q.iter().any(placed) || !p.iter().any(placed) {
                    return eq(q, p);
                }
                let bare =
                    |q: &Quad| Quad { misc: [q.misc[0], q.misc[1].max(-1.0), q.misc[2], q.misc[3].min(0.0)], ..*q };
                eq(paint(self, &q[0]).as_slice(), paint(old, &p[0]).as_slice())
                    && eq(&clip(self, q), &clip(old, p))
                    && q.iter().zip(p).all(|(q, p)| eq(&[bare(q)], &[bare(p)]))
            }
            (Kind::Glass(i), Kind::Glass(j)) => {
                let (i, j) = (*i as usize, *j as usize);
                let shapes =
                    |f: &Frame, i: usize| f.glasses[i].e[0] as usize..(f.glasses[i].e[0] + f.glasses[i].e[1]) as usize;
                let placed = |f: &Frame, i: usize| {
                    let (q, g) = (f.glass_quads[i], f.glasses[i]);
                    let g = GlassData { e: [0, g.e[1], g.e[2], g.e[3]], ..g };
                    (GlassQuad { misc: [q.misc[0].max(-1.0), 0.0, 0.0, 0.0], ..q }, g)
                };
                let clip = |f: &Frame, i: usize| f.clip(f.glass_quads[i].misc[0]).to_vec();
                let ((q, g), (p, h)) = (placed(self, i), placed(old, j));
                eq(&[q], &[p])
                    && eq(&[g], &[h])
                    && eq(&clip(self, i), &clip(old, j))
                    && eq(&self.shapes[shapes(self, i)], &old.shapes[shapes(old, j)])
            }
            _ => false,
        }
    }

    /// Finds what looks different from the last frame, and which glass can go on using what
    /// was blurred for it then.
    ///
    /// Both lists are walked side by side. Whatever is only in one of them changes the
    /// pixels it covers; everything else is still there, in the same order.
    pub fn compare(&mut self, old: &Frame) -> Vec<Rect> {
        /// How far to look for the place where both lists go on alike.
        const AHEAD: usize = 16;
        let mut changed: Vec<Change> = Vec::new();
        let mut all = Rect::ZERO;
        // For each old item, how many new ones are beneath it.
        let mut places: Vec<usize> = Vec::with_capacity(old.items.len());
        let (mut i, mut j) = (0, 0);
        while i < self.items.len() || j < old.items.len() {
            let same = |a: usize, b: usize| {
                self.items.get(i + a).zip(old.items.get(j + b)).is_some_and(|(x, y)| self.same(x, old, y))
            };
            // Something is the same, changed in place, was added, was removed, or is quite
            // different.
            let equal = same(0, 0);
            let (new, gone) = if equal || same(1, 1) {
                (1, 1)
            } else {
                let more =
                    (1..=AHEAD).find_map(|n| if same(n, 0) { Some((n, 0)) } else { same(0, n).then_some((0, n)) });
                more.unwrap_or((1, 1))
            };
            let (new, gone) = (i..(i + new).min(self.items.len()), j..(j + gone).min(old.items.len()));
            places.extend(gone.clone().map(|_| i));
            let mut stale = false;
            if let (Some(x), Some(y)) = (self.items.get_mut(i), old.items.get(j))
                && new.len() == gone.len()
                && let (Some(b), Some(o)) = (&mut x.backdrop, &y.backdrop)
                && let Some(n) = o.kept
            {
                stale =
                    !o.region.serves(&b.region) || all.intersects(&b.reach) && changed.iter().any(|c| c.concerns(b, n));
                b.kept = (!stale).then(|| places[n]);
            } else if let Some(b) = self.items.get(i).and_then(|i| i.backdrop.as_ref()) {
                stale = all.intersects(&b.reach) && changed.iter().any(|c| c.concerns(b, usize::MAX));
            }
            if !equal || stale {
                // What is added comes before the old item at the same place.
                let after = if gone.is_empty() { j } else { j + 1 };
                for i in self.items[new.clone()].iter().chain(&old.items[gone.clone()]) {
                    changed.push(Change { bounds: i.bounds, visible: i.visible, after });
                    all = all.union(&i.bounds);
                }
            }
            (i, j) = (new.end, gone.end);
        }
        changed.into_iter().map(|c| c.bounds).collect()
    }

    /// Prepares drawing what has `changed` in the `window`, and what glass in there depends
    /// on. `clear` is the colour beneath everything, not premultiplied.
    pub fn plan(&mut self, changed: &[Rect], window: Rect, clear: [f32; 4]) {
        self.ops.clear();
        self.damage.clear();
        self.clear = None;
        let parts = parts(changed, &window);
        // An empty part still lies within glass that covers the corner of the window.
        if parts.is_empty() {
            return;
        }
        let area = |r: &Rect| r.w * r.h;
        let all = parts.iter().fold(Rect::ZERO, |a, p| a.union(p));
        // Blurring something again for one part could change what another one shows.
        let blurs = |p: &Rect| {
            let mut backdrops = self.items.iter().filter_map(|i| i.backdrop.as_ref());
            backdrops.any(|b| b.kept.is_none() && b.body.intersects(p))
        };
        if parts.iter().map(area).sum::<f32>() * 2.0 < area(&all) && !parts.iter().any(blurs) {
            for p in parts {
                self.plan_part(p, window, clear);
            }
        } else {
            self.plan_part(all, window, clear);
        }
    }
    fn plan_part(&mut self, part: Rect, window: Rect, clear: [f32; 4]) {
        let opaque = |d: Rect, items: &[Item]| items.iter().rposition(|i| i.solid.is_some_and(|s| s.covers(&d)));
        let mut d = self.with_backdrops(part);
        // Without anything opaque, starting over costs as much as one more layer.
        if d.w * d.h * 2.0 > window.w * window.h && opaque(d, &self.items).is_none() {
            d = window;
        }
        if d.is_empty() {
            return;
        }
        self.damage.push(d);
        self.ops.push(Op::Within(d));
        // Whatever is beneath an opaque background need not be drawn at all.
        let mut first = opaque(d, &self.items);
        if d == window {
            let base = first.and_then(|i| self.items[i].solid).map_or(clear, |s| s.color);
            self.clear = Some([base[0] * base[3], base[1] * base[3], base[2] * base[3], base[3]]);
            first = first.map(|i| i + 1);
        } else if first.is_none() {
            let misc = [0.0, 0.0, 1.0, -1.0];
            let (c, half) = (d.center(), [d.w, d.h]);
            self.ops.push(Op::Erase(self.quads.len() as u32));
            self.quads.push(Quad {
                bounds: [d.x, d.y, d.w, d.h],
                shape: [c.x, c.y, half[0], half[1]],
                color: clear,
                clip: [d.x, d.y, d.right(), d.bottom()],
                misc,
                ..Zeroable::zeroed()
            });
        }
        let (mut captured, mut at): (Vec<Region>, usize) = (Vec::new(), 0);
        // Everything drawn since the last capture.
        let mut drawn: Vec<Rect> = Vec::new();
        for i in first.unwrap_or(0)..self.items.len() {
            let item = &self.items[i];
            if !item.bounds.intersects(&d) {
                continue;
            }
            if let Some(b) = item.backdrop.as_ref().filter(|b| b.body.intersects(&d) && b.kept.is_none()) {
                let fresh =
                    captured.iter().any(|c| c.serves(&b.region)) && !drawn.iter().any(|r| r.intersects(&b.core));
                if !fresh {
                    captured = self.gather(i, &d);
                    drawn.clear();
                    for b in self.items.iter_mut().filter_map(|i| i.backdrop.as_mut()) {
                        if captured.iter().any(|c| c.rect.intersects(&b.region.rect)) {
                            b.kept = None;
                        }
                    }
                    at = i;
                    self.ops.push(Op::Capture(captured.clone()));
                }
                if let Some(b) = &mut self.items[i].backdrop {
                    b.kept = Some(at);
                }
            }
            let item = &self.items[i];
            drawn.push(item.visible);
            match (&item.kind, self.ops.last_mut()) {
                // What is skipped in between is outside the part that is drawn.
                (Kind::Glass(n), Some(Op::Glass(r))) => r.end = n + 1,
                (Kind::Glass(n), _) => self.ops.push(Op::Glass(*n..n + 1)),
                // Quads that need no image can join a batch that has one, and vice versa.
                (Kind::Quads { range, image }, Some(Op::Quads { range: r, image: cur }))
                    if image.is_none() || cur.is_none() || cur == image =>
                {
                    r.end = range.end;
                    *cur = cur.or(*image);
                }
                (Kind::Quads { range, image }, _) => {
                    self.ops.push(Op::Quads { range: range.clone(), image: *image });
                }
            }
        }
    }

    /// Makes the part to draw large enough that everything behind glass in it is drawn anew,
    /// where that has to be blurred again.
    fn with_backdrops(&mut self, mut d: Rect) -> Rect {
        loop {
            let (before, mut stale) = (d, Rect::ZERO);
            for b in self.items.iter().filter_map(|i| i.backdrop.as_ref()) {
                if b.kept.is_none() && b.body.intersects(&d) {
                    d = d.union(&b.region.rect);
                    stale = stale.union(&b.region.rect);
                }
            }
            let mut lost = false;
            for b in self.items.iter_mut().filter_map(|i| i.backdrop.as_mut()) {
                if b.kept.is_some() && b.body.intersects(&d) && b.region.rect.intersects(&stale) {
                    b.kept = None;
                    lost = true;
                }
            }
            if d == before && !lost {
                return d;
            }
        }
    }

    /// Finds the regions to capture at item `from` so that as many of the following pieces
    /// of glass as possible can share the copy.
    fn gather(&self, from: usize, d: &Rect) -> Vec<Region> {
        let mut regions: Vec<Region> = Vec::new();
        let mut drawn: Vec<Rect> = Vec::new();
        for i in self.items[from..].iter().filter(|i| i.bounds.intersects(d)) {
            if let Some(b) = &i.backdrop
                && b.kept.is_none()
                && b.body.intersects(d)
                && !drawn.iter().any(|r| r.intersects(&b.core))
                && !regions.iter().any(|r| r.serves(&b.region))
            {
                // Join overlapping regions so no pixel is processed twice.
                let mut r = b.region;
                while let Some(k) = regions.iter().position(|c| c.rect.intersects(&r.rect)) {
                    r = r.join(&regions.swap_remove(k));
                }
                regions.push(r);
            }
            drawn.push(i.visible);
        }
        regions
    }

    pub fn stats(&self) -> FrameStats {
        let mut part = Rect::ZERO;
        let mut s = FrameStats { passes: !self.damage.is_empty() as usize, ..Default::default() };
        for op in &self.ops {
            let r = |v: [f32; 4]| rect(v[0], v[1], v[2], v[3]).intersect(&part);
            s.draw_calls += !matches!(op, Op::Capture(_) | Op::Within(_)) as usize;
            match op {
                Op::Within(d) => part = *d,
                Op::Erase(i) => s.shade(r(self.quads[*i as usize].bounds), 0),
                Op::Quads { range, .. } => {
                    for q in &self.quads[range.start as usize..range.end as usize] {
                        let clip = q.clip;
                        let clip = Rect::from_points(pt(clip[0], clip[1]), pt(clip[2], clip[3])).expand(1.0);
                        let seen = r(q.bounds).intersect(&clip);
                        s.quads += !seen.is_empty() as usize;
                        s.shade(seen, matches!(q.misc[0] as u32, 3..=5) as u64);
                    }
                }
                Op::Capture(regions) => {
                    s.captures += 1;
                    // The scene goes on in a new pass after the ones for the levels.
                    s.passes += 1 + regions.iter().map(|r| r.levels as usize).max().unwrap_or(0);
                    for r in regions {
                        s.copied += if r.sharp { r.rect.w as u64 * r.rect.h as u64 } else { 0 };
                        for l in 1..=r.levels {
                            let k = (1u32 << l) as f32;
                            s.shade(rect(0.0, 0.0, (r.rect.w / k).ceil(), (r.rect.h / k).ceil()), 13);
                        }
                    }
                }
                Op::Glass(range) => {
                    for i in range.start as usize..range.end as usize {
                        let (seen, g) = (r(self.glass_quads[i].bounds), &self.glasses[i]);
                        s.glasses += !seen.is_empty() as usize;
                        self.glass_cost(&mut s, seen, g);
                    }
                }
            }
        }
        s
    }
    fn glass_cost(&self, s: &mut FrameStats, seen: Rect, g: &GlassData) {
        let taps = match g.a[0] {
            l if l < 0.0 => 0,
            l if l < 0.05 => 1,
            l if l.fract() < 0.01 => 4,
            _ => 8,
        };
        if g.e[2] == 1 {
            return s.shade(seen, taps);
        }
        s.shade(seen, 0);
        for c in self.shapes[g.e[0] as usize..][..g.e[1] as usize].iter().map(|s| s.c) {
            let body = Rect::from_center_size(pt(c[0], c[1]), Size::new(c[2] * 2.0, c[3] * 2.0));
            let area = |r: Rect| r.intersect(&seen).w as u64 * r.intersect(&seen).h as u64;
            let middle = area(body.expand(-g.a[1].min(c[2]).min(c[3])));
            let rim = if g.a[3] > 0.0 { 3 } else { 1 };
            s.samples += (middle + (area(body) - middle) * rim) * taps;
        }
    }
}
