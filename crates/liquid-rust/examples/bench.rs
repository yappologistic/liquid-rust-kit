//! Measures the processor time of the framework, without the graphics card.
//!
//! `cargo run --release -p liquid-rust --example bench`

use std::time::Instant;

use liquid_rust::*;

struct App {
    count: usize,
}

fn view(app: &App, cx: &ViewCx) -> El<App> {
    let k = &cx.theme.colors;
    scroll(
        column(
            (0..app.count)
                .map(|i| {
                    row((
                        icon(icons::FILE_TEXT).secondary(),
                        column((
                            text(format!("Item number {i}")).headline(),
                            text("With a line of supporting text").footnote().secondary(),
                        ))
                        .gap(2.0)
                        .flex(1.0),
                        button("Open").on_press(|_: &mut App, _| {}),
                    ))
                    .padding(12.0)
                    .background(k.surface, 14.0)
                })
                .collect::<Vec<_>>(),
        )
        .items(Align::Stretch),
    )
    .el()
}

/// The median time of a number of runs, in microseconds.
fn time(name: &str, n: usize, mut f: impl FnMut(usize)) {
    let mut t: Vec<f64> = (0..n)
        .map(|i| {
            let start = Instant::now();
            f(i);
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    t.sort_by(f64::total_cmp);
    println!("{name:<44}{:>9.0} µs   (slowest of 95 %: {:.0} µs)", t[n / 2], t[n * 95 / 100]);
}

fn main() {
    for count in [20, 200, 2000] {
        println!("{count} rows, {} elements, 900 x 700 window", count * 9);
        let mut h = Harness::with_size(App { count }, 900.0, 700.0, view);
        time("  rebuild, layout and paint", 100, |i| h.resize(900.0, 700.0 + (i % 2) as f32));
        h.settle();
        time("  scroll", 100, |i| {
            h.input(Input::Wheel {
                delta: pt(0.0, if i % 20 < 10 { -9.0 } else { 9.0 }),
                precise: true,
                phase: WheelPhase::Moved,
            });
        });
        time("  hover", 100, |i| h.move_to(pt(850.0, 40.0 + (i * 7 % 600) as f32)));
    }
}
