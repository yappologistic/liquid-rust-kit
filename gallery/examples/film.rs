//! Films the gallery without a window: a pointer uses it, and every frame goes to standard
//! output as raw pixels.
//!
//! ```sh
//! cargo run --release -p gallery --example film |
//!     ffmpeg -f rawvideo -pix_fmt rgba -s 1680x1050 -r 60 -i - -pix_fmt yuv420p film.mp4
//! ```

use std::io::Write;

use gallery::{Gallery, view};
use liquid_rust::*;

const SIZE: (f32, f32) = (1120.0, 700.0);
const SCALE: f32 = 1.5;
const FPS: f64 = 60.0;

struct Film {
    h: Harness<Gallery>,
    at: Point,
    out: std::io::StdoutLock<'static>,
}
impl Film {
    fn frame(&mut self) {
        self.h.step(1.0 / FPS);
        let mut p = self.h.render();
        draw_pointer(&mut p, self.at);
        self.out.write_all(&p.data).expect("the reader of the film to stay");
    }
    fn wait(&mut self, seconds: f64) {
        for _ in 0..(seconds * FPS) as usize {
            self.frame();
        }
    }
    /// Moves the pointer the way a hand does: quickly on the way, gently at both ends.
    fn go(&mut self, to: Point, seconds: f64) {
        let (from, n) = (self.at, (seconds * FPS).max(1.0) as usize);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            self.at = from.lerp(to, t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
            self.h.move_to(self.at);
            self.frame();
        }
    }
    fn go_to(&mut self, label: &str) {
        // Not the text beside a control, which has the same label.
        let mut named = self.h.nodes().into_iter().filter(|n| n.label == label);
        let control = named.clone().find(|n| n.role != accesskit::Role::Label).or(named.next());
        let to = control.unwrap_or_else(|| self.h.get(label)).rect.center();
        let seconds = 0.3 + (self.at.distance(to) / 1400.0) as f64;
        self.go(to, seconds);
    }
    fn click(&mut self, label: &str) {
        self.go_to(label);
        self.wait(0.05);
        self.h.press();
        self.wait(0.09);
        self.h.release();
    }
    fn drag(&mut self, path: &[(Point, f64)]) {
        self.wait(0.1);
        self.h.press();
        for (p, seconds) in path {
            self.go(*p, *seconds);
        }
        self.h.release();
    }
    /// Turns the wheel of a trackpad.
    fn scroll(&mut self, dy: f32, seconds: f64) {
        let n = (seconds * FPS) as usize;
        let wheel = |f: &mut Film, dy: f32, phase| {
            f.h.input(Input::Wheel { delta: pt(0.0, dy), precise: true, phase });
            f.frame();
        };
        for i in 0..n {
            let t = i as f32 / n as f32;
            wheel(self, dy / n as f32 * 2.0 * (1.0 - t), WheelPhase::Moved);
        }
        wheel(self, 0.0, WheelPhase::Ended);
    }
}

/// An arrow with an outline, whose tip is at `at`.
fn draw_pointer(p: &mut Pixels, at: Point) {
    const SHAPE: [(f32, f32); 7] =
        [(0.0, 0.0), (0.0, 16.5), (3.9, 12.9), (6.6, 19.0), (9.3, 17.8), (6.7, 11.9), (12.0, 11.6)];
    // Distance to the outline, negative inside.
    let distance = |x: f32, y: f32| {
        let (mut d, mut inside) = (f32::MAX, false);
        for i in 0..SHAPE.len() {
            let (a, b) = (SHAPE[i], SHAPE[(i + 1) % SHAPE.len()]);
            let (ex, ey, wx, wy) = (b.0 - a.0, b.1 - a.1, x - a.0, y - a.1);
            let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
            d = d.min((wx - ex * t).hypot(wy - ey * t));
            inside ^= (a.1 > y) != (b.1 > y) && x < ex * (y - a.1) / ey + a.0;
        }
        if inside { -d } else { d }
    };
    let (ox, oy) = (at.x * SCALE, at.y * SCALE);
    for y in (oy - 4.0).max(0.0) as u32..((oy + 34.0) as u32).min(p.height) {
        for x in (ox - 4.0).max(0.0) as u32..((ox + 24.0) as u32).min(p.width) {
            let d = distance((x as f32 + 0.5 - ox) / SCALE, (y as f32 + 0.5 - oy) / SCALE) * SCALE;
            let body = (0.5 - d).clamp(0.0, 1.0);
            let all = (0.5 - (d - 1.7)).clamp(0.0, 1.0);
            let i = ((y * p.width + x) * 4) as usize;
            for c in &mut p.data[i..i + 3] {
                let under = *c as f32 * (1.0 - all) + 255.0 * all;
                *c = (under * (1.0 - body) + 20.0 * body) as u8;
            }
        }
    }
}

fn main() {
    let h = Harness::with_size(Gallery::default(), SIZE.0, SIZE.1, view).scale(SCALE);
    let mut f = Film { h, at: pt(700.0, 420.0), out: std::io::stdout().lock() };
    f.h.settle();

    // Glass over the sunset.
    f.wait(0.5);
    f.go(pt(740.0, 270.0), 0.5);
    f.drag(&[(pt(560.0, 230.0), 0.9), (pt(850.0, 330.0), 1.0), (pt(700.0, 270.0), 0.8)]);
    f.wait(0.3);
    f.click("Tinted");
    f.wait(0.6);
    f.click("Clear");
    f.wait(0.3);

    // Controls.
    f.click("Controls");
    f.wait(0.5);
    f.click("Silent");
    f.wait(0.3);
    let r = f.h.get("Volume").rect;
    let on = |t: f32| pt(r.x + r.w * t, r.center().y);
    f.go(on(0.6), 0.5);
    f.drag(&[(on(0.9), 0.6), (on(0.25), 0.7)]);
    f.wait(0.3);

    // Photos, with menus and dialogs that grow out of what was clicked.
    f.click("Menus and dialogs");
    f.wait(0.4);
    f.click("Arrange");
    f.wait(0.4);
    f.go_to("Export");
    f.wait(0.6);
    f.click("Name");
    f.wait(0.6);
    f.click("New album");
    f.wait(0.7);
    f.h.type_text("Coast");
    f.wait(0.4);
    f.click("Create album");
    f.wait(0.8);
    f.click("Ember");
    f.wait(0.3);
    f.click("Delete");
    f.wait(0.9);
    f.click("Keep");
    f.wait(0.5);

    // Lists.
    f.click("Lists and tables");
    f.wait(0.3);
    f.click("Grid");
    f.wait(0.4);
    f.go(pt(700.0, 420.0), 0.4);
    f.scroll(-900.0, 0.5);
    f.wait(1.0);
    f.scroll(500.0, 0.4);
    f.wait(0.6);
    f.click("Board");
    f.wait(0.4);
    let card = f.h.get("Concert").rect.center();
    let to = f.h.get("Night train").rect.center();
    f.go(card, 0.5);
    f.drag(&[(pt(to.x + 20.0, to.y + 40.0), 0.9), (pt(to.x + 10.0, to.y + 40.0), 0.3)]);
    f.wait(0.7);

    // Light to dark.
    f.click("Appearance");
    f.wait(0.5);
    f.click("Dark");
    f.wait(0.8);
    f.click("Indicators");
    f.wait(1.4);
    f.click("Glass");
    f.wait(1.2);
}
