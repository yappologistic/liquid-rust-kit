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
            [tab(0, "Inbox", icons::INBOX).badge(app.n), tab(1, "Other", icons::FLAG).badge(0)],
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
            section("Head", ("One", extra.then_some("Two")), "Foot").position_in(Align::Start, Align::Start)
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
    let names = vec![String::from("a"), String::from("b")];
    let h = Harness::new((), move |_: &(), _| {
        column((&names[0], row(names.iter().map(|n| button(n))), names.iter().any(|n| n == "c").then_some("c"))).el()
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
