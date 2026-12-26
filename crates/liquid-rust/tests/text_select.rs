//! Selecting text: with fingers, for the middle mouse button, and in text that is only
//! there to be read.

use accesskit::{Action, Role};
use liquid_rust::*;

#[derive(Default)]
struct S {
    text: String,
    other: String,
    picked: Option<usize>,
    taps: usize,
}
fn with(text: &str) -> S {
    S { text: text.into(), ..Default::default() }
}
fn field(text: &str) -> Harness<S> {
    Harness::with_size(with(text), 400.0, 400.0, |s, _| {
        column((
            text_field(bind!(s.text)).label("text"),
            text_field(bind!(s.other)).label("other"),
            secure_field(bind!(s.other)).label("secret"),
        ))
        .gap(40.0)
        .padding(80.0)
    })
}
fn show(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    Harness::with_size(S::default(), 400.0, 400.0, view)
}
const LINUX: bool = cfg!(not(any(windows, target_os = "macos")));

/// The caret or the rectangles of the selection of the element with this label or text,
/// from what assistive technology is told.
fn marks(h: &Harness<S>, label: &str) -> (String, Vec<Rect>) {
    let tree = accesskit_consumer::Tree::new(h.access_tree(), true);
    let id = h.get(label).id;
    let n = tree.state().node_by_tree_local_id(id, accesskit::TreeId::ROOT).unwrap();
    let Some(sel) = n.text_selection() else { return (String::new(), vec![]) };
    let r = |b: &accesskit::Rect| rect(b.x0 as f32, b.y0 as f32, b.width() as f32, b.height() as f32);
    (sel.text(), sel.bounding_boxes().iter().map(r).collect())
}
fn selected(h: &Harness<S>, label: &str) -> String {
    marks(h, label).0
}
/// Where the handles are: above the start and below the end.
fn handles(h: &Harness<S>, label: &str) -> (Point, Point) {
    let r = marks(h, label).1;
    let (a, b) = (r[0], r[r.len() - 1]);
    (pt(a.x, a.y - 5.0), pt(b.right(), b.bottom() + 5.0))
}
fn touch(h: &mut Harness<S>, phase: TouchPhase, pos: Point) {
    h.input(Input::Touch { id: 1, phase, pos });
    h.frame();
}
fn tap(h: &mut Harness<S>, p: Point) {
    h.run(1.0);
    h.swipe(p, p, 0.05);
    h.run(0.1);
}
/// Long press, with the menu that comes with it closed again: while it is open, there is
/// nothing else for assistive technology.
fn select_word(h: &mut Harness<S>, p: Point) {
    long_press(h, p);
    assert!(h.exists("Copy"), "the menu opens as well");
    h.key(NamedKey::Escape);
    h.settle();
}
fn long_press(h: &mut Harness<S>, p: Point) {
    h.run(1.0);
    touch(h, TouchPhase::Down, p);
    h.run(0.7);
    touch(h, TouchPhase::Up, p);
    h.run(0.3);
}
fn pull(h: &mut Harness<S>, from: Point, to: Point) {
    touch(h, TouchPhase::Down, from);
    for i in 1..=10 {
        touch(h, TouchPhase::Move, from.lerp(to, i as f32 / 10.0));
    }
}
fn at(h: &Harness<S>, label: &str, x: f32, y: f32) -> Point {
    h.get(label).rect.origin() + pt(x, y)
}

// ---- fingers -------------------------------------------------------------------

#[test]
fn a_long_press_selects_a_word_and_handles_adjust_it() {
    let mut h = field("one two three four");
    let p = at(&h, "text", 52.0, 16.0);
    select_word(&mut h, p);
    assert_eq!(selected(&h, "text"), "two");
    let (start, end) = handles(&h, "text");
    h.click(pt(5.0, 395.0));
    long_press(&mut h, p);
    h.settle();
    h.screenshot("text-handles-menu");
    // The menu does not have to be closed first.
    pull(&mut h, end, end + pt(42.0, 0.0));
    assert!(!h.exists("Copy"), "it would be in the way");
    assert!(selected(&h, "text").starts_with("two three"), "{:?}", selected(&h, "text"));
    h.run(0.5);
    h.screenshot("text-handles");
    touch(&mut h, TouchPhase::Up, end + pt(42.0, 0.0));
    h.run(0.3);
    assert!(h.exists("Copy"), "and comes back");
    pull(&mut h, start, start - pt(60.0, 0.0));
    touch(&mut h, TouchPhase::Up, start - pt(60.0, 0.0));
    h.run(0.3);
    h.click_label("Copy");
    assert!(selected(&h, "text").starts_with("one two three"));
    assert!(h.clipboard().unwrap().starts_with("one two three"));
}

#[test]
fn handles_can_cross_but_not_meet() {
    let mut h = field("one two three four");
    let p = at(&h, "text", 52.0, 16.0);
    select_word(&mut h, p);
    let (start, _) = handles(&h, "text");
    let x = |d| start + pt(d, 0.0);
    touch(&mut h, TouchPhase::Down, start);
    let mut seen = Vec::new();
    for i in 0..80 {
        touch(&mut h, TouchPhase::Move, x(i as f32));
        let s = selected(&h, "text");
        assert!(!s.is_empty(), "never empty, or the handles would be gone");
        if seen.last() != Some(&s) {
            seen.push(s);
        }
    }
    assert_eq!(&seen[..3], ["two", "wo", "o"]);
    assert!(seen.last().unwrap().starts_with(" three"), "{seen:?}");
    // The same finger can go back again.
    touch(&mut h, TouchPhase::Move, start);
    assert_eq!(selected(&h, "text"), "two");
    touch(&mut h, TouchPhase::Up, start);
}

#[test]
fn a_tap_gives_the_caret_a_handle_for_a_while() {
    let mut h = field("one two three four");
    let p = at(&h, "text", 40.0, 16.0);
    tap(&mut h, p);
    assert_eq!(h.focused().unwrap().label, "text");
    let before = h.ime_area().unwrap();
    let knob = pt(before.center().x, before.bottom() + 8.0);
    h.screenshot("text-handle-caret");
    pull(&mut h, knob, knob + pt(50.0, 0.0));
    let after = h.ime_area().unwrap();
    assert!((after.x - before.x - 50.0).abs() < 8.0, "{before:?} {after:?}");
    assert_eq!(selected(&h, "text"), "");
    touch(&mut h, TouchPhase::Up, knob + pt(50.0, 0.0));
    h.run(0.3);
    assert!(!h.exists("Paste"), "moving the caret is all");
    let knob = knob + pt(after.x - before.x, 0.0);
    tap(&mut h, knob);
    h.run(0.3);
    assert!(h.exists("Paste"), "a tap on the handle asks for the menu");
    h.key(NamedKey::Escape);
    h.run(6.0);
    // By now a press there is outside of the field.
    pull(&mut h, knob, knob + pt(30.0, 0.0));
    touch(&mut h, TouchPhase::Up, knob + pt(30.0, 0.0));
    assert!(h.focused().is_none());
}

#[test]
fn handles_are_for_fingers_only() {
    let mut h = field("one two three four");
    let p = at(&h, "text", 52.0, 16.0);
    h.double_click(p);
    assert_eq!(selected(&h, "text"), "two");
    let (_, end) = handles(&h, "text");
    pull(&mut h, end, end + pt(42.0, 0.0));
    touch(&mut h, TouchPhase::Up, end + pt(42.0, 0.0));
    assert_eq!(selected(&h, "text"), "two", "there was nothing to hold on to");
    long_press(&mut h, p);
    h.key(NamedKey::Escape);
    h.settle();
    // The mouse goes through a handle, and a click with it puts them away.
    let (start, _) = handles(&h, "text");
    h.click(start + pt(0.0, 12.0));
    assert_eq!(selected(&h, "text"), "");
    long_press(&mut h, p);
    h.key(NamedKey::Escape);
    h.type_text("2");
    assert_eq!(h.state.text, "one 2 three four");
    assert!(h.settle() < 6.0, "nothing goes on in the background");
}

#[test]
fn handles_scroll_a_long_text() {
    let text: String = (0..100).map(|i| format!("Line {i} of the text\n")).collect();
    let mut h = Harness::with_size(with(&text), 300.0, 240.0, |s, _| {
        text_editor(bind!(s.text)).label("text").height(140.0).padding(50.0)
    });
    let p = at(&h, "text", 30.0, 16.0);
    select_word(&mut h, p);
    assert_eq!(selected(&h, "text"), "Line");
    let (_, end) = handles(&h, "text");
    pull(&mut h, end, end + pt(20.0, 170.0));
    h.run(1.0);
    let n = selected(&h, "text").lines().count();
    assert!(n > 12, "{n} lines");
    touch(&mut h, TouchPhase::Up, end + pt(20.0, 170.0));
    h.run(0.3);
    h.screenshot("text-handles-editor");
    h.key(NamedKey::Escape);
    assert!(h.settle() < 3.0);
    assert!(selected(&h, "text").lines().count() < n + 10, "the scrolling stops");
}

#[test]
fn a_finger_on_a_handle_does_not_scroll_the_page() {
    let mut h = Harness::with_size(with("one two three"), 300.0, 200.0, |s, _| {
        scroll(column((text("Top").height(60.0), text_field(bind!(s.text)).label("text"), text("End").height(900.0))))
            .el()
    });
    let p = at(&h, "text", 52.0, 16.0);
    select_word(&mut h, p);
    let y = h.get("text").rect.y;
    let (_, end) = handles(&h, "text");
    pull(&mut h, end, end - pt(0.0, 50.0));
    touch(&mut h, TouchPhase::Up, end - pt(0.0, 50.0));
    h.settle();
    h.key(NamedKey::Escape);
    assert_eq!(h.get("text").rect.y, y);
    // With the field scrolled away, its handles are out of reach, too.
    h.wheel(pt(150.0, 100.0), -300.0);
    h.settle();
    let before = selected(&h, "text");
    pull(&mut h, pt(40.0, 5.0), pt(90.0, 5.0));
    touch(&mut h, TouchPhase::Up, pt(90.0, 5.0));
    assert_eq!(selected(&h, "text"), before);
}

// ---- the primary selection -----------------------------------------------------

#[test]
fn the_middle_button_pastes_what_was_selected() {
    let mut h = field("one two");
    h.set_clipboard("copied");
    let p = at(&h, "text", 52.0, 16.0);
    h.double_click(p);
    assert_eq!(h.primary_selection().as_deref(), LINUX.then_some("two"));
    let other = h.get("other").rect.center();
    h.middle_click(other);
    assert_eq!(h.state.other, if LINUX { "two" } else { "" });
    assert_eq!(h.clipboard().as_deref(), Some("copied"), "the two do not mix");
    if !LINUX {
        return;
    }
    assert_eq!(h.focused().unwrap().label, "other");
    // At the pointer, not at the caret, and nothing selected is lost.
    h.set_primary_selection("<>");
    h.click_label("text");
    h.shortcut("cmd+a");
    assert_eq!(h.primary_selection().as_deref(), Some("one two"));
    h.set_primary_selection("<>");
    let p = at(&h, "text", 12.0, 16.0);
    h.middle_click(p);
    assert_eq!(h.state.text, "<>one two");
    h.shortcut("cmd+z");
    assert_eq!(h.state.text, "one two");
}

#[test]
fn what_becomes_the_primary_selection() {
    if !LINUX {
        return;
    }
    let mut h = field("one two three");
    h.state.other = "hidden".into();
    h.input(Input::WindowActive(true));
    h.click_label("secret");
    h.shortcut("cmd+a");
    let p = h.get("secret").rect.center();
    h.double_click(p);
    assert_eq!(h.primary_selection(), None, "secrets stay here");
    h.click_label("text");
    assert_eq!(h.primary_selection(), None, "a click selects nothing");
    h.key(NamedKey::Home);
    h.key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    h.key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    assert_eq!(h.primary_selection().as_deref(), Some("on"));
    h.click_label("text");
    assert_eq!(h.primary_selection().as_deref(), Some("on"), "deselecting does not take it back");
    let p = at(&h, "text", 52.0, 16.0);
    long_press(&mut h, p);
    assert_eq!(h.primary_selection().as_deref(), Some("two"));
}

#[test]
fn the_middle_button_leaves_read_only_text_alone() {
    let mut h = Harness::with_size(with("one two"), 300.0, 100.0, |s, _| {
        text_field(bind!(s.text)).label("text").read_only(true).el()
    });
    h.set_primary_selection("x");
    let p = h.get("text").rect.center();
    h.middle_click(p);
    assert_eq!(h.state.text, "one two");
}

// ---- text that is only there to be read ------------------------------------------

const WORDS: &str = "one two three\nfour five six";

fn words() -> Harness<S> {
    show(|_, _| column((text(WORDS).selectable(), text("second text").selectable(), button("Button"))).padding(40.0))
}

#[test]
fn shown_text_can_be_selected_and_copied() {
    let mut h = words();
    let r = h.get(WORDS).rect;
    let line = r.h / 4.0;
    h.double_click(r.origin() + pt(38.0, line));
    assert_eq!(selected(&h, WORDS), "two");
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("two"));
    assert_eq!(h.primary_selection().as_deref(), LINUX.then_some("two"));
    h.key_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    assert_eq!(selected(&h, WORDS), "two ");
    h.shortcut("cmd+a");
    assert_eq!(selected(&h, WORDS), WORDS);
    // A third click takes the line.
    h.run(1.0);
    let p = r.origin() + pt(38.0, line * 3.0);
    h.move_to(p);
    for _ in 0..3 {
        h.press();
        h.release();
    }
    h.frame();
    assert_eq!(selected(&h, WORDS), "four five six");
    // From the beginning to where Shift is held.
    h.run(1.0);
    h.click(r.origin() + pt(0.0, line));
    assert_eq!(selected(&h, WORDS), "");
    h.input(Input::Modifiers(Modifiers::SHIFT));
    h.click(pt(r.right() + 3.0, r.y + line));
    h.input(Input::Modifiers(Modifiers::NONE));
    h.click(r.origin() + pt(0.0, line));
    h.drag(r.origin() + pt(1.0, line), pt(r.right() - 1.0, r.bottom() - 2.0));
    assert_eq!(selected(&h, WORDS), WORDS);
    h.screenshot("text-selectable");
    h.type_text("x");
    h.key(NamedKey::Backspace);
    h.shortcut("cmd+x");
    h.shortcut("cmd+v");
    assert!(h.exists(WORDS), "nothing can change it");
}

#[test]
fn shift_click_extends_a_selection() {
    let mut h = words();
    let r = h.get(WORDS).rect;
    h.click(r.origin() + pt(1.0, 5.0));
    h.input(Input::Modifiers(Modifiers::SHIFT));
    h.click(pt(r.x + 1.0, r.bottom() - 4.0));
    assert_eq!(selected(&h, WORDS), "one two three\n");
}

#[test]
fn only_one_text_has_a_selection() {
    let mut h = words();
    let p = h.get(WORDS).rect.origin() + pt(38.0, 6.0);
    h.double_click(p);
    assert_eq!(selected(&h, WORDS), "two");
    let q = h.get("second text").rect.origin() + pt(6.0, 6.0);
    h.double_click(q);
    assert_eq!((selected(&h, WORDS).as_str(), selected(&h, "second text").as_str()), ("", "second"));
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Button", "texts are no stops for Tab");
    assert_eq!(selected(&h, "second text"), "");
    h.double_click(q);
    h.click(pt(390.0, 390.0));
    assert_eq!(selected(&h, "second text"), "", "a click elsewhere");
}

#[test]
fn shown_text_has_a_menu_of_its_own() {
    let mut h = words();
    let p = h.get(WORDS).rect.origin() + pt(38.0, 6.0);
    h.right_click(p);
    h.settle();
    let items: Vec<_> = h.nodes().into_iter().filter(|n| n.role == Role::MenuItem).map(|n| n.label).collect();
    assert_eq!(items, ["Copy", "Select all"]);
    h.click_label("Select all");
    assert_eq!(selected(&h, WORDS), WORDS);
    h.right_click(p);
    h.click_label("Copy");
    assert_eq!(h.clipboard().as_deref(), Some(WORDS));
}

#[test]
fn shown_text_and_fingers() {
    let mut h = words();
    let p = h.get(WORDS).rect.origin() + pt(38.0, 6.0);
    tap(&mut h, p);
    assert!(h.focused().is_none());
    select_word(&mut h, p);
    assert_eq!(selected(&h, WORDS), "two");
    let (_, end) = handles(&h, WORDS);
    pull(&mut h, end, end + pt(45.0, 0.0));
    touch(&mut h, TouchPhase::Up, end + pt(45.0, 0.0));
    h.run(0.4);
    h.click_label("Copy");
    assert_eq!(selected(&h, WORDS), "two three");
    assert_eq!(h.clipboard().as_deref(), Some("two three"));
    h.run(1.0);
    let q = h.get("second text").rect.origin() + pt(6.0, 6.0);
    select_word(&mut h, q);
    assert_eq!((selected(&h, WORDS).as_str(), selected(&h, "second text").as_str()), ("", "second"));
}

#[test]
fn selectable_text_looks_the_same() {
    let long = "A long text that has to wrap in the space there is, with שלום and 日本語 in it, and one more line.";
    let texts: Vec<fn() -> Text> = vec![
        || text("Plain"),
        || text(""),
        || text("Two\nlines\n").secondary(),
        || text("\ttabs\tand\r\nbreaks").mono(),
        || text("A title").title().bold(),
        || text("A long text that has to wrap in the space there is").text_align(TextAlign::Center),
        || text("A long text that has to wrap in the space there is").text_align(TextAlign::End),
        || text("A long text that has to wrap in the space there is").text_align(TextAlign::Justify),
        || text("שלום עולם זה טקסט ארוך יותר משורה אחת"),
        || text("A long text that is cut off after two lines, because there is not more room").max_lines(2),
        || text("small").caption().italic().underline().color(Color::hex(0xaa3344)),
        || {
            text("Some of it is bold").spans(vec![TextSpan {
                range: 0..4,
                style: Theme::light().typography.body.clone().weight(700.0),
                color: Some(Color::hex(0x2255cc)),
            }])
        },
    ];
    let texts: Vec<fn() -> Text> = texts.into_iter().chain([(|| text("")) as fn() -> Text]).collect();
    let cases =
        [(1.0, LayoutDirection::LeftToRight), (1.5, LayoutDirection::LeftToRight), (1.5, LayoutDirection::RightToLeft)];
    for (scale, direction) in cases {
        for (i, t) in texts.iter().copied().enumerate() {
            let shot = |selectable: bool| {
                let mut h = Harness::with_size(S::default(), 200.0, 160.0, move |_, _| {
                    let t = if selectable { t().selectable().el() } else { t().el() };
                    column((row((t, text("|"))).align(Align::Baseline), text(long).max_lines(1))).padding(10.0)
                })
                .scale(scale);
                h.settings(Settings { direction: Some(direction), ..Default::default() });
                h.frame();
                let rects: Vec<_> = h.nodes().iter().map(|n| (n.label.clone(), n.value.clone(), n.rect)).collect();
                (h.render(), rects)
            };
            let (a, b) = (shot(false), shot(true));
            assert_eq!(a.1, b.1, "text {i}");
            assert!(a.0.data == b.0.data, "text {i} looks different at {scale} {direction:?}");
        }
    }
}

#[test]
fn a_cut_off_text_copies_in_full() {
    let mut h = show(|_, _| text("a text that is much too long for this").selectable().single_line().width(90.0));
    let t = "a text that is much too long for this";
    let r = h.get(t).rect;
    h.double_click(r.origin() + pt(14.0, 6.0));
    assert_eq!(selected(&h, t), "text");
    h.shortcut("cmd+a");
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some(t));
    h.drag(r.origin() + pt(1.0, 6.0), pt(r.right() + 20.0, r.y + 6.0));
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some(t));
}

#[test]
fn a_text_that_changes_keeps_up() {
    let mut h = show(|s, _| text(format!("count {}", s.taps)).selectable().padding(10.0));
    h.double_click(pt(20.0, 18.0));
    assert_eq!(selected(&h, "count 0"), "count");
    h.update(|s| s.taps = 100);
    h.frame();
    assert!(h.exists("count 100"));
    h.shortcut("cmd+a");
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("count 100"));
}

#[test]
fn selecting_inside_a_scroll_view() {
    let mut h = show(|_, _| {
        let lines: String = (0..60).map(|i| format!("Line {i}\n")).collect();
        scroll(text(lines).selectable().padding(20.0)).shortcut("PageDown", |s: &mut S, _| s.taps += 1)
    });
    let label = h.nodes().into_iter().find(|n| n.role == Role::Label).unwrap().value.unwrap();
    let y = |h: &Harness<S>| h.get(&label).rect.y;
    let top = y(&h);
    // A click and selecting a word leave the page where it is.
    h.wheel(pt(100.0, 100.0), -200.0);
    h.settle();
    let scrolled = y(&h);
    assert!(scrolled < top - 100.0);
    h.double_click(pt(30.0, 100.0));
    h.settle();
    assert_eq!(selected(&h, &label), "Line");
    assert_eq!(y(&h), scrolled);
    // Dragging out of view scrolls.
    h.move_to(pt(30.0, 300.0));
    h.press();
    h.move_to(pt(60.0, 430.0));
    h.run(1.5);
    h.release();
    h.settle();
    assert!(y(&h) < scrolled - 40.0, "{} {scrolled}", y(&h));
    assert!(selected(&h, &label).lines().count() > 8);
    // A finger still scrolls, and does not select on the way.
    let before = (y(&h), selected(&h, &label));
    h.click(pt(390.0, 200.0));
    h.swipe(pt(60.0, 100.0), pt(60.0, 300.0), 0.2);
    h.settle();
    assert!(y(&h) > before.0 + 100.0);
    assert_eq!(selected(&h, &label), "");
    // Keys that are not about the selection are left to others.
    h.double_click(pt(30.0, 100.0));
    h.key(NamedKey::PageDown);
    assert_eq!(h.state.taps, 1);
}

#[test]
fn selecting_inside_a_lazy_list_row() {
    let mut h = show(|s, _| {
        lazy_list(10_000, |_: &S, i| text(format!("Row {i} text")).selectable()).selection(bind!(s.picked)).el()
    });
    let p = |h: &Harness<S>, l: &str| {
        let n = h.nodes().into_iter().find(|n| n.role == Role::Label && n.value.as_deref() == Some(l)).unwrap();
        n.rect.origin() + pt(10.0, n.rect.h / 2.0)
    };
    let text_of = |h: &Harness<S>, l: &str| {
        let n = h.nodes().into_iter().find(|n| n.role == Role::Label && n.value.as_deref() == Some(l)).unwrap();
        n.node.text_selection().is_some_and(|s| s.anchor != s.focus)
    };
    // A click is for the row.
    let q = p(&h, "Row 3 text");
    h.click(q);
    assert_eq!(h.state.picked, Some(3));
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state.picked, Some(4), "which has the focus");
    // Dragging is for the text.
    let q = p(&h, "Row 1 text");
    h.drag(q - pt(9.0, 0.0), q + pt(200.0, 0.0));
    assert_eq!(h.state.picked, Some(4));
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("Row 1 text"));
    let q = p(&h, "Row 2 text");
    h.double_click(q);
    assert!(text_of(&h, "Row 2 text") && !text_of(&h, "Row 1 text"));
    // So are a tap and a long press.
    let q = p(&h, "Row 5 text");
    tap(&mut h, q);
    assert_eq!(h.state.picked, Some(5));
    long_press(&mut h, q);
    h.click_label("Copy");
    assert_eq!(h.clipboard().as_deref(), Some("Row"));
    // Far away and back.
    h.wheel(pt(100.0, 100.0), -5000.0);
    h.settle();
    h.wheel(pt(100.0, 100.0), 5000.0);
    h.settle();
    assert!(h.exists("Row 1 text"));
}

#[test]
fn a_button_around_selectable_text_still_works() {
    let mut h = show(|_, _| text("Press me").selectable().padding(20.0).on_tap(|s: &mut S, _| s.taps += 1).el());
    let p = h.get("Press me").rect.center();
    h.click(p);
    assert_eq!(h.state.taps, 1);
    tap(&mut h, p);
    assert_eq!(h.state.taps, 2);
}

#[test]
fn screen_readers_can_select_shown_text() {
    let mut h = words();
    let n = h.get("second text").node;
    assert!(n.supports_action(Action::SetTextSelection));
    assert!(!n.supports_action(Action::Focus) && !n.supports_action(Action::SetValue));
    let run = n.children()[0];
    let to = |character_index| accesskit::TextPosition { node: run, character_index };
    let s = accesskit::TextSelection { anchor: to(0), focus: to(6) };
    h.access("second text", Action::SetTextSelection, Some(accesskit::ActionData::SetTextSelection(s)));
    assert_eq!(selected(&h, "second text"), "second");
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("second"));
}

/// A heading, two paragraphs, two texts side by side and a button.
fn article(direction: LayoutDirection) -> Harness<S> {
    show(move |s, _| {
        let page = column((
            text("The lighthouse").title(),
            text("It was built in 1862 and has been dark since the storm of 1987, when the last keeper left."),
            text("Boats go there twice a day."),
            row((text("Height"), text("41 m"))).gap(20.0),
            button("Book").on_press(|s: &mut S, _| s.taps += 1),
            text_field(bind!(s.text)).label("Name"),
        ));
        selection_area(page.gap(12.0).padding(30.0)).direction(direction)
    })
}

#[test]
fn an_article_of_several_texts_is_selected_as_one() {
    let mut h = article(LayoutDirection::LeftToRight);
    let copy = |h: &mut Harness<S>| {
        h.set_clipboard("");
        h.shortcut("cmd+c");
        h.clipboard().unwrap_or_default()
    };
    let before = h.render();
    let (from, to) = (at(&h, "The lighthouse", 0.0, 0.5), at(&h, "Boats go there twice a day.", 0.0, 0.5));
    h.drag(from, to + pt(38.0, 0.0));
    h.screenshot("selection-area");
    let all = "The lighthouse\n\nIt was built in 1862 and has been dark since the storm of 1987, when the last \
               keeper left.\n\nBoats";
    assert_eq!(copy(&mut h), all);
    if LINUX {
        h.middle_click(h.get("Name").rect.center());
        assert_eq!(h.state.text, all.replace('\n', " "));
        h.state.text.clear();
    }
    // The other way round it is the same.
    h.drag(to + pt(38.0, 0.0), from);
    assert_eq!(copy(&mut h), all);
    h.double_click(from + pt(50.0, 0.0));
    assert_eq!(copy(&mut h), "lighthouse");
    h.shortcut("cmd+a");
    assert_eq!(copy(&mut h), format!("{all} go there twice a day.\n\nHeight 41 m"));
    h.key(NamedKey::Escape);
    assert_eq!(copy(&mut h), "");
    // Everything else inside goes on as before.
    h.click_label("Book");
    assert_eq!(h.state.taps, 1);
    h.move_to(Point::ZERO);
    h.click(pt(390.0, 390.0));
    h.move_to(pt(-5.0, -5.0));
    h.settle();
    assert!(h.render().data == before.data, "nothing is left of the selection");
}

#[test]
fn an_article_has_a_menu_and_runs_in_both_directions() {
    let mut h = article(LayoutDirection::RightToLeft);
    let p = at(&h, "Boats go there twice a day.", 0.0, 0.5) + pt(10.0, 0.0);
    h.right_click(p);
    h.screenshot("selection-area-rtl");
    h.click_label("Copy");
    assert_eq!(h.clipboard().as_deref(), Some("Boats"));
    h.right_click(p);
    h.click_label("Select all");
    h.shortcut("cmd+c");
    assert!(h.clipboard().unwrap().starts_with("The lighthouse\n\nIt was"));
    // A finger scrolls, unless it rests.
    h.key(NamedKey::Escape);
    h.set_clipboard("");
    h.swipe(p, p - pt(0.0, 60.0), 0.2);
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard(), None);
    long_press(&mut h, p);
    h.click_label("Copy");
    assert_eq!(h.clipboard().as_deref(), Some("Boats"));
}

fn terms(direction: LayoutDirection) -> Harness<S> {
    show(move |_, _| {
        let words = "By going on you accept the terms of the service and our privacy notice.";
        let place = |t: &str| words.find(t).unwrap()..words.find(t).unwrap() + t.len();
        let t = text(words)
            .link(place("terms of the service"), |s: &mut S, _| s.taps += 1)
            .link(place("privacy notice"), |s: &mut S, _| s.taps += 100);
        column((t, button("Next"))).padding(20.0).width(290.0).direction(direction)
    })
}

#[test]
fn links_in_text_work_with_everything() {
    let mut h = terms(LayoutDirection::LeftToRight);
    let tree: Vec<_> = h.nodes().into_iter().filter(|n| n.role == Role::Link).map(|n| n.label).collect();
    assert_eq!(tree, ["terms of the service", "privacy notice"]);
    // The first one wraps, and what is beside its lines is not part of it.
    let r = h.get("terms of the service").rect;
    assert!(r.h > 30.0, "{r:?}");
    h.click(pt(r.right() - 4.0, r.y + 6.0));
    h.click(pt(r.x + 4.0, r.bottom() - 6.0));
    assert_eq!(h.state.taps, 2);
    h.click(pt(r.x + 4.0, r.y + 6.0));
    h.click(pt(r.right() - 4.0, r.bottom() - 6.0));
    assert_eq!(h.state.taps, 2);
    // Letting go elsewhere takes it back.
    h.drag(pt(r.right() - 4.0, r.y + 6.0), pt(r.right() - 4.0, 300.0));
    assert_eq!(h.state.taps, 2);

    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "terms of the service");
    h.settle();
    h.screenshot("links");
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    h.access("privacy notice", Action::Click, None);
    assert_eq!(h.state.taps, 202);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Next");
}

#[test]
fn links_are_where_their_words_are_in_both_directions() {
    let mut h = terms(LayoutDirection::RightToLeft);
    let r = h.get("privacy notice").rect;
    h.key(NamedKey::Tab);
    h.settle();
    h.screenshot("links-rtl");
    h.click(r.center());
    assert_eq!(h.state.taps, 100);
}

#[test]
fn matches_are_marked_where_they_are() {
    let mut h = show(|_, _| {
        let (plain, words) = (Color::WHITE, "one two one");
        let t = || text(words).highlights(words.match_indices("one").map(|(i, m)| i..i + m.len()));
        column((t(), t().selectable(), text(words))).gap(20.0).padding(20.0).fill().background(plain, 0.0)
    });
    h.settle();
    let img = h.screenshot("highlights");
    let k = img.width as f32 / 400.0;
    let first = h.get("one two one").rect;
    let yellow = |x: f32, y: f32| {
        let p = img.get((x * k) as u32, (y * k) as u32);
        p[2] < 200 && p[0] > 230
    };
    // Close to the top of each line, where no letters are.
    let y = |i: usize| first.y + 2.0 + i as f32 * (first.h + 20.0);
    let rows: Vec<Vec<bool>> = (0..3).map(|i| (20..110).map(|x| yellow(x as f32, y(i))).collect()).collect();
    assert!(rows[0].iter().filter(|b| **b).count() > 20 && rows[0].contains(&false));
    assert_eq!(rows[0], rows[1], "whether it can be selected or not");
    assert!(!rows[2].contains(&true));
}

#[test]
fn a_selection_goes_on_past_the_edge_of_the_window() {
    let mut h = Harness::with_size(S::default(), 260.0, 300.0, |_, _| {
        let parts = (0..30).map(|i| {
            let head = text(format!("Part {i}")).headline();
            let words = "Words about it that need two lines and a [link] in them.";
            let link = text(words).link(41..47, |s: &mut S, _| s.taps += 1);
            column((head, link)).gap(4.0)
        });
        scroll(selection_area(column(parts.collect::<Vec<_>>()).gap(14.0)).padding(20.0)).el()
    })
    .dark();
    let from = h.get("Part 1").rect;
    h.move_to(from.origin() + pt(1.0, 8.0));
    h.press();
    // The pointer rests below the window, and the text goes on.
    h.move_to(pt(150.0, 310.0));
    h.run(2.0);
    h.screenshot("selection-area-long");
    h.release();
    h.settle();
    h.shortcut("cmd+c");
    let t = h.clipboard().unwrap();
    assert!(t.starts_with("Part 1\nWords") && t.contains("them.\n\nPart 6\n"), "{t}");
    // Neither the copy nor a press moved the page to its top, where the area starts.
    assert!(h.get("Part 1").rect.y < -100.0);
    h.click(pt(30.0, 150.0));
    assert!(h.get("Part 1").rect.y < -100.0);
    // A link in it is still a link.
    let link = h.nodes().into_iter().filter(|n| n.role == Role::Link).find(|n| n.rect.y > 100.0).unwrap().rect;
    h.click(link.center());
    assert_eq!(h.state.taps, 1);
}

#[test]
fn a_link_that_wraps_is_one_box_a_line() {
    let hebrew = "בהמשך השימוש אתם מסכימים לתנאי השימוש המלאים שלנו ולמדיניות הפרטיות.";
    let english = "By going on you accept the terms of the service and our privacy notice.";
    let page = move |_: &S, _: &ViewCx| {
        let bold = TextStyle { weight: 800.0, ..TextStyle::default() };
        let t = |words: &str, link: &str, strong: &str| {
            let place = |t: &str| words.find(t).unwrap()..words.find(t).unwrap() + t.len();
            let span = TextSpan { range: place(strong), style: bold.clone(), color: None };
            let t = text(words).spans(vec![span]).highlights([place(link)]);
            t.link(place(link), |s: &mut S, _| s.taps += 1)
        };
        let start = t(english, "terms of the service", "of the");
        let end = t(hebrew, "לתנאי השימוש המלאים", "השימוש המלאים");
        column((start, end.direction(LayoutDirection::RightToLeft))).gap(20.0).padding(20.0).width(290.0)
    };
    let mut h = show(page);
    h.settle();
    let img = h.screenshot("links-bold");
    let links: Vec<Rect> = h.nodes().into_iter().filter(|n| n.role == Role::Link).map(|n| n.rect).collect();
    assert_eq!(links.len(), 2);
    for r in links {
        for y in [r.y, r.center().y].map(|y| y.round() as u32) {
            let row =
                |y: u32, is: fn([u8; 4]) -> bool| -> Vec<u32> { (0..400).filter(|x| is(img.get(*x, y))).collect() };
            // Above the letters is the mark: one box, however many styles there are.
            let mark = row(y + 1, |p| p[0] > 230 && p[2] < 200);
            // In some fonts a tall letter covers a bit of it.
            let (from, to) = (mark[0], mark[mark.len() - 1]);
            let gaps = row(y + 1, |p| p[0] > 230 && p[2] > 230);
            assert!(!gaps.iter().any(|x| (from..to).contains(x)), "{mark:?}");
            // One straight line below the letters is as long as the mark.
            let lines = (y + 12..y + 19).map(|y| row(y, |p| p[2] > 180 && p[0] < 100).len() as u32);
            assert!(lines.max().unwrap().abs_diff(to - from + 1) <= 2, "{from} to {to} {y}");
        }
    }
    h.key(NamedKey::Tab);
    h.settle();
    h.screenshot("links-bold-ring");
    h.key(NamedKey::Tab);
    h.settle();
    h.screenshot("links-bold-ring-rtl");
}
