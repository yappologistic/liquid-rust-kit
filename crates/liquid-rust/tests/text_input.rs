//! Text fields and editors, used the way a person or a screen reader would.

use liquid_rust::*;

#[allow(dead_code)]
#[path = "../examples/notes.rs"]
mod example;

#[derive(Default)]
struct S {
    text: String,
    other: String,
    log: Vec<String>,
    error: Option<String>,
}
fn with(text: &str) -> S {
    S { text: text.into(), ..Default::default() }
}

/// A field labelled "field" above one labelled "other".
fn field(text: &str) -> Harness<S> {
    custom(text, |f| f)
}
fn custom(text: &str, f: impl Fn(TextField<S>) -> TextField<S> + 'static) -> Harness<S> {
    Harness::with_size(with(text), 300.0, 120.0, move |s, _| {
        column((
            f(text_field(bind!(s.text)).label("field")),
            text_field(bind!(s.other)).label("other").placeholder("Placeholder"),
        ))
        .padding(10.0)
    })
}
fn editor(text: &str) -> Harness<S> {
    custom_editor(text, |e| e)
}
fn custom_editor(text: &str, f: impl Fn(TextEditor<S>) -> TextEditor<S> + 'static) -> Harness<S> {
    Harness::with_size(with(text), 300.0, 200.0, move |s, _| {
        column((f(text_editor(bind!(s.text)).label("editor")).flex(1.0), text_field(bind!(s.other)).label("other")))
            .items(Align::Stretch)
            .padding(10.0)
    })
}
fn focus(h: &mut Harness<S>) {
    h.key(NamedKey::Tab);
    h.settle();
}
/// What is selected, found out by copying it.
fn selected(h: &mut Harness<S>) -> String {
    h.set_clipboard("");
    h.shortcut("cmd+c");
    h.clipboard().unwrap_or_default()
}
fn shift(h: &mut Harness<S>, k: NamedKey) {
    h.key_with(k, Modifiers::SHIFT);
}
const WORD: Modifiers = if cfg!(target_os = "macos") {
    Modifiers { alt: true, ..Modifiers::NONE }
} else {
    Modifiers { ctrl: true, ..Modifiers::NONE }
};

// ---- fields ------------------------------------------------------------------

#[test]
fn typing_changes_the_app_and_enter_submits() {
    let mut h = custom("", |f| f.on_submit(|s, _| s.log.push(format!("sent {}", s.text))));
    h.click_label("field");
    h.type_text("Hello, wörld 👋");
    assert_eq!(h.state.text, "Hello, wörld 👋");
    assert_eq!(h.get("field").value.as_deref(), Some("Hello, wörld 👋"));
    h.key(NamedKey::Backspace);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.log, ["sent Hello, wörld "]);
    h.key(NamedKey::Home);
    h.key(NamedKey::Delete);
    assert_eq!(h.state.text, "ello, wörld ");
}

#[test]
fn tab_selects_everything_and_moves_on() {
    let mut h = field("old");
    focus(&mut h);
    assert_eq!(h.focused().unwrap().label, "field");
    assert_eq!(selected(&mut h), "old");
    h.type_text("new");
    assert_eq!(h.state.text, "new");
    focus(&mut h);
    assert_eq!(h.focused().unwrap().label, "other");
}

#[test]
fn a_plain_value_can_only_be_read() {
    let mut h = Harness::new(S::default(), |_, _| text_field("fixed".to_owned()).label("field").el());
    h.click_label("field");
    h.type_text("x");
    h.key(NamedKey::Backspace);
    assert_eq!(h.get("field").value.as_deref(), Some("fixed"));
    assert!(h.get("field").node.is_read_only());
    h.shortcut("cmd+a");
    assert_eq!(selected(&mut h), "fixed");
    h.shortcut("cmd+x");
    assert_eq!(h.get("field").value.as_deref(), Some("fixed"));
}

#[test]
fn disabled_fields_do_nothing() {
    let mut h =
        Harness::new(with("a"), |s: &S, _| text_field(bind!(s.text)).label("field").clear_button().disabled(true));
    h.click_label("field");
    h.type_text("x");
    assert!(h.focused().is_none() && h.state.text == "a");
}

#[test]
fn mouse_selection_by_character_word_and_all() {
    let mut h = field("one two three");
    let r = h.get("field").rect;
    let y = r.center().y;
    h.drag(pt(r.x + 2.0, y), pt(r.right() - 2.0, y));
    assert_eq!(selected(&mut h), "one two three");
    h.double_click(pt(r.x + 50.0, y));
    assert_eq!(selected(&mut h), "two");
    // Dragging on after a double click adds whole words, in both directions.
    h.run(1.0);
    h.press();
    h.release();
    h.press();
    h.move_to(pt(r.x + 80.0, y));
    assert_eq!(selected(&mut h), "two three");
    h.move_to(pt(r.x + 14.0, y));
    h.release();
    assert_eq!(selected(&mut h), "one two");
    h.run(1.0);
    for _ in 0..3 {
        h.press();
        h.release();
    }
    assert_eq!(selected(&mut h), "one two three");
    // Shift-click extends from where the selection started.
    h.click(pt(r.x + 1.0, y));
    h.input(Input::Modifiers(Modifiers::SHIFT));
    h.click(pt(r.right() - 2.0, y));
    h.input(Input::Modifiers(Modifiers::NONE));
    assert_eq!(selected(&mut h), "one two three");
}

#[test]
fn keyboard_selection_and_words() {
    let mut h = field("one two three");
    focus(&mut h);
    h.key(NamedKey::End);
    h.key_with(NamedKey::ArrowLeft, Modifiers { shift: true, ..WORD });
    assert_eq!(selected(&mut h), "three");
    shift(&mut h, NamedKey::ArrowRight);
    assert_eq!(selected(&mut h), "hree");
    // Without Shift the selection collapses to the side of the arrow.
    h.key(NamedKey::ArrowLeft);
    h.type_text("-");
    assert_eq!(h.state.text, "one two t-hree");
    // Punctuation is a word of its own.
    h.key_with(NamedKey::Backspace, WORD);
    assert_eq!(h.state.text, "one two three");
    h.key_with(NamedKey::Backspace, WORD);
    assert_eq!(h.state.text, "one two hree");
    h.key_with(NamedKey::Backspace, WORD);
    assert_eq!(h.state.text, "one hree");
    shift(&mut h, NamedKey::Home);
    assert_eq!(selected(&mut h), "one ");
    h.key(NamedKey::Delete);
    assert_eq!(h.state.text, "hree");
    h.key_with(NamedKey::Delete, WORD);
    assert_eq!(h.state.text, "");
}

#[test]
fn clipboard_round_trip_flattens_lines_in_a_field() {
    let mut h = field("abc");
    focus(&mut h);
    h.shortcut("cmd+x");
    assert_eq!(h.state.text, "");
    h.shortcut("cmd+v");
    h.shortcut("cmd+v");
    assert_eq!(h.state.text, "abcabc");
    h.set_clipboard("x\r\ny\tz\u{7}\n");
    h.shortcut("cmd+a");
    h.shortcut("cmd+v");
    assert_eq!(h.state.text, "x y z");
}

#[test]
fn undo_and_redo_go_word_by_word() {
    let mut h = field("");
    focus(&mut h);
    h.type_text("one two");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "one ");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "");
    h.shortcut("cmd+shift+z");
    h.shortcut("cmd+shift+z");
    assert_eq!(h.state.text, "one two");
    // Replacing a selection is undone together with the selection.
    h.shortcut("cmd+a");
    h.type_text("x");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "one two");
    assert_eq!(selected(&mut h), "one two");
}

#[test]
fn the_app_may_change_or_refuse_what_is_typed() {
    // Changes the case. The caret stays where it was.
    let mut h = custom("AC", |f| f.on_change(|s, v, _| s.text = v.to_uppercase()));
    focus(&mut h);
    h.key(NamedKey::Home);
    h.key(NamedKey::ArrowRight);
    h.type_text("bß");
    assert_eq!(h.state.text, "ABSSC");
    h.type_text("d");
    assert_eq!(h.state.text, "ABSSDC", "the caret follows text that became longer");
    while h.state.text != "AC" {
        let before = h.state.text.clone();
        h.shortcut("cmd+z");
        assert_ne!(h.state.text, before, "every undo does something");
    }

    // Refuses everything but digits.
    let mut h = custom("12", |f| {
        f.on_change(|s, v, _| {
            s.log.push(v.clone());
            s.text = v.chars().filter(char::is_ascii_digit).collect();
        })
    });
    focus(&mut h);
    h.key(NamedKey::End);
    h.type_text("a3");
    assert_eq!(h.state.text, "123");
    assert_eq!(h.get("field").value.as_deref(), Some("123"));
    assert_eq!(h.state.log, ["12a", "123"], "adopting a value is not a change");
}

#[test]
fn changes_from_elsewhere_keep_the_caret_and_drop_the_history() {
    let mut h = field("hello world");
    focus(&mut h);
    h.key(NamedKey::End);
    h.type_text("!");
    h.state.text = "Oh, hello world!".into();
    h.resize(301.0, 120.0);
    h.type_text("?");
    assert_eq!(h.state.text, "Oh, hello world!?");
    h.shortcut("cmd+z");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "Oh, hello world!");
}

#[test]
fn length_limit() {
    let mut h = custom("", |f| f.max_length(5));
    focus(&mut h);
    h.type_text("123456");
    assert_eq!(h.state.text, "12345");
    h.set_clipboard("äöüßabc");
    h.key(NamedKey::Backspace);
    h.shortcut("cmd+v");
    assert_eq!(h.state.text, "1234ä");
    h.shortcut("cmd+a");
    h.shortcut("cmd+v");
    assert_eq!(h.state.text, "äöüßa");
}

#[test]
fn clear_buttons_can_be_undone() {
    let mut h = custom("text", |f| f.clear_button());
    h.click_label("Clear");
    assert_eq!(h.state.text, "");
    assert!(!h.exists("Clear"), "there is nothing left to clear");
    assert_eq!(h.focused().unwrap().label, "field");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "text");
}

#[test]
fn search_fields_clear_with_escape() {
    let mut h = Harness::new(with("query"), |s: &S, _| {
        search_field(bind!(s.text)).label("find").shortcut("escape", |s: &mut S, _| s.log.push("closed".into()))
    });
    assert_eq!(h.get("find").role, accesskit::Role::SearchInput);
    focus(&mut h);
    h.key(NamedKey::Escape);
    assert_eq!(h.state.text, "");
    assert!(h.state.log.is_empty());
    // Once empty, Escape is free for others.
    h.key(NamedKey::Escape);
    assert_eq!(h.state.log, ["closed"]);
}

#[test]
fn secrets_stay_secret() {
    let mut h = Harness::new(with("my secret"), |s: &S, _| secure_field(bind!(s.text)).label("password").el());
    let n = h.get("password");
    assert_eq!(n.role, accesskit::Role::PasswordInput);
    assert!(!n.value.unwrap().contains(char::is_alphanumeric));
    focus(&mut h);
    h.set_clipboard("before");
    h.shortcut("cmd+c");
    h.shortcut("cmd+x");
    assert_eq!(h.clipboard().unwrap(), "before");
    assert_eq!(h.state.text, "my secret");
    // Words are not told apart, by keyboard or by mouse.
    h.key(NamedKey::End);
    h.key_with(NamedKey::ArrowLeft, WORD);
    h.type_text("x");
    assert_eq!(h.state.text, "xmy secret");
    let r = h.get("password").rect;
    h.double_click(pt(r.x + 14.0, r.center().y));
    h.type_text("p");
    assert_eq!(h.state.text, "p");
    // Revealing shows it on screen only.
    h.click_label("Show");
    assert!(h.exists("Hide"));
    assert_eq!(h.get("password").value.as_deref(), Some("•"));
    h.ime(ImeEvent::Preedit("ä".into(), None));
    h.ime(ImeEvent::Commit("ä".into()));
    assert_eq!(h.state.text, "pä");
}

#[test]
fn errors_are_shown_and_announced() {
    let mut h = Harness::new(S::default(), |s: &S, _| {
        column((text_field(bind!(s.text)).label("field").error(s.error.as_deref()), text("below"))).el()
    });
    let y = h.get("below").rect.y;
    h.state.error = Some("Too short".into());
    h.resize(801.0, 600.0);
    assert!(h.settle() > 0.1, "makes room smoothly");
    assert!(h.get("below").rect.y > y + 10.0);
    let n = h.get("field").node;
    assert!(n.invalid().is_some() && n.description() == Some("Too short"));
    assert!(h.exists("Too short"));
    h.state.error = None;
    h.resize(800.0, 600.0);
    h.settle();
    assert_eq!(h.get("below").rect.y, y);
}

#[test]
fn errors_come_to_rest_where_there_is_too_little_room() {
    let mut h = Harness::with_size(S::default(), 220.0, 400.0, |s: &S, _| {
        let field = text_field(bind!(s.text)).error(s.error.as_deref()).width(280.0);
        row((field, button("Share"), spacer(), text("230 words"))).items(Align::Start).el()
    });
    h.update(|s| s.error = Some("This does not look like an email address.".into()));
    h.settle();
}

#[test]
fn focus_changes_are_reported_once() {
    let mut h = custom("", |f| f.on_focus_change(|s, on, _| s.log.push(on.to_string())));
    h.click_label("field");
    h.click_label("field");
    h.click_label("other");
    assert_eq!(h.state.log, ["true", "false"]);
}

#[test]
fn assistive_technology_can_set_the_value() {
    let mut h = field("old");
    focus(&mut h);
    assert!(h.get("field").node.supports_action(accesskit::Action::SetValue));
    h.access("field", accesskit::Action::SetValue, Some(accesskit::ActionData::Value("dictated".into())));
    assert_eq!(h.state.text, "dictated");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "old");
}

// ---- editors -----------------------------------------------------------------

fn lines(n: usize) -> String {
    (0..n).map(|i| format!("Line {i} of the text\n")).collect()
}
/// The caret as the system's input method sees it.
fn caret(h: &mut Harness<S>) -> Rect {
    h.settle();
    h.ime_area().unwrap()
}

#[test]
fn enter_makes_lines_and_arrows_move_between_them() {
    let mut h = editor("");
    assert_eq!(h.get("editor").role, accesskit::Role::MultilineTextInput);
    h.click_label("editor");
    h.type_text("long line");
    h.key(NamedKey::Enter);
    h.type_text("ab");
    h.key(NamedKey::Enter);
    h.type_text("another line");
    assert_eq!(h.state.text, "long line\nab\nanother line");
    // Up and down remember the column while passing a short line.
    h.key(NamedKey::Home);
    for _ in 0..7 {
        h.key(NamedKey::ArrowRight);
    }
    h.key(NamedKey::ArrowUp);
    h.key(NamedKey::ArrowUp);
    h.type_text("|");
    let at = h.state.text.find('|').unwrap();
    assert!((6..9).contains(&at), "{:?}", h.state.text);
    h.key(NamedKey::ArrowUp);
    h.type_text("^");
    assert!(h.state.text.starts_with('^'), "up from the first line goes to its start");
}

#[test]
fn wrapped_lines() {
    let text = "some words that do not fit into a single line of this small editor at all";
    let mut h = editor(text);
    h.click_label("editor");
    h.key_with(NamedKey::Home, Modifiers::COMMAND);
    if cfg!(target_os = "macos") {
        h.key_with(NamedKey::ArrowUp, Modifiers::COMMAND);
    }
    let first = caret(&mut h);
    shift(&mut h, NamedKey::End);
    let line = selected(&mut h);
    assert!(line.len() > 20 && line.len() < text.len() && text.starts_with(&line));
    // The end of the first line is not the start of the second.
    assert!(caret(&mut h).x > first.x + 100.0 && caret(&mut h).y == first.y);
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Home);
    let second = caret(&mut h);
    assert!(second.y > first.y && (second.x - first.x).abs() < 1.0);
}

#[test]
fn long_text_scrolls_to_the_caret() {
    let mut h = editor(&lines(5000));
    let r = h.get("editor").rect;
    h.click_label("editor");
    let end = if cfg!(target_os = "macos") { NamedKey::ArrowDown } else { NamedKey::End };
    h.key_with(end, Modifiers::COMMAND);
    h.type_text("the end");
    assert!(h.state.text.ends_with("Line 4999 of the text\nthe end"));
    let c = caret(&mut h);
    assert!(r.contains(c.center()), "{c:?} is outside {r:?}");
    for _ in 0..30 {
        h.key(NamedKey::ArrowUp);
    }
    assert!(r.contains(caret(&mut h).center()));
    // Looking elsewhere does not lose the place, and typing returns to it.
    h.wheel(r.center(), 100000.0);
    h.settle();
    assert!(!r.contains(caret(&mut h).center()));
    h.type_text("x");
    assert!(r.contains(caret(&mut h).center()));
    let line = h.state.text.lines().rev().nth(30).unwrap();
    assert!(line.contains('x'), "{line}");
}

#[test]
fn page_keys_and_wheel() {
    let mut h = editor(&lines(100));
    h.click(h.get("editor").rect.origin() + pt(14.0, 14.0));
    let before = caret(&mut h);
    h.key(NamedKey::PageDown);
    h.key(NamedKey::PageUp);
    assert_eq!(caret(&mut h), before);
    h.key_with(NamedKey::PageDown, Modifiers::SHIFT);
    let n = selected(&mut h).lines().count();
    assert!((4..9).contains(&n), "{n} lines on a page");
}

#[test]
fn dragging_past_the_edge_scrolls_and_selects() {
    let mut h = editor(&lines(100));
    let r = h.get("editor").rect;
    h.move_to(r.origin() + pt(14.0, 14.0));
    h.press();
    h.move_to(pt(r.x + 30.0, r.bottom() + 30.0));
    h.run(1.5);
    let n = selected(&mut h).lines().count();
    assert!(n > 12, "{n} lines");
    h.release();
    assert!(h.settle() < 3.0, "scrolling ends with the drag");
    assert!(selected(&mut h).lines().count() < 100);
}

#[test]
fn growing_with_the_text() {
    let mut h = Harness::with_size(with("a"), 300.0, 400.0, |s, _| {
        column((text_editor(bind!(s.text)).label("editor").min_lines(2).max_lines(5), text("below"))).el()
    });
    let height = |h: &Harness<S>| h.get("editor").rect.h;
    let two = height(&h);
    h.click_label("editor");
    let end = if cfg!(target_os = "macos") { NamedKey::ArrowDown } else { NamedKey::End };
    h.key_with(end, Modifiers::COMMAND);
    h.key(NamedKey::Enter);
    assert_eq!(height(&h), two);
    h.key(NamedKey::Enter);
    assert!(height(&h) > two + 10.0);
    for _ in 0..10 {
        h.key(NamedKey::Enter);
    }
    let five = height(&h);
    assert!(five > two * 1.8 && five < two * 2.6, "{two} {five}");
    assert!(h.get("editor").rect.contains(caret(&mut h).center()));
}

#[test]
fn tab_moves_focus_unless_it_indents() {
    let mut h = editor("a");
    focus(&mut h);
    focus(&mut h);
    assert_eq!(h.focused().unwrap().label, "other");

    let mut h = custom_editor("a\nb\nc", |e| e.tab_inserts("  "));
    focus(&mut h);
    let start = if cfg!(target_os = "macos") { NamedKey::ArrowUp } else { NamedKey::Home };
    h.key_with(start, Modifiers::COMMAND);
    h.key(NamedKey::Tab);
    assert_eq!(h.state.text, "  a\nb\nc");
    // New lines continue with the same indentation.
    h.key(NamedKey::End);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.text, "  a\n  \nb\nc");
    shift(&mut h, NamedKey::Tab);
    assert_eq!(h.state.text, "  a\n\nb\nc");
    // Several lines move together.
    h.shortcut("cmd+a");
    h.key(NamedKey::Tab);
    assert!(h.state.text.contains("    a\n") && h.state.text.ends_with("  b\n  c"), "{:?}", h.state.text);
    shift(&mut h, NamedKey::Tab);
    assert_eq!(h.state.text, "  a\n\nb\nc");
    // There is a way out for people who only use the keyboard.
    h.key(NamedKey::Escape);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "other");
    shift(&mut h, NamedKey::Tab);
    h.key(NamedKey::Escape);
    shift(&mut h, NamedKey::Tab);
    assert_ne!(h.focused().unwrap().label, "editor");
}

#[test]
fn read_only_text_can_be_selected() {
    let mut h = custom_editor("one\ntwo", |e| e.read_only(true).tab_inserts("  "));
    focus(&mut h);
    h.type_text("x");
    h.key(NamedKey::Enter);
    h.shortcut("cmd+v");
    assert_eq!(h.state.text, "one\ntwo");
    h.shortcut("cmd+a");
    assert_eq!(selected(&mut h), "one\ntwo");
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "other");
}

#[test]
fn triple_click_selects_a_paragraph() {
    let mut h = editor("first one\nsecond one\nthird");
    h.move_to(h.get("editor").rect.origin() + pt(40.0, 38.0));
    for _ in 0..3 {
        h.press();
        h.release();
    }
    assert_eq!(selected(&mut h).trim_end(), "second one");
}

#[test]
fn a_new_width_keeps_the_place() {
    let text: String = (0..300).map(|i| format!("{i}: {}\n", "words that wrap ".repeat(i % 9))).collect();
    let mut h = Harness::with_size(with(&text), 400.0, 300.0, |s, _| text_editor(bind!(s.text)).label("editor").fill());
    let r = h.get("editor").rect;
    h.wheel(r.center(), -3000.0);
    h.settle();
    h.click(pt(14.0, 40.0));
    h.key(NamedKey::Home);
    let y = caret(&mut h).y;
    for w in [390.0, 300.0, 250.0, 420.0, 400.0] {
        h.resize(w, 300.0);
        h.settle();
    }
    assert!((caret(&mut h).y - y).abs() < 60.0, "{} was {y}", caret(&mut h).y);
}

#[test]
fn fingers_scroll_and_tap() {
    let mut h = editor(&lines(100));
    let r = h.get("editor").rect;
    h.swipe(r.center(), r.center() - pt(0.0, 60.0), 0.2);
    h.settle();
    assert!(h.focused().is_none(), "scrolling is not a tap");
    h.swipe(r.center(), r.center(), 0.05);
    h.type_text("|");
    let line = h.state.text.lines().position(|l| l.contains('|')).unwrap();
    assert!(line > 5, "typed into line {line}");
}

#[test]
fn a_right_click_opens_a_menu_about_the_selection() {
    let mut h = Harness::with_size(with("one two three"), 300.0, 400.0, |s: &S, _| {
        text_editor(bind!(s.text)).label("editor").padding(10.0)
    });
    let p = h.get("editor").rect.origin() + pt(24.0, 18.0);
    h.double_click(p);
    h.right_click(p);
    h.click_label("Cut");
    assert_eq!(h.state.text, " two three");
    assert_eq!(h.clipboard().as_deref(), Some("one"));
    assert_eq!(h.focused().map(|n| n.label), Some("editor".into()));
    // The keyboard can open it as well.
    h.key(NamedKey::ContextMenu);
    h.settle();
    h.screenshot("text-menu");
    h.click_label("Undo");
    assert_eq!(h.state.text, "one two three");
    h.key(NamedKey::ContextMenu);
    h.settle();
    h.click_label("Select all");
    h.key(NamedKey::ContextMenu);
    h.settle();
    h.click_label("Paste");
    assert_eq!(h.state.text, "one");
}

#[test]
fn the_menu_offers_only_what_is_possible() {
    let mut h = custom("fixed", |f| f.read_only(true));
    let p = h.get("field").rect.center();
    h.right_click(p);
    assert!(h.exists("Copy") && !h.exists("Paste") && !h.exists("Undo"));

    let mut h = custom("secret", |f| f);
    let p = h.get("field").rect.center();
    h.right_click(p);
    h.click_label("Copy");
    assert_eq!(h.clipboard(), None, "nothing is selected");
}

#[test]
fn an_app_can_bring_its_own_text_menu() {
    let mut h = custom("text", |f| {
        let shout = menu_item("Shout").shortcut("cmd+u").on_select(|s: &mut S, _| s.text = s.text.to_uppercase());
        f.context_menu(menu([shout])).on_focus_change(|s: &mut S, on, _| s.log.push(on.to_string()))
    });
    let p = h.get("field").rect.center();
    h.right_click(p);
    assert!(!h.exists("Paste"));
    h.click_label("Shout");
    assert_eq!(h.state.text, "TEXT");
    h.state.text = "again".into();
    h.shortcut("cmd+u");
    assert_eq!(h.state.text, "AGAIN");
    assert_eq!(h.state.log, ["true"], "an open menu does not take the focus away");
}

#[test]
fn a_page_follows_the_caret() {
    let mut h = Harness::with_size(with(""), 300.0, 200.0, |s: &S, _| {
        let body =
            column((text("top"), text_editor(bind!(s.text)).label("editor"), text_field(bind!(s.other)).label("b")));
        scroll(body.gap(80.0).padding(20.0)).el()
    });
    h.click_label("editor");
    for _ in 0..30 {
        h.key(NamedKey::Enter);
    }
    let c = caret(&mut h);
    assert!(c.y > 0.0 && c.bottom() < 200.0, "{c:?}");
    // The editor is taller than the window by now. Coming back leads to the caret.
    h.key(NamedKey::Tab);
    h.settle();
    h.key_with(NamedKey::Tab, Modifiers::SHIFT);
    let c = caret(&mut h);
    assert!(c.y > 0.0 && c.bottom() < 200.0, "{c:?}");
}

// ---- languages ----------------------------------------------------------------

#[test]
fn whole_characters() {
    let family = "👩‍👩‍👧";
    let mut h = field(&format!("a{family}e\u{301}🇩🇪"));
    focus(&mut h);
    h.key(NamedKey::End);
    shift(&mut h, NamedKey::ArrowLeft);
    assert_eq!(selected(&mut h), "🇩🇪");
    h.key(NamedKey::Delete);
    h.key(NamedKey::ArrowLeft);
    shift(&mut h, NamedKey::ArrowLeft);
    assert_eq!(selected(&mut h), family);
    h.key(NamedKey::Backspace);
    assert_eq!(h.state.text, "ae\u{301}");
}

#[test]
fn right_to_left() {
    let mut h = field("שלום");
    focus(&mut h);
    let r = h.get("field").rect;
    // Text starts at the right end of its line, and the left arrow moves ahead.
    h.key(NamedKey::Home);
    let start = caret(&mut h).x;
    h.key(NamedKey::ArrowLeft);
    assert!(caret(&mut h).x < start);
    h.type_text("X");
    assert_eq!(h.state.text, "שXלום");
    assert!(r.contains(caret(&mut h).center()));
    // Works in the middle of other text, too.
    let mut h = field("ab שלום cd");
    focus(&mut h);
    h.key(NamedKey::Home);
    let mut seen = vec![caret(&mut h).x];
    for _ in 0..10 {
        h.key(NamedKey::ArrowRight);
        seen.push(caret(&mut h).x);
    }
    assert!(seen.windows(2).all(|w| w[1] > w[0] - 0.5), "{seen:?}");
}

#[test]
fn composing_with_an_input_method() {
    let mut h = field("ab");
    focus(&mut h);
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::ArrowRight);
    let before = caret(&mut h);
    h.ime(ImeEvent::Preedit("に".into(), Some((0, 3))));
    h.ime(ImeEvent::Preedit("にほ".into(), Some((3, 6))));
    assert_eq!(h.state.text, "ab", "text is not changed before it is finished");
    let r = h.get("field").rect;
    let during = caret(&mut h);
    assert!(during != before && r.contains(during.center()));
    h.ime(ImeEvent::Preedit(String::new(), None));
    h.ime(ImeEvent::Commit("日本".into()));
    assert_eq!(h.state.text, "a日本b");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "ab");
    // Leaving while composing keeps what can be seen.
    h.ime(ImeEvent::Preedit("x".into(), None));
    h.click_label("other");
    assert_eq!(h.state.text, "axb");
    assert_eq!(h.state.other, "");
}

// ---- robustness -----------------------------------------------------------------

#[test]
fn idle_fields_draw_nothing_but_a_blink() {
    let mut h = field("abc");
    focus(&mut h);
    h.type_text("d");
    h.settle();
    assert!(!h.is_animating(), "a caret must not keep the app busy");
    let looks = |h: &mut Harness<S>| {
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for _ in 0..12 {
            h.run(0.2);
            let p = h.render().data;
            if !seen.contains(&p) {
                seen.push(p);
            }
        }
        seen.len()
    };
    assert_eq!(looks(&mut h), 2, "the caret blinks without being animated");
    // It stops when nobody can type.
    h.input(Input::WindowActive(false));
    h.settle();
    assert_eq!(looks(&mut h), 1);
}

#[test]
fn odd_sizes_and_values() {
    for (w, ht) in [(0.0, 0.0), (1.0, 1.0), (3.0, 900.0), (900.0, 3.0), (20000.0, 5000.0)] {
        for t in ["", "\n", "\r\n\r", "a\tb", &"x".repeat(5000), "\u{202e}abc\u{0}"] {
            let mut h = Harness::with_size(with(t), w, ht, |s, _| {
                column((
                    text_field(bind!(s.text)).icon(icons::MAIL).clear_button().error(Some("no")),
                    secure_field(bind!(s.text)),
                    text_editor(bind!(s.text)).min_lines(9).max_lines(2),
                    text_editor(bind!(s.text)).tab_inserts("").flex(1.0),
                ))
                .el()
            });
            for _ in 0..5 {
                h.key(NamedKey::Tab);
                h.key(NamedKey::ArrowRight);
                shift(&mut h, NamedKey::ArrowDown);
                h.key(NamedKey::Backspace);
                h.type_text("é");
            }
            h.drag(pt(w * 0.3, ht * 0.9), pt(-50.0, 9000.0));
            h.settle();
        }
    }
}

#[test]
fn random_editing_matches_the_app_and_undoes_completely() {
    let parts = ["a", " ", "\n", "é", "👩‍👩‍👧", "ש", "word. "];
    let keys = [NamedKey::ArrowLeft, NamedKey::ArrowUp, NamedKey::Home, NamedKey::End, NamedKey::ArrowDown];
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) as usize % n
    };
    let mut h = editor("start\nhere");
    h.click_label("editor");
    for _ in 0..600 {
        match next(9) {
            0..4 => h.type_text(parts[next(parts.len())]),
            4 => h.key(NamedKey::Backspace),
            5 => h.key_with(keys[next(5)], Modifiers::SHIFT),
            6 => h.key(keys[next(5)]),
            7 => h.shortcut("cmd+z"),
            _ => h.shortcut("cmd+shift+z"),
        }
        assert_eq!(h.get("editor").value.unwrap(), h.state.text);
    }
    for _ in 0..600 {
        h.shortcut("cmd+z");
    }
    assert_eq!(h.state.text, "start\nhere");
}

/// Prints how long a key press takes in a long text, from the event to the scene.
#[test]
fn typing_in_a_long_text_is_fast() {
    let mut h = editor(&lines(6000));
    h.click_label("editor");
    let mut worst = 0.0f64;
    let start = std::time::Instant::now();
    for i in 0..60 {
        let t = std::time::Instant::now();
        h.type_text(if i % 6 == 5 { " " } else { "x" });
        worst = worst.max(t.elapsed().as_secs_f64());
    }
    let mean = start.elapsed().as_secs_f64() / 60.0;
    println!("6000 lines: {:.2} ms per key, worst {:.2} ms", mean * 1e3, worst * 1e3);
    // Generous, because this runs unoptimised and next to other tests.
    assert!(mean < 0.05, "{mean}");
}

#[test]
fn styles_and_marks_in_a_long_text_are_cheap() {
    let mut h =
        Harness::with_size(with(&"# Heading\nSome words to find\n\n".repeat(2000)), 600.0, 400.0, |s: &S, cx| {
            let style = cx.theme.type_.title.clone();
            let heading = |(i, m): (usize, &str)| TextSpan { range: i..i + m.len(), style: style.clone(), color: None };
            let spans = s.text.match_indices("# Heading").map(heading).collect();
            let found = s.text.match_indices("find").map(|(i, m)| i..i + m.len());
            text_editor(bind!(s.text)).label("editor").spans(spans).highlights(found).el()
        });
    focus(&mut h);
    let start = std::time::Instant::now();
    for _ in 0..60 {
        h.type_text("x");
    }
    let mean = start.elapsed().as_secs_f64() / 60.0;
    println!("2000 headings: {:.2} ms per key", mean * 1e3);
    assert!(mean < 0.05, "{mean}");
}

#[test]
fn the_example_works() {
    let mut h = Harness::with_size(example::Notes::default(), 860.0, 560.0, example::view);
    h.click_label("Search notes");
    h.type_text("eggs");
    assert!(!h.exists("Reading list") && h.exists("Pancakes"));
    h.key(NamedKey::Escape);
    // Enter goes from match to match, without leaving the search.
    h.type_text("the");
    let found: Vec<_> = (0..4)
        .map(|_| {
            h.key(NamedKey::Enter);
            h.settle();
            h.state.notes[0].body[h.state.selected.clone()].to_owned() + &h.state.selected.start.to_string()
        })
        .collect();
    h.screenshot("notes-search");
    assert!(h.exists("Match 4 of 6"), "screen readers are told");
    assert_eq!(found, ["the5", "the48", "the103", "The130"]);
    h.key(NamedKey::Escape);
    h.click_label("Reading list");
    assert_eq!(h.state.open, 1);
    h.click_label("Title");
    h.key(NamedKey::End);
    h.type_text("!");
    h.key(NamedKey::Enter);
    assert_eq!(h.focused().unwrap().label, "Note");
    h.click_label("Share by email");
    h.type_text("Me@x");
    h.key(NamedKey::Enter);
    assert!(h.state.error.is_some());
    h.type_text(".org");
    h.key(NamedKey::Enter);
    assert_eq!(h.state.sent, ["me@x.org"]);
}

// ---- looks (writes pictures to out/) --------------------------------------------

fn gallery(s: &S, _: &ViewCx) -> El<S> {
    fn keep(v: &str) -> Binding<S, String> {
        Binding::new(v.to_owned(), |_, _, _| {})
    }
    column((
        text_field(bind!(s.text)).placeholder("Name").icon(icons::USER),
        text_field(keep("With a clear button")).clear_button(),
        text_field(keep("wrong@")).error(Some("This is not an address.")),
        secure_field(keep("sécret")).icon(icons::LOCK),
        search_field(bind!(s.other)),
        text_field(keep("Disabled")).disabled(true),
        row((
            text_field(keep("Small")).control_size(ControlSize::Small).flex(1.0),
            text_field(keep("Large")).control_size(ControlSize::Large).flex(1.0),
        )),
        text_editor(keep("A short text with a couple of lines.\nשלום עולם, mixed with English.\n\tindented 👩‍👩‍👧 text")),
    ))
    .gap(12.0)
    .items(Align::Stretch)
    .padding(24.0)
}

struct Mesh;
impl_view!(Mesh);
impl<T: 'static> Widget<T> for Mesh {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<T>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<T>) {
        let r = cx.bounds();
        let colors = [0xFF5E62, 0xFFB35C, 0x4FACFE, 0x43E97B, 0x8E54E9, 0xF7797D].map(Color::hex);
        cx.scene.mesh_gradient(r, 0.0, &colors, 0.0);
    }
}
fn on_colour(s: &S, _: &ViewCx) -> El<S> {
    let glass = column((
        text_field(bind!(s.text)).style(TextFieldStyle::Glass).icon(icons::MAIL).clear_button(),
        search_field(bind!(s.other)).style(TextFieldStyle::Glass),
        text_field(bind!(s.other)).placeholder("Filled").clear_button(),
        text_editor(bind!(s.text)).style(TextFieldStyle::Glass),
    ));
    layers((Mesh, glass.gap(14.0).items(Align::Stretch).padding(24.0)))
}

#[test]
fn pictures() {
    for dark in [false, true] {
        let name = |n: &str| format!("{n}_{}", if dark { "dark" } else { "light" });
        let look = |h: Harness<S>| {
            let h = h.scale(2.0);
            if dark { h.dark() } else { h }
        };
        let mut h = look(Harness::with_size(with("Selected text"), 360.0, 520.0, gallery));
        focus(&mut h);
        h.screenshot(&name("fields_selected"));
        h.type_text("typed");
        h.key(NamedKey::ArrowLeft);
        h.move_to(pt(200.0, 90.0));
        h.settle();
        h.screenshot(&name("fields"));

        let mut h = look(Harness::with_size(with("On glass"), 360.0, 280.0, on_colour));
        focus(&mut h);
        h.screenshot(&name("fields_glass"));

        let mut h = Harness::with_size(example::Notes::default(), 860.0, 560.0, example::view).scale(2.0);
        if dark {
            h = h.dark();
        }
        h.click_label("Share by email");
        h.type_text("me@home");
        h.key(NamedKey::Enter);
        h.settle();
        let r = h.get("Note").rect;
        h.drag(r.origin() + pt(120.0, 12.0), r.origin() + pt(120.0, 130.0));
        h.settle();
        h.screenshot(&name("notes"));
    }
}

#[test]
fn text_may_change_while_it_is_being_selected() {
    type Change = fn(&mut Harness<S>);
    let changes: [Change; 4] = [
        |h| {
            h.ime(ImeEvent::Preedit("かん".into(), None));
            h.ime(ImeEvent::Commit("漢".into()));
        },
        |h| h.type_text("x"),
        |h| h.shortcut("cmd+z"),
        |h| {
            h.state.text = "é".into();
            h.input(Input::WindowActive(true));
        },
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut h = field("");
        focus(&mut h);
        h.type_text("some words that are gone later");
        let r = h.get("field").rect;
        h.move_to(r.center());
        h.press();
        h.move_to(pt(r.right() - 4.0, r.center().y));
        change(&mut h);
        h.move_to(pt(r.x + 14.0, r.center().y));
        h.move_to(pt(r.right() - 4.0, r.center().y));
        h.release();
        h.settle();
        h.type_text("!");
        assert!(h.state.text.contains('!'), "change {i}: {:?}", h.state.text);
    }
}

/// A file without line breaks must neither freeze the window nor behave differently.
#[test]
fn a_line_of_a_megabyte_can_be_edited() {
    for word in ["The quick brown fox. ", "abcdefg", "長い文章"] {
        let mut h = editor("");
        focus(&mut h);
        h.set_clipboard(&word.repeat((1 << 20) / word.len()));
        h.shortcut("cmd+v");
        let long = h.state.text.len();
        assert!(long > 1_000_000 && !h.state.text.contains('\n'));
        let t = std::time::Instant::now();
        for _ in 0..10 {
            h.type_text("x");
            h.key(NamedKey::ArrowUp);
            h.key(NamedKey::ArrowDown);
            h.frame();
        }
        h.shortcut("cmd+a");
        h.frame();
        let taken = t.elapsed().as_secs_f64();
        println!("{word:?}: {:.1} ms per key and frame", taken / 40.0 * 1e3);
        assert!(taken < 3.0, "{taken}");
        assert_eq!(h.state.text.len(), long + 10);
        assert_eq!(selected(&mut h).len(), long + 10);
        // The whole line is still one paragraph.
        h.key(NamedKey::ArrowLeft);
        h.key(NamedKey::Enter);
        assert!(h.state.text.starts_with('\n') && h.state.text.matches('\n').count() == 1);
    }
}

#[test]
fn limits_count_characters_but_leave_none_in_parts() {
    let mut h = custom("", |f| f.max_length(6));
    focus(&mut h);
    let family = "👨\u{200d}👩\u{200d}👧";
    h.set_clipboard(&format!("ab{family}"));
    h.shortcut("cmd+v");
    assert_eq!(h.state.text, "ab", "the family has five parts");
    h.set_clipboard(family);
    h.shortcut("cmd+a");
    h.shortcut("cmd+v");
    assert_eq!(h.state.text, family);
}

#[test]
fn a_field_does_not_take_a_whole_book() {
    let mut h = field("");
    focus(&mut h);
    h.set_clipboard(&"all work and no play ".repeat(100_000));
    let t = std::time::Instant::now();
    h.shortcut("cmd+v");
    h.type_text("x");
    h.key(NamedKey::Backspace);
    h.frame();
    assert!(t.elapsed().as_secs_f64() < 3.0, "{:?}", t.elapsed());
    assert!((30_000..40_000).contains(&h.state.text.len()));
}

/// The commands that work on whole paragraphs, where they have keys.
#[test]
fn paragraphs_by_keyboard() {
    let mut h = editor("one\ntwo\nthree");
    focus(&mut h);
    let word_shift = Modifiers { shift: true, ..WORD };
    h.key_with(NamedKey::ArrowUp, WORD);
    h.key_with(NamedKey::ArrowDown, word_shift);
    h.key_with(NamedKey::ArrowDown, word_shift);
    assert_eq!(selected(&mut h), if cfg!(windows) { "one\ntwo\n" } else { "one\ntwo" });
}

fn compose(h: &mut Harness<S>, t: &str) {
    h.ime(ImeEvent::Preedit(t.into(), Some((0, t.len()))));
    h.frame();
}

#[test]
fn composing_over_a_selection_is_one_step_to_undo() {
    let mut h = field("one two");
    h.double_click(h.get("field").rect.origin() + pt(20.0, 12.0));
    assert_eq!(selected(&mut h), "one");
    compose(&mut h, "に");
    compose(&mut h, "日");
    h.ime(ImeEvent::Preedit(String::new(), None));
    h.ime(ImeEvent::Commit("日".into()));
    assert_eq!(h.state.text, "日 two");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "one two");
    assert_eq!(selected(&mut h), "one");
    h.shortcut("cmd+shift+z");
    assert_eq!(h.state.text, "日 two");
}

#[test]
fn a_click_keeps_what_was_composed_where_it_was() {
    let mut h = field("one two");
    focus(&mut h);
    h.key(NamedKey::End);
    compose(&mut h, "にほ");
    h.click(h.get("field").rect.origin() + pt(12.0, 12.0));
    assert_eq!(h.state.text, "one twoにほ");
    h.type_text("x");
    assert_eq!(h.state.text, "xone twoにほ");
}

#[test]
fn what_was_composed_survives_switching_windows() {
    let text = |h: &mut Harness<S>| std::mem::take(&mut h.state.text);
    // Some input methods leave it at that, others send what they had once more.
    for again in [false, true] {
        let mut h = field("");
        focus(&mut h);
        compose(&mut h, "にほ");
        h.input(Input::WindowActive(false));
        h.ime(ImeEvent::Preedit(String::new(), None));
        if again {
            h.ime(ImeEvent::Commit("にほ".into()));
        }
        h.frame();
        assert_eq!(h.state.text, "にほ");
        h.input(Input::WindowActive(true));
        h.ime(ImeEvent::Commit("にほ".into()));
        assert_eq!(text(&mut h), "にほにほ");
    }
    // It belongs to the field where it was composed, and only once.
    let mut h = field("");
    focus(&mut h);
    compose(&mut h, "に");
    h.click_label("other");
    h.input(Input::WindowActive(false));
    h.frame();
    assert_eq!((h.state.text.as_str(), h.state.other.as_str()), ("に", ""));
}

#[test]
fn candidates_appear_below_what_they_are_for() {
    let mut h = field("ab");
    focus(&mut h);
    h.key(NamedKey::End);
    h.settle();
    let caret = h.ime_area().unwrap();
    h.ime(ImeEvent::Preedit("にほんご".into(), Some((6, 12))));
    h.settle();
    let area = h.ime_area().unwrap();
    assert!(area.x > caret.x + 10.0 && area.w > 10.0, "{caret:?} {area:?}");
    // Without a part that is being converted, they belong to the caret.
    h.ime(ImeEvent::Preedit("にほんご".into(), Some((12, 12))));
    h.settle();
    assert!(h.ime_area().unwrap().x > area.x && h.ime_area().unwrap().w < 4.0);
}

#[test]
fn a_field_that_becomes_disabled_stops_composing() {
    let mut h = Harness::new(S::default(), |s: &S, _| {
        text_field(bind!(s.text)).label("field").error(s.error.as_deref()).disabled(s.error.is_some())
    });
    h.click_label("field");
    h.ime(ImeEvent::Preedit("に".into(), None));
    h.settle();
    assert!(h.ime_area().is_some());
    h.state.error = Some("Too late".into());
    h.input(Input::WindowActive(true));
    h.settle();
    assert!(h.ime_area().is_none());
    h.ime(ImeEvent::Commit("に".into()));
    h.state.error = None;
    h.input(Input::WindowActive(true));
    h.settle();
    assert_eq!((h.state.text.as_str(), h.get("field").value.as_deref()), ("", Some("")));
}

// ---- dragging the selection ---------------------------------------------------

/// Selects "two" and drags it to before the character at `to`, without letting go.
fn carry(to: usize) -> Harness<S> {
    carry_in(editor("one two three"), to)
}
fn carry_in(mut h: Harness<S>, to: usize) -> Harness<S> {
    focus(&mut h);
    let at = |h: &mut Harness<S>, i: usize| {
        h.shortcut("cmd+a");
        h.key(NamedKey::ArrowLeft);
        (0..i).for_each(|_| h.key(NamedKey::ArrowRight));
        h.settle();
        h.ime_area().unwrap().center()
    };
    let (word, to) = (at(&mut h, 5), at(&mut h, to));
    h.double_click(word);
    h.run(1.0);
    assert_eq!(selected(&mut h), "two");
    h.move_to(word);
    h.press();
    h.move_to(word.lerp(to, 0.5));
    h.move_to(to);
    h
}

fn text_and_selection(h: &mut Harness<S>) -> (String, String) {
    (h.state.text.clone(), selected(h))
}

#[test]
fn the_selection_is_dragged_to_another_place() {
    for (to, want) in [(0, "twoone  three"), (13, "one  threetwo"), (6, "one two three")] {
        let mut h = carry(to);
        assert_eq!(h.state.text, "one two three");
        h.screenshot("text-carried");
        h.release();
        assert_eq!(text_and_selection(&mut h), (want.to_owned(), "two".to_owned()));
        h.shortcut("cmd+z");
        assert_eq!(text_and_selection(&mut h), ("one two three".to_owned(), "two".to_owned()));
    }
}

#[test]
fn a_selection_is_copied_or_put_back() {
    let mut h = carry(13);
    h.input(Input::Modifiers(WORD));
    h.release();
    h.input(Input::Modifiers(Modifiers::NONE));
    assert_eq!(text_and_selection(&mut h), ("one two threetwo".to_owned(), "two".to_owned()));

    let mut h = carry(13);
    h.key(NamedKey::Escape);
    h.release();
    assert_eq!(text_and_selection(&mut h), ("one two three".to_owned(), "two".to_owned()));

    // Only as much as there is room for.
    let mut h = carry_in(custom_editor("one two three", |e| e.max_length(15)), 13);
    h.input(Input::Modifiers(WORD));
    h.release();
    h.input(Input::Modifiers(Modifiers::NONE));
    assert_eq!(text_and_selection(&mut h), ("one two threetw".to_owned(), "tw".to_owned()));

    // Outside of the text nothing happens, and without moving it is a click.
    let mut h = carry(13);
    h.move_to(pt(150.0, 190.0));
    h.release();
    assert_eq!(h.state.text, "one two three");
    h.press();
    h.release();
    let mut h = carry(6);
    h.release();
    h.run(1.0);
    h.press();
    h.release();
    assert_eq!(selected(&mut h), "");
}

struct Doc {
    text: String,
    selected: std::ops::Range<usize>,
    reports: usize,
}
fn doc(text: &str) -> Harness<Doc> {
    let doc = Doc { text: text.into(), selected: 0..0, reports: 0 };
    Harness::with_size(doc, 300.0, 200.0, |s, _| {
        let selected = bind!(s.selected).and_then(|s, _| s.reports += 1);
        let matches = s.text.match_indices("dog").map(|(i, m)| i..i + m.len());
        let editor = text_editor(bind!(s.text)).label("editor").highlights(matches).selection(selected);
        column((button("Find"), editor.flex(1.0))).items(Align::Stretch).padding(10.0)
    })
}

#[test]
fn the_app_knows_and_changes_what_is_selected() {
    let mut h = doc("The quick brown fox");
    assert_eq!((h.state.selected.clone(), h.state.reports), (0..0, 0), "nothing has happened yet");
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    h.key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    h.key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    assert_eq!((h.state.selected.clone(), h.state.reports), (0..2, 2));
    h.key(NamedKey::ArrowRight);
    h.type_text("é");
    assert_eq!((h.state.text.as_str(), h.state.selected.clone()), ("Thée quick brown fox", 4..4));
    // What the app selects is what typing replaces.
    h.update(|s| s.selected = 6..11);
    h.type_text("slow");
    assert_eq!((h.state.text.as_str(), h.state.selected.clone()), ("Thée slow brown fox", 10..10));
    // Text and selection can change together, as when a button makes something bold.
    h.update(|s| {
        s.text.insert_str(6, "**");
        s.selected = 8..12;
    });
    h.type_text("x");
    assert_eq!(h.state.text, "Thée **x brown fox");
    // Places inside of a character or beyond the end do no harm.
    h.update(|s| s.selected = 3..900);
    h.key(NamedKey::Backspace);
    assert_eq!((h.state.text.as_str(), h.state.selected.clone()), ("Th", 2..2));
}

#[test]
fn a_match_is_scrolled_into_view_while_the_focus_is_elsewhere() {
    let text: String = (0..600).map(|i| format!("Line {i} {}\n", if i == 400 { "dog" } else { "cat" })).collect();
    let mut h = doc(&text);
    h.key(NamedKey::Tab);
    let at = text.find("dog").unwrap();
    h.update(|s| s.selected = at..at + 3);
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Find");
    h.screenshot("editor-match");
    // The runs of text on screen are what a screen reader can point at.
    let line = |h: &Harness<Doc>, text: &str| {
        let runs = h.access_tree().nodes.into_iter().map(|n| n.1).filter(|n| n.role() == accesskit::Role::TextRun);
        let b = runs.into_iter().find(|n| n.value().is_some_and(|v| v.trim_end() == text)).and_then(|n| n.bounds());
        b.map(|b| (b.y0 + b.y1) / 2.0)
    };
    let seen = h.get("editor").rect;
    let y = line(&h, "Line 400 dog").expect("it is there") as f32;
    assert!(y > seen.y + 30.0 && y < seen.bottom() - 30.0, "{y} is not well inside of {seen:?}");
    // The user can go on from there.
    h.wheel(seen.center(), 2000.0);
    h.key(NamedKey::Tab);
    h.type_text("bird");
    assert!(h.state.text.contains("Line 400 bird\n"));
}

#[test]
fn a_field_can_start_with_a_part_selected() {
    let start = (String::new(), 0..0usize);
    let mut h = Harness::with_size(start, 300.0, 100.0, |s: &(String, std::ops::Range<usize>), _| {
        let rename = button("Rename").on_press(|s: &mut (String, _), cx| {
            *s = ("Report.pdf".into(), 0..6);
            cx.focus("name");
        });
        let name = text_field(bind!(s.0)).label("Name").selection(bind!(s.1)).key("name");
        column((rename, name)).el()
    });
    h.click_label("Rename");
    h.type_text("Letter");
    assert_eq!(h.state.0, "Letter.pdf");
    // Coming back with the Tab key selects everything, as in any field.
    h.key_with(NamedKey::Tab, Modifiers::SHIFT);
    h.key(NamedKey::Tab);
    h.type_text("x");
    assert_eq!(h.state.0, "x");
}

#[test]
fn styles_in_an_editor_follow_the_text() {
    let mut h = Harness::with_size(with("# Big\nsmall\n# Big too"), 300.0, 260.0, |s: &S, cx| {
        let (mut at, mut spans) = (0, Vec::new());
        for line in s.text.split_inclusive('\n') {
            if line.starts_with('#') {
                let style = cx.theme.type_.title.clone();
                spans.push(TextSpan {
                    range: at..at + line.trim_end().len(),
                    style,
                    color: Some(cx.theme.colors.blue),
                });
            }
            at += line.len();
        }
        text_editor(bind!(s.text)).label("editor").spans(spans).el()
    });
    let heights = |h: &Harness<S>| -> Vec<i32> {
        let runs = h.access_tree().nodes.into_iter().map(|n| n.1).filter(|n| n.role() == accesskit::Role::TextRun);
        let mut all: Vec<_> =
            runs.filter_map(|n| n.bounds()).map(|b| (b.y0 as i32, b.y1 as i32 - b.y0 as i32)).collect();
        all.sort();
        all.into_iter().map(|b| b.1).collect()
    };
    h.settle();
    h.screenshot("editor-spans");
    let now = heights(&h);
    assert!(now.len() == 3 && now[0] > now[1] + 5 && now[0] == now[2], "{now:?}");
    // Typing moves them along, and what is composed looks like what is around it.
    h.key(NamedKey::Tab);
    h.shortcut(if cfg!(target_os = "macos") { "cmd+up" } else { "ctrl+home" });
    h.type_text("x");
    h.settle();
    assert!(heights(&h)[0] < now[0] && heights(&h)[2] == now[2]);
    h.key(NamedKey::Backspace);
    h.input(Input::Ime(ImeEvent::Preedit("に".into(), None)));
    h.settle();
    h.input(Input::Ime(ImeEvent::Commit("".into())));
    h.settle();
    assert_eq!(heights(&h), now);
    // The last ones leave nothing behind, and the first ones after that count again.
    h.update(|s| s.text = s.text.replace('#', ""));
    h.settle();
    assert_eq!(heights(&h), [now[1]; 3]);
    h.update(|s| s.text.insert(0, '#'));
    h.settle();
    assert_eq!(heights(&h), [now[0], now[1], now[1]]);
}
