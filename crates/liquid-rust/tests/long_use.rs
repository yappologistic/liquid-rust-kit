//! An app that stays open for days. What it needs at the end must be what it needed at the
//! start, however much has come and gone in between.
//!
//! `ROUNDS=2000 cargo test --release -p liquid-rust --test long_use -- --nocapture` goes on for
//! longer and says how it goes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use liquid_rust::*;

/// Counts the bytes in use.
struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);
// SAFETY: everything is passed on to the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;

#[derive(Default)]
struct App {
    /// Goes up all the time, so that nothing is ever the same as before.
    round: u64,
    documents: Vec<u64>,
    open: u64,
    note: String,
    picture: Option<Image>,
    asking: bool,
    day: Option<Date>,
    toasts: Toasts<App>,
    selected: Option<usize>,
}

fn view(app: &App, _: &ViewCx) -> El<App> {
    let round = app.round;
    let row = move |_: &App, i: usize| {
        let open = menu([menu_item(format!("Open {i}")).shortcut("cmd+o").on_select(|_: &mut App, _| {})]);
        row((text(format!("row {i} in round {round}")).flex(1.0), icon_button(icons::X, "Remove").tooltip("Remove")))
            .context_menu(open)
            .shortcut("cmd+j", |_: &mut App, _| {})
            .draggable(i)
    };
    let list = selection_area(lazy_list(3_000_000, row).selection(bind!(app.selected)));
    let points = (0..8).map(|i| (format!("{i}"), ((round * 7 + i * 3) % 11) as f32));
    let form = column((
        text_field(bind!(app.note)).label("Note"),
        text(format!("Round {round} of אבג and 日本語 number {}", round * 31)).title(),
        app.picture.clone().map(|p| image(p).size(120.0, 80.0)),
        progress_bar((round % 10) as f32 / 10.0),
        bar_chart(points).height(90.0),
        app.day.map(|day| date_picker(Binding::new(day, |app: &mut App, d, _| app.day = Some(d))).label("Day")),
        button("Ask").on_press(|app: &mut App, _| app.asking = true),
    ))
    .gap(10.0);
    let page = split_row(list, form);
    let tabs = app.documents.iter().map(|d| tab(*d, icons::FILE, format!("Document {d}")));
    let tabs = tab_view(tabs, bind!(app.open), page);
    layers((tabs, toasts(&app.toasts, |app: &mut App| &mut app.toasts))).alert(
        app.asking,
        |app: &mut App, _| app.asking = false,
        move || dialog(format!("Really, in round {round}?")).cancel("Cancel").action("Yes", |_, _| {}),
    )
}
fn split_row(list: impl View<App>, form: impl View<App>) -> El<App> {
    row((list.flex(1.0), form.width(330.0))).items(Align::Stretch).padding((0.0, 60.0)).el()
}

/// Uses everything, and leaves the app as it was apart from the number of the round.
fn round(h: &mut Harness<App>, n: u64) {
    h.update(|app| {
        app.round = n;
        app.documents = vec![0, n + 1, n + 2];
        app.open = n + 1;
        let shade = (n % 251) as u8;
        app.picture = Image::from_rgba(240, 160, [shade, 90, 160, 255].repeat(240 * 160));
    });
    let settings = |dark: bool, language: &str| Settings {
        appearance: Some(if dark { Appearance::Dark } else { Appearance::Light }),
        languages: ["en", "de", "ar", "ja"].map(String::from).into(),
        language: Some(language.into()),
        ..Settings::default()
    };
    h.settings(settings(n % 2 == 1, ["en", "de", "ar", "ja"][n as usize % 4]));
    h.run(0.1);
    h.draw_changes();
    h.settings(settings(false, "en"));
    h.settle();
    let list = pt(200.0, 300.0);
    for i in 0..12 {
        h.wheel(list, if i % 4 == 3 { 9000.0 } else { -4000.0 - n as f32 });
        h.run(0.05);
    }
    h.click(list);
    h.shortcut("cmd+a");
    h.shortcut("down");
    h.right_click(list);
    h.settle();
    h.key(NamedKey::Escape);
    h.drag(list, pt(260.0, 420.0));
    h.click_label("Note");
    h.type_text(&format!("typed in round {n}"));
    h.shortcut("cmd+a");
    h.key(NamedKey::Backspace);
    h.click_label("Ask");
    h.settle();
    h.draw_changes();
    h.key(NamedKey::Escape);
    h.update(|app| app.toasts.push(toast(format!("Round {n} is over"))));
    h.update(|app| app.open = 0);
    h.settle();
    h.draw_changes();
    h.update(|app| app.picture = None);
    h.resize(900.0 + (n % 5) as f32 * 30.0, 700.0);
    h.resize(1000.0, 700.0);
    // Everything that leaves by itself has gone, and caches have had time to notice.
    h.run(12.0);
    if n % 4 == 1 {
        // The computer sleeps for a week.
        h.step(7.0 * 86_400.0);
    }
}

fn resident() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find(|l| l.starts_with("VmRSS")).unwrap_or_default();
    line.split_whitespace().nth(1).and_then(|n| n.parse().ok()).unwrap_or(0) / 1024
}

#[test]
fn nothing_grows_while_an_app_is_used_for_long() {
    let rounds = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(16);
    let start = App { day: Date::new(2026, 3, 4), ..App::default() };
    let mut h = Harness::with_size(start, 1000.0, 700.0, view);
    let mut live = Vec::new();
    let every = rounds / 8;
    let mut before = Instant::now();
    for n in 0..rounds {
        round(&mut h, n);
        if (n + 1) % every == 0 {
            live.push(LIVE.load(Ordering::Relaxed) / 1024);
            let time = before.elapsed().as_secs_f64() / every as f64;
            before = Instant::now();
            println!(
                "round {:5}, {:7.0} s: {:6} KB in use, {:4} MB resident, {} nodes, {:.2} s per round",
                n + 1,
                h.now(),
                live[live.len() - 1],
                resident(),
                h.nodes().len(),
                time
            );
            assert!(!h.is_animating());
        }
    }
    // The first rounds fill the caches. Some go on filling up slowly, such as the one of glyphs
    // in all sizes, until there is no more room for pictures of them.
    let (early, late) = (live[2], live[live.len() - 1]);
    assert!(late - early < 600, "{live:?} KB in use");
}
