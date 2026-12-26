//! Text fields that offer to complete what is being typed.

use liquid_rust::*;

#[derive(Default)]
struct App {
    city: String,
    note: String,
    sent: Vec<String>,
    many: bool,
}
const CITIES: [&str; 6] = ["Oslo", "Osaka", "Kyoto", "Tromsø", "New Oslo", "Lagos"];

fn view(app: &App, _: &ViewCx) -> El<App> {
    let all =
        if app.many { (0..500).map(|i| format!("City {i}")).collect() } else { CITIES.map(String::from).to_vec() };
    let city = text_field(bind!(app.city)).label("City").placeholder("Where to?").suggestions(all);
    column((
        city.on_submit(|app: &mut App, _| app.sent.push(app.city.clone())),
        spacer(),
        text_field(bind!(app.note)).label("Note"),
    ))
    .items(Align::Stretch)
    .gap(12.0)
    .padding(20.0)
}
fn harness() -> Harness<App> {
    let mut h = Harness::with_size(App::default(), 340.0, 320.0, view).scale(2.0);
    h.click_label("City");
    h
}
fn offered(h: &Harness<App>) -> Vec<String> {
    h.nodes().into_iter().filter(|n| n.role == accesskit::Role::ListBoxOption).map(|n| n.label).collect()
}

#[test]
fn typing_narrows_down_what_is_offered() {
    let mut h = harness();
    assert!(offered(&h).is_empty(), "nothing is in the way before that");
    h.type_text("os");
    h.settle();
    assert_eq!(offered(&h), ["Oslo", "Osaka", "New Oslo", "Lagos"], "the beginning of a word counts most");
    h.screenshot("suggestions");
    h.type_text("l");
    assert_eq!(offered(&h), ["Oslo", "New Oslo"]);
    h.type_text("x");
    h.settle();
    assert!(offered(&h).is_empty());
    h.key(NamedKey::Backspace);
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!((h.state.sent.len(), h.state.city.as_str()), (1, "osl"), "Enter keeps what was typed");
    assert!(offered(&h).is_empty());
}

#[test]
fn suggestions_are_chosen_with_the_keyboard() {
    let mut h = harness();
    h.type_text("os");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ArrowDown);
    h.settle();
    h.screenshot("suggestions-chosen");
    h.set_appearance(Appearance::Dark);
    h.screenshot("suggestions-dark");
    let field = h.get("City");
    let row = h.get("Osaka");
    assert_eq!(field.node.active_descendant(), Some(row.id));
    assert!(field.focused && field.node.is_expanded() == Some(true) && row.node.is_selected() == Some(true));
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!(h.state.city, "Osaka");
    assert!(h.state.sent.is_empty() && offered(&h).is_empty());
    h.shortcut("cmd+z");
    assert_eq!(h.state.city, "os", "it can be undone like typing");

    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ArrowUp);
    h.key(NamedKey::Tab);
    assert_eq!(h.state.city, "Lagos", "Up goes round to the last one, and Tab takes it");
    assert_eq!(h.focused().unwrap().label, "Note");
    h.click_label("City");
    h.key(NamedKey::End);
    h.key(NamedKey::Backspace);
    h.settle();
    assert_eq!(offered(&h), ["Lagos"]);
    h.key(NamedKey::Escape);
    h.settle();
    assert!(offered(&h).is_empty() && h.focused().unwrap().label == "City");
}

#[test]
fn the_arrow_shows_all_suggestions_and_the_pointer_chooses() {
    let mut h = harness();
    h.type_text("xyz");
    h.click_label("Suggestions");
    assert_eq!(offered(&h).len(), CITIES.len());
    h.click_label("Suggestions");
    assert!(offered(&h).is_empty(), "the second click closes them");
    h.click_label("Suggestions");
    h.click_label("Tromsø");
    assert_eq!(h.state.city, "Tromsø");
    assert!(offered(&h).is_empty() && h.focused().unwrap().label == "City");
    h.click_label("Suggestions");
    h.click_label("Note");
    assert!(offered(&h).is_empty() && h.focused().unwrap().label == "Note", "one click closes them and goes on");
}

#[test]
fn many_suggestions_scroll() {
    let mut h = harness();
    h.update(|app| app.many = true);
    h.key(NamedKey::ArrowDown);
    for _ in 0..12 {
        h.key(NamedKey::ArrowDown);
    }
    h.settle();
    h.screenshot("suggestions-many");
    let list = h.nodes().into_iter().find(|n| n.role == accesskit::Role::ListBox).unwrap().rect;
    let r = h.get("City 11").rect;
    assert!(list.y <= r.y && r.bottom() <= list.bottom() && list.bottom() <= 320.0, "{r:?} {list:?}");
}

#[test]
fn suggestions_follow_the_direction_and_leave_composing_alone() {
    let mut h = harness();
    h.settings(Settings { direction: Some(LayoutDirection::RightToLeft), ..Default::default() });
    h.type_text("os");
    h.settle();
    h.screenshot("suggestions-rtl");
    let (field, row) = (h.get("City").rect, h.get("Oslo").rect);
    assert!(field.right() - row.right() < 12.0);
    h.key(NamedKey::ArrowDown);
    h.ime(ImeEvent::Preedit("か".into(), None));
    h.key(NamedKey::Enter);
    assert!(!h.state.city.contains("Oslo"), "Enter belongs to the input method");
}

#[test]
fn an_app_can_pick_suggestions_by_itself() {
    let mut h = Harness::new(App::default(), |app: &App, _| {
        search_field(bind!(app.city)).label("City").suggestions_as_given(["Bergen", "Aalborg"]).el()
    });
    h.click_label("City");
    h.type_text("x");
    h.settle();
    assert_eq!(offered(&h), ["Bergen", "Aalborg"]);
}

#[test]
fn a_finger_scrolls_suggestions_and_chooses_one() {
    let mut h = harness();
    h.update(|app| app.many = true);
    h.key(NamedKey::ArrowDown);
    h.settle();
    let from = h.get("City 5").rect.center();
    h.swipe(from, from - pt(0.0, 90.0), 0.3);
    h.settle();
    assert!(h.state.city.is_empty() && h.get("City 5").rect.center().y < from.y - 50.0);
    // The fling went on to about here.
    let row = h.nodes().into_iter().find(|n| n.label.starts_with("City ") && n.rect.y > 150.0).unwrap();
    let (name, row) = (row.label, row.rect.center());
    h.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: row });
    h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: row });
    h.settle();
    assert_eq!((h.state.city.as_str(), h.focused().unwrap().label.as_str()), (name.as_str(), "City"));
}

#[test]
fn a_new_list_does_not_change_what_is_highlighted() {
    struct Search {
        query: String,
        answers: Vec<&'static str>,
    }
    let app = Search { query: String::new(), answers: vec!["Bergen", "Aalborg"] };
    let mut h = Harness::new(app, |app: &Search, _| {
        search_field(bind!(app.query)).label("City").suggestions_as_given(app.answers.clone()).el()
    });
    h.click_label("City");
    h.type_text("x");
    h.key(NamedKey::ArrowDown);
    h.update(|app| app.answers = vec!["Oslo", "Turku", "Bergen"]);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.query, "Bergen", "the answers of a server may come at any moment");

    h.type_text("x");
    h.key(NamedKey::ArrowDown);
    h.update(|app| app.answers = vec!["Lagos", "Turku"]);
    h.settle();
    h.key(NamedKey::Enter);
    assert_eq!(h.state.query, "Bergenx", "what was highlighted is gone, and nothing else takes its place");
}

#[test]
fn suggestions_close_when_the_field_cannot_be_used() {
    let mut h = Harness::with_size((String::new(), false), 300.0, 300.0, |app: &(String, bool), _| {
        let city = Binding::new(app.0.clone(), |app: &mut (String, bool), v, _| app.0 = v);
        text_field(city).label("City").suggestions(CITIES).disabled(app.1).el()
    });
    h.click_label("City");
    h.type_text("os");
    assert!(h.exists("Oslo"));
    h.update(|app| app.1 = true);
    h.settle();
    assert!(!h.exists("Oslo"));
    h.update(|app| app.1 = false);
    h.settle();
    assert!(!h.exists("Oslo"), "nobody asked for them again");
}

#[test]
fn suggestions_stay_with_a_field_that_scrolls() {
    let mut h = Harness::with_size(App::default(), 340.0, 400.0, |app: &App, _| {
        let city = text_field(bind!(app.city)).label("City").suggestions(CITIES);
        scroll(column((gap(150.0), city, gap(900.0))).items(Align::Stretch).padding(20.0)).el()
    });
    h.click_label("City");
    h.type_text("os");
    h.settle();
    let gap = |h: &Harness<App>| h.get("Oslo").rect.y - h.get("City").rect.bottom();
    let before = gap(&h);
    h.wheel(pt(170.0, 60.0), -60.0);
    h.settle();
    assert!(!h.exists("Oslo") || (gap(&h) - before).abs() < 1.0, "{} {before}", gap(&h));
}

#[test]
fn escape_closes_suggestions_before_the_sheet_around_them() {
    let mut h = Harness::with_size((App::default(), true), 700.0, 500.0, |app: &(App, bool), _| {
        let city = Binding::new(app.0.city.clone(), |app: &mut (App, bool), v, _| app.0.city = v);
        text("Page").center().sheet(
            app.1,
            |app: &mut (App, bool), _| app.1 = false,
            move || text_field(city).label("City").suggestions(CITIES).padding(30.0),
        )
    });
    h.settle();
    h.click_label("City");
    h.type_text("os");
    h.settle();
    h.screenshot("suggestions-sheet");
    h.click_label("Osaka");
    assert_eq!((h.state.0.city.as_str(), h.state.1), ("Osaka", true), "a click on them is not one outside the sheet");
    h.key(NamedKey::Backspace);
    h.settle();
    assert!(h.exists("Osaka"));
    h.key(NamedKey::Escape);
    h.settle();
    assert!(!h.exists("Osaka") && h.state.1);
    h.key(NamedKey::Escape);
    assert!(!h.state.1);
}

#[test]
fn suggestions_find_room_near_the_edge_of_the_window() {
    let mut h = Harness::with_size(App::default(), 300.0, 260.0, |app: &App, _| {
        column((spacer(), text_field(bind!(app.city)).label("City").suggestions(CITIES))).padding(12.0)
    });
    h.click_label("City");
    h.key(NamedKey::ArrowDown);
    h.settle();
    h.screenshot("suggestions-above");
    let (list, field) = (h.get("Lagos").rect, h.get("City").rect);
    assert!(list.bottom() <= field.y, "{list:?} {field:?}");
}
