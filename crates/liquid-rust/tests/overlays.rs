//! Menus, pickers, sheets, alerts, popovers, tooltips and toasts, as users meet them.

use liquid_rust::*;

#[path = "../examples/overlays.rs"]
#[allow(dead_code)]
mod example;

#[derive(Default)]
struct S {
    log: Vec<&'static str>,
    open: bool,
    asking: bool,
    item: Option<u32>,
    choice: usize,
    toasts: Toasts<S>,
}
impl S {
    fn add(&mut self, s: &'static str) {
        self.log.push(s);
    }
}
fn harness(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    Harness::with_size(S::default(), 500.0, 400.0, view)
}
fn item(l: &'static str) -> MenuItem<S> {
    menu_item(l).on_select(move |s: &mut S, _| s.add(l))
}
fn file_menu() -> Menu<S> {
    menu([
        item("New").shortcut("cmd+n"),
        menu_header("Edit"),
        item("Copy").disabled(true).shortcut("cmd+c"),
        item("Cut").shortcut("cmd+x"),
        menu_item("Share").submenu(menu([item("Mail").shortcut("cmd+m"), item("Link"), item("Print")])),
        menu_separator(),
        item("Delete").destructive(),
    ])
}
/// The highlighted item, which is where keyboard focus is.
fn active(h: &Harness<S>) -> String {
    h.focused().filter(|f| f.role != accesskit::Role::Menu).map(|f| f.label).unwrap_or_default()
}
fn center(h: &Harness<S>, l: &str) -> Point {
    h.get(l).rect.center()
}
fn touch(h: &mut Harness<S>, phase: TouchPhase, pos: Point) {
    h.input(Input::Touch { id: 1, phase, pos });
}

// ---- menus ---------------------------------------------------------------------

#[test]
fn a_menu_button_opens_with_a_click_and_closes_after_a_choice() {
    let mut h = harness(|_, _| {
        row((menu_button("File", file_menu()), button("Other"))).position_in(Align::Start, Align::Start)
    });
    let b = h.get("File");
    assert_eq!(b.node.has_popup(), Some(accesskit::HasPopup::Menu));
    assert_eq!(b.node.is_expanded(), Some(false));
    h.click_label("File");
    let first = h.get("New");
    assert!(first.rect.y > b.rect.bottom(), "it opens below the button");
    assert!(h.state.log.is_empty() && active(&h).is_empty(), "nothing is chosen or highlighted yet");
    h.click_label("Copy");
    assert!(h.exists("New"), "a disabled item does nothing");
    h.click_label("Cut");
    assert_eq!(h.state.log, ["Cut"]);
    assert!(!h.exists("New"));
    // A click outside only closes the menu.
    h.click_label("File");
    h.click(pt(480.0, 390.0));
    assert!(!h.exists("New"));
    assert_eq!(h.state.log, ["Cut"]);
}

#[test]
fn press_drag_and_release_chooses_with_one_movement() {
    let mut h = harness(|_, _| menu_button("File", file_menu()).position_in(Align::Start, Align::Start));
    h.move_to(center(&h, "File"));
    h.press();
    h.run(0.1);
    for i in 0..=10 {
        // The menu is still on its way, and the hand follows what it sees.
        let to = center(&h, "Cut");
        h.move_to(pt(to.x, 20.0).lerp(to, i as f32 / 10.0));
        h.run(0.01);
    }
    h.release();
    assert_eq!(h.state.log, ["Cut"]);
}

#[test]
fn menus_work_with_the_keyboard_alone() {
    let mut h = harness(|_, _| menu_button("File", file_menu()).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert_eq!(active(&h), "New");
    h.key(NamedKey::ArrowDown);
    assert_eq!(active(&h), "Cut", "headers and disabled items are skipped");
    h.key(NamedKey::End);
    assert_eq!(active(&h), "Delete");
    h.key(NamedKey::ArrowDown);
    assert_eq!(active(&h), "New", "it goes around");
    h.type_text("sh");
    assert_eq!(active(&h), "Share");
    h.key(NamedKey::ArrowRight);
    h.settle();
    assert_eq!(active(&h), "Mail");
    h.key(NamedKey::ArrowLeft);
    h.settle();
    assert_eq!(active(&h), "Share");
    assert!(!h.exists("Mail"));
    h.key(NamedKey::Enter);
    h.settle();
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Tab);
    assert_eq!(active(&h), "Link", "Tab does not leave the menu");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["Link"]);
    h.settle();
    assert!(!h.exists("New"), "choosing in a submenu closes all of them");
    assert_eq!(h.focused().unwrap().label, "File", "focus returns to the button");
    h.key(NamedKey::Space);
    h.settle();
    h.key(NamedKey::Escape);
    h.settle();
    assert!(!h.exists("New"));
    assert_eq!(h.focused().unwrap().label, "File");
}

#[test]
fn typing_a_letter_repeatedly_cycles() {
    let m = || menu([item("Alpha"), item("Beta"), item("Bravo"), item("Charlie")]);
    let mut h = harness(move |_, _| menu_button("Names", m()).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    h.type_text("b");
    assert_eq!(active(&h), "Beta");
    h.type_text("b");
    assert_eq!(active(&h), "Bravo");
    h.run(1.2);
    h.type_text("c");
    assert_eq!(active(&h), "Charlie");
    h.type_text("zz");
    assert_eq!(active(&h), "Charlie", "no match changes nothing");
}

#[test]
fn submenus_open_after_a_moment_and_survive_diagonal_movement() {
    let mut h = harness(|_, _| menu_button("File", file_menu()).position_in(Align::Start, Align::Start));
    h.click_label("File");
    let share = h.get("Share").rect;
    h.move_to(pt(share.x + 30.0, share.center().y));
    assert!(!h.exists("Mail"));
    h.run(0.3);
    assert!(h.exists("Mail"));
    h.settle();
    // Straight to the last item, across the item below "Share".
    let (from, to) = (pt(share.right() - 30.0, share.center().y), center(&h, "Print"));
    h.move_to(from);
    assert!(h.get("Delete").rect.y < to.y + 30.0);
    for i in 1..=20 {
        h.move_to(from.lerp(to, i as f32 / 20.0));
        h.run(1.0 / 60.0);
    }
    h.settle();
    assert!(h.exists("Mail"));
    assert_eq!(active(&h), "Print");
    // Resting on another item closes it.
    h.move_to(center(&h, "Cut"));
    h.run(0.6);
    h.settle();
    assert!(!h.exists("Mail"));
    assert_eq!(active(&h), "Cut");
    // A click on the item opens the submenu right away.
    h.move_to(center(&h, "Share"));
    h.press();
    h.release();
    assert!(h.exists("Mail"));
}

#[test]
fn shortcuts_in_menus_work_while_the_menu_is_closed() {
    let mut h = harness(|_, _| menu_button("File", file_menu()).el());
    h.shortcut("cmd+n");
    h.shortcut("cmd+c");
    h.shortcut("cmd+m");
    assert_eq!(h.state.log, ["New", "Mail"], "disabled items stay silent, submenus count");
    h.click_label("File");
    h.shortcut("cmd+x");
    h.settle();
    assert_eq!(h.state.log.last(), Some(&"Cut"));
    assert!(!h.exists("New"), "and they close an open menu");
}

#[test]
fn context_menus_open_by_mouse_keyboard_and_long_press() {
    let mut h = harness(|_, _| {
        let b = button("Photo").on_press(|s: &mut S, _| s.add("pressed"));
        column((b.context_menu(file_menu()), button("Elsewhere"))).el()
    });
    let p = center(&h, "Photo");
    h.right_click(p);
    assert!(h.state.log.is_empty() && h.exists("Cut"), "releasing the button chooses nothing");
    h.click_label("Cut");
    assert_eq!(h.state.log, ["Cut"]);

    // The menu key, and shortcuts for the focused view only.
    h.shortcut("cmd+n");
    h.key(NamedKey::Tab);
    h.shortcut("cmd+n");
    assert_eq!(h.state.log, ["Cut", "New"]);
    h.shortcut("shift+f10");
    h.settle();
    assert_eq!(active(&h), "New");
    h.key(NamedKey::Escape);
    h.settle();

    // Resting a finger opens the menu and does not press the button.
    touch(&mut h, TouchPhase::Down, p);
    h.run(0.3);
    assert!(!h.exists("Cut"));
    h.run(0.4);
    h.settle();
    assert!(h.get("Cut").rect.h >= 38.0, "rows are large enough for fingers");
    touch(&mut h, TouchPhase::Up, p);
    h.settle();
    assert!(h.exists("Cut"));
    let cut = center(&h, "Cut");
    h.swipe(cut, cut, 0.05);
    h.settle();
    assert_eq!(h.state.log, ["Cut", "New", "Cut"]);
    // A short touch still presses.
    h.swipe(p, p, 0.05);
    assert_eq!(h.state.log.last(), Some(&"pressed"));
}

#[test]
fn the_innermost_context_menu_wins() {
    let mut h = harness(|_, _| {
        let inner = text("Inner").context_menu(menu([item("One")]));
        column((inner, text("Outer"))).fill().context_menu(menu([item("Two")]))
    });
    h.right_click(center(&h, "Inner"));
    assert!(h.exists("One") && !h.exists("Two"));
    h.key(NamedKey::Escape);
    h.settle();
    h.right_click(center(&h, "Outer"));
    assert!(h.exists("Two") && !h.exists("One"));
}

#[test]
fn things_without_controls_offer_their_menu_to_the_keyboard() {
    let mut h = harness(|_, _| {
        let more = || menu([item("Copy"), item("Delete")]);
        let photo = |name: &str| text("art").access_label(name).context_menu(more());
        let mail = card(button("Reply")).context_menu(more());
        column((grid(100.0, 8.0, [photo("Dusk"), photo("Dawn")]), mail)).el()
    });
    h.key(NamedKey::Tab);
    let dusk = h.focused().unwrap();
    assert_eq!((dusk.label.as_str(), dusk.node.has_popup()), ("Dusk", Some(accesskit::HasPopup::Menu)));
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.focused().unwrap().label, "Dawn");
    h.key(NamedKey::Enter);
    h.settle();
    h.screenshot("menu-by-enter");
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!((h.state.log.as_slice(), h.focused().unwrap().label.as_str()), (&["Copy"][..], "Dawn"));
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Reply", "the menu is in reach from there");
    assert!(h.nodes().iter().filter(|n| n.node.has_popup().is_some()).count() == 2);
}

#[test]
fn menus_that_do_not_fit_scroll() {
    let many = || menu((0..60).map(|i| menu_item(format!("Item {i}"))));
    let mut h = harness(move |_, _| menu_button("Many", many()).position_in(Align::Center, Align::Center));
    h.click_label("Many");
    let menu = h.nodes().into_iter().find(|n| n.role == accesskit::Role::Menu).unwrap().rect;
    assert!(menu.y >= 0.0 && menu.bottom() <= 400.0, "{menu:?}");
    h.key(NamedKey::End);
    h.settle();
    let last = h.get("Item 59").rect;
    assert!(menu.contains(last.center()), "{last:?}");
    h.wheel(menu.center(), 5000.0);
    assert!(menu.contains(center(&h, "Item 0")));
}

#[test]
fn a_long_menu_scrolls_while_the_pointer_is_at_its_edge() {
    let many = || menu((0..60).map(|i| menu_item(format!("Item {i}")).on_select(move |s: &mut S, _| s.choice = i)));
    let mut h = harness(move |_, _| menu_button("Many", many()).position_in(Align::Center, Align::Start));
    // Pressed, dragged to the end of the menu and held there.
    h.move_to(center(&h, "Many"));
    h.press();
    h.run(0.2);
    let menu = h.nodes().into_iter().find(|n| n.role == accesskit::Role::Menu).unwrap().rect;
    h.move_to(menu.center());
    h.run(0.5);
    let y = |h: &Harness<S>| h.get("Item 5").rect.y;
    let before = y(&h);
    h.run(0.5);
    assert_eq!(y(&h), before, "nothing moves in the middle");
    let edge = pt(menu.center().x, menu.bottom() - 4.0);
    h.move_to(edge);
    let mut last = before;
    for _ in 0..30 {
        h.step(1.0 / 60.0);
        assert!((0.0..15.0).contains(&(last - y(&h))), "it moves smoothly");
        last = y(&h);
    }
    assert!(last < before - 100.0);
    h.run(8.0);
    let at = |h: &Harness<S>, l: &str| h.get(l).rect;
    assert!(menu.contains(at(&h, "Item 59").center()), "to the very end");
    let under = (0..60).find(|i| at(&h, &format!("Item {i}")).contains(edge - pt(0.0, 4.0))).unwrap();
    h.move_to(edge - pt(0.0, 4.0));
    h.release();
    assert_eq!(h.state.choice, under);
}

#[test]
fn a_menu_can_stay_open_and_closes_with_the_window_size() {
    let mut h = harness(|s, _| {
        let on = s.open;
        let check = menu_item("Wrap").checked(on).keep_open().on_select(move |s: &mut S, _| s.open = !on);
        menu_button("View", menu([check])).el()
    });
    h.click_label("View");
    h.click_label("Wrap");
    assert!(h.state.open);
    let n = h.get("Wrap");
    assert_eq!(n.role, accesskit::Role::MenuItemCheckBox);
    assert_eq!(n.node.toggled(), Some(accesskit::Toggled::True));
    h.resize(480.0, 400.0);
    assert!(!h.exists("Wrap"));
}

// ---- menu bar ------------------------------------------------------------------

fn bar() -> El<S> {
    let edit = menu([item("Undo"), item("Redo")]);
    column((menu_bar([("File", file_menu()), ("Edit", edit)]), button("Body"))).el()
}

#[test]
fn an_open_menu_bar_follows_the_pointer_and_the_arrow_keys() {
    let mut h = harness(|_, _| bar());
    h.move_to(center(&h, "Edit"));
    assert!(!h.exists("Undo"), "hovering opens nothing at first");
    let (file, edit) = (center(&h, "File"), center(&h, "Edit"));
    h.click(file);
    assert!(h.exists("New"));
    h.move_to(edit);
    h.settle();
    assert!(h.exists("Undo") && !h.exists("New"));
    h.key(NamedKey::ArrowLeft);
    h.settle();
    assert_eq!(active(&h), "New");
    h.key(NamedKey::ArrowRight);
    h.settle();
    assert_eq!(active(&h), "Undo");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["Undo"]);
    h.settle();
    assert!(!h.exists("Undo"));
    // Another click on the title closes the menu.
    h.click(file);
    h.click(file);
    assert!(!h.exists("New"));
    h.shortcut("cmd+n");
    assert_eq!(h.state.log, ["Undo", "New"]);
}

#[test]
#[cfg(not(target_os = "macos"))]
fn the_menu_bar_can_be_reached_with_alt() {
    let mut h = harness(|_, _| bar());
    // Only one title takes part in Tab navigation.
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Body");
    h.key(NamedKey::Alt);
    h.settle();
    assert_eq!(h.focused().unwrap().label, "File");
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.focused().unwrap().label, "Edit");
    h.key(NamedKey::Escape);
    assert_eq!(h.focused().unwrap().label, "Body", "focus returns to where it was");
    h.shortcut("alt+e");
    h.settle();
    assert_eq!(active(&h), "Undo");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!(h.state.log, ["Redo"]);
    assert_eq!(h.focused().unwrap().label, "Body");
    h.key(NamedKey::F10);
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert_eq!(active(&h), "New");
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Body");
}

#[test]
fn a_narrow_menu_bar_moves_its_menus_into_one() {
    let mut h = harness(|_, _| bar());
    h.resize(70.0, 400.0);
    h.settle();
    assert!(!h.exists("File"));
    h.resize(500.0, 400.0);
    assert!(h.exists("File") && !h.exists("Menu"));
}

// ---- picker --------------------------------------------------------------------

fn numbers(s: &S) -> El<S> {
    let all = ["Zero", "One", "Two", "Three", "Four"].into_iter().enumerate();
    picker(all, bind!(s.choice)).label("Number").on_change(|s, _, _| s.add("changed")).el()
}

#[test]
fn a_picker_opens_over_its_current_choice() {
    let mut h = harness(|s, _| numbers(s).center());
    h.state.choice = 2;
    h.resize(500.0, 401.0);
    let b = h.get("Number");
    assert_eq!((b.role, b.value.as_deref()), (accesskit::Role::ComboBox, Some("Two")));
    h.click(b.rect.center());
    let two = h.get("Two");
    assert!((two.rect.center().y - b.rect.center().y).abs() < 1.0, "{:?} {:?}", two.rect, b.rect);
    assert_eq!(active(&h), "Two");
    assert_eq!(two.node.toggled(), Some(accesskit::Toggled::True));
    h.click_label("Two");
    assert!(h.state.log.is_empty(), "choosing the same value is not a change");
    h.click(b.rect.center());
    h.click_label("Four");
    assert_eq!((h.state.choice, h.state.log.len()), (4, 1));
    let after = h.get("Number");
    assert_eq!(after.value.as_deref(), Some("Four"));
    assert_eq!(after.rect.w, b.rect.w, "the width does not depend on the choice");
}

#[test]
fn a_picker_near_the_edge_stays_in_the_window() {
    let mut h = harness(|s, _| numbers(s).position_in(Align::End, Align::Start));
    h.state.choice = 4;
    h.resize(500.0, 401.0);
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert!(h.get("Zero").rect.y >= 8.0);
    h.type_text("on");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.choice, 1);
}

#[test]
fn assistive_technology_can_step_a_picker() {
    let mut h = harness(|s, _| numbers(s));
    let id = h.nodes().last().unwrap().node.children()[0];
    let mut act = |action, data| {
        let target_tree = accesskit::TreeId::ROOT;
        h.input(Input::Access(accesskit::ActionRequest { action, target_tree, target_node: id, data }));
        h.state.choice
    };
    assert_eq!(act(accesskit::Action::Decrement, None), 0);
    assert_eq!(act(accesskit::Action::Increment, None), 1);
    let value = accesskit::ActionData::Value("Three".into());
    assert_eq!(act(accesskit::Action::SetValue, Some(value)), 3);
}

#[test]
fn empty_menus_and_pickers_are_harmless() {
    let mut h = harness(|_, _| {
        let none: Vec<(usize, &str)> = Vec::new();
        let empty = menu_button("Empty", menu([])).context_menu(menu([]));
        let sub = menu_button("Sub", menu([menu_item("Nothing").submenu(menu([])), menu_separator()]));
        let missing = picker([(1, "One")], 7).placeholder("Pick one");
        column((empty, sub, picker(none, 0).label("None"), missing.label("Missing"))).el()
    });
    for l in ["Empty", "None"] {
        h.click_label(l);
        assert!(h.exists("Empty"), "nothing opened");
    }
    h.right_click(center(&h, "Empty"));
    h.click_label("Sub");
    h.click_label("Nothing");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Enter);
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(h.get("Missing").value.as_deref(), Some("Pick one"));
    h.click_label("Missing");
    h.click_label("One");
}

// ---- sheets --------------------------------------------------------------------

const RED: Color = Color::rgb(1.0, 0.0, 0.0);
fn page(s: &S, make: impl Fn(Sheet<S>) -> Sheet<S>) -> El<S> {
    let inside = column((
        View::<S>::size((), 60.0, 60.0).background(RED, 0.0),
        menu_button("Options", menu([item("Option")])),
        button("Done").on_press(|s: &mut S, _| s.open = false),
    ));
    button("Open").on_press(|s: &mut S, _| s.open = true).center().sheet(
        s.open,
        |s: &mut S, _| {
            s.add("dismissed");
            s.open = false;
        },
        || make(sheet(inside).title("Settings")),
    )
}
fn red_pixels(h: &mut Harness<S>) -> usize {
    h.render().data.chunks(4).filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60).count()
}

#[test]
fn sheets_follow_the_state_of_the_app() {
    let mut h = harness(|s, _| page(s, |s| s));
    let mut h2 = Harness::with_size(S::default(), 900.0, 600.0, |s, _| page(s, |s| s));
    h.click_label("Open");
    assert!(h.exists("Done") && !h.exists("Open"));
    h.click_label("Done");
    assert!(!h.exists("Done") && h.state.log.is_empty(), "the app closed it itself");
    for close in 0..3 {
        h2.click_label("Open");
        let r = h2.nodes().into_iter().find(|n| n.role == accesskit::Role::Dialog).unwrap().rect;
        assert!((r.center().x - 450.0).abs() < 1.0 && (r.center().y - 300.0).abs() < 1.0, "a centred card: {r:?}");
        assert_eq!(h2.focused().unwrap().label, "Options", "focus starts in the content");
        match close {
            0 => h2.key(NamedKey::Escape),
            1 => h2.click(pt(5.0, 5.0)),
            _ => h2.click_label("Close"),
        }
        assert!(!h2.exists("Done"));
        assert_eq!(h2.state.log.len(), close + 1);
        h2.settle();
    }
}

#[test]
fn a_closing_sheet_keeps_its_content_while_it_moves_out() {
    let mut h = harness(|s, _| page(s, |s| s));
    h.click_label("Open");
    assert!(red_pixels(&mut h) > 3000);
    h.key(NamedKey::Escape);
    h.run(0.04);
    assert!(!h.state.open);
    assert!(red_pixels(&mut h) > 1000, "still visible on its way out");
    h.settle();
    assert_eq!(red_pixels(&mut h), 0);
}

#[test]
fn a_menu_in_a_sheet_closes_before_the_sheet() {
    let mut h = harness(|s, _| page(s, |s| s));
    h.click_label("Open");
    h.click_label("Options");
    assert!(h.exists("Option"));
    h.click(pt(5.0, 5.0));
    assert!(h.state.open && h.exists("Done") && !h.exists("Option"));
    h.click_label("Options");
    h.click_label("Option");
    assert!(h.state.open && h.state.log == ["Option"]);
}

#[test]
fn a_bottom_sheet_can_be_dragged_away() {
    let mut h = harness(|s, _| page(s, |s| s));
    let dialog = |h: &Harness<S>| h.nodes().into_iter().find(|n| n.role == accesskit::Role::Dialog).unwrap().rect;
    h.click_label("Open");
    let r = dialog(&h);
    assert!(r.bottom() > 380.0, "{r:?}");
    let grab = pt(r.center().x, r.y + 9.0);
    h.drag(grab, grab + pt(0.0, 30.0));
    h.settle();
    assert!(h.state.open);
    assert_eq!(dialog(&h), r, "it springs back");
    h.drag(grab, grab + pt(0.0, r.h * 0.8));
    assert!(!h.state.open);
    // A finger can start anywhere in the sheet.
    h.settle();
    h.click_label("Open");
    let p = pt(r.right() - 40.0, r.bottom() - 60.0);
    h.swipe(p, p + pt(0.0, 50.0), 0.05);
    h.settle();
    assert!(!h.state.open, "a quick flick is enough");
}

#[test]
fn detents_are_heights_a_sheet_can_rest_at() {
    let mut h = harness(|s, _| page(s, |s| s.detents([0.9, 0.5, f32::NAN]).dismissable(false)));
    let rect = |h: &Harness<S>| h.nodes().into_iter().find(|n| n.role == accesskit::Role::Dialog).unwrap().rect;
    h.click_label("Open");
    assert!(!h.exists("Close"));
    assert_eq!(rect(&h).h, 200.0);
    let grab = pt(250.0, rect(&h).y + 9.0);
    h.drag(grab, grab - pt(0.0, 120.0));
    assert_eq!(rect(&h).h, 360.0);
    // A tap on the grabber goes to the next one.
    h.click(pt(250.0, rect(&h).y + 9.0));
    assert_eq!(rect(&h).h, 200.0);
    // This one cannot be thrown away.
    h.drag(grab, grab + pt(0.0, 190.0));
    h.key(NamedKey::Escape);
    h.click(pt(3.0, 3.0));
    assert!(h.state.open && rect(&h).h == 200.0);
}

#[test]
fn an_item_can_be_presented_directly() {
    let mut h = harness(|s, _| {
        text("Page")
            .sheet_for(s.item.as_ref(), |s: &mut S, _| s.item = None, |i| text(format!("Item {i}")).el())
            .alert_for(s.item.filter(|i| *i > 9), |s: &mut S, _| s.item = None, |i| dialog(format!("{i} is a lot")))
    });
    h.state.item = Some(3);
    h.resize(500.0, 401.0);
    assert!(h.exists("Item 3"));
    h.state.item = Some(10);
    h.resize(500.0, 400.0);
    h.settle();
    h.get("10 is a lot");
    h.click_label("OK");
    assert_eq!(h.state.item, None);
}

// ---- alerts --------------------------------------------------------------------

fn asking(s: &S, make: impl Fn() -> Dialog<S>) -> El<S> {
    button("Ask").on_press(|s: &mut S, _| s.asking = true).el().alert(
        s.asking,
        |s: &mut S, _| {
            s.asking = false;
            s.add("closed");
        },
        make,
    )
}

#[test]
fn enter_and_escape_answer_an_alert() {
    let save = || {
        dialog("Save changes?")
            .message("They are lost otherwise.")
            .cancel("Cancel")
            .destructive_action("Discard", |s: &mut S, _| s.add("discard"))
            .default_action("Save", |s: &mut S, _| s.add("save"))
    };
    let mut h = harness(move |s, _| asking(s, save));
    h.click_label("Ask");
    let n = h.nodes().into_iter().find(|n| n.role == accesskit::Role::AlertDialog).unwrap();
    assert!(n.focused && n.node.is_modal());
    assert_eq!(n.node.description(), Some("They are lost otherwise."));
    h.click(pt(3.0, 3.0));
    assert!(h.state.asking, "clicking elsewhere is not an answer");
    let y = |l: &str| h.get(l).rect.y;
    assert!(y("Save") < y("Discard") && y("Discard") < y("Cancel"));
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["save", "closed"]);
    h.settle();
    h.click_label("Ask");
    h.key(NamedKey::Escape);
    assert_eq!(h.state.log, ["save", "closed", "closed"]);
    h.settle();
    h.click_label("Ask");
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Discard");
    h.key(NamedKey::Space);
    assert_eq!(h.state.log[3..], ["discard", "closed"]);
}

#[test]
fn enter_never_deletes() {
    let delete = || dialog("Delete?").destructive_action("Delete", |s: &mut S, _| s.add("deleted")).cancel("Keep");
    let mut h = harness(move |s, _| asking(s, delete));
    h.click_label("Ask");
    let (keep, delete) = (h.get("Keep").rect, h.get("Delete").rect);
    assert!(keep.y == delete.y && keep.right() < delete.x, "two short buttons sit side by side");
    h.key(NamedKey::Enter);
    assert!(h.state.asking && h.state.log.is_empty());
    h.click_label("Delete");
    assert_eq!(h.state.log, ["deleted", "closed"]);
}

#[test]
fn an_alert_can_contain_controls() {
    let rename = || {
        dialog("Rename")
            .content(button("Field").on_press(|s: &mut S, _| s.add("field")))
            .default_action("Rename", |s: &mut S, _| s.add("rename"))
            .cancel("Cancel")
    };
    let mut h = harness(move |s, _| asking(s, rename));
    h.click_label("Ask");
    assert_eq!(h.focused().unwrap().label, "Field");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["field"], "the control comes first");
}

#[test]
fn a_very_long_message_leaves_room_for_the_buttons() {
    let long = || dialog("Terms").message("All of this is important. ".repeat(200)).default_action("Agree", |_, _| {});
    let mut h = Harness::with_size(S::default(), 260.0, 300.0, move |s, _| asking(s, long));
    h.click_label("Ask");
    let agree = h.get("Agree").rect;
    assert!(agree.bottom() < 300.0 && agree.h > 30.0, "{agree:?}");
}

#[test]
fn action_sheets_point_at_their_button_or_rise_from_the_bottom() {
    let view = |s: &S, _: &ViewCx| {
        let choices = || {
            dialog("Export as")
                .action("Images", |s: &mut S, _| s.add("images"))
                .action("Archive", |s: &mut S, _| s.add("archive"))
                .cancel("Cancel")
        };
        let b = button("Export").on_press(|s: &mut S, _| s.asking = true);
        b.action_sheet(s.asking, |s: &mut S, _| s.asking = false, choices).position_in(Align::Center, Align::Start)
    };
    let mut wide = Harness::with_size(S::default(), 900.0, 600.0, view);
    wide.click_label("Export");
    assert!(wide.get("Archive").rect.y < 250.0 && !wide.exists("Cancel"));
    wide.click(pt(5.0, 590.0));
    assert!(!wide.state.asking);
    let mut narrow = Harness::with_size(S::default(), 390.0, 700.0, view);
    narrow.click_label("Export");
    assert!(narrow.get("Cancel").rect.bottom() > 660.0);
    narrow.click_label("Archive");
    assert_eq!(narrow.state.log, ["archive"]);
    assert!(!narrow.state.asking);
}

/// The next letter would otherwise replace the whole text.
#[test]
fn typing_goes_on_where_it_was_before_an_alert() {
    struct Name(String, bool);
    let mut h = Harness::with_size(Name("Tea and milk".into(), false), 400.0, 300.0, |n: &Name, _: &ViewCx| {
        text_field(bind!(n.0)).label("Name").shortcut("cmd+k", |n: &mut Name, _| n.1 = true).alert(
            n.1,
            |n: &mut Name, _| n.1 = false,
            || dialog("Sure?").cancel("No"),
        )
    });
    let ask = |h: &mut Harness<Name>| {
        h.shortcut("cmd+k");
        h.settle();
        h.key(NamedKey::Escape);
        h.settle();
    };
    h.click_label("Name");
    h.key(NamedKey::Home);
    ask(&mut h);
    h.type_text("Hot ");
    assert_eq!(h.state.0, "Hot Tea and milk");
    h.key_with(NamedKey::End, Modifiers::SHIFT);
    ask(&mut h);
    h.type_text("water");
    assert_eq!(h.state.0, "Hot water", "what was selected still is");
}

// ---- popover and tooltip -------------------------------------------------------

#[test]
fn a_popover_follows_its_view_when_the_page_scrolls() {
    for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft] {
        let mut h = harness(|s, _| {
            let b = button("Info").on_press(|s: &mut S, _| s.open = true);
            let b = b.popover(
                s.open,
                |s: &mut S, _| s.open = false,
                || popover(text("Inside").size(60.0, 40.0)).side(Edge::Bottom),
            );
            scroll(column((spacer().height(150.0), b, spacer().height(900.0)))).el()
        });
        h.settings(Settings { direction: Some(direction), ..Default::default() });
        h.key(NamedKey::Tab);
        h.move_to(pt(20.0, 20.0));
        h.input(Input::Wheel { delta: pt(0.0, -60.0), precise: false, phase: WheelPhase::Moved });
        h.step(0.016);
        // The page still moves when the popover opens.
        h.key(NamedKey::Enter);
        h.settle();
        let place = h.get("Inside").rect;
        h.update(|_| {});
        assert_eq!(place, h.get("Inside").rect);
    }
}
#[test]
fn a_popover_sits_next_to_its_view() {
    let mut h = harness(|s, _| {
        let b = button("Info").on_press(|s: &mut S, _| s.open = true);
        b.popover(s.open, |s: &mut S, _| s.open = false, || popover(button("Inside")).side(Edge::Bottom))
            .position_in(Align::Center, Align::End)
    });
    h.click_label("Info");
    assert!(h.get("Inside").rect.bottom() < 368.0, "no room below, so it is above");
    assert_eq!(h.focused().unwrap().label, "Inside");
    h.click(pt(5.0, 5.0));
    assert!(!h.state.open);
}

/// The pointer goes through a tooltip while it appears, too, even where it covers its own view.
#[test]
fn a_tooltip_does_not_take_the_pointer_from_what_it_explains() {
    let mut h = Harness::with_size(S::default(), 200.0, 60.0, |_: &S, _: &ViewCx| {
        let explained = "A long explanation in many words that need more than a line";
        button("Big").on_press(|s: &mut S, _| s.add("big")).tooltip(explained).width(200.0).height(60.0)
    });
    h.move_to(pt(100.0, 30.0));
    let mut there = Vec::new();
    for _ in 0..120 {
        h.run(1.0 / 60.0);
        there.push(h.nodes().iter().any(|n| n.role == accesskit::Role::Tooltip));
        assert_eq!(h.find("Big").map(|b| b.rect.w), Some(200.0));
    }
    assert_eq!(there.windows(2).filter(|w| w[0] != w[1]).count(), 1, "it appears once and stays");
    // It has just begun to appear.
    for frames in 0..12 {
        h.move_to(pt(100.0, 90.0));
        h.input(Input::PointerLeft);
        h.run(2.0);
        h.move_to(pt(100.0, 30.0));
        while !h.nodes().iter().any(|n| n.role == accesskit::Role::Tooltip) {
            h.run(1.0 / 60.0);
        }
        h.run(frames as f64 / 60.0);
        h.press();
        h.release();
        assert_eq!(std::mem::take(&mut h.state.log), ["big"], "after {frames} frames");
    }
}

#[test]
fn tooltips_wait_once_and_never_get_in_the_way() {
    let mut h = harness(|_, _| {
        row((
            button("One").on_press(|s: &mut S, _| s.add("one")).tooltip("First"),
            button("Two").tooltip("Second").disabled(true),
            text("Far").offset(200.0, 200.0),
        ))
        .el()
    });
    h.key(NamedKey::Tab);
    h.run(1.0);
    h.move_to(center(&h, "One"));
    h.run(0.4);
    assert!(!h.exists("First"));
    h.run(0.4);
    let tip = h.get("First");
    assert_eq!(tip.role, accesskit::Role::Tooltip);
    assert_eq!(h.focused().unwrap().label, "One", "focus stays");
    h.move_to(center(&h, "Two"));
    h.run(0.05);
    assert!(h.exists("Second") && !h.exists("First"), "neighbours show theirs at once");
    h.move_to(pt(490.0, 390.0));
    h.run(1.0);
    assert!(!h.exists("Second"));
    h.move_to(center(&h, "One"));
    h.run(0.1);
    assert!(!h.exists("First"), "after a while the delay is back");
    h.run(0.7);
    h.press();
    h.run(0.05);
    assert!(!h.exists("First"));
    h.release();
    h.run(1.0);
    assert_eq!(h.state.log, ["one"]);
    assert!(!h.exists("First"), "it stays away until the pointer comes back");
    h.move_to(pt(490.0, 390.0));
    h.run(1.0);
    h.move_to(center(&h, "One"));
    h.run(0.8);
    h.key(NamedKey::Shift);
    h.run(0.05);
    assert!(!h.exists("First"), "keys hide it, too");
}

#[test]
fn buttons_without_words_say_what_they_do() {
    let mut h = harness(|_, _| {
        let b = |i, name: &'static str| icon_button(i, name).on_press(move |s: &mut S, _| s.add(name));
        let look = segmented([(0, icons::LIST, "List"), (1, icons::GRID_2X2, "Grid")], 0).icons_only();
        let words = button("Save").on_press(|s: &mut S, _| s.add("Save"));
        row((
            b(icons::PLUS, "Add"),
            b(icons::REPLY, "Reply").hotkey("ctrl+r"),
            b(icons::TRASH, "Delete").tooltip("Moves it to the bin"),
            b(icons::X, "Off").hotkey("ctrl+o").disabled(true),
            words.hotkey("ctrl+s"),
            look,
        ))
        .el()
    });
    let tip = |h: &mut Harness<S>, at: &str| {
        h.move_to(pt(490.0, 390.0));
        h.run(1.0);
        h.move_to(center(h, at));
        h.run(0.8);
        let all = h.nodes().into_iter().filter(|n| n.role == accesskit::Role::Tooltip);
        let all: Vec<_> = all.map(|n| (n.label.clone(), n.node.keyboard_shortcut().unwrap_or("").to_owned())).collect();
        assert!(all.len() < 2, "{all:?}");
        all.into_iter().next().unwrap_or_default()
    };
    let is = |label: &str, keys: &str| (label.to_owned(), keys.to_owned());
    assert_eq!(tip(&mut h, "Add"), is("Add", ""));
    assert_eq!(tip(&mut h, "Reply").0, "Reply");
    h.screenshot("tooltip-shortcut");
    assert!(tip(&mut h, "Reply").1.contains('R'));
    assert_eq!(tip(&mut h, "Delete"), is("Moves it to the bin", ""), "the app knows better");
    assert!(tip(&mut h, "Save").1.contains('S'), "a visible label need not be repeated");
    assert_eq!(tip(&mut h, "Grid"), is("Grid", ""));
    for keys in ["ctrl+r", "ctrl+o", "ctrl+s"] {
        h.shortcut(keys);
    }
    assert_eq!(h.state.log, ["Reply", "Save"]);
    assert!(h.get("Reply").node.keyboard_shortcut().is_some());
}

// ---- toasts --------------------------------------------------------------------

fn with_toasts(s: &S) -> El<S> {
    let page = button("Page").on_press(|s: &mut S, _| s.add("page")).center();
    layers((page, toasts(&s.toasts, |s: &mut S| &mut s.toasts)))
}
/// Applies changes that a test made to the state directly.
fn refresh(h: &mut Harness<S>) {
    h.input(Input::WindowActive(true));
}

#[test]
fn toasts_leave_by_themselves_unless_someone_reads_them() {
    let mut h = harness(|s, _| with_toasts(s));
    h.run(30.0);
    h.state.toasts.push("Saved");
    refresh(&mut h);
    h.settle();
    let t = h.nodes().into_iter().find(|n| n.role == accesskit::Role::Status).unwrap();
    assert_eq!((t.label.as_str(), t.node.live()), ("Saved", Some(accesskit::Live::Polite)));
    assert!(t.rect.bottom() <= 390.0 && (t.rect.center().x - 250.0).abs() < 1.0);
    h.click_label("Page");
    assert_eq!(h.state.log, ["page"], "the rest of the window stays usable");
    h.run(1.0);
    h.move_to(t.rect.center());
    h.run(10.0);
    assert!(h.exists("Saved"), "the pointer holds it");
    h.move_to(pt(5.0, 5.0));
    h.run(0.8);
    assert!(h.exists("Saved"));
    h.run(4.0);
    h.settle();
    assert!(!h.exists("Saved") && h.state.toasts.is_empty());
}

#[test]
fn toasts_queue_and_can_be_updated() {
    let mut h = harness(|s, _| with_toasts(s));
    let id = h.state.toasts.push(toast("Uploading").persistent());
    for t in ["a", "b", "c"] {
        h.state.toasts.push(t);
    }
    refresh(&mut h);
    h.settle();
    assert!(h.exists("Uploading") && h.exists("b") && !h.exists("c"));
    assert!(h.get("b").rect.y > h.get("a").rect.y, "new ones appear at the edge");
    h.run(6.0);
    assert!(h.exists("c") && !h.exists("a"), "the next one moves up");
    h.run(6.0);
    assert!(h.exists("Uploading"));
    h.state.toasts.update(id, toast("Upload failed").kind(ToastKind::Error));
    refresh(&mut h);
    let t = h.nodes().into_iter().find(|n| n.role == accesskit::Role::Alert).unwrap();
    assert_eq!(t.node.live(), Some(accesskit::Live::Assertive));
    h.run(6.0);
    h.settle();
    assert!(h.state.toasts.is_empty());
}

#[test]
fn toasts_can_be_answered_or_swiped_away() {
    let mut h = harness(|s, _| with_toasts(s));
    let undo = || toast("Deleted").action("Undo", |s: &mut S, _| s.add("undo"));
    h.state.toasts.push(undo());
    refresh(&mut h);
    h.settle();
    h.click_label("Undo");
    assert_eq!(h.state.log, ["undo"]);
    assert!(h.state.toasts.is_empty());
    for d in [pt(160.0, 0.0), pt(-160.0, 0.0), pt(0.0, 60.0)] {
        h.state.toasts.push(undo());
        refresh(&mut h);
        h.settle();
        let p = h.get("Deleted").rect.center();
        h.drag(p, p + pt(0.0, -30.0));
        assert!(h.exists("Deleted"), "a small pull springs back");
        h.swipe(p, p + d, 0.1);
        h.settle();
        assert!(h.state.toasts.is_empty(), "{d:?}");
    }
    // Two fingers on a trackpad, first too little and then enough.
    h.state.toasts.push(undo());
    refresh(&mut h);
    h.settle();
    h.move_to(h.get("Deleted").rect.center());
    for (way, stays) in [(30.0, true), (160.0, false)] {
        h.input(Input::Wheel { delta: Point::ZERO, precise: true, phase: WheelPhase::Began });
        for _ in 0..20 {
            h.input(Input::Wheel { delta: pt(way / 20.0, 0.1), precise: true, phase: WheelPhase::Moved });
            h.step(1.0 / 120.0);
        }
        h.step(0.2);
        h.input(Input::Wheel { delta: Point::ZERO, precise: true, phase: WheelPhase::Ended });
        assert_eq!(!h.state.toasts.is_empty(), stays, "{way}");
        h.run(0.5);
    }
    h.settle();
    h.state.toasts.push(toast("Working").persistent());
    refresh(&mut h);
    h.settle();
    h.click_label("Dismiss");
    assert!(h.state.toasts.is_empty());
}

#[test]
fn a_new_toast_takes_no_press_that_was_meant_for_another() {
    let mut h = harness(|s, _| with_toasts(s));
    h.update(|s| s.toasts.push(toast("One").undo(|s: &mut S, _| s.add("one"))));
    h.settle();
    let undo = h.get("Undo").rect.center();
    h.update(|s| s.toasts.push(toast("Two").undo(|s: &mut S, _| s.add("two"))));
    // The first one has hardly moved yet, and the second one cannot be seen.
    h.step(1.0 / 120.0);
    h.move_to(undo);
    h.press();
    h.release();
    assert_eq!(h.state.log, ["one"]);
}

#[test]
fn what_toasts_are_about_can_be_undone_when_they_are_gone() {
    let mut h = harness(|s, _| {
        let page = text_field(Binding::new(String::new(), |_: &mut S, _, _| {})).label("Name");
        layers((page, toasts(&s.toasts, |s: &mut S| &mut s.toasts)))
    });
    for name in ["one", "two", "three"] {
        h.update(|s| {
            s.toasts.push(toast(name).undo(move |s: &mut S, _| s.add(name)));
        });
    }
    h.settle();
    h.shortcut("cmd+z");
    assert_eq!((&h.state.log[..], h.state.toasts.len()), (&["three"][..], 2), "the last one, and its toast goes");
    h.run(30.0);
    assert!(h.state.toasts.is_empty());
    h.click_label("Name");
    h.shortcut("cmd+z");
    assert_eq!(h.state.log, ["three", "two"], "from a field that has nothing to undo, too");
    h.update(|s| {
        s.toasts.push(toast("four").undo(|s: &mut S, _| s.add("four")));
    });
    h.settle();
    h.click_label("Undo");
    h.shortcut("cmd+z");
    h.shortcut("cmd+z");
    assert_eq!(h.state.log, ["three", "two", "four", "one"], "each of them once");
}

#[test]
fn toasts_stay_usable_above_a_sheet() {
    let mut h = Harness::with_size(S::default(), 900.0, 600.0, |s: &S, _| {
        layers((page(s, |s| s), toasts(&s.toasts, |s: &mut S| &mut s.toasts)))
    });
    h.click_label("Open");
    h.state.toasts.push(toast("Offline").action("Retry", |s: &mut S, _| s.add("retry")));
    refresh(&mut h);
    h.settle();
    h.click_label("Retry");
    assert_eq!(h.state.log, ["retry"]);
    assert!(h.state.open);
}

// ---- everything together -------------------------------------------------------

#[test]
fn the_example_works_and_survives_tiny_windows() {
    for (w, height) in [(860.0, 620.0), (390.0, 700.0), (60.0, 40.0), (1.0, 1.0)] {
        let mut h = Harness::with_size(example::State::default(), w, height, example::view);
        for s in ["cmd+n", "cmd+e"] {
            h.shortcut(s);
            h.settle();
            h.key(NamedKey::Escape);
            h.settle();
        }
        h.state.deleting = Some(1);
        h.state.toasts.push("Hello");
        h.right_click(pt(w / 2.0, height / 2.0));
        h.settle();
        h.key(NamedKey::Escape);
        h.run(5.0);
        h.settle();
        assert!(!h.is_animating());
    }
    let mut h = Harness::with_size(example::State::default(), 860.0, 620.0, example::view);
    h.right_click(h.get("Lagoon").rect.center());
    h.click_label("Delete…");
    h.click_label("Delete");
    assert!(!h.exists("Lagoon"));
    h.click_label("Undo");
    assert!(h.exists("Lagoon"));
    h.shortcut("cmd+n");
    h.settle();
    h.click_label("Coral");
    h.click_label("Orchid");
    h.click_label("Create");
    assert_eq!(h.state.papers.len(), 7);
    assert_eq!(h.state.papers[6].name, "Orchid");
}

/// Draws the pictures used to judge the look.
#[test]
fn pictures() {
    for dark in [false, true] {
        let new = |w: f32, h: f32| {
            let h = Harness::with_size(example::State::default(), w, h, example::view).scale(2.0);
            if dark { h.dark() } else { h }
        };
        let name = |n: &str| format!("overlays-{n}-{}", if dark { "dark" } else { "light" });
        let mut h = new(860.0, 620.0);
        h.settle();
        h.screenshot(&name("page"));
        let p = h.get("Lagoon").rect.center();
        h.right_click(p);
        h.move_to(h.get("Move to").rect.center());
        h.run(0.5);
        h.move_to(h.get("Work").rect.center());
        h.settle();
        h.screenshot(&name("context"));
        h.key(NamedKey::Escape);
        h.settle();
        h.click_label("View");
        h.move_to(h.get("Name").rect.center());
        h.settle();
        h.screenshot(&name("menubar"));
        h.key(NamedKey::Escape);
        h.settle();
        h.click_label("Everything");
        h.screenshot(&name("picker"));
        h.key(NamedKey::Escape);
        h.settle();
        h.click_label("About");
        h.screenshot(&name("popover"));
        h.key(NamedKey::Escape);
        h.settle();
        h.click_label("Export");
        h.screenshot(&name("actions"));
        h.click_label("Images");
        h.shortcut("cmd+n");
        h.settle();
        h.screenshot(&name("sheet"));
        h.key(NamedKey::Escape);
        h.settle();
        h.state.deleting = Some(2);
        h.resize(860.0, 619.0);
        h.settle();
        h.screenshot(&name("alert"));
        h.click_label("Delete");
        h.state
            .toasts
            .push(toast("Could not sync").message("Check your connection and try again.").kind(ToastKind::Error));
        h.resize(860.0, 621.0);
        h.settle();
        h.screenshot(&name("toasts"));
        h.move_to(h.get("New wallpaper").rect.center());
        h.run(0.9);
        h.settle();
        h.screenshot(&name("tooltip"));

        let mut h = new(390.0, 700.0);
        h.shortcut("cmd+n");
        h.settle();
        h.screenshot(&name("narrow-sheet"));
        h.key(NamedKey::Escape);
        h.shortcut("cmd+e");
        h.settle();
        h.screenshot(&name("narrow-actions"));
    }
}

/// Draws states that the example does not show.
#[test]
fn more_pictures() {
    let view = |s: &S, _: &ViewCx| {
        let all = || {
            menu([
                menu_header("Arrange by"),
                menu_item("Name").selected(true).shortcut("cmd+1"),
                menu_item("Date added").selected(false).shortcut("cmd+shift+2"),
                menu_item("Size").disabled(true).selected(false),
                menu_separator(),
                menu_item("Tags").icon(icons::TAG).submenu(menu([menu_item("Red"), menu_item("Blue").checked(true)])),
                menu_item("A name that is much too long to fit into a menu of a sensible width").icon(icons::FILE),
                menu_item("Delete").icon(icons::TRASH).destructive().shortcut("delete"),
            ])
        };
        let long = menu((0..40).map(|i| menu_item(format!("Item {i}")).checked(i == 3)));
        let nums = ["One", "Two", "Three"].into_iter().enumerate();
        let top = row((
            menu_button("Arrange", all()),
            menu_button(button("Many").prominent(), long),
            picker(nums.clone(), bind!(s.choice)).label("Number"),
            picker(nums.clone(), 9).placeholder("None").label("Off").disabled(true),
            picker(nums, 1).label("Big").control_size(ControlSize::Large),
        ))
        .gap(12.0);
        let bg =
            Gradient::diagonal(&[Color::rgb(0.98, 0.45, 0.35), Color::rgb(0.45, 0.3, 0.9), Color::rgb(0.1, 0.7, 0.8)]);
        let info = || {
            dialog("Connect to “Studio”?")
                .icon(icons::WIFI)
                .message("The network asks for permission. You can change this later in the settings.")
                .default_action("Connect", |_: &mut S, _| {})
                .action("Connect once", |_, _| {})
                .cancel("Not now")
        };
        column((menu_bar([("File", all()), ("Edit", all())]), top)).padding(16.0).fill().background(bg, 0.0).alert(
            s.asking,
            |s: &mut S, _| s.asking = false,
            info,
        )
    };
    for dark in [false, true] {
        let new = || {
            let h = Harness::with_size(S::default(), 560.0, 420.0, view).scale(2.0);
            if dark { h.dark() } else { h }
        };
        let name = |n: &str| format!("overlays-more-{n}-{}", if dark { "dark" } else { "light" });
        let mut h = new();
        h.key(NamedKey::Tab);
        h.key(NamedKey::Tab);
        h.settle();
        h.screenshot(&name("rest"));
        h.click_label("Arrange");
        h.move_to(center(&h, "Delete"));
        h.settle();
        h.screenshot(&name("menu"));
        h.key(NamedKey::Escape);
        h.run(0.05);
        h.screenshot(&name("closing"));
        h.settle();
        h.click_label("Many");
        h.screenshot(&name("long"));
        h.key(NamedKey::Escape);
        h.settle();
        let p = center(&h, "Arrange");
        h.swipe(p, p, 0.05);
        h.run(0.07);
        h.screenshot(&name("opening"));
        h.settle();
        h.screenshot(&name("touch"));
        h.key(NamedKey::Escape);
        h.settle();
        h.state.asking = true;
        h.resize(560.0, 421.0);
        h.settle();
        h.key(NamedKey::Tab);
        h.settle();
        h.screenshot(&name("alert"));
    }
}
