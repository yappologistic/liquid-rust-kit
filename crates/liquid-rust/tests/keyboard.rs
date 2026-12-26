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
