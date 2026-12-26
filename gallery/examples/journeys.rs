//! Finds the frames that take longest while apps are used, rather than how long they take on
//! average: a single late frame is what people notice.
//!
//! `cargo run --release -p gallery --example journeys [name] [times]`
//!
//! With `ALL=1` it shows every frame rather than the worst of each step.
//!
//! Each journey runs several times from the very beginning, with nothing in any cache, and the
//! quickest time of each frame counts, so that other work of the computer does not. All times
//! are those of the processor, and nothing is really drawn. What the graphics card has to do is
//! up to `frames.rs`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

use gallery::{Gallery, Page};
use liquid_rust::*;

#[allow(dead_code)]
#[path = "../../crates/liquid-rust/examples/mail.rs"]
mod mail;

/// Counts how often this thread asks for memory.
struct Counting;
thread_local!(static COUNT: Cell<usize> = const { Cell::new(0) });
fn count() {
    let _ = COUNT.try_with(|c| c.set(c.get() + 1));
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: everything is left to the system's allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(p, l, n) }
    }
}

// Only here for its feature, which is a graphics card that does nothing.
use wgpu as _;

/// One frame, and what led to it.
struct Frame {
    what: String,
    work: Work,
    /// Reacting to input and everything else that is not in `work`.
    other: Duration,
    /// Preparing it for the graphics card.
    preparing: Duration,
    allocations: usize,
    drawn: FrameStats,
}
impl Frame {
    fn total(&self) -> Duration {
        let w = &self.work;
        w.building + w.laying_out + w.painting + self.other + self.preparing
    }
    fn keep_quickest(&mut self, o: &Frame) {
        let (a, b) = (&mut self.work, &o.work);
        a.building = a.building.min(b.building);
        a.laying_out = a.laying_out.min(b.laying_out);
        a.painting = a.painting.min(b.painting);
        self.other = self.other.min(o.other);
        self.preparing = self.preparing.min(o.preparing);
        self.allocations = self.allocations.min(o.allocations);
    }
    fn print(&self) {
        let ms = |d: Duration| format!("{:.2}", d.as_secs_f64() * 1e3);
        let (w, d) = (&self.work, &self.drawn);
        println!(
            "  {:<34}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>7}{:>7}{:>8}",
            self.what,
            ms(self.total()),
            ms(self.other),
            ms(w.building),
            ms(w.laying_out),
            ms(w.painting),
            ms(self.preparing),
            self.allocations,
            w.built,
            w.shaped,
            d.rasterized,
            d.uploaded / 1024
        );
    }
}

/// A window that is used, frame by frame.
struct User<S: 'static> {
    h: Harness<S>,
    log: Vec<Frame>,
    shown: bool,
}
impl<S> User<S> {
    fn new(state: S, (w, h): (f32, f32), view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Self {
        let (start, count) = (Instant::now(), COUNT.get());
        let h = Harness::with_size(state, w, h, view).scale(2.0);
        let mut u = User { h, log: Vec::new(), shown: false };
        u.note("the first frame", start, count);
        u.rest("then");
        u
    }
    fn note(&mut self, what: &str, start: Instant, count: usize) {
        let (all, allocations) = (start.elapsed(), COUNT.get() - count);
        let work = self.h.work();
        let drawn = if self.shown { self.h.draw_changes() } else { self.h.draw() };
        self.shown = true;
        let other = all.saturating_sub(work.building + work.laying_out + work.painting);
        self.log.push(Frame { what: what.into(), work, other, preparing: self.h.preparing(), allocations, drawn });
    }
    /// Does something that takes a single frame.
    fn act(&mut self, what: &str, f: impl FnOnce(&mut Harness<S>)) {
        let (start, count) = (Instant::now(), COUNT.get());
        f(&mut self.h);
        self.note(what, start, count);
    }
    fn input(&mut self, what: &str, i: Input) {
        self.h.step(1.0 / 60.0);
        self.h.work();
        self.act(what, |h| h.input(i));
    }
    /// Lets things move until they rest, or for a while.
    fn rest(&mut self, what: &str) {
        for _ in 0..90 {
            if !self.h.is_animating() {
                break;
            }
            self.act(what, |h| h.step(1.0 / 60.0));
        }
    }
    fn mouse(&mut self, what: &str, button: PointerButton, pressed: bool) {
        self.input(what, Input::PointerButton { button, pressed });
    }
    fn press(&mut self, what: &str, button: PointerButton, p: Point) {
        self.h.step(1.0);
        self.input(what, Input::PointerMoved(p));
        self.mouse(what, button, true);
        self.mouse(what, button, false);
        self.rest(what);
    }
    fn click(&mut self, label: &str) {
        let p = self.h.get(label).rect.center();
        self.press(label, PointerButton::Primary, p);
    }
    fn shortcut(&mut self, s: &str) {
        self.act(s, |h| h.shortcut(s));
        self.rest(s);
    }
    fn wheel(&mut self, what: &str, dy: f32) {
        self.input(what, Input::Wheel { delta: pt(0.0, dy), precise: true, phase: WheelPhase::Moved });
    }
    fn fling(&mut self, speed: f32, frames: usize) {
        self.h.move_to(pt(700.0, 400.0));
        self.h.work();
        for i in 0..frames {
            self.wheel("fling", -speed * (i.min(20) as f32 / 20.0));
        }
        self.rest("coast");
    }
}

const SIZE: (f32, f32) = (1120.0, 760.0);

fn gallery(page: Page) -> User<Gallery> {
    let mut app = Gallery::default();
    app.page = page;
    User::new(app, SIZE, gallery::view)
}
fn start() -> Vec<Frame> {
    let begin = Instant::now();
    drop(TextSystem::new());
    println!("  fonts: {:.1} ms", begin.elapsed().as_secs_f64() * 1e3);
    gallery(Page::Glass).log
}
fn pages() -> Vec<Frame> {
    let mut u = gallery(Page::Glass);
    for p in &Page::ALL[1..] {
        u.act(p.title(), |h| h.update(|a| a.page = *p));
        u.rest(p.title());
    }
    u.log
}
fn overlays() -> Vec<Frame> {
    let mut u = gallery(Page::Overlays);
    for label in ["Arrange", "Sheet", "Popover", "Alert", "Actions", "Success"] {
        u.click(label);
        u.shortcut("escape");
    }
    u.shortcut("cmd+k");
    u.act("type", |h| h.type_text("d"));
    u.shortcut("escape");
    u.act("Pickers", |h| h.update(|a| a.page = Page::Pickers));
    u.rest("Pickers");
    for label in ["Date", "Time", "Colour"] {
        u.click(label);
        u.shortcut("escape");
    }
    u.act("Text", |h| h.update(|a| a.page = Page::Text));
    u.rest("Text");
    u.click("Country");
    u.act("suggestions", |h| h.type_text("a"));
    u.rest("suggestions");
    u.log
}
fn look() -> Vec<Frame> {
    let mut u = User::new(mail::Mail::default(), SIZE, mail::view);
    for a in [Appearance::Dark, Appearance::Light] {
        u.act("light and dark", |h| h.settings(Settings { appearance: Some(a), ..Default::default() }));
        u.rest("light and dark");
    }
    u.log
}
fn board() -> Vec<Frame> {
    let mut u = gallery(Page::Lists);
    u.click("Board");
    let from = u.h.get("Night train").rect.center();
    u.input("pick up", Input::PointerMoved(from));
    u.mouse("pick up", PointerButton::Primary, true);
    for i in 0..60 {
        u.input("carry", Input::PointerMoved(from + pt(i as f32 * 8.0, i as f32 * 2.0)));
    }
    u.mouse("drop", PointerButton::Primary, false);
    u.rest("drop");
    u.log
}

fn row_of(i: usize) -> ListRow<usize> {
    list_row(format!("Row number {i}")).subtitle(format!("The line below row {i}")).icon(icons::FILE_TEXT)
}
fn list() -> Vec<Frame> {
    let view = |n: &usize, _: &ViewCx| list_page("Rows", lazy_list(*n, |_, i| row_of(i))).el();
    let mut u = User::new(1_000_000, SIZE, view);
    u.fling(400.0, 60);
    u.log
}
fn table_of_cells() -> Vec<Frame> {
    let view = |n: &usize, _: &ViewCx| {
        let column = |c| table_column(format!("Column {c}"), move |_: &usize, i| text(format!("{}", i * 7919 + c)));
        table((0..8).map(column), *n).label("Cells").el()
    };
    let mut u = User::new(1_000_000, SIZE, view);
    u.fling(400.0, 60);
    u.log
}
fn prose(n: usize) -> String {
    let words = ["river", "stone", "quiet", "lantern", "harbour", "window", "morning", "paper", "walk", "seven"];
    let line = |i: usize| (0..3 + i % 23).map(|w| words[(i * 7 + w * 3) % 10]).collect::<Vec<_>>().join(" ");
    (0..n).map(|i| line(i) + ".\n").collect()
}
struct Doc {
    text: String,
}
fn document() -> User<Doc> {
    User::new(Doc { text: prose(20_000) }, SIZE, |d: &Doc, _| text_editor(bind!(d.text)).label("Text").el())
}
fn editing() -> Vec<Frame> {
    let mut u = document();
    u.press("click", PointerButton::Primary, pt(500.0, 300.0));
    for c in ["a", "b", " ", "\n", "c"] {
        u.act("type at the start", |h| h.type_text(c));
    }
    u.shortcut("cmd+end");
    for c in ["a", "b", " ", "\n", "c"] {
        u.act("type at the end", |h| h.type_text(c));
    }
    u.shortcut("cmd+a");
    u.shortcut("cmd+c");
    u.shortcut("cmd+end");
    u.shortcut("cmd+v");
    u.shortcut("cmd+z");
    u.fling(900.0, 40);
    u.log
}
fn resizing() -> Vec<Frame> {
    let mut u = User::new(mail::Mail::default(), SIZE, mail::view);
    for i in 0..60 {
        u.act("mail", |h| h.resize(1120.0 - i as f32 * 9.0, 760.0 - i as f32 * 2.0));
    }
    let mut log = u.log;
    let long = |s: &String, _: &ViewCx| scroll_page("Text", text(s.as_str())).el();
    let mut u = User::new(prose(2000), SIZE, long);
    for i in 0..10 {
        u.act("2000 lines of text", |h| h.resize(1120.0 - i as f32 * 9.0, 760.0));
    }
    log.append(&mut u.log);
    let mut u = document();
    for i in 0..10 {
        u.act("editor, 20000 lines", |h| h.resize(1120.0 - i as f32 * 9.0, 760.0));
    }
    log.append(&mut u.log);
    log
}
fn chart() -> Vec<Frame> {
    let view = |n: &usize, _: &ViewCx| {
        let points = (0..*n).map(|i| (format!("{i}"), ((i * 7919) % 1000) as f32 + (i as f32 / 300.0).sin() * 900.0));
        line_chart(points).label("Load").height(400.0).padding(20.0)
    };
    let mut u = User::new(10_000, SIZE, view);
    for i in 0..20 {
        u.input("hover", Input::PointerMoved(pt(100.0 + i as f32 * 20.0, 200.0)));
    }
    u.act("rebuild", |h| h.update(|_| {}));
    u.log
}
fn photo() -> Image {
    let (w, h) = (4000u32, 3000u32);
    let color = |n: u32| [(n % w / 16) as u8, (n / w / 12) as u8, ((n % w ^ n / w) >> 4) as u8, 255];
    Image::from_rgba(w, h, (0..w * h).flat_map(color).collect()).expect("the right number of pixels")
}
fn chat() -> Vec<Frame> {
    #[derive(Default)]
    struct Chat(Vec<Image>);
    let view = |c: &Chat, _: &ViewCx| {
        let message = |c: &Chat, i: usize| {
            let photo = c.0[i].clone();
            column((text(format!("Photo {i}")), image(photo).height(200.0).width(280.0))).padding(8.0)
        };
        list_page("Chat", lazy_list(c.0.len(), message).starts_at_end()).el()
    };
    let mut u = User::new(Chat::default(), SIZE, view);
    for _ in 0..3 {
        let photo = photo();
        u.act("a photo arrives", |h| h.update(|c| c.0.push(photo)));
        u.rest("a photo arrives");
    }
    u.log
}
/// All icons, found in their source, because apps only name the ones that they use.
fn all_icons() -> Vec<Icon> {
    let source = include_str!("../../crates/liquid-rust/src/icons.rs");
    let path = |i: &str| i.split('"').nth(2).map(|path| Icon { name: "", path: path.to_owned().leak(), view_box: 24 });
    source.split(": Icon = i(").skip(1).filter_map(|i| path(i.split_once('"')?.1)).collect()
}
fn icons_of_all_sizes() -> Vec<Frame> {
    let icons = all_icons();
    let view = move |size: &f32, _: &ViewCx| {
        wrap_row(4.0, icons.iter().take(1500).map(|i| icon(*i).size(*size).el()).collect::<Vec<_>>()).el()
    };
    let mut u = User::new(12.0, SIZE, view);
    for i in 1..8 {
        u.act("a new size", |h| h.update(|s| *s = 12.0 + i as f32));
        u.rest("a new size");
    }
    u.log
}
fn large_with(remembered: bool) -> Vec<Frame> {
    struct App {
        name: String,
        items: Vec<(String, bool)>,
    }
    let rows = |app: &App| {
        let row = |(i, (name, done)): (usize, &(String, bool))| {
            row((
                checkbox(name, *done).on_change(move |a: &mut App, v, _| a.items[i].1 = v),
                spacer(),
                text(format!("{i}")).secondary(),
            ))
            .padding(8.0)
            .background(Color::hex(0x808080).alpha(0.2), 8.0)
        };
        column(app.items.iter().take(1000).enumerate().map(row).collect::<Vec<_>>()).el()
    };
    let view = move |app: &App, _: &ViewCx| {
        let rows = if remembered { memo(&app.items, rows) } else { rows(app) };
        column((text_field(bind!(app.name)).label("Name"), scroll(rows).flex(1.0))).items(Align::Stretch).el()
    };
    let items = (0..50_000).map(|i| (format!("Item {i}"), i % 3 == 0)).collect();
    let mut u = User::new(App { name: String::new(), items }, SIZE, view);
    u.click("Name");
    for c in ["a", "b", "c"] {
        u.act("type beside 1000 rows", |h| h.type_text(c));
        u.rest("type beside 1000 rows");
    }
    u.fling(40.0, 20);
    u.log
}

fn large() -> Vec<Frame> {
    large_with(false)
}
fn large_and_remembered() -> Vec<Frame> {
    large_with(true)
}

type Journey = fn() -> Vec<Frame>;
const JOURNEYS: [(&str, Journey); 14] = [
    ("start", start),
    ("pages", pages),
    ("overlays", overlays),
    ("light and dark", look),
    ("board", board),
    ("list", list),
    ("table", table_of_cells),
    ("editor", editing),
    ("resizing", resizing),
    ("chart", chart),
    ("chat", chat),
    ("icons", icons_of_all_sizes),
    ("large app", large),
    ("memo: the same with one", large_and_remembered),
];

fn main() {
    // SAFETY: there are no other threads yet.
    unsafe {
        std::env::set_var("WGPU_BACKEND", "noop");
        std::env::set_var("WGPU_NOOP_BACKEND", "1");
    }
    let only = std::env::args().nth(1);
    let times = std::env::args().nth(2).and_then(|n| n.parse().ok()).unwrap_or(5);
    for (name, journey) in JOURNEYS.iter().filter(|j| only.as_ref().is_none_or(|o| j.0.starts_with(o.as_str()))) {
        println!(
            "\n{name:<36}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>7}{:>7}{:>8}",
            "ms", "input", "build", "layout", "paint", "prepare", "allocs", "built", "shaped", "drawn", "KB sent"
        );
        // Fonts and what has been drawn are kept by thread.
        let run = || std::thread::spawn(*journey).join().expect("the journey ends");
        let mut frames = run();
        for _ in 1..times {
            for (f, o) in frames.iter_mut().zip(run()) {
                f.keep_quickest(&o);
            }
        }
        // The worst of each step, in the order in which they came.
        let mut worst: Vec<Frame> = Vec::new();
        let n = frames.len();
        if std::env::var_os("ALL").is_some() {
            frames.iter().for_each(Frame::print);
        }
        for f in frames {
            match worst.iter_mut().find(|w| w.what == f.what) {
                Some(w) if w.total() < f.total() => *w = f,
                Some(_) => {}
                None => worst.push(f),
            }
        }
        worst.iter().for_each(Frame::print);
        println!("  ({n} frames)");
    }
}
