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
    let h = Harness::new((), |_, _| section("Sound", [list_row("Volume"), list_row("Alerts")]).footer("For all apps."));
    let t = h.access_tree();
    let by = |id| &t.nodes.iter().find(|n| n.0 == id).unwrap().1;
    let group = by(by(t.tree.as_ref().unwrap().root).children()[0]);
    let inside: Vec<_> = group.children().iter().map(|c| by(*c)).collect();
    let names: Vec<_> = inside.iter().map(|n| (n.role(), n.label().or(n.value()).unwrap())).collect();
    use accesskit::Role::*;
    assert_eq!(names, [(Heading, "Sound"), (Group, "Volume"), (Group, "Alerts"), (Label, "For all apps.")]);
    assert_eq!(group.labelled_by(), [group.children()[0]]);

    assert_eq!(read(|_, _| section((), list_row("Only")).el()), ["Group Only", "Group "]);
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

#[test]
fn a_label_beside_a_control_of_the_same_name_is_read_once() {
    let h = Harness::new(true, |on: &bool, _| {
        let wifi = || toggle("Wi-Fi", Binding::new(*on, |s: &mut bool, v, _| *s = v)).hide_label();
        column((row((text("Wi-Fi"), spacer(), wifi())), row((text("Network"), wifi())))).el()
    });
    let read: Vec<_> =
        h.nodes().into_iter().filter(|n| n.role == accesskit::Role::Label && !n.node.is_hidden()).collect();
    let read: Vec<_> = read.iter().filter_map(|n| n.value.as_deref()).collect();
    assert_eq!(read, ["Network"], "only what says something new");
}

#[test]
fn menus_are_called_what_opens_them() {
    let mut h = Harness::with_size((), 400.0, 300.0, |_, _| {
        let more = || menu([menu_item("One"), menu_item("More").submenu(menu([menu_item("Two")]))]);
        column((menu_bar([("File", more())]), menu_button("Sort by", more()), text("Ground").context_menu(more()))).el()
    });
    let menus = |h: &Harness<()>| -> Vec<_> {
        h.nodes().into_iter().filter(|n| n.role == accesskit::Role::Menu).map(|n| n.label).collect()
    };
    assert!(h.nodes().iter().any(|n| n.role == accesskit::Role::MenuBar && n.label == "Menu bar"));
    for (opener, name) in [("File", "File"), ("Sort by", "Sort by")] {
        h.click_label(opener);
        h.settle();
        assert_eq!(menus(&h), [name]);
        h.key(NamedKey::End);
        h.key(NamedKey::ArrowRight);
        h.settle();
        let mut all = menus(&h);
        all.sort();
        let mut want = [name, "More"];
        want.sort();
        assert_eq!(all, want);
        h.key(NamedKey::Escape);
        h.key(NamedKey::Escape);
        h.settle();
    }
    let p = h.get("Ground").rect.center();
    h.right_click(p);
    h.settle();
    assert_eq!(menus(&h), ["Context menu"]);
}

#[test]
fn colours_have_names() {
    let names = [0x000000, 0xFFFFFF, 0x808080, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0x8B4513, 0x000080, 0x800080];
    let said = names.map(|c| color_name(Color::hex(c)));
    assert_eq!(said, ["Black", "White", "Grey", "Red", "Green", "Blue", "Yellow", "Brown", "Dark blue", "Purple"]);
    // The colours of the theme are called what they are called there.
    for k in [Theme::light().colors, Theme::dark().colors] {
        let named = [(k.red, "Red"), (k.orange, "Orange"), (k.yellow, "Yellow"), (k.green, "Green"), (k.mint, "Mint")];
        let more = [(k.teal, "Teal"), (k.cyan, "Cyan"), (k.blue, "Blue"), (k.indigo, "Indigo"), (k.purple, "Purple")];
        for (c, name) in named.into_iter().chain(more).chain([(k.pink, "Pink"), (k.brown, "Brown")]) {
            assert_eq!(color_name(c), name);
        }
    }
}

#[test]
fn a_toast_is_announced_once() {
    struct App(Toasts<App>);
    let mut h = Harness::with_size(App(Toasts::default()), 400.0, 300.0, |s: &App, _| toasts(&s.0, |s| &mut s.0).el());
    let undo = |_: &mut App, _: &mut Cx| {};
    h.update(|s| s.0.push(toast("Deleted").message("It is gone.").action("Undo", undo)));
    h.settle();
    let spoken: Vec<_> = h.nodes().into_iter().filter(|n| n.role != accesskit::Role::Window).collect();
    let spoken: Vec<_> = spoken.iter().map(|n| (n.role, n.label.as_str())).collect();
    assert_eq!(spoken, [(accesskit::Role::Button, "Undo"), (accesskit::Role::Status, "Deleted. It is gone.")]);
}

#[test]
fn announcements_are_new_each_time() {
    let mut h = Harness::new((), |_, _| button("Search").on_press(|_: &mut (), cx| cx.announce("No results")).el());
    let said = |h: &Harness<()>| h.nodes().into_iter().find(|n| n.label == "No results").map(|n| (n.id, n.node.live()));
    assert!(said(&h).is_none());
    h.click_label("Search");
    let first = said(&h).unwrap();
    assert_eq!(first.1, Some(accesskit::Live::Polite));
    h.click_label("Search");
    assert_ne!(said(&h).unwrap().0, first.0, "or the same words would not be read again");
}

#[test]
fn a_label_names_a_control_in_either_order() {
    assert_eq!(
        read(|_, _| text("●").access_label("Light look").on_tap(|_, _| {})).last().unwrap(),
        "Button Light look"
    );
    assert_eq!(read(|_, _| text("●").padding(4.0).on_tap(|_, _| {}).access_label("Light look")), ["Button Light look"]);
    let wrapped = read(|_, _| {
        let tap = text("●").on_tap(|_, _| {}).context_menu(menu([menu_item("Copy")]));
        tap.opacity(0.5).padding(4.0).access_label("Light look")
    });
    assert_eq!(wrapped, ["Button Light look"]);
    assert_eq!(read(|_, _| text("●").on_double_tap(|_, _| {}).access_label("Open")), ["Button Open"]);
    assert_eq!(read(|_, _| button("OK").access_label("Confirm the order")), ["Button Confirm the order"]);
    // What has room for several controls is a group of them.
    assert_eq!(read(|_, _| row(button("OK")).access_label("Answers")), ["Button OK", "Group Answers"]);
    // Words that are only there to be read are one unit, as before.
    assert_eq!(read(|_, _| text("5").access_label("Five of ten")), ["Group Five of ten"]);
    // Neither is the ground that a button is on.
    let both = read(|_, _| row((text("a"), button("b"))).on_tap(|_, _| {}).access_label("Both"));
    assert!(both.contains(&"Button b".to_owned()) && both.last().unwrap() == "Group Both", "{both:?}");
}

#[test]
fn a_chip_tells_that_it_can_be_removed() {
    let h = Harness::new((), |_, _| chip("Rust").on_remove("Remove tag", |_, _| {}).el());
    let chip = h.get("Rust").node;
    assert_eq!((chip.description(), chip.keyboard_shortcut()), (Some("Remove tag"), Some("Backspace")));
}
