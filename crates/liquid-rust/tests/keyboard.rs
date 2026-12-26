//! What works without a mouse, across components.

use liquid_rust::*;

fn lines(n: usize) -> El<S> {
    column((0..n).map(|i| text(format!("Line {i}")).height(20.0))).gap(0.0).el()
}
#[derive(Default)]
struct S {
    text: String,
    log: Vec<&'static str>,
    open: bool,
}
fn window(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    Harness::with_size(S::default(), 300.0, 200.0, view)
}
/// How far the content that begins with "Line 0" has moved up.
fn scrolled(h: &Harness<S>) -> f32 {
    let area = h.nodes().into_iter().find(|n| n.role == accesskit::Role::ScrollView).unwrap();
    area.node.scroll_y().unwrap() as f32
}
fn press(h: &mut Harness<S>, k: NamedKey) -> f32 {
    h.key(k);
    h.settle();
    scrolled(h)
}

#[test]
fn text_to_be_read_is_scrolled_with_keys() {
    let mut h = window(|_, _| scroll(lines(50)).el());
    use NamedKey::*;
    // The whole content is 1000 high, and a page leaves the last two lines visible.
    for (k, want) in [
        (ArrowDown, 40.0),
        (ArrowUp, 0.0),
        (PageDown, 160.0),
        (Space, 320.0),
        (PageUp, 160.0),
        (End, 800.0),
        (Home, 0.0),
    ] {
        assert_eq!(press(&mut h, k), want, "{k:?}");
    }
    h.key_with(Space, Modifiers::SHIFT);
    assert_eq!(scrolled(&h), 0.0);
    // Held down, a key is not slowed down by the motion of the first press.
    h.key(PageDown);
    h.key(PageDown);
    h.settle();
    assert_eq!(scrolled(&h), 320.0);
    h.key_with(Space, Modifiers::SHIFT);
    h.settle();
    assert_eq!(scrolled(&h), 160.0);
    h.key_with(PageDown, Modifiers::COMMAND);
    h.settle();
    assert_eq!(scrolled(&h), 160.0, "goes to the next tab in some apps");
}

#[test]
fn only_areas_without_controls_are_tab_stops() {
    let mut h = window(|_, _| {
        column((
            scroll(lines(50)).height(60.0),
            scroll(lines(2)).height(60.0),
            scroll(column((button("In").on_press(|_, _| {}), lines(50)))).height(60.0),
        ))
        .gap(0.0)
        .el()
    });
    let mut stops = Vec::new();
    for _ in 0..3 {
        h.key(NamedKey::Tab);
        h.settle();
        let f = h.focused().unwrap();
        stops.push((f.role, f.rect.y));
    }
    // Everything of the second one can be seen.
    assert_eq!(stops[0], (accesskit::Role::ScrollView, 0.0));
    assert_eq!(stops[1].0, accesskit::Role::Button);
    assert_eq!(stops[2], stops[0]);
    h.scale(2.0).screenshot("focused-scroll-area");
}

#[test]
fn keys_that_are_of_use_elsewhere_do_not_scroll() {
    let page = |s: &S, _: &ViewCx| {
        scroll(column((
            text_field(bind!(s.text)).label("field"),
            button("Press").on_press(|s: &mut S, _| s.log.push("press")),
            text("Play").shortcut("space", |s: &mut S, _| s.log.push("play")),
            lines(50),
        )))
        .el()
    };
    let mut h = window(page);
    assert_eq!(press(&mut h, NamedKey::Space), 0.0);
    assert_eq!(h.state.log, ["play"]);
    h.key(NamedKey::Tab);
    for k in [NamedKey::Space, NamedKey::ArrowDown, NamedKey::ArrowUp, NamedKey::Home] {
        assert_eq!(press(&mut h, k), 0.0, "{k:?}");
    }
    assert!(press(&mut h, NamedKey::PageDown) > 100.0, "a field has one line");
    press(&mut h, NamedKey::PageUp);
    h.key(NamedKey::Tab);
    assert_eq!(press(&mut h, NamedKey::Space), 0.0);
    assert_eq!(h.state.log, ["play", "press"]);
    assert_eq!(press(&mut h, NamedKey::ArrowDown), 40.0);
}

#[test]
fn an_outer_area_goes_on_where_an_inner_one_ends() {
    let mut h = window(|_, _| scroll(column((scroll(lines(8)).height(100.0), lines(50))).gap(0.0)).el());
    h.key(NamedKey::Tab);
    let offsets = |h: &mut Harness<S>| {
        h.key(NamedKey::PageDown);
        h.settle();
        let areas = h.nodes().into_iter().filter(|n| n.role == accesskit::Role::ScrollView);
        areas.map(|n| n.node.scroll_y().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(offsets(&mut h), [60.0, 0.0]);
    assert_eq!(offsets(&mut h), [60.0, 160.0]);
}

#[test]
fn a_sheet_in_front_is_what_scrolls() {
    let mut h = window(|s, _| {
        scroll(lines(50)).el().sheet(s.open, |s: &mut S, _| s.open = false, || scroll(lines(40)).height(120.0))
    });
    h.state.open = true;
    h.input(Input::WindowActive(true));
    h.settle();
    assert!(press(&mut h, NamedKey::PageDown) > 0.0);
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!((h.state.open, scrolled(&h)), (false, 0.0));
}

#[test]
fn lists_without_selection_scroll_too() {
    let mut h = window(|_, _| lazy_list(1000, |_: &S, i| text(format!("Row {i}"))).row_height(20.0).el());
    let top = |h: &Harness<S>| {
        h.nodes().into_iter().find(|n| n.role == accesskit::Role::List).unwrap().node.scroll_y().unwrap()
    };
    let mut press = |k| {
        h.key(k);
        h.settle();
        top(&h)
    };
    assert_eq!(press(NamedKey::ArrowDown), 40.0);
    assert_eq!(press(NamedKey::Space), 200.0);
    assert_eq!(press(NamedKey::End), 19_800.0);
    assert_eq!(press(NamedKey::Home), 0.0);
}

#[test]
fn what_can_be_tapped_is_a_button() {
    let card = |s: &str| column((text(s.to_owned()), text("2 km"))).on_tap(|s: &mut S, _| s.log.push("tap"));
    let mut h = window(move |_, _| {
        column((
            card("Walk"),
            card("Off").disabled(true),
            // Controls on something that can be tapped are what counts.
            column((text("Ground"), button("On it").on_press(|s: &mut S, _| s.log.push("press"))))
                .on_tap(|s: &mut S, _| s.log.push("ground")),
        ))
        .el()
    });
    let names = |h: &Harness<S>| {
        let all = h.nodes().into_iter().filter(|n| n.role == accesskit::Role::Button);
        all.map(|n| n.label).collect::<Vec<_>>()
    };
    assert_eq!(names(&h), ["Walk, 2 km", "On it"]);
    for _ in 0..2 {
        h.key(NamedKey::Tab);
        h.key(NamedKey::Space);
        h.key(NamedKey::Enter);
    }
    assert_eq!(h.state.log, ["tap", "tap", "press", "press"]);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Walk, 2 km");
    h.click_label("Walk");
    assert_eq!(h.state.log.len(), 5);
}

#[test]
fn tab_goes_on_from_where_the_focus_was_lost() {
    let names = ["a", "b", "c", "d"];
    let mut h = window(move |s, _| {
        let row = |n: &&'static str| {
            let n = *n;
            button(n).on_press(move |s: &mut S, _| s.log.push(n)).key(n)
        };
        column(names.iter().filter(|n| !s.log.contains(n)).map(row)).el()
    });
    let press = |h: &mut Harness<S>| {
        h.key(NamedKey::Space);
        h.settle();
        assert!(h.focused().is_none());
    };
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    press(&mut h);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "c");
    press(&mut h);
    h.key_with(NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(h.focused().unwrap().label, "a");
    h.key(NamedKey::Tab);
    press(&mut h);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "a", "nothing comes after it");
}

#[test]
fn the_app_decides_where_a_choice_sends_the_focus() {
    let mut h = window(|s, _| {
        let open = Binding::new(s.open, |s: &mut S, v, cx| {
            s.open = v;
            cx.focus("name");
        });
        column((
            segmented([(false, "Guest"), (true, "Member")], open),
            text_field(bind!(s.text)).label("Name").key("name"),
        ))
        .el()
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.focused().unwrap().label, "Name");
}

#[test]
fn arrow_keys_go_from_button_to_button_in_an_alert() {
    let ask = |buttons: fn(Dialog<S>) -> Dialog<S>| {
        let mut h = window(move |_, _| {
            text("Page").alert(true, |s: &mut S, _| s.log.push("closed"), move || buttons(dialog("Delete?")))
        });
        h.settle();
        assert_eq!(h.focused().unwrap().role, accesskit::Role::AlertDialog);
        h
    };
    let at = |h: &Harness<S>| h.focused().unwrap().label;
    let mut h = ask(|d| d.default_action("Keep", |s, _| s.log.push("keep")).cancel("Cancel"));
    h.key(NamedKey::ArrowRight);
    assert_eq!(at(&h), "Keep", "what Enter means anyway");
    h.key(NamedKey::ArrowRight);
    assert_eq!(at(&h), "Keep", "nothing is further to the right");
    h.key(NamedKey::ArrowLeft);
    assert_eq!(at(&h), "Cancel");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["closed"]);

    let mut h = ask(|d| d.destructive_action("Delete", |_, _| {}).action("Archive", |_, _| {}).cancel("Cancel"));
    h.key(NamedKey::ArrowDown);
    assert_eq!(at(&h), "Cancel", "a stray key must not lead to losing something");
    h.key(NamedKey::ArrowUp);
    assert_eq!(at(&h), "Archive");
    h.key(NamedKey::ArrowUp);
    h.key(NamedKey::ArrowUp);
    assert_eq!(at(&h), "Delete");
}

#[test]
fn f6_goes_from_pane_to_pane() {
    let mut h = Harness::with_size(S::default(), 900.0, 600.0, |s: &S, _| {
        let places = sidebar([sidebar_section("", [sidebar_item(0, "Inbox"), sidebar_item(1, "Sent")])], 0);
        let bar = toolbar("Inbox").trailing(icon_button(icons::PLUS, "New"));
        let page = scroll_page(bar, column((button("One"), text_field(bind!(s.text)).label("Two"))));
        split_view(places, page).el()
    });
    let mut path = |mods| {
        h.key_with(NamedKey::F6, mods);
        h.focused().unwrap().label
    };
    let there: Vec<_> = (0..4).map(|_| path(Modifiers::NONE)).collect();
    assert_eq!(there, ["Inbox", "New", "One", "Inbox"]);
    let back: Vec<_> = (0..3).map(|_| path(Modifiers::SHIFT)).collect();
    assert_eq!(back, ["One", "New", "Inbox"]);
    // Between the sidebar and the page, it goes on and not back to where it began.
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().role, accesskit::Role::Splitter);
    h.key(NamedKey::F6);
    assert_eq!(h.focused().unwrap().label, "New");
    // Each keeps its place.
    h.key(NamedKey::F6);
    h.key(NamedKey::Tab);
    h.key(NamedKey::F6);
    h.key_with(NamedKey::F6, Modifiers::SHIFT);
    assert_eq!(h.focused().unwrap().label, "Two");
}

#[test]
fn tabs_are_changed_from_anywhere() {
    let mut h = Harness::with_size((0, String::new()), 500.0, 600.0, |s: &(u8, String), _| {
        let tabs = [(0, "Inbox"), (1, "Search"), (2, "More")].map(|(i, n)| tab(i, icons::STAR, n));
        let field = text_field(bind!(s.1)).label("Field").key("field");
        tab_view(tabs, bind!(s.0), fixed_page(format!("Page {}", s.0), field)).el()
    });
    h.click_label("Field");
    let mut press = |keys: &str| {
        h.shortcut(keys);
        h.settle();
        h.state.0
    };
    assert_eq!(
        ["ctrl+tab", "ctrl+tab", "ctrl+tab", "ctrl+shift+tab", "cmd+2", "cmd+9"].map(&mut press),
        [1, 2, 0, 2, 1, 1]
    );
}

#[test]
fn what_opens_with_a_double_click_opens_with_enter() {
    let mut h = window(|_, _| {
        column((
            text("Photo").on_double_tap(|s: &mut S, _| s.log.push("open")),
            column((button("Inside").on_press(|_: &mut S, _| {}),)).on_double_tap(|s: &mut S, _| s.log.push("zoom")),
        ))
        .el()
    });
    h.key(NamedKey::Tab);
    let f = h.focused().unwrap();
    assert_eq!((f.label.as_str(), f.role), ("Photo", accesskit::Role::Button));
    h.key(NamedKey::Enter);
    h.key(NamedKey::Space);
    assert_eq!(h.state.log, ["open", "open"]);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Inside");
}

#[test]
fn enter_presses_the_main_button_of_a_sheet() {
    let mut h = Harness::with_size(S::default(), 800.0, 600.0, |s: &S, _| {
        let form = column((
            text_field(bind!(s.text)).label("Name"),
            text_editor(bind!(s.text)).label("About"),
            button("Cancel").on_press(|s: &mut S, _| s.log.push("cancel")),
            button("Save").prominent().disabled(s.text.is_empty()).on_press(|s: &mut S, _| s.log.push("save")),
        ));
        let open = button("Open").prominent().on_press(|s: &mut S, _| s.open = true);
        open.sheet(s.open, |s: &mut S, _| s.open = false, move || sheet(form))
    });
    h.key(NamedKey::Enter);
    assert!(!h.state.open, "outside of sheets it has to have the focus");
    h.click_label("Open");
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Name");
    h.key(NamedKey::Enter);
    assert!(h.state.log.is_empty(), "disabled");
    h.type_text("Ada");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["save"]);
    h.key_with(NamedKey::Tab, Modifiers::SHIFT);
    h.key_with(NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(h.focused().unwrap().label, "Cancel");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["save", "cancel"], "the focused button comes first");
    h.click_label("About");
    h.key(NamedKey::Enter);
    assert!(h.state.log.len() == 2 && h.state.text.contains('\n'), "a new line");
}

#[test]
fn searching_needs_no_mouse() {
    let mut h = window(|s, _| {
        let fruit = ["Apple", "Banana", "Cherry"].into_iter().filter(|f| f.to_lowercase().contains(&s.text));
        let found: std::rc::Rc<[&str]> = fruit.collect();
        let rows = found.clone();
        let list = lazy_list(found.len(), move |_: &S, i| text(rows[i]));
        let pick = Binding::new(None::<usize>, move |s: &mut S, i: Option<usize>, _| s.log.push(found[i.unwrap()]));
        let kinds = segmented([(0, "All"), (1, "Ripe")], Binding::new(0, |s: &mut S, _, _| s.log.push("kind")));
        column((search_field(bind!(s.text)), kinds, list.label("Fruit").selection(pick).height(100.0))).el()
    });
    h.shortcut("cmd+f");
    h.type_text("an");
    assert_eq!(h.state.text, "an");
    h.key(NamedKey::ArrowDown);
    assert_eq!((h.focused().unwrap().label.as_str(), &h.state.log[..]), ("Fruit", &["Banana"][..]));
    h.shortcut("cmd+f");
    h.type_text("c");
    assert_eq!(h.state.text, "c", "what was there is selected");
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.focused().unwrap().role, accesskit::Role::SearchInput);
    h.key(NamedKey::Escape);
    assert_eq!((h.state.text.as_str(), h.focused().unwrap().role), ("", accesskit::Role::SearchInput));
    h.key(NamedKey::Escape);
    assert_eq!(h.focused().unwrap().label, "Fruit", "nothing left to clear");
}

#[test]
fn after_a_click_on_a_segment_the_keyboard_goes_on_in_the_list() {
    let mut h = window(|_, _| {
        let kinds = segmented([(0, "All"), (1, "Ripe")], Binding::new(0, |s: &mut S, _, _| s.log.push("kind")));
        let list = lazy_list(3, |_: &S, i| text(["Apple", "Banana", "Cherry"][i]));
        let pick = Binding::new(None::<usize>, |s: &mut S, _, _| s.log.push("picked"));
        column((kinds, list.label("Fruit").selection(pick).height(100.0))).el()
    });
    h.click_label("Ripe");
    h.key(NamedKey::ArrowDown);
    assert_eq!((h.focused().unwrap().label.as_str(), &h.state.log[..]), ("Fruit", &["kind", "picked"][..]));
    // Whoever got there with the Tab key sees the focus and chooses with all arrow keys.
    h.key_with(NamedKey::Tab, Modifiers::SHIFT);
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state.log, ["kind", "picked", "kind"]);
}

#[test]
fn arrow_keys_go_through_a_grid() {
    let mut h = window(|_, _| {
        let cell = |i: usize| match i {
            4 => text("Only text").el(),
            8 => text("8").on_tap(|_, _| {}),
            _ => button(format!("{i}")).on_press(|_: &mut S, _| {}).el(),
        };
        scroll(column((button("Before"), grid_columns(3, 8.0, (0..9).map(cell)), lines(50)))).el()
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    let go = |h: &mut Harness<S>, keys: &[NamedKey]| {
        keys.iter().for_each(|k| h.key(*k));
        h.focused().unwrap().label
    };
    use NamedKey::*;
    assert_eq!(go(&mut h, &[ArrowRight]), "1");
    assert_eq!(go(&mut h, &[ArrowDown]), "7", "past what cannot be focused");
    assert_eq!(go(&mut h, &[ArrowLeft, ArrowUp]), "3");
    assert_eq!(go(&mut h, &[ArrowLeft]), "2", "on to the line before");
    assert_eq!(go(&mut h, &[ArrowDown, ArrowDown]), "8");
    h.click_label("8");
    assert_eq!(go(&mut h, &[ArrowLeft, ArrowRight]), "8", "a click is a place to go on from");
    assert_eq!(scrolled(&h), 0.0);
    h.key(ArrowDown);
    h.settle();
    assert!(scrolled(&h) > 0.0, "nothing below, so it scrolls");
}
