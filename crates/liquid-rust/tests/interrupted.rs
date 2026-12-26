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
