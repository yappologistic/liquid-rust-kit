//! Grids for thousands of cells.

use liquid_rust::accesskit::Role;
use liquid_rust::*;

#[derive(Default)]
struct S {
    items: Vec<usize>,
    many: Selection,
    one: Option<usize>,
    list: ListHandle,
    opened: Vec<usize>,
    /// Cells of a section, or none.
    section: usize,
}
fn items(n: usize) -> S {
    S { items: (0..n).collect(), ..S::default() }
}
fn grid_of(app: &S) -> LazyList<S> {
    let g = lazy_grid(90.0, 10.0, app.items.len(), |app: &S, i| text(format!("cell {}", app.items[i])).height(40.0))
        .row_key(|app: &S, i| app.items[i])
        .handle(&app.list);
    let part = app.section;
    if part == 0 { g } else { g.section_title(move |app, i| format!("part {}", app.items[i] / part)) }
}
/// With room for four cells of 100, unless it is made wider or narrower.
fn harness(s: S, view: impl Fn(&S) -> LazyList<S> + 'static) -> Harness<S> {
    Harness::with_size(s, 430.0, 300.0, move |s, _| view(s))
}
fn cells(h: &Harness<S>) -> Vec<(usize, Rect)> {
    let all = h.nodes().into_iter().filter(|n| n.role == Role::ListItem);
    all.map(|n| (n.node.position_in_set().unwrap(), n.rect)).collect()
}
fn place(h: &Harness<S>, label: &str) -> Rect {
    h.nodes().into_iter().find(|n| n.role == Role::ListItem && n.label == label).expect("the cell exists").rect
}
fn at(h: &Harness<S>, label: &str) -> (f32, f32) {
    let r = place(h, label);
    (r.x, r.y)
}
fn wheel(dy: f32) -> Input {
    Input::Wheel { delta: pt(0.0, dy), precise: true, phase: WheelPhase::Moved }
}
/// Goes to a place that the handle was told.
fn go(h: &mut Harness<S>) {
    h.input(Input::WindowActive(true));
    h.settle();
}
/// Checks that cells stand where they belong when lines hold `columns`, and that they cover the
/// view.
fn check(h: &Harness<S>, columns: usize) {
    let cells = cells(h);
    let (part, view) = (h.state.section, h.size());
    let column = |i: usize| if part == 0 { i % columns } else { i % part % columns };
    let w = (view.w - 10.0 * (columns - 1) as f32) / columns as f32;
    assert_eq!(column(cells[0].0), 0, "begins with a whole line");
    for (i, r) in &cells {
        let x = column(*i) as f32 * (w + 10.0);
        assert!((r.x - x).abs() < 1.01 && (r.w - w).abs() < 0.01, "cell {i} at {r:?} instead of {x}");
    }
    for c in cells.windows(2) {
        assert_eq!(c[0].0 + 1, c[1].0);
        let title = if part > 0 && c[1].0 % part == 0 { 32.0 } else { 0.0 };
        let down = if column(c[1].0) == 0 { 50.0 + title } else { 0.0 };
        assert!((c[1].1.y - c[0].1.y - down).abs() < 1.01, "{c:?}");
    }
    let last = cells[cells.len() - 1];
    assert!(cells[0].1.y <= 32.0 && (last.1.bottom() >= view.h - 11.0 || last.0 + 1 == h.state.items.len()));
}

#[test]
fn cells_take_the_width_in_equal_parts() {
    let mut h = harness(items(50_000), grid_of);
    check(&h, 4);
    for (w, columns) in [(190.0, 2), (89.0, 1), (430.0, 4), (1000.0, 10), (290.0, 3)] {
        h.resize(w, 300.0);
        h.settle();
        check(&h, columns);
    }
    // The last line has no space below it.
    let mut h = harness(items(6), |s| grid_of(s).content_inset(5.0));
    h.wheel(pt(100.0, 100.0), -500.0);
    h.settle();
    assert_eq!(place(&h, "cell 5").bottom(), 5.0 + 40.0 + 10.0 + 40.0);
}

#[test]
fn neither_what_exists_nor_work_depends_on_the_number_of_cells() {
    let measure = |n: usize| {
        let mut h = harness(items(n), |s| grid_of(s).selection(bind!(s.many)));
        let first = h.work().built;
        h.state.list.jump_to(n / 2);
        go(&mut h);
        h.move_to(pt(100.0, 100.0));
        h.settle();
        h.work();
        let most = (0..60).map(|_| {
            h.input(wheel(-37.0));
            let w = h.work();
            [w.built, w.laid_out, w.painted, cells(&h).len()]
        });
        let most = most.fold([0; 4], |a, b| std::array::from_fn(|i| a[i].max(b[i])));
        h.settle();
        h.work();
        h.input(Input::WindowActive(true));
        let rebuilt = h.work().built;
        h.settle();
        h.draw();
        h.frame();
        assert_eq!(h.draw_changes(), FrameStats::default(), "nothing happens in a window at rest");
        (first, most, rebuilt)
    };
    let (few, many) = (measure(500), measure(5_000_000));
    assert_eq!(few, many);
    assert!(many.1.iter().all(|n| *n < 400), "{many:?}");
}

#[test]
fn far_places_and_sections_keep_their_lines() {
    for section in [0, 7, 30, 6001] {
        let mut h = harness(S { section, ..items(50_000) }, grid_of);
        h.move_to(pt(100.0, 100.0));
        for start in [25_000, 40, 49_999, 12_345, 0] {
            h.state.list.jump_to(start);
            go(&mut h);
            check(&h, 4);
            for dy in [30.0, 170.0, -33.0, 800.0, -1500.0, 90.0, 90.0] {
                let before = cells(&h);
                h.input(wheel(dy));
                check(&h, 4);
                let after = cells(&h);
                let moved = |c: &(usize, Rect)| after.iter().find(|a| a.0 == c.0).map(|a| a.1.y - c.1.y);
                let moved: Vec<f32> = before.iter().filter_map(moved).collect();
                assert!(moved.iter().all(|d| (d - moved[0]).abs() < 1.01), "{moved:?}");
            }
        }
        // Up through a section, whose beginning was never seen.
        h.state.list.jump_to(11_990);
        go(&mut h);
        for _ in 0..200 {
            h.input(wheel(77.0));
            check(&h, 4);
        }
    }
}

#[test]
fn what_is_at_the_top_stays_there_when_the_window_changes() {
    let mut h = harness(items(50_000), grid_of);
    h.state.list.jump_to(20_000);
    go(&mut h);
    assert_eq!(at(&h, "cell 20000"), (0.0, 0.0));
    for w in (300..430).rev().chain(300..=600).step_by(13).chain([430]) {
        h.resize(w as f32, 300.0);
        assert!(h.state.list.visible().contains(&20_000));
    }
    h.settle();
    // There and back again without going astray.
    assert_eq!(at(&h, "cell 20000"), (0.0, 0.0));
    h.state.list.jump_to(0);
    go(&mut h);
    h.resize(700.0, 300.0);
    assert_eq!(at(&h, "cell 0"), (0.0, 0.0));
}

#[test]
fn cells_flow_to_their_new_places() {
    let mut h = harness(items(1000), grid_of);
    let before = at(&h, "cell 4");
    assert_eq!(before, (0.0, 50.0));
    h.resize(550.0, 300.0);
    h.frame();
    let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 25.0;
    let mut now = at(&h, "cell 4");
    assert!(near(now, before), "it starts where it was: {now:?}");
    while h.is_animating() {
        h.step(1.0 / 60.0);
        let next = at(&h, "cell 4");
        assert!((next.0 - now.0).abs() < 120.0);
        now = next;
    }
    assert_eq!(now, (448.0, 0.0));
    // A window that only becomes a little wider takes them along at once.
    h.resize(552.0, 300.0);
    assert_eq!(at(&h, "cell 4").1, 0.0);
    // One that goes lets the others move up, also from the next line.
    h.update(|s| s.items.retain(|i| *i != 1));
    assert!(near(at(&h, "cell 5"), (0.0, 50.0)));
    h.settle();
    assert!(near(at(&h, "cell 5"), (450.0, 0.0)));
    check(&h, 5);
}

#[test]
fn new_cells_above_do_not_move_what_is_visible() {
    let mut h = harness(items(5000), grid_of);
    h.state.list.jump_to(2000);
    go(&mut h);
    h.update(|s| (0..8).for_each(|i| s.items.insert(0, 10_000 + i)));
    h.settle();
    assert_eq!(at(&h, "cell 2000"), (0.0, 0.0));
    h.update(|s| s.items.insert(0, 20_000));
    h.settle();
    assert_eq!(at(&h, "cell 2000"), (110.0, 0.0), "only along the line");
}

#[test]
fn the_arrow_keys_go_in_four_directions() {
    let view = |s: &S| grid_of(s).selection(bind!(s.many)).on_activate(|s, i, _| s.opened.push(i));
    let mut h = harness(S { section: 7, ..items(5000) }, view);
    h.key(NamedKey::Tab);
    let mut go = |keys: &[(NamedKey, usize)]| {
        for (k, to) in keys {
            h.key(*k);
            assert_eq!(h.state.many.iter().collect::<Vec<_>>(), [*to], "after {k:?}");
        }
    };
    use NamedKey::*;
    // Lines: 0..4, 4..7, then a new section with 7..11 and 11..14.
    go(&[(ArrowDown, 0), (ArrowRight, 1), (ArrowRight, 2), (ArrowRight, 3), (ArrowRight, 4)]);
    go(&[(ArrowLeft, 3), (ArrowDown, 6), (ArrowDown, 10), (ArrowDown, 13), (ArrowUp, 10), (ArrowUp, 6)]);
    go(&[(ArrowUp, 3), (ArrowUp, 3), (ArrowLeft, 2), (Home, 0), (ArrowLeft, 0), (ArrowUp, 0)]);
    go(&[(End, 4999), (ArrowRight, 4999), (ArrowDown, 4999), (Home, 0), (ArrowRight, 1)]);
    h.key(PageDown);
    let far = h.state.many.first().unwrap();
    assert!(far % 7 % 4 == 1 && (14..40).contains(&far), "{far}");
    h.key(PageUp);
    assert_eq!(h.state.many.first(), Some(1));
    h.key_with(ArrowDown, Modifiers::SHIFT);
    assert_eq!(h.state.many, (1..6).into());
    h.key(Enter);
    assert_eq!(h.state.opened, [5]);
    if !cfg!(target_os = "macos") {
        h.key(ArrowRight);
        h.key_with(ArrowRight, Modifiers::COMMAND);
        h.key_with(ArrowDown, Modifiers::COMMAND);
        h.key_with(Space, Modifiers::COMMAND);
        assert_eq!(h.state.many.iter().collect::<Vec<_>>(), [6, 11]);
    }
}

#[test]
fn the_selected_cell_is_always_in_view() {
    let mut h = harness(S { section: 50, ..items(5000) }, |s| grid_of(s).selection(bind!(s.one)));
    h.key(NamedKey::Tab);
    for i in 0..400 {
        h.key(if i % 5 == 0 { NamedKey::ArrowRight } else { NamedKey::ArrowDown });
        h.run(0.05);
        if i % 9 == 0 {
            h.settle();
            let r = place(&h, &format!("cell {}", h.state.one.unwrap()));
            assert!(r.y >= 27.0 && r.bottom() <= 300.0, "{r:?} is clear of the title that stays");
        }
    }
    assert!(h.state.one > Some(1000));
}

#[test]
fn right_to_left_is_a_mirror_image() {
    let view = |s: &S, _: &ViewCx| grid_of(s).selection(bind!(s.one)).el().direction(LayoutDirection::RightToLeft);
    let mut h = Harness::with_size(items(500), 430.0, 300.0, view);
    assert_eq!((at(&h, "cell 0"), at(&h, "cell 3")), ((330.0, 0.0), (0.0, 0.0)));
    h.click(pt(270.0, 60.0));
    assert_eq!(h.state.one, Some(5));
    h.key(NamedKey::ArrowLeft);
    assert_eq!(h.state.one, Some(6));
}

#[test]
fn a_rectangle_selects_what_it_touches() {
    let mut h = harness(items(5000), |s| grid_of(s).selection(bind!(s.many)));
    let chosen = |h: &Harness<S>| h.state.many.iter().collect::<Vec<_>>();
    // From the space between cells.
    h.move_to(pt(105.0, 45.0));
    h.press();
    h.move_to(pt(150.0, 60.0));
    assert_eq!(chosen(&h), [5]);
    h.move_to(pt(250.0, 160.0));
    assert_eq!(chosen(&h), [5, 6, 9, 10, 13, 14]);
    h.move_to(pt(80.0, 20.0));
    assert_eq!(chosen(&h), [0]);
    h.move_to(pt(107.0, 47.0));
    assert!(chosen(&h).is_empty());
    h.move_to(pt(300.0, 100.0));
    h.release();
    assert_eq!(chosen(&h), [5, 6]);
    h.move_to(pt(20.0, 20.0));
    assert_eq!(chosen(&h), [5, 6]);
    // From a cell, on and on beyond the edge.
    h.press();
    h.move_to(pt(150.0, 320.0));
    h.run(1.5);
    h.release();
    let all = chosen(&h);
    assert!(all.len() > 40 && all.iter().all(|i| i % 4 < 2), "{all:?}");
    assert_eq!(all.len() % 2, 0);
    // A click between cells selects nothing.
    h.settle();
    h.wheel(pt(100.0, 100.0), 100_000.0);
    h.settle();
    h.click(pt(105.0, 45.0));
    assert!(h.state.many.is_empty());
}

#[test]
fn clicks_select_like_in_a_list() {
    let mut h = harness(items(5000), |s| grid_of(s).selection(bind!(s.many)).on_activate(|s, i, _| s.opened.push(i)));
    h.click_label("cell 2");
    h.input(Input::Modifiers(Modifiers::SHIFT));
    h.click_label("cell 5");
    assert_eq!(h.state.many, (2..6).into());
    h.input(Input::Modifiers(Modifiers::COMMAND));
    h.click_label("cell 3");
    h.click_label("cell 9");
    assert_eq!(h.state.many.iter().collect::<Vec<_>>(), [2, 4, 5, 9]);
    h.input(Input::Modifiers(Modifiers::NONE));
    h.run(1.0);
    h.double_click(place(&h, "cell 6").center());
    assert_eq!((h.state.many.clone(), h.state.opened.clone()), ((6..7).into(), vec![6]));
}

#[test]
fn cells_are_dragged_to_a_new_place_while_others_make_room() {
    let view = |s: &S| grid_of(s).on_activate(|_, _, _| {}).on_reorder(|s, r, _| r.apply(&mut s.items));
    let mut h = harness(items(10), view);
    let p = place(&h, "cell 1").center();
    h.move_to(p);
    h.press();
    h.move_to(p + pt(3.0, 4.0));
    h.move_to(p + pt(115.0, 53.0));
    h.settle();
    assert_eq!(at(&h, "cell 1"), (225.0, 53.0), "it follows the pointer");
    // 6 has moved to the left, 4 up to the end of the line above.
    assert_eq!([at(&h, "cell 6"), at(&h, "cell 4"), at(&h, "cell 7")], [(110.0, 50.0), (330.0, 0.0), (330.0, 50.0)]);
    h.release();
    assert_eq!(h.state.items, [0, 2, 3, 4, 5, 6, 1, 7, 8, 9]);
    assert_eq!(at(&h, "cell 1"), (225.0, 53.0), "it does not jump when dropped");
    h.settle();
    assert_eq!(at(&h, "cell 1"), (220.0, 50.0));
    check_order(&h);
    // With the keyboard.
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    h.key_with(NamedKey::ArrowUp, alt);
    h.key_with(NamedKey::ArrowRight, alt);
    h.settle();
    assert_eq!(h.state.items, [0, 2, 3, 1, 4, 5, 6, 7, 8, 9]);
    check_order(&h);
}
/// Cells stand in the order of the data.
fn check_order(h: &Harness<S>) {
    for (i, item) in h.state.items.iter().enumerate() {
        let place = at(h, &format!("cell {item}"));
        assert_eq!(place, ((i % 4) as f32 * 110.0, (i / 4) as f32 * 50.0), "{item}");
    }
}

#[test]
fn screen_readers_hear_which_cell_of_how_many() {
    let h = harness(items(50_000), |s| grid_of(s).label("Photos").selection(bind!(s.many)));
    let list = h.get("Photos");
    assert_eq!((list.role, list.node.size_of_set()), (Role::List, Some(50_000)));
    let cell = h.nodes().into_iter().find(|n| n.label == "cell 2" && n.role == Role::ListItem).unwrap();
    assert_eq!((cell.node.position_in_set(), cell.node.is_selected()), (Some(2), Some(false)));
}

#[test]
fn odd_grids_do_not_panic() {
    for (n, w, gap) in [(0, 90.0, 10.0), (1, 0.0, 0.0), (7, f32::MAX, 5.0), (40, 90.0, 500.0), (9, -4.0, -4.0)] {
        let view = move |s: &S| {
            lazy_grid(w, gap, s.items.len(), |_: &S, i| text(format!("{i}")))
                .selection(bind!(s.many))
                .handle(&s.list)
                .section_title(|_, i| format!("{}", i / 3))
        };
        let mut h = harness(items(n), view);
        for size in [(0.0, 0.0), (1.0, 1.0), (300.0, 200.0)] {
            h.resize(size.0, size.1);
            h.key(NamedKey::Tab);
            h.click(pt(5.0, 5.0));
            for k in [NamedKey::ArrowDown, NamedKey::PageDown, NamedKey::End, NamedKey::ArrowUp, NamedKey::PageUp] {
                h.key(k);
            }
            h.drag(pt(3.0, 3.0), pt(200.0, 180.0));
            h.state.list.scroll_to(1000);
            go(&mut h);
        }
        h.update(|s| s.items.truncate(2));
        h.settle();
        h.update(|s| s.items.clear());
        h.settle();
    }
}

#[test]
fn what_lists_can_do_also_works_in_grids() {
    let mut h = harness(items(5000), |s| {
        grid_of(s)
            .selection(bind!(s.one))
            .type_to_select(|s, i| format!("cell {}", s.items[i]))
            .on_delete(|s, _| {
                if let Some(i) = s.one.take() {
                    s.items.remove(i);
                }
            })
            .on_refresh(!s.opened.is_empty(), |s, _| s.opened.push(0))
    });
    h.key(NamedKey::Tab);
    h.type_text("cell 4321");
    go(&mut h);
    assert_eq!(h.state.one, Some(4321));
    check(&h, 4);
    assert!(place(&h, "cell 4321").bottom() <= 300.0);
    // The next one takes its place.
    h.key(NamedKey::Delete);
    h.settle();
    assert_eq!((h.state.one, h.state.items[4321]), (Some(4321), 4322));

    h.state.list.jump_to(0);
    go(&mut h);
    for (phase, y) in [(TouchPhase::Down, 60.0), (TouchPhase::Move, 160.0), (TouchPhase::Move, 290.0)] {
        h.input(Input::Touch { id: 1, phase, pos: pt(150.0, y) });
        h.step(1.0 / 60.0);
    }
    h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: pt(150.0, 290.0) });
    h.run(1.5);
    assert_eq!((h.state.opened.len(), at(&h, "cell 0")), (1, (0.0, 52.0)), "it waits below the spinner");
}

#[test]
fn nobody_is_asked_for_the_section_of_a_cell_that_is_not_there() {
    let view = |s: &S| grid_of(s).selection(bind!(s.many));
    let mut h = harness(S { section: 5, ..items(0) }, view);
    let sweep = |h: &mut Harness<S>| {
        h.move_to(pt(20.0, 20.0));
        h.press();
        h.move_to(pt(200.0, 200.0));
        h.frame();
        h.release();
        h.key(NamedKey::ArrowDown);
        h.settle();
    };
    sweep(&mut h);
    h.update(|s| s.items = (0..200).collect());
    h.settle();
    sweep(&mut h);
    h.update(|s| s.items.clear());
    h.settle();
    assert!(cells(&h).is_empty());
    sweep(&mut h);
}
