//! Counts what frames cost the graphics card, for typical screens and for small changes to
//! them.
//!
//! `cargo run --release -p gallery --example frames`
//!
//! Per pixel of the window: how often a shader ran for it, how often shaders read a
//! texture, and how much was copied. The step that shows a finished frame in a window comes
//! on top and is always one pass and one read. Times are a hint at best, because here they
//! are often those of a software renderer.

use std::time::Instant;

use gallery::{Gallery, Page};
use liquid_rust::*;

#[allow(dead_code)]
#[path = "../../crates/liquid-rust/examples/mail.rs"]
mod mail;

fn buttons(n: &usize, cx: &ViewCx) -> El<usize> {
    let button = |i| button(format!("Button {i}")).style(ButtonStyle::Glass).el();
    let card = grid(110.0, 12.0, (0..*n).map(button).collect::<Vec<_>>())
        .padding(20.0)
        .background(Gradient::diagonal(&[cx.theme.colors.blue, cx.theme.colors.pink]), 22.0);
    scroll(card.padding(20.0)).el()
}
fn long_list(n: &usize, _: &ViewCx) -> El<usize> {
    let bar = toolbar("Rows")
        .trailing(toolbar_group((toolbar_button(icons::PLUS, "Add"), toolbar_button(icons::TRASH, "Delete"))));
    let row = |_: &usize, i| list_row(format!("Row {i}")).subtitle("With a line of supporting text");
    list_page(bar, lazy_list(*n, row)).el()
}

const SIZES: [(f32, f32, f32); 4] =
    [(1120.0, 760.0, 1.0), (1120.0, 760.0, 2.0), (1920.0, 1080.0, 2.0), (3840.0, 2160.0, 1.0)];

fn print(name: &str, (w, h, k): (f32, f32, f32), s: FrameStats, ms: f64) {
    let px = (w * h * k * k) as f64;
    println!(
        "{name:<34}{:>5}x{:<5}{:>6}{:>7}{:>7}{:>9.3}{:>9.3}{:>9.3}{:>9.1}",
        w * k,
        h * k,
        s.passes,
        s.captures,
        s.draw_calls,
        s.shaded as f64 / px,
        s.samples as f64 / px,
        s.copied as f64 / px,
        ms
    );
}
/// The cost of drawing everything, and the quickest of a few times.
fn whole<S>(name: &str, size: (f32, f32, f32), h: &mut Harness<S>) {
    let mut best = f64::MAX;
    let mut stats = FrameStats::default();
    for _ in 0..4 {
        let start = Instant::now();
        stats = h.draw();
        best = best.min(start.elapsed().as_secs_f64() * 1e3);
    }
    print(name, size, stats, best);
}
/// The most expensive of the frames after each step.
fn change<S>(name: &str, size: (f32, f32, f32), h: &mut Harness<S>, n: usize, step: impl Fn(&mut Harness<S>, usize)) {
    h.draw();
    let (mut worst, mut ms) = (FrameStats::default(), Vec::new());
    for i in 0..n {
        step(h, i);
        let start = Instant::now();
        let s = h.draw_changes();
        ms.push(start.elapsed().as_secs_f64() * 1e3);
        if s.shaded >= worst.shaded {
            worst = s;
        }
    }
    ms.sort_by(f64::total_cmp);
    print(name, size, worst, ms[n / 2]);
}

fn gallery(page: Page, (w, h, k): (f32, f32, f32)) -> Harness<Gallery> {
    let mut app = Gallery::default();
    app.page = page;
    let mut h = Harness::with_size(app, w, h, gallery::view).scale(k);
    h.run(1.5);
    h
}
fn wheel(dy: f32) -> Input {
    Input::Wheel { delta: pt(0.0, dy), precise: true, phase: WheelPhase::Moved }
}

fn main() {
    let heading = ["passes", "blurs", "draws", "shaded", "samples", "copied", "ms"];
    let line = |name: &str| {
        let [a, b, c, d, e, f, g] = heading;
        println!("\n{name:<45}{a:>6}{b:>7}{c:>7}{d:>9}{e:>9}{f:>9}{g:>9}");
    };
    for size @ (w, h, k) in SIZES {
        line("Everything");
        for page in Page::ALL {
            whole(&format!("gallery: {}", page.title()), size, &mut gallery(page, size));
        }
        let mut m = Harness::with_size(mail::Mail::default(), w, h, mail::view).scale(k);
        m.settle();
        whole("mail", size, &mut m);
        m.shortcut("cmd+n");
        m.settle();
        whole("mail: sheet open", size, &mut m);
        let mut l = Harness::with_size(100_000, w, h, long_list).scale(k);
        l.move_to(pt(w / 2.0, h / 2.0));
        l.input(wheel(-500.0));
        l.settle();
        whole("long list below a glass toolbar", size, &mut l);
        let mut b = Harness::with_size(60, w, h, buttons).scale(k);
        b.settle();
        whole("60 glass buttons in a card", size, &mut b);

        line("Changes");
        change("caret blinks in a sheet", size, &mut m, 4, |h, _| h.run(0.54));
        change("typing in a sheet", size, &mut m, 8, |h, _| h.type_text("a"));
        change("list scrolls", size, &mut l, 8, |h, _| h.input(wheel(-9.0)));
        change("pointer crosses buttons", size, &mut b, 30, |h, i| {
            h.move_to(pt(60.0 + i as f32 * 8.0, 60.0));
            h.run(1.0 / 60.0);
        });
        let mut g = gallery(Page::Indicators, size);
        change("spinners turn", size, &mut g, 8, |h, _| h.run(1.0 / 60.0));
        let mut g = gallery(Page::Controls, size);
        change("pointer crosses the sidebar", size, &mut g, 30, |h, i| {
            h.move_to(pt(100.0, 100.0 + i as f32 * 8.0));
            h.run(1.0 / 60.0);
        });
    }
}
