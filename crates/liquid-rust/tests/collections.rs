//! Lists, tables, trees and forms.

use std::collections::HashSet;

use liquid_rust::accesskit::Role;
use liquid_rust::*;

#[allow(dead_code)]
#[path = "../examples/files.rs"]
mod example;
use example::Files;

/// Rows with different heights that nobody knows in advance.
fn tall(i: usize) -> f32 {
    20.0 + (i * 37 % 50) as f32
}

#[derive(Default)]
struct S {
    items: Vec<u32>,
    many: Selection,
    one: Option<usize>,
    list: ListHandle,
    opened: Vec<usize>,
    loads: usize,
    sort: Option<TableSort>,
    open: HashSet<u32>,
    picked: Option<u32>,
    keys: HashSet<u32>,
    flag: bool,
    log: Vec<String>,
    order: Vec<usize>,
}
fn items(n: u32) -> S {
    S { items: (0..n).collect(), ..S::default() }
}
fn label(app: &S, i: usize) -> String {
    format!("item {}", app.items[i])
}
fn list(app: &S) -> LazyList<S> {
    lazy_list(app.items.len(), |app: &S, i| text(label(app, i)).height(30.0))
        .row_key(|app: &S, i| app.items[i])
        .handle(&app.list)
}
fn harness(s: S, view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    Harness::with_size(s, 300.0, 300.0, view)
}
/// Top of the row with this text.
fn top(h: &Harness<S>, label: &str) -> f32 {
    row_of(h, label).rect.y
}
fn row_of(h: &Harness<S>, label: &str) -> Found {
    let found =
        h.nodes().into_iter().find(|n| matches!(n.role, Role::ListItem | Role::Row) && n.label.starts_with(label));
    found.unwrap_or_else(|| panic!("no row {label:?} in {:?}", h.nodes().iter().map(|n| &n.label).collect::<Vec<_>>()))
}
fn rows(h: &Harness<S>) -> Vec<Found> {
    h.nodes().into_iter().filter(|n| matches!(n.role, Role::ListItem | Role::Row | Role::TreeItem)).collect()
}

// ---- virtualisation ----------------------------------------------------------

#[test]
fn only_rows_near_the_screen_exist() {
    let h = harness(items(1_000_000), |s, _| list(s).el());
    let n = rows(&h).len();
    assert!((10..40).contains(&n), "{n} rows");
    let l = h.nodes().into_iter().find(|n| n.role == Role::List).unwrap();
    assert_eq!(l.node.size_of_set(), Some(1_000_000));
    assert_eq!(row_of(&h, "item 3").node.position_in_set(), Some(3));
}

/// Checks that visible rows touch each other, have their real height, and cover the view.
fn check_rows(h: &Harness<S>, view: f32) {
    let mut rows: Vec<_> = rows(h).into_iter().map(|r| (r.node.position_in_set().unwrap(), r.rect)).collect();
    rows.sort_by_key(|r| r.0);
    for w in rows.windows(2) {
        assert_eq!(w[0].0 + 1, w[1].0);
        assert!((w[0].1.bottom() - w[1].1.y).abs() < 1.01, "{w:?}");
    }
    assert!(rows.iter().all(|(i, r)| r.h == tall(*i)));
    let (first, last) = (rows[0], rows[rows.len() - 1]);
    assert!(first.1.y <= 0.0 && last.1.bottom() >= view - 1.0, "{first:?} {last:?}");
}

#[test]
fn unknown_heights_never_make_visible_rows_jump() {
    let mut h = harness(items(1_000_000), |s, _| {
        lazy_list(s.items.len(), |_: &S, i| text(format!("item {i}")).height(tall(i))).handle(&s.list).el()
    });
    h.move_to(pt(100.0, 100.0));
    for start in [500_000, 3000, 999_990, 0] {
        h.state.list.jump_to(start);
        h.input(Input::WindowActive(true));
        h.settle();
        check_rows(&h, 300.0);
        for dy in [-7.0, 23.0, 23.0, -11.0, 140.0, 140.0, -333.0, -40.0] {
            let before: Vec<_> = rows(&h).into_iter().map(|r| (r.node.position_in_set(), r.rect.y)).collect();
            h.input(Input::Wheel { delta: pt(0.0, dy), precise: true, phase: WheelPhase::Moved });
            check_rows(&h, 300.0);
            let moved: Vec<_> = rows(&h)
                .iter()
                .filter_map(|r| before.iter().find(|b| b.0 == r.node.position_in_set()).map(|b| r.rect.y - b.1))
                .collect();
            // Every row moves by the same amount, which is what was asked for unless an
            // end of the list is reached.
            assert!(moved.iter().all(|d| (d - moved[0]).abs() < 1.01), "{moved:?}");
            let at_end = matches!(start, 0 | 999_990);
            assert!(at_end || (moved[0] - dy).abs() < 1.01, "moved {} instead of {dy}", moved[0]);
        }
    }
}

#[test]
fn flings_and_far_jumps_never_show_gaps() {
    let mut h = harness(items(1_000_000), |s, _| {
        lazy_list(s.items.len(), |_: &S, i| text(format!("item {i}")).height(tall(i))).handle(&s.list).el()
    });
    h.move_to(pt(100.0, 100.0));
    h.input(Input::Wheel { delta: Point::ZERO, precise: true, phase: WheelPhase::Began });
    h.input(Input::Wheel { delta: pt(0.0, -9000.0), precise: true, phase: WheelPhase::Ended });
    while h.is_animating() && h.now() < 9.0 {
        h.run(1.0 / 60.0);
        check_rows(&h, 300.0);
    }
    assert!(h.state.list.visible().start > 50, "it went somewhere: {:?}", h.state.list.visible());
    for i in [700_000, 700_004, 12] {
        h.state.list.scroll_to(i);
        h.input(Input::WindowActive(true));
        let t = h.now();
        while h.is_animating() {
            check_rows(&h, 300.0);
            h.run(1.0 / 60.0);
            assert!(h.now() - t < 3.0);
        }
        assert_eq!(h.state.list.visible().start, i);
        assert!(top(&h, &format!("item {i}")).abs() < 1.01);
    }
}

#[test]
fn the_end_can_be_reached_by_key_and_by_indicator() {
    let mut h = harness(items(1_000_000), |s, _| list(s).selection(bind!(s.one)).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::End);
    h.settle();
    assert_eq!(h.state.one, Some(999_999));
    assert_eq!(row_of(&h, "item 999999").rect.bottom(), 300.0);
    // The indicator is visible after scrolling. Drag it to the middle, then to the top.
    h.move_to(pt(296.0, 290.0));
    h.press();
    h.move_to(pt(296.0, 150.0));
    h.run(0.1);
    let v = h.state.list.visible();
    assert!((400_000..600_000).contains(&v.start), "{v:?}");
    assert!(rows(&h).len() < 60);
    h.move_to(pt(296.0, -500.0));
    h.release();
    h.settle();
    assert_eq!(h.state.list.visible().start, 0);
    assert_eq!(top(&h, "item 0"), 0.0);
}

#[test]
fn it_scrolls_like_a_plain_scroll_view() {
    let plain = |_: &S, _: &ViewCx| {
        scroll(column((0..60).map(|i| text(format!("item {i}")).height(30.0)).collect::<Vec<_>>()).gap(0.0))
            .content_inset((0.0, 20.0))
            .el()
    };
    let mut a = harness(items(60), plain);
    let mut b = harness(items(60), |s, _| list(s).content_inset((0.0, 20.0)).el());
    for h in [&mut a, &mut b] {
        h.move_to(pt(50.0, 50.0));
    }
    let wheel = |dy: f32, precise, phase| Input::Wheel { delta: pt(0.0, dy), precise, phase };
    let compare = |a: &Harness<S>, b: &Harness<S>| {
        for r in rows(b) {
            let y = a.get(&r.label).rect.y;
            // The views place content on whole pixels in different steps.
            assert!((r.rect.y - y).abs() <= 1.0, "{} is at {}, not {y}", r.label, r.rect.y);
        }
    };
    let steps = [
        wheel(-120.0, false, WheelPhase::Moved),
        wheel(0.0, true, WheelPhase::Began),
        wheel(300.0, true, WheelPhase::Moved),
        wheel(0.0, true, WheelPhase::Ended),
        wheel(-240.0, false, WheelPhase::Moved),
        wheel(0.0, true, WheelPhase::Began),
        wheel(-900.0, true, WheelPhase::Ended),
    ];
    for s in steps {
        a.input(s.clone());
        b.input(s);
        for _ in 0..12 {
            a.run(1.0 / 60.0);
            b.run(1.0 / 60.0);
            compare(&a, &b);
        }
    }
    a.settle();
    b.settle();
    compare(&a, &b);
    assert!(top(&b, "item 8") < 0.0, "it got far");
}

#[test]
fn scrolling_on_and_on_crosses_the_whole_list() {
    let mut h = harness(items(8000), |s, _| list(s).el());
    h.move_to(pt(50.0, 50.0));
    let wheel = |dy| Input::Wheel { delta: pt(0.0, dy), precise: true, phase: WheelPhase::Moved };
    for dy in [-333.0, 333.0] {
        for _ in 0..800 {
            h.input(wheel(dy));
        }
        h.settle();
        assert_eq!(h.state.list.visible(), if dy < 0.0 { 7990..8000 } else { 0..10 });
    }
}

#[test]
fn short_empty_and_odd_lists_work() {
    let mut h = harness(items(3), |s, _| {
        column((list(s).selection(bind!(s.many)).separators(), text("below").access_label("below"))).gap(0.0).el()
    });
    assert_eq!(top(&h, "item 2"), 60.0);
    assert_eq!(h.get("below").rect.y, 90.0, "a short list is as tall as its rows");
    h.click(pt(20.0, 40.0));
    assert!(h.state.many.contains(1));
    h.state.items.clear();
    h.resize(300.0, 301.0);
    assert_eq!(rows(&h).len(), 0);
    for k in [NamedKey::ArrowDown, NamedKey::End, NamedKey::PageDown, NamedKey::Enter] {
        h.key(k);
    }
    h.settle();

    // Rows without height and rows taller than the view.
    let mut h = harness(items(5000), |s, _| {
        lazy_list(s.items.len(), |_: &S, i| text(format!("item {i}")).height(if i % 2 == 0 { 0.0 } else { 700.0 })).el()
    });
    h.wheel(pt(50.0, 50.0), -900.0);
    assert_eq!(row_of(&h, "item 3").rect.y, 700.0 - 900.0);
    let mut h = harness(items(1_000_000), |s, _| lazy_list(s.items.len(), |_: &S, _| ()).el());
    assert!(rows(&h).len() <= 2000);
    h.resize(0.0, 0.0);
    h.resize(5000.0, 1.0);
    h.settle();
}

#[test]
fn a_long_list_in_a_column_without_a_size_stays_scrollable() {
    let mut h = harness(items(5000), |s, _| column((text("title").height(40.0), list(s))).gap(0.0).el());
    h.wheel(pt(50.0, 100.0), -300.0);
    assert_eq!(top(&h, "item 10"), 40.0);
    h.state.list.scroll_to(4999);
    h.input(Input::WindowActive(true));
    h.settle();
    assert_eq!(row_of(&h, "item 4999").rect.bottom(), 300.0);
    h.input(Input::WindowActive(true));
    assert_eq!(row_of(&h, "item 4999").rect.bottom(), 300.0, "a rebuild keeps the position");
}

#[test]
fn rows_keep_their_place_and_state_when_data_changes() {
    let mut h = harness(items(1000), |s, _| {
        lazy_list(s.items.len(), |app: &S, i| {
            let name = label(app, i);
            with_state(
                || 0,
                move |n: &Local<i32>| {
                    let m = n.clone();
                    button(format!("{name}: {}", n.get())).on_press(move |_: &mut S, _| *m.borrow_mut() += 1)
                },
            )
        })
        .row_key(|app: &S, i| app.items[i])
        .el()
    });
    h.wheel(pt(50.0, 50.0), -1000.0);
    let first = rows(&h).into_iter().find(|r| r.rect.y >= 0.0).unwrap();
    let name = first.label.split(':').next().unwrap().to_owned();
    h.click_label(&first.label);
    let y = h.get(&format!("{name}: 1")).rect.y;
    h.state.items.splice(0..0, 5000..5007);
    h.resize(301.0, 300.0);
    h.settle();
    assert_eq!(h.get(&format!("{name}: 1")).rect.y, y, "insertions above do not move what is visible");
    h.state.items.drain(0..20);
    h.resize(300.0, 300.0);
    h.settle();
    assert_eq!(h.get(&format!("{name}: 1")).rect.y, y);
    // At the very top, new rows push the others down instead.
    h.wheel(pt(50.0, 50.0), 1.0e6);
    h.state.items.insert(0, 77);
    h.resize(301.0, 300.0);
    h.settle();
    assert!(h.get("item 77: 0").rect.y.abs() < 1.0);
}

#[test]
fn changes_are_animated_from_where_rows_were() {
    let mut h = harness(items(8), |s, _| list(s).el());
    h.settle();
    h.state.items.remove(2);
    h.resize(301.0, 300.0);
    assert_eq!(top(&h, "item 3"), 90.0, "it starts where it was");
    h.run(0.08);
    let y = top(&h, "item 3");
    assert!(y > 60.0 && y < 90.0, "{y}");
    h.settle();
    assert_eq!(top(&h, "item 3"), 60.0);
    h.state.items.insert(1, 50);
    h.resize(300.0, 300.0);
    assert_eq!((top(&h, "item 50"), top(&h, "item 1")), (30.0, 30.0), "a new row unfolds below the one before");
    h.settle();
    assert_eq!((top(&h, "item 50"), top(&h, "item 1")), (30.0, 60.0));
}

#[test]
fn more_rows_are_requested_once_per_length() {
    let mut h = harness(items(40), |s, _| {
        list(s)
            .on_end_reached(|s, _| {
                s.loads += 1;
                if s.items.len() < 100 {
                    let n = s.items.len() as u32;
                    s.items.extend(n..n + 40);
                }
            })
            .el()
    });
    h.settle();
    assert_eq!(h.state.loads, 0);
    h.wheel(pt(50.0, 50.0), -700.0);
    assert_eq!((h.state.loads, h.state.items.len()), (1, 80));
    h.wheel(pt(50.0, 50.0), -5000.0);
    h.wheel(pt(50.0, 50.0), -5000.0);
    h.wheel(pt(50.0, 50.0), -5000.0);
    assert_eq!((h.state.loads, h.state.items.len()), (3, 120));
}

// ---- selection ---------------------------------------------------------------

fn click_with(h: &mut Harness<S>, label: &str, mods: Modifiers) {
    h.input(Input::Modifiers(mods));
    h.click(row_of(h, label).rect.center());
    h.input(Input::Modifiers(Modifiers::NONE));
}
fn selected(h: &Harness<S>) -> Vec<usize> {
    h.state.many.iter().collect()
}

#[test]
fn several_rows_are_selected_with_the_pointer() {
    let mut h =
        harness(items(1000), |s, _| list(s).selection(bind!(s.many)).on_activate(|s, i, _| s.opened.push(i)).el());
    click_with(&mut h, "item 2", Modifiers::NONE);
    click_with(&mut h, "item 5", Modifiers::SHIFT);
    assert_eq!(selected(&h), [2, 3, 4, 5]);
    click_with(&mut h, "item 3", Modifiers::COMMAND);
    click_with(&mut h, "item 8", Modifiers::COMMAND);
    assert_eq!(selected(&h), [2, 4, 5, 8]);
    assert!(row_of(&h, "item 8").node.is_selected().unwrap());
    // The range starts from the last row that was clicked without Shift.
    click_with(&mut h, "item 6", Modifiers::SHIFT);
    assert_eq!(selected(&h), [6, 7, 8]);
    click_with(&mut h, "item 7", Modifiers::NONE);
    assert_eq!(selected(&h), [7], "a plain click on a selected row selects only that one");
    assert!(h.state.opened.is_empty());
    h.double_click(row_of(&h, "item 1").rect.center());
    assert_eq!(h.state.opened, [1]);
    h.right_click(row_of(&h, "item 4").rect.center());
    assert_eq!(selected(&h), [4]);
}

#[test]
fn several_rows_are_selected_with_the_keyboard() {
    let mut h = harness(items(1_000_000), |s, _| {
        list(s)
            .selection(bind!(s.many))
            .on_activate(|s, i, _| s.opened.push(i))
            .on_delete(|s, _| s.log.push(format!("delete {}", s.many.len())))
            .el()
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowDown);
    assert_eq!(selected(&h), [0]);
    h.key(NamedKey::ArrowDown);
    h.key_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    h.key_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    assert_eq!(selected(&h), [1, 2, 3]);
    h.key_with(NamedKey::ArrowUp, Modifiers::SHIFT);
    assert_eq!(selected(&h), [1, 2]);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.opened, [2]);
    h.key(NamedKey::PageDown);
    assert_eq!(selected(&h), [12], "a page is as many rows as fit");
    h.settle();
    let r = row_of(&h, "item 12").rect;
    assert!(r.y >= 0.0 && r.bottom() <= 300.0, "{r:?}");
    // The focused list tells assistive technology which row is current.
    let id = h.focused().unwrap().node.active_descendant().unwrap();
    assert!(h.nodes().iter().any(|n| n.node.children().contains(&id)));
    h.shortcut("cmd+a");
    assert_eq!(h.state.many.len(), 1_000_000);
    assert!(h.settle() < 1.0);
    h.key(NamedKey::Delete);
    assert_eq!(h.state.log, ["delete 1000000"]);
    h.key(NamedKey::Home);
    assert_eq!(selected(&h), [0]);
}

#[test]
fn rows_are_selected_by_dragging_across_them() {
    let mut h =
        harness(items(1000), |s, _| list(s).selection(bind!(s.many)).on_activate(|s, i, _| s.opened.push(i)).el());
    let at = |h: &Harness<S>, label: &str| row_of(h, label).rect.center();
    h.move_to(at(&h, "item 3"));
    h.press();
    h.move_to(at(&h, "item 3") + pt(0.0, 3.0));
    assert_eq!(selected(&h), [3]);
    h.move_to(at(&h, "item 6"));
    assert_eq!(selected(&h), [3, 4, 5, 6]);
    h.move_to(at(&h, "item 2"));
    assert_eq!(selected(&h), [2, 3], "the other way");
    // Beyond the end of the list it scrolls on.
    h.move_to(pt(100.0, 320.0));
    h.run(1.0);
    let far = h.state.many.last().unwrap();
    assert!(h.state.many.first() == Some(3) && (20..60).contains(&far) && h.state.many.len() == far - 2);
    h.release();
    h.run(0.5);
    assert_eq!((h.state.many.last(), h.state.opened.len()), (Some(far), 0));
    // The keyboard goes on from there.
    h.key_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    assert_eq!(h.state.many.ranges().to_vec(), Selection::from(3..far + 2).ranges());
}

#[test]
fn rows_that_are_not_next_to_each_other_are_selected_with_keys() {
    let mut h = harness(items(1000), |s, _| by_key(s).el());
    click_with(&mut h, "item 1", Modifiers::NONE);
    click_with(&mut h, "item 4", Modifiers::COMMAND);
    let both = Modifiers { shift: true, ..Modifiers::COMMAND };
    click_with(&mut h, "item 6", both);
    assert_eq!(keys(&h), [1, 4, 5, 6], "a range is added");
    if cfg!(target_os = "macos") {
        return;
    }
    h.key_with(NamedKey::ArrowDown, Modifiers::COMMAND);
    h.key_with(NamedKey::ArrowDown, Modifiers::COMMAND);
    assert_eq!(keys(&h), [1, 4, 5, 6]);
    h.key_with(NamedKey::Space, Modifiers::COMMAND);
    assert_eq!(keys(&h), [1, 4, 5, 6, 8]);
    h.key_with(NamedKey::Space, Modifiers::COMMAND);
    assert_eq!(keys(&h), [1, 4, 5, 6]);
}

#[test]
fn typing_selects_a_row_that_begins_with_it() {
    let names = ["Apple", "banana", "Bilberry", "Blackberry", "cherry", "\u{c4}pfel two"];
    let mut h =
        harness(items(6), move |s, _| list(s).selection(bind!(s.one)).type_to_select(move |_, i| names[i].into()).el());
    h.key(NamedKey::Tab);
    h.type_text("bl");
    assert_eq!(h.state.one, Some(3));
    h.run(1.1);
    let mut seen = Vec::new();
    for _ in 0..4 {
        h.type_text("B");
        seen.extend(h.state.one);
    }
    assert_eq!(seen, [1, 2, 3, 1]);
    h.run(1.1);
    h.type_text("\u{e4}pfel t");
    assert_eq!(h.state.one, Some(5), "with spaces");
    h.run(1.1);
    h.type_text("x");
    assert_eq!(h.state.one, Some(5));
}

#[test]
fn the_keyboard_goes_on_where_rows_were_deleted() {
    let gone = |s: &mut S| s.items.retain(|i| !s.keys.contains(i));
    let mut h = harness(items(100), |s, _| by_key(s).el());
    click_with(&mut h, "item 5", Modifiers::NONE);
    click_with(&mut h, "item 7", Modifiers::SHIFT);
    h.update(gone);
    h.settle();
    assert!(!h.exists("item 5") && marked(&h).is_empty());
    h.key(NamedKey::ArrowDown);
    assert_eq!(keys(&h), [8], "the one that took their place");
    h.update(gone);
    h.key(NamedKey::ArrowUp);
    assert_eq!(keys(&h), [4]);
    h.key(NamedKey::End);
    h.update(gone);
    h.key(NamedKey::ArrowDown);
    assert_eq!(keys(&h), [98], "or the last one");
}

#[test]
fn the_delete_key_leaves_the_next_row_selected() {
    let mut h = harness(items(100), |s, _| by_key(s).on_delete(|s, _| s.items.retain(|i| !s.keys.contains(i))).el());
    click_with(&mut h, "item 5", Modifiers::NONE);
    click_with(&mut h, "item 7", Modifiers::SHIFT);
    h.key(NamedKey::Delete);
    h.step(1.0 / 60.0);
    assert_eq!((keys(&h), marked(&h)), (vec![8], vec!["item 8".to_owned()]), "at once");
    h.key(NamedKey::Delete);
    h.key(NamedKey::Delete);
    h.key(NamedKey::ArrowDown);
    assert_eq!(keys(&h), [11]);
    h.key(NamedKey::End);
    h.key(NamedKey::Delete);
    assert_eq!(keys(&h), [98], "or the last one");
    // Only a deletion does this. A search leaves the selection alone.
    h.update(|s| s.items.truncate(20));
    h.settle();
    assert_eq!(keys(&h), [98]);

    // Without keys, and with an app that asks first.
    let mut h = harness(items(5), |s, _| {
        let delete = |s: &mut S, _: &mut Cx| {
            s.items.remove(s.one.take().unwrap());
            s.flag = false;
        };
        let list = lazy_list(s.items.len(), |app: &S, i| text(label(app, i)).height(30.0));
        list.selection(bind!(s.one)).on_delete(|s, _| s.flag = true).alert(
            s.flag,
            |s: &mut S, _| s.flag = false,
            || dialog("Delete it?").destructive_action("Delete", delete).cancel("Keep"),
        )
    });
    click_with(&mut h, "item 4", Modifiers::NONE);
    h.key(NamedKey::Delete);
    h.settle();
    h.click_label("Delete");
    h.settle();
    assert_eq!((h.state.items.len(), h.state.one), (4, Some(3)));
    h.key(NamedKey::Delete);
    h.settle();
    h.click_label("Keep");
    h.settle();
    h.update(|s| s.items.truncate(1));
    h.settle();
    assert_eq!(h.state.one, Some(3), "nothing was deleted");
}

#[test]
fn the_current_row_moves_with_its_key() {
    let mut h = harness(items(100), |s, _| list(s).selection(bind!(s.many)).el());
    click_with(&mut h, "item 5", Modifiers::NONE);
    h.state.items.insert(0, 500);
    h.state.many = h.state.many.map(|i| Some(i + 1));
    h.resize(301.0, 300.0);
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state.items[h.state.many.first().unwrap()], 6);
}

/// The same list, but what is selected is known by its number.
fn by_key(app: &S) -> LazyList<S> {
    list(app).selection_by_key(|app: &S, i| app.items[i], bind!(app.keys))
}
fn keys(h: &Harness<S>) -> Vec<u32> {
    let mut all: Vec<_> = h.state.keys.iter().copied().collect();
    all.sort();
    all
}
fn marked(h: &Harness<S>) -> Vec<String> {
    rows(h).into_iter().filter(|r| r.node.is_selected() == Some(true)).map(|r| r.label).collect()
}

#[test]
fn rows_selected_by_key_stay_selected_when_data_changes() {
    let mut h = harness(items(1000), |s, _| by_key(s).el());
    click_with(&mut h, "item 2", Modifiers::NONE);
    click_with(&mut h, "item 4", Modifiers::SHIFT);
    click_with(&mut h, "item 3", Modifiers::COMMAND);
    assert_eq!(keys(&h), [2, 4]);
    h.update(|s| s.items.insert(0, 5000));
    h.settle();
    assert_eq!(marked(&h), ["item 2", "item 4"]);
    h.update(|s| s.items.reverse());
    h.settle();
    assert_eq!((keys(&h), marked(&h).len()), (vec![2, 4], 0), "far below now");
    h.update(|s| s.items.retain(|i| *i != 4 && *i < 10));
    h.settle();
    assert_eq!(marked(&h), ["item 2"]);
    // What is filtered away stays selected, until something else is.
    click_with(&mut h, "item 7", Modifiers::COMMAND);
    assert_eq!(keys(&h), [2, 4, 7]);
    h.shortcut("cmd+a");
    assert_eq!(keys(&h), (0..10).filter(|i| *i != 4).collect::<Vec<_>>());
    click_with(&mut h, "item 5", Modifiers::NONE);
    assert_eq!(keys(&h), [5]);
}

#[test]
fn the_keyboard_goes_on_from_the_selected_key() {
    let mut h = harness(items(100_000), |s, _| list(s).selection_by_key(|s: &S, i| s.items[i], bind!(s.picked)).el());
    h.click(row_of(&h, "item 3").rect.center());
    assert_eq!(h.state.picked, Some(3));
    // It is now far away, where nobody has looked for it yet.
    h.update(|s| s.items.reverse());
    h.settle();
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state.picked, Some(2));
    h.settle();
    let r = h.get("item 2").rect;
    assert!(r.y >= 0.0 && r.bottom() <= 300.0, "{r:?}");
    // The app chooses another one.
    h.update(|s| s.picked = Some(70_000));
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.state.picked, Some(70_001));
    // Something that is not there does no harm.
    h.update(|s| s.picked = Some(u32::MAX));
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state.picked, Some(70_000));
}

#[test]
fn tables_and_trees_keep_what_is_selected() {
    let mut h = harness(items(500), |s, _| sample_table(s).selection_by_key(|s: &S, i| s.items[i], bind!(s.keys)).el());
    click_with(&mut h, "item 1", Modifiers::NONE);
    click_with(&mut h, "item 3", Modifiers::COMMAND);
    h.click_label("Name");
    h.click_label("Name");
    assert_eq!(top(&h, "item 499"), 30.0);
    assert_eq!((keys(&h), marked(&h).len()), (vec![1, 3], 0));
    h.click_label("Name");
    h.settle();
    assert_eq!(marked(&h), ["item 1, 2, 0", "item 3, 6, 1"]);

    let mut h = harness(S { open: HashSet::from([1]), ..S::default() }, |s, _| {
        tree(s).expanded(bind!(s.open)).selection(bind!(s.keys)).el()
    });
    h.click_label("n12");
    h.click_label("Collapse");
    h.input(Input::Modifiers(Modifiers::COMMAND));
    h.click_label("n2");
    h.input(Input::Modifiers(Modifiers::NONE));
    assert_eq!(keys(&h), [2, 12], "what is inside a closed branch stays selected");
    h.click_label("Expand");
    assert_eq!(marked(&h), ["n12", "n2"]);
}

#[test]
fn lists_without_selection_run_rows_like_buttons() {
    let mut h = harness(items(50), |s, _| list(s).on_activate(|s, i, _| s.opened.push(i)).el());
    h.click(row_of(&h, "item 4").rect.center());
    assert_eq!(h.state.opened, [4]);
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.opened, [4, 5]);
    // A press that is released elsewhere does nothing.
    let p = row_of(&h, "item 2").rect.center();
    h.drag(p, p + pt(0.0, 90.0));
    assert_eq!(h.state.opened.len(), 2);
    // Nor does one that turns into scrolling.
    h.swipe(p, p - pt(0.0, 60.0), 0.1);
    h.settle();
    assert_eq!(h.state.opened.len(), 2);
    let p = row_of(&h, "item 15").rect.center();
    h.swipe(p, p, 0.05);
    assert_eq!(h.state.opened, [4, 5, 15]);
}

#[test]
fn assistive_technology_selects_and_opens_rows() {
    let mut h = harness(items(50), |s, _| list(s).selection(bind!(s.one)).on_activate(|s, i, _| s.opened.push(i)).el());
    let click = |h: &mut Harness<S>| {
        let parent = h.nodes().into_iter().find(|n| n.role == Role::List).unwrap();
        h.input(Input::Access(accesskit::ActionRequest {
            action: accesskit::Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: parent.node.children()[3],
            data: None,
        }));
    };
    click(&mut h);
    assert_eq!((h.state.one, h.state.opened.len()), (Some(3), 0));
    click(&mut h);
    assert_eq!(h.state.opened, [3]);
}

#[test]
fn a_disabled_list_only_scrolls() {
    let mut h = harness(items(50), |s, _| list(s).selection(bind!(s.one)).disabled(true));
    h.click(pt(50.0, 50.0));
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert_eq!((h.state.one, top(&h, "item 3")), (None, 50.0));
    h.wheel(pt(50.0, 50.0), -90.0);
    assert_eq!(top(&h, "item 3"), -40.0);
}

// ---- moving and swiping ------------------------------------------------------

fn reorderable(s: &S) -> LazyList<S> {
    list(s).selection(bind!(s.many)).on_reorder(|s, r, _| {
        s.log.push(format!("{} to {}", r.from, r.to));
        r.apply(&mut s.items);
    })
}

#[test]
fn rows_are_dragged_to_a_new_place_while_neighbours_make_room() {
    let mut h = harness(items(9), |s, _| reorderable(s).el());
    let p = row_of(&h, "item 1").rect.center();
    h.move_to(p);
    h.press();
    h.move_to(p + pt(0.0, 6.0));
    h.move_to(p + pt(0.0, 65.0));
    h.settle();
    assert_eq!(top(&h, "item 1"), 95.0, "the row follows the pointer");
    assert_eq!((top(&h, "item 2"), top(&h, "item 3"), top(&h, "item 4")), (30.0, 60.0, 120.0));
    h.release();
    assert_eq!(h.state.items[..5], [0, 2, 3, 1, 4]);
    assert_eq!(top(&h, "item 1"), 95.0, "it does not jump when dropped");
    h.settle();
    assert_eq!(top(&h, "item 1"), 90.0);
    // Escape puts it back.
    let p = row_of(&h, "item 0").rect.center();
    h.move_to(p);
    h.press();
    h.move_to(p + pt(0.0, 100.0));
    h.key(NamedKey::Escape);
    h.release();
    h.settle();
    assert_eq!((h.state.log.len(), top(&h, "item 0")), (1, 0.0));
    // With the keyboard.
    h.key_with(NamedKey::ArrowDown, Modifiers { alt: true, ..Modifiers::NONE });
    h.settle();
    assert_eq!(h.state.items[..3], [2, 0, 3]);
}

#[test]
fn reordering_works_without_keys_and_when_the_app_refuses() {
    let plain = |s: &S| lazy_list(s.items.len(), |app: &S, i| text(label(app, i)).height(30.0));
    let mut h = harness(items(5), move |s, _| plain(s).on_reorder(|s, r, _| r.apply(&mut s.items)).el());
    let p = row_of(&h, "item 3").rect.center();
    h.drag(p, p - pt(0.0, 65.0));
    assert_eq!(h.state.items, [0, 3, 1, 2, 4]);
    let tops: Vec<_> = rows(&h).iter().map(|r| r.rect.y).collect();
    assert_eq!(tops, [0.0, 30.0, 60.0, 90.0, 120.0]);
    let mut h = harness(items(5), |s, _| list(s).on_reorder(|_, _, _| {}).el());
    let p = row_of(&h, "item 3").rect.center();
    h.drag(p, p - pt(0.0, 85.0));
    assert_eq!(top(&h, "item 3"), 90.0);
}

#[test]
fn dragging_near_an_edge_scrolls() {
    let mut h = harness(items(500), |s, _| reorderable(s).el());
    h.move_to(pt(50.0, 15.0));
    h.press();
    h.move_to(pt(50.0, 100.0));
    h.move_to(pt(50.0, 295.0));
    h.run(1.5);
    h.move_to(pt(50.0, 150.0));
    h.release();
    h.settle();
    let to = h.state.items.iter().position(|i| *i == 0).unwrap();
    assert!(to > 12, "moved to {to}");
    let y = top(&h, "item 0");
    assert!((100.0..180.0).contains(&y), "{y}");
}

#[test]
fn a_long_touch_picks_a_row_up() {
    let mut h = harness(items(100), |s, _| reorderable(s).el());
    let touch = |phase, y| Input::Touch { id: 1, phase, pos: pt(50.0, y) };
    h.input(touch(TouchPhase::Down, 45.0));
    h.run(0.5);
    h.input(touch(TouchPhase::Move, 80.0));
    h.input(touch(TouchPhase::Move, 110.0));
    h.run(0.1);
    h.input(touch(TouchPhase::Up, 110.0));
    h.settle();
    assert_eq!(h.state.items[..4], [0, 2, 3, 1]);
}

fn swipeable(s: &S) -> LazyList<S> {
    list(s).selection(bind!(s.many)).swipe_actions(|app: &S, i| {
        let id = app.items[i];
        vec![
            swipe_action(icons::TRASH, "Delete")
                .destructive()
                .on_press(move |s: &mut S, _| s.items.retain(|x| *x != id)),
            swipe_action(icons::FLAG, "Flag").on_press(move |s: &mut S, _| s.log.push(format!("flag {id}"))),
        ]
    })
}

#[test]
fn swipe_actions_need_no_swipe() {
    let mut h = harness(items(100), |s, _| swipeable(s).el());
    let p = h.get("item 2").rect.center();
    h.right_click(p);
    h.settle();
    h.click_label("Flag");
    assert_eq!(h.state.log, ["flag 2"]);
    // The keyboard reaches them as well.
    h.click(h.get("item 3").rect.center());
    h.key(NamedKey::ContextMenu);
    h.settle();
    h.click_label("Delete");
    assert!(!h.state.items.contains(&3) && h.state.items.contains(&2));
    // A row's own menu comes first.
    let own = |s: &S, _: &ViewCx| {
        lazy_list(s.items.len(), |_: &S, i| list_row(format!("Item {i}")).context_menu(menu([menu_item("Rename")])))
            .swipe_actions(|_, _| vec![swipe_action(icons::TRASH, "Delete").on_press(|_: &mut S, _| {})])
            .el()
    };
    let mut h = harness(items(9), own);
    h.right_click(h.get("Item 2").rect.center());
    h.settle();
    assert!(h.exists("Rename") && !h.exists("Delete"));
}

#[test]
fn swiping_reveals_actions() {
    let mut h = harness(items(100), |s, _| swipeable(s).el());
    let p = row_of(&h, "item 2").rect.center();
    h.swipe(p, p - pt(100.0, 4.0), 0.4);
    h.settle();
    let r = row_of(&h, "item 2").rect;
    assert_eq!((r.x, r.y), (-148.0, 60.0), "it stays open");
    h.click(pt(300.0 - 110.0, r.center().y));
    assert_eq!(h.state.log, ["flag 2"]);
    assert_eq!(row_of(&h, "item 2").rect.x, 0.0, "it closes afterwards");
    // A click elsewhere only closes it.
    h.swipe(p, p - pt(100.0, 4.0), 0.4);
    h.settle();
    h.click(pt(20.0, 200.0));
    assert_eq!((h.state.log.len(), h.state.many.len()), (1, 0));
    assert_eq!(row_of(&h, "item 2").rect.x, 0.0);
    // All the way runs the first action.
    h.swipe(pt(290.0, p.y), pt(40.0, p.y), 0.3);
    h.settle();
    assert!(!h.state.items.contains(&2) && h.state.items.len() == 99);
    // Vertical gestures scroll as usual.
    h.swipe(pt(100.0, 200.0), pt(90.0, 100.0), 0.2);
    h.settle();
    assert!(h.state.list.visible().start > 0);
    assert!(rows(&h).iter().all(|r| r.rect.x == 0.0));
}

#[test]
fn a_press_is_not_for_a_row_that_only_begins_to_appear() {
    let mut h = harness(items(5), |s, _| list(s).selection(bind!(s.many)).el());
    h.settle();
    let third = h.get("item 2").rect.center();
    // Another thread adds a row in its place right before the press.
    h.update(|s| s.items.insert(2, 99));
    h.step(1.0 / 120.0);
    h.move_to(third);
    h.press();
    h.release();
    let chosen: Vec<_> = h.state.many.iter().map(|i| h.state.items[i]).collect();
    assert_eq!(chosen, [2]);
}

/// The title above a row stays where it is, and is not part of what was swiped.
#[test]
fn a_press_on_the_title_above_a_swiped_row_runs_none_of_its_actions() {
    let halves = |_: &S, i: usize| if i < 3 { "First" } else { "Second" }.to_string();
    let mut h = harness(items(6), move |s, _| swipeable(s).section_title(halves).el());
    h.settle();
    let (above, row) = (h.get("item 2").rect, h.get("item 3").rect);
    h.swipe(row.center(), row.center() - pt(100.0, 4.0), 0.4);
    h.settle();
    h.move_to(pt(285.0, above.bottom() + 12.0));
    h.press();
    h.release();
    assert!(h.state.log.is_empty() && h.state.items.len() == 6, "{:?}", h.state.log);
}

// ---- sections ----------------------------------------------------------------

#[test]
fn sections_group_rows_that_act_as_buttons() {
    let mut h = harness(S::default(), |s, _| {
        form((
            section(
                "Header",
                (
                    list_row("Name").detail("Value").chevron().on_press(|s: &mut S, _| s.loads += 1),
                    form_row("Control", button("Go").on_press(|s: &mut S, _| s.loads += 10)),
                    list_row("Choice").checked(s.flag).on_press(|s: &mut S, _| s.flag ^= true),
                ),
            )
            .footer("Footer"),
            section((), Vec::<El<S>>::new()),
        ))
        .el()
    });
    h.click_label("Name");
    h.click_label("Go");
    h.click_label("Choice");
    assert_eq!((h.state.loads, h.state.flag), (11, true));
    let name = h.get("Name");
    assert_eq!((name.role, name.value.as_deref()), (Role::Button, Some("Value")));
    assert_eq!(h.get("Control").role, Role::Group);
    assert_eq!(h.get("Choice").node.toggled(), Some(accesskit::Toggled::True));
    for name in ["Name", "Go", "Choice"] {
        h.key(NamedKey::Tab);
        assert_eq!(h.focused().unwrap().label, name);
    }
    let (header, footer) = (h.get("Header").rect, h.get("Footer").rect);
    assert!(header.bottom() < name.rect.y && footer.y > h.get("Choice").rect.bottom());
}

#[test]
fn rows_cope_with_little_space() {
    let long = "word ".repeat(40);
    let mut h = harness(S::default(), move |_, _| {
        let r = list_row(&long).subtitle(&long).detail(&long).icon_tile(icons::BELL, Color::BLACK).chevron();
        section(&*long, (r.trailing(button("Button")), list_row("").single_line())).el()
    });
    for w in [300.0, 120.0, 30.0, 0.0] {
        h.resize(w, 300.0);
        h.settle();
    }
}

// ---- tables ------------------------------------------------------------------

fn sample_table(app: &S) -> Table<S> {
    table(
        [
            table_column("Name", |app: &S, i| text(label(app, i)).single_line()).flex(2.0).min_width(100.0).sortable(),
            table_column("Twice", |app: &S, i| (app.items[i] * 2).to_string()).width(80.0).align(Align::End).sortable(),
            table_column("Half", |app: &S, i| (app.items[i] / 2).to_string()).fixed(),
        ],
        app.items.len(),
    )
    .label("Numbers")
    .sort(bind!(app.sort).and_then(|s, _| {
        s.items.sort();
        if s.sort.is_some_and(|s| s.descending) {
            s.items.reverse()
        }
    }))
    .selection(bind!(app.many))
    .row_key(|app: &S, i| app.items[i])
    .on_resize(|s, i, w, _| s.log.push(format!("{i}: {w}")))
}

#[test]
fn tables_sort_from_their_header() {
    let mut h = harness(items(500), |s, _| sample_table(s).el());
    assert_eq!(h.get("Name").node.sort_direction(), None);
    h.click_label("Name");
    assert_eq!(h.state.sort, Some(TableSort { column: 0, descending: false }));
    h.click_label("Name");
    assert_eq!(h.get("Name").node.sort_direction(), Some(accesskit::SortDirection::Descending));
    assert_eq!(top(&h, "item 499"), 30.0, "the first row is right below the header");
    h.click_label("Twice");
    assert_eq!(h.state.sort, Some(TableSort { column: 1, descending: false }));
    h.click_label("Half");
    assert_eq!(h.state.sort.unwrap().column, 1, "not sortable");
    // For the keyboard, the titles are one stop.
    let mut stops = Vec::new();
    for _ in 0..3 {
        h.key(NamedKey::Tab);
        stops.push(h.focused().unwrap().label);
    }
    assert_eq!(stops, ["Numbers", "Twice", "Numbers"], "at the column that the rows are sorted by");
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.focused().unwrap().label, "Twice", "the last one that can be sorted");
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::Space);
    assert_eq!(h.state.sort, Some(TableSort { column: 0, descending: false }));
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.focused().unwrap().label, "Numbers", "and down to the rows");
}

#[test]
fn tables_describe_their_cells() {
    let mut h = harness(items(500), |s, _| sample_table(s).el());
    let t = h.get("Numbers");
    let t = if t.role == Role::Table { t } else { h.nodes().into_iter().find(|n| n.role == Role::Table).unwrap() };
    assert_eq!((t.node.row_count(), t.node.column_count()), (Some(500), Some(3)));
    let r = row_of(&h, "item 4");
    assert_eq!((r.label.as_str(), r.node.row_index()), ("item 4, 8, 2", Some(4)));
    assert_eq!(h.get("Twice").node.column_index(), Some(1));
    h.click(row_of(&h, "item 4").rect.center());
    h.key_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    assert_eq!(selected(&h), [4, 5]);
    // Clicks on the header do not reach the rows below it.
    h.wheel(pt(100.0, 100.0), -100.0);
    h.click(pt(290.0, 15.0));
    assert_eq!(selected(&h), [4, 5]);
}

#[test]
fn columns_are_resized_and_scroll_sideways_when_they_do_not_fit() {
    let mut h = harness(items(500), |s, _| sample_table(s).el());
    let edge = |h: &Harness<S>, l: &str| h.get(l).rect.right();
    let w = h.get("Name").rect.w;
    let e = edge(&h, "Name");
    h.drag(pt(e, 15.0), pt(e - 30.0, 15.0));
    assert_eq!(h.get("Name").rect.w, w - 30.0);
    assert_eq!(h.state.log, [format!("0: {}", w - 30.0)]);
    h.drag(pt(e - 30.0, 15.0), pt(-500.0, 15.0));
    assert_eq!(h.get("Name").rect.w, 100.0, "never below the minimum");
    let e = edge(&h, "Name");
    h.double_click(pt(e, 15.0));
    assert_eq!(h.get("Name").rect.w, w, "a double click goes back");
    // The width that the user chose survives changes elsewhere.
    let e = edge(&h, "Twice");
    h.drag(pt(e, 15.0), pt(e + 200.0, 15.0));
    assert_eq!(h.get("Twice").rect.w, 280.0);
    h.click(row_of(&h, "item 1").rect.center());
    let cell = |h: &Harness<S>| h.get("item 3").rect.x;
    assert_eq!((h.get("Twice").rect.w, cell(&h)), (280.0, 14.0));
    // Now it is too wide: header and rows scroll sideways together.
    let x = h.get("Name").rect.x;
    h.move_to(pt(100.0, 100.0));
    h.input(Input::Wheel { delta: pt(-50.0, 0.0), precise: true, phase: WheelPhase::Moved });
    h.settle();
    assert_eq!((h.get("Name").rect.x, cell(&h)), (x - 50.0, 14.0 - 50.0));
    // The keyboard and assistive technology can resize as well.
    go_to_title(&mut h, "Twice");
    h.key_with(NamedKey::ArrowLeft, Modifiers::SHIFT);
    assert_eq!(h.get("Twice").rect.w, 264.0);
}

/// The Tab key goes to the titles, and the arrow keys from one to the next.
fn go_to_title(h: &mut Harness<S>, title: &str) {
    while h.focused().is_none_or(|f| f.role != Role::ColumnHeader) {
        h.key(NamedKey::Tab);
    }
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::ArrowLeft);
    for _ in 0..2 {
        if h.focused().unwrap().label != title {
            h.key(NamedKey::ArrowRight);
        }
    }
    assert_eq!(h.focused().unwrap().label, title);
}

fn movable_table(app: &S) -> El<S> {
    sample_table(app).order(bind!(app.order)).el()
}
/// The titles of the columns from left to right, and where they begin.
fn shown_columns(h: &Harness<S>) -> Vec<(String, f32)> {
    let mut heads: Vec<_> = h.nodes().into_iter().filter(|n| n.role == Role::ColumnHeader).collect();
    heads.sort_by_key(|n| n.node.column_index());
    heads.into_iter().map(|n| (n.label, n.rect.x)).collect()
}
fn titles_in_order(h: &Harness<S>) -> Vec<String> {
    shown_columns(h).into_iter().map(|c| c.0).collect()
}

#[test]
fn columns_are_moved_by_dragging_their_titles() {
    let mut h = harness(items(500), |s, _| movable_table(s));
    let before = shown_columns(&h);
    let (from, w) = (h.get("Name").rect.center(), h.get("Name").rect.w);
    h.move_to(from);
    h.press();
    h.move_to(from + pt(3.0, 0.0));
    assert_eq!(h.get("Name").rect.center(), from, "it could still be a click");
    // The title stays under the pointer, and the others make way softly.
    let mut last = h.get("Twice").rect.x;
    for i in 1..=30 {
        h.move_to(from + pt(3.0 + 2.0 * i as f32, 0.0));
        assert!((h.get("Name").rect.center().x - from.x - 3.0 - 2.0 * i as f32).abs() < 0.6);
        let now = h.get("Twice").rect.x;
        assert!(now <= last && last - now < 40.0, "{last} {now}");
        last = now;
    }
    assert!(h.state.order.is_empty(), "the app hears of it at the end");
    h.release();
    h.settle();
    assert_eq!((h.state.order.as_slice(), h.state.sort), (&[1, 0, 2][..], None));
    assert_eq!(shown_columns(&h), [("Twice".into(), 6.0), ("Name".into(), 86.0), before[2].clone()]);
    // Cells are below their title, and are read in the order in which they are seen.
    let r = row_of(&h, "8");
    assert_eq!((h.get("item 4").rect.x, r.label.as_str()), (94.0, "8, item 4, 2"));

    // Everything else goes on with the same columns.
    h.click_label("Twice");
    assert_eq!(h.state.sort, Some(TableSort { column: 1, descending: false }));
    assert!(h.get("Twice").node.sort_direction().is_some());
    let e = h.get("Name").rect.right();
    h.drag(pt(e, 15.0), pt(e - 20.0, 15.0));
    assert_eq!(h.state.log, [format!("0: {}", w - 20.0)]);
    h.update(|s| s.order = vec![2, 0]);
    h.settle();
    assert_eq!(titles_in_order(&h), ["Half", "Name", "Twice"]);
    assert_eq!(h.get("Name").rect.w, w - 20.0, "it keeps its width");

    // With the keyboard, and the focus goes along.
    go_to_title(&mut h, "Name");
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    h.key_with(NamedKey::ArrowLeft, alt);
    h.key_with(NamedKey::ArrowLeft, alt);
    h.settle();
    assert_eq!((h.state.order.as_slice(), h.focused().unwrap().label.as_str()), (&[0, 2, 1][..], "Name"));
}

#[test]
fn columns_are_moved_by_finger_and_across_a_wide_table() {
    let mut h = harness(S { order: vec![9, 0, 0], ..items(50) }, |s, _| {
        let columns = (0..8).map(|c| table_column(format!("C{c}"), move |_: &S, i| format!("{c} {i}")).width(90.0));
        table(columns, s.items.len()).order(bind!(s.order)).el()
    });
    let c0 = h.get("C0").rect.center();
    // A finger that moves at once does not pick it up.
    h.swipe(c0, c0 + pt(120.0, 0.0), 0.2);
    h.settle();
    assert_eq!(h.state.order, [9, 0, 0]);
    h.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: c0 });
    h.run(0.5);
    h.input(Input::Touch { id: 1, phase: TouchPhase::Move, pos: pt(290.0, 15.0) });
    // At the edge, the table scrolls on beneath it.
    h.run(3.0);
    h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: pt(290.0, 15.0) });
    h.settle();
    assert_eq!(h.state.order, [1, 2, 3, 4, 5, 6, 7, 0]);
    let r = h.get("C0").rect;
    assert!(r.right() <= 300.0 && (r.x + 8.0 - h.get("0 3").rect.x).abs() < 0.6, "{r:?}");

    // A touch that the system takes away puts the title back.
    let c7 = h.get("C7").rect.center();
    h.input(Input::Touch { id: 2, phase: TouchPhase::Down, pos: c7 });
    h.run(0.5);
    h.input(Input::Touch { id: 2, phase: TouchPhase::Move, pos: c7 - pt(150.0, 0.0) });
    h.run(0.3);
    assert_ne!(titles_in_order(&h)[6], "C7");
    h.input(Input::Touch { id: 2, phase: TouchPhase::Cancel, pos: c7 });
    h.settle();
    assert_eq!((h.state.order[7], titles_in_order(&h)[6].as_str()), (0, "C7"));
}

#[test]
fn a_column_on_the_move_looks_right() {
    for (name, dark, rtl) in [("column_moved", false, false), ("column_moved_dark_rtl", true, true)] {
        let s = S { sort: Some(TableSort::default()), many: Selection::from_iter([2]), ..items(60) };
        let mut h =
            Harness::with_size(s, 420.0, 260.0, |s: &S, _: &ViewCx| sample_table(s).order(bind!(s.order)).zebra().el());
        h.settings(Settings {
            appearance: Some(if dark { Appearance::Dark } else { Appearance::Light }),
            direction: rtl.then_some(LayoutDirection::RightToLeft),
            ..Default::default()
        });
        h.wheel(pt(100.0, 150.0), -50.0);
        h.settle();
        let at = h.get("Name").rect.center();
        h.move_to(at);
        h.press();
        for i in 1..=12 {
            h.move_to(at + pt(if rtl { -9.0 } else { 9.0 } * i as f32, 0.0));
            h.step(1.0 / 60.0);
        }
        h.screenshot(name);
        h.release();
        h.settle();
        assert_eq!(h.state.order, [1, 0, 2]);
        h.screenshot(&format!("{name}_after"));
    }
}

#[test]
fn a_double_click_makes_a_column_as_wide_as_its_content() {
    let long = "a name that is much longer than its column";
    let mut h = harness(items(500), move |s, _| {
        let name = move |_: &S, i: usize| text(if i == 2 { long } else { "short" }).single_line();
        let wide = |_: &S, _: usize| text("x").fill_width();
        let columns = [table_column("Name", name).width(80.0), table_column("Fill", wide).width(100.0)];
        table(columns, s.items.len()).on_resize(|s, i, w, _| s.log.push(format!("{i} {w}"))).el()
    });
    let width = |h: &Harness<S>, l: &str| h.get(l).rect.w;
    let edge = |h: &Harness<S>, l: &str| pt(h.get(l).rect.right(), 15.0);
    h.double_click(edge(&h, "Name"));
    let w = width(&h, "Name");
    // On one line now, with all of its letters.
    assert_eq!((h.get(long).rect.w, w > 200.0), (w - 16.0, true));
    assert_eq!(h.state.log, [format!("0 {w}")]);
    h.double_click(edge(&h, "Name"));
    assert_eq!(width(&h, "Name"), 80.0, "and back");
    assert_eq!(h.state.log.last().unwrap(), "0 80", "which the app is told as well");
    h.double_click(edge(&h, "Fill"));
    let w = width(&h, "Fill");
    assert!((30.0..70.0).contains(&w), "no more than the title needs, not {w}");
}

#[test]
fn odd_tables_do_not_panic() {
    let mut h = harness(items(5), |s, _| table(Vec::<TableColumn<S>>::new(), s.items.len()).el());
    h.resize(0.0, 0.0);
    let mut h = harness(items(0), |s, _| sample_table(s).zebra().el());
    h.resize(10.0, 10.0);
    h.settle();
}

#[test]
fn a_table_on_glass_does_not_add_glass() {
    let glasses = |on_glass: bool| {
        let mut h = harness(items(500), move |s, _| {
            let t = sample_table(s).el();
            if on_glass { t.decor(Decor::new(20.0).glass(GlassKind::Panel)) } else { t }
        });
        h.wheel(pt(50.0, 100.0), -100.0);
        h.settle();
        h.render();
        h.stats().glasses
    };
    assert_eq!((glasses(false), glasses(true)), (1, 1), "the header is glass, or the panel around it is");
}

// ---- trees -------------------------------------------------------------------

/// Numbers whose children have one more digit: 1 contains 11, 12, 13.
fn tree(_: &S) -> Outline<S, u32> {
    outline(
        [1, 2],
        |_: &S, n| if *n < 1000 { (1..4).map(|d| n * 10 + d).collect() } else { vec![] },
        |_: &S, n| text(format!("n{n}")),
    )
}
fn names(h: &Harness<S>) -> Vec<String> {
    rows(h).into_iter().map(|r| r.label).collect()
}

#[test]
fn typing_gets_to_a_row() {
    const NAMES: [&str; 6] = ["Ada", "New Delhi", "new York", "Nina", "Émile", "Bob"];
    let mut h = harness(items(6), |s, _| {
        lazy_list(6, |_: &S, i| text(NAMES[i]).height(30.0))
            .selection(bind!(s.one))
            .type_to_select(|_, i| NAMES[i].to_owned())
            .on_activate(|s: &mut S, i, _| s.opened.push(i))
            .el()
    });
    h.click_label("Bob");
    let typed = |h: &mut Harness<S>, t: &str| {
        h.type_text(t);
        let one = h.state.one.map(|i| NAMES[i]);
        h.run(1.5);
        one
    };
    assert_eq!(typed(&mut h, "é"), Some("Émile"));
    assert_eq!(typed(&mut h, "n"), Some("New Delhi"));
    assert_eq!(typed(&mut h, "NN"), Some("Nina"), "one letter goes through all of them");
    h.state.opened.clear();
    assert_eq!(typed(&mut h, "new y"), Some("new York"));
    assert!(h.state.opened.is_empty(), "a space within a name is only that");
    assert_eq!(typed(&mut h, "x"), Some("new York"));
    h.type_text(" ");
    assert_eq!(h.state.opened, [2]);

    let mut h = harness(S { open: HashSet::from([1]), ..S::default() }, |s, _| {
        tree(s).expanded(bind!(s.open)).selection(bind!(s.picked)).type_to_select(|_, n| format!("n{n}")).el()
    });
    h.click_label("n1");
    h.type_text("n13");
    assert_eq!(h.state.picked, Some(13));
}

#[test]
fn trees_open_and_close_with_pointer_and_keys() {
    let mut h = harness(S::default(), |s, _| tree(s).expanded(bind!(s.open)).selection(bind!(s.picked)).el());
    assert_eq!(names(&h), ["n1", "n2"]);
    h.click_label("Expand");
    assert_eq!(names(&h), ["n1", "n11", "n12", "n13", "n2"]);
    assert_eq!(h.state.picked, None, "the chevron does not select");
    h.click_label("n12");
    assert_eq!(h.state.picked, Some(12));
    h.key(NamedKey::ArrowRight);
    assert!(h.state.open.contains(&12));
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.state.picked, Some(121), "to the first child");
    let n = rows(&h).into_iter().find(|r| r.label == "n122").unwrap().node;
    assert_eq!((n.level(), n.position_in_set(), n.size_of_set()), (Some(3), Some(1), Some(3)));
    assert_eq!(n.is_expanded(), Some(false));
    h.key(NamedKey::ArrowLeft);
    assert_eq!(h.state.picked, Some(12), "to the parent");
    h.key(NamedKey::ArrowLeft);
    assert!(!h.state.open.contains(&12));
    h.key(NamedKey::ArrowUp);
    h.key(NamedKey::ArrowUp);
    h.key(NamedKey::ArrowLeft);
    assert_eq!(names(&h), ["n1", "n2"]);
    h.settle();
    // Enter and a double click open branches too.
    h.key(NamedKey::Enter);
    assert_eq!(names(&h).len(), 5);
    h.settle();
    h.double_click(h.get("n2").rect.center());
    assert_eq!(names(&h).len(), 8);
}

#[test]
fn trees_remember_by_themselves_and_end_loops() {
    let mut h = harness(S::default(), |s, _| tree(s).el());
    h.click_label("Expand");
    assert_eq!(names(&h).len(), 5);
    h.input(Input::WindowActive(true));
    assert_eq!(names(&h).len(), 5);
    // An item that contains itself.
    let mut h = harness(S { open: HashSet::from([7]), ..S::default() }, |s, _| {
        outline([7u32], |_: &S, n| vec![*n], |_: &S, n| n.to_string()).expanded(bind!(s.open)).el()
    });
    h.settle();
    h.wheel(pt(50.0, 50.0), -1.0e6);
}

#[test]
fn disclosures_reveal_content_smoothly() {
    let mut h = harness(S::default(), |s, _| {
        column((disclosure("More", bind!(s.flag), button("Inside").height(100.0)), text("below").access_label("below")))
            .gap(0.0)
            .el()
    });
    let y = |h: &Harness<S>| h.get("below").rect.y;
    let closed = y(&h);
    assert!(!h.exists("Inside"));
    assert_eq!(h.get("More").node.is_expanded(), Some(false));
    let p = h.get("More").rect.center();
    h.move_to(p);
    h.press();
    h.release();
    h.run(0.1);
    assert!(y(&h) > closed && y(&h) < closed + 100.0);
    h.settle();
    assert_eq!(y(&h), closed + 100.0);
    h.key(NamedKey::ArrowLeft);
    assert!(h.state.flag, "it is not focused by a click");
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowLeft);
    assert!(h.exists("Inside"), "still visible while it closes");
    h.settle();
    assert!(!h.exists("Inside") && y(&h) == closed);
}

// ---- cost and looks ----------------------------------------------------------

/// Run with `--nocapture` to see the numbers.
#[test]
fn frames_stay_cheap_with_a_million_rows() {
    let measure = |name: &str, h: &mut Harness<S>, n: usize, f: &mut dyn FnMut(&mut Harness<S>, usize)| {
        let t = std::time::Instant::now();
        (0..n).for_each(|i| f(h, i));
        let us = t.elapsed().as_micros() as f64 / n as f64;
        println!("{name}: {us:.0} us per frame");
        // Generous, for debug builds on busy machines.
        assert!(us < 50_000.0, "{name} takes {us} us");
    };
    for (name, table) in [("list", false), ("table", true), ("list by key", false)] {
        let mut h = Harness::with_size(items(1_000_000), 800.0, 600.0, move |s, _| {
            if name == "list by key" {
                return by_key(s).el();
            }
            if table {
                return sample_table(s).handle(&s.list).el();
            }
            lazy_list(s.items.len(), |app: &S, i| list_row(label(app, i)).subtitle("Subtitle").icon(icons::FILE))
                .selection(bind!(s.many))
                .handle(&s.list)
                .el()
        });
        h.state.list.jump_to(500_000);
        h.input(Input::WindowActive(true));
        h.move_to(pt(100.0, 100.0));
        h.settle();
        measure(&format!("{name}, at rest"), &mut h, 200, &mut |h, _| h.frame());
        let wheel = |dy| Input::Wheel { delta: pt(0.0, dy), precise: true, phase: WheelPhase::Moved };
        measure(&format!("{name}, scrolling 20 px"), &mut h, 200, &mut |h, _| h.input(wheel(-20.0)));
        measure(&format!("{name}, scrolling 500 px"), &mut h, 200, &mut |h, _| h.input(wheel(-500.0)));
        measure(&format!("{name}, jumping"), &mut h, 100, &mut |h, i| {
            h.state.list.jump_to(i * 7919);
            h.input(Input::WindowActive(true));
        });
        // The list, or a title of the table before it.
        while h.focused().is_none_or(|f| f.role == Role::ColumnHeader) {
            h.key(NamedKey::Tab);
        }
        measure(&format!("{name}, selecting"), &mut h, 100, &mut |h, _| h.key(NamedKey::ArrowDown));
        if name == "list by key" {
            // A set of a million keys has to be made, which takes a moment, but only once.
            let t = std::time::Instant::now();
            h.shortcut("cmd+a");
            println!("selecting a million keys: {:?}", t.elapsed());
            assert_eq!(h.state.keys.len(), 1_000_000);
            measure("scrolling with a million keys", &mut h, 50, &mut |h, _| h.input(wheel(-20.0)));
            measure("rebuilding with a million keys", &mut h, 5, &mut |h, _| h.input(Input::WindowActive(true)));
        }
    }
}

#[test]
fn the_example_works() {
    let mut h = Harness::with_size(Files::default(), 860.0, 560.0, example::view);
    h.click_label("Pictures");
    assert_eq!(h.state.files.len(), 1200);
    h.click_label("Size");
    h.shortcut("cmd+a");
    assert!(h.exists("1,200 files"), "focus is still in the sidebar");
    h.click(pt(500.0, 200.0));
    h.key(NamedKey::Delete);
    assert!(h.exists("1 of 1,199 files selected"), "the next one, for what comes now");
    for page in ["List", "Options", "Table"] {
        h.click_label(page);
    }
    h.click_label("Archive");
    assert_eq!(h.state.files.len(), 1_000_000);
    h.resize(300.0, 200.0);
    h.settle();
}

/// Pictures for people to look at.
#[test]
fn looks() {
    let mods = |m| Input::Modifiers(m);
    for dark in [false, true] {
        let n = if dark { "dark" } else { "light" };
        let mut h = Harness::with_size(Files::default(), 860.0, 560.0, example::view).scale(2.0);
        if dark {
            h = h.dark();
        }
        h.state.show(2);
        h.click_label("Size");
        h.click(pt(400.0, 200.0));
        h.key_with(NamedKey::ArrowDown, Modifiers::SHIFT);
        h.input(mods(Modifiers::COMMAND));
        h.click(pt(400.0, 320.0));
        h.input(mods(Modifiers::NONE));
        h.wheel(pt(400.0, 300.0), -49.0);
        h.move_to(pt(300.0, 80.0));
        h.settle();
        h.screenshot(&format!("table-{n}"));

        h.state.zebra = true;
        h.click_label("Expand");
        h.click(h.get("Letters").rect.center());
        h.run(0.1);
        h.screenshot(&format!("zebra-{n}"));

        h.click_label("List");
        h.swipe(pt(700.0, 320.0), pt(560.0, 320.0), 0.3);
        h.settle();
        h.screenshot(&format!("swipe-{n}"));
        h.click(pt(500.0, 200.0));
        h.click(pt(500.0, 200.0));
        h.move_to(pt(500.0, 250.0));
        h.press();
        h.move_to(pt(500.0, 260.0));
        h.move_to(pt(500.0, 330.0));
        h.run(0.12);
        h.screenshot(&format!("drag-{n}"));
        h.release();
        h.settle();
        h.click_label("Options");
        h.click_label("More");
        h.move_to(h.get("Alternating rows").rect.center());
        h.press();
        h.run(0.2);
        h.screenshot(&format!("options-{n}"));
    }
}

// ---- sections ----------------------------------------------------------------

/// Ten rows for each letter.
fn letter(app: &S, i: usize) -> String {
    char::from(b'A' + (app.items[i] / 10) as u8).into()
}
fn people(app: &S) -> LazyList<S> {
    list(app).section_title(letter).selection(bind!(app.many))
}
/// Where the titles of sections are drawn, which are quieter than the rows.
fn titles(h: &Harness<S>) -> Vec<f32> {
    let quiet = Theme::light().colors.secondary_label;
    let drawn = h.drawn().into_iter().filter(|d| d.kind == "text" && d.color == quiet);
    let mut all: Vec<_> = drawn.map(|d| d.rect.y).collect();
    all.sort_by(f32::total_cmp);
    all
}

#[test]
fn titles_stand_above_sections_and_stay_at_the_top() {
    let mut h = harness(items(100), |s, _| people(s).el());
    assert_eq!((top(&h, "item 0"), top(&h, "item 9")), (32.0, 302.0));
    let rest = titles(&h);
    assert_eq!(rest.len(), 1);
    let rest = rest[0];
    h.wheel(pt(50.0, 100.0), -100.0);
    h.settle();
    assert_eq!((top(&h, "item 3"), titles(&h)), (22.0, vec![rest, rest + 232.0]), "it stays");
    h.wheel(pt(50.0, 100.0), -22.0);
    h.settle();
    assert_eq!((top(&h, "item 3"), titles(&h)), (0.0, vec![rest, rest + 210.0]), "between two rows too");
    // The next one takes its place.
    h.wheel(pt(50.0, 100.0), -200.0);
    h.settle();
    assert_eq!(top(&h, "item 10"), 42.0);
    assert_eq!(titles(&h), [rest - 22.0, rest + 10.0]);
    h.wheel(pt(50.0, 100.0), -30.0);
    h.settle();
    assert_eq!(titles(&h), [rest]);
    // Neither a title nor what it covers can be pressed.
    h.click(pt(50.0, 10.0));
    assert!(selected(&h).is_empty());
    h.click(row_of(&h, "item 12").rect.center());
    assert_eq!(selected(&h), [12]);
}

#[test]
fn rows_are_shown_clear_of_the_title_that_stays() {
    let mut h = harness(items(260), |s, _| people(s).el());
    h.state.list.jump_to(105);
    h.resize(300.0, 301.0);
    h.settle();
    assert_eq!(top(&h, "item 105"), 32.0);
    h.click(row_of(&h, "item 105").rect.center());
    h.key(NamedKey::ArrowUp);
    h.settle();
    assert_eq!((selected(&h), top(&h, "item 104")), (vec![104], 32.0));
    h.state.list.jump_to(110);
    h.resize(300.0, 300.0);
    h.settle();
    assert_eq!(top(&h, "item 110"), 32.0, "below its own title");
    // Data that changes above does not move what is visible, and titles follow.
    h.update(|s| drop(s.items.drain(0..20)));
    h.settle();
    assert_eq!((top(&h, "item 110"), titles(&h).len()), (32.0, 1));
}

#[test]
fn a_row_can_be_dragged_out_of_its_section() {
    let mut h = harness(items(30), |s, _| people(s).on_reorder(|s, r, _| r.apply(&mut s.items)).el());
    // The first one of a section leaves the title behind.
    let (a, b) = (row_of(&h, "item 0").rect.center(), row_of(&h, "item 2").rect.center());
    h.move_to(a);
    h.press();
    for i in 1..=20 {
        h.move_to(a.lerp(b, i as f32 / 20.0));
        h.step(0.016);
    }
    h.run(0.5);
    let y = titles(&h);
    assert!(y.len() == 1 && y[0] < 32.0, "{y:?}");
    assert_eq!(top(&h, "item 1"), 32.0, "the next one is below it");
    h.release();
    h.settle();
    assert_eq!(h.state.items[..4], [1, 2, 0, 3]);
    assert_eq!((top(&h, "item 1"), top(&h, "item 0")), (32.0, 92.0));
}

#[test]
fn sections_look_right() {
    let names = ["Ada", "Alan", "Anita", "Barbara", "Bjarne", "Claude", "Dennis", "Donald", "Edsger", "Grace", "Hedy"];
    let view = move |s: &S, _: &ViewCx| {
        let rows = lazy_list(s.items.len(), move |_: &S, i| list_row(names[i / 3 % 11]).subtitle("Mathematics"))
            .selection(bind!(s.one))
            .separators()
            .section_title(move |_, i| names[i / 3 % 11][..1].into());
        if s.flag { rows.fill().glass(20.0) } else { list_page("People", rows).el() }
    };
    for (name, dark, rtl, flag, by) in [
        ("sections", false, false, false, 0.0),
        ("sections_scrolled", false, false, false, -230.0),
        ("sections_dark_rtl", true, true, false, -230.0),
        ("sections_glass", false, false, true, -120.0),
    ] {
        let mut s = items(33);
        (s.flag, s.one) = (flag, Some(4));
        let mut h = Harness::with_size(s, 340.0, 480.0, view);
        h.settings(Settings {
            appearance: Some(if dark { Appearance::Dark } else { Appearance::Light }),
            direction: rtl.then_some(LayoutDirection::RightToLeft),
            ..Default::default()
        });
        h.wheel(pt(170.0, 300.0), by);
        h.settle();
        h.screenshot(name);
    }
}

// ---- conversations -----------------------------------------------------------

/// Messages of different heights. New ones come at the end and older ones at the start.
fn chat(s: &S) -> LazyList<S> {
    lazy_list(s.items.len(), |s: &S, i| text(label(s, i)).height(tall(s.items[i] as usize) + s.loads as f32))
        .row_key(|s: &S, i| s.items[i])
        .handle(&s.list)
        .starts_at_end()
}
fn bottom(h: &Harness<S>, label: &str) -> f32 {
    row_of(h, label).rect.bottom()
}

#[test]
fn a_conversation_starts_at_its_end_and_follows_it() {
    let mut h = harness(S { items: (1000..1500).collect(), ..S::default() }, |s, _| chat(s).el());
    assert_eq!(bottom(&h, "item 1499"), 300.0, "in the first frame");
    // New messages slide in, even if the next one arrives while the last one still moves.
    let before = top(&h, "item 1499");
    for n in 1500..1504 {
        h.update(|s| s.items.push(n));
        h.run(0.1);
    }
    let now = rows(&h).last().unwrap().rect.bottom();
    assert!(now > 300.0 && top(&h, "item 1501") < before + 200.0, "it moves softly");
    h.settle();
    assert_eq!(bottom(&h, "item 1503"), 300.0);
    // The last message grows, the window shrinks and comes back.
    h.update(|s| s.loads = 9);
    h.settle();
    assert_eq!(bottom(&h, "item 1503"), 300.0);
    for height in [180.0, 300.0] {
        h.resize(300.0, height);
        assert_eq!(bottom(&h, "item 1503"), height);
    }
    // The way to another row is not interrupted.
    h.state.list.scroll_to(490);
    for _ in 0..20 {
        h.update(|_| {});
        h.step(0.016);
    }
    h.settle();
    h.update(|_| {});
    h.settle();
    assert_eq!(top(&h, "item 1490"), 0.0);
    h.state.list.scroll_to(503);
    h.update(|_| {});
    h.settle();
    assert_eq!(bottom(&h, "item 1503"), 300.0);
    // Someone who reads further up is left alone.
    h.wheel(pt(50.0, 100.0), 400.0);
    h.settle();
    let seen = rows(&h)[3].clone();
    h.update(|s| s.items.push(1504));
    h.settle();
    assert_eq!(top(&h, &seen.label), seen.rect.y);
}

#[test]
fn whoever_reads_a_long_message_to_its_end_stays_there() {
    let mut h = harness(S { items: (0..40).collect(), ..S::default() }, |s, _| {
        let height = move |s: &S, i: usize| if i < 40 { 40.0 } else { 500.0 + s.loads as f32 };
        let row = move |s: &S, i| text(label(s, i)).height(height(s, i));
        lazy_list(s.items.len(), row).row_key(|s: &S, i| s.items[i]).handle(&s.list).starts_at_end().el()
    });
    h.settle();
    h.update(|s| s.items.push(40));
    h.settle();
    assert_eq!(top(&h, "item 40"), 0.0, "it is read from its beginning");
    h.wheel(pt(50.0, 100.0), -900.0);
    h.settle();
    assert_eq!(bottom(&h, "item 40"), 300.0);
    h.update(|s| s.loads = 30);
    h.settle();
    assert_eq!(bottom(&h, "item 40"), 300.0);
}

#[test]
fn older_messages_do_not_move_what_is_visible() {
    let mut h = harness(S { items: (1000..1040).collect(), ..S::default() }, |s, _| {
        chat(s)
            .on_start_reached(|s, _| {
                let first = s.items[0];
                s.opened.push(first as usize);
                s.items.splice(0..0, first.saturating_sub(20).max(900)..first);
            })
            .el()
    });
    h.settle();
    assert!(h.state.opened.is_empty());
    // A long pull upwards passes several loads without a jump.
    h.move_to(pt(50.0, 150.0));
    h.input(Input::Wheel { delta: Point::ZERO, precise: true, phase: WheelPhase::Began });
    for _ in 0..250 {
        let before = rows(&h);
        h.input(Input::Wheel { delta: pt(0.0, 11.0), precise: true, phase: WheelPhase::Moved });
        h.step(1.0 / 60.0);
        let after = rows(&h);
        let way: Vec<f32> =
            before.iter().filter_map(|b| Some(after.iter().find(|a| a.label == b.label)?.rect.y - b.rect.y)).collect();
        assert!(!way.is_empty() && way.iter().all(|d| (d - 11.0).abs() < 1.1), "{way:?}");
    }
    assert!(h.state.opened.len() >= 2, "{:?}", h.state.opened);
    // At the very top as well, where there is nothing to scroll into.
    h.state.list.jump_to(0);
    h.input(Input::WindowActive(true));
    let first = rows(&h)[0].clone();
    h.update(|s| s.items.splice(0..0, 100..120).count());
    assert_eq!(top(&h, &first.label), first.rect.y);
}

#[test]
fn the_menu_of_a_file_is_about_that_file() {
    let mut h = Harness::with_size(Files::default(), 860.0, 560.0, example::view);
    h.click_label("Documents");
    let names: Vec<_> = h.state.files[..4].iter().map(|f| f.name()).collect();
    let delete = |h: &mut Harness<Files>, name: &str| {
        h.right_click(h.get(name).rect.center());
        h.settle();
        h.click_label("Delete");
        h.settle();
    };
    h.click_label(&names[0]);
    delete(&mut h, &names[1]);
    assert!(h.exists(&names[0]) && !h.exists(&names[1]), "whatever else is selected");
    // Or about all that are selected, if it is one of them.
    h.click_label(&names[0]);
    h.key_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    delete(&mut h, &names[2]);
    assert!(!h.exists(&names[0]) && !h.exists(&names[2]) && h.exists(&names[3]));
}

#[test]
fn a_file_is_renamed_in_its_row() {
    let mut h = Harness::with_size(Files::default(), 860.0, 560.0, example::view).scale(2.0);
    h.click_label("Documents");
    let name = h.state.files[1].name();
    h.click_label(&name);
    let below = h.state.files[2].name();
    let y = h.get(&below).rect.y;
    h.key(NamedKey::F2);
    h.settle();
    assert_eq!(h.get(&below).rect.y, y, "the rows below stay where they are");
    assert_eq!(h.focused().unwrap().label, "New name");
    h.screenshot("files-rename");
    // The ending is not selected.
    h.type_text("Lighthouse at the end of a very long and stormy winter day");
    h.key(NamedKey::Enter);
    h.settle();
    h.screenshot("files-renamed");
    let ending = name.rsplit_once('.').unwrap().1;
    let new = format!("Lighthouse at the end of a very long and stormy winter day.{ending}");
    assert_eq!(h.state.files[1].name(), new);
    assert_eq!(h.focused().unwrap().label, "Files", "the arrow keys go on in the table");
    // Escape takes it back.
    h.key(NamedKey::F2);
    h.type_text("no");
    h.key(NamedKey::Escape);
    assert_eq!(h.state.files[1].name(), new);
    assert_eq!(h.focused().unwrap().label, "Files");
}

#[test]
fn fields_of_a_form_line_up() {
    #[derive(Clone, Default)]
    struct Form(String, u8, f32);
    let view = |app: &Form, _: &ViewCx| {
        let sizes = ["Extra small", "Small", "Medium", "Large", "Extra large"];
        let sizes = (0u8..).zip(sizes);
        let rows = (
            form_row("Name", text_field(bind!(app.0)).label("Field 1")),
            form_row("Email address", text_field(bind!(app.0)).label("Field 2")),
            form_row("What people should call you", text_field(bind!(app.0)).label("Field 3")),
            form_row("Volume", slider(0.0..=1.0, bind!(app.2)).label("Field 4")),
            form_row("Code", text_field(bind!(app.0)).label("Short").width(80.0)),
            form_row("Size", segmented(sizes, bind!(app.1)).label("Sizes")),
        );
        form(section("Person", rows)).el()
    };
    for w in [700.0, 560.0, 340.0] {
        let mut h = Harness::with_size(Form::default(), w, 480.0, view).scale(2.0);
        h.settle();
        h.screenshot(&format!("form-fields-{w}"));
        let at = |l: &str| h.get(l).rect;
        for i in 2..=4 {
            assert_eq!((at(&format!("Field {i}")).x, at(&format!("Field {i}")).w), (at("Field 1").x, at("Field 1").w));
        }
        assert_eq!((at("Short").w, at("Short").right()), (80.0, at("Field 1").right()));
        assert!(w > 600.0 || at("Sizes").w > at("Field 1").w, "what is only wide keeps its room");
    }
}

/// All rows between the dragged one and those on screen exist, which must not be thousands.
#[test]
fn a_row_that_is_dragged_stays_behind_when_the_list_jumps_far_away() {
    for by_key in [true, false] {
        let mut h = Harness::with_size(items(300_000), 300.0, 400.0, |app: &S, _: &ViewCx| {
            list(app).selection(bind!(app.many)).on_reorder(|app, r, _| r.apply(&mut app.items)).handle(&app.list)
        });
        h.move_to(pt(100.0, 45.0));
        h.press();
        h.move_to(pt(100.0, 70.0));
        h.frame();
        h.work();
        if by_key {
            h.key(NamedKey::End);
        } else {
            h.update(|app| app.list.jump_to(250_000));
        }
        h.run(0.5);
        let built = h.work().built;
        assert!(built < 10_000, "{built} elements were built");
        h.release();
        h.settle();
        assert!(h.state.items.is_sorted(), "nothing has moved");
        assert!(h.state.list.visible().start > 200_000);
    }
}
