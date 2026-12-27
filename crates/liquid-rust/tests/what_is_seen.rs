//! While things move, a press acts on what is drawn under the pointer at that moment, and
//! not on what will be there or was there.
//!
//! `MONKEY=200 cargo test -p liquid-rust --test what_is_seen` tries more, and `MONKEY_FROM`
//! begins with another seed.

use std::collections::{HashMap, HashSet};

use liquid_rust::*;

/// Everything that can act has a number, by which it is known when it is drawn.
#[derive(Default)]
struct App {
    rows: Vec<u32>,
    chosen: HashSet<u32>,
    toasts: Toasts<App>,
    sidebar: bool,
    tab: usize,
    path: Vec<u32>,
    asks: Option<u32>,
    popover: bool,
    acted: Vec<u32>,
    next: u32,
}
/// Rows are known by their own number.
const BUTTON: u32 = 1000;
const SWIPE: u32 = 2000;
const TOAST: u32 = 3000;
const ALERT: u32 = 4000;
const PAGE: u32 = 5000;
/// Cells are the rows once more, as they are chosen in a grid.
const CELL: u32 = 6000;
const CELL_BUTTON: u32 = 7000;

fn act(n: u32) -> impl Fn(&mut App, &mut Cx) {
    move |app, _| app.acted.push(n)
}
fn color_of(n: u32) -> Color {
    Color::hex(0x5a0000 | n)
}
fn number(n: u32) -> El<App> {
    button("Do").on_press(act(n)).background(color_of(n), 0.0)
}
/// Where only text can be told apart, by how wide it is. Few of these are there at once.
fn label_of(n: u32) -> String {
    "i".repeat(4 + if n < ALERT { n % 12 } else { 12 + n % 12 } as usize)
}
fn list(app: &App) -> El<App> {
    let line = |app: &App, i: usize| {
        let n = app.rows[i];
        let line = row((text("Row"), spacer(), number(BUTTON + n))).height(34.0 + (n * 7 % 20) as f32);
        line.background(color_of(n), 0.0)
    };
    lazy_list(app.rows.len(), line)
        .row_key(|app: &App, i| app.rows[i])
        .selection_by_key(|app: &App, i| app.rows[i], bind!(app.chosen))
        .section_title(|app, i| format!("Section {}", app.rows[i] / 6))
        .swipe_actions(|app: &App, i| [swipe_action(icons::TRASH, "Delete").on_press(act(SWIPE + app.rows[i]))])
        .on_reorder(|app: &mut App, r, _| {
            let n = app.rows.remove(r.from);
            app.rows.insert(r.to, n);
        })
        .el()
}
fn grid(app: &App) -> El<App> {
    let cell = |app: &App, i: usize| {
        let n = app.rows[i];
        column((spacer(), number(CELL_BUTTON + n))).height(70.0).background(color_of(CELL + n), 0.0)
    };
    lazy_grid(90.0, 10.0, app.rows.len(), cell)
        .row_key(|app: &App, i| app.rows[i])
        .selection_by_key(|app: &App, i| CELL + app.rows[i], bind!(app.chosen))
        .el()
}
fn few(n: u32) -> El<App> {
    column((number(PAGE + n), number(PAGE + n + 1), number(PAGE + n + 2))).el()
}
fn view(app: &App, _: &ViewCx) -> El<App> {
    let more = button("More").on_press(|app: &mut App, _| app.popover = true);
    let more = more.popover(app.popover, |app: &mut App, _| app.popover = false, || popover(few(210)));
    let first = fixed_page(toolbar("Rows").trailing(more), list(app));
    let pages = navigation_stack(bind!(app.path), first, move |n| {
        let bar = toolbar(format!("Page {n}")).trailing(number(PAGE + 10 * n + 9));
        fixed_page(bar, few(10 * n).padding(30.0 + 25.0 * *n as f32))
    });
    let tabs = [tab(0, icons::HOUSE, "Home"), tab(1, icons::HEART, "Saved"), tab(2, icons::USER, "Me")];
    let inside = match app.tab {
        0 => pages.el(),
        1 => grid(app),
        _ => few(120).padding(180.0),
    };
    let all = split_view(few(200).padding(12.0), tab_view(tabs, bind!(app.tab), inside)).shown(bind!(app.sidebar));
    let asks = app.asks;
    let all = all.el().alert(
        asks.is_some(),
        |app: &mut App, _| app.asks = None,
        move || {
            let n = ALERT + asks.unwrap_or_default();
            let one = dialog("Sure?").action(label_of(n), act(n));
            if n.is_multiple_of(2) { one.action(label_of(n + 6), act(n + 6)) } else { one }
        },
    );
    layers((all, toasts(&app.toasts, |app| &mut app.toasts))).el()
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
}

/// Recognises things by how they are drawn alone.
#[derive(Default)]
struct Known {
    colors: HashMap<[u32; 3], u32>,
    texts: HashMap<u64, u32>,
}
impl Known {
    fn new() -> Self {
        let mut known = Known::default();
        let bits = |c: Color| [c.r.to_bits(), c.g.to_bits(), c.b.to_bits()];
        known.colors.extend((0..CELL_BUTTON + 100).map(|n| (bits(color_of(n)), n)));
        for n in (TOAST..TOAST + 12).chain(ALERT..ALERT + 12) {
            let mut app = App::default();
            app.toasts.push(toast("Gone").action(label_of(n), act(n)).persistent());
            let alone = move |app: &App, _: &ViewCx| {
                let ask = move || dialog("Sure?").action(label_of(n), act(n));
                match n {
                    ..ALERT => toasts(&app.toasts, |app| &mut app.toasts).el(),
                    _ => text("").alert(true, |_: &mut App, _| {}, ask),
                }
            };
            let mut h = Harness::with_size(app, 400.0, 300.0, alone);
            h.settle();
            let label = h.get(&label_of(n)).rect;
            let texts = h.drawn().into_iter().filter(|d| d.kind == "text" && label.contains(d.rect.center()));
            for d in texts {
                assert_eq!(known.texts.insert(d.id, n), None, "{n} looks like another");
            }
        }
        known
    }
    fn of(&self, d: &Drawn) -> Option<u32> {
        match d.kind {
            "fill" => self.colors.get(&[d.color.r.to_bits(), d.color.g.to_bits(), d.color.b.to_bits()]).copied(),
            "text" => self.texts.get(&d.id).copied(),
            _ => None,
        }
    }
    /// What can be seen at `p`, with a little around it where buttons still take a press.
    /// What lies beneath something that hides it cannot.
    fn at(&self, p: Point, all: &[Drawn]) -> HashSet<u32> {
        let near = |d: &Drawn| {
            let n = self.of(d).filter(|_| d.alpha > 0.02)?;
            let r = d.clip.map_or(d.rect, |c| d.rect.intersect(&c));
            let (x, y) = match n {
                ..BUTTON => (10_000.0, 1.0),
                CELL..CELL_BUTTON => (1.0, 1.0),
                TOAST..PAGE => (300.0, 16.0),
                _ => (8.0, 8.0),
            };
            (!r.is_empty() && r.expand_xy(x, y).contains(p)).then_some(n)
        };
        let hides = |d: &Drawn| {
            let r = d.clip.map_or(d.rect, |c| d.rect.intersect(&c));
            let is_page = d.kind == "fill" && r.w.min(r.h) > 250.0;
            d.alpha > 0.95 && (is_page || self.of(d).is_some()) && r.contains(p)
        };
        let top = all.iter().rposition(hides).unwrap_or(0);
        all[top..].iter().filter_map(near).collect()
    }
}

/// Whether it is right that `n` acts where these can be seen.
fn may_act(n: u32, seen: &HashSet<u32>) -> bool {
    match n {
        SWIPE..TOAST => seen.contains(&(n - SWIPE)),
        _ => seen.contains(&n),
    }
}

/// What a finished job or a timer may do at any time.
fn change(app: &mut App, r: &mut Rng) -> String {
    let i = r.below(app.rows.len());
    match r.below(13) {
        0 => {
            app.next += 1;
            app.rows.insert(i.min(4), app.next);
            format!("insert {} at {}", app.next, i.min(4))
        }
        1 | 2 if app.rows.len() > 9 => format!("remove {}", app.rows.remove(i.min(9))),
        3 => {
            let n = app.rows.remove(i);
            app.rows.insert(0, n);
            format!("move {n} to the start")
        }
        4 => {
            app.rows.sort_by_key(|n| n % 7);
            "sort".into()
        }
        5 | 6 => {
            app.next += 1;
            let n = TOAST + app.next % 12;
            app.toasts.push(toast("Gone").action(label_of(n), act(n)).seconds(1.0 + (n % 3) as f64));
            format!("toast {n}")
        }
        7 => {
            app.sidebar ^= true;
            format!("sidebar {}", app.sidebar)
        }
        8 => {
            app.tab = i % 3;
            format!("tab {}", app.tab)
        }
        9 => {
            if app.path.pop().is_none() {
                app.path.push(i as u32 % 4);
            }
            format!("path {:?}", app.path)
        }
        10 => {
            app.popover ^= true;
            format!("popover {}", app.popover)
        }
        _ => {
            app.asks = if app.asks.is_some() && i.is_multiple_of(3) { None } else { Some(i as u32 % 6) };
            format!("ask {:?}", app.asks)
        }
    }
}

#[test]
fn a_press_acts_on_what_is_drawn_there() {
    const LAST: u32 = 88;
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(or);
    let known = Known::new();
    let (mut acted, mut wrong) = (0, Vec::new());
    let from = env("MONKEY_FROM", 0);
    for seed in from..from + env("MONKEY", 12) {
        let mut r = Rng((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let app = App { rows: (0..40).collect(), next: 40, ..App::default() };
        let (w, height) = [(900.0, 600.0), (420.0, 640.0)][r.below(2)];
        let mut h = Harness::with_size(app, w, height, view);
        let mut done = Vec::new();
        for _ in 0..60 {
            let mut p = pt(r.below(w as usize) as f32, r.below(height as usize) as f32);
            match r.below(6) {
                0 => {
                    let to = pt(p.x, r.below(height as usize) as f32);
                    h.swipe(p, to, 0.08);
                    done.push(format!("swipe {p:?} to {to:?}"));
                }
                1 => {
                    p.x = w - 40.0;
                    h.swipe(p, p - pt(110.0, 0.0), 0.2);
                    done.push(format!("swipe {p:?} aside"));
                }
                _ if h.state.next < LAST => done.push(h.update(|app| change(app, &mut r))),
                _ => {}
            }
            for _ in 0..1 + r.below(4) {
                for _ in 0..r.below(8) {
                    h.step(1.0 / 120.0);
                }
                // Mostly at something that acts.
                let there: Vec<_> = h.drawn().into_iter().filter(|d| d.alpha > 0.02 && known.of(d).is_some()).collect();
                let mut p = pt(r.below(w as usize) as f32, r.below(height as usize) as f32);
                if !there.is_empty() && r.below(5) > 0 {
                    let one = there[r.below(there.len())].rect;
                    p = one.origin() + pt(one.w * r.below(100) as f32 / 100.0, one.h * r.below(100) as f32 / 100.0);
                }
                // Some of it may be outside of the window, where nobody can press.
                p = pt(p.x.clamp(0.0, w - 1.0), p.y.clamp(0.0, height - 1.0));
                h.move_to(p);
                let seen = known.at(p, &h.drawn());
                let (before, chosen) = (h.state.acted.len(), h.state.chosen.clone());
                done.push(format!("press {p:?}"));
                h.input(Input::PointerButton { button: PointerButton::Primary, pressed: true });
                if r.below(4) == 0 && h.state.next < LAST {
                    done.push(format!("while pressed: {}", h.update(|app| change(app, &mut r))));
                    h.run(r.below(30) as f64 / 60.0);
                }
                h.input(Input::PointerButton { button: PointerButton::Primary, pressed: false });
                let new: Vec<_> = h.state.acted[before..].iter().chain(h.state.chosen.difference(&chosen)).collect();
                acted += new.len();
                for n in new.into_iter().filter(|n| !may_act(**n, &seen)) {
                    let last = &done[done.len().saturating_sub(6)..];
                    wrong.push(format!("seed {seed}: {n} acted, where {seen:?} are seen, after {last:?}"));
                }
            }
        }
    }
    println!("{acted} things acted");
    assert!(wrong.is_empty(), "{} of {acted}:\n{}", wrong.len(), wrong[..wrong.len().min(14)].join("\n"));
    assert!(acted > 100, "only {acted} things acted");
}
