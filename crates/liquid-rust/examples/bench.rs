//! Measures the processor time and the memory allocations of the framework, without the
//! graphics card.
//!
//! `cargo run --release -p liquid-rust --example bench`

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use liquid_rust::*;

/// Counts how often memory is asked for.
struct Counting;
static COUNT: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: everything is left to the system's allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        COUNT.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        COUNT.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}

struct App {
    count: usize,
    text: String,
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
fn list(app: &App, _: &ViewCx) -> El<App> {
    lazy_list(app.count, |_, i| list_row(format!("Row {i}")).subtitle("With a line of supporting text")).el()
}
fn grid_of_cells(app: &App, _: &ViewCx) -> El<App> {
    let columns = (0..6).map(|c| table_column(format!("Column {c}"), move |_: &App, i| text(format!("{c}, {i}"))));
    table(columns, app.count).label("Cells").el()
}
fn editor(app: &App, _: &ViewCx) -> El<App> {
    text_editor(bind!(app.text)).label("Text").el()
}

/// Shows the medians of a number of runs.
fn time(name: &str, n: usize, mut f: impl FnMut(usize)) {
    let mut runs: Vec<(f64, usize)> = (0..n)
        .map(|i| {
            let (start, count) = (Instant::now(), COUNT.load(Ordering::Relaxed));
            f(i);
            (start.elapsed().as_secs_f64() * 1e6, COUNT.load(Ordering::Relaxed) - count)
        })
        .collect();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mid, slow) = (runs[n / 2].0, runs[n * 95 / 100].0);
    runs.sort_by_key(|r| r.1);
    println!("  {name:<34}{mid:>9.0} µs{slow:>9.0} µs{:>10}", runs[n / 2].1);
}
fn wheel(dy: f32) -> Input {
    Input::Wheel { delta: pt(0.0, dy), precise: true, phase: WheelPhase::Moved }
}
fn title(name: &str) {
    println!("\n{name:<39}{:>9}{:>12}{:>13}", "median", "95 %", "allocations");
}
fn scrolling(h: &mut Harness<App>) {
    h.move_to(pt(850.0, 300.0));
    time("nothing changes", 100, |_| h.frame());
    time("scroll", 100, |i| h.input(wheel(if i % 20 < 10 { -9.0 } else { 9.0 })));
    time("hover", 100, |i| h.move_to(pt(850.0, 40.0 + (i * 7 % 600) as f32)));
}

fn main() {
    let app = |count| App { count, text: String::new() };
    for count in [20, 200, 2000] {
        title(&format!("{count} rows, {} elements", count * 9));
        let mut h = Harness::with_size(app(count), 900.0, 700.0, view);
        time("rebuild, layout and paint", 100, |i| h.resize(900.0, 700.0 + (i % 2) as f32));
        h.settle();
        scrolling(&mut h);
    }
    for (name, view) in [("lazy list", list as fn(&App, &ViewCx) -> El<App>), ("table", grid_of_cells)] {
        title(&format!("{name}, 100,000 rows"));
        let mut h = Harness::with_size(app(100_000), 900.0, 700.0, view);
        time("rebuild, layout and paint", 100, |i| h.resize(900.0, 700.0 + (i % 2) as f32));
        h.settle();
        scrolling(&mut h);
        time("scroll far", 100, |i| h.input(wheel(if i % 20 < 10 { -90_000.0 } else { 80_000.0 })));
    }
    title("text editor, 10,000 lines");
    let line = "A line of text that is long enough to look like prose, more or less.\n";
    let mut h = Harness::with_size(App { count: 0, text: line.repeat(10_000) }, 900.0, 700.0, editor);
    h.click(pt(300.0, 300.0));
    h.settle();
    scrolling(&mut h);
    h.click(pt(300.0, 300.0));
    time("type at the start", 100, |_| h.type_text("a"));
    h.shortcut("cmd+end");
    h.settle();
    time("type at the end", 100, |_| h.type_text("a"));
}
