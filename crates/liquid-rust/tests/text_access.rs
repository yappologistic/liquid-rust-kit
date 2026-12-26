//! Text as screen readers see it. The tree is read by the same code that all of
//! AccessKit's platform adapters use, so what works here is what they can work with.

use accesskit::{Action, ActionData, Role, TreeUpdate};
use accesskit_consumer::{NodeRef, Tree};
use liquid_rust::*;

#[derive(Default)]
struct S {
    text: String,
    presses: usize,
}
fn with(text: &str) -> S {
    S { text: text.into(), ..Default::default() }
}
fn field(text: &str) -> Harness<S> {
    Harness::with_size(with(text), 300.0, 120.0, |s, _| {
        column((text_field(bind!(s.text)).label("text"), button("Other"))).padding(10.0)
    })
}
fn editor(text: &str) -> Harness<S> {
    Harness::with_size(with(text), 300.0, 200.0, |s, _| text_editor(bind!(s.text)).label("text").fill().padding(10.0))
}
fn focus(h: &mut Harness<S>) {
    h.key(NamedKey::Tab);
    h.settle();
}
const END: (NamedKey, Modifiers) = if cfg!(target_os = "macos") {
    (NamedKey::ArrowDown, Modifiers::COMMAND)
} else {
    (NamedKey::End, Modifiers::COMMAND)
};

/// Gives `f` the element labelled "text" as an adapter finds it.
fn read<R>(h: &Harness<S>, f: impl FnOnce(NodeRef) -> R) -> R {
    let tree = Tree::new(h.access_tree(), true);
    let node = tree.state().node_by_tree_local_id(h.get("text").id, accesskit::TreeId::ROOT).unwrap();
    f(node)
}
fn whole(h: &Harness<S>) -> String {
    read(h, |n| n.document_range().text())
}
fn selection(h: &Harness<S>) -> String {
    read(h, |n| n.text_selection().unwrap().text())
}
/// Characters before the caret.
fn caret(h: &Harness<S>) -> usize {
    read(h, |n| n.text_selection_focus().unwrap().to_global_usv_index())
}
/// Selects like a screen reader, by characters.
fn select(h: &mut Harness<S>, anchor: usize, focus: usize) {
    let s = read(h, |n| {
        let at = |i| n.text_position_from_global_usv_index(i).unwrap().to_raw();
        accesskit::TextSelection { anchor: at(anchor), focus: at(focus) }
    });
    h.access("text", Action::SetTextSelection, Some(ActionData::SetTextSelection(s)));
}

#[test]
fn the_caret_and_the_selection_can_be_followed() {
    let mut h = field("one two");
    focus(&mut h);
    assert_eq!(whole(&h), "one two");
    assert_eq!(selection(&h), "one two");
    h.key(NamedKey::Home);
    assert_eq!((caret(&h), selection(&h).as_str()), (0, ""));
    h.key(NamedKey::ArrowRight);
    assert_eq!(caret(&h), 1);
    h.key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    h.key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    assert_eq!((caret(&h), selection(&h).as_str()), (3, "ne"));
    // The end that moves is told apart from the one that stays.
    let anchor = |h: &Harness<S>| read(h, |n| n.text_selection_anchor().unwrap().to_global_usv_index());
    assert_eq!(anchor(&h), 1);
    h.type_text("é👩‍👩‍👧");
    assert_eq!(whole(&h), "oé👩‍👩‍👧 two");
    let stops = read(&h, |n| n.document_start().forward_to_character_start().forward_to_character_start().to_raw());
    assert_eq!(stops.character_index, 2, "é is one character");
    h.key(NamedKey::ArrowLeft);
    assert_eq!(caret(&h), 2, "the family is one, too");
}

#[test]
fn lines_words_and_paragraphs() {
    let text = "some words that wrap onto the next line of this editor\n\nlast. one\n";
    let mut h = editor(text);
    focus(&mut h);
    assert_eq!(whole(&h), text);
    read(&h, |n| {
        let mut words = Vec::new();
        let mut at = n.document_start();
        while !at.is_document_end() && words.len() < 100 {
            let next = at.forward_to_word_start();
            let mut r = at.to_degenerate_range();
            r.set_end(next);
            words.push(r.text());
            at = next;
        }
        assert_eq!(&words[..4], ["some ", "words ", "that ", "wrap "]);
        assert_eq!(words.last().unwrap(), "one\n");
        assert_eq!(words.concat(), text);

        let mut lines = Vec::new();
        for i in 0.. {
            let Some(l) = n.line_range_from_index(i) else { break };
            lines.push(l.text());
        }
        assert_eq!(lines.concat(), text);
        assert!(lines.len() >= 5 && lines.contains(&"\n".to_owned()) && lines.contains(&"last. one\n".to_owned()));
        let second = n.document_start().forward_to_paragraph_start();
        assert!(second.is_paragraph_separator(), "an empty line");
    });
    // The end of a wrapped line is not the start of the next one.
    h.key_with(if cfg!(target_os = "macos") { NamedKey::ArrowUp } else { NamedKey::Home }, Modifiers::COMMAND);
    h.key(NamedKey::End);
    let (offset, line) = read(&h, |n| {
        let f = n.text_selection_focus().unwrap();
        (f.to_global_usv_index(), f.is_line_end())
    });
    assert!(offset > 10 && line);
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Home);
    let start = read(&h, |n| n.text_selection_focus().unwrap().is_line_start());
    assert!(start);
}

#[test]
fn places_on_screen_match_what_is_drawn() {
    for (text, scale) in [("Mixed שלום text", 1.0), ("wide and narrow ill", 2.0), ("שלום", 1.5)] {
        let mut h = field(text).scale(scale);
        focus(&mut h);
        h.key(NamedKey::Home);
        let n = text.chars().count();
        let r = h.get("text").rect;
        for i in 0..n {
            select(&mut h, i, i);
            assert_eq!(caret(&h), i, "{text:?}");
            let c = h.ime_area().unwrap();
            let b = read(&h, |n| n.text_selection().unwrap().bounding_boxes()[0]);
            // Between directions a caret has two places, so only look where there is one.
            if !text.contains("text") {
                assert!((b.x0 as f32 / scale - c.center().x).abs() < 2.5, "{text:?} {i}: {b:?} {c:?}");
            }
            assert!(r.contains(pt(b.x0 as f32 / scale, b.y0 as f32 / scale)));
            // And from the place back to the character.
            let back = read(&h, |n| {
                let mut one = n.text_selection().unwrap();
                one.set_end(one.start().forward_to_character_end());
                let b = one.bounding_boxes()[0];
                let own = n.bounding_box().unwrap();
                let at = accesskit::Point::new((b.x0 + b.x1) / 2.0 - own.x0 * 0.0, (b.y0 + b.y1) / 2.0);
                let p = n.text_position_at_point(at).to_global_usv_index();
                (p, i)
            });
            assert!(back.0 == back.1 || back.0 == back.1 + 1, "{text:?} {back:?}");
        }
    }
}

#[test]
fn screen_readers_can_select_and_replace() {
    let mut h = editor("one two\nthree");
    focus(&mut h);
    let n = h.get("text").node;
    for a in [Action::SetTextSelection, Action::ReplaceSelectedText, Action::SetValue] {
        assert!(n.supports_action(a), "{a:?}");
    }
    select(&mut h, 4, 11);
    assert_eq!(selection(&h), "two\nthr");
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("two\nthr"));
    // Backwards as well.
    select(&mut h, 7, 4);
    assert_eq!((caret(&h), selection(&h).as_str()), (4, "two"));
    h.access("text", Action::ReplaceSelectedText, Some(ActionData::Value("2".into())));
    assert_eq!(h.state.text, "one 2\nthree");
    assert_eq!(caret(&h), 5);
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "one two\nthree");
    h.access("text", Action::SetValue, Some(ActionData::Value("new".into())));
    assert_eq!(h.state.text, "new");
}

#[test]
fn read_only_text_can_be_read_but_not_replaced() {
    let mut h = Harness::with_size(with("one two"), 300.0, 200.0, |s, _| {
        text_editor(bind!(s.text)).label("text").read_only(true).el()
    });
    focus(&mut h);
    let n = h.get("text").node;
    assert!(n.supports_action(Action::SetTextSelection) && !n.supports_action(Action::ReplaceSelectedText));
    select(&mut h, 0, 3);
    assert_eq!(selection(&h), "one");
    h.access("text", Action::ReplaceSelectedText, Some(ActionData::Value("x".into())));
    assert_eq!(h.state.text, "one two");
}

#[test]
fn passwords_only_show_their_length() {
    let mut h = Harness::with_size(with("Qj MW"), 300.0, 120.0, |s, _| secure_field(bind!(s.text)).label("text").el());
    let check = |h: &Harness<S>| {
        let seen = format!("{:?}", h.access_tree());
        assert!(!seen.contains("Qj") && !seen.contains("MW"));
        assert_eq!(read(h, |n| n.document_range().text()), "•••••");
        assert_eq!(h.get("text").value.as_deref(), Some("•••••"));
        let tree = h.access_tree();
        for (_, n) in tree.nodes.iter().filter(|n| n.1.role() == Role::TextRun) {
            assert!(n.word_starts().is_empty(), "where words start is a hint as well");
            let w = n.character_widths().unwrap();
            assert!(w.iter().all(|v| (v - w[0]).abs() < 0.01), "and so are widths");
        }
    };
    check(&h);
    focus(&mut h);
    h.key(NamedKey::End);
    assert_eq!(caret(&h), 5);
    h.click_label("Show");
    check(&h);
    h.key(NamedKey::ArrowLeft);
    assert_eq!(caret(&h), 4);
    select(&mut h, 1, 3);
    h.type_text("-");
    assert_eq!(h.state.text, "Q-MW");
}

#[test]
fn text_that_is_being_composed_is_announced() {
    let mut h = field("ab");
    focus(&mut h);
    h.key(NamedKey::End);
    h.key(NamedKey::ArrowLeft);
    h.ime(ImeEvent::Preedit("にほ".into(), Some((3, 6))));
    assert_eq!(whole(&h), "aにほb");
    assert_eq!(caret(&h), 3);
    h.ime(ImeEvent::Preedit(String::new(), None));
    assert_eq!((whole(&h).as_str(), caret(&h)), ("ab", 1));
}

/// Every update has to be valid, and nodes should keep their identity.
#[test]
fn updates_are_consistent_while_editing() {
    struct Quiet;
    impl accesskit_consumer::TreeChangeHandler for Quiet {
        fn node_added(&mut self, _: &NodeRef) {}
        fn node_updated(&mut self, _: &NodeRef, _: &NodeRef) {}
        fn focus_moved(&mut self, _: Option<&NodeRef>, _: Option<&NodeRef>) {}
        fn node_removed(&mut self, _: &NodeRef) {}
    }
    let runs = |t: &TreeUpdate| t.nodes.iter().filter(|n| n.1.role() == Role::TextRun).map(|n| n.0).collect::<Vec<_>>();
    let mut h = editor("one\ntwo\nthree");
    focus(&mut h);
    let first = h.access_tree();
    let before = runs(&first);
    assert_eq!(before.len(), 3);
    let mut tree = Tree::new(first, true);
    let line = "x".repeat(300) + &"\u{301}".repeat(300);
    for (i, step) in ["a", "\n", "", "ש b", "\t", line.as_str(), "", "\r\n"].into_iter().enumerate() {
        h.key_with(NamedKey::Home, Modifiers::NONE);
        if step.is_empty() {
            h.key(NamedKey::Backspace);
        } else {
            h.set_clipboard(step);
            h.shortcut("cmd+v");
        }
        let update = h.access_tree();
        for (_, n) in update.nodes.iter().filter(|n| n.1.role() == Role::TextRun) {
            let sum: usize = n.character_lengths().iter().map(|l| *l as usize).sum();
            assert_eq!(sum, n.value().unwrap().len(), "step {i}");
            assert_eq!(n.character_positions().unwrap().len(), n.character_lengths().len());
            assert_eq!(n.character_widths().unwrap().len(), n.character_lengths().len());
        }
        if i == 1 {
            let now = runs(&update);
            assert_eq!(now.iter().filter(|id| before.contains(id)).count(), 3, "a new line leaves the others alone");
        }
        tree.update_and_process_changes(update, &mut Quiet);
        assert_eq!(whole(&h), h.state.text, "step {i}");
        selection(&h);
    }
}

#[test]
fn a_long_text_is_told_in_part() {
    let text: String = (0..100_000).map(|i| format!("Line {i} of a long text\n")).collect();
    let mut h = editor(&text);
    focus(&mut h);
    let runs = |h: &Harness<S>| h.access_tree().nodes.iter().filter(|n| n.1.role() == Role::TextRun).count();
    assert!(whole(&h).starts_with("Line 0 of"));
    h.key_with(END.0, END.1);
    h.settle();
    assert!(whole(&h).ends_with("Line 99999 of a long text\n"));
    assert!((100..800).contains(&runs(&h)), "{}", runs(&h));
    assert_eq!(h.get("text").value.as_deref(), Some(whole(&h).as_str()), "value and characters go together");
    // Moving within the neighbourhood does not change what is told.
    let before = whole(&h);
    for _ in 0..30 {
        h.key(NamedKey::ArrowUp);
    }
    assert_eq!(whole(&h), before);
    let line = read(&h, |n| {
        let f = n.text_selection_focus().unwrap();
        let r = n.line_range_from_index(f.to_line_index()).unwrap();
        r.text()
    });
    assert_eq!(line, "Line 99970 of a long text\n");
    // Everything is selected, as far as this part goes.
    h.shortcut("cmd+a");
    assert_eq!(selection(&h), whole(&h));

    // The first call lays out what was never on screen. The others are what every frame
    // costs while a screen reader is running.
    let t = std::time::Instant::now();
    for _ in 0..20 {
        std::hint::black_box(h.access_tree());
    }
    let mean = t.elapsed().as_secs_f64() / 20.0;
    println!("100,000 lines: {:.2} ms per tree", mean * 1e3);
    assert!(mean < 0.05, "{mean}");
}

#[test]
fn a_very_long_paragraph_is_told_in_part() {
    let mut h = editor(&"words that wrap ".repeat(20_000));
    focus(&mut h);
    h.key_with(END.0, END.1);
    h.settle();
    let count = h.access_tree().nodes.iter().filter(|n| n.1.role() == Role::TextRun).count();
    assert!((100..800).contains(&count), "{count}");
    assert!(read(&h, |n| n.text_selection_focus().unwrap().is_document_end()));
    h.key(NamedKey::ArrowLeft);
    assert!(!read(&h, |n| n.text_selection_focus().unwrap().is_document_end()));
}

#[test]
fn a_screen_reader_scrolls_to_the_line_it_reads() {
    let text: String = (0..100).map(|i| format!("Line {i}\n")).collect();
    let mut h = editor(&text);
    focus(&mut h);
    h.key_with(if cfg!(target_os = "macos") { NamedKey::ArrowUp } else { NamedKey::Home }, Modifiers::COMMAND);
    h.settle();
    let line = |h: &Harness<S>| {
        let t = h.access_tree();
        let (id, n) = t.nodes.into_iter().find(|n| n.1.value() == Some("Line 60\n")).unwrap();
        (id, n.bounds().unwrap().y0 as f32)
    };
    let r = h.get("text").rect;
    let (target_node, y) = line(&h);
    assert!(y > r.bottom());
    let target_tree = accesskit::TreeId::ROOT;
    h.input(Input::Access(accesskit::ActionRequest {
        action: Action::ScrollIntoView,
        target_tree,
        target_node,
        data: None,
    }));
    h.settle();
    let y = line(&h).1;
    assert!(y > r.y && y < r.bottom(), "{y}");
}

// ---- tooltips ------------------------------------------------------------------

#[test]
fn tooltips_describe_what_they_belong_to() {
    let mut h = Harness::with_size(S::default(), 300.0, 200.0, |_, _| {
        column((
            button("Export").on_press(|s: &mut S, _| s.presses += 1).tooltip("Saves a copy"),
            icon_button(icons::INFO, "Help").tooltip("Help"),
            button("Wide").tooltip("Around a wrapper").padding(4.0).disabled(true),
            text_field(String::new()).label("Mail").error(Some("Not an address.")).tooltip("Where to write to"),
            icon(icons::HEART).tooltip("Favourite"),
            text("plain"),
        ))
        .el()
    });
    let about = |h: &Harness<S>, l: &str| h.get(l).node.description().map(str::to_owned);
    assert_eq!(about(&h, "Export").as_deref(), Some("Saves a copy"));
    assert_eq!(h.get("Export").node.tooltip(), Some("Saves a copy"));
    assert_eq!(about(&h, "Help"), None, "it would say the same twice");
    assert_eq!(about(&h, "Wide").as_deref(), Some("Around a wrapper"));
    assert_eq!(about(&h, "Mail").as_deref(), Some("Not an address. Where to write to"));
    assert_eq!(about(&h, "plain"), None);
    assert!(h.exists("Favourite"), "nothing else says what the icon means");
    h.click_label("Export");
    assert_eq!(h.state.presses, 1);
}
