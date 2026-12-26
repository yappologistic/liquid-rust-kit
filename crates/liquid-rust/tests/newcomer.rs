//! What someone ran into who built a mail app with nothing but the guide.

use liquid_rust::*;

#[derive(Clone, Default)]
struct Draft {
    to: String,
}
struct App {
    n: usize,
    query: String,
    tab: usize,
    draft: Option<Draft>,
    toasts: Toasts<App>,
    selected: Option<usize>,
}
fn app() -> App {
    App { n: 60, query: String::new(), tab: 0, draft: None, toasts: Toasts::default(), selected: Some(1) }
}

fn inbox(app: &App) -> El<App> {
    list_page(
        toolbar("Inbox").trailing(toolbar_button(icons::SQUARE_PEN, "Write").on_press(|a: &mut App, cx| {
            a.draft = Some(Draft::default());
            cx.focus("to");
        })),
        lazy_list(app.n, |_: &App, i| {
            list_row(format!("Message {i}")).subtitle("Two books are due on Friday").detail("Yesterday")
        })
        .separators()
        .selection(bind!(app.selected)),
    )
    .pinned(search_field(bind!(app.query)))
    .sheet(
        app.draft.is_some(),
        |a: &mut App, _| a.draft = None,
        || {
            let to = text_field(bind!(app.draft?.to)).placeholder("To").key("to");
            sheet(column((to, "Hello"))).title("New message")
        },
    )
}
fn view(app: &App, _: &ViewCx) -> El<App> {
    layers((
        tab_view(
            [tab(0, icons::INBOX, "Inbox").badge(app.n), tab(1, icons::FLAG, "Other").badge(0)],
            bind!(app.tab),
            if app.tab == 0 { inbox(app) } else { "Other page".el() },
        ),
        toasts(&app.toasts, |a| &mut a.toasts),
    ))
}

#[test]
fn a_list_page_collapses_its_title_and_reaches_beneath_the_bars() {
    let mut h = Harness::with_size(app(), 390.0, 700.0, view).scale(2.0);
    h.settle();
    h.screenshot("list-page-top");
    let top = h.get("Message 0").rect;
    let search = h.nodes().into_iter().find(|n| n.role == accesskit::Role::SearchInput).unwrap().rect;
    assert!(search.y > 90.0 && search.bottom() <= top.y + 8.0, "{search:?} {top:?}");
    h.wheel(pt(200.0, 400.0), -300.0);
    h.settle();
    h.screenshot("list-page-scrolled");
    let stuck = h.nodes().into_iter().find(|n| n.role == accesskit::Role::SearchInput).unwrap().rect;
    assert!(stuck.y < 60.0 && stuck.y > 45.0, "stays below the bar: {stuck:?}");
    let last = h.nodes().into_iter().filter(|n| n.label.starts_with("Message")).map(|n| n.rect.bottom());
    assert!(last.fold(0.0, f32::max) > 690.0, "rows pass beneath the tab bar");
    h.wheel(pt(200.0, 400.0), -1e6);
    h.settle();
    assert!(h.get("Message 59").rect.bottom() < 625.0, "the last row comes to rest above the tab bar");
}

#[test]
fn a_toast_leaves_the_tab_bar_alone() {
    let mut h = Harness::with_size(app(), 390.0, 700.0, view).scale(2.0);
    h.update(|a| a.toasts.push(toast("Deleted").icon(icons::TRASH)));
    h.settle();
    h.screenshot("toast-above-tabs");
    assert!(h.get("Deleted").rect.bottom() < 625.0);
    h.click_label("Other");
    assert_eq!(h.state.tab, 1);
}

#[test]
fn missing_children_leave_no_gap() {
    let y = |present: bool| {
        let h = Harness::new(present, |p: &bool, _| {
            column(("One", p.then_some("Two"), (), "End")).gap(10.0).items(Align::Start).el()
        });
        (h.get("One").rect, h.get("End").rect.y)
    };
    let (one, end) = y(false);
    assert_eq!(end, one.bottom() + 10.0);
    assert!(y(true).1 > end + 10.0);

    let rows = |extra: bool| {
        let h = Harness::new(app(), move |_: &App, _| {
            section("Head", ("One", extra.then_some("Two"))).footer("Foot").position_in(Align::Start, Align::Start)
        });
        h.get("Foot").rect.y
    };
    assert!(rows(true) > rows(false) + 30.0);
}

#[test]
fn a_sheet_that_focuses_a_field_still_returns_focus() {
    let mut h = Harness::with_size(app(), 390.0, 700.0, view);
    h.click_label("Message 1");
    let before = h.focused().map(|f| f.id);
    assert!(before.is_some());
    h.access("Write", accesskit::Action::Click, None);
    assert_eq!(h.focused().unwrap().role, accesskit::Role::TextInput);
    h.type_text("maren");
    assert_eq!(h.state.draft.as_ref().unwrap().to, "maren");
    h.key(NamedKey::Escape);
    h.settle();
    assert!(h.state.draft.is_none());
    assert_eq!(h.focused().map(|f| f.id), before);
}

#[test]
fn zero_hides_badges_and_iterators_are_children() {
    let mut a = app();
    a.n = 0;
    let h = Harness::with_size(a, 390.0, 300.0, view);
    assert!(!h.nodes().iter().any(|n| n.label == "0" || n.value.as_deref() == Some("0")));
    let names = [String::from("a"), String::from("b")];
    let h = Harness::new((), move |_: &(), _| {
        column((&names[0], row(names.iter().map(button)), names.iter().any(|n| n == "c").then_some("c"))).el()
    });
    assert!(h.exists("a") && h.exists("b"));
}

#[test]
fn a_right_clicked_row_is_marked() {
    let mut h = Harness::with_size(app(), 390.0, 300.0, |app: &App, _| {
        lazy_list(app.n, |_: &App, i| {
            list_row(format!("Message {i}"))
                .subtitle("Two books are due on Friday")
                .context_menu(menu([menu_item("Archive")]))
        })
        .selection(bind!(app.selected))
        .el()
    })
    .scale(2.0);
    h.right_click(pt(200.0, 150.0));
    h.settle();
    h.screenshot("row-menu");
    assert!(h.exists("Archive"));
}

fn mail(app: &App, _: &ViewCx) -> El<App> {
    let list = list_page(
        toolbar("Inbox").trailing(toolbar_button(icons::SQUARE_PEN, "Write").on_press(|_: &mut App, _| {})),
        lazy_list(app.n, |_: &App, i| list_row(format!("Message {i}")).subtitle("Two books are due on Friday"))
            .separators()
            .selection(bind!(app.selected)),
    );
    let detail = app.selected.map(|i| {
        let bar = toolbar(format!("Subject {i}")).trailing(toolbar_button(icons::TRASH, "Delete"));
        scroll_page(bar, text("I walked the whole route on Sunday and it holds up better than we feared. ".repeat(9)))
    });
    let mail = list_detail(list, detail, |a: &mut App, _| a.selected = None)
        .empty(text("No message selected").secondary())
        .window_bar();
    let boxes = [sidebar_item(0, "Inbox").icon(icons::INBOX).badge(app.n), sidebar_item(1, "Sent").icon(icons::SEND)];
    window_frame(split_view(sidebar([sidebar_section("Mailboxes", boxes)], bind!(app.tab)), mail).window_bar()).el()
}

#[test]
fn three_columns_become_two_and_then_one() {
    let mut h = Harness::with_size(app(), 1100.0, 640.0, mail).scale(2.0);
    h.settle();
    h.screenshot("mail-wide");
    let (list, detail) = (h.get("Message 1").rect, h.get("Delete").rect);
    assert!(list.right() < detail.x);
    assert!(!h.exists("Back") && h.exists("Sent"));

    h.update(|a| a.selected = None);
    h.settle();
    assert!(h.exists("No message selected"));

    h.resize(400.0, 640.0);
    h.settle();
    h.screenshot("mail-narrow-list");
    assert!(h.exists("Message 3") && !h.exists("Delete"));
    h.click_label("Message 3");
    h.settle();
    h.screenshot("mail-narrow-detail");
    assert_eq!(h.state.selected, Some(3));
    assert!(h.exists("Delete"));
    // The first one in the bar, wherever the system's window buttons leave room for it.
    let bar = h.nodes().into_iter().filter(|n| n.rect.y < 40.0 && n.role == accesskit::Role::Button);
    let back = bar.min_by(|a, b| a.rect.x.total_cmp(&b.rect.x)).expect("a button back");
    h.click(back.rect.center());
    h.settle();
    assert_eq!(h.state.selected, None);
    assert!(!h.exists("Delete"));
}

#[test]
fn toolbar_buttons_without_room_move_into_a_menu() {
    let page = |log: &Vec<&'static str>, _: &ViewCx| {
        let b = |i, name: &'static str| toolbar_button(i, name).on_press(move |l: &mut Vec<_>, _| l.push(name));
        let group = toolbar_group((
            b(icons::REPLY, "Reply").tooltip("Reply"),
            b(icons::FLAG, "Flag"),
            b(icons::ARCHIVE, "Archive").disabled(log.contains(&"Reply")),
            b(icons::FOLDER, "Move").shortcut("cmd+m", |l: &mut Vec<_>, _| l.push("moved")),
            b(icons::TRASH, "Delete").destructive(),
        ));
        fixed_page(toolbar("Title").leading(icon_button(icons::PANEL_LEFT, "Sidebar")).trailing(group), "Body").el()
    };
    let mut h = Harness::with_size(vec![], 500.0, 300.0, page).scale(2.0);
    h.settle();
    assert!(h.exists("Delete") && !h.exists("More"));

    h.resize(200.0, 300.0);
    h.settle();
    assert!(!h.is_animating());
    assert!(h.exists("Reply") && !h.exists("Delete"));
    let more = h.get("More").rect;
    assert!(more.right() < 200.0 && more.w > 25.0, "{more:?}");
    h.click_label("Reply");
    h.click_label("More");
    h.settle();
    h.screenshot("toolbar-more");
    h.click_label("Delete");
    assert_eq!(h.state, ["Reply", "Delete"]);
    h.settle();
    h.shortcut("cmd+m");
    assert_eq!(h.state.last(), Some(&"moved"), "shortcuts work without the button");

    h.resize(500.0, 300.0);
    h.settle();
    assert!(h.exists("Delete") && !h.exists("More"));
}

#[test]
fn built_in_words_can_be_translated() {
    translate(|w| (w == "Back").then(|| "Tilbage".into()));
    let h = Harness::new((), |_: &(), _| {
        navigation_stack(Binding::new(vec![1], |_, _, _| {}), fixed_page("A", "a"), |_: &i32| fixed_page("B", "b")).el()
    });
    assert!(h.exists("Tilbage") && !h.exists("Back"));
}

#[test]
fn on_change_runs_in_addition_to_the_binding() {
    let mut a = app();
    a.n = 0;
    let mut h = Harness::with_size(a, 390.0, 700.0, |app: &App, _| {
        let tabs = [tab(0, icons::INBOX, "One"), tab(1, icons::FLAG, "Two")];
        tab_view(tabs, bind!(app.tab), "Page").on_change(|app: &mut App, tab, _| app.n += 10 + tab).el()
    });
    h.click_label("Two");
    assert_eq!((h.state.tab, h.state.n), (1, 11));
}

#[test]
fn wrapped_rows_centre_their_children_and_masonry_leaves_no_gaps() {
    let block = |name: &'static str, h: f32| text(name).max_lines(1).height(h);
    let h = Harness::with_size((), 320.0, 400.0, move |_: &(), _| {
        wrap_row(8.0, (block("Low", 20.0), block("High", 40.0))).el()
    });
    assert_eq!(h.get("Low").rect.center().y, h.get("High").rect.center().y);

    let h = Harness::with_size((), 320.0, 400.0, move |_: &(), _| {
        masonry(140.0, 10.0, (block("A", 100.0), block("B", 40.0), block("C", 40.0), (), block("D", 30.0))).el()
    });
    let at = |name| h.get(name).rect;
    assert_eq!((at("A").y, at("B").y), (0.0, 0.0));
    assert_eq!((at("C").x, at("D").x), (at("B").x, at("B").x), "both fit beside the tall one");
    assert!((at("C").center().y - at("B").center().y - 50.0).abs() < 1.0);
}

#[test]
fn empty_headers_and_footers_take_no_space() {
    let height = |header: &'static str, footer: &'static str| {
        let h = Harness::with_size((), 320.0, 400.0, move |_: &(), _| {
            column((section(header, list_row("Row")).footer(footer), text("After"))).gap(0.0).el()
        });
        h.get("After").rect.y
    };
    assert!(height("", "") < height("Header", "") && height("", "") < height("", "Footer"));
    let none = Harness::with_size((), 320.0, 400.0, |_: &(), _| {
        column((section((), list_row("Row")), text("After"))).gap(0.0).el()
    });
    assert_eq!(height("", ""), none.get("After").rect.y);
}

#[test]
fn an_app_that_is_waiting_for_something_can_be_tested() {
    #[derive(Default)]
    struct App {
        answer: Option<u32>,
        cancelled: bool,
    }
    let (reply, server) = std::sync::mpsc::channel();
    let ask = |_: &mut App, cx: &mut Cx| cx.spawn(move || server.recv(), |app: &mut App, n, _| app.answer = n.ok());
    let mut h = Harness::new(App::default(), |app: &App, _| match app.answer {
        Some(n) => format!("It is {n}").el(),
        None => column((spinner(), button("Cancel").on_press(|app: &mut App, _| app.cancelled = true))).el(),
    });
    h.with_cx(ask);
    h.click_label("Cancel");
    assert!(h.state.cancelled, "a spinner does not hold up the test");
    assert!(h.is_animating(), "but it does turn");
    reply.send(42).unwrap();
    h.wait_until(|app| app.answer.is_some());
    assert!(h.exists("It is 42"));
    h.settle();
    assert!(!h.is_animating());
}

#[test]
#[should_panic(expected = "this is for an app with the state `u8`, but it is `i32`")]
fn a_callback_for_another_state_says_so() {
    Harness::new(0i32, |_, _| "".el()).with_cx(|_, cx| cx.after(1.0, |n: &mut u8, _| *n = 1));
}

#[test]
fn icons_are_found_by_the_names_they_had_before() {
    assert_eq!(icons::MUSIC, icons::EIGHTH_NOTES);
    assert_eq!(icons::TRIANGLE_ALERT, icons::TRIANGLE_EXCLAMATION_POINT);
}

#[test]
fn files_can_be_dropped_on_a_view() {
    let view = |files: &Vec<std::path::PathBuf>, _: &ViewCx| {
        fixed_page("Import", empty_state(icons::FILE_UP, "Drop files here").message(files.len().to_string()))
            .on_files_dropped(|all: &mut Vec<_>, files, _| all.extend(files))
    };
    let mut h = Harness::with_size(Vec::new(), 420.0, 320.0, view).scale(2.0);
    let plain = h.screenshot("files-plain");
    let files = vec!["a.csv".into(), "b.csv".into()];
    h.input(Input::FilesHovered(files.clone()));
    h.settle();
    let lit = h.screenshot("files-over");
    assert!(lit.data != plain.data, "it says that they can be let go here");
    h.input(Input::FilesHovered(Vec::new()));
    h.settle();
    assert!(h.render().data == plain.data);
    h.input(Input::FilesHovered(files.clone()));
    h.input(Input::FilesDropped(files.clone()));
    h.settle();
    assert_eq!(h.state, files);
    assert!(h.exists("2"));
}

#[test]
fn files_reach_a_small_place_for_them() {
    let mut h = Harness::with_size(Vec::new(), 420.0, 320.0, |files: &Vec<std::path::PathBuf>, _: &ViewCx| {
        let strip = text("Attach files").on_files_dropped(|all: &mut Vec<_>, files, _| all.extend(files));
        column((text(files.len().to_string()), spacer(), strip)).el()
    });
    h.input(Input::FilesHovered(vec!["a.csv".into()]));
    h.input(Input::FilesDropped(vec!["a.csv".into()]));
    assert_eq!(h.state.len(), 1, "it lit up, and systems do not tell where files are let go");
}

#[test]
fn buttons_that_differ_can_share_an_array() {
    let h = Harness::new((), |_: &(), _| {
        let undo = toolbar_button(icons::UNDO, "Undo").on_press(|_, _| {}).disabled(true);
        toolbar_group([undo, toolbar_button(icons::PLUS, "New").on_press(|_, _| {})])
    });
    assert!(h.get("Undo").node.is_disabled() && !h.get("New").node.is_disabled());
}

#[test]
fn rows_of_a_table_have_menus() {
    struct App {
        songs: Vec<&'static str>,
        queue: Vec<&'static str>,
    }
    let songs = |app: &App, _: &ViewCx| {
        table([table_column("Title", |app: &App, i| app.songs[i])], app.songs.len())
            .row_menu(|app: &App, i| {
                let song = app.songs[i];
                menu([menu_item("Add to queue").on_select(move |app: &mut App, _| app.queue.push(song))])
            })
            .el()
    };
    let mut h = Harness::with_size(App { songs: vec!["One", "Two"], queue: vec![] }, 400.0, 300.0, songs);
    let two = h.get("Two").rect;
    h.right_click(pt(300.0, two.center().y));
    h.click_label("Add to queue");
    assert_eq!(h.state.queue, ["Two"]);
}

#[test]
fn lines_and_columns_can_have_gaps_of_their_own() {
    let box_ = |n: usize| text(format!("b{n}")).size(40.0, 20.0);
    let mut h = Harness::with_size((), 100.0, 200.0, move |_: &(), _| {
        column((wrap_row((10.0, 30.0), (0..3).map(box_)), masonry(40.0, (20.0, 5.0), (3..6).map(box_)))).gap(0.0).el()
    });
    h.settle();
    let at = |n: &str| h.get(n).rect.origin();
    assert_eq!((at("b1") - at("b0"), at("b2") - at("b0")), (pt(50.0, 0.0), pt(0.0, 50.0)));
    assert_eq!((at("b4") - at("b3"), at("b5") - at("b3")), (pt(60.0, 0.0), pt(0.0, 25.0)));
}

#[test]
fn one_child_needs_no_tuple() {
    let h = Harness::new(0.5f32, |v: &f32, _| {
        let volume = Binding::new(*v, |s: &mut f32, v, _| *s = v);
        let rows = section("Sound", slider(0.0..=1.0, volume).label("Volume"));
        column((column(text("alone")), row("words"), row((*v > 1.0).then(|| text("loud"))), form(rows))).el()
    });
    assert!(h.exists("alone") && h.exists("words") && h.exists("Volume") && !h.exists("loud"));
}

#[test]
fn what_an_app_keeps_can_be_printed_and_copied() {
    #[derive(Clone, Debug, Default)]
    struct App {
        toasts: Toasts<App>,
        list: ListHandle,
        history: History<String>,
        selected: Selection,
    }
    let mut app = App::default();
    app.toasts.push("Saved");
    app.history.record(&"before".to_string());
    app.selected.insert(2);
    let said = format!("{:?}", app.clone());
    assert!(said.contains("Saved") && said.contains("visible: 0..0"), "{said}");
}

#[test]
fn every_setting_goes_back_to_the_one_of_the_system() {
    let mut h = Harness::new(false, |_: &bool, _| button("Any component can be a whole interface"));
    h.with_cx(|_, cx| {
        cx.set_accent(Color::BLACK);
        cx.set_appearance(Appearance::Dark);
        cx.set_language("de");
        cx.set_zoom(1.5);
    });
    h.with_cx(|_, cx| {
        assert_ne!(*cx.settings(), Settings::default());
        cx.set_accent(None);
        cx.set_appearance(None);
        cx.set_language(None);
        cx.set_zoom(None);
        assert_eq!(*cx.settings(), Settings::default());
    });
}
