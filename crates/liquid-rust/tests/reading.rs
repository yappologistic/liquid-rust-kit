//! What screen readers find in components, and in which order.

use liquid_rust::*;

/// Everything there is, parts before the whole: roles with names or values.
fn read(view: impl Fn(&(), &ViewCx) -> El<()> + 'static) -> Vec<String> {
    let h = Harness::with_size((), 400.0, 600.0, view);
    let say =
        |n: Found| format!("{:?} {}", n.role, if n.label.is_empty() { n.value.unwrap_or_default() } else { n.label });
    h.nodes().into_iter().filter(|n| n.role != accesskit::Role::Window).map(say).collect()
}

#[test]
fn sections_have_headings_and_end_with_their_footer() {
    let h = Harness::new((), |_, _| section("Sound", [list_row("Volume"), list_row("Alerts")], "For all apps."));
    let t = h.access_tree();
    let by = |id| &t.nodes.iter().find(|n| n.0 == id).unwrap().1;
    let group = by(by(t.tree.as_ref().unwrap().root).children()[0]);
    let inside: Vec<_> = group.children().iter().map(|c| by(*c)).collect();
    let names: Vec<_> = inside.iter().map(|n| (n.role(), n.label().or(n.value()).unwrap())).collect();
    use accesskit::Role::*;
    assert_eq!(names, [(Heading, "Sound"), (Group, "Volume"), (Group, "Alerts"), (Label, "For all apps.")]);
    assert_eq!(group.labelled_by(), [group.children()[0]]);

    assert_eq!(read(|_, _| section((), [list_row("Only")], ())), ["Group Only", "Group "]);
}

#[test]
fn headings_and_units_are_read_once() {
    assert_eq!(read(|_, _| text("Payment").as_heading().el()), ["Heading Payment"]);
    let card = |controls: bool| {
        move |_: &(), _: &ViewCx| {
            let more = controls.then(|| button("More").on_press(|_, _| {}));
            column((text("Sand"), icon(icons::HEART), more)).access_label("Sand, a wallpaper")
        }
    };
    assert_eq!(read(card(false)), ["Group Sand, a wallpaper"]);
    assert_eq!(read(card(true)), ["Label Sand", "Button More", "Group Sand, a wallpaper"]);
}

#[test]
fn an_error_below_a_field_is_announced() {
    let mut h =
        Harness::new(false, |s, _| text_field("ada".to_owned()).label("Email").error(s.then_some("Too short")).el());
    h.state = true;
    h.input(Input::WindowActive(true));
    h.run(0.1);
    let t = h.access_tree();
    let live: Vec<_> = t.nodes.iter().filter(|n| n.1.live().is_some()).map(|n| n.1.value()).collect();
    assert_eq!(live, [Some("Too short")]);
}

#[test]
fn the_calendar_says_which_day_the_keys_are_at() {
    struct App {
        date: Date,
    }
    let date = Date::new(2027, 3, 9).unwrap();
    let mut h = Harness::new(App { date }, |s, _| calendar(bind!(s.date)).el());
    let at = |h: &Harness<App>| {
        let t = h.access_tree();
        let grid = &t.nodes.iter().find(|n| n.1.role() == accesskit::Role::Grid).unwrap().1;
        let cell = grid.active_descendant().unwrap();
        t.nodes.iter().find(|n| n.0 == cell).unwrap().1.label().unwrap().to_owned()
    };
    assert_eq!(at(&h), "Tuesday, March 9, 2027");
    for _ in 0..4 {
        h.key(NamedKey::Tab);
    }
    h.key(NamedKey::ArrowRight);
    h.settle();
    assert_eq!(at(&h), "Wednesday, March 10, 2027");
}

#[test]
fn units_of_time_are_spoken_in_full() {
    let wheels = |_: &(), _: &ViewCx| duration_wheel(std::time::Duration::from_secs(90 * 60)).el();
    assert_eq!(read(wheels), ["SpinButton Hours", "SpinButton Minutes"]);
}

#[test]
fn the_names_of_columns_are_read_before_the_rows() {
    let columns = |_: &(), _: &ViewCx| {
        table([table_column("Name", |_: &(), i| text(format!("File {i}")))], 2).label("Files").el()
    };
    let t = Harness::new((), columns).access_tree();
    let table = &t.nodes.iter().find(|n| n.1.role() == accesskit::Role::Table).unwrap().1;
    let role = |id| t.nodes.iter().find(|n| n.0 == id).unwrap().1.role();
    let roles: Vec<_> = table.children().iter().map(|c| role(*c)).collect();
    assert_eq!(roles, [accesskit::Role::Row, accesskit::Role::RowGroup]);
}

#[test]
fn a_popover_with_nothing_but_text_is_noticed() {
    let mut h = Harness::new(false, |s, _| {
        let info = || popover(column((text("About").headline(), text("Made with care."))));
        button("Info").on_press(|s: &mut bool, _| *s = true).popover(*s, |s: &mut bool, _| *s = false, info)
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::Space);
    h.settle();
    let f = h.focused().unwrap();
    assert_eq!((f.role, f.label.as_str()), (accesskit::Role::Dialog, "About"));
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Info");
}

#[test]
fn swatches_say_which_colour_the_keys_are_at() {
    let mut h =
        Harness::new(Color::hex(0x5E5CE6), |c, _| color_panel(Binding::new(*c, |c: &mut Color, v, _| *c = v)).el());
    while h.focused().is_none_or(|f| f.role != accesskit::Role::ListBox) {
        h.key(NamedKey::Tab);
    }
    let at = |h: &Harness<Color>| h.focused().unwrap().node.active_descendant().unwrap();
    let first = at(&h);
    h.key(NamedKey::ArrowRight);
    h.settle();
    assert_ne!(at(&h), first);
}

#[test]
fn a_question_is_one_dialog() {
    let mut h = Harness::new(false, |s, _| {
        let sheet = || dialog("Export").message("Choose a format.").action("PNG", |_, _| {});
        button("Export").on_press(|s: &mut bool, _| *s = true).action_sheet(*s, |s: &mut bool, _| *s = false, sheet)
    });
    h.click_label("Export");
    h.settle();
    let dialogs = |n: &Found| matches!(n.role, accesskit::Role::Dialog | accesskit::Role::AlertDialog);
    assert_eq!(h.nodes().iter().filter(|n| dialogs(n)).count(), 1);
}
