//! The command palette.

use liquid_rust::accesskit::{Action as Act, Role};
use liquid_rust::*;

#[derive(Default)]
struct App {
    open: bool,
    done: Vec<&'static str>,
    wrap: bool,
    locked: bool,
    recent: Vec<String>,
    note: String,
}
fn does(label: &'static str) -> MenuItem<App> {
    menu_item(label).on_select(move |app: &mut App, _| app.done.push(label))
}
fn menus(app: &App) -> [(&'static str, Menu<App>); 4] {
    let export = menu([does("PDF document"), does("Web page")]);
    let sort = [menu_header("Sort by"), does("Name").selected(true), does("Date").selected(false), menu_separator()];
    [
        (
            "File",
            menu([
                does("New window").icon(icons::APP_WINDOW).shortcut("cmd+shift+n"),
                does("Open file…").icon(icons::FOLDER_OPEN).shortcut("cmd+o"),
                does("Save").icon(icons::SAVE).shortcut("cmd+s").disabled(app.locked),
                does("Save as…").shortcut("cmd+shift+s"),
                menu_separator(),
                menu_item("Export").icon(icons::SHARE).submenu(export),
                does("Move to bin").icon(icons::TRASH).destructive(),
            ]),
        ),
        ("Edit", menu([does("Undo").shortcut("cmd+z"), does("Find in page").shortcut("cmd+f"), does("Sort lines")])),
        (
            "View",
            menu(
                sort.into_iter().chain([
                    menu_item("Wrap long lines")
                        .checked(app.wrap)
                        .keep_open()
                        .on_select(|app: &mut App, _| app.wrap = !app.wrap),
                    does("Zoom in").shortcut("cmd+plus"),
                    does("Zoom out").shortcut("cmd+-"),
                ]),
            ),
        ),
        ("Help", menu([does("Keyboard shortcuts"), does("Über diese App")])),
    ]
}
fn view(app: &App, _: &ViewCx) -> El<App> {
    column((menu_bar(menus(app)), text_field(bind!(app.note)).label("Note").padding(20.0), spacer()))
        .command_palette(bind!(app.open), command_palette(menus(app)))
}
fn open(w: f32, h: f32) -> Harness<App> {
    let mut h = Harness::with_size(App::default(), w, h, view).scale(2.0);
    h.settle();
    h.shortcut("cmd+k");
    h.settle();
    assert!(h.state.open);
    h
}
fn rows<S: 'static>(h: &Harness<S>) -> Vec<Found> {
    h.nodes().into_iter().filter(|n| n.role == Role::ListBoxOption).collect()
}
fn labels<S: 'static>(h: &Harness<S>) -> Vec<String> {
    rows(h).into_iter().map(|n| n.label).collect()
}
fn type_in<S: 'static>(h: &mut Harness<S>, t: &str) {
    h.shortcut("cmd+a");
    h.type_text(t);
    h.settle();
}

#[test]
fn typing_finds_what_the_menus_do() {
    let mut h = open(900.0, 640.0);
    h.screenshot("palette");
    assert_eq!(labels(&h)[..4], ["New window", "Open file…", "Save", "Save as…"]);
    type_in(&mut h, "sa");
    h.screenshot("palette-typed");
    assert_eq!(labels(&h)[..2], ["Save", "Save as…"]);
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!(h.state.done, ["Save as…"]);
    assert!(!h.state.open && rows(&h).is_empty());
    // Everything is as it was before.
    h.shortcut("cmd+s");
    assert_eq!(h.state.done, ["Save as…", "Save"]);
}

#[test]
fn submenus_and_headers_say_what_a_command_is_about() {
    let mut h = open(900.0, 640.0);
    type_in(&mut h, "export web");
    h.screenshot("palette-path");
    assert_eq!(labels(&h), ["Web page"]);
    type_in(&mut h, "sort");
    h.screenshot("palette-sort");
    assert_eq!(labels(&h), ["Sort lines", "Name", "Date"]);
    type_in(&mut h, "uber");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.done, ["Über diese App"]);
}

#[test]
fn what_was_used_last_comes_first() {
    let mut h = open(900.0, 640.0);
    for t in ["zoom out", "undo"] {
        type_in(&mut h, t);
        h.key(NamedKey::Enter);
        h.settle();
        h.shortcut("cmd+k");
        h.settle();
    }
    h.screenshot("palette-recent");
    assert_eq!(labels(&h)[..3], ["Undo", "Zoom out", "New window"]);
    type_in(&mut h, "zoom");
    assert_eq!(labels(&h), ["Zoom out", "Zoom in"]);

    // An app can keep it.
    let view = |app: &App, _: &ViewCx| {
        let palette = command_palette(menus(app)).recent(bind!(app.recent)).shortcut("cmd+shift+p").placeholder("Do…");
        spacer().command_palette(bind!(app.open), palette)
    };
    let mut h = Harness::with_size(App::default(), 900.0, 640.0, view);
    h.state.recent = vec!["View › Sort by › Date".into(), "Gone › Long ago".into()];
    h.update(|_| {});
    h.shortcut("cmd+shift+p");
    h.settle();
    assert_eq!(labels(&h)[..2], ["Date", "New window"]);
    assert!(h.exists("Do…"));
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.recent, ["File › New window", "View › Sort by › Date", "Gone › Long ago"]);
}

#[test]
fn it_opens_and_closes_in_every_way() {
    let mut h = open(900.0, 640.0);
    h.shortcut("cmd+k");
    assert!(!h.state.open);
    h.settle();
    h.click_label("Note");
    h.shortcut("cmd+k");
    h.type_text("zzz");
    h.settle();
    h.screenshot("palette-empty");
    assert!(rows(&h).is_empty() && h.exists("No results"));
    h.key(NamedKey::Enter);
    assert!(h.state.open && h.state.done.is_empty());
    h.key(NamedKey::Escape);
    h.settle();
    assert!(!h.state.open);
    assert_eq!(h.focused().unwrap().label, "Note", "the keyboard is back where it was");
    h.shortcut("cmd+k");
    h.settle();
    assert_eq!(rows(&h)[0].label, "New window", "it starts anew");
    h.click(pt(10.0, 600.0));
    assert!(!h.state.open);
    // A shortcut of a command works while it is open, too.
    h.shortcut("cmd+k");
    h.settle();
    h.shortcut("cmd+o");
    assert!(!h.state.open && h.state.done == ["Open file…"]);
}

#[test]
fn settings_can_stay_and_locked_things_are_left_out() {
    let mut h = open(900.0, 640.0);
    type_in(&mut h, "wrap");
    h.key(NamedKey::Enter);
    h.settle();
    h.screenshot("palette-checked");
    assert!(h.state.open && h.state.wrap);
    h.key(NamedKey::Enter);
    assert!(!h.state.wrap);
    // The commands change while one is highlighted.
    type_in(&mut h, "save");
    h.key(NamedKey::ArrowDown);
    h.update(|app| app.locked = true);
    h.settle();
    assert_eq!(labels(&h), ["Save as…"]);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.done, ["Save as…"]);
}

#[test]
fn pointers_and_screen_readers_reach_the_rows() {
    let mut h = open(900.0, 640.0);
    let chosen = |h: &Harness<App>| {
        let tree = h.access_tree();
        let active = tree.nodes.iter().find_map(|(_, n)| n.active_descendant()).expect("a row");
        let row = tree.nodes.iter().find(|(id, _)| *id == active).expect("it exists");
        assert!(row.1.is_selected() == Some(true));
        row.1.label().unwrap().to_string()
    };
    assert_eq!(chosen(&h), "New window");
    let save = h.get("Save").rect.center();
    h.move_to(save);
    h.move_to(save + pt(3.0, 0.0));
    h.run(0.1);
    assert_eq!(chosen(&h), "Save");
    // Far down, with the keyboard.
    for _ in 0..2 {
        h.key(NamedKey::PageDown);
    }
    h.settle();
    assert_eq!(chosen(&h), "Über diese App");
    h.screenshot("palette-end");
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert_eq!(chosen(&h), "New window");
    h.access("Undo", Act::Click, None);
    assert_eq!((h.state.done.as_slice(), h.state.open), (["Undo"].as_slice(), false));
}

#[test]
fn it_fits_any_window() {
    let mut h = Harness::with_size(App::default(), 390.0, 700.0, view).scale(2.0).dark();
    h.shortcut("cmd+k");
    h.settle();
    h.screenshot("palette-narrow");
    type_in(&mut h, "o");
    h.screenshot("palette-narrow-typed");
    let mut h = open(900.0, 640.0);
    h.settings(Settings { direction: Some(LayoutDirection::RightToLeft), ..Default::default() });
    type_in(&mut h, "op");
    h.screenshot("palette-rtl");
    let mut h = open(900.0, 640.0).dark();
    type_in(&mut h, "in");
    h.screenshot("palette-dark");
    // Small ones, too.
    let mut h = open(260.0, 120.0);
    h.key(NamedKey::ArrowUp);
    h.settle();
    h.resize(150.0, 40.0);
    h.settle();
    h.screenshot("palette-tiny");
}

#[test]
fn thousands_of_commands_are_no_burden() {
    let words = ["Open", "Close", "Move", "Rename", "Copy", "Export", "Archive", "Print"];
    let things = ["report", "invoice", "photo", "letter", "drawing", "recording", "table", "note"];
    let all = (0..10_000).map(|i| {
        let label = format!("{} {} {i}", words[i % 8], things[i / 8 % 8]);
        menu_item(label).on_select(move |app: &mut (bool, Vec<usize>), _| app.1.push(i))
    });
    let all = menu(all);
    let mut h = Harness::with_size((false, Vec::new()), 900.0, 640.0, move |app: &(bool, Vec<usize>), _| {
        let open = Binding::new(app.0, |app: &mut (bool, Vec<usize>), v, _| app.0 = v);
        spacer().command_palette(open, command_palette([("Files", all.clone())]))
    });
    h.shortcut("cmd+k");
    h.settle();
    assert!(rows(&h).len() < 30, "only what can be seen exists");
    let start = std::time::Instant::now();
    for c in "prin note 77".chars() {
        h.type_text(&c.to_string());
        h.frame();
    }
    println!("{:?} for each letter", start.elapsed() / 12);
    h.settle();
    assert!(rows(&h)[0].label.starts_with("Print note 77"));
    h.key(NamedKey::End);
    h.wheel(pt(450.0, 300.0), -200_000.0);
    h.settle();
    assert!(!rows(&h).is_empty());
    h.key(NamedKey::Enter);
    assert_eq!(h.state.1.len(), 1);
}

#[test]
fn fingers_scroll_and_tap() {
    let mut h = open(390.0, 700.0);
    let at = h.get("Save as…").rect.center();
    h.swipe(at, at - pt(0.0, 120.0), 0.2);
    h.settle();
    assert!(h.state.open && h.state.done.is_empty() && !labels(&h).contains(&"New window".to_string()));
    let at = h.get("Sort lines").rect.center();
    h.swipe(at, at, 0.05);
    h.settle();
    assert_eq!((h.state.done.as_slice(), h.state.open), (["Sort lines"].as_slice(), false));
}

#[test]
fn composed_text_keeps_its_keys() {
    let mut h = open(900.0, 640.0);
    h.ime(ImeEvent::Preedit("sav".into(), Some((3, 3))));
    h.key(NamedKey::Enter);
    h.key(NamedKey::ArrowDown);
    assert!(h.state.open && h.state.done.is_empty());
    h.ime(ImeEvent::Commit("save".into()));
    h.key(NamedKey::Enter);
    assert_eq!(h.state.done, ["Save"]);
}
