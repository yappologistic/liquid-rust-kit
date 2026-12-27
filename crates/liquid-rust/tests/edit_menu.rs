//! The commands of an edit menu do something to the text that has the focus.

use std::rc::Rc;

use liquid_rust::*;

#[derive(Default)]
struct S {
    text: String,
    focus: Vec<bool>,
    undone: usize,
}

fn harness(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    let mut h = Harness::with_size(S::default(), 460.0, 420.0, view);
    h.settings(Settings { reduce_motion: true, ..Default::default() });
    h
}
fn view(s: &S, _: &ViewCx) -> El<S> {
    let more = edit_menu().and([menu_separator(), menu_item("Find…").shortcut("cmd+f")]);
    column((
        menu_bar([("File", menu([menu_item("New")])), ("Edit", more)]),
        text_field(bind!(s.text)).label("Field").on_focus_change(|s: &mut S, on, _| s.focus.push(on)),
        text("Only to read").selectable(),
        button("Below").on_press(|_, _| {}),
    ))
    .gap(12.0)
    .el()
}
fn choose(h: &mut Harness<S>, label: &str) {
    h.click_label("Edit");
    h.settle();
    assert!(!h.get(label).node.is_disabled(), "{label} is pale");
    h.click_label(label);
    h.settle();
    assert_eq!(h.open_overlays(), 0);
}

#[test]
fn an_edit_menu_works_on_the_text_that_has_the_focus() {
    let mut h = harness(view);
    h.click_label("Field");
    h.type_text("one two");
    h.settle();
    choose(&mut h, "Select all");
    choose(&mut h, "Copy");
    assert_eq!(h.clipboard().as_deref(), Some("one two"));
    choose(&mut h, "Cut");
    assert_eq!(h.state.text, "");
    choose(&mut h, "Undo");
    assert_eq!(h.state.text, "one two");
    choose(&mut h, "Redo");
    choose(&mut h, "Paste");
    choose(&mut h, "Paste");
    assert_eq!(h.state.text, "one twoone two");
    // The menu only borrows the focus, so the app hears nothing of it.
    assert_eq!(h.state.focus, [true]);
    assert_eq!(h.focused().unwrap().label, "Field");
    h.key(NamedKey::Tab);
    h.settle();
    assert_eq!(h.state.focus, [true, false]);
}

#[test]
fn an_edit_menu_is_pale_where_there_is_nothing_to_do() {
    let mut h = harness(view);
    let can = |h: &mut Harness<S>| {
        h.click_label("Edit");
        h.settle();
        let labels = ["Undo", "Redo", "Cut", "Copy", "Paste", "Select all"];
        let can: String = labels.iter().map(|l| if h.get(l).node.is_disabled() { '-' } else { '+' }).collect();
        h.key(NamedKey::Escape);
        h.settle();
        can
    };
    assert_eq!(can(&mut h), "------");
    let r = h.get("Only to read").rect;
    h.double_click(pt(r.x + 10.0, r.center().y));
    h.settle();
    assert_eq!(can(&mut h), "---+-+");
    h.click_label("Edit");
    h.settle();
    h.screenshot("edit-menu");
    h.key(NamedKey::Escape);
    h.settle();
    // What is selected stays selected while the menu is open.
    choose(&mut h, "Copy");
    assert_eq!(h.clipboard().as_deref(), Some("Only"));
    h.click_label("Field");
    h.type_text("a");
    h.settle();
    assert_eq!(can(&mut h), "+---++");
}

#[test]
fn a_menu_that_is_used_from_the_keyboard_gives_the_focus_back() {
    let mut h = harness(view);
    h.click_label("Field");
    h.type_text("note");
    h.settle();
    if cfg!(target_os = "macos") {
        // No key leads to a bar in the window there.
        h.click_label("Edit");
    } else {
        h.key(NamedKey::F10);
        h.key(NamedKey::ArrowRight);
        h.key(NamedKey::ArrowDown);
    }
    h.settle();
    h.type_text("sel");
    h.settle();
    h.key(NamedKey::Enter);
    h.settle();
    h.type_text("x");
    h.settle();
    assert_eq!(h.state.text, "x");
}

#[test]
fn an_edit_menu_also_runs_the_shortcuts_of_the_app() {
    let mut h = harness(|_, _| {
        column((menu_bar([("Edit", edit_menu())]), text("Drawing")))
            .shortcut("cmd+z", |s: &mut S, _| s.undone += 1)
            .el()
    });
    choose(&mut h, "Undo");
    assert_eq!(h.state.undone, 1);
    h.shortcut("cmd+z");
    assert_eq!(h.state.undone, 2);
}

#[test]
fn a_selection_across_texts_can_be_copied_from_the_menu() {
    let mut h = harness(|_, _| {
        column((menu_bar([("Edit", edit_menu())]), selection_area(column((text("Above"), text("Under")))))).el()
    });
    let r = h.get("Above").rect;
    h.double_click(pt(r.x + 5.0, r.center().y));
    h.settle();
    choose(&mut h, "Select all");
    choose(&mut h, "Copy");
    assert_eq!(h.clipboard().as_deref(), Some("Above\n\nUnder"));
}

/// Tells how often it got the focus and lost it.
struct Ear;
impl Widget<Vec<Event>> for Ear {
    type State = ();
    fn event(&mut self, _: &mut (), cx: &mut EventCx<Vec<Event>>, e: &Event) {
        if matches!(e, Event::FocusIn | Event::FocusOut) {
            let e = e.clone();
            let tell: Action<Vec<Event>> = Rc::new(move |app, _| app.push(e.clone()));
            cx.emit(&tell);
        }
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// Lists look different while they have the focus, so only text keeps it while a menu is open.
#[test]
fn whatever_is_not_text_hears_that_a_menu_took_the_focus() {
    let menus = || menu([menu_item("Open")]);
    let view = move |_: &Vec<Event>, _: &ViewCx| El::new(Ear).width(200.0).height(100.0).context_menu(menus());
    let mut h = Harness::new(Vec::new(), view);
    h.key(NamedKey::Tab);
    h.settle();
    assert_eq!(h.state, [Event::FocusIn]);
    h.right_click(pt(20.0, 20.0));
    h.settle();
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state, [Event::FocusIn, Event::FocusOut]);
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(h.state, [Event::FocusIn, Event::FocusOut, Event::FocusIn]);
}
