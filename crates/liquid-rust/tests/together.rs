//! Components inside other components, the way real apps combine them.

use accesskit::{Action, ActionData, Role};
use liquid_rust::*;

#[derive(Default)]
struct S {
    log: Vec<String>,
    sheet: bool,
    alert: bool,
    popover: Option<usize>,
    names: Vec<String>,
    on: bool,
    choice: usize,
    level: f32,
    day: Date,
    chosen: Option<usize>,
    path: Vec<u32>,
    tab: usize,
    toasts: Toasts<S>,
}
fn harness(n: usize, view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    let names = (0..n).map(|i| format!("Name {i}")).collect();
    Harness::with_size(S { names, ..Default::default() }, 700.0, 600.0, view)
}
fn focus(h: &Harness<S>) -> String {
    h.focused().map(|f| f.label).unwrap_or_default()
}
fn name_field(app: &S, i: usize, label: String) -> TextField<S> {
    text_field(app.names[i].clone()).label(label).on_change(move |s: &mut S, v, _| s.names[i] = v)
}

#[test]
fn an_alert_above_a_sheet_can_close_both() {
    let mut h = harness(1, |s, _| {
        button("Edit").on_press(|s: &mut S, _| s.sheet = true).sheet(
            s.sheet,
            |s: &mut S, _| s.sheet = false,
            || {
                button("Discard").on_press(|s: &mut S, _| s.alert = true).alert(
                    s.alert,
                    |s: &mut S, _| s.alert = false,
                    || dialog("Sure?").action("Yes", |s: &mut S, _| s.sheet = false).cancel("No"),
                )
            },
        )
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!(focus(&h), "Discard");
    h.key(NamedKey::Enter);
    h.settle();
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(focus(&h), "Discard");
    h.key(NamedKey::Enter);
    h.settle();
    h.click_label("Yes");
    assert!(!h.state.sheet && !h.state.alert);
    assert_eq!(focus(&h), "Edit");
}

/// A popover with two fields that belongs to a row of a list inside a sheet.
#[test]
fn a_popover_in_a_list_in_a_sheet_keeps_the_focus() {
    let mut h = harness(2, |_, _| {
        text("Page").sheet(
            true,
            |s: &mut S, _| s.sheet = false,
            || {
                sheet(
                    lazy_list(5, |s: &S, i| {
                        button(format!("Open {i}")).on_press(move |s: &mut S, _| s.popover = Some(i)).popover(
                            s.popover == Some(i),
                            |s: &mut S, _| s.popover = None,
                            || {
                                column((name_field(s, 0, "First".into()), name_field(s, 1, "Second".into())))
                                    .width(200.0)
                            },
                        )
                    })
                    .height(260.0),
                )
            },
        )
    });
    h.key(NamedKey::Tab);
    assert_eq!(focus(&h), "Open 1");
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!(focus(&h), "First");
    h.key(NamedKey::Tab);
    assert_eq!(focus(&h), "Second");
    h.type_text("ab");
    assert_eq!(focus(&h), "Second");
    assert_eq!(h.state.names[0], "Name 0");
    assert_eq!(h.state.names[1], "ab");
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(h.state.popover, None);
    assert_eq!(focus(&h), "Open 1");
}

#[test]
fn shortcuts_of_rows_in_a_sheet_work_while_it_is_open() {
    let mut h = harness(0, |_, _| {
        text("Page").sheet(
            true,
            |s: &mut S, _| s.sheet = false,
            || {
                let row = |_: &S, i| {
                    let add = move |s: &mut S, _: &mut Cx| s.log.push(format!("{i}"));
                    button(format!("Row {i}")).shortcut(&format!("cmd+{i}"), add)
                };
                sheet(lazy_list(3, row).height(200.0))
            },
        )
    });
    h.shortcut("cmd+1");
    h.shortcut("cmd+2");
    assert_eq!(h.state.log, ["1", "2"]);
}

#[test]
fn a_picker_in_a_popover_in_a_sheet() {
    let mut h = harness(1, |s, _| {
        text("Page").sheet(
            true,
            |s: &mut S, _| s.log.push("sheet closed".into()),
            || {
                button("Options").on_press(|s: &mut S, _| s.popover = Some(0)).popover(
                    s.popover.is_some(),
                    |s: &mut S, _| s.popover = None,
                    || picker([(0, "Zero"), (1, "One"), (2, "Two")], bind!(s.choice)).label("Number").el(),
                )
            },
        )
    });
    h.click_label("Options");
    h.click_label("Number");
    h.click_label("Two");
    assert_eq!((h.state.choice, h.state.popover), (2, Some(0)));
    assert_eq!(focus(&h), "Number");
    h.key(NamedKey::Space);
    h.settle();
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!((h.state.popover, h.state.log.len()), (Some(0), 0));
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!((h.state.popover, h.state.log.len()), (None, 0));
    assert_eq!(focus(&h), "Options");
}

#[test]
fn a_date_picker_in_a_table_row() {
    let mut h = harness(3, |s, _| {
        table(
            [
                table_column("Name", |s: &S, i| text(s.names[i].clone())),
                table_column("Day", |s: &S, i| {
                    date_picker(s.day).label(format!("Day {i}")).on_change(move |s: &mut S, d, _| {
                        s.day = d;
                        s.log.push(format!("{i}"));
                    })
                })
                .width(200.0),
            ],
            3,
        )
        .selection(bind!(s.chosen))
        .on_activate(|s: &mut S, i, _| s.log.push(format!("open {i}")))
        .el()
    });
    let r = h.get("Day 1").rect;
    h.click(pt(r.x + 14.0, r.center().y));
    h.key(NamedKey::ArrowUp);
    assert_eq!((h.state.log.clone(), focus(&h)), (vec!["1".to_owned()], "Day 1".to_owned()));
    // The field had the click and the keys to itself.
    assert_eq!(h.state.chosen, None);
}

#[test]
fn context_menus_on_rows_act_on_the_row() {
    let mut h = harness(10, |s, _| {
        lazy_list(s.names.len(), |s: &S, i| {
            list_row(s.names[i].clone()).context_menu(menu([
                menu_item("Rename").on_select(move |s: &mut S, _| s.log.push(format!("rename {i}"))),
                menu_item("Delete").destructive().on_select(move |s: &mut S, _| {
                    s.names.remove(i);
                }),
            ]))
        })
        .row_key(|s: &S, i| s.names[i].clone())
        .selection(bind!(s.chosen))
        .el()
    });
    h.right_click(h.get("Name 3").rect.center());
    h.click_label("Rename");
    assert_eq!(h.state.log, ["rename 3"]);
    // Without a mouse, the menu key acts on the current row.
    h.click_label("Name 4");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ContextMenu);
    h.settle();
    h.click_label("Delete");
    assert!(!h.state.names.contains(&"Name 5".into()));
    h.settle();
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state.chosen, Some(6));
}

#[test]
fn toasts_over_sheets() {
    let mut h = harness(1, |s, _| {
        layers((
            text("Page").sheet(
                s.sheet,
                |s: &mut S, _| s.sheet = false,
                || {
                    sheet(column((
                        button("Save").on_press(|s: &mut S, _| {
                            s.toasts.push(toast("Saved").action("Undo", |s: &mut S, _| s.log.push("undo".into())));
                        }),
                        name_field(s, 0, "Name".into()),
                    )))
                    .title("Edit")
                },
            ),
            toasts(&s.toasts, |s: &mut S| &mut s.toasts),
        ))
    });
    h.state.sheet = true;
    h.input(Input::WindowActive(true));
    h.settle();
    h.click_label("Save");
    h.run(1.0);
    assert!(h.exists("Saved"));
    h.click_label("Undo");
    assert_eq!(h.state.log, ["undo"]);
    assert!(h.state.sheet);
    h.click_label("Save");
    h.run(0.5);
    for _ in 0..4 {
        if focus(&h) != "Undo" {
            h.key(NamedKey::Tab);
        }
    }
    assert_eq!(focus(&h), "Undo");
    h.key(NamedKey::Escape);
    h.settle();
    assert!(!h.state.sheet);
}

#[test]
fn disabled_subtrees() {
    let mut h = harness(20, |s, _| {
        column((
            toggle("Wi-Fi", bind!(s.on)),
            slider(0.0..=1.0, bind!(s.level)).label("Level"),
            segmented([(0, "A"), (1, "B")], bind!(s.choice)).label("Seg"),
            picker([(0, "Zero"), (1, "One")], bind!(s.choice)).label("Pick"),
            stepper(0..=9, bind!(s.choice)).label("Step"),
            date_picker(bind!(s.day)).label("Day"),
            wheel_picker(["w0", "w1", "w2"], bind!(s.choice)).label("Wheel"),
            rating(bind!(s.level)).label("Stars"),
            menu_button("Menu", menu([menu_item("X").shortcut("cmd+k").on_select(|s: &mut S, _| s.on = true)])),
            text_field("abc".to_owned()).label("Field").on_change(|s: &mut S, _, _| s.on = true),
        ))
        .gap(4.0)
        .disabled(true)
        .el()
    });
    h.shortcut("cmd+k");
    h.key(NamedKey::Tab);
    assert_eq!(focus(&h), "");
    for n in h.nodes().into_iter().filter(|n| !n.label.is_empty()) {
        let p = n.rect.center();
        h.click(p);
        h.wheel(p, -100.0);
        h.drag(p, p + pt(40.0, 3.0));
        h.click(pt(n.rect.right() - 12.0, p.y));
        assert!(h.exists(&n.label), "{} opened something", n.label);
        for a in [Action::Click, Action::Increment, Action::Decrement] {
            h.access(&n.label, a, None);
        }
        h.access(&n.label, Action::SetValue, Some(ActionData::NumericValue(1.0)));
        h.access(&n.label, Action::SetValue, Some(ActionData::Value("One".into())));
        let same = !h.state.on && h.state.level == 0.0 && h.state.choice == 0 && h.state.day == Date::default();
        assert!(same, "{} changed something", n.label);
    }
}

#[test]
fn enter_in_a_field_of_an_alert_runs_the_default_action() {
    let mut h = harness(1, |s, _| {
        text("Page").alert(
            s.alert,
            |s: &mut S, _| s.alert = false,
            || {
                dialog("Rename")
                    .content(name_field(s, 0, "Name".into()))
                    .default_action("Save", |s: &mut S, _| s.log.push("save".into()))
                    .cancel("Cancel")
            },
        )
    });
    h.state.alert = true;
    h.input(Input::WindowActive(true));
    h.settle();
    assert_eq!(focus(&h), "Name");
    h.type_text("Bob");
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!((h.state.log.clone(), h.state.names[0].as_str()), (vec!["save".to_owned()], "Bob"));
    assert!(!h.state.alert);
}

#[test]
fn a_list_that_leads_to_pages_next_to_a_sidebar() {
    let mut h = harness(30, |s, _| {
        let side = sidebar(
            [sidebar_section("Boxes", [sidebar_item(0usize, "Inbox"), sidebar_item(1, "Sent")])],
            bind!(s.choice),
        );
        let root = fixed_page(
            toolbar("List"),
            lazy_list(s.names.len(), |s: &S, i| list_row(s.names[i].clone()).chevron())
                .selection(bind!(s.chosen))
                .on_activate(|s: &mut S, i, _| s.path.push(i as u32)),
        );
        let detail =
            navigation_stack(bind!(s.path), root, |i| scroll_page(toolbar(format!("Mail {i}")), button("Inside")));
        split_view(side, detail).shown(bind!(s.on)).el()
    });
    h.state.on = true;
    h.input(Input::WindowActive(true));
    h.settle();
    h.double_click(h.get("Name 2").rect.center());
    h.settle();
    assert_eq!(h.state.path, [2]);
    assert!(h.exists("Mail 2") && h.exists("Inbox"));
    h.click_label("Back");
    h.settle();
    assert_eq!((h.state.path.len(), h.state.chosen), (0, Some(2)));
}

/// What is opened from white text on a photo is not itself on the photo.
#[test]
fn popovers_do_not_take_over_the_look_of_the_place_they_belong_to() {
    let view = |plain: bool| {
        move |s: &S, _: &ViewCx| {
            let controls = column((
                date_picker(s.day).label("Day"),
                time_picker(Time::default()).label("Time"),
                color_well(Color::rgb(0.4, 0.4, 0.9)).label("Colour"),
            ));
            if plain { controls.el() } else { controls.foreground(Color::WHITE).font(TextStyle::new(20.0, 800.0)) }
        }
    };
    for label in ["Day", "Time", "Colour"] {
        let [plain, styled] = [true, false].map(|plain| {
            let mut h = harness(0, view(plain));
            let r = h.get(label).rect;
            h.click(pt(r.right() - 12.0, r.center().y));
            h.settle();
            let mut rects = h.nodes().into_iter().filter(|n| n.role != Role::Window).map(|n| n.rect);
            let first = rects.next().expect("nothing opened");
            (rects.fold(first, |a, b| a.union(&b)), h.render())
        });
        assert_eq!(plain.0, styled.0);
        let k = plain.1.width as f32 / 700.0;
        for y in (plain.0.y * k) as u32..(plain.0.bottom() * k) as u32 {
            for x in (plain.0.x * k) as u32..(plain.0.right() * k) as u32 {
                // The place itself shines through a little.
                let (a, b) = (plain.1.get(x, y), styled.1.get(x, y));
                assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 40), "{label} at {x}, {y}: {a:?} {b:?}");
            }
        }
    }
}

/// A list of its own height in the middle of a scrolling page.
#[test]
fn a_finger_that_leaves_a_list_lets_go_of_it() {
    let mut h = harness(12, |s, _| {
        let list = lazy_list(s.names.len(), |s: &S, i| list_row(s.names[i].clone())).height(200.0);
        scroll(column((text("top").height(200.0), list, text("bottom").height(900.0))).gap(0.0)).el()
    });
    // Pull down at the top: rubber band, and the finger ends below the list.
    h.swipe(pt(100.0, 250.0), pt(100.0, 550.0), 0.4);
    h.settle();
    assert_eq!(h.get("Name 0").rect.y, 200.0);
}

#[test]
fn a_page_in_a_sheet_ignores_bars_beneath_it() {
    let mut h = harness(1, |s, _| {
        let page = scroll_page("Home", text("Content")).sheet(
            s.sheet,
            |s: &mut S, _| s.sheet = false,
            || sheet(scroll_page("Details", text("In the sheet")).height(300.0)).inset(0.0),
        );
        tab_view([tab(0, "Home", icons::HEART), tab(1, "More", icons::LIST)], bind!(s.tab), page).el()
    });
    h.state.sheet = true;
    h.input(Input::WindowActive(true));
    h.settle();
    let (sheet, title) = (h.nodes().into_iter().find(|n| n.role == Role::Dialog).unwrap().rect, h.get("Details").rect);
    assert!(title.y - sheet.y < 20.0);
}
