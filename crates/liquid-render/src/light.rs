//! What is behind glass on the whole, worked out from what is in the scene. The graphics card
//! knows exactly, but asking it would take a frame.

use crate::scene::{Clip, Edge, Gradient, GradientKind, Image, Paint, Prim, PrimKind, Round, Scene};
use crate::{Color, Corners, GlassStyle, Point, Rect, pt, rect};

/// As the shader for glass sees it.
fn luma(c: Color) -> f32 {
    c.r * 0.299 + c.g * 0.587 + c.b * 0.114
}
/// The mean of colours with their shares. Each counts as much as it hides.
fn mean(all: impl Iterator<Item = (Color, f32)>) -> Color {
    let (mut sum, mut hides, mut shares) = ([0.0; 3], 0.0, 0.0);
    for (c, share) in all {
        let k = c.a * share;
        sum = [sum[0] + c.r * k, sum[1] + c.g * k, sum[2] + c.b * k];
        (hides, shares) = (hides + k, shares + share);
    }
    let [r, g, b] = sum.map(|v| v / f32::max(hides, 1.0e-6));
    Color::rgba(r, g, b, hides / f32::max(shares, 1.0e-6))
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The mean colours of the parts of a picture, in rows, which is all that glass needs to know.
#[derive(Debug)]
pub(crate) struct Lights([Color; Lights::SIDE * Lights::SIDE]);
impl Lights {
    const SIDE: usize = 16;
    /// Looks at a few pixels of each part, so that a photo takes no longer than an icon.
    pub fn of(width: u32, height: u32, rgba: &[u8]) -> Self {
        const EACH: usize = 5;
        let (w, h) = (width as usize, height as usize);
        let at = |i: usize, k: usize, size: usize| (i * EACH + k) * size / (Self::SIDE * EACH);
        Lights(std::array::from_fn(|i| {
            let (col, row) = (i % Self::SIDE, i / Self::SIDE);
            mean((0..EACH * EACH).map(|k| {
                let i = (at(row, k / EACH, h) * w + at(col, k % EACH, w)) * 4;
                let [r, g, b, a] = [0, 1, 2, 3].map(|c| rgba[i + c] as f32 / 255.0);
                (Color::rgba(r, g, b, a), 1.0)
            }))
        }))
    }
    /// The mean in `r`, in shares of the width and height.
    fn within(&self, r: Rect) -> Color {
        let n = Self::SIDE as f32;
        // How much of each row or column lies between two places.
        let parts = |from: f32, to: f32| {
            let (from, to) = (from.clamp(0.0, 1.0) * n, to.clamp(0.0, 1.0) * n);
            // Less than a pixel is still somewhere.
            let to = to.max(from + 1.0e-3);
            let first = (from as usize).min(Self::SIDE - 1);
            let last = (to.ceil() as usize).clamp(first + 1, Self::SIDE);
            (first..last).map(move |i| (i, (to.min(i as f32 + 1.0) - from.max(i as f32)).max(0.0)))
        };
        let across = parts(r.x, r.right()).collect::<Vec<_>>();
        let row = |(y, h): (usize, f32)| across.iter().map(move |(x, w)| (self.0[y * Self::SIDE + x], w * h));
        mean(parts(r.y, r.bottom()).flat_map(row))
    }
}

/// The colour of a gradient at a point of `r`.
fn at(g: &Gradient, r: Rect, p: Point) -> Color {
    let u = pt((p.x - r.x) / r.w.max(0.001), (p.y - r.y) / r.h.max(0.001));
    let t = match g.kind {
        GradientKind::Linear { start, end } => {
            let (d, u) = (end - start, u - start);
            (u.x * d.x + u.y * d.y) / (d.x * d.x + d.y * d.y).max(1.0e-6)
        }
        GradientKind::Radial { center, radius } => {
            let d = pt((u.x - center.x) * r.w, (u.y - center.y) * r.h);
            d.length() / (radius * r.w.min(r.h)).max(0.001)
        }
        GradientKind::Conic { center, start } => {
            let angle = ((u.y - center.y) * r.h).atan2((u.x - center.x) * r.w);
            ((angle - start) / std::f32::consts::TAU).rem_euclid(1.0)
        }
    };
    let Some(first) = g.stops.first() else { return Color::TRANSPARENT };
    let mix = |(from, c): (f32, Color), &(to, next): &(f32, Color)| {
        (to, c.mix(next, ((t - from) / (to - from).max(1.0e-5)).clamp(0.0, 1.0)))
    };
    g.stops[1..].iter().fold(*first, mix).1
}
/// The mean colour of what is painted in `part` of `r`.
fn paint(p: &Paint, r: Rect, part: Rect) -> Color {
    match p {
        Paint::Solid(c) => *c,
        Paint::Gradient(g) => {
            let across = [0.17, 0.5, 0.83].map(|k| at(g, r, pt(part.x + part.w * k, part.y + part.h * k)));
            mean(across.into_iter().map(|c| (c, 1.0)))
        }
    }
}

/// How much of `part` a rounded shape covers. Changes evenly while either of them moves.
fn cover(r: Rect, radii: Corners, part: Rect) -> f32 {
    let area = part.w * part.h;
    let both = r.intersect(&part);
    let sharp = both.w.max(0.0) * both.h.max(0.0) / area.max(1.0e-6);
    let most = r.w.min(r.h) / 2.0;
    let radius = radii.to_array().into_iter().fold(0.0, f32::max).min(most);
    if sharp <= 0.0 || radius <= 0.0 || (Round { rect: r, radius }).holds(&both) {
        return sharp;
    }
    const N: (usize, usize) = (8, 4);
    let cell = pt(both.w / N.0 as f32, both.h / N.1 as f32);
    let soft = cell.x.max(cell.y).max(0.5);
    let (c, half) = (r.center(), pt(r.w / 2.0 - radius, r.h / 2.0 - radius));
    let mut sum = 0.0;
    for i in 0..N.0 * N.1 {
        let p = pt(both.x + cell.x * ((i % N.0) as f32 + 0.5), both.y + cell.y * ((i / N.0) as f32 + 0.5));
        let q = pt((p.x - c.x).abs() - half.x, (p.y - c.y).abs() - half.y);
        let d = pt(q.x.max(0.0), q.y.max(0.0)).length() + q.x.max(q.y).min(0.0) - radius;
        sum += (0.5 - d / soft).clamp(0.0, 1.0);
    }
    sharp * sum / (N.0 * N.1) as f32
}

impl GlassStyle {
    /// The colour of the glass over something that has the colour `c` everywhere.
    pub fn seen_over(&self, c: Color) -> Color {
        let (l, tint) = (luma(c), luma(self.tint));
        let alive = Color::gray(l).mix(c.alpha(1.0), self.saturation);
        let (fight, clear) = ((tint - l).abs(), 1.0 - self.tint.a);
        let mut amount = self.tint.a;
        if self.adapt > 0.0 && fight > 0.001 {
            let most = 0.25 * (1.0 / self.adapt - 1.0) + 0.0001;
            amount = 1.0 - (fight * clear / most).tanh() * most / fight;
        }
        let hue = (amount - self.tint.a) * 0.6;
        let part = |c: f32, tint: f32| {
            let c = c.max(0.0);
            (c + (tint - c) * amount + (c - l) * hue).clamp(0.0, 1.0)
        };
        Color::rgb(part(alive.r, self.tint.r), part(alive.g, self.tint.g), part(alive.b, self.tint.b))
    }
}

impl Prim {
    /// The part of `r` in which it can be seen.
    fn seen_in(&self, r: &Rect) -> Rect {
        let part = self.kind.bounds().intersect(r);
        self.clip.map_or(part, |c: Clip| part.intersect(&c.rect))
    }
    /// The mean colour of `r` with this on top, if it was `under`.
    fn over(&self, r: &Rect, under: Color) -> Color {
        let part = self.seen_in(r);
        if part.w <= 0.0 || part.h <= 0.0 {
            return under;
        }
        let share = part.w * part.h / (r.w * r.h);
        let (c, share) = match &self.kind {
            PrimKind::Fill { rect, radii, paint: p } => (paint(p, *rect, part), share * cover(*rect, *radii, part)),
            PrimKind::Mesh { rect, radii, paint: Paint::Gradient(g), .. } => {
                (mean(g.stops.iter().map(|s| (s.1, 1.0))), share * cover(*rect, *radii, part))
            }
            PrimKind::Image { image, rect, radii, uv } => {
                (picture(image, *rect, *uv, part), share * cover(*rect, *radii, part))
            }
            PrimKind::Glass(g) => {
                let covered: f32 = g.shapes.iter().map(|s| cover(s.rect, s.radii, part)).sum();
                (g.style.seen_over(under).alpha(g.opacity), share * covered.min(1.0))
            }
            PrimKind::EdgeBlur { rect, edge, tint, .. } => {
                let c = part.center();
                let t = match edge {
                    Edge::Top => (rect.bottom() - c.y) / rect.h,
                    Edge::Bottom => (c.y - rect.y) / rect.h,
                    Edge::Left => (rect.right() - c.x) / rect.w,
                    Edge::Right => (c.x - rect.x) / rect.w,
                };
                (tint.fade(smooth(t).sqrt() * smooth(t * 4.0)), share)
            }
            // About as much of a line as its letters fill.
            PrimKind::Text { color, .. } => (color.fade(0.18), share),
            // Lines, icons and shadows cover too little of what is behind them to matter.
            _ => return under,
        };
        under.mix(c.alpha(1.0), (c.a * share * self.opacity).clamp(0.0, 1.0))
    }
    /// Whether nothing beneath can be seen in `r`.
    fn hides(&self, r: &Rect) -> bool {
        let opaque = match &self.kind {
            PrimKind::Fill { paint: Paint::Solid(c), .. } => c.a >= 1.0,
            PrimKind::Fill { paint: Paint::Gradient(g), .. } => g.stops.iter().all(|s| s.1.a >= 1.0),
            PrimKind::Mesh { .. } => true,
            _ => false,
        };
        let shape = match &self.kind {
            PrimKind::Fill { rect, radii, .. } | PrimKind::Mesh { rect, radii, .. } => (*rect, *radii),
            _ => return false,
        };
        opaque
            && self.opacity >= 1.0
            && self.clip.is_none_or(|c| c.holds(r))
            && Round {
                rect: shape.0,
                radius: shape.1.to_array().into_iter().fold(0.0, f32::max).min(shape.0.w.min(shape.0.h) / 2.0),
            }
            .holds(r)
    }
}

fn picture(image: &Image, r: Rect, uv: Rect, part: Rect) -> Color {
    let share = |a: f32, start: f32, len: f32| (a - start) / len.max(0.001);
    let (x, y) = (share(part.x, r.x, r.w), share(part.y, r.y, r.h));
    let seen = rect(uv.x + uv.w * x, uv.y + uv.h * y, uv.w * part.w / r.w, uv.h * part.h / r.h);
    image.lights().within(seen)
}

/// The things in a scene that glass takes its side from, by their numbers, and where they are.
/// They are few, so that a page of buttons does not look at the whole page for each of them.
#[derive(Default)]
pub(crate) struct Grounds(Vec<(usize, Rect)>);
impl Grounds {
    pub fn clear(&mut self) {
        self.0.clear();
    }
    /// Takes note of the thing with the number `i`, if it is one of them.
    pub fn add(&mut self, i: usize, kind: &PrimKind, r: Rect) {
        let (least, body) = match kind {
            // Hairlines change nothing.
            PrimKind::Fill { .. } | PrimKind::Image { .. } | PrimKind::Mesh { .. } | PrimKind::EdgeBlur { .. } => {
                (3.0, r)
            }
            // Small glass takes a side itself, and would drag its neighbours along.
            PrimKind::Glass(g) => {
                (64.0, g.shapes.iter().map(|s| s.rect).reduce(|a, b| a.union(&b)).unwrap_or(Rect::ZERO))
            }
            _ => return,
        };
        if body.w.min(body.h) >= least {
            self.0.push((i, r));
        }
    }
}

impl Scene {
    /// The mean colour of everything that has been drawn in `r` so far. `clear` is what is
    /// beneath everything.
    ///
    /// It is worked out from the colours of shapes and pictures, without asking the graphics
    /// card, and changes evenly while something moves.
    pub fn mean_color(&self, r: Rect, clear: Color) -> Color {
        let r = self.place(r);
        if r.is_empty() {
            return clear;
        }
        let first = self.prims.iter().rposition(|p| p.hides(&r)).unwrap_or(0);
        self.prims[first..].iter().fold(clear, |under, p| p.over(&r, under))
    }
    /// How bright that is, from 0 for black to 1 for white, as the shader for glass sees it.
    pub fn brightness(&self, r: Rect, clear: Color) -> f32 {
        luma(self.mean_color(r, clear))
    }
    /// Like [`brightness`](Scene::brightness), but without text and small glass, and quick
    /// enough to ask for hundreds of places in each frame.
    #[doc(hidden)]
    pub fn ground(&self, r: Rect, clear: Color) -> f32 {
        let r = self.place(r);
        if r.is_empty() {
            return luma(clear);
        }
        let near = |g: &&(usize, Rect)| g.1.intersects(&r);
        let mut from = 0;
        for (at, g) in self.grounds.0.iter().enumerate().rev() {
            if g.1.contains_rect(&r) && self.prims[g.0].hides(&r) {
                from = at;
                break;
            }
        }
        let grounds = self.grounds.0[from..].iter().filter(near);
        luma(grounds.fold(clear, |under, g| self.prims[g.0].over(&r, under)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ContentMode, Gpu, Renderer};

    /// The mean of what is really drawn.
    fn drawn(renderer: &mut Renderer, s: &Scene, r: Rect) -> Color {
        let p = renderer.render_to_image(s, 200, 200, 1.0, Color::WHITE).unwrap();
        let all = (r.y as u32..r.bottom() as u32).flat_map(|y| (r.x as u32..r.right() as u32).map(move |x| (x, y)));
        mean(all.map(|(x, y)| {
            let [r, g, b, _] = p.get(x, y).map(|v| v as f32 / 255.0);
            (Color::rgb(r, g, b), 1.0)
        }))
    }

    #[test]
    fn the_mean_colour_is_that_of_the_finished_picture() {
        let (dark, sky) = (Color::hex(0x101820), Color::hex(0x8FC4EE));
        let photo: Vec<u8> = (0..120 * 80)
            .flat_map(|i| if (i % 120) + (i / 120) > 100 { [250, 240, 200, 255] } else { [20, 40, 30, 255] })
            .collect();
        let photo = Image::from_rgba(120, 80, photo).unwrap();
        let all = rect(0.0, 0.0, 200.0, 200.0);
        let draw: [&dyn Fn(&mut Scene); 9] = [
            &|_| {},
            &|s| s.fill(all, 0.0, dark),
            &|s| s.fill(all, 0.0, Gradient::vertical(&[sky, dark])),
            &|s| s.fill(all, 0.0, Gradient::radial(&[Color::WHITE, dark])),
            &|s| s.image(&photo, all, 0.0, ContentMode::Fill),
            &|s| s.fill(rect(30.0, 30.0, 120.0, 120.0), Corners::CAPSULE, dark),
            &|s| {
                s.fill(all, 0.0, dark);
                s.fill(rect(60.0, 0.0, 70.0, 200.0), 0.0, Color::white(0.6));
            },
            &|s| {
                s.image(&photo, all, 0.0, ContentMode::Stretch);
                s.edge_blur(rect(0.0, 0.0, 200.0, 90.0), Edge::Top, 6.0, dark.alpha(0.8));
            },
            &|s| {
                s.push_clip(rect(0.0, 0.0, 90.0, 200.0), 0.0);
                s.push_opacity(0.5);
                s.fill(all, 0.0, dark);
            },
        ];
        let mut renderer = Renderer::new(&Gpu::headless().unwrap());
        for (i, draw) in draw.into_iter().enumerate() {
            let mut s = Scene::new();
            draw(&mut s);
            for r in [rect(20.0, 20.0, 160.0, 40.0), rect(110.0, 90.0, 60.0, 60.0), rect(0.0, 0.0, 200.0, 24.0)] {
                let (known, real) = (s.mean_color(r, Color::WHITE), drawn(&mut renderer, &s, r));
                let off = [known.r - real.r, known.g - real.g, known.b - real.b];
                assert!(off.iter().all(|d| d.abs() < 0.06), "{known:?} instead of {real:?} in {r:?} of number {i}");
            }
        }
    }

    #[test]
    fn the_ground_is_what_lies_beneath_small_things() {
        let mut s = Scene::new();
        let all = rect(0.0, 0.0, 200.0, 200.0);
        s.fill(all, 0.0, Color::WHITE);
        s.fill(all, 0.0, Color::gray(0.25));
        s.fill(rect(0.0, 0.0, 100.0, 200.0), 0.0, Color::gray(0.75));
        let near = |s: &Scene, r: Rect, l: f32| (s.ground(r, Color::WHITE) - l).abs() < 0.01;
        assert!(near(&s, rect(10.0, 10.0, 60.0, 30.0), 0.75) && near(&s, rect(80.0, 10.0, 40.0, 30.0), 0.5));
        s.glass(crate::Glass::new(rect(10.0, 10.0, 60.0, 30.0), 15.0, GlassStyle::DARK));
        s.fill(rect(0.0, 20.0, 200.0, 1.0), 0.0, Color::BLACK);
        assert!(near(&s, rect(10.0, 10.0, 60.0, 30.0), 0.75), "neither glass nor a hairline counts");
        assert_eq!(s.grounds.0.len(), 3, "or a page of buttons would take ages");
        // What is taken out leaves nothing behind.
        let mut other = Scene::new();
        other.glass(crate::Glass::new(all, 15.0, GlassStyle::DARK));
        other.append(s);
        other.take_glass();
        assert!(near(&other, rect(10.0, 10.0, 60.0, 30.0), 1.0));
    }

    #[test]
    fn glass_looks_as_it_is_worked_out() {
        let mut renderer = Renderer::new(&Gpu::headless().unwrap());
        for style in [GlassStyle::LIGHT, GlassStyle::DARK, GlassStyle::CLEAR] {
            for c in [0xFFFFFF, 0x000000, 0x808080, 0xFF1A10, 0xFFE600, 0x0A2CFF, 0x8FC4EE].map(Color::hex) {
                let mut s = Scene::new();
                s.fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, c);
                s.glass(crate::Glass::new(rect(10.0, 10.0, 180.0, 180.0), 20.0, style));
                let (known, real) = (style.seen_over(c), drawn(&mut renderer, &s, rect(80.0, 80.0, 40.0, 40.0)));
                let off = [known.r - real.r, known.g - real.g, known.b - real.b];
                assert!(off.iter().all(|d| d.abs() < 0.02), "{known:?} instead of {real:?} over {c:?}");
            }
        }
    }

    #[test]
    fn the_brightness_changes_evenly_while_something_moves() {
        let photo = (0..64 * 64).flat_map(|i| if i / 64 % 16 < 8 { [255; 4] } else { [0, 0, 0, 255] }).collect();
        let photo = Image::from_rgba(64, 64, photo).unwrap();
        let mut last = None;
        for i in 0..400 {
            let mut s = Scene::new();
            let y = i as f32 * -0.5;
            s.image(&photo, rect(0.0, y, 200.0, 400.0), 0.0, ContentMode::Fill);
            s.fill(rect(20.0, y + 180.0, 90.0, 90.0), 30.0, Color::BLACK);
            let l = s.brightness(rect(10.0, 40.0, 160.0, 40.0), Color::WHITE);
            assert!(last.is_none_or(|o: f32| (l - o).abs() < 0.02), "{last:?} to {l} at {y}");
            last = Some(l);
        }
    }
}
