//! Navigation: stacks, tab bars, split views, sidebars and window parts.

#[path = "../examples/navigation.rs"]
#[allow(dead_code)]
mod example;

use accesskit::Role;
use example::{Guide, Page, Section};
use liquid_rust::*;

#[derive(Default)]
struct S {
    path: Vec<u32>,
    tab: usize,
    side: bool,
    info: bool,
    width: f32,
    pressed: Vec<String>,
}

fn harness(w: f32, h: f32, s: S, view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    let mut h = Harness::with_size(s, w, h, view);
    h.settle();
    h
}
fn lines(name: &str) -> El<S> {
    let line = |i| {
        let label = format!("{name} {i}");
        button(label.clone()).on_press(move |s: &mut S, _| s.pressed.push(label.clone()))
    };
    column((0..40).map(line).collect::<Vec<_>>()).el()
}
fn push(n: u32) -> Button<S> {
    button(format!("Open {n}")).on_press(move |s: &mut S, _| s.path.push(n))
}
fn stack(app: &S, _: &ViewCx) -> El<S> {
    let root = scroll_page("Home", column((push(1), lines("home"))));
    navigation_stack(bind!(app.path), root, |n| {
        let n = *n;
        let bar = toolbar(format!("Page {n}"));
        scroll_page(
            bar,
            column((push(n + 1), lines(&format!("p{n}")))).shortcut("cmd+k", move |s, _| {
                s.pressed.push(format!("k{n}"));
            }),
        )
    })
    .el()
}
fn y(h: &Harness<S>, label: &str) -> f32 {
    h.get(label).rect.y
}

// ---- navigation stack --------------------------------------------------------

#[test]
fn pushing_slides_in_and_covered_pages_keep_their_place() {
    let mut h = harness(400.0, 500.0, S::default(), stack);
    let at = y(&h, "home 9");
    h.wheel(pt(200.0, 300.0), -40.0);
    assert_eq!(y(&h, "home 9"), at - 40.0);

    let p = h.get("Open 1").rect.center();
    h.move_to(p);
    h.press();
    h.release();
    h.run(0.1);
    let x = h.get("p1 3").rect.x;
    assert!(x > 60.0 && x < 400.0, "the new page is on its way: {x}");
    assert!(!h.exists("home 9"), "the covered page cannot be reached any more");
    h.settle();
    assert_eq!(h.get("p1 3").rect.x, 20.0);
    assert_eq!(h.get("Back").node.description().unwrap(), "Home");

    h.click_label("Open 2");
    assert_eq!(h.state.path, [1, 2]);
    assert_eq!(h.get("Back").node.description().unwrap(), "Page 1");
    h.click_label("Back");
    h.click_label("Back");
    assert!(h.state.path.is_empty());
    assert_eq!(y(&h, "home 9"), at - 40.0, "it is scrolled as before");
    assert!(!h.exists("Back"));
}

#[test]
fn going_back_works_with_keys_and_mouse_buttons_but_stops_at_the_root() {
    let mut h = harness(400.0, 500.0, S { path: vec![1, 2, 3], ..S::default() }, stack);
    h.shortcut("alt+left");
    assert_eq!(h.state.path, [1, 2]);
    h.shortcut("cmd+[");
    assert_eq!(h.state.path, [1]);
    h.move_to(pt(200.0, 300.0));
    for _ in 0..3 {
        h.input(Input::PointerButton { button: PointerButton::Back, pressed: true });
        h.input(Input::PointerButton { button: PointerButton::Back, pressed: false });
        h.shortcut("alt+left");
    }
    assert!(h.state.path.is_empty());
    h.settle();
    assert!(h.exists("home 1"));
}

#[test]
fn a_swipe_from_the_edge_follows_the_finger() {
    let mut h = harness(400.0, 500.0, S { path: vec![1], ..S::default() }, stack);
    let touch = |h: &mut Harness<S>, phase, x: f32| {
        h.input(Input::Touch { id: 1, phase, pos: pt(x, 250.0) });
        h.run(0.03);
    };
    // Half way and let go: it returns.
    touch(&mut h, TouchPhase::Down, 5.0);
    for x in [15.0, 60.0, 100.0, 105.0] {
        touch(&mut h, TouchPhase::Move, x);
    }
    assert_eq!(h.get("p1 1").rect.x, 120.0, "the page moved with the finger");
    h.run(0.3);
    touch(&mut h, TouchPhase::Up, 105.0);
    h.settle();
    assert_eq!((h.get("p1 1").rect.x, h.state.path.len()), (20.0, 1));

    // A flick completes it.
    h.swipe(pt(5.0, 250.0), pt(150.0, 255.0), 0.1);
    assert!(h.state.path.is_empty());
    h.settle();
    assert!(h.exists("home 1"));

    // Neither a mouse at the edge nor a swipe further inside does anything.
    h.state.path = vec![1];
    h.resize(400.0, 501.0);
    h.settle();
    h.drag(pt(5.0, 250.0), pt(300.0, 250.0));
    h.swipe(pt(100.0, 250.0), pt(350.0, 255.0), 0.1);
    h.settle();
    assert_eq!(h.state.path, [1]);
    // The page still scrolls under a finger that starts at the edge.
    let before = y(&h, "p1 5");
    h.swipe(pt(5.0, 400.0), pt(8.0, 300.0), 0.2);
    h.settle();
    assert!(y(&h, "p1 5") < before - 80.0);
}

/// Two fingers on a trackpad that go sideways at 120 Hz, and lift.
fn two_fingers(h: &mut Harness<S>, way: f32, seconds: f32) {
    let n = (seconds * 120.0) as i32;
    let mut send = |phase, x: f32| {
        h.input(Input::Wheel { delta: pt(x, if x != 0.0 { 0.2 } else { 0.0 }), precise: true, phase });
        h.step(1.0 / 120.0);
    };
    send(WheelPhase::Began, 0.0);
    (0..n).for_each(|_| send(WheelPhase::Moved, way / n as f32));
    send(WheelPhase::Ended, 0.0);
}

#[test]
fn two_fingers_on_a_trackpad_go_back() {
    let mut h = harness(400.0, 500.0, S { path: vec![1, 2], ..S::default() }, stack);
    h.move_to(pt(250.0, 250.0));
    h.input(Input::Wheel { delta: Point::ZERO, precise: true, phase: WheelPhase::Began });
    for _ in 0..10 {
        h.input(Input::Wheel { delta: pt(10.0, 0.0), precise: true, phase: WheelPhase::Moved });
        h.step(1.0 / 120.0);
    }
    assert_eq!(h.get("p2 1").rect.x, 120.0, "the page moves with the fingers");
    h.run(0.3);
    h.input(Input::Wheel { delta: Point::ZERO, precise: true, phase: WheelPhase::Ended });
    h.settle();
    assert_eq!((h.get("p2 1").rect.x, h.state.path.len()), (20.0, 2), "too little");
    two_fingers(&mut h, -200.0, 0.2);
    h.settle();
    assert_eq!((h.get("p2 1").rect.x, h.state.path.len()), (20.0, 2), "the wrong way");
    // A flick goes back once, whatever macOS sends afterwards.
    two_fingers(&mut h, 80.0, 0.08);
    assert_eq!(h.state.path, [1]);
    h.input(Input::Wheel { delta: pt(9.0, 0.0), precise: true, phase: WheelPhase::Began });
    for i in 0..60 {
        h.step(1.0 / 120.0);
        h.input(Input::Wheel { delta: pt(9.0 * 0.95f32.powi(i), 0.0), precise: true, phase: WheelPhase::Moved });
    }
    h.input(Input::Wheel { delta: Point::ZERO, precise: true, phase: WheelPhase::Ended });
    h.settle();
    assert_eq!((h.state.path.clone(), h.get("p1 1").rect.x), (vec![1], 20.0));
}

#[test]
fn rows_and_wide_content_come_before_going_back() {
    let view = |s: &S, _: &ViewCx| {
        navigation_stack(bind!(s.path), scroll_page("Home", ()), |n| match n {
            1 => {
                let row = |_: &S, i: usize| text(format!("row {i}")).height(40.0);
                let action =
                    || swipe_action(icons::TRASH, "Delete").on_press(|s: &mut S, _| s.pressed.push("gone".into()));
                list_page("Rows", lazy_list(20, row).swipe_actions(move |_, _| vec![action()]))
            }
            _ => fixed_page("Wide", scroll(text("wide").width(2000.0).height(300.0)).horizontal().fill()),
        })
        .el()
    };
    let mut h = harness(400.0, 500.0, S { path: vec![1], ..S::default() }, view);
    h.move_to(h.get("row 3").rect.center());
    two_fingers(&mut h, -90.0, 0.3);
    h.settle();
    assert!(h.get("row 3").rect.x < -50.0, "the row shows its action");
    two_fingers(&mut h, 90.0, 0.1);
    h.settle();
    assert_eq!((h.get("row 3").rect.x, h.state.path.len()), (0.0, 1), "and hides it");
    two_fingers(&mut h, 90.0, 0.1);
    h.settle();
    assert!(h.state.path.is_empty(), "closed rows have nothing on that side");

    let mut h = harness(400.0, 500.0, S { path: vec![2], ..S::default() }, view);
    h.move_to(pt(200.0, 250.0));
    two_fingers(&mut h, -300.0, 0.3);
    h.settle();
    assert!(h.get("wide").rect.x < -250.0);
    two_fingers(&mut h, 200.0, 0.1);
    h.settle();
    assert_eq!(h.state.path, [2], "the content goes back to its start first");
    two_fingers(&mut h, 900.0, 0.3);
    h.settle();
    two_fingers(&mut h, 200.0, 0.1);
    assert!(h.state.path.is_empty());
}

#[test]
fn navigation_can_be_interrupted_at_any_time() {
    let mut h = harness(400.0, 500.0, S::default(), stack);
    for i in 0..30u32 {
        match i % 5 {
            0 | 1 => h.state.path.push(i),
            2 => drop(h.state.path.pop()),
            3 => h.state.path = vec![i, i + 1],
            _ => h.state.path.clear(),
        }
        h.resize(400.0, 500.0 + (i % 2) as f32);
        h.run(0.04);
    }
    h.settle();
    // Reversing half way goes on from there instead of starting over.
    h.state.path = vec![7];
    h.resize(401.0, 500.0);
    h.run(0.12);
    let x = h.get("p7 1").rect.x;
    h.state.path.clear();
    h.resize(400.0, 500.0);
    h.state.path = vec![7];
    h.resize(401.0, 500.0);
    assert!((h.get("p7 1").rect.x - x).abs() < 40.0);
    h.settle();
    assert_eq!(h.get("p7 1").rect.x, 20.0);
}

#[test]
fn deleting_the_data_of_an_open_page_is_safe() {
    // The view of a popped page is not built again, so it cannot trip over missing data.
    let view = |items: &Vec<String>, _: &ViewCx| {
        let path: Vec<usize> = if items.len() > 1 { vec![1] } else { vec![] };
        navigation_stack(path, scroll_page("List", ()), |i| {
            let page =
                column((items[*i].clone(), button("Delete").on_press(|items: &mut Vec<String>, _| drop(items.pop()))));
            scroll_page(items[*i].as_str(), page)
        })
        .el()
    };
    let mut h = Harness::new(vec!["a".to_owned(), "b".to_owned()], view);
    h.settle();
    h.click_label("Delete");
    assert_eq!(h.state.len(), 1);
    assert!(h.exists("List") && !h.exists("Delete"));
}

#[test]
fn covered_pages_get_no_input() {
    let mut h = harness(400.0, 500.0, S { path: vec![1, 2], ..S::default() }, stack);
    h.shortcut("cmd+k");
    assert_eq!(h.state.pressed, ["k2"], "only the visible page reacts to its shortcut");
}

#[test]
fn keyboard_focus_moves_into_pages_and_back() {
    let mut h = harness(400.0, 500.0, S::default(), stack);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Open 1");
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Open 2");
    h.shortcut("alt+left");
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Open 1");
}

#[test]
fn reduced_motion_skips_the_slide() {
    let mut h = harness(400.0, 500.0, S::default(), stack);
    h.settings(Settings { reduce_motion: true, ..Settings::default() });
    h.click_label("Open 1");
    assert_eq!(h.get("p1 1").rect.x, 20.0);
    h.state.path.push(2);
    h.resize(400.0, 501.0);
    assert_eq!(h.get("p2 1").rect.x, 20.0);
}

#[test]
fn bars_and_sidebars_are_read_before_the_content_they_float_above() {
    let mut h = harness(1100.0, 500.0, S { side: true, info: true, width: 240.0, ..S::default() }, |app, _| {
        let page = scroll_page(toolbar("T").leading(button("In bar")), button("In page"));
        split_view(button("In sidebar"), tab_view([tab(0, icons::HOUSE, "Tab")], bind!(app.tab), page))
            .shown(bind!(app.side))
            .width(bind!(app.width))
            .inspector(button("In inspector"), bind!(app.info))
            .el()
    });
    let order = ["In sidebar", "Resize sidebar", "Tab", "In bar", "In page", "In inspector"];
    for label in order {
        h.key(NamedKey::Tab);
        assert_eq!(h.focused().unwrap().label, label);
    }
    let read: Vec<String> = h.nodes().into_iter().map(|n| n.label).filter(|l| order.contains(&l.as_str())).collect();
    assert_eq!(read, order);
}

// ---- toolbar -----------------------------------------------------------------

#[test]
fn the_page_scrolls_beneath_its_bar_and_the_wheel_works_there() {
    let mut h = harness(400.0, 500.0, S::default(), stack);
    let heading = |h: &Harness<S>| h.nodes().into_iter().find(|n| n.role == Role::Heading).unwrap().rect;
    let title = heading(&h);
    assert!(title.y > 40.0, "the large title starts below the bar: {title:?}");
    let at = y(&h, "home 9");
    h.wheel(pt(200.0, 20.0), -100.0);
    assert_eq!(y(&h, "home 9"), at - 100.0);
    assert_eq!(heading(&h).y, title.y - 100.0, "the large title leaves with the content");
    assert_eq!(h.get("Home").role, Role::Toolbar, "the bar still tells where one is");
}

#[test]
fn disabled_bars_ignore_everything() {
    let mut h = harness(600.0, 400.0, S { tab: 1, side: true, width: 240.0, ..S::default() }, |app, _| {
        let rows = || [sidebar_section("", [sidebar_item(0, "Row 0"), sidebar_item(1, "Row 1")])];
        let tabs = [tab(0, icons::HOUSE, "One"), tab(1, icons::HEART, "Two")];
        column((sidebar(rows(), bind!(app.tab)).height(150.0), tab_bar(tabs, bind!(app.tab)))).disabled(true).el()
    });
    h.click_label("Row 0");
    h.click_label("One");
    let (one, two) = (h.get("One").rect.center(), h.get("Two").rect.center());
    h.drag(two, one);
    h.key(NamedKey::Tab);
    assert_eq!(h.state.tab, 1);
    assert!(h.focused().is_none());
}

#[test]
fn screen_readers_can_do_everything() {
    use accesskit::Action::*;
    let mut h = harness(900.0, 600.0, S { path: vec![1], width: 240.0, side: true, ..S::default() }, |app, _| {
        let rows = [sidebar_section("", [sidebar_item(0, "Row 0"), sidebar_item(1, "Row 1")])];
        let page = navigation_stack(bind!(app.path), scroll_page("Home", ()), |_| scroll_page("Page", ()));
        let tabs = [tab(0, icons::HOUSE, "One"), tab(2, icons::HEART, "Two")];
        split_view(sidebar(rows, bind!(app.tab)), tab_view(tabs, bind!(app.tab), page))
            .shown(bind!(app.side))
            .width(bind!(app.width))
            .el()
    });
    h.access("Row 1", Click, None);
    assert_eq!(h.state.tab, 1);
    h.access("Two", Click, None);
    assert_eq!(h.state.tab, 2);
    h.access("Resize sidebar", Increment, None);
    assert_eq!(h.state.width, 256.0);
    h.access("Back", Click, None);
    assert!(h.state.path.is_empty());
}

#[test]
fn toolbars_fit_any_width() {
    for w in [40.0, 120.0, 260.0, 400.0, 1600.0] {
        let h = harness(w, 300.0, S { path: vec![1], ..S::default() }, |app, _| {
            let group = toolbar_group((toolbar_button(icons::PLUS, "Add"), toolbar_button(icons::TRASH, "Delete")));
            let root = scroll_page("A title that is much longer than any bar would like it to be", ());
            navigation_stack(bind!(app.path), root, |_| {
                let bar = toolbar("Some page").trailing(group_or(&group)).trailing(button("Done").prominent());
                scroll_page(bar, lines("x"))
            })
            .el()
        });
        if w >= 260.0 {
            let (back, add, done) = (h.get("Back").rect, h.get("Add").rect, h.get("Done").rect);
            assert!(back.x >= 0.0 && back.right() <= add.x, "{w}: {back:?} {add:?}");
            assert!(add.right() <= done.x && done.right() <= w, "{w}: {done:?}");
            assert_eq!(back.h, done.h, "all controls have the same height");
            assert_eq!(back.center().y, add.center().y);
        }
    }
    /// Views are used up when shown, so this makes the group again.
    fn group_or(_: &El<S>) -> El<S> {
        toolbar_group((toolbar_button(icons::PLUS, "Add"), toolbar_button(icons::TRASH, "Delete")))
    }
}

// ---- tabs --------------------------------------------------------------------

fn tabs(app: &S, _: &ViewCx) -> El<S> {
    let t = [tab(0, icons::HOUSE, "One"), tab(1, icons::HEART, "Two").badge("3"), tab(2, icons::STAR, "Three")];
    let content = scroll_page(format!("Part {}", app.tab), lines(&format!("t{}", app.tab)));
    tab_view(t, bind!(app.tab), content)
        .action(icons::SEARCH, "Search", |s: &mut S, _| s.pressed.push("find".into()))
        .el()
}

#[test]
fn tabs_switch_and_remember_where_they_were() {
    let mut h = harness(390.0, 600.0, S::default(), tabs);
    let at = y(&h, "t0 5");
    h.wheel(pt(200.0, 200.0), -50.0);
    h.click_label("Two");
    assert_eq!(h.state.tab, 1);
    assert_eq!(h.get("Two").node.is_selected(), Some(true));
    assert!(h.exists("t1 1") && !h.exists("t0 5"));
    h.click_label("Three");
    h.click_label("One");
    assert_eq!(y(&h, "t0 5"), at - 50.0, "the first tab is still scrolled");
    h.click_label("Search");
    assert_eq!(h.state.pressed, ["find"]);
}

#[test]
fn tabs_that_come_and_go_neither_mix_up_their_pages_nor_leave_them_behind() {
    use std::rc::{Rc, Weak};
    thread_local!(static PAGES: std::cell::RefCell<Vec<Weak<()>>> = const { std::cell::RefCell::new(Vec::new()) });
    type Open = (Vec<u32>, u32);
    // Documents, of which each has a tab.
    let view = |app: &Open, _: &ViewCx| {
        let page = with_state(
            || {
                let page = Rc::new(());
                PAGES.with(|p| p.borrow_mut().push(Rc::downgrade(&page)));
                page
            },
            |_| text(""),
        );
        let name = |i: usize| text(format!("line {i}")).height(30.0);
        let page = scroll(column((page, column((0..60).map(name).collect::<Vec<_>>()))));
        tab_view(app.0.iter().map(|d| tab(*d, icons::FILE, format!("Document {d}"))), bind!(app.1), page).el()
    };
    let mut h = Harness::with_size((vec![1, 2, 3], 1), 390.0, 600.0, view);
    let at = |h: &Harness<Open>| h.get("line 9").rect.y;
    let top = at(&h);
    for (document, dy) in [(1, -30.0), (2, -60.0), (3, -90.0)] {
        h.update(|app| app.1 = document);
        h.wheel(pt(200.0, 200.0), dy);
    }
    h.update(|app| *app = (vec![1, 3], 1));
    assert_eq!(at(&h), top - 30.0);
    h.update(|app| *app = (vec![3, 1], 3));
    assert_eq!(at(&h), top - 90.0, "it is still the page of the same document");
    for document in 4..50 {
        h.update(|app| *app = (vec![3, document], document));
        h.settle();
    }
    let alive = PAGES.with(|p| p.borrow().iter().filter(|p| p.strong_count() > 0).count());
    assert!(alive <= 2, "{alive} pages are still there for 2 tabs");
}

#[test]
fn the_tab_bar_moves_with_the_size_of_the_window() {
    let mut h = harness(390.0, 600.0, S::default(), tabs);
    assert!(y(&h, "One") > 500.0);
    h.resize(900.0, 600.0);
    h.settle();
    assert!(y(&h, "One") < 60.0);
    // Pages keep clear of it on both ends.
    assert!(y(&h, "t0 0") > h.get("One").rect.bottom());
    h.resize(390.0, 600.0);
    h.wheel(pt(200.0, 200.0), -9000.0);
    assert!(h.get("t0 39").rect.bottom() < y(&h, "One"));
}

#[test]
fn the_tab_bar_ignores_what_nobody_has_scrolled() {
    // Loading makes room for a spinner above the content.
    let mut h = harness(390.0, 600.0, S::default(), |app, _| {
        let page = scroll_page("News", lines("n")).on_refresh(app.side, |_: &mut S, _| {});
        tab_view([tab(0, icons::HOUSE, "One")], bind!(app.tab), page).folds_on_scroll().el()
    });
    let bar = |h: &Harness<S>| h.nodes().into_iter().find(|n| n.role == Role::TabList).unwrap().rect;
    let open = bar(&h);
    h.update(|s| s.side = true);
    h.settle();
    assert_eq!(bar(&h), open);
    // Messages arrive above what is being read, which itself may contain what scrolls.
    let mut h = harness(390.0, 600.0, S { tab: 50, ..S::default() }, |app, _| {
        let row = |s: &S, i: usize| {
            let n = s.tab - i;
            if n == 10 { scroll(text("sideways").width(900.0)).horizontal().el() } else { text(format!("m{n}")).el() }
        };
        let list = lazy_list(app.tab, row).row_height(40.0).row_key(|s: &S, i| s.tab - i);
        tab_view([tab(0, icons::HOUSE, "One")], Binding::new(0, |_: &mut S, _, _| {}), list).folds_on_scroll().el()
    });
    h.wheel(pt(200.0, 200.0), -300.0);
    h.settle();
    let folded = bar(&h);
    assert!(folded.w < open.w);
    h.update(|s| s.tab += 5);
    h.settle();
    assert_eq!(bar(&h), folded);
    while !h.exists("sideways") {
        h.wheel(pt(200.0, 200.0), -5.0);
        h.run(0.1);
        assert_eq!(bar(&h), folded);
    }
}
#[test]
fn the_tab_bar_folds_while_reading_on() {
    let view = |app: &S, _: &ViewCx| {
        let t = [tab(0, icons::HOUSE, "One"), tab(1, icons::HEART, "Two").badge("3"), tab(2, icons::STAR, "Three")];
        tab_view(t, bind!(app.tab), scroll_page(format!("Part {}", app.tab), lines(&format!("t{}", app.tab))))
            .action(icons::SEARCH, "Search", |s: &mut S, _| s.pressed.push("find".into()))
            .folds_on_scroll()
            .el()
    };
    let mut h = harness(390.0, 600.0, S::default(), view);
    let bar = |h: &Harness<S>| h.nodes().into_iter().find(|n| n.role == Role::TabList).unwrap().rect;
    let open = bar(&h);
    let scroll = |h: &mut Harness<S>, dy: f32| {
        h.wheel(pt(200.0, 200.0), dy);
        h.settle();
    };
    scroll(&mut h, -20.0);
    assert_eq!(bar(&h), open, "a small movement is no reason to fold");
    scroll(&mut h, -200.0);
    let folded = bar(&h);
    assert!(folded.w < 120.0 && folded.x < open.x && folded.bottom() == open.bottom(), "{folded:?}");
    h.screenshot("tabs-folded");
    // What the bar no longer covers belongs to the page again.
    let beside = pt(300.0, folded.center().y);
    h.wheel(beside, -10.0);
    // The other button still works, and a tap on the circle only opens the bar.
    h.click_label("Search");
    assert_eq!(h.state.pressed, ["find"]);
    h.click(pt(folded.x + 24.0, folded.center().y));
    h.settle();
    assert_eq!((bar(&h), h.state.tab), (open, 0));
    // Scrolling back opens it too, as do another tab and the keyboard.
    scroll(&mut h, -200.0);
    assert_eq!(bar(&h), folded);
    scroll(&mut h, 30.0);
    assert_eq!(bar(&h), open);
    scroll(&mut h, -200.0);
    h.access("Two", accesskit::Action::Click, None);
    h.settle();
    assert_eq!((bar(&h), h.state.tab), (open, 1));
    scroll(&mut h, -200.0);
    assert_eq!(bar(&h), folded);
    h.access("Two", accesskit::Action::Focus, None);
    h.key(NamedKey::ArrowRight);
    h.settle();
    assert_eq!((bar(&h), h.state.tab), (open, 2));
    // Wide windows have room for it.
    h.resize(900.0, 600.0);
    h.settle();
    let wide = bar(&h);
    scroll(&mut h, -300.0);
    assert_eq!(bar(&h), wide);
}

#[test]
fn the_selection_follows_a_finger_along_the_bar() {
    let mut h = harness(390.0, 600.0, S::default(), tabs);
    let (one, three) = (h.get("One").rect.center(), h.get("Three").rect.center());
    h.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: one });
    for i in 1..=10 {
        h.input(Input::Touch { id: 1, phase: TouchPhase::Move, pos: one.lerp(three, i as f32 / 10.0) });
        h.run(0.02);
    }
    assert_eq!(h.state.tab, 0, "nothing is chosen before the finger is lifted");
    h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: three });
    assert_eq!(h.state.tab, 2);
    // Moving far away before letting go cancels.
    h.drag(three, pt(one.x, 100.0));
    assert_eq!(h.state.tab, 2);
}

#[test]
fn tabs_are_one_stop_for_the_keyboard() {
    let mut h = harness(390.0, 600.0, S { tab: 1, ..S::default() }, |app, _| {
        let t = [tab(0, icons::HOUSE, "One"), tab(1, icons::HEART, "Two"), tab(2, icons::STAR, "Three")];
        column((tab_bar(t, bind!(app.tab)), button("After"))).el()
    });
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Two");
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowRight);
    assert_eq!((h.state.tab, h.focused().unwrap().label.as_str()), (0, "One"));
    h.key(NamedKey::End);
    assert_eq!((h.state.tab, h.focused().unwrap().label.as_str()), (2, "Three"));
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "After");
}

#[test]
fn odd_tab_bars_are_harmless() {
    let many: Vec<usize> = (0..12).collect();
    for (values, selected) in [(vec![], 0), (vec![5], 9), (many, 3)] {
        let mut h = harness(300.0, 200.0, S { tab: selected, ..S::default() }, move |app, _| {
            let t = values.iter().map(|i| tab(*i, icons::HOUSE, format!("A long tab name {i}")));
            tab_bar(t, bind!(app.tab)).position_in(Align::Center, Align::End)
        });
        h.key(NamedKey::Tab);
        h.key(NamedKey::ArrowLeft);
        h.click(pt(150.0, 170.0));
        for t in h.nodes().iter().filter(|n| n.role == Role::Tab) {
            assert!(t.rect.x >= 0.0 && t.rect.right() <= 300.0, "{:?}", t.rect);
        }
    }
}

// ---- split view --------------------------------------------------------------

fn split(app: &S, _: &ViewCx) -> El<S> {
    split_view(button("In sidebar"), lines("main").fill())
        .shown(bind!(app.side))
        .width(bind!(app.width))
        .limits(180.0, 320.0)
        .inspector(button("In inspector"), bind!(app.info))
        .el()
}
fn shown() -> S {
    S { side: true, width: 240.0, ..S::default() }
}

#[test]
fn the_sidebar_stands_next_to_the_content_and_hides_with_the_state() {
    let mut h = harness(1000.0, 600.0, shown(), split);
    assert_eq!(h.get("main 1").rect.x, 248.0);
    h.state.side = false;
    h.resize(1000.0, 601.0);
    h.run(0.1);
    let x = h.get("main 1").rect.x;
    assert!(x > 0.0 && x < 248.0, "the content slides along: {x}");
    assert!(!h.exists("In sidebar"), "it cannot be reached on its way out");
    h.settle();
    assert_eq!(h.get("main 1").rect.x, 0.0);
    h.state.side = true;
    h.state.info = true;
    h.resize(1000.0, 600.0);
    h.settle();
    assert!(h.exists("In sidebar") && h.exists("In inspector"));
    assert_eq!(h.get("In inspector").rect.x, 1000.0 - 8.0 - 260.0);
}

#[test]
fn dragging_the_edge_resizes_within_limits_and_collapses() {
    let mut h = harness(1000.0, 600.0, shown(), split);
    let edge = pt(248.0, 300.0);
    h.drag(edge, edge + pt(30.0, 0.0));
    assert_eq!(h.state.width, 270.0);
    h.drag(edge + pt(30.0, 0.0), pt(900.0, 300.0));
    assert_eq!(h.state.width, 320.0);
    let edge = pt(328.0, 300.0);
    h.drag(edge, pt(150.0, 300.0));
    assert_eq!((h.state.width, h.state.side), (180.0, true));
    // Almost shut and back again in one drag.
    h.move_to(pt(188.0, 300.0));
    h.press();
    h.move_to(pt(60.0, 300.0));
    assert!(!h.state.side);
    h.move_to(pt(200.0, 300.0));
    assert!(h.state.side);
    h.move_to(pt(20.0, 300.0));
    h.release();
    h.settle();
    assert!(!h.state.side);
}

#[test]
fn the_divider_works_without_a_mouse() {
    let mut h = harness(1000.0, 600.0, shown(), split);
    let d = h.get("Resize sidebar");
    assert_eq!((d.role, d.node.numeric_value()), (Role::Splitter, Some(240.0)));
    while h.focused().is_none_or(|f| f.role != Role::Splitter) {
        h.key(NamedKey::Tab);
        assert!(h.focused().is_some());
    }
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.state.width, 256.0);
    h.key(NamedKey::Home);
    assert_eq!(h.state.width, 180.0);
}

#[test]
fn narrow_windows_turn_the_sidebar_into_a_drawer() {
    let mut h = harness(1000.0, 600.0, shown(), split);
    h.resize(400.0, 600.0);
    h.settle();
    assert!(!h.state.side, "it makes room by itself");
    assert_eq!(h.get("main 1").rect.x, 0.0);

    // From the edge, with a finger.
    h.swipe(pt(4.0, 300.0), pt(200.0, 305.0), 0.15);
    h.settle();
    assert!(h.state.side && h.exists("In sidebar"));
    assert!(!h.exists("main 1"), "the content is covered");
    h.click(pt(380.0, 300.0));
    assert!(!h.state.side && h.exists("main 1"));
    assert!(h.state.pressed.is_empty(), "the click that closes it does nothing else");

    // From the app, closed with Escape and by dragging.
    for close in 0..2 {
        h.state.side = true;
        h.resize(400.0, 600.0 + close as f32);
        h.resize(400.0, 600.5);
        h.settle();
        assert!(h.exists("In sidebar") && h.exists("Close sidebar"));
        match close {
            0 => h.key(NamedKey::Escape),
            _ => h.drag(pt(380.0, 300.0), pt(100.0, 300.0)),
        }
        h.settle();
        assert!(!h.state.side, "{close}");
    }

    // It comes back once there is room.
    h.resize(1000.0, 600.0);
    h.settle();
    assert!(h.state.side && h.exists("In sidebar") && h.exists("main 1"));
}

#[test]
fn an_open_drawer_is_pushed_out_from_anywhere() {
    let mut h = harness(400.0, 500.0, shown(), split);
    h.settle();
    let open = |h: &mut Harness<S>| {
        h.update(|s| s.side = true);
        h.settle();
        assert!(h.state.side && h.exists("Close sidebar"));
    };
    open(&mut h);
    // On the panel itself, with a finger and with two on a trackpad.
    h.swipe(pt(150.0, 400.0), pt(30.0, 405.0), 0.1);
    assert!(!h.state.side);
    open(&mut h);
    h.move_to(pt(100.0, 400.0));
    two_fingers(&mut h, 100.0, 0.1);
    h.settle();
    assert!(h.state.side, "it does not go further that way");
    two_fingers(&mut h, -100.0, 0.1);
    assert!(!h.state.side);
    open(&mut h);
    h.move_to(pt(390.0, 400.0));
    two_fingers(&mut h, -100.0, 0.1);
    assert!(!h.state.side);
}

#[test]
fn a_sidebar_the_user_closed_stays_closed() {
    let mut h = harness(1000.0, 600.0, S { width: 240.0, ..S::default() }, split);
    h.resize(400.0, 600.0);
    h.settle();
    h.resize(1000.0, 600.0);
    h.settle();
    assert!(!h.state.side);
}

#[test]
fn split_views_survive_tiny_windows_and_bad_widths() {
    for (w, width) in [(0.0, 240.0), (30.0, 240.0), (700.0, f32::NAN), (1000.0, -5.0), (1000.0, f32::INFINITY)] {
        let s = S { side: true, info: true, width, ..S::default() };
        let mut h = harness(w, 200.0, s, split);
        h.state.side = true;
        h.resize(w, 201.0);
        h.settle();
    }
    // Reversed limits.
    harness(1000.0, 200.0, shown(), |_, _| split_view((), ()).limits(400.0, 100.0).el());
}

#[test]
fn full_bleed_pages_reach_beneath_the_sidebar_but_keep_clear_of_it() {
    let view = |app: &S, _: &ViewCx| {
        split_view((), scroll_page("Wide", lines("w"))).shown(bind!(app.side)).width(bind!(app.width)).full_bleed().el()
    };
    let mut h = harness(1000.0, 600.0, shown(), view);
    let area = h.nodes().into_iter().find(|n| n.role == Role::ScrollView && n.rect.w > 500.0).unwrap();
    assert_eq!((area.rect.x, area.rect.w), (0.0, 1000.0));
    assert_eq!(h.get("w 1").rect.x, 268.0);
    h.state.side = false;
    h.resize(1000.0, 601.0);
    h.run(0.1);
    let x = h.get("w 1").rect.x;
    assert!(x > 20.0 && x < 268.0, "{x}");
    h.settle();
    assert_eq!(h.get("w 1").rect.x, 20.0);
}

// ---- sidebar -----------------------------------------------------------------

#[test]
fn sidebar_rows_are_chosen_with_pointer_and_arrows() {
    let mut h = harness(300.0, 400.0, S::default(), |app, _| {
        let more = (1..4).map(|i| sidebar_item(i, format!("Row {i}")).icon(icons::FOLDER).badge("12"));
        sidebar(
            [
                sidebar_section("", [sidebar_item(0, "First")]),
                sidebar_section("More", more),
                sidebar_section("Empty", []),
            ],
            bind!(app.tab),
        )
        .el()
    });
    h.click_label("Row 2");
    assert_eq!(h.state.tab, 2);
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state.tab, 3, "it stops at the end");
    h.key(NamedKey::Home);
    assert_eq!((h.state.tab, h.focused().unwrap().label.as_str()), (0, "First"));
    h.key(NamedKey::ArrowDown);
    let f = h.focused().unwrap();
    assert_eq!((f.label.as_str(), f.role, f.node.is_selected()), ("Row 1", Role::ListBoxOption, Some(true)));
    assert_eq!(f.node.description().unwrap(), "12");
}

// ---- window ------------------------------------------------------------------

#[cfg(not(target_os = "macos"))]
fn window(_: &S, _: &ViewCx) -> El<S> {
    let bar = title_bar("Document").trailing(button("Share").on_press(|s: &mut S, _| s.pressed.push("share".into())));
    window_frame(column((bar, lines("doc").flex(1.0))).items(Align::Stretch)).el()
}

#[test]
#[cfg(not(target_os = "macos"))]
fn title_bars_move_and_control_the_window() {
    let mut h = harness(600.0, 400.0, S::default(), window);
    h.click(pt(200.0, 20.0));
    assert!(h.commands.is_empty(), "a click is not a drag");
    h.run(1.0);
    h.move_to(pt(200.0, 20.0));
    h.press();
    h.move_to(pt(206.0, 22.0));
    h.move_to(pt(300.0, 90.0));
    assert_eq!(h.commands, [Command::DragWindow]);
    h.release();
    h.double_click(pt(200.0, 20.0));
    for b in ["Minimize", "Maximize", "Close"] {
        h.click_label(b);
    }
    h.input(Input::Maximized(true));
    h.click_label("Restore");
    h.right_click(pt(200.0, 20.0));
    use Command::*;
    let expected = [DragWindow, ToggleMaximize, Minimize, ToggleMaximize, CloseWindow, ToggleMaximize, ShowWindowMenu];
    assert_eq!(h.commands, expected);
    // Controls in the bar keep working.
    h.click_label("Share");
    assert_eq!((h.state.pressed.len(), h.commands.len()), (1, 7));
}

#[test]
#[cfg(not(target_os = "macos"))]
fn window_edges_resize_unless_maximized() {
    let mut h = harness(600.0, 400.0, S::default(), window);
    let grab = |h: &mut Harness<S>, x, y| {
        h.commands.clear();
        h.move_to(pt(x, y));
        h.press();
        h.release();
        h.commands.pop()
    };
    let resize = |x, y| Some(Command::ResizeWindow(x, y));
    assert_eq!(grab(&mut h, 1.0, 200.0), resize(Some(Edge::Left), None));
    assert_eq!(grab(&mut h, 300.0, 399.0), resize(None, Some(Edge::Bottom)));
    assert_eq!(grab(&mut h, 598.0, 2.0), resize(Some(Edge::Right), Some(Edge::Top)));
    assert_eq!(grab(&mut h, 3.0, 392.0), resize(Some(Edge::Left), Some(Edge::Bottom)));
    h.input(Input::Maximized(true));
    assert_eq!(grab(&mut h, 1.0, 200.0), None);
}

// ---- the example -------------------------------------------------------------

#[test]
fn the_example_works_at_every_size() {
    let mut h = Harness::with_size(Guide::default(), 1000.0, 700.0, example::view);
    h.settle();
    h.click_label("Salt Coast");
    assert!(h.state.section == Section::Region("Salt Coast"));
    h.click_label("Gull Point");
    h.click_label("Show stages");
    assert_eq!(h.state.path.len(), 2);
    h.click_label("Saved");
    assert!(h.state.path.is_empty());
    for w in [390.0, 700.0, 1400.0, 320.0] {
        h.resize(w, 600.0);
        h.settle();
        h.state.path = vec![Page::Trail(0)];
        h.resize(w, 601.0);
        h.settle();
        assert!(h.exists("Show stages"));
    }
    h.click_label("Back");
    h.click_label("Toggle sidebar");
    h.click_label("Lake Country");
    h.settle();
    assert!(!h.state.show_sidebar, "the drawer closes after a choice");
    h.click_label("Walked");
    assert!(h.state.section == Section::Walked);
}

#[test]
fn content_comes_to_rest_above_a_bottom_bar() {
    #[derive(Default)]
    struct App {
        tall: bool,
        tab: usize,
        toasts: Toasts<App>,
    }
    let view = |app: &App, cx: &ViewCx| {
        let list = lazy_list(60, |_: &App, i| list_row(format!("Song {i}")));
        let player = row(("Playing", spacer(), button("Next"))).items(Align::Center);
        let player = player.height(if app.tall { 80.0 } else { 48.0 }).padding((16.0, 0.0));
        let player = player.glass(Corners::CAPSULE).padding(12.0);
        let page = list_page("Songs", list);
        let page = if cx.is_compact() {
            tab_view(
                [tab(0, icons::MUSIC, "Songs"), tab(1, icons::MENU, "More")],
                bind!(app.tab),
                page.bottom_bar(player),
            )
            .el()
        } else {
            let items = [sidebar_item(0, "Songs").icon(icons::MUSIC)];
            split_view(sidebar([sidebar_section("Music", items)], bind!(app.tab)), page).bottom_bar(player)
        };
        layers((page, toasts(&app.toasts, |app: &mut App| &mut app.toasts)))
    };
    for (w, name) in [(900.0, "wide"), (390.0, "narrow")] {
        let mut h = Harness::with_size(App::default(), w, 600.0, view);
        h.settle();
        h.screenshot(&format!("bottom-bar-{name}"));
        for tall in [false, true] {
            h.update(|app| app.tall = tall);
            h.settle();
            h.wheel(pt(w - 100.0, 300.0), -1e6);
            let bar = h.get("Playing").rect;
            let top = bar.center().y - if tall { 40.0 } else { 24.0 };
            let last = h.get("Song 59").rect;
            assert!(last.bottom() <= top && last.bottom() > top - 60.0, "{name} {tall}: {last:?} {bar:?}");
            assert!(top > 400.0);
        }
        h.set_appearance(Appearance::Dark);
        h.update(|app| app.toasts.push(toast("Saved")));
        h.settle();
        h.screenshot(&format!("bottom-bar-{name}-dark"));
        assert!(h.get("Saved").rect.bottom() < h.get("Playing").rect.y - 20.0);
        assert!(h.get("Saved").rect.w > 30.0, "bars at the bottom do not make a toast narrower");
        h.click_label("Next");
    }
}
