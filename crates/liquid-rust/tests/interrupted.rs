//! Data and controls that change while the user is in the middle of something.

use liquid_rust::*;

#[derive(Default)]
struct S {
    rows: Vec<u32>,
    log: Vec<String>,
    off: bool,
    n: usize,
    text: String,
    other: String,
    path: Vec<u32>,
}
fn harness(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    Harness::with_size(S { rows: (0..10).collect(), ..S::default() }, 400.0, 400.0, view)
}
/// Changes the state as a finished job would: without any input.
fn change(h: &mut Harness<S>, f: impl FnOnce(&mut S)) {
    h.update(f);
    h.frame();
}
fn center(h: &Harness<S>, label: &str) -> Point {
    h.get(label).rect.center()
}
fn wheel(h: &mut Harness<S>, dx: f32, dy: f32, phase: WheelPhase) {
    h.input(Input::Wheel { delta: pt(dx, dy), precise: true, phase });
}
fn touch(h: &mut Harness<S>, phase: TouchPhase, p: Point) {
    h.input(Input::Touch { id: 1, phase, pos: p });
}

#[test]
fn a_menu_may_shrink_while_a_submenu_is_about_to_open() {
    let mut h = harness(|s, _| {
        let mut items: Vec<_> = s.rows[..9].iter().map(|i| menu_item(format!("item {i}"))).collect();
        if s.rows.len() == 10 {
            items.push(menu_item("More").submenu(menu([menu_item("Mail")])));
        }
        menu_button("File", menu(items)).position_in(Align::Start, Align::Start)
    });
    h.click_label("File");
    h.settle();
    // Close to its upper edge, where the menu ends once this item is gone.
    let r = h.get("More").rect;
    h.move_to(pt(r.center().x, r.y + 1.0));
    change(&mut h, |s| s.rows.truncate(9));
    h.run(0.5);
    assert!(!h.exists("Mail"));
}

#[test]
fn redo_is_forgotten_when_the_app_changes_what_undo_brought_back() {
    let mut h = harness(|s, _| {
        text_field(bind!(s.text).and_then(|s: &mut S, _| s.text.retain(|c| c != ','))).label("Amount").width(200.0)
    });
    h.state.text = "1,234,567".into();
    h.input(Input::WindowActive(true));
    h.click_label("Amount");
    h.shortcut("cmd+a");
    h.type_text("5");
    assert_eq!(h.state.text, "5");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "1234567");
    h.shortcut("cmd+shift+z");
    assert_eq!(h.state.text, "1234567");
}

#[test]
fn a_field_that_was_disabled_notices_that_focus_has_left() {
    let mut h = harness(|s, _| {
        let field =
            text_field(bind!(s.text)).label("Name").on_focus_change(|s: &mut S, on, _| s.log.push(format!("{on}")));
        column((field.el().disabled(s.off), text_field(bind!(s.other)).label("Other"))).width(200.0)
    });
    h.click_label("Name");
    assert_eq!(h.state.log, ["true"]);
    change(&mut h, |s| s.off = true);
    h.click_label("Other");
    change(&mut h, |s| s.off = false);
    assert_eq!(h.state.log, ["true", "false"]);
    h.click_label("Name");
    assert_eq!(h.state.log, ["true", "false", "true"]);
}

#[test]
fn resting_fingers_on_a_sheet_do_not_change_its_height() {
    let mut h = harness(|_, _| {
        text("Page").sheet(true, |_: &mut S, _| {}, || sheet(text("Body")).title("Sheet").detents([0.4, 0.9]))
    });
    h.settle();
    let y = h.get("Body").rect.y;
    h.move_to(center(&h, "Body"));
    wheel(&mut h, 0.0, 0.0, WheelPhase::Began);
    h.run(0.1);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
    assert_eq!(h.get("Body").rect.y, y);
}

#[test]
#[cfg(not(target_os = "macos"))]
fn f10_enters_the_menu_bar_again_after_a_click_has_left_it() {
    let mut h = harness(|_, _| {
        column((menu_bar([("File", menu([menu_item("New")]))]), button("One"), button("Two"), button("Three"))).el()
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "One");
    h.key(NamedKey::F10);
    assert_eq!(h.focused().unwrap().label, "File");
    for _ in 0..3 {
        h.key(NamedKey::Tab);
    }
    assert_eq!(h.focused().unwrap().label, "Three");
    h.key(NamedKey::F10);
    assert_eq!(h.focused().unwrap().label, "File");
    h.key(NamedKey::F10);
    assert_eq!(h.focused().unwrap().label, "Three");
}

fn rows() -> impl Fn(&S, &ViewCx) -> El<S> + 'static {
    |s, _| {
        lazy_list(s.rows.len(), |s: &S, i| text(format!("row {}", s.rows[i])).height(30.0))
            .row_key(|s: &S, i| s.rows[i])
            .on_activate(|s: &mut S, i, _| s.log.push(format!("open {}", s.rows[i])))
            .on_reorder(|s: &mut S, r, _| {
                let v = s.rows.remove(r.from);
                s.rows.insert(r.to, v);
            })
            .el()
            .disabled(s.off)
    }
}

#[test]
fn a_row_that_moves_under_a_finger_is_not_mistaken_for_another() {
    let mut h = harness(|s, _| {
        lazy_list(s.rows.len(), |s: &S, i| text(format!("row {}", s.rows[i])).height(30.0))
            .row_key(|s: &S, i| s.rows[i])
            .on_activate(|s: &mut S, i, _| s.log.push(format!("open {}", s.rows[i])))
            .el()
    });
    let p = center(&h, "row 3");
    touch(&mut h, TouchPhase::Down, p);
    change(&mut h, |s| s.rows.insert(0, 99));
    h.settle();
    touch(&mut h, TouchPhase::Up, p);
    assert!(h.state.log.is_empty(), "{:?}", h.state.log);
}

#[test]
fn a_dragged_row_stays_the_one_that_was_picked_up() {
    let mut h = harness(rows());
    let p = center(&h, "row 3");
    h.move_to(p);
    h.press();
    h.move_to(p + pt(0.0, 10.0));
    h.move_to(p + pt(0.0, 20.0));
    h.run(0.2);
    change(&mut h, |s| s.rows.insert(0, 99));
    h.move_to(center(&h, "row 8"));
    h.run(0.2);
    h.release();
    h.settle();
    let mut others = h.state.rows.clone();
    others.retain(|r| *r != 3);
    assert_eq!(others, [99, 0, 1, 2, 4, 5, 6, 7, 8, 9], "only the picked row may move: {:?}", h.state.rows);
}

#[test]
fn rows_may_vanish_between_the_start_and_the_movement_of_a_swipe() {
    let mut h = harness(|s, _| {
        lazy_list(s.rows.len(), |s: &S, i| text(format!("row {}", s.rows[i])).height(30.0))
            .row_key(|s: &S, i| s.rows[i])
            .swipe_actions(|s: &S, i| {
                let id = s.rows[i];
                vec![swipe_action(icons::TRASH, "Delete").on_press(move |s: &mut S, _| s.log.push(format!("{id}")))]
            })
            .el()
    });
    h.move_to(center(&h, "row 8"));
    wheel(&mut h, -1.0, 0.0, WheelPhase::Began);
    change(&mut h, |s| s.rows.truncate(2));
    wheel(&mut h, -20.0, 0.0, WheelPhase::Moved);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
}

#[test]
fn a_drum_that_was_disabled_while_held_lets_go() {
    let mut h = harness(|s, _| {
        wheel_picker((0..30).map(|i| format!("o{i}")), bind!(s.n)).label("Drum").center().disabled(s.off)
    });
    let p = center(&h, "Drum");
    h.move_to(p);
    h.press();
    h.move_to(p + pt(0.0, -10.0));
    change(&mut h, |s| s.off = true);
    h.release();
    change(&mut h, |s| s.off = false);
    h.settle();
    let n = h.state.n;
    for i in 0..8 {
        h.move_to(p + pt(0.0, -10.0 * i as f32));
    }
    h.settle();
    assert_eq!(h.state.n, n, "nothing is pressed");
}

#[test]
fn a_tab_bar_that_was_disabled_while_held_lets_go() {
    let mut h = harness(|s, _| {
        let tabs = ["A", "B", "C"].into_iter().enumerate().map(|(i, t)| tab(i, icons::HEART, t));
        tab_bar(tabs, bind!(s.n)).el().position_in(Align::Start, Align::Start).disabled(s.off)
    });
    h.settle();
    let (a, c) = (center(&h, "A"), center(&h, "C"));
    let still = h.render();
    h.move_to(c);
    h.press();
    change(&mut h, |s| s.off = true);
    h.release();
    change(&mut h, |s| s.off = false);
    h.move_to(a);
    h.move_to(pt(390.0, 390.0));
    h.settle();
    assert_eq!(h.state.n, 0);
    let now = h.render();
    assert!(now.data == still.data, "the selection is back in its place");
}

#[test]
fn a_list_that_was_disabled_while_pressed_lets_go() {
    let mut h = harness(rows());
    let p = center(&h, "row 3");
    touch(&mut h, TouchPhase::Down, p);
    change(&mut h, |s| s.off = true);
    touch(&mut h, TouchPhase::Up, p);
    change(&mut h, |s| s.off = false);
    h.run(1.0);
    // Clicking another row, with a hand that trembles a little.
    let p = center(&h, "row 7");
    h.move_to(p);
    h.press();
    h.move_to(p + pt(0.0, 1.0));
    h.release();
    h.settle();
    assert_eq!(h.state.rows, (0..10).collect::<Vec<_>>(), "nothing was dragged");
    assert_eq!(h.state.log, ["open 7"]);
}

#[test]
fn a_scroll_bar_that_was_disabled_while_dragged_lets_go() {
    let mut h = harness(|s, _| lazy_list(200, |_: &S, i| text(format!("row {i}")).height(30.0)).el().disabled(s.off));
    h.wheel(pt(200.0, 200.0), -30.0);
    h.move_to(pt(396.0, 10.0));
    h.run(0.2);
    h.press();
    h.move_to(pt(396.0, 60.0));
    let y = h.get("row 30").rect.y;
    change(&mut h, |s| s.off = true);
    h.release();
    change(&mut h, |s| s.off = false);
    h.move_to(pt(200.0, 300.0));
    h.move_to(pt(200.0, 350.0));
    h.settle();
    assert_eq!(h.get("row 30").rect.y, y);
}

#[test]
fn a_page_that_is_left_while_a_finger_drags_it_goes_away() {
    let mut h = harness(|s, _| {
        navigation_stack(bind!(s.path), fixed_page("Root", text("root body")), |i| {
            fixed_page(format!("Page {i}"), text("page body"))
        })
        .el()
    });
    change(&mut h, |s| s.path = vec![1]);
    h.settle();
    let gone = {
        let mut h = harness(|_, _| fixed_page("Root", text("root body")).el());
        h.settle();
        h.render()
    };
    touch(&mut h, TouchPhase::Down, pt(4.0, 200.0));
    for x in [20.0, 60.0, 120.0] {
        h.run(0.02);
        touch(&mut h, TouchPhase::Move, pt(x, 200.0));
    }
    change(&mut h, |s| s.path.clear());
    touch(&mut h, TouchPhase::Up, pt(120.0, 200.0));
    h.settle();
    assert!(h.render().data == gone.data, "only the first page is left");
}

#[test]
fn four_quick_clicks_are_two_double_clicks() {
    let mut h = harness(|_, _| text("Open").access_label("Open").on_double_tap(|s: &mut S, _| s.n += 1));
    let p = center(&h, "Open");
    h.move_to(p);
    for (i, n) in [0, 1, 1, 2].into_iter().enumerate() {
        h.press();
        h.release();
        assert_eq!(h.state.n, n, "after click {}", i + 1);
    }
}

#[test]
fn the_button_that_dialogs_bring_themselves_is_translated() {
    translate(|w| (w == "OK").then(|| "D'accord".into()));
    let h = harness(|_, _| text("Page").alert(true, |_: &mut S, _| {}, || dialog("Done")));
    assert!(h.exists("D'accord") && BUILT_IN_WORDS.contains(&"OK"));
}

/// Shows an overlay, and logs when it should close.
struct Shows(fn() -> Overlay<S>, &'static str);
impl_view!(Shows for S);
impl Widget<S> for Shows {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        if !cx.is_disabled() {
            cx.overlay((self.0)());
        }
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if let Event::OverlayDismissed(_) = e {
            let name = self.1;
            cx.emit(&(std::rc::Rc::new(move |s: &mut S, _: &mut Cx| s.log.push(name.into())) as Action<S>));
        }
    }
}

#[test]
fn escape_does_not_reach_beneath_something_modal() {
    let mut h = harness(|_, _| {
        column((
            Shows(|| Overlay::new(text("lower").padding(60.0)), "lower"),
            Shows(|| Overlay::new(text("upper").padding(30.0)).dismissable(false), "upper"),
        ))
        .el()
    });
    h.settle();
    h.key(NamedKey::Escape);
    assert!(h.state.log.is_empty(), "{:?}", h.state.log);
}

#[test]
fn closing_a_panel_leaves_the_focus_that_has_moved_on() {
    let mut h = harness(|s, _| {
        let panel = || Overlay::new(button("In panel").el()).modal(false).placement(Placement::At(pt(200.0, 300.0)));
        column((
            text_field(bind!(s.text)).label("One"),
            text_field(bind!(s.other)).label("Two"),
            Shows(panel, "panel").el().disabled(!s.off),
        ))
        .el()
    });
    h.click_label("One");
    change(&mut h, |s| s.off = true);
    assert_eq!(h.focused().unwrap().label, "In panel");
    h.click_label("Two");
    assert_eq!(h.focused().unwrap().label, "Two");
    change(&mut h, |s| s.off = false);
    assert_eq!(h.focused().unwrap().label, "Two");
}

#[test]
fn shortcuts_of_rows_that_were_scrolled_away_are_gone() {
    let mut h = harness(|_, _| {
        lazy_list(500, |_: &S, i| {
            let row = text(format!("row {i}")).height(30.0);
            if i == 1 { row.shortcut("cmd+1", |s: &mut S, _| s.n += 1) } else { row }
        })
        .el()
    });
    h.shortcut("cmd+1");
    assert_eq!(h.state.n, 1);
    for _ in 0..20 {
        h.wheel(pt(100.0, 100.0), -300.0);
        h.run(0.05);
    }
    assert!(!h.exists("row 1"));
    h.shortcut("cmd+1");
    assert_eq!(h.state.n, 1);
}

#[test]
fn text_may_change_while_it_is_being_selected() {
    let field = |s: &S, _: &ViewCx| text_field(bind!(s.text)).label("Name").width(300.0);
    // By the app, such as when a message has been sent.
    let mut h = Harness::new(S { text: "a line of text".into(), ..S::default() }, field);
    let r = h.get("Name").rect;
    h.move_to(pt(r.right() - 20.0, r.center().y));
    h.press();
    change(&mut h, |s| s.text = "é".into());
    h.move_to(pt(r.x + 5.0, r.center().y));
    h.release();
    h.type_text("x");
    assert_eq!(h.state.text, "x");

    // By the user, with the other hand.
    let mut h = Harness::new(S { text: "a line of text".into(), ..S::default() }, field);
    let all = center(&h, "Name");
    h.double_click(all);
    h.move_to(pt(r.right() - 20.0, r.center().y));
    h.press();
    h.shortcut("cmd+a");
    h.key(NamedKey::Backspace);
    h.type_text("éé");
    h.move_to(pt(r.x + 5.0, r.center().y));
    h.release();
    h.type_text("x");
    assert_eq!(h.state.text, "x");
}

#[test]
fn content_may_shrink_while_it_is_being_scrolled() {
    let mut h = harness(|s, _| scroll(column(s.rows.iter().map(|i| text(format!("line {i}")).height(60.0)))).el());
    h.move_to(center(&h, "line 2"));
    let y = h.get("line 0").rect.y;
    wheel(&mut h, 0.0, 0.0, WheelPhase::Began);
    wheel(&mut h, 0.0, -150.0, WheelPhase::Moved);
    change(&mut h, |s| s.rows.truncate(3));
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
    assert_eq!(h.get("line 0").rect.y, y, "all of it fits now");
}

#[test]
fn text_that_was_pulled_beyond_its_end_springs_back() {
    let long = "a line of text that is much longer than its field is wide";
    let mut h = Harness::new(S { text: long.into(), ..S::default() }, |s, _| {
        text_field(bind!(s.text)).label("Name").width(200.0)
    });
    let at = center(&h, "Name");
    h.click(at);
    h.key(NamedKey::Home);
    // Long enough for the caret to stop blinking.
    h.run(60.0);
    let before = h.render().data;
    wheel(&mut h, 0.0, 0.0, WheelPhase::Began);
    for _ in 0..5 {
        wheel(&mut h, 20.0, 0.0, WheelPhase::Moved);
        h.run(0.016);
    }
    assert!(h.render().data != before, "it follows the fingers");
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.run(60.0);
    assert!(h.render().data == before, "the text is back in its place");
    // A wheel that tilts scrolls it as well.
    h.input(Input::Wheel { delta: pt(-40.0, 0.0), precise: false, phase: WheelPhase::Moved });
    h.run(60.0);
    assert!(h.render().data != before, "the wheel moves it");
}

#[test]
fn a_gesture_ends_when_another_begins() {
    let mut h = harness(|s, _| {
        let part = |name: &'static str| {
            scroll(column(s.rows.iter().map(|i| text(format!("{name} {i}")).height(60.0)))).el().height(150.0)
        };
        column((part("upper"), part("lower"))).el()
    });
    let (upper, lower) = (center(&h, "upper 1"), center(&h, "lower 1"));
    let y = h.get("upper 0").rect.y;
    touch(&mut h, TouchPhase::Down, upper);
    for i in 1..=5 {
        touch(&mut h, TouchPhase::Move, upper + pt(0.0, 20.0 * i as f32));
    }
    assert!(h.get("upper 0").rect.y > y);
    h.move_to(lower);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Began);
    wheel(&mut h, 0.0, -20.0, WheelPhase::Moved);
    touch(&mut h, TouchPhase::Up, upper);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
    assert_eq!(h.get("upper 0").rect.y, y);
}

fn swiped(s: &S, _: &ViewCx) -> El<S> {
    let list = lazy_list(s.rows.len(), |s: &S, i| text(format!("row {}", s.rows[i])).height(30.0))
        .row_key(|s: &S, i| s.rows[i])
        .swipe_actions(|s: &S, i| {
            let id = s.rows[i];
            vec![swipe_action(icons::TRASH, "Delete").on_press(move |s: &mut S, _| s.rows.retain(|r| *r != id))]
        });
    list.el().height(300.0)
}
fn swipe_far(h: &mut Harness<S>, p: Point) {
    touch(h, TouchPhase::Down, p);
    for i in 1..=10 {
        touch(h, TouchPhase::Move, p - pt(35.0 * i as f32, 0.0));
        h.run(0.016);
    }
}

#[test]
fn a_swipe_that_is_cancelled_does_nothing() {
    let mut h = harness(swiped);
    let p = pt(390.0, center(&h, "row 3").y);
    swipe_far(&mut h, p);
    touch(&mut h, TouchPhase::Cancel, p - pt(350.0, 0.0));
    h.settle();
    assert_eq!(h.state.rows, (0..10).collect::<Vec<_>>());
    // Lifting the finger there would have deleted it.
    swipe_far(&mut h, p);
    touch(&mut h, TouchPhase::Up, p - pt(350.0, 0.0));
    h.settle();
    assert!(!h.state.rows.contains(&3));
}

#[test]
fn a_gesture_ends_after_the_pointer_has_left_the_window() {
    let mut h = harness(rows());
    change(&mut h, |s| s.rows = (0..50).collect());
    let p = center(&h, "row 1");
    let y = h.get("row 0").rect.y;
    h.move_to(p);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Began);
    wheel(&mut h, 0.0, 100.0, WheelPhase::Moved);
    assert!(h.get("row 0").rect.y > y);
    h.input(Input::PointerLeft);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
    assert_eq!(h.get("row 0").rect.y, y);
}

#[test]
fn a_row_that_is_being_dragged_cannot_be_swiped() {
    let mut h = harness(|s, _| {
        lazy_list(s.rows.len(), |s: &S, i| text(format!("row {}", s.rows[i])).height(30.0))
            .on_reorder(|s: &mut S, r, _| {
                let v = s.rows.remove(r.from);
                s.rows.insert(r.to, v);
            })
            .swipe_actions(|_, _| vec![swipe_action(icons::TRASH, "Delete")])
            .el()
    });
    h.settle();
    let rest = h.get("row 3").rect;
    h.move_to(rest.center());
    h.press();
    h.move_to(rest.center() + pt(0.0, 12.0));
    // Fingers that move sideways while the button is held.
    wheel(&mut h, 0.0, 0.0, WheelPhase::Began);
    wheel(&mut h, -30.0, 0.0, WheelPhase::Moved);
    h.release();
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
    assert_eq!(h.get("row 3").rect, rest, "it was let go");
}

#[test]
fn spoken_values_can_be_translated() {
    translate(|w| match w {
        "{score} of {most} stars" => Some("{most} yıldızdan {score}".into()),
        "minimum" => Some("en az".into()),
        _ => None,
    });
    let h = Harness::with_size((), 300.0, 200.0, |_: &(), _| {
        column((rating(3.5).label("Score"), range_slider(0.0..=9.0, (2.0, 5.0)).label("Price"))).el()
    });
    assert_eq!(h.get("Score").value.as_deref(), Some("5 yıldızdan 3.5"));
    assert!(h.exists("Price, en az") && h.exists("Price, maximum"));
}

#[test]
fn tab_goes_on_from_a_button_that_its_own_press_has_disabled() {
    let mut h = harness(|s, _| {
        let send = button("Send").on_press(|s: &mut S, _| s.text.clear()).disabled(s.text.is_empty());
        row((button("First"), send, button("Last"))).el()
    });
    change(&mut h, |s| s.text = "hello".into());
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    assert!(h.state.text.is_empty());
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Last");
    h.key_with(NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(h.focused().unwrap().label, "First", "nobody can go to it again");
}

/// A table whose columns can be moved, with one less if the app has text.
fn columns(s: &S, _: &ViewCx) -> El<S> {
    let column = |c: u32| table_column(format!("C{c}"), move |s: &S, i| text((s.rows[i] * c).to_string()));
    let order = Binding::new(Vec::new(), |s: &mut S, o, _| s.log.push(format!("{o:?}")));
    let count = if s.text.is_empty() { 4 } else { 1 };
    table((1..=count).map(column), s.rows.len()).order(order).disabled(s.off)
}
#[test]
fn a_title_that_is_being_moved_lets_go_when_that_becomes_impossible() {
    let changes: [fn(&mut S); 2] = [|s| s.off = true, |s| s.text = "fewer".into()];
    for f in changes {
        let mut h = harness(columns);
        let (from, to) = (center(&h, "C4"), center(&h, "C2"));
        h.move_to(from);
        h.press();
        h.move_to(to);
        h.run(0.2);
        change(&mut h, f);
        h.move_to(from);
        h.move_to(to);
        h.release();
        h.settle();
        assert!(h.state.log.is_empty());
        change(&mut h, |s| (s.off, s.text) = (false, String::new()));
        // Neither does the next title that the pointer passes come along.
        h.move_to(from);
        h.move_to(to);
        h.settle();
        let x: Vec<_> = (1..=4).map(|c| h.get(&format!("C{c}")).rect.x).collect();
        assert!(x.is_sorted(), "{x:?}");
    }
}
#[test]
fn a_title_that_is_held_beyond_the_end_comes_to_rest() {
    let mut h = harness(columns);
    let from = center(&h, "C1");
    h.move_to(from);
    h.press();
    h.move_to(pt(-60.0, from.y));
    h.settle();
}

#[test]
fn a_drawer_that_the_app_closes_beneath_two_fingers_goes_away() {
    let mut h = harness(|s, _| {
        let shown = Binding::new(!s.off, |s: &mut S, on: bool, _| s.off = !on);
        split_view(button("Inside").fill(), text("Page")).shown(shown).el()
    });
    // It closed for lack of room.
    h.settle();
    change(&mut h, |s| s.off = false);
    h.settle();
    let p = center(&h, "Inside");
    h.move_to(p);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Began);
    wheel(&mut h, -60.0, 0.0, WheelPhase::Moved);
    change(&mut h, |s| s.off = true);
    wheel(&mut h, -10.0, 0.0, WheelPhase::Moved);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
    assert!(!h.exists("Inside"));
    assert!(h.drawn().iter().all(|d| d.kind != "glass"), "{:?}", h.drawn());
}

#[test]
fn a_drawer_that_fingers_hold_half_open_rests() {
    let mut h = harness(|s, _| {
        let shown = Binding::new(s.off, |s: &mut S, on, _| s.off = on);
        split_view(button("Inside").fill(), text("Page")).shown(shown).el()
    });
    touch(&mut h, TouchPhase::Down, pt(2.0, 200.0));
    for x in [30.0, 60.0, 90.0] {
        touch(&mut h, TouchPhase::Move, pt(x, 200.0));
        h.run(0.1);
    }
    assert!(h.drawn().iter().any(|d| d.kind == "glass"));
    h.settle();
}

#[test]
fn a_field_that_a_drawer_covers_notices_that_focus_has_left() {
    let mut h = harness(|s, _| {
        let field =
            text_field(bind!(s.text)).label("Name").on_focus_change(|s: &mut S, on, _| s.log.push(format!("{on}")));
        let shown = Binding::new(s.off, |s: &mut S, on, _| s.off = on);
        split_view(button("Inside").fill(), field).shown(shown).el()
    });
    h.click_label("Name");
    h.input(Input::Ime(ImeEvent::Preedit("abc".into(), None)));
    change(&mut h, |s| s.off = true);
    h.settle();
    assert_eq!((h.state.log.join(" ").as_str(), h.state.text.as_str()), ("true false", "abc"));
}

#[test]
fn nothing_leaves_a_page_that_is_disabled() {
    let mut h = harness(|s, _| {
        let page = |n: &u32| scroll_page(format!("Page {n}"), text("Detail"));
        let stack = navigation_stack(bind!(s.path), scroll_page("Home", text("Root")), page);
        stack.el().disabled(s.off)
    });
    change(&mut h, |s| s.path = vec![1]);
    h.settle();
    h.move_to(pt(200.0, 200.0));
    wheel(&mut h, 60.0, 0.0, WheelPhase::Began);
    wheel(&mut h, 150.0, 0.0, WheelPhase::Moved);
    change(&mut h, |s| s.off = true);
    wheel(&mut h, 150.0, 0.0, WheelPhase::Moved);
    wheel(&mut h, 0.0, 0.0, WheelPhase::Ended);
    h.settle();
    h.input(Input::PointerButton { button: PointerButton::Back, pressed: true });
    h.input(Input::PointerButton { button: PointerButton::Back, pressed: false });
    assert_eq!((h.state.path.as_slice(), h.get("Detail").rect.x < 30.0), (&[1][..], true));
}

#[test]
fn a_sheet_forgets_the_finger_when_the_window_becomes_wide() {
    let mut h = harness(|_, _| {
        text("Page").sheet(true, |_: &mut S, _| {}, || sheet(text("Body")).title("Sheet").detents([0.4, 0.9]))
    });
    h.settle();
    let place = h.get("Body").rect;
    touch(&mut h, TouchPhase::Down, place.center());
    touch(&mut h, TouchPhase::Move, place.center() - pt(0.0, 20.0));
    touch(&mut h, TouchPhase::Move, place.center() - pt(0.0, 50.0));
    h.resize(900.0, 700.0);
    touch(&mut h, TouchPhase::Up, place.center() - pt(0.0, 50.0));
    h.resize(400.0, 400.0);
    h.settle();
    assert_eq!(h.get("Body").rect, place);
}

#[test]
fn suggestions_stay_with_what_is_chosen_and_go_with_the_focus() {
    let mut h = harness(|s, _| {
        let options: Vec<_> = s.rows.iter().map(|i| format!("City {i}")).collect();
        text_field(bind!(s.text)).label("City").suggestions_as_given(options).el().disabled(s.off)
    });
    h.click_label("City");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ArrowDown);
    change(&mut h, |s| s.rows.insert(0, 77));
    h.key(NamedKey::Enter);
    assert_eq!(h.state.text, "City 0");
    h.frame();
    h.key(NamedKey::ArrowDown);
    assert!(h.exists("City 77"));
    for off in [true, false] {
        change(&mut h, |s| s.off = off);
        h.settle();
        assert!(!h.exists("City 77"), "{off}");
    }
}

#[test]
fn what_was_half_typed_is_forgotten_when_that_becomes_impossible() {
    let mut h = harness(|s, _| {
        let time = Binding::new(Time::hm(9, 41), |s: &mut S, t: Time, _| s.log.push(format!("{t:?}")));
        let color = Binding::new(Color::BLACK, |s: &mut S, c: Color, _| s.log.push(format!("{c:?}")));
        let fields = column((time_picker(time).label("Time"), color_panel(color)));
        column((button("Other"), fields.el().disabled(s.off))).el()
    });
    for label in ["Time", "Hex code"] {
        let mut seen = Vec::new();
        for typed in ["", "1"] {
            let at = h.get(label).rect;
            h.click(pt(at.x + 14.0, at.center().y));
            h.type_text(typed);
            change(&mut h, |s| s.off = true);
            h.click_label("Other");
            change(&mut h, |s| s.off = false);
            h.settle();
            seen.push(format!("{:?}", h.drawn()));
        }
        assert!(seen[0] == seen[1], "{label}");
    }
}

#[test]
fn a_disabled_list_notices_that_focus_has_left() {
    let mut h = harness(|s, _| {
        let one = Binding::new(Some(2), |_: &mut S, _: Option<usize>, _| {});
        let rows = lazy_list(5, |_: &S, i| text(format!("row {i}"))).selection(one).size(200.0, 200.0);
        column((button("Other"), rows.el().disabled(s.off))).el()
    });
    let row = |h: &Harness<S>| h.drawn().iter().filter(|d| d.kind == "text").nth(3).unwrap().color;
    h.settle();
    let rest = row(&h);
    h.click_label("row 2");
    h.settle();
    assert_ne!(row(&h), rest);
    change(&mut h, |s| s.off = true);
    h.key(NamedKey::Tab);
    h.settle();
    let before = row(&h);
    change(&mut h, |_| {});
    assert_eq!(row(&h), before);
}

#[test]
fn an_editor_rests_beneath_still_fingers() {
    let mut h = harness(|s, _| text_editor(bind!(s.text)).label("Text").height(90.0).el());
    h.update(|s| s.text = "Line\n".repeat(40));
    h.click_label("Text");
    h.move_to(h.get("Text").rect.center());
    for (phase, y) in [(WheelPhase::Began, 0.0), (WheelPhase::Moved, -60.0)] {
        h.input(Input::Wheel { delta: pt(0.0, y), precise: true, phase });
    }
    h.type_text("a");
    h.settle();
}

#[test]
fn focus_does_not_go_beneath_an_alert() {
    let mut h = harness(|s, _| {
        let fields =
            column((text_field(bind!(s.text)).label("One"), text_field(bind!(s.other)).label("Two").key("two")));
        fields.alert(s.off, |s: &mut S, _| s.off = false, || dialog("Sure?").cancel("Keep"))
    });
    h.click_label("One");
    change(&mut h, |s| s.off = true);
    h.with_cx(|_, cx| cx.focus("two"));
    h.settle();
    assert_ne!(h.focused().unwrap().label, "Two");
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Two");
}

#[test]
fn what_is_in_use_when_another_tab_opens_has_been_let_go_on_return() {
    let mut h = harness(|s, _| {
        let field = text_field(bind!(s.text)).label("Name");
        let field = field.on_focus_change(|s: &mut S, on, _| s.log.push(format!("{on}")));
        let rows = lazy_list(100, |_: &S, i| text(format!("row {i}")).height(30.0));
        let first = column((field, button("Press"), rows.size(150.0, 150.0)));
        let page: El<S> = if s.off { text("Other").el() } else { first.el() };
        let tabs = [tab(false, icons::HOUSE, "First"), tab(true, icons::ELLIPSIS, "Second")];
        tab_view(tabs, bind!(s.off), page).el()
    });
    h.input(Input::System(SystemSettings { reduce_motion: true, ..Default::default() }));
    h.settle();
    h.run(3.0);
    let rest = h.drawn();
    let (press, row) = (center(&h, "Press"), center(&h, "row 2"));
    let there_and_back = |h: &mut Harness<S>, end: &dyn Fn(&mut Harness<S>)| {
        change(h, |s| s.off = true);
        h.settle();
        end(h);
        change(h, |s| s.off = false);
        h.input(Input::PointerLeft);
        h.settle();
        h.run(3.0);
        assert_eq!(format!("{:?}", h.drawn()), format!("{rest:?}"));
    };
    h.move_to(press);
    h.press();
    there_and_back(&mut h, &|h| h.release());
    h.move_to(row);
    wheel(&mut h, 0.0, -10.0, WheelPhase::Began);
    wheel(&mut h, 0.0, 10.0, WheelPhase::Moved);
    there_and_back(&mut h, &|h| wheel(h, 0.0, 0.0, WheelPhase::Ended));
    h.click_label("Name");
    there_and_back(&mut h, &|_| {});
    assert_eq!(h.state.log, ["true", "false"]);
    // It still works, and nobody hears of the past twice.
    h.click_label("Name");
    change(&mut h, |_| {});
    assert_eq!(h.focused().unwrap().label, "Name");
}

#[test]
fn a_swipe_ends_when_a_click_stops_something_else() {
    let mut h = harness(|s, _| {
        let rows = || lazy_list(1000, |_: &S, i| text(format!("row {i}")).height(30.0)).size(150.0, 300.0);
        let page = move |_: &u32| scroll_page("Next", row((rows(), text("Detail"))));
        navigation_stack(bind!(s.path), scroll_page("Home", text("Root")), page).el()
    });
    change(&mut h, |s| s.path = vec![1]);
    h.settle();
    let place = h.get("Detail").rect;
    let list = center(&h, "row 3");
    h.move_to(list);
    wheel(&mut h, 0.0, -10.0, WheelPhase::Began);
    for _ in 0..8 {
        wheel(&mut h, 0.0, -30.0, WheelPhase::Moved);
        h.run(0.016);
    }
    // With a speed, as from a finger, it coasts by itself on every system.
    wheel(&mut h, 0.0, -2000.0, WheelPhase::Ended);
    h.run(0.1);
    h.move_to(place.center());
    wheel(&mut h, 40.0, 0.0, WheelPhase::Began);
    wheel(&mut h, 60.0, 0.0, WheelPhase::Moved);
    // The list has come along.
    h.click(list + pt(100.0, 0.0));
    h.settle();
    assert_eq!((h.state.path.len(), h.get("Detail").rect), (1, place));
}

#[test]
fn a_popover_stays_in_place_when_its_page_is_covered() {
    let mut h = harness(|s, _| {
        let info = button("Info").popover(s.off, |s: &mut S, _| s.off = false, || text("Inside").size(60.0, 40.0));
        let root = scroll_page("Home", row((spacer(), info, spacer())));
        navigation_stack(bind!(s.path), root, |_| scroll_page("Next", text("Detail"))).el()
    });
    change(&mut h, |s| s.off = true);
    h.settle();
    let place = h.get("Inside").rect;
    change(&mut h, |s| s.path = vec![1]);
    h.settle();
    assert_eq!(place, h.get("Inside").rect);
}

/// Rows of which several can be selected, by what they stand for.
fn picked(s: &S, _: &ViewCx) -> El<S> {
    let selected: std::collections::HashSet<u32> = s.path.iter().copied().collect();
    let selected = Binding::new(selected, |s: &mut S, rows, _| {
        s.path = rows.into_iter().collect();
        s.path.sort();
    });
    lazy_list(s.rows.len(), |s: &S, i| text(format!("row {}", s.rows[i])).height(30.0))
        .row_key(|s: &S, i| s.rows[i])
        .selection_by_key(|s: &S, i| s.rows[i], selected)
        .el()
}
#[test]
fn rows_may_go_while_the_pointer_selects_them() {
    let mut h = harness(picked);
    change(&mut h, |s| s.rows = (0..60).collect());
    h.move_to(center(&h, "row 3"));
    h.press();
    h.move_to(center(&h, "row 5"));
    assert_eq!(h.state.path, [3, 4, 5]);
    // Rows arrive above, and the selection goes on from where it began.
    change(&mut h, |s| s.rows = [100].into_iter().chain(0..60).collect());
    let below = center(&h, "row 5");
    h.move_to(below);
    assert_eq!(h.state.path, [3, 4, 5]);
    // Held at the edge, it scrolls, and then everything goes.
    h.move_to(pt(200.0, 399.0));
    h.run(0.5);
    assert!(h.state.path.len() > 12 && h.state.path[0] == 3, "{:?}", h.state.path);
    for _ in 0..5 {
        h.step(0.016);
        h.update(|s| s.rows.truncate(4));
        h.update(|s| s.rows = (0..60).collect());
        h.update(|s| s.rows.clear());
    }
    h.release();
}
#[test]
fn hovered_rows_stay_hovered_when_the_view_is_built_again() {
    let mut h = harness(|s, _| {
        lazy_list(s.rows.len(), |_: &S, i| {
            text(format!("row {i}")).height(30.0).on_hover(|s: &mut S, on, _| s.log.push(on.to_string()))
        })
        .el()
    });
    h.move_to(center(&h, "row 4"));
    h.settle();
    change(&mut h, |s| s.n += 1);
    assert_eq!(h.state.log, ["true"]);
}
#[test]
fn rows_at_rest_do_not_move_when_the_view_is_built_again() {
    let mut h = harness(|s, _| {
        lazy_list(s.rows.len(), |s: &S, i| text(format!("row {i}")).height(30.0 + (i * s.n % 7) as f32 * 0.2))
            .starts_at_end()
            .el()
    });
    for n in 0..40 {
        h.input(Input::Resized { size: size(400.0, 400.0 + n as f32 * 0.4), scale: 1.25 });
        change(&mut h, |s| (s.n, s.rows) = (n, (0..50 + n as u32).collect()));
        h.run(1.5);
        h.settle();
        let places = |h: &Harness<S>| h.drawn().iter().map(|d| d.rect.y).collect::<Vec<_>>();
        let before = places(&h);
        change(&mut h, |_| {});
        assert_eq!(before, places(&h), "{n}");
    }
}

#[test]
fn a_list_on_its_way_to_a_row_follows_that_row() {
    let list = ListHandle::default();
    let l = list.clone();
    let mut h = harness(move |s, _| {
        let rows = lazy_list(s.rows.len(), |s: &S, i| text(format!("row {}", s.rows[i])).height(40.0));
        rows.row_key(|s: &S, i| s.rows[i]).handle(&l).el()
    });
    change(&mut h, |s| s.rows = (100..150).collect());
    list.jump_to(30);
    h.settle();
    list.scroll_to(20);
    change(&mut h, |_| {});
    // Older rows arrive in each frame.
    for n in 0..30 {
        h.run(1.0 / 60.0);
        change(&mut h, |s| s.rows.insert(0, 99 - n));
    }
    h.settle();
    assert_eq!(h.get("row 120").rect.y, 0.0);
}

#[test]
fn a_screen_reader_that_is_late_cannot_reach_beneath_an_alert() {
    let mut h = harness(|s, _| {
        button("Delete").on_press(|s: &mut S, _| s.n += 1).alert(
            s.off,
            |s: &mut S, _| s.off = false,
            || dialog("Sure?").cancel("Keep"),
        )
    });
    let target_node = h.get("Delete").id;
    change(&mut h, |s| s.off = true);
    for action in [accesskit::Action::Click, accesskit::Action::Focus] {
        let target_tree = accesskit::TreeId::ROOT;
        h.input(Input::Access(accesskit::ActionRequest { action, target_node, target_tree, data: None }));
    }
    assert_eq!((h.state.n, h.focused().unwrap().label.as_str()), (0, "Sure?"));
}
