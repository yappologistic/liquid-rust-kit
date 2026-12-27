//! Panels fly out of what opened them. What is clicked meanwhile is what can be seen there.

use liquid_rust::*;

#[derive(Default)]
struct App {
    open: bool,
    log: Vec<String>,
}
fn note(what: &'static str) -> impl Fn(&mut App, &mut Cx) + Clone {
    move |app: &mut App, _: &mut Cx| app.log.push(what.into())
}
fn close(app: &mut App, _: &mut Cx) {
    app.open = false;
}
fn opener(name: &str) -> Button<App> {
    button(name).on_press(|app: &mut App, _| app.open = true)
}

const NAMES: [&str; 3] = ["Alpha", "Beta", "Gamma"];

fn choices() -> Menu<App> {
    menu(NAMES.map(|n| menu_item(n).on_select(note(n))))
}
fn buttons() -> El<App> {
    column(NAMES.map(|n| button(n).on_press(note(n)))).gap(8.0).padding(16.0).el()
}
/// In every kind of panel there are the same three controls.
fn panel(kind: &str, app: &App) -> El<App> {
    let there = opener("Open");
    match kind {
        "menu" => menu_button("Open", choices()).el(),
        "submenu" => menu_button("Open", menu([menu_item("More").submenu(choices())])).el(),
        "popover" => there.popover(app.open, close, || popover(buttons())).el(),
        "alert" => {
            there.alert(app.open, close, || NAMES.iter().fold(dialog("Which?"), |d, n| d.action(*n, note(n)))).el()
        }
        "action sheet" => there
            .action_sheet(app.open, close, || NAMES.iter().fold(dialog("Which?"), |d, n| d.action(*n, note(n))))
            .el(),
        "sheet" => there.sheet(app.open, close, || sheet(buttons()).title("Choose")).el(),
        "menu, then alert" => {
            menu_button("Open", menu([menu_item("Ask").on_select(|app: &mut App, _| app.open = true)]))
                .alert(app.open, close, || NAMES.iter().fold(dialog("Which?"), |d, n| d.action(*n, note(n))))
                .el()
        }
        _ => unreachable!(),
    }
}
/// The button is in a corner, with controls beneath wherever a panel could go.
fn window(kind: &'static str, (w, h): (f32, f32), direction: LayoutDirection) -> Harness<App> {
    let mut h = Harness::with_size(App::default(), w, h, move |app: &App, cx| {
        let row = || (0..12).map(|_| button("Beneath").on_press(note("Beneath")).el()).collect::<Vec<_>>();
        let page = column((0..20).map(|_| row_of(row())).collect::<Vec<_>>());
        let bar = row_of(vec![spacer().el(), panel(kind, app)]).width(cx.size.w);
        column((bar, page)).el()
    });
    h.settings(Settings { direction: Some(direction), ..Default::default() });
    h.settle();
    h
}
fn row_of(all: Vec<El<App>>) -> El<App> {
    row(all).gap(4.0).el()
}
/// A click that nothing waits for.
fn tap<S>(h: &mut Harness<S>, p: Point) {
    h.move_to(p);
    h.press();
    h.release();
}
fn begin(h: &mut Harness<App>, kind: &str) {
    let p = h.get("Open").rect.center();
    h.move_to(p);
    h.press();
    h.release();
    let next = match kind {
        "menu, then alert" => "Ask",
        "submenu" => "More",
        _ => return,
    };
    h.settle();
    let p = h.get(next).rect.center();
    h.move_to(p);
    h.press();
    h.release();
}
const KINDS: [&str; 7] = ["menu", "submenu", "popover", "alert", "action sheet", "sheet", "menu, then alert"];
const SIZES: [(f32, f32); 2] = [(900.0, 700.0), (360.0, 640.0)];

/// The ids that the words of the three controls have in every frame.
fn words(h: &mut Harness<App>, kind: &str) -> [u64; 3] {
    begin(h, kind);
    h.settle();
    let ids = NAMES.map(|n| {
        let r = h.get(n).rect;
        let drawn = h.drawn();
        drawn.iter().rev().find(|d| d.kind.contains("text") && r.contains(d.rect.center())).expect(n).id
    });
    again(h);
    ids
}
/// Closes everything and forgets what was done.
fn again(h: &mut Harness<App>) {
    while h.exists("Beta") {
        h.key(NamedKey::Escape);
        h.settle();
    }
    // The menu that a submenu belongs to.
    h.key(NamedKey::Escape);
    h.update(|app| *app = App::default());
    h.settle();
    assert!(!h.exists("Beta"));
}
/// Where the words with this id are drawn and how well they can be read.
fn seen(h: &Harness<App>, id: u64) -> Option<(Point, f32)> {
    h.drawn().into_iter().rev().find(|d| d.id == id).map(|d| (d.rect.center(), d.alpha))
}
/// Whether to look at every moment in both windows, which takes minutes: `FLIGHT=all`.
fn all() -> bool {
    std::env::var_os("FLIGHT").is_some()
}
/// Opens every kind of panel again and again, and stops at several moments on the way.
fn on_the_way(mut check: impl FnMut(&mut Harness<App>, [u64; 3], &str)) {
    let windows = [(SIZES[0], LayoutDirection::RightToLeft), (SIZES[1], LayoutDirection::LeftToRight)];
    let frames: &[u32] = if all() { &[0, 3, 6, 8, 10, 12, 14, 16, 18, 21, 25, 32] } else { &[6, 10, 16, 25] };
    for (n, (kind, (size, direction))) in KINDS.iter().flat_map(|k| windows.map(|w| (*k, w))).enumerate() {
        // Every kind in one of the windows.
        if !all() && n / 2 % 2 != n % 2 {
            continue;
        }
        let mut h = window(kind, size, direction);
        let ids = words(&mut h, kind);
        for &frame in frames {
            begin(&mut h, kind);
            h.run(frame as f64 / 60.0);
            check(&mut h, ids, &format!("{kind} {size:?} {direction:?} frame {frame}"));
            again(&mut h);
        }
    }
}

#[test]
fn a_click_on_the_way_means_what_can_be_seen_there() {
    let mut acted = 0;
    for (i, name) in NAMES.iter().enumerate() {
        on_the_way(|h, ids, at| {
            let Some((p, alpha)) = seen(h, ids[i]) else { return };
            tap(h, p);
            h.settle();
            if h.state.log.is_empty() {
                assert!(alpha < 0.55, "{at}: {name} was lost at {alpha}");
                assert!(h.exists(name), "{at}: it was closed");
            } else {
                assert_eq!(h.state.log, [*name], "{at}");
                acted += 1;
            }
        });
    }
    assert!(acted > if all() { 200 } else { 40 }, "only {acted} clicks did something");
}

#[test]
fn a_press_stays_with_what_it_began_on() {
    // The pointer rests while the control moves on beneath it, or goes along with the control.
    for follows in [false, true] {
        on_the_way(|h, ids, at| {
            let Some((p, _)) = seen(h, ids[1]).filter(|s| s.1 > 0.6) else { return };
            h.move_to(p);
            h.press();
            h.run(0.12);
            if follows {
                h.move_to(seen(h, ids[1]).unwrap().0);
            }
            h.release();
            h.settle();
            assert_eq!(h.state.log, ["Beta"], "{at}, follows: {follows}");
        });
    }
}

#[test]
fn fingers_press_what_can_be_seen_as_well() {
    on_the_way(|h, ids, at| {
        let Some((pos, _)) = seen(h, ids[1]).filter(|s| s.1 > 0.6) else { return };
        for phase in [TouchPhase::Down, TouchPhase::Up] {
            h.input(Input::Touch { id: 1, phase, pos });
            h.run(0.05);
        }
        h.settle();
        assert_eq!(h.state.log, ["Beta"], "{at}");
    });
}

#[test]
fn what_is_beneath_is_out_of_reach_until_a_panel_has_gone() {
    let mut reached = 0;
    on_the_way(|h, ids, at| {
        h.settle();
        h.key(NamedKey::Escape);
        for _ in 0..40 {
            let shown = seen(h, ids[1]).filter(|s| s.1 > 0.55);
            let Some((p, _)) = shown else { break };
            tap(h, p);
            assert!(h.state.log.is_empty(), "{at}: {:?} while it could still be seen", h.state.log);
            h.run(1.0 / 60.0);
        }
        // Everything else can be pressed at once.
        let p = h.nodes().into_iter().rev().find(|n| n.label == "Beneath").unwrap().rect.center();
        tap(h, p);
        reached += (h.state.log == ["Beneath"]) as usize;
    });
    assert!(reached > if all() { 100 } else { 15 }, "{reached}");
}

#[test]
fn screen_readers_are_told_where_things_are_drawn() {
    on_the_way(|h, ids, at| {
        for (name, id) in NAMES.iter().zip(ids) {
            let Some((p, _)) = seen(h, id).filter(|s| s.1 > 0.6) else { continue };
            let r = h.get(name).rect;
            assert!(r.contains(p) && r.center().y - p.y < 3.0, "{at}: {name} is at {r:?}, not {p:?}");
        }
    });
}

#[test]
fn pages_and_their_bars_can_be_used_while_they_move() {
    #[derive(Default)]
    struct Guide {
        path: Vec<usize>,
        log: Vec<&'static str>,
    }
    const PAGES: [[&str; 2]; 2] = [["Sort", "Night train"], ["Share", "Old town walk"]];
    fn page(n: usize) -> PageView<Guide> {
        let [tool, line] = PAGES[n];
        let mark = move |app: &mut Guide, _: &mut Cx, what| app.log.push(what);
        let bar = toolbar(["Places", "Route"][n]).trailing(button(tool).on_press(move |app, cx| mark(app, cx, tool)));
        let next = button("Go").on_press(|app: &mut Guide, _| app.path.push(1));
        scroll_page(bar, column((next, button(line).on_press(move |app, cx| mark(app, cx, line)))))
    }
    let open = || {
        let mut h = Harness::with_size(Guide::default(), 420.0, 600.0, |app: &Guide, _| {
            navigation_stack(bind!(app.path), page(0), |n| page(*n)).el()
        });
        h.settle();
        h
    };
    let press = |h: &mut Harness<Guide>, p: Point| {
        h.move_to(p);
        h.press();
        h.release();
    };
    let mut h = open();
    h.click_label("Go");
    let ids = PAGES[1].map(|n| {
        let r = h.get(n).rect;
        let all = h.drawn();
        all.iter().rev().find(|d| d.kind.contains("text") && r.contains(d.rect.center())).expect(n).id
    });
    let mut acted = 0;
    for (name, id) in PAGES[1].iter().zip(ids) {
        for frame in 1..40 {
            let mut h = open();
            let go = h.get("Go").rect.center();
            press(&mut h, go);
            h.run(frame as f64 / 60.0);
            let Some(d) = h.drawn().into_iter().rev().find(|d| d.id == id && d.alpha > 0.55) else { continue };
            // Not beyond the edge of the window.
            if d.rect.center().x > 415.0 {
                continue;
            }
            press(&mut h, d.rect.center());
            h.settle();
            assert_eq!(h.state.log, [*name], "frame {frame}, seen at {:?}", d.rect);
            acted += 1;
        }
    }
    assert!(acted > 40, "{acted}");
}

#[test]
fn a_press_is_not_for_a_toolbar_that_cannot_be_seen_yet() {
    #[derive(Default)]
    struct Guide {
        path: Vec<usize>,
        log: Vec<usize>,
    }
    let page = |n: usize| {
        let tool = button("Mark").on_press(move |app: &mut Guide, _| app.log.push(n));
        fixed_page(toolbar(format!("Page {n}")).trailing(tool), spacer())
    };
    // Both have a button at the same place, and pages come and go.
    for (from, to) in [(vec![], vec![1]), (vec![1], vec![])] {
        let there = to.len();
        let path = from.clone();
        let mut h = Harness::with_size(Guide { path, ..Guide::default() }, 420.0, 600.0, move |app: &Guide, _| {
            navigation_stack(bind!(app.path), page(0), move |n| page(*n)).el()
        });
        h.settle();
        h.move_to(h.get("Mark").rect.center());
        h.update(|app| app.path = to);
        h.step(1.0 / 120.0);
        h.press();
        h.release();
        assert!(h.state.log.is_empty(), "{:?} from {from:?}", h.state.log);
        h.settle();
        h.press();
        h.release();
        assert_eq!(h.state.log, [there]);
    }
}

#[derive(Default)]
struct Rooms {
    path: Vec<u32>,
    sidebar: bool,
    question: u32,
    log: Vec<String>,
}
fn tap_soon(h: &mut Harness<Rooms>, p: Point) {
    h.step(1.0 / 60.0);
    h.move_to(p);
    h.press();
    h.release();
}

#[test]
fn what_a_page_on_its_way_out_still_hides_is_not_pressed() {
    for reduce_motion in [false, true] {
        let mut h = Harness::with_size(Rooms { path: vec![1], ..Rooms::default() }, 420.0, 600.0, |app, _| {
            let row = |_: &Rooms, i: usize| {
                button(format!("Row {i}"))
                    .on_press(move |app: &mut Rooms, _| app.log.push(format!("Row {i}")))
                    .height(40.0)
            };
            let rows = fixed_page("Rows", lazy_list(100, row));
            navigation_stack(bind!(app.path), rows, |_| fixed_page("Room", text("Quiet"))).el()
        });
        h.settings(Settings { reduce_motion, ..Settings::default() });
        h.settle();
        h.update(|app| app.path.clear());
        let p = pt(210.0, 300.0);
        tap_soon(&mut h, p);
        assert!(h.state.log.is_empty(), "{:?}", h.state.log);
        h.settle();
        h.press();
        h.release();
        assert_eq!(h.state.log.len(), 1);
    }
}

#[test]
fn what_a_sidebar_on_its_way_out_still_hides_is_not_pressed() {
    let mut h = Harness::with_size(Rooms::default(), 420.0, 600.0, |app, _| {
        let press = button("Beneath").on_press(|app: &mut Rooms, _| app.log.push("Beneath".into()));
        split_view(text("Rooms"), press.width(400.0).height(580.0)).shown(bind!(app.sidebar)).el()
    });
    // It is closed at first where it would cover everything.
    for open in [false, true] {
        h.settle();
        h.update(|app| app.sidebar = open);
    }
    h.settle();
    h.update(|app| app.sidebar = false);
    tap_soon(&mut h, pt(60.0, 300.0));
    assert!(h.state.log.is_empty(), "{:?}", h.state.log);
    h.settle();
    h.press();
    h.release();
    assert_eq!(h.state.log, ["Beneath"]);
}

/// The next question may come from another thread while the button is held.
#[test]
fn a_press_does_not_answer_a_question_that_came_after_it() {
    let mut h = Harness::with_size(Rooms::default(), 420.0, 600.0, |app, _| {
        let n = app.question;
        text("").alert(
            true,
            |_: &mut Rooms, _| {},
            move || {
                let delete = move |app: &mut Rooms, _: &mut Cx| app.log.push(format!("deleted {n}"));
                dialog(format!("Delete room {n}?")).destructive_action("Delete", delete).cancel("Cancel")
            },
        )
    });
    h.settle();
    h.move_to(h.get("Delete").rect.center());
    h.press();
    h.update(|app| app.question = 1);
    h.release();
    assert!(h.state.log.is_empty(), "{:?}", h.state.log);
    h.press();
    h.release();
    assert_eq!(h.state.log, ["deleted 1"]);
}

#[test]
fn tests_wait_for_what_they_click_and_no_longer() {
    #[derive(Default)]
    struct Shop {
        asks: bool,
        paid: usize,
    }
    // The spinner never comes to rest.
    let mut h = Harness::with_size(Shop::default(), 600.0, 500.0, |s: &Shop, _| {
        let pay = button("Pay").on_press(|s: &mut Shop, _| (s.paid, s.asks) = (s.paid + 1, false));
        let ask = button("Buy").on_press(|s: &mut Shop, _| s.asks = true);
        column((spinner(), ask)).sheet(s.asks, |s: &mut Shop, _| s.asks = false, move || sheet(pay)).el()
    });
    let start = h.now();
    let p = h.get("Buy").rect.center();
    h.click(p);
    let click = h.now() - start;
    h.key(NamedKey::Escape);
    h.settle();
    let start = h.now();
    h.click_label("Buy");
    assert!((h.now() - start - click).abs() < 0.3, "nothing was in the way");
    // Right after it has been asked for, before anything can be seen.
    h.key(NamedKey::Escape);
    h.settle();
    h.update(|s| s.asks = true);
    let start = h.now();
    h.click_label("Pay");
    assert_eq!(h.state.paid, 1);
    assert!(h.now() - start < 4.0, "{}", h.now() - start);
}

#[test]
fn a_sheet_that_springs_back_can_be_pressed() {
    let mut h = window("sheet", SIZES[1], LayoutDirection::LeftToRight);
    let ids = words(&mut h, "sheet");
    for frame in (0..20).step_by(if all() { 1 } else { 5 }) {
        begin(&mut h, "sheet");
        h.settle();
        let grab = pt(180.0, h.nodes().iter().find(|n| n.role == accesskit::Role::Dialog).unwrap().rect.y + 9.0);
        h.move_to(grab);
        h.press();
        for y in 1..=8 {
            h.move_to(grab + pt(0.0, y as f32 * 8.0));
            h.run(0.05);
        }
        h.release();
        h.run(frame as f64 / 60.0);
        let (p, _) = seen(&h, ids[1]).unwrap();
        tap(&mut h, p);
        h.settle();
        assert_eq!(h.state.log, ["Beta"], "{frame} frames after letting go, at {p:?}");
        again(&mut h);
    }
}

#[derive(Default)]
struct Told {
    toasts: Toasts<Told>,
    undone: bool,
}
#[test]
fn a_toast_that_rises_can_be_pressed() {
    let mut pressed = 0;
    for frame in (0..30).step_by(if all() { 1 } else { 3 }) {
        let mut h = Harness::with_size(Told::default(), 500.0, 400.0, |s: &Told, _| {
            layers((spacer(), toasts(&s.toasts, |s: &mut Told| &mut s.toasts))).el()
        });
        h.settle();
        h.update(|s| s.toasts.push(toast("Deleted").action("Undo", |s: &mut Told, _| s.undone = true)));
        h.run(frame as f64 / 60.0);
        let Some(at) = h.find("Undo") else { continue };
        // The words in the button, wherever they are drawn.
        let near = |d: &&Drawn| (d.rect.center().x - at.rect.center().x).abs() < 3.0 && d.rect.w < 60.0;
        let all = h.drawn();
        let Some(d) = all.iter().rev().find(near).filter(|d| d.alpha > 0.55) else { continue };
        tap(&mut h, d.rect.center());
        assert!(h.state.undone, "frame {frame}, seen at {:?}, laid out at {:?}", d.rect, at.rect);
        pressed += 1;
    }
    assert!(pressed > 3, "{pressed}");
}
