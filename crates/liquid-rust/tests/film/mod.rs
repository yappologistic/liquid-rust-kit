//! Records what an interface draws from frame to frame and finds what is not smooth.
//!
//! At nearly a thousand frames per second, whatever moves on a spring changes its speed by
//! very little from one frame to the next. A jump or a sudden start stands out.

use std::collections::HashMap;

use liquid_rust::*;

/// Fast enough to tell a jump from quick motion.
pub const FINE: f64 = 960.0;

#[allow(dead_code)]
pub struct Film {
    pub hz: f64,
    pub size: Rect,
    pub frames: Vec<Vec<Drawn>>,
}

/// Lets `seconds` pass at `hz` frames per second. `act` runs before each frame, with the
/// time since the start.
pub fn film<S>(h: &mut Harness<S>, hz: f64, seconds: f64, mut act: impl FnMut(&mut Harness<S>, f64)) -> Film {
    h.settle();
    let size = Rect::from_origin_size(Point::ZERO, h.size());
    let mut frames = vec![h.drawn()];
    for i in 0..(seconds * hz).round() as usize {
        act(h, i as f64 / hz);
        h.step(1.0 / hz);
        frames.push(h.drawn());
    }
    Film { hz, size, frames }
}

#[derive(Clone, Debug)]
pub struct Flaw {
    pub time: f64,
    pub what: String,
}

fn seen(d: &Drawn, window: Rect) -> Rect {
    d.clip.map_or(window, |c| c.intersect(&window)).intersect(&d.rect)
}
fn covers(a: Rect, b: Rect) -> bool {
    a.expand(0.5).intersect(&b) == b
}
pub fn edges(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.right(), r.bottom()]
}
fn name(d: &Drawn) -> String {
    let r = d.rect;
    format!("{} {:.1},{:.1} {:.1}x{:.1} alpha {:.2}", d.kind, r.x, r.y, r.w, r.h, d.alpha)
}

/// Whether something else takes the place of `d`, as when a solid knob turns into glass, or
/// one shape is drawn in several pieces.
fn replaced(d: &Drawn, other: &[Drawn]) -> bool {
    let close = |o: &Drawn| (0..4).all(|k| (edges(o.rect)[k] - edges(d.rect)[k]).abs() < 1.0);
    other.iter().any(|o| close(o) && (o.kind != d.kind || (o.alpha - d.alpha).abs() < 0.05))
}

/// For each item, its index in the frame before.
fn follow(a: &[Drawn], b: &[Drawn]) -> Vec<Option<usize>> {
    let group = |list: &[Drawn]| {
        let mut by: HashMap<(&'static str, u64), Vec<usize>> = HashMap::new();
        for (i, d) in list.iter().enumerate() {
            by.entry((d.kind, d.id)).or_default().push(i);
        }
        by
    };
    let far = |p: &Drawn, q: &Drawn| -> f32 {
        let (e, f) = (edges(p.rect), edges(q.rect));
        let place = (0..4).map(|k| (e[k] - f[k]).abs()).sum::<f32>();
        // Two in the same place are told apart by their colours.
        let look = (p.alpha - q.alpha).abs() + (p.color.r - q.color.r).abs() + (p.color.b - q.color.b).abs();
        place + (p.radius - q.radius).abs() + look
    };
    let old = group(a);
    let mut out = vec![None; b.len()];
    for (key, new) in group(b) {
        let Some(old) = old.get(&key) else { continue };
        let nearest = |d: &Drawn, list: &[usize], of: &[Drawn]| {
            list.iter().copied().min_by(|x, y| far(&of[*x], d).total_cmp(&far(&of[*y], d)))
        };
        let mut left = old.clone();
        for &j in &new {
            // Two that are closest to each other are the same.
            let Some(i) = nearest(&b[j], old, a) else { continue };
            if nearest(&a[i], &new, b) == Some(j) && far(&a[i], &b[j]) < 40.0 {
                out[j] = Some(i);
                left.retain(|o| *o != i);
            }
        }
        let open: Vec<usize> = new.iter().copied().filter(|j| out[*j].is_none()).collect();
        if open.len() == left.len() {
            for (j, i) in open.into_iter().zip(left).filter(|(j, i)| far(&a[*i], &b[*j]) < 80.0) {
                out[j] = Some(i);
            }
        }
    }
    out
}

impl Film {
    /// Whether anything that stays visible is at another place in frame `n` than before.
    pub fn moves(&self, n: usize) -> Option<String> {
        let (a, b) = (&self.frames[n - 1], &self.frames[n]);
        let moved = |d: &Drawn, i: usize| (0..4).any(|k| (edges(d.rect)[k] - edges(a[i].rect)[k]).abs() > 0.05);
        let pairs = b.iter().zip(follow(a, b)).filter(|(d, _)| d.alpha > 0.02 && !seen(d, self.size).is_empty());
        pairs.filter_map(|(d, i)| Some((d, i?))).find(|(d, i)| moved(d, *i)).map(|(d, _)| name(d))
    }
    /// The largest distance, in pixels, between what two films show at the same time.
    pub fn differs(&self, other: &Film) -> (f32, String) {
        let mut worst = (0.0, String::new());
        let k = other.hz / self.hz;
        for (n, a) in self.frames.iter().enumerate() {
            let Some(b) = other.frames.get((n as f64 * k).round() as usize) else { break };
            for d in a.iter().filter(|d| d.alpha > 0.15 && !seen(d, self.size).is_empty()) {
                let near = |o: &Drawn| (0..4).map(|k| (edges(o.rect)[k] - edges(d.rect)[k]).abs()).fold(0.0, f32::max);
                let same = b.iter().filter(|o| (o.kind, o.id) == (d.kind, d.id)).map(near).fold(99.0, f32::min);
                if same > worst.0 {
                    worst = (same, format!("{:.3} s: {}", self.seconds(n), name(d)));
                }
            }
        }
        worst
    }
    /// With left and right swapped.
    pub fn mirrored(mut self) -> Film {
        let w = self.size.w;
        for d in self.frames.iter_mut().flatten() {
            d.rect = d.rect.mirrored(w);
            d.clip = d.clip.map(|c| c.mirrored(w));
        }
        self
    }
    pub fn seconds(&self, i: usize) -> f64 {
        i as f64 / self.hz
    }
    /// Everything that appears or vanishes while visible, jumps, or changes its speed at
    /// once by more than `speed` pixels per second.
    pub fn flaws(&self, speed: f32) -> Vec<Flaw> {
        let dt = 1.0 / self.hz as f32;
        let mut out = Vec::new();
        let mut before: Option<Vec<Option<usize>>> = None;
        for n in 1..self.frames.len() {
            let (a, b) = (&self.frames[n - 1], &self.frames[n]);
            let map = follow(a, b);
            let time = self.seconds(n);
            let win = self.size;
            let visible = |d: &Drawn, above: &[Drawn]| {
                let r = seen(d, win);
                if above
                    .iter()
                    .any(|o| o.kind == "fill" && o.alpha > 0.99 && o.radius == 0.0 && covers(seen(o, win), r))
                {
                    return false;
                }
                let thick = r.w.min(r.h);
                let room = if d.clip.is_some() { 3.0 } else { 0.0 };
                d.alpha > 0.06 && thick > 0.3 && (thick > room || thick > 0.9 * d.rect.w.min(d.rect.h))
            };
            let mut gone = vec![true; a.len()];
            for (j, m) in map.iter().enumerate() {
                let d = &b[j];
                let Some(i) = *m else {
                    if visible(d, &b[j + 1..]) && !replaced(d, a) {
                        out.push(Flaw { time, what: format!("appears: {}", name(d)) });
                    }
                    continue;
                };
                gone[i] = false;
                let p = &a[i];
                if (d.alpha - p.alpha).abs() > 0.05 {
                    let what = format!("alpha {:.2} to {:.2}: {}", p.alpha, d.alpha, name(d));
                    out.push(Flaw { time, what });
                } else if (0..3).any(|k| {
                    let (x, y) = ([d.color.r, d.color.g, d.color.b], [p.color.r, p.color.g, p.color.b]);
                    (x[k] - y[k]).abs() * d.alpha > 0.06
                }) {
                    out.push(Flaw { time, what: format!("colour: {}", name(d)) });
                }
                if d.alpha.max(p.alpha) < 0.02 {
                    continue;
                }
                let (e0, e1) = (edges(p.rect), edges(d.rect));
                let v = std::array::from_fn::<f32, 4, _>(|k| (e1[k] - e0[k]) / dt);
                let v0 = match before.as_ref().map(|b| b[i]) {
                    Some(Some(h)) => {
                        let e = edges(self.frames[n - 2][h].rect);
                        std::array::from_fn(|k| (e0[k] - e[k]) / dt)
                    }
                    Some(None) => v,
                    None => [0.0; 4],
                };
                let jump = (0..4).map(|k| (v[k] - v0[k]).abs()).fold(0.0, f32::max);
                if jump > speed {
                    let what = format!("speed by {jump:.0} ({:.2} px): {}", jump * dt, name(d));
                    out.push(Flaw { time, what });
                }
            }
            for (i, d) in a.iter().enumerate().filter(|(i, _)| gone[*i]) {
                if visible(d, &a[i + 1..]) && !replaced(d, b) {
                    out.push(Flaw { time, what: format!("vanishes: {}", name(d)) });
                }
            }
            before = Some(map);
        }
        out
    }
}
