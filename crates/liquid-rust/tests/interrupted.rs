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
